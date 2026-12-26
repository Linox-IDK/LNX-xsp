//! GIMZZY: ported from VODKA 0.5.2 (9ce1d88, `crates/larp-gpu/src/mip_bias.rs`, GPL-3.0), its
//! tests left out. Console samplers keep GIMZZY's reading (`crate::sampler::console`, the second
//! bias added) where VODKA's took the first bias alone.
//!
//! `LARP_MIP_BIAS`: an opt-in texture LOD bias added to the samplers the title
//! makes (`CreateSampler` and `CreateSamplerX`), off by default. Unset or
//! empty: the title's own bias, the descriptor untouched.
//!
//! - `auto`: NVIDIA's advice for DLSS (Programming Guide 3.5, `DlssMipLevelBias
//!   = NativeBias + log2(render width / display width) - 1.0`): the title's
//!   bias plus `log2(ratio) - 1`, only while an upscaler (DLSS/FSR) is active
//!   (else nothing). At 720 to 1080, 1440, 2160: -1.585, -2.0, -2.585.
//! - `auto-soft`: `log2(ratio)` only (the guide's bound when `auto` flickers;
//!   Intel's XeSS / AMD FSR formula): -0.585, -1.0, -1.585.
//! - a number (`-1.5`, `0.5`): that offset.
//!
//! The offset is added to the title's incoming `desc.MipLODBias` and the sum
//! is clamped to the D3D12 range. The title may have written an upscaler bias
//! of its own there; the automatic offsets only top that up (unless
//! `LNX_MIP_BIAS_EARLY=0`).
//! Kept as the title made them: comparison samplers, minimum and maximum
//! reduction samplers, samplers whose LOD range is flat (no mip filter, or
//! `min_lod >= max_lod`), and point samplers (point minification and
//! magnification, not anisotropic).
//!
//! Timing: `auto` and `auto-soft` read the active render/display ratio at the
//! moment `host::make` builds the sampler (`dlss::resetting` / `dlss::dispatch`
//! populate the ratio). Samplers created before that, nearly all of them, go
//! by the settings' render scale (with `LNX_MIP_BIAS_EARLY=0` they receive
//! offset `0.0` until recreated, as it was); static samplers in root
//! signatures are not touched. One INFO line logs the mode; once, after 30 s
//! or 256 samplers, a second logs the histogram of incoming title biases and
//! changed/kept counts, after which the enabled path is lock-free.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

/// The environment variable name.
pub(crate) const SWITCH: &str = "LARP_MIP_BIAS";

/// Samplers seen after which the summary is logged (or [`SUMMARY_AFTER`]).
const SUMMARY_SAMPLERS: u64 = 256;
const SUMMARY_AFTER: Duration = Duration::from_secs(30);
/// The most an offset can be (the D3D12 range's size).
const MAX_OFFSET: f32 = 16.0;

/// The scene's width over the display's width while DLSS/FSR is active, as f32
/// bits (`0`: upscaler off or unknown). Updated by `crate::dlss` via [`set_scale`].
static RENDER_RATIO: AtomicU32 = AtomicU32::new(0);
/// Set once the one-time histogram summary has been logged so steady-state
/// sampler creation never touches the stats mutex.
static SUMMARISED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Off,
    Auto,
    AutoSoft,
    Offset(f32),
}

/// The mode a value names; anything unreadable is off.
pub(crate) fn parse(value: &str) -> Mode {
    let value = value.trim();
    if value.eq_ignore_ascii_case("auto") {
        return Mode::Auto;
    }
    if value.eq_ignore_ascii_case("auto-soft") {
        return Mode::AutoSoft;
    }
    match value.parse::<f32>() {
        Ok(v) if v.is_finite() => Mode::Offset(v.clamp(-MAX_OFFSET, MAX_OFFSET)),
        _ => Mode::Off,
    }
}

/// The mode configured by `LARP_MIP_BIAS` at startup.
fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| std::env::var(SWITCH).map_or(Mode::Off, |v| parse(&v)))
}

/// Updates the render-to-display width ratio used by `LARP_MIP_BIAS=auto`
/// and `auto-soft`. Pass `Some(render_width / display_width)` while an
/// upscaler is active, or `None` when off.
pub(crate) fn set_scale(ratio: Option<f32>) {
    let bits = ratio.filter(|r| r.is_finite() && *r > 0.0).map_or(0, f32::to_bits);
    RENDER_RATIO.store(bits, Relaxed);
}

fn render_ratio() -> Option<f32> {
    let bits = RENDER_RATIO.load(Relaxed);
    (bits != 0).then(|| f32::from_bits(bits))
}

fn describe(mode: Mode) -> String {
    match mode {
        Mode::Off => "off, the title's own bias".into(),
        Mode::Auto => "auto, log2(render/display) - 1 with upscaler on, else 0".into(),
        Mode::AutoSoft => "auto-soft, log2(render/display) with upscaler on, else 0".into(),
        Mode::Offset(v) => format!("offset {v:+.3}"),
    }
}

/// The offset to add for `mode`, given the scene's width over the display's
/// (`None`: upscaler off). Always finite.
pub(crate) fn offset(mode: Mode, ratio: Option<f32>) -> f32 {
    let log = |ratio: Option<f32>| ratio.filter(|r| r.is_finite() && *r > 0.0).map(f32::log2);
    let v = match mode {
        Mode::Off => 0.0,
        Mode::Auto => log(ratio).map_or(0.0, |l| l - 1.0),
        Mode::AutoSoft => log(ratio).unwrap_or(0.0),
        Mode::Offset(v) => v,
    };
    if v.is_finite() {
        v.clamp(-MAX_OFFSET, MAX_OFFSET)
    } else {
        0.0
    }
}

/// What became of one sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Changed,
    /// The offset was 0 or the sum clamped back to the same bias.
    Same,
    Comparison,
    Reduction,
    FlatLod,
    Point,
}

/// `desc` with `offset` added to its bias, or as it was when it is one of the
/// kinds kept.
fn apply(mut desc: D3D12_SAMPLER_DESC, offset: f32, top_up: bool) -> (D3D12_SAMPLER_DESC, Verdict) {
    let filter = desc.Filter.0;
    let reduction = (filter >> 7) & 3;
    let verdict = if reduction == 1 || desc.ComparisonFunc != D3D12_COMPARISON_FUNC_NEVER {
        Verdict::Comparison
    } else if reduction != 0 {
        Verdict::Reduction
    } else if desc.MinLOD >= desc.MaxLOD {
        Verdict::FlatLod
    } else if filter & 0x40 == 0 && filter & 0x14 == 0 {
        Verdict::Point
    } else if offset == 0.0 {
        Verdict::Same
    } else {
        let bias = if desc.MipLODBias.is_nan() { 0.0 } else { desc.MipLODBias };
        let new = sum(bias, offset, top_up).clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX);
        if new == desc.MipLODBias {
            Verdict::Same
        } else {
            desc.MipLODBias = new;
            Verdict::Changed
        }
    };
    (desc, verdict)
}

/// The bias of a sampler with `own` from the title and `offset` asked for. `top_up` (the
/// automatic modes, asked for): the offset is what an upscaler wants, and the
/// title can have put its own for that in the sampler (`crate::sampler::console`'s
/// second bias), so the sum goes no lower than the lower of the two.
fn sum(own: f32, offset: f32, top_up: bool) -> f32 {
    let added = own + offset;
    if top_up && offset < 0.0 { added.max(own.min(offset)) } else { added }
}

/// Unless `LNX_MIP_BIAS_EARLY=0`: what makes the automatic modes work. The
/// title makes 86 of its 87 samplers about two seconds before its upscaler,
/// when no scale is known, so their offset was 0. With this the scale is the
/// settings' until the upscaler has told its own ([`scale`]), and a sampler the
/// title gave a bias to is only topped up ([`sum`]). Nothing without
/// `LARP_MIP_BIAS=auto` or `auto-soft`.
fn early() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = early_of(std::env::var("LNX_MIP_BIAS_EARLY").ok().as_deref());
        tracing::info!(on, "mip bias: the settings' render scale until the upscaler tells its own (LNX_MIP_BIAS_EARLY=0 turns it off)");
        on
    })
}

fn early_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

/// The offset for what is made before the upscaler tells its scale and must
/// not change in a run (`crate::fartrees`): by the settings' scale alone.
pub(crate) fn settled() -> f32 {
    let mode = mode();
    let automatic = matches!(mode, Mode::Auto | Mode::AutoSoft) && early();
    offset(mode, scale(None, crate::dlss::asked_scale, automatic))
}

/// The scale to go by: the upscaler's (`told`), else, `early`, the settings'.
fn scale(told: Option<f32>, asked: impl FnOnce() -> Option<f32>, early: bool) -> Option<f32> {
    told.or_else(|| if early { asked() } else { None })
}

#[cfg(test)]
mod sum_tests {
    use super::{Mode, early_of, offset, scale, sum};

    #[test]
    fn the_settings_scale_counts_unless_switched_off() {
        assert!(early_of(None) && early_of(Some("1")) && early_of(Some("")));
        assert!(!early_of(Some("0")) && !early_of(Some(" 0 ")));
        let performance = scale(None, || Some(0.5), early_of(None));
        assert_eq!(offset(Mode::AutoSoft, performance), -1.0);
        assert_eq!(offset(Mode::Auto, performance), -2.0);
        assert_eq!(offset(Mode::Off, performance), 0.0);
    }

    #[test]
    fn a_sampler_made_before_the_upscaler_takes_the_settings_scale() {
        assert_eq!(scale(None, || Some(0.5), true), Some(0.5));
        assert_eq!(scale(None, || Some(0.5), false), None, "switched off: as before");
        assert_eq!(scale(Some(0.75), || Some(0.5), true), Some(0.75), "the upscaler's own first");
        assert_eq!(scale(None, || None, true), None, "no upscaler asked for");
    }

    #[test]
    fn an_automatic_offset_does_not_double_the_title_s_own() {
        assert_eq!(sum(0.0, -1.0, true), -1.0);
        assert_eq!(sum(0.5, -1.0, true), -0.5);
        assert_eq!(sum(-1.0, -1.0, true), -1.0, "the title put the upscaler's bias in already");
        assert_eq!(sum(-1.58, -1.0, true), -1.58);
        assert_eq!(sum(-0.25, -1.0, true), -1.0, "topped up");
        assert_eq!(sum(-1.0, -1.0, false), -2.0, "a number, or not asked for: added");
        assert_eq!(sum(-1.0, 0.5, true), -0.5);
    }
}

/// Bucket edges of the title's own biases (upper bounds, the last open).
const EDGES: [f32; 6] = [-1.0, -0.5, -0.01, 0.01, 0.5, 1.0];
const LABELS: [&str; 7] = ["<-1", "-1..-0.5", "-0.5..0", "0", "0..0.5", "0.5..1", ">1"];

#[derive(Default)]
struct Stats {
    first: Option<Instant>,
    announced: bool,
    summarised: bool,
    total: u64,
    buckets: [u64; 7],
    changed: u64,
    same: u64,
    kept: [u64; 4],
}

impl Stats {
    fn add(&mut self, own: f32, verdict: Verdict) {
        self.total += 1;
        let own = if own.is_nan() { 0.0 } else { own };
        self.buckets[EDGES.iter().position(|&e| own < e).unwrap_or(EDGES.len())] += 1;
        match verdict {
            Verdict::Changed => self.changed += 1,
            Verdict::Same => self.same += 1,
            Verdict::Comparison => self.kept[0] += 1,
            Verdict::Reduction => self.kept[1] += 1,
            Verdict::FlatLod => self.kept[2] += 1,
            Verdict::Point => self.kept[3] += 1,
        }
    }

    fn summary(&self) -> String {
        let hist = LABELS
            .iter()
            .zip(self.buckets)
            .map(|(l, n)| format!("{l}: {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "LARP_MIP_BIAS: {} samplers; the title's own biases {hist}; changed {}, unchanged by the sum {}, kept: comparison {}, min/max {}, flat LOD range {}, point {}",
            self.total, self.changed, self.same, self.kept[0], self.kept[1], self.kept[2], self.kept[3]
        )
    }
}

fn stats() -> &'static Mutex<Stats> {
    static STATS: OnceLock<Mutex<Stats>> = OnceLock::new();
    STATS.get_or_init(Mutex::default)
}

/// The console decoder still applies its older DLSS-only offset. Recover
/// the incoming bias before applying this module's policy.
/// A console sampler's descriptor (`crate::sampler::console`, its bias with
/// the second bias added) with the offset.
pub(crate) fn adjust_console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    adjust(crate::sampler::console(words))
}

/// The sampler the title made, with the switch's offset on its bias. Off (the
/// default): `desc` as it came, at the cost of one `OnceLock` read.
pub(crate) fn adjust(desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    let mode = mode();
    if mode == Mode::Off {
        return desc;
    }
    let automatic = matches!(mode, Mode::Auto | Mode::AutoSoft) && early();
    let ratio = scale(render_ratio(), crate::dlss::asked_scale, automatic);
    let (out, verdict) = apply(desc, offset(mode, ratio), automatic);
    if SUMMARISED.load(Relaxed) {
        return out;
    }
    let mut stats = stats().lock().unwrap_or_else(|e| e.into_inner());
    let first = *stats.first.get_or_insert_with(Instant::now);
    if !stats.announced {
        stats.announced = true;
        tracing::info!(
            "LARP_MIP_BIAS: {}; offset now {:+.3} (render/display {})",
            describe(mode),
            offset(mode, ratio),
            ratio.map_or("n/a, upscaler off".to_string(), |r| format!("{r:.3}"))
        );
    }
    stats.add(desc.MipLODBias, verdict);
    if !stats.summarised && (stats.total >= SUMMARY_SAMPLERS || first.elapsed() >= SUMMARY_AFTER) {
        stats.summarised = true;
        SUMMARISED.store(true, Relaxed);
        tracing::info!("{}", stats.summary());
    }
    out
}
