//! Translated shaders kept on disk (decision 0003): under the configured
//! cache folder, keyed by the container's content, by the translator
//! that translated it (the BLAKE3 of its code and settings, [`build`]),
//! and by the rules by hash that apply to the container's program
//! (`larp_shader::emit::rules_for`), so a changed translator never serves
//! an old translation, one that did not change keeps its translations
//! through a rebuild, and a rule by hash edited, added or removed translates
//! again only the programs it applies to. Entries go through
//! `larp-pipeline`'s content-addressed cache, which writes them
//! atomically; an entry that does not read back is translated again, and
//! a translation that cannot be written (a full disk) is used all the same.
//!
//! The entry is our own encoding of [`HostShader`]: a field added to it
//! must be added to `encode` and `decode` too. This file is not part of the
//! key: where a change here makes another entry of the same container, raise
//! [`ENTRY`] (a test tells when the encoding is another).

mod code;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use larp_pipeline::{Cache, Converter};
use larp_shader::emit::{HostShader, StaticSampler, Strips, UserData};
use larp_shader::resource::RootIndexedView;
use larp_shader::{HwStage, RootType};

static CACHE: OnceLock<Cache> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

/// Keeps translated shaders in `dir` from now on.
pub fn use_shader_cache(dir: PathBuf) {
    match Cache::open(dir) {
        Ok(cache) => {
            let _ = CACHE.set(cache);
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

/// Shaders found in the cache and translated since the start.
pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

/// The BLAKE3 of the translator's sources as every release from 2.1.0 on was built from them.
const RELEASED: &str = "2318573110cd4ee3ac9fce1249989198315d2883813df09dc608231cf3d0c6cd";

/// Adds the translator to a key: the code of its `sources`, without the comments, so that a word
/// put right in one does not have every player build every shader again (about half an hour).
///
/// The releases took the whole texts, and that of this file as it was (`released.txt`). While the
/// translator is still theirs it is added as they did it: their players' entries stay good. The first
/// change to a file of the translator ends that, and `released.txt` and this branch can go then.
fn add_translator(hash: &mut blake3::Hasher, sources: &[&str]) {
    let add = |hash: &mut blake3::Hasher, text: &str| {
        hash.update(&(text.len() as u64).to_le_bytes());
        hash.update(text.as_bytes());
    };
    // As it is in the repository, whatever line ends it was checked out with.
    let texts: Vec<String> = sources.iter().chain([&include_str!("shader_cache/released.txt")]).map(|s| s.replace("\r\n", "\n")).collect();
    let (released, texts) = texts.split_last().expect("one was just put there");
    let mut all = blake3::Hasher::new();
    for text in texts {
        add(&mut all, text);
    }
    if all.finalize().to_hex().as_str() == RELEASED {
        for text in texts.iter().chain([released]) {
            add(hash, text);
        }
    } else {
        for text in texts {
            add(hash, &code::only(text));
        }
    }
}

/// What identifies this translator: the BLAKE3 of its sources
/// (`larp_shader::sources`, see [`add_translator`]: the rules by hash are not among them, each
/// program's key takes its own, [`cached`]), of
/// the package version, and of the translation settings it runs with (the loop limit, the view heap's null slot and the
/// end of the title's slots there, the clean-up passes, and every
/// `LARP_` switch a translation reads, `larp_shader::SWITCHES`).
fn build() -> &'static [u8; 32] {
    static BUILD: OnceLock<[u8; 32]> = OnceLock::new();
    BUILD.get_or_init(|| {
        let limit = larp_shader::emit::loop_limit();
        if limit != larp_shader::emit::DEFAULT_LOOP_LIMIT {
            tracing::info!(
                limit,
                "LARP_SHADER_LOOP_LIMIT: translated loops stop sooner"
            );
        }
        let mut hash = blake3::Hasher::new();
        add_translator(&mut hash, larp_shader::sources());
        hash.update(env!("CARGO_PKG_VERSION").as_bytes());
        hash.update(&limit.to_le_bytes());
        // So are the view heap's null slot (it differs by host GPU) and the
        // null slot that ends the title's slots there (it follows from the
        // host's own regions, `descriptor/host.rs`): a translation cached
        // with another clamp must not be served.
        crate::descriptor::host::probe_view_limit();
        hash.update(&larp_shader::emit::view_heap_limit().to_le_bytes());
        hash.update(&larp_shader::emit::view_title_limit().to_le_bytes());
        // And whether the host runs waves of 32 (wave64 programs are made
        // for them then): known once the host is made, as it is now.
        hash.update(&[u8::from(larp_shader::emit::host_uses_wave32())]);
        // And the switches whose default is the card's maker.
        hash.update(&[
            u8::from(larp_shader::emit::bvh_fences()),
            u8::from(larp_shader::emit::loop_exit()),
            u8::from(larp_shader::emit::join_edges()),
            u8::from(larp_shader::emit::size_handle_apart()),
            u8::from(larp_shader::emit::mad64_carry_dwords()),
        ]);
        // So are the switches a translation reads: without them here a
        // run with a translator switch set is served the translations an
        // earlier run of the same executable cached with the switch unset.
        for name in larp_shader::SWITCHES {
            hash.update(name.as_bytes());
            hash.update(b"=");
            if let Some(value) = std::env::var_os(name) {
                hash.update(value.as_encoded_bytes());
            }
            hash.update(&[0]);
        }
        // `LARP_F16_NATIVE` only when it changes the DXIL (`1`): unset and `report` emit
        // the same translations, so they share a key (it is not in `SWITCHES`).
        if larp_shader::emit::f16_native_live() {
            hash.update(b"LARP_F16_NATIVE=1\0");
        }
        // And which clean-up passes ran over the translated code.
        hash.update(&larp_shader::emit::shader_opt().to_le_bytes());
        *hash.finalize().as_bytes()
    })
}

/// The translation of a console shader container, from the cache when
/// there is one.
pub(crate) fn host_shader(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate(c).map_err(|e| e.to_string());
    translation(container, "shader.dxil", translate)
}

/// The quad mask variant of a pixel program's translation
/// (`larp_shader::emit::translate_quad_masked`), from the cache when there
/// is one: an entry of its own, beside the program's translation.
pub(crate) fn host_shader_quad_masked(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate_quad_masked(c).map_err(|e| e.to_string());
    translation(container, "shader-quad-mask.dxil", translate)
}

fn translation(
    container: &[u8],
    id: &'static str,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    interp_report_start();
    vignette_report_start();
    f16_report_start();
    // The screen effects left out of this program ([`postfx_strips`], from vodka and Darner):
    // set around the translation itself, so every way to it (a cache miss, the retry of an
    // entry that does not read back, no cache) on whatever thread asks for it translates with
    // them; and part of the key of this program's entry alone ([`postfx_key`]).
    let strips = postfx_strips(container);
    let translate = |c: &[u8]| larp_shader::emit::with_postfx_strips(strips, || translate(c));
    let out = match CACHE.get() {
        Some(cache) => cached(
            cache,
            id,
            build(),
            larp_shader::emit::host_uses_wave32(),
            larp_shader::emit::differs_by_diagnostics(container),
            &postfx_key(larp_shader::emit::rules_for(container), strips),
            container,
            translate,
        ),
        None => translate(container),
    };
    if strips.any() {
        stripped(container, id, strips, &out);
    }
    out
}

/// The screen effects left out, read once at the first translation, from the F10 rows
/// (`depth_of_field`, `dark_edges`, `heat_haze`: `LARP_NO_DEPTH_OF_FIELD`, `LARP_NO_DARK_EDGES`,
/// `LARP_NO_HEAT_HAZE` = 1) or vodka's names (`LARP_DEPTH_OF_FIELD`, `LARP_DARK_EDGES`,
/// `LARP_HEAT_HAZE` = 0), and said then when any is. The composite's vignette is not here: GIMZZY's
/// `LARP_NO_VIGNETTE` (`larp_shader::emit::no_vignette`) does that. The translator reads none of
/// them, so they are not in `larp_shader::SWITCHES`: only the programs they change get keys of
/// their own ([`postfx_key`]).
fn postfx_asked() -> Strips {
    static ASKED: OnceLock<Strips> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let left_out = |no: &str, keep: &str| {
            std::env::var(no).is_ok_and(|v| v.trim() == "1") || std::env::var(keep).is_ok_and(|v| v.trim() == "0")
        };
        let asked = Strips {
            vignette: false,
            gradient: left_out("LARP_NO_DARK_EDGES", "LARP_DARK_EDGES"),
            dof: left_out("LARP_NO_DEPTH_OF_FIELD", "LARP_DEPTH_OF_FIELD"),
            heat_haze: left_out("LARP_NO_HEAT_HAZE", "LARP_HEAT_HAZE"),
        };
        if asked.any() {
            tracing::info!(
                depth_of_field = !asked.dof,
                dark_edges = !asked.gradient,
                heat_haze = !asked.heat_haze,
                "screen effects left out (F10 depth_of_field / dark_edges / heat_haze): the programs \
                 they change are translated without them"
            );
        }
        asked
    })
}

/// Which of the screen effects asked to be left out ([`postfx_asked`]) change the program of
/// `container` (`larp_shader::emit::postfx_strips_for`: only a program of exactly the shape
/// looked for); none when none is asked, without a look at the container.
pub(crate) fn postfx_strips(container: &[u8]) -> Strips {
    let asked = postfx_asked();
    if !asked.any() {
        return Strips::default();
    }
    larp_shader::emit::postfx_strips_for(container, asked)
}

/// The key part of a program's rules by hash (`larp_shader::emit::rules_for`), with the screen
/// effects left out of it: `rules` unchanged when none is, so every other program keeps its
/// entry, whatever the options; else a digest of its own for each set of them, so a
/// translation is never served to a run that leaves out other effects.
fn postfx_key(rules: [u8; 32], strips: Strips) -> [u8; 32] {
    if !strips.any() {
        return rules;
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(&rules);
    hasher.update(b"postfx strips");
    hasher.update(&[
        u8::from(strips.vignette),
        u8::from(strips.gradient),
        u8::from(strips.dof),
        u8::from(strips.heat_haze),
    ]);
    *hasher.finalize().as_bytes()
}

/// Says that a program was given out with screen effects left out: a warning when it does not
/// translate without them.
fn stripped(container: &[u8], id: &'static str, strips: Strips, out: &Result<HostShader, String>) {
    let hash = blake3::hash(container).to_hex();
    let hash = &hash[..16];
    match out {
        Err(e) => tracing::warn!(
            hash,
            entry = id,
            ?strips,
            error = %e,
            "screen effects left out: the program does not translate without them"
        ),
        Ok(_) => tracing::debug!(hash, entry = id, ?strips, "screen effects left out of this program"),
    }
}

/// `LARP_INTERP_HIGH_HALF` (`report` or `1`): the translation tally
/// (`larp_shader::emit::interp_high_half_summary`) every 20 s while it
/// changes, and at exit. Started at the first translation asked for, once;
/// off: nothing (an unknown value said once).
fn interp_report_start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let (mode, unknown) = larp_shader::emit::interp_high_half_setting();
    if let Some(v) = unknown {
        tracing::warn!(value = v, "LARP_INTERP_HIGH_HALF: not report, 1 or 0; off");
    }
    if mode == larp_shader::emit::InterpHigh::Off {
        return;
    }
    tracing::info!(
        "interp high half (LARP_INTERP_HIGH_HALF={}): f16 pixel interpolations counted at translation{}; a line every \
         20 s while it changes, and at exit",
        mode.name(),
        if mode == larp_shader::emit::InterpHigh::Live { " and written into the half op_sel[3] names" } else { "" }
    );
    crate::stall::on_exit(|| interp_report_line(true));
    let spawned = std::thread::Builder::new().name("larp-interp-report".into()).spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            interp_report_line(false);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "interp high half: the report thread was not started (line at exit only)");
    }
}

/// The interp tally's line: when it changed since the last, or at exit.
fn interp_report_line(exit: bool) {
    static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let Some(line) = larp_shader::emit::interp_high_half_summary() else { return };
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if exit {
        tracing::info!("{line} (at exit)");
    } else if last.as_ref() != Some(&line) {
        tracing::info!("{line}");
    }
    *last = Some(line);
}

/// `LARP_F16_NATIVE` (`report` or `1`): the narrowing tally
/// (`larp_shader::emit::f16_native_summary`) every 20 s while it changes,
/// and at exit. Started at the first translation asked for, once; off:
/// nothing (an unknown value said once). Counts only programs translated
/// in this process: with `report` the cache key is the one of the switch
/// unset, so a warm cache translates (and counts) nothing; the full count
/// is `larp translate` over the pipeline cache's shaders.
fn f16_report_start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let (mode, unknown) = larp_shader::emit::f16_native_setting();
    if let Some(v) = unknown {
        tracing::warn!(value = v, "LARP_F16_NATIVE: not report, 1 or 0; off");
    }
    if mode == larp_shader::emit::F16Native::Off {
        return;
    }
    tracing::info!(
        "f16 narrowing (LARP_F16_NATIVE={}): 16-bit float narrowings counted at translation{}; a line every 20 s while it changes, and at exit (programs served from the shader cache are not counted)",
        mode.name(),
        if mode == larp_shader::emit::F16Native::Live { ", emitted in the short exact form" } else { ", output unchanged" }
    );
    crate::stall::on_exit(|| f16_report_line(true));
    let spawned = std::thread::Builder::new().name("larp-f16-report".into()).spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            f16_report_line(false);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "f16 narrowing: the report thread was not started (line at exit only)");
    }
}

/// The f16 tally's line: when it changed since the last, or at exit.
fn f16_report_line(exit: bool) {
    static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let Some(line) = larp_shader::emit::f16_native_summary() else { return };
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if exit {
        tracing::info!("{line} (at exit)");
    } else if last.as_ref() != Some(&line) {
        tracing::info!("{line}");
    }
    *last = Some(line);
}

/// `LARP_NO_VIGNETTE=1`: which listed composite programs were matched and
/// patched this run, and how many listed ones were never seen
/// (`larp_shader::emit::no_vignette_summary`): a line when that changes
/// (checked every 20 s) and at exit. Started at the first translation asked
/// for, once; off: nothing.
fn vignette_report_start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    if !larp_shader::emit::no_vignette() {
        return;
    }
    tracing::info!(
        "no vignette (LARP_NO_VIGNETTE=1): the composite pass's edge darkening is left out of 12 listed programs; \
         a line when the matched set changes, and at exit"
    );
    crate::stall::on_exit(|| vignette_report_line(true));
    let spawned = std::thread::Builder::new().name("larp-vignette-report".into()).spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            vignette_report_line(false);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "no vignette: the report thread was not started (line at exit only)");
    }
}

/// The vignette line: when it changed since the last, or at exit.
fn vignette_report_line(exit: bool) {
    static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let Some(line) = larp_shader::emit::no_vignette_summary() else { return };
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if exit {
        tracing::info!("{line} (at exit)");
    } else if last.as_ref() != Some(&line) {
        tracing::info!("{line}");
    }
    *last = Some(line);
}

/// The cache entry's converter: the build, host wave mode, diagnostics mark,
/// rules and container in ([`KEYED`] bytes before the container), the encoded
/// translation out. `made` has the translation where one was made: a miss.
struct Translate<F> {
    /// The converter's name: the translation or its quad mask variant.
    id: &'static str,
    translate: F,
    made: Mutex<Option<HostShader>>,
}

/// The version of the entries: raised, every player builds every shader again.
/// Version 1 did not distinguish translations made for 32-lane hosts.
const ENTRY: u32 = 3;

impl<F: Fn(&[u8]) -> Result<HostShader, String> + Send + Sync> Converter for Translate<F> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        ENTRY
    }
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        let shader = (self.translate)(&input[KEYED..]).map_err(anyhow::Error::msg)?;
        let _zone = larp_tracy::zone!("shader cache: encode");
        let entry = encode(&shader);
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) = Some(shader);
        Ok(entry)
    }
}

/// The key's bytes before the container: the build, the host wave mode, the
/// diagnostics mark and the rules.
const KEYED: usize = 32 + 1 + 1 + 32;

/// `diagnostics`: whether this build's translation of the container is one a
/// build without the diagnostics feature does not make
/// (`larp_shader::emit::differs_by_diagnostics`). Only those entries are
/// kept apart: every other translation is the same in both builds, which
/// share them. `rules`: the digest of the rules by hash that apply to the
/// container's program (`larp_shader::emit::rules_for`).
fn cached(
    cache: &Cache,
    id: &'static str,
    build: &[u8; 32],
    wave32: bool,
    diagnostics: bool,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let input = [&build[..], &[u8::from(wave32)], &[u8::from(diagnostics)], &rules[..], container].concat();
    debug_assert_eq!(input.len(), KEYED + container.len());
    let converter = Translate {
        id,
        translate,
        made: Mutex::new(None),
    };
    for _ in 0..2 {
        let entry = cache.get_or_convert(&converter, &input);
        let made = converter.made.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(shader) = made {
            MISSES.fetch_add(1, Ordering::Relaxed);
            match entry {
                Ok(path) => tracing::trace!(path = %path.display(), "shader cache: translated and cached"),
                Err(e) => not_kept(&e),
            }
            return Ok(shader);
        }
        let path = entry.map_err(|e| format!("{e:#}"))?;
        let read = {
            let _zone = larp_tracy::zone!("shader cache: read");
            std::fs::read(&path).ok().and_then(|b| decode(&b))
        };
        if let Some(shader) = read {
            HITS.fetch_add(1, Ordering::Relaxed);
            tracing::trace!(path = %path.display(), "shader cache: from the cache");
            return Ok(shader);
        }
        tracing::debug!(path = %path.display(), "shader cache: entry unreadable, translated again");
        let _ = std::fs::remove_file(&path);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    (converter.translate)(container)
}

/// Said once: the game goes on, and the next start translates again what could not be written.
fn not_kept(why: &anyhow::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!("shader cache: a translated shader could not be kept, so the next start makes it again: {why:#}");
    }
}

const MAGIC: &[u8; 4] = b"VSH2";
const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

/// Little-endian words and length-prefixed lists.
fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings.into_iter().chain(s.swap_stops) {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    out
}

fn decode(bytes: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let swap_stops = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        swap_stops,
        constant_reads,
        slot_views,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shader with something in every list.
    fn shader() -> HostShader {
        HostShader {
            stage: HwStage::Ps,
            dxil: vec![1, 2, 3, 4, 5],
            user_data: vec![UserData { index: 1, slot: 2, root: RootType::Table, dword: 3 }],
            samplers: vec![[1, 2, 3, 4]],
            static_samplers: vec![StaticSampler {
                filter: 1,
                address: [2, 3, 4],
                mip_lod_bias: -0.5,
                max_anisotropy: 16,
                comparison: 5,
                border: 6,
                min_lod: 0.25,
                max_lod: 12.0,
            }],
            root_cbvs: vec![1, 2],
            root_srvs: vec![3],
            root_uavs: vec![4, 5, 6],
            root_indexed_views: vec![RootIndexedView {
                table_slot: 1,
                constant_slot: 2,
                constant_dword: 3,
                byte_offset: 4,
                shift: 5,
            }],
            half_views: vec![(7, 8)],
            half_accesses: 9,
            lds_meetings: [10, 11],
            swap_stops: [12, 13],
            constant_reads: vec![(1, 2, 3, 4)],
            slot_views: vec![(5, 6)],
        }
    }

    fn cache(name: &str) -> (PathBuf, Cache) {
        let dir = std::env::temp_dir().join(format!("larp-shader-cache-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (dir.clone(), Cache::open(dir).unwrap())
    }

    fn ask(cache: &Cache, translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync) -> Result<HostShader, String> {
        cached(cache, "test.dxil", &[1; 32], false, false, &[2; 32], b"container", translate)
    }

    #[test]
    fn a_translation_is_kept_and_reads_back_the_same() {
        let (dir, cache) = cache("kept");
        assert_eq!(ask(&cache, |_| Ok(shader())).unwrap(), shader());
        assert_eq!(ask(&cache, |_| Err("translated again".into())).unwrap(), shader());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A full disk, or a folder that takes no files: the game goes on without the cache.
    #[test]
    fn a_translation_that_cannot_be_kept_is_used_all_the_same() {
        let (dir, cache) = cache("unwritable");
        // A file where each of the cache's folders would go.
        for n in 0..=255u8 {
            std::fs::write(dir.join(format!("{n:02x}")), b"in the way").unwrap();
        }
        let times = AtomicU64::new(0);
        let shader_of = |_: &[u8]| {
            times.fetch_add(1, Ordering::Relaxed);
            Ok(shader())
        };
        assert_eq!(ask(&cache, shader_of).unwrap(), shader());
        assert_eq!(times.load(Ordering::Relaxed), 1, "translated once, not again for the cache's sake");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Another encoding under the same version would be read as this one from a player's cache.
    #[test]
    fn the_entries_are_encoded_as_their_version_says() {
        assert_eq!(
            (ENTRY, blake3::hash(&encode(&shader())).to_hex().as_str()),
            (3, "2215bddfef194041299cf687aaf1e270ccd9d2b33812fe0492c5c6612e98330e"),
            "the encoding changed: raise ENTRY, and put both here"
        );
    }

    fn translator(sources: &[&str]) -> String {
        let mut hash = blake3::Hasher::new();
        add_translator(&mut hash, sources);
        hash.finalize().to_hex().to_string()
    }

    /// The key the releases made, by which their players' shaders are found.
    #[test]
    fn a_translator_as_released_has_the_key_of_the_releases() {
        let sources = larp_shader::sources();
        let windows: Vec<String> = sources.iter().map(|s| s.replace("\r\n", "\n").replace('\n', "\r\n")).collect();
        let windows: Vec<&str> = windows.iter().map(String::as_str).collect();
        assert_eq!(translator(sources), translator(&windows), "line ends are no change");
        let mut all = blake3::Hasher::new();
        for text in sources {
            let text = text.replace("\r\n", "\n");
            all.update(&(text.len() as u64).to_le_bytes());
            all.update(text.as_bytes());
        }
        // After a change to the translator there is no such key to keep.
        if all.finalize().to_hex().as_str() == RELEASED {
            assert_eq!(translator(sources), "dcc9693289fc652f2860b80552d0a63ee8dd6ef47ca7c5c0ed76307e486a0509");
        }
    }

    #[test]
    fn a_comment_in_a_changed_translator_is_no_other_translator() {
        let changed = ["fn a() -> u32 {\n    1\n}\n", "fn b() {}\n"];
        let said = ["/// One.\nfn a() -> u32 {\n    1 // why\n}\n", "\nfn b() {}\n"];
        let other = ["fn a() -> u32 {\n    2\n}\n", "fn b() {}\n"];
        assert_eq!(translator(&changed), translator(&said));
        assert_ne!(translator(&changed), translator(&other));
    }

    #[test]
    fn a_shader_that_does_not_translate_says_why() {
        let (dir, cache) = cache("fails");
        let e = ask(&cache, |_| Err("no such opcode".into())).unwrap_err();
        assert!(e.contains("no such opcode"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
