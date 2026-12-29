//! Experimental NVIDIA Reflex 2 Frame Warp (`nvngx_latewarp.dll`, NGX Feature ID 15).
//!
//! LNX-xsp `LNX_FRAME_WARP=1` (menu: Frame warp): taken from VIctory Bogdy
//! (GPL-3.0-only; its axis calibrator from chasmlol/reflex2-framewarp-reshade),
//! wired to the frames shown without frame generation only. Needs NVIDIA's
//! `nvngx_latewarp.dll`, which is not shipped.
//!
//! The look latch and pad polls publish coherent watermarks. At presentation,
//! estimate only the motion newer than the rendered view, with a radial angle
//! budget and an orbit inferred from recent camera positions. Keep UI unwarped.

#![allow(dead_code)] // the frame generation paths and the overlay's rows are not wired

use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::dlssfg::View;
use crate::host::Host;

mod edges;
pub(crate) mod field;
mod margin;
mod steady;

/// NVIDIA NGX Feature ID 15 (`NVSDK_NGX_Feature_Reserved15` = Reflex 2 Latewarp).
const NGX_FEATURE_LATEWARP: i32 = 15;

/// Selection mode (`settings.ini` `frame_warp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    /// Disabled (default): zero overhead.
    Off = 0,
    /// Enabled: NVIDIA Reflex 2 Frame Warp (`nvngx_latewarp.dll`, NGX Feature 15).
    On = 1,
}

impl Mode {
    pub fn from_u8(v: u8) -> Self {
        if v == 0 { Self::Off } else { Self::On }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" | "disabled" | "default" => Some(Self::Off),
            "1" | "on" | "true" | "yes" | "enabled" | "auto" | "nvidia" | "reflex2" | "reflex 2"
            | "latewarp" | "ngx" => Some(Self::On),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "Reflex 2",
        }
    }
}

/// Active mode (off until selected in settings.ini).
static MODE: AtomicU8 = AtomicU8::new(Mode::Off as u8);
static ENV_INIT: OnceLock<CameraTuning> = OnceLock::new();

// Adapted from tomk134/vodka-fw v0.7.0-fw4 (02792df, GPL-3.0-or-later).
// Both controls apply to prediction only. Keep training on the full observed motion.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraTuning {
    orbit: f64,
    stick_pitch: f64,
    /// The prediction of [`steady`].
    steady: bool,
}

impl CameraTuning {
    /// Without `orbit` the camera turns in place, or orbits in full with `LNX_FRAME_WARP_HOLES=0`
    /// ([`one_outline`]).
    fn parse(orbit: Option<&str>, stick_pitch: Option<&str>, one_outline: bool) -> Self {
        fn fraction(value: Option<&str>, unset: f64) -> f64 {
            value
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map_or(unset, |v| v.clamp(0.0, 1.0))
        }
        Self { orbit: fraction(orbit, if one_outline { 0.0 } else { 1.0 }), stick_pitch: fraction(stick_pitch, 1.0), steady: false }
    }
}

/// `LNX_FRAME_WARP_HOLES=0` turns off what keeps the warped picture from showing things twice:
///
/// - The camera is turned in place, not moved around the character. Moved, near things shift by
///   another amount than what is behind them, and the model fills the gap that opens beside them
///   with their own pixels: an arm's outline stands there twice, a turn's width apart (seen with
///   coordinates as colours, `ngx_tests`). Turned in place everything shifts alike and no gap
///   opens. `LNX_FRAME_WARP_ORBIT=0..1` still brings the movement back in part or whole.
/// - The strip along the border that the turn brings in is filled ([`edges`]).
fn one_outline() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_FRAME_WARP_HOLES").map_or(true, |v| v.trim() != "0"))
}

/// Tunables (initialized once from `LNX_FRAME_WARP_*`, live-updatable).
static WITH_FG: AtomicBool = AtomicBool::new(false);
/// Default 1.9 deg keeps `nvngx_latewarp.dll` on its clean single-pass gather kernel (<2.0 deg).
static MAX_DEG_BITS: AtomicU32 = AtomicU32::new(1.9f32.to_bits());
static INPUT_DELAY_MS_BITS: AtomicU32 = AtomicU32::new(0.0f32.to_bits());

/// Lock states:
/// - `BLOCK_LOCKED`: set by `mouselook` when `LookInputBlock` locks camera look (cutscenes/minigames).
/// - `MENU_LOCKED`: set by `gameinput` while F10 settings menu or startup pipeline hold is active.
static BLOCK_LOCKED: AtomicBool = AtomicBool::new(false);
static MENU_LOCKED: AtomicBool = AtomicBool::new(false);
static FIRST_PERSON: AtomicBool = AtomicBool::new(false);
static VEHICLE: AtomicBool = AtomicBool::new(false);
static TRACE: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn set_vehicle(on: bool) {
    VEHICLE.store(on, Ordering::Relaxed);
}

#[inline]
fn look_locked() -> bool {
    BLOCK_LOCKED.load(Ordering::Acquire) || MENU_LOCKED.load(Ordering::Acquire)
}

/// Live telemetry counters (lock-free reads for expanded F9 overlay & F10 status).
static LAST_GPU_US: AtomicU32 = AtomicU32::new(0);
static LAST_AGE_MS_X10: AtomicU32 = AtomicU32::new(0);
static LAST_WARP_DEG_X100: AtomicU32 = AtomicU32::new(0);
/// `0` = idle/armed, `1` = NVIDIA Reflex 2 (NGX) active.
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(0);
static TRUSTED_NOW: AtomicBool = AtomicBool::new(false);
static WARPED_FRAMES: AtomicU64 = AtomicU64::new(0);
static SKIPPED_FRAMES: AtomicU64 = AtomicU64::new(0);

/// Why a present showed the picture as it was rendered, not warped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Miss {
    /// Frames are generated: warping one and not the others shows two.
    FrameGeneration = 0,
    /// DLSS neural rendering has the frame's inputs.
    NeuralRendering,
    /// No upscaler dispatch was submitted since the present before.
    NoDispatch,
    /// The dispatch's camera was not read, or is not the dispatch's.
    NoCamera,
    /// The frame is read back (a saved or listed frame).
    SavedFrame,
    /// The picture is not of the window's size.
    Scaled,
    /// Nothing to turn by, for longer than [`STILL_PRESENTS`].
    Still,
    /// NVIDIA's model is not there, or failed.
    NoModel,
    /// A texture was not made, or this frame's warp was refused.
    Refused,
}

const MISSES: [&str; 9] = [
    "frame generation",
    "neural rendering",
    "no dispatch",
    "no camera",
    "saved frame",
    "scaled picture",
    "no turn",
    "no model",
    "refused",
];

/// What the presents showed since the last telemetry line.
#[derive(Clone, Debug, Default, PartialEq)]
struct Tally {
    presents: u64,
    warped: u64,
    missed: [u64; MISSES.len()],
    /// Presents warped after one that was not, or the other way round.
    switched: u64,
    /// The most the turn applied changed from one present to the next,
    /// degrees (none applied: 0). A jump here is what the eye sees doubled.
    largest_step: f64,
    /// Presents with no plane of the title's over the picture: its HUD, if
    /// there is one, is in the picture and is warped with it.
    no_plane: u64,
    /// The present before: warped, and by how much.
    last: Option<(bool, f64)>,
}

impl Tally {
    fn add(&mut self, miss: Option<Miss>, turn_deg: f64, plane: bool) {
        self.presents += 1;
        self.no_plane += u64::from(!plane);
        match miss {
            Some(why) => self.missed[why as usize] += 1,
            None => self.warped += 1,
        }
        let now = (miss.is_none(), if miss.is_none() { turn_deg } else { 0.0 });
        if let Some(before) = self.last.replace(now) {
            self.switched += u64::from(before.0 != now.0);
            self.largest_step = self.largest_step.max((before.1 - now.1).abs());
        }
    }

    /// The counts for the line, then from zero; the last present is kept.
    fn take(&mut self) -> Tally {
        let last = self.last;
        std::mem::replace(self, Tally { last, ..Tally::default() })
    }

    /// The presents not warped, by reason ("none": all were).
    fn reasons(&self) -> String {
        let said: Vec<String> =
            MISSES.iter().zip(self.missed).filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name} {n}")).collect();
        if said.is_empty() { "none".to_owned() } else { said.join(", ") }
    }
}

/// Dispatches another took the place of before a present took them: with
/// one a frame, the present before warped by no inputs, or by the next
/// frame's.
static REPLACED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn dispatch_replaced() {
    if active() {
        REPLACED.fetch_add(1, Ordering::Relaxed);
    }
}

/// A present was recorded: warped (`None`), or why not. The telemetry line
/// comes from here, every 5 s, whether frames are warped or not.
pub(crate) fn presented(miss: Option<Miss>, plane: bool) {
    static TALLY: Mutex<(Option<Instant>, Tally)> = Mutex::new((
        None,
        Tally { presents: 0, warped: 0, missed: [0; MISSES.len()], switched: 0, largest_step: 0.0, no_plane: 0, last: None },
    ));
    const EVERY: std::time::Duration = std::time::Duration::from_secs(5);
    let mut held = TALLY.lock().unwrap_or_else(|e| e.into_inner());
    let (since, tally) = &mut *held;
    tally.add(miss, f64::from(LAST_WARP_DEG_X100.load(Ordering::Relaxed)) / 100.0, plane);
    if since.get_or_insert_with(Instant::now).elapsed() < EVERY {
        return;
    }
    *since = Some(Instant::now());
    let t = tally.take();
    drop(held);
    let [drawn, shaken] = POSE.lock().unwrap_or_else(|e| e.into_inner()).shake.take();
    tracing::info!(
        gpu_us = LAST_GPU_US.load(Ordering::Relaxed),
        age_ms = format_args!("{:.1}", f64::from(LAST_AGE_MS_X10.load(Ordering::Relaxed)) / 10.0),
        warp_deg = format_args!("{:.2}", f64::from(LAST_WARP_DEG_X100.load(Ordering::Relaxed)) / 100.0),
        warped = WARPED_FRAMES.load(Ordering::Relaxed),
        first_person = FIRST_PERSON.load(Ordering::Relaxed),
        "frame warp (Reflex 2): telemetry; since the last line: presents {}, warped {}, not warped by reason: {}; \
         switched between the two {} times, largest change of the turn between two presents {:.2} deg; dispatches \
         replaced before a present {}; presents without a plane over the picture {}; unevenness of the camera's \
         turn from picture to picture: drawn {:.3} deg, shown {:.3} deg",
        t.presents,
        t.warped,
        t.reasons(),
        t.switched,
        t.largest_step,
        REPLACED.swap(0, Ordering::Relaxed),
        t.no_plane,
        drawn,
        shaken,
    );
}

/// The least turn worth a warp of its own, degrees (under a pixel).
const LEAST_TURN_DEG: f64 = 0.02;
/// Presents still warped, by next to nothing, after the last real turn. The
/// turn falls under [`LEAST_TURN_DEG`] and back many times a second in
/// slow aim, and the warped picture is resampled where the plain one is not:
/// changing between them each time shows as a shimmer.
const STILL_PRESENTS: u32 = 30;
/// Presents in a row with less than [`LEAST_TURN_DEG`].
static STILL: AtomicU32 = AtomicU32::new(STILL_PRESENTS);

/// The still presents in a row after one with `turn_deg`, `before` it; and
/// whether that present is warped.
fn still_after(before: u32, turn_deg: f64) -> (u32, bool) {
    if turn_deg >= LEAST_TURN_DEG {
        (0, true)
    } else {
        let still = before.saturating_add(1);
        (still, still <= STILL_PRESENTS)
    }
}

/// Initializes optional tuning overrides from `LNX_FRAME_WARP*` environment variables once.
pub fn init_from_env() {
    camera_tuning();
}

fn camera_tuning() -> &'static CameraTuning {
    ENV_INIT.get_or_init(|| {
        if std::env::var("LNX_FRAME_WARP").ok().as_deref().and_then(Mode::parse) == Some(Mode::On) {
            MODE.store(Mode::On as u8, Ordering::Release);
        }
        TRACE.store(std::env::var("LNX_FRAME_WARP_TRACE").as_deref() == Ok("1"), Ordering::Relaxed);
        if let Ok(v) = std::env::var("LNX_FRAME_WARP_WITH_FG") {
            let on = matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes");
            WITH_FG.store(on, Ordering::Relaxed);
        }
        if let Ok(v) = std::env::var("LNX_FRAME_WARP_MAX_DEG")
            && let Ok(deg) = v.trim().parse::<f32>()
            && deg.is_finite()
        {
            MAX_DEG_BITS.store(deg.clamp(0.5, 15.0).to_bits(), Ordering::Relaxed);
        }
        if let Ok(v) = std::env::var("LNX_FRAME_WARP_INPUT_DELAY_MS")
            && let Ok(ms) = v.trim().parse::<f32>()
            && ms.is_finite()
        {
            INPUT_DELAY_MS_BITS.store(ms.clamp(0.0, 50.0).to_bits(), Ordering::Relaxed);
        }
        let orbit = std::env::var("LNX_FRAME_WARP_ORBIT").ok();
        let pitch = std::env::var("LNX_FRAME_WARP_PITCH").ok();
        let tuning = CameraTuning { steady: steady::on(), ..CameraTuning::parse(orbit.as_deref(), pitch.as_deref(), one_outline()) };
        if orbit.is_some() || pitch.is_some() || !one_outline() {
            tracing::info!(orbit = tuning.orbit, stick_pitch = tuning.stick_pitch, "frame warp: camera tuning");
        }
        tuning
    })
}

/// Selected only by the manual frame_warp entry in settings.ini.
pub fn set_mode(mode: Mode) {
    init_from_env();
    let prev = MODE.swap(mode as u8, Ordering::AcqRel);
    if prev != mode as u8 {
        GENERATION.fetch_add(1, Ordering::AcqRel);
        tracing::info!(mode = mode.label(), "frame warp: mode changed");
        if mode == Mode::Off {
            ACTIVE_BACKEND.store(0, Ordering::Relaxed);
            TRUSTED_NOW.store(false, Ordering::Relaxed);
        }
    }
}

/// Current Frame Warp mode.
#[inline]
pub fn mode() -> Mode {
    init_from_env();
    Mode::from_u8(MODE.load(Ordering::Relaxed))
}

/// Fast-path check: true when Reflex 2 Frame Warp is enabled.
#[inline]
pub fn active() -> bool {
    MODE.load(Ordering::Relaxed) != Mode::Off as u8
}

/// Whether `dlssfg::dispatched` should capture depth + camera inputs for Frame Warp.
#[inline]
pub(crate) fn wants_inputs() -> bool {
    active()
}

/// Whether Frame Warp should also warp the HUDless frame when DLSS FG / MFG is on.
#[inline]
pub(crate) fn with_fg_active() -> bool {
    active() && WITH_FG.load(Ordering::Relaxed)
}

/// The optional field describes a rotation around the eye. A translated
/// view needs depth-dependent disocclusion handling and cannot use it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WarpPath {
    Direct,
    FrameGeneration,
    RotationField,
}

impl WarpPath {
    pub(crate) fn for_generation(field: bool, refused: bool) -> Option<Self> {
        match (field, refused) {
            (false, _) => Some(Self::FrameGeneration),
            (true, false) => Some(Self::RotationField),
            (true, true) => None,
        }
    }

    fn radius(self, radius: f64) -> f64 {
        if self == Self::RotationField { 0.0 } else { radius }
    }
}

pub(crate) fn generation_path(refused: bool) -> Option<WarpPath> {
    static FIELD: OnceLock<bool> = OnceLock::new();
    if !with_fg_active() {
        return None;
    }
    let field = *FIELD.get_or_init(|| std::env::var("LNX_FRAME_WARP_FG_FIELD").is_ok_and(|v| v.trim() == "1"));
    WarpPath::for_generation(field, refused)
}

fn margin_pixels(value: Option<&str>) -> u32 {
    // Explicit output pixels per edge, aligned to whole compute groups.
    value.and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0).min(256) / 8 * 8
}

fn edge_pad() -> u32 {
    static PAD: OnceLock<u32> = OnceLock::new();
    *PAD.get_or_init(|| margin_pixels(std::env::var("LNX_FRAME_WARP_EDGE_PAD").ok().as_deref()))
}

/// Snapshot of live Reflex 2 Frame Warp metrics for the expanded F9 overlay.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OverlayStats {
    /// `0` = armed/idle, `1` = NVIDIA Reflex 2 (NGX).
    pub(crate) backend: u8,
    pub(crate) missing_dll: bool,
    pub(crate) trusted: bool,
    pub(crate) gpu_us: u64,
    pub(crate) age_ms: f32,
    pub(crate) warp_deg: f32,
    pub(crate) warped_frames: u64,
}

/// Lock-free live snapshot for the expanded overlay (`None` when Frame Warp is Off).
#[inline]
pub(crate) fn overlay_stats() -> Option<OverlayStats> {
    if !active() {
        return None;
    }
    let backend = ACTIVE_BACKEND.load(Ordering::Relaxed);
    let missing_dll = backend == 0 && latewarp_dll_path().is_none();
    Some(OverlayStats {
        backend,
        missing_dll,
        trusted: TRUSTED_NOW.load(Ordering::Relaxed),
        gpu_us: u64::from(LAST_GPU_US.load(Ordering::Relaxed)),
        age_ms: LAST_AGE_MS_X10.load(Ordering::Relaxed) as f32 / 10.0,
        warp_deg: LAST_WARP_DEG_X100.load(Ordering::Relaxed) as f32 / 100.0,
        warped_frames: WARPED_FRAMES.load(Ordering::Relaxed),
    })
}

/// Live status string for the in-game F10 menu.
pub fn status() -> String {
    if !active() {
        return String::new();
    }
    if ACTIVE_BACKEND.load(Ordering::Relaxed) == 0 && latewarp_dll_path().is_none() {
        return "nvngx_latewarp.dll not found (place in dlss/ or streamline/)".to_owned();
    }
    if !TRUSTED_NOW.load(Ordering::Relaxed) {
        return "NVIDIA Reflex 2 (calibrating camera...)".to_owned();
    }
    let gpu_us = LAST_GPU_US.load(Ordering::Relaxed);
    let age = LAST_AGE_MS_X10.load(Ordering::Relaxed) as f32 / 10.0;
    let deg = LAST_WARP_DEG_X100.load(Ordering::Relaxed) as f32 / 100.0;
    if gpu_us > 0 {
        format!("NVIDIA Reflex 2 (NGX) | {gpu_us} us GPU | input age {age:.1} ms | {deg:.2} deg")
    } else {
        "NVIDIA Reflex 2 (NGX)".to_owned()
    }
}

// ============================================================================
// 1. Live Raw Mouse + Controller Input Tracker & Online Camera Calibration
// ============================================================================

/// Fixed-point scale for integrated controller stick units (`sx * dt`, 1e-6 precision).
const STICK_SCALE: f64 = 1_000_000.0;

/// Monotonic cumulative shaped right-stick integral (`sx * dt`, `sy * dt` * `STICK_SCALE`).
static LIVE_STICK_X: AtomicI64 = AtomicI64::new(0);
static LIVE_STICK_Y: AtomicI64 = AtomicI64::new(0);

static EPOCH: OnceLock<Instant> = OnceLock::new();

#[inline]
fn now_ns() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Snapshot of consumed raw mouse + stick totals captured right beside a frame's
/// camera in `dlssfg::dispatched()`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ConsumedInput {
    mouse_ts: u64,
    stick_ts: u64,
    scale: [f64; 2],
    generation: u64,
    first: bool,
    vehicle: bool,
    frame_ns: u64,
    pub(crate) mouse_x: i64,
    pub(crate) mouse_y: i64,
    pub(crate) stick_x: i64,
    pub(crate) stick_y: i64,
}

/// The title's update thread hands a frame over to be drawn: the input its
/// look has read so far is that frame's.
pub(crate) fn frame_built() {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        tracker.built = Some(tracker.consumed_now());
    }
}

/// The title's render thread begins the frame last handed over.
pub(crate) fn frame_begun() {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        tracker.drawing = tracker.built.take();
    }
}

/// The input the frame being drawn was made from, at its viewport's capture.
/// Not what the look has read by now: the update thread may already be in
/// the next frame, and that input beside this frame's camera makes the turn
/// still to come one whole frame too small, now and then. Without the
/// title's frame hooks it is what the look has read by now.
pub(crate) fn snapshot_consumed() -> ConsumedInput {
    if !active() {
        return ConsumedInput::default();
    }
    let tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    ConsumedInput { frame_ns: now_ns(), ..tracker.drawing.unwrap_or_else(|| tracker.consumed_now()) }
}

/// Called from `bogdy-hle::mouselook`'s dedicated raw-input thread on every `WM_INPUT`
/// mouse motion event while the mouse is captured and look is unlocked.
#[inline]
pub fn record_mouse_counts(dx: i32, dy: i32) {
    if !active() || (dx == 0 && dy == 0) || look_locked() {
        return;
    }
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    let (x, y) = tracker.live_mouse;
    tracker.push_mouse(now_ns(), x + i64::from(dx), y + i64::from(dy));
}

pub fn mark_input_consumed(scale: [f32; 2]) {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        tracker.consumed.scale = scale.map(f64::from);
        tracker.consume_mouse(now_ns());
    }
}

pub fn discard_mouse() {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        if tracker.live_mouse != (tracker.consumed.mouse_x, tracker.consumed.mouse_y) {
            tracker.consume_mouse(now_ns());
            GENERATION.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// For when the title locks camera look (a cutscene, a minigame). Not called in LNX-xsp yet:
/// the look block's lock fields need checking in the game first.
#[inline]
pub fn set_look_locked(locked: bool) {
    if BLOCK_LOCKED.swap(locked, Ordering::AcqRel) != locked {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// Called from `bogdy-hle::modules::gameinput` while F10 settings menu or startup hold is active.
#[inline]
pub fn set_menu_locked(locked: bool) {
    if MENU_LOCKED.swap(locked, Ordering::AcqRel) != locked {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// Called from `bogdy-hle::firstperson` when switching between 1st-person and 3rd-person.
#[inline]
pub fn set_first_person(on: bool) {
    FIRST_PERSON.store(on, Ordering::Relaxed);
}

/// Called from `bogdy-hle::modules::gameinput` whenever a real controller state
/// is polled (`rx`, `ry` in `-1.0..=1.0`, up positive).
pub fn record_stick(rx: f32, ry: f32) {
    if !active() || look_locked() {
        return;
    }
    let ts = now_ns();
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    let (sx, sy) = tracker.integrate_stick(ts, rx, ry);
    tracker.consumed.stick_x = sx;
    tracker.consumed.stick_y = sy;
    tracker.consumed.stick_ts = ts;
}

/// Radial deadzone + gentle quadratic curve for analog stick input.
fn stick_curve(rx: f32, ry: f32) -> (f64, f64) {
    const DEADZONE: f64 = 0.12;
    let x = f64::from(rx);
    let y = f64::from(ry);
    let mag = (x * x + y * y).sqrt();
    if mag <= DEADZONE || !mag.is_finite() {
        return (0.0, 0.0);
    }
    let norm = ((mag - DEADZONE) / (1.0 - DEADZONE)).min(1.0);
    let shaped = norm * (0.45 + 0.55 * norm);
    let scale = shaped / mag;
    (x * scale, y * scale)
}

/// Median-window online axis calibrator with trust gate (ported code: see
/// docs/CREDITS.md).
const CAL_WINDOW: usize = 15;
const CAL_MIN_SAMPLES: usize = 8;
const TRUST_MOST: i32 = 24;
const TRUST_ON: i32 = 10;
const TRUST_CUT: i32 = 3;

#[derive(Clone, Debug)]
pub(crate) struct AxisCalibrator {
    /// Learned radians per input unit (signed: automatically captures axis sign & Y-invert).
    per_unit: f64,
    known: bool,
    window: [f64; CAL_WINDOW],
    count: usize,
    next: usize,
    trust: i32,
    min_delta: f64,
    max_delta: f64,
    min_abs_per_unit: f64,
}

impl AxisCalibrator {
    fn new(min_delta: f64, max_delta: f64, min_abs_per_unit: f64) -> Self {
        Self {
            per_unit: 0.0,
            known: false,
            window: [0.0; CAL_WINDOW],
            count: 0,
            next: 0,
            trust: 0,
            min_delta,
            max_delta,
            min_abs_per_unit,
        }
    }

    #[inline]
    #[cfg(test)]
    pub(crate) fn is_trusted(&self) -> bool {
        self.known && self.trust >= TRUST_ON
    }

    #[inline]
    #[cfg(test)]
    pub(crate) fn per_unit(&self) -> f64 {
        if self.is_trusted() { self.per_unit } else { 0.0 }
    }

    fn reset(&mut self) {
        *self = Self::new(self.min_delta, self.max_delta, self.min_abs_per_unit);
    }

    fn observe_mouse(&mut self, delta: f64, angle: f64, scale: f64, old: f64) {
        if (delta != 0.0 || self.known) && scale.is_finite() && scale.abs() >= self.min_abs_per_unit
            && (!self.known || (scale - old).abs() > 0.04 * old.abs())
        {
            self.reset();
            self.per_unit = scale;
            self.known = true;
            self.trust = 5;
        }
        self.measure(delta, angle);
    }

    fn weighted_scale(&self) -> f64 {
        if !self.known { return 0.0; }
        let weight = (self.trust as f64 / TRUST_ON as f64).clamp(0.0, 1.0);
        self.per_unit * weight * weight * (3.0 - 2.0 * weight)
    }

    /// Updates calibration from one observed frame transition (`delta` input units
    /// produced `angle` radians of camera rotation).
    pub(crate) fn measure(&mut self, delta: f64, angle: f64) {
        if delta.abs() < 1e-9 {
            // Camera turned on its own (cutscene, auto-center, vehicle, smoothing tail).
            if angle.abs() > 0.01 {
                self.trust = (self.trust - TRUST_CUT).max(0);
            }
            return;
        }
        if self.known {
            let told = self.per_unit * delta;
            let off = (angle - told).abs();
            // Tolerance: up to 1.5 units + 20% of predicted turn (allows minor frame jitter
            // while rejecting wrong sensitivity, ADS zoom changes, or heavy 3P lag).
            let tol = (1.5 * self.per_unit.abs()).min(0.0025) + 0.20 * told.abs();
            if off <= tol {
                self.trust = (self.trust + 1).min(TRUST_MOST);
            } else {
                self.trust = (self.trust - TRUST_CUT).max(0);
            }
        }
        if delta.abs() < self.min_delta || delta.abs() > self.max_delta {
            return;
        }
        self.window[self.next] = angle / delta;
        self.next = (self.next + 1) % CAL_WINDOW;
        self.count = (self.count + 1).min(CAL_WINDOW);
        if self.count < CAL_MIN_SAMPLES {
            return;
        }
        let mut sorted = [0.0f64; CAL_WINDOW];
        sorted[..self.count].copy_from_slice(&self.window[..self.count]);
        sorted[..self.count].sort_by(f64::total_cmp);
        let middle = sorted[self.count / 2];
        let agree = sorted[..self.count]
            .iter()
            .filter(|&&v| (v - middle).abs() <= 0.15 * middle.abs())
            .count();
        if middle.abs() >= self.min_abs_per_unit && agree * 10 >= self.count * 6 {
            // A smoothed camera can lag input by several frames. Do not let
            // that transient reverse a known mouse axis or amplify it wildly.
            if self.known && self.min_delta >= 1.0 && !(0.15..=3.0).contains(&(middle / self.per_unit)) {
                return;
            }
            self.per_unit = middle;
            self.known = true;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct MouseSample {
    ts_ns: u64,
    x: i64,
    y: i64,
}

struct PoseTracker {
    tuning: CameraTuning,
    consumed: ConsumedInput,
    /// The input of the frame handed over and not begun, and of the frame
    /// being drawn ([`frame_built`], [`frame_begun`]).
    built: Option<ConsumedInput>,
    drawing: Option<ConsumedInput>,
    live_mouse: (i64, i64),
    correction: [f64; 2],
    orbit: Orbit,
    pace: steady::Pace,
    shake: steady::Shake,
    latest: Option<(View, ConsumedInput)>,
    budget: f64,
    mouse_history: VecDeque<MouseSample>,
    stick_last_ts_ns: u64,
    stick_rx: f32,
    stick_ry: f32,
    /// Online calibrators for raw mouse counts (yaw from dx, pitch from dy).
    mouse_yaw: AxisCalibrator,
    mouse_pitch: AxisCalibrator,
    /// Online calibrators for integrated stick units (`sx*dt`, `sy*dt`).
    stick_yaw: AxisCalibrator,
    stick_pitch: AxisCalibrator,
    /// Previous real rendered camera & its consumed input snapshot.
    prev_view: Option<View>,
    prev_consumed: Option<ConsumedInput>,
}

impl PoseTracker {
    fn new(tuning: CameraTuning) -> Self {
        Self {
            tuning,
            consumed: ConsumedInput::default(),
            built: None,
            drawing: None,
            live_mouse: (0, 0),
            correction: [0.0; 2],
            orbit: Orbit::default(),
            pace: steady::Pace::default(),
            shake: steady::Shake::default(),
            latest: None,
            budget: 0.7,
            mouse_history: VecDeque::with_capacity(512),
            stick_last_ts_ns: 0,
            stick_rx: 0.0,
            stick_ry: 0.0,
            mouse_yaw: AxisCalibrator::new(6.0, 4000.0, 2e-5),
            mouse_pitch: AxisCalibrator::new(6.0, 4000.0, 2e-5),
            stick_yaw: AxisCalibrator::new(0.004, 1.0, 0.25),
            stick_pitch: AxisCalibrator::new(0.004, 1.0, 0.25),
            prev_view: None,
            prev_consumed: None,
        }
    }

    /// What the look has read by now, and how the view is set.
    fn consumed_now(&self) -> ConsumedInput {
        ConsumedInput {
            generation: GENERATION.load(Ordering::Acquire),
            first: FIRST_PERSON.load(Ordering::Relaxed),
            vehicle: VEHICLE.load(Ordering::Relaxed),
            ..self.consumed
        }
    }

    fn consume_mouse(&mut self, ts: u64) {
        (self.consumed.mouse_x, self.consumed.mouse_y) = self.live_mouse;
        self.consumed.mouse_ts = ts;
    }

    fn push_mouse(&mut self, ts_ns: u64, x: i64, y: i64) {
        self.live_mouse = (x, y);
        if self.mouse_history.len() >= 512 {
            self.mouse_history.pop_front();
        }
        self.mouse_history.push_back(MouseSample { ts_ns, x, y });
    }

    fn live_mouse_at(&self, target: u64, base: ConsumedInput) -> (i64, i64) {
        self.mouse_history.iter().rev()
            .find(|s| s.ts_ns <= target && s.ts_ns > base.mouse_ts)
            .map_or((base.mouse_x, base.mouse_y), |s| (s.x, s.y))
    }

    fn integrate_stick(&mut self, ts_ns: u64, rx: f32, ry: f32) -> (i64, i64) {
        let prev_ts = self.stick_last_ts_ns;
        self.stick_last_ts_ns = ts_ns;
        let prev_rx = self.stick_rx;
        let prev_ry = self.stick_ry;
        self.stick_rx = rx;
        self.stick_ry = ry;
        if prev_ts == 0 || ts_ns <= prev_ts {
            return (
                LIVE_STICK_X.load(Ordering::Acquire),
                LIVE_STICK_Y.load(Ordering::Acquire),
            );
        }
        let dt = ((ts_ns - prev_ts) as f64 * 1e-9).min(0.05);
        let (sx, sy) = stick_curve(prev_rx, prev_ry);
        let dx = (sx * dt * STICK_SCALE).round() as i64;
        let dy = (sy * dt * STICK_SCALE).round() as i64;
        let nx = if dx != 0 {
            LIVE_STICK_X.fetch_add(dx, Ordering::AcqRel) + dx
        } else {
            LIVE_STICK_X.load(Ordering::Acquire)
        };
        let ny = if dy != 0 {
            LIVE_STICK_Y.fetch_add(dy, Ordering::AcqRel) + dy
        } else {
            LIVE_STICK_Y.load(Ordering::Acquire)
        };
        (nx, ny)
    }

    fn reset_prediction(&mut self) {
        self.orbit = Orbit::default();
        self.pace = steady::Pace::default();
        self.shake.cut();
        self.correction = [0.0; 2];
        for a in [&mut self.mouse_yaw, &mut self.mouse_pitch, &mut self.stick_yaw, &mut self.stick_pitch] {
            a.reset();
        }
    }

    fn missed_present(&mut self) {
        self.prev_view = None;
        self.prev_consumed = None;
        self.latest = None;
        self.reset_prediction();
    }

    fn predict(&mut self, view: &View, c: ConsumedInput, now: u64, delay: u64, reset: bool) -> Prediction {
        let prev = self.prev_view.zip(self.prev_consumed);
        self.prev_view = Some(*view);
        self.prev_consumed = Some(c);
        let Some((v, p)) = prev else { return Prediction::default() };
        let (yaw, pitch, jump) = observed_camera_delta(&v, view);
        let dt = c.frame_ns.saturating_sub(p.frame_ns);
        if reset || !c.compatible(p) || dt == 0 || dt > 120_000_000
            || yaw.hypot(pitch) > 0.61 || jump > 6.0 || (v.fov - view.fov).abs() > 0.12
            || dot3(axis(&v, 1), axis(view, 1)) < 0.9
        {
            self.reset_prediction();
            return Prediction::default();
        }
        let mouse = [(c.mouse_x - p.mouse_x) as f64, (c.mouse_y - p.mouse_y) as f64];
        let stick = [(c.stick_x - p.stick_x) as f64 / STICK_SCALE, (c.stick_y - p.stick_y) as f64 / STICK_SCALE];
        let observed = [yaw, pitch];
        let error = [yaw - self.correction[0], pitch - self.correction[1]];
        if stick == [0.0; 2] {
            self.mouse_yaw.observe_mouse(mouse[0], yaw, c.scale[0], p.scale[0]);
            self.mouse_pitch.observe_mouse(mouse[1], pitch, c.scale[1], p.scale[1]);
        }
        if mouse == [0.0; 2] {
            self.stick_yaw.measure(stick[0], yaw);
            self.stick_pitch.measure(stick[1], pitch);
        }
        let input_turn = mouse != [0.0; 2] || stick != [0.0; 2];
        if !c.first && !c.vehicle {
            self.orbit.observe(&v, view, input_turn);
        }
        self.pace.frame(observed, stick, c, p, now);
        // Prefer a newer validated viewport if the render thread has advanced.
        // Its consumed watermark replaces the old one for the residual only.
        let newer = self.latest.filter(|(n, b)| {
            let (x, y, d) = observed_camera_delta(view, n);
            delay == 0 && b.compatible(c) && b.frame_ns > c.frame_ns && b.frame_ns <= now
                && b.frame_ns - c.frame_ns < 55_000_000 && (n.fov - view.fov).abs() < 0.015
                && (b.mouse_x != c.mouse_x || b.mouse_y != c.mouse_y || b.stick_x != c.stick_x || b.stick_y != c.stick_y)
                && x.hypot(y) < 0.15 && d < 0.6 && dot3(axis(n, 1), axis(view, 1)) > 0.99
        });
        let (base, b) = newer.unwrap_or((*view, c));
        let (lx, ly, _) = observed_camera_delta(view, &base);
        let (mx, my) = if delay == 0 { self.live_mouse } else { self.live_mouse_at(now.saturating_sub(delay), b) };
        let remaining = [(mx - b.mouse_x) as f64, (my - b.mouse_y) as f64];
        let mut pad = [(self.consumed.stick_x - b.stick_x) as f64 / STICK_SCALE,
                       (self.consumed.stick_y - b.stick_y) as f64 / STICK_SCALE];
        let elapsed = now.saturating_sub(self.stick_last_ts_ns);
        if self.stick_last_ts_ns != 0 && elapsed < 50_000_000 {
            let (sx, sy) = stick_curve(self.stick_rx, self.stick_ry);
            let seconds = elapsed.min(35_000_000) as f64 * 1e-9;
            pad[0] += sx * seconds;
            pad[1] += sy * seconds;
        }
        let use_mouse = remaining != [0.0; 2] || (pad == [0.0; 2]
            && (mouse != [0.0; 2] || (stick == [0.0; 2] && b.mouse_ts >= b.stick_ts)));
        let (axes, units, ts) = if use_mouse {
            ([&self.mouse_yaw, &self.mouse_pitch], remaining, b.mouse_ts)
        } else {
            // Scale both the unconsumed polls and the held stick's extrapolation.
            // The newer viewport's measured pitch (ly) must survive even at zero.
            pad[1] *= self.tuning.stick_pitch;
            ([&self.stick_yaw, &self.stick_pitch], pad, b.stick_ts)
        };
        let mut raw = [lx, ly];
        if ts > 0 && now.saturating_sub(ts) < 100_000_000 {
            let lead = if self.tuning.steady {
                let read = if use_mouse { c.mouse_ts } else { c.stick_ts };
                let turn = use_mouse.then(|| std::array::from_fn(|i| axes[i].weighted_scale() * units[i]));
                let held = stick_curve(self.stick_rx, self.stick_ry);
                let mut lead = self.pace.lead(turn, [held.0, held.1], read, ts, now);
                if !use_mouse {
                    lead[1] *= self.tuning.stick_pitch;
                }
                lead
            } else {
                std::array::from_fn(|i| axes[i].weighted_scale() * units[i])
            };
            for i in 0..2 {
                raw[i] += lead[i];
            }
        }
        // Reduce the spatial budget at longer native frame intervals. Smooth
        // changes to the correction, never the underlying rendered camera.
        let seconds = dt as f64 * 1e-9;
        let response = if c.first { 0.006 } else if c.vehicle { 0.022 } else { 0.013 };
        let alpha = 1.0 - (-seconds / response).exp();
        let time_gain = (0.0167 / seconds).clamp(0.45, 1.0);
        self.budget += (time_gain - self.budget) * 0.2;
        let profile = if c.first { 1.0 } else if c.vehicle { 0.36 } else { 0.68 };
        let zoom = (view.fov as f64 / 0.95).clamp(0.45, 1.0);
        let limit = (f32::from_bits(MAX_DEG_BITS.load(Ordering::Relaxed)) as f64).to_radians()
            * profile * self.budget * zoom;
        let goal = radial_clamp(raw, limit);
        for i in 0..2 {
            let old = self.correction[i];
            let weight = if old * goal[i] < 0.0 || goal[i] == 0.0 { alpha.max(0.88) } else { alpha };
            self.correction[i] += (goal[i] - old) * weight;
        }
        let mag = self.correction[0].hypot(self.correction[1]);
        if mag > limit {
            self.correction = self.correction.map(|x| x * limit / mag);
        }
        let trusted = newer.is_some()
            || [&self.mouse_yaw, &self.mouse_pitch, &self.stick_yaw].iter().any(|a| a.weighted_scale() != 0.0)
            || (self.tuning.stick_pitch > 0.0 && self.stick_pitch.weighted_scale() != 0.0);
        self.shake.shown(observed, self.correction);
        // At zero, rotate in place. orbit_view still limits the resulting shift to 5 cm.
        Prediction { turn: self.correction, radius: self.orbit.effective() * self.tuning.orbit, trusted,
            age_ms: if ts == 0 { 0.0 } else { (now.saturating_sub(ts) as f64 * 1e-6).min(100.0) },
            observed, error, raw, newer: newer.is_some() }
    }
}

impl ConsumedInput {
    fn compatible(self, other: Self) -> bool {
        self.generation == other.generation && self.first == other.first && self.vehicle == other.vehicle
    }
}

pub(crate) fn publish_view(view: Option<View>, c: ConsumedInput) {
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    tracker.latest = view.map(|v| (v, c));
}

/// A submitted miss reached presentation. An abandoned recording or an
/// earlier miss superseded on the same present does not take this path.
pub(crate) fn missed_present() {
    POSE.lock().unwrap_or_else(|e| e.into_inner()).missed_present();
}

#[derive(Default)]
struct Prediction {
    turn: [f64; 2],
    radius: f64,
    age_ms: f64,
    trusted: bool,
    observed: [f64; 2],
    error: [f64; 2],
    raw: [f64; 2],
    newer: bool,
}

fn radial_clamp(turn: [f64; 2], limit: f64) -> [f64; 2] {
    let mag = turn[0].hypot(turn[1]);
    if !mag.is_finite() || mag < 1e-10 { return [0.0; 2]; }
    turn.map(|x| x * soft_clamp(mag, limit) / mag)
}

fn axis(v: &View, row: usize) -> [f64; 3] {
    std::array::from_fn(|i| v.to_world[row][i])
}

// For an orbit around a fixed pivot, position = pivot + radius * camera_back.
// Reject poorly explained translation and inconsistent radius estimates.
#[derive(Default)]
struct Orbit {
    radius: f64,
    confidence: f64,
}

impl Orbit {
    fn observe(&mut self, prev: &View, cur: &View, driven: bool) {
        let back = std::array::from_fn(|i| cur.to_world[2][i] - prev.to_world[2][i]);
        let moved = std::array::from_fn(|i| cur.to_world[3][i] - prev.to_world[3][i]);
        let angle_sq = dot3(back, back);
        if !driven || angle_sq < 0.003_f64.powi(2) {
            if dot3(moved, moved) > 0.0004 { self.confidence *= 0.65; }
            return;
        }
        let r = dot3(moved, back) / angle_sq;
        let residual = std::array::from_fn(|i| moved[i] - r * back[i]);
        if !(0.45..=6.0).contains(&r) || dot3(residual, residual) > 0.12 * dot3(moved, moved) {
            self.confidence *= 0.55;
        } else if self.confidence < 0.05 {
            self.radius = r;
            self.confidence = 0.1;
        } else if (r - self.radius).abs() > 0.35 * self.radius {
            self.confidence *= 0.5;
        } else {
            self.radius += (r - self.radius) * 0.18;
            self.confidence = (self.confidence + 0.14).min(1.0);
        }
    }

    fn effective(&self) -> f64 {
        self.radius * ((self.confidence - 0.25) / 0.75).clamp(0.0, 1.0)
    }
}

static POSE: LazyPose = LazyPose::new();

struct LazyPose(OnceLock<Mutex<PoseTracker>>);
impl LazyPose {
    const fn new() -> Self {
        Self(OnceLock::new())
    }
    fn get(&self) -> &Mutex<PoseTracker> {
        self.0.get_or_init(|| Mutex::new(PoseTracker::new(*camera_tuning())))
    }
    fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, PoseTracker>> {
        self.get().lock()
    }

}

// ============================================================================
// 2. Camera Geometry & Matrix Helpers
// ============================================================================

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn norm3(v: [f64; 3]) -> [f64; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Rodrigues rotation of `v` around unit axis `k` by `angle` radians.
fn rotate_axis(v: [f64; 3], k: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    let kxv = cross3(k, v);
    let kdv = dot3(k, v);
    [
        v[0] * c + kxv[0] * s + k[0] * kdv * (1.0 - c),
        v[1] * c + kxv[1] * s + k[1] * kdv * (1.0 - c),
        v[2] * c + kxv[2] * s + k[2] * kdv * (1.0 - c),
    ]
}

/// Soft-knee clamp so fast flicks saturate smoothly below `limit`.
#[inline]
pub(crate) fn soft_clamp(x: f64, limit: f64) -> f64 {
    if limit <= 0.0 {
        return 0.0;
    }
    let knee = limit * 0.75;
    let a = x.abs();
    if a <= knee {
        x
    } else {
        let excess = a - knee;
        let span = limit - knee;
        let out = knee + span * (excess / (excess + span));
        out.copysign(x)
    }
}

/// Yaw around world Z and pitch from elevation, matching orbit_view.
pub(crate) fn observed_camera_delta(prev: &View, cur: &View) -> (f64, f64, f64) {
    let f_prev = [-prev.to_world[2][0], -prev.to_world[2][1], -prev.to_world[2][2]];
    let f_cur = axis(cur, 2).map(|x| -x);
    let dyaw = (f_prev[1] * f_cur[0] - f_prev[0] * f_cur[1])
        .atan2(f_prev[0] * f_cur[0] + f_prev[1] * f_cur[1]);
    let elevation = |f: [f64; 3]| f[2].atan2(f[0].hypot(f[1]));
    let dpitch = elevation(f_cur) - elevation(f_prev);
    let dx = cur.to_world[3][0] - prev.to_world[3][0];
    let dy = cur.to_world[3][1] - prev.to_world[3][1];
    let dz = cur.to_world[3][2] - prev.to_world[3][2];
    (dyaw, dpitch, (dx * dx + dy * dy + dz * dz).sqrt())
}

/// Builds a target [`View`] rotated from `rendered` by `(yaw_right_rad, pitch_up_rad)`.
#[cfg(test)]
fn build_target_view(rendered: &View, yaw: f64, pitch: f64) -> View {
    orbit_view(rendered, yaw, pitch, 0.0)
}

fn orbit_view(rendered: &View, yaw_right_rad: f64, pitch_up_rad: f64, radius: f64) -> View {
    let right0 = [rendered.to_world[0][0], rendered.to_world[0][1], rendered.to_world[0][2]];
    let back0 = [rendered.to_world[2][0], rendered.to_world[2][1], rendered.to_world[2][2]];
    let fwd0 = [-back0[0], -back0[1], -back0[2]];
    let pos0 = [rendered.to_world[3][0], rendered.to_world[3][1], rendered.to_world[3][2]];

    let w_up = [0.0, 0.0, 1.0]; // Z-up even at steep pitch.
    let yaw_angle = -yaw_right_rad;
    let right1 = norm3(rotate_axis(right0, w_up, yaw_angle));
    let fwd1 = norm3(rotate_axis(fwd0, w_up, yaw_angle));

    let cur_pitch = dot3(fwd1, w_up).clamp(-1.0, 1.0).asin();
    const MAX_PITCH: f64 = 1.48;
    let bound = MAX_PITCH.max(cur_pitch.abs());
    let clamped_dp = (cur_pitch + pitch_up_rad).clamp(-bound, bound) - cur_pitch;

    let fwd2 = norm3(rotate_axis(fwd1, right1, clamped_dp));
    let up2 = norm3(cross3(right1, fwd2));
    let right2 = norm3(cross3(fwd2, up2));
    let back2 = [-fwd2[0], -fwd2[1], -fwd2[2]];

    // Keep the inferred pivot stationary. Bound translation at 5 cm even
    // if a noisy radius estimate coincides with a fast turn.
    let shift = std::array::from_fn(|i| radius * (back2[i] - back0[i]));
    let gain = 0.05 / dot3(shift, shift).sqrt().max(0.05);
    let pos0 = std::array::from_fn(|i| pos0[i] + gain * shift[i]);
    let to_world = [
        [right2[0], right2[1], right2[2], 0.0],
        [up2[0], up2[1], up2[2], 0.0],
        [back2[0], back2[1], back2[2], 0.0],
        [pos0[0], pos0[1], pos0[2], 1.0],
    ];
    let from_world = [
        [right2[0], up2[0], back2[0], 0.0],
        [right2[1], up2[1], back2[1], 0.0],
        [right2[2], up2[2], back2[2], 0.0],
        [-dot3(pos0, right2), -dot3(pos0, up2), -dot3(pos0, back2), 1.0],
    ];
    View {
        to_world,
        from_world,
        to_clip: rendered.to_clip,
        from_clip: rendered.from_clip,
        near: rendered.near,
        far: rendered.far,
        fov: rendered.fov,
        aspect: rendered.aspect,
    }
}

#[inline]
fn to_f32_16(m: &[[f64; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[r * 4 + c] = m[r][c] as f32;
        }
    }
    out
}

// ============================================================================
// 3. NVIDIA Reflex 2 (`nvngx_latewarp.dll`) Discovery & Direct NGX Backend
// ============================================================================

/// Searches standard LARP and NVIDIA NGX folders for `nvngx_latewarp.dll`.
pub fn latewarp_dll_path() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            for var in ["LNX_LATEWARP_PATH", "LARP_DLSS_PATH", "LARP_STREAMLINE_DIR"] {
                if let Ok(val) = std::env::var(var) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        candidates.push(PathBuf::from(trimmed));
                    }
                }
            }
            if let Ok(exe) = std::env::current_exe()
                && let Some(dir) = exe.parent()
            {
                candidates.push(dir.to_path_buf());
                candidates.push(dir.join("dlss"));
                candidates.push(dir.join("streamline"));
            }
            for dir in &candidates {
                let dll = dir.join("nvngx_latewarp.dll");
                if dll.is_file() {
                    return Some(dll);
                }
            }
            let ota_root = Path::new(r"C:\ProgramData\NVIDIA\NGX\models\latewarp");
            if let Some(found) = find_file_recursive(ota_root, "nvngx_latewarp.dll", 4) {
                return Some(found);
            }
            None
        })
        .clone()
}

fn find_file_recursive(dir: &Path, target: &str, max_depth: usize) -> Option<PathBuf> {
    if max_depth == 0 || !dir.is_dir() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(target))
        {
            return Some(p);
        }
        if p.is_dir()
            && let Some(hit) = find_file_recursive(&p, target, max_depth - 1)
        {
            return Some(hit);
        }
    }
    None
}

/// Directory containing `nvngx_latewarp.dll`, used by `dlss::prepare` to add it
/// to NGX's `CommonInfo.PathListInfo`.
pub(crate) fn latewarp_search_dir() -> Option<String> {
    latewarp_dll_path().and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
}

struct NgxLatewarpState {
    params: *mut crate::dlss::Params,
    handle: *mut c_void,
    width: u32,
    height: u32,
    frame_id: u32,
    /// Stable storage for the 4 camera matrices passed by pointer to NGX Evaluate.
    mats: [[f32; 16]; 4],
    failed: bool,
}

// SAFETY: Accessed strictly under `ENGINE` mutex and `dlss::lock()`.
unsafe impl Send for NgxLatewarpState {}

impl NgxLatewarpState {
    fn new() -> Option<Self> {
        // Asked once: without a line here the switch does nothing and says nothing.
        if latewarp_dll_path().is_none() {
            tracing::warn!("frame warp: nvngx_latewarp.dll is not beside the program or in its dlss or streamline folder; nothing is warped");
            return None;
        }
        let Some(ngx) = crate::dlss::ngx() else {
            tracing::warn!("frame warp: NVIDIA's NGX did not start (see the DLSS line at the start); nothing is warped");
            return None;
        };
        let _guard = crate::dlss::lock();
        let mut params = std::ptr::null_mut();
        // SAFETY: NGX core export, writes valid parameter block pointer.
        let r = unsafe { (ngx.allocate)(&mut params) };
        if !crate::dlss::succeeded(r) || params.is_null() {
            tracing::warn!(
                result = format_args!("{r:#x}"),
                "frame warp (Reflex 2): AllocateParameters failed"
            );
            return None;
        }
        tracing::info!(
            dll = %latewarp_dll_path().unwrap_or_default().display(),
            "frame warp: NVIDIA Reflex 2 NGX backend initialized (feature 15, 4-matrix gather path)"
        );
        Some(Self {
            params,
            handle: std::ptr::null_mut(),
            width: 0,
            height: 0,
            frame_id: 0,
            mats: [[0.0; 16]; 4],
            failed: false,
        })
    }

    fn release_feature(&mut self) {
        if !self.handle.is_null()
            && let Some(ngx) = crate::dlss::ngx()
        {
            let _guard = crate::dlss::lock();
            // SAFETY: handle created by `ngx.create`.
            unsafe { (ngx.release)(self.handle) };
        }
        self.handle = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        hudless: &ID3D12Resource,
        depth: &ID3D12Resource,
        output: &ID3D12Resource,
        out_size: [u32; 2],
        depth_size: [u32; 2],
        depth_inverted: bool,
        target: &View,
        rendered: &View,
    ) -> bool {
        if self.failed {
            return false;
        }
        let Some(ngx) = crate::dlss::ngx() else {
            self.failed = true;
            return false;
        };
        let _guard = crate::dlss::lock();
        let map = crate::dlss::Map {
            params: self.params,
            layout: ngx.layout,
        };

        if self.handle.is_null() || self.width != out_size[0] || self.height != out_size[1] {
            if !self.handle.is_null() {
                // SAFETY: caller ensures GPU idle on resize.
                unsafe { (ngx.release)(self.handle) };
                self.handle = std::ptr::null_mut();
            }
            map.set_u32(c"Latewarp.Output.Width", out_size[0]);
            map.set_u32(c"Latewarp.Output.Height", out_size[1]);
            let mut handle = std::ptr::null_mut();
            // SAFETY: valid command list, feature ID 15, live params.
            let r = unsafe {
                (ngx.create)(list.as_raw(), NGX_FEATURE_LATEWARP, self.params, &mut handle)
            };
            if !crate::dlss::succeeded(r) || handle.is_null() {
                tracing::warn!(
                    result = format_args!("{r:#x}"),
                    width = out_size[0],
                    height = out_size[1],
                    "frame warp (Reflex 2): CreateFeature(15) failed"
                );
                self.failed = true;
                return false;
            }
            self.handle = handle;
            self.width = out_size[0];
            self.height = out_size[1];
            tracing::info!(
                width = out_size[0],
                height = out_size[1],
                "frame warp (Reflex 2): NGX feature 15 created"
            );
        }

        // Populate the 4 row-major camera matrices and leave `Latewarp.MatrixBuffer`
        // null so `nvngx_latewarp.dll` selects Kernel D (clean single-pass gather,
        // no scatter holes or blue-noise dither) whenever rotation < 2.0 deg.
        self.mats[0] = to_f32_16(&target.from_world);
        self.mats[1] = to_f32_16(&target.to_clip);
        self.mats[2] = to_f32_16(&rendered.from_world);
        self.mats[3] = to_f32_16(&rendered.to_clip);

        map.set_resource(c"Latewarp.HudlessColor", hudless.as_raw());
        map.set_resource(c"Depth", depth.as_raw());
        map.set_resource(c"Output", output.as_raw());
        map.set_resource(c"Latewarp.Backbuffer", std::ptr::null_mut());
        map.set_resource(c"Latewarp.UIColorAlpha", std::ptr::null_mut());
        map.set_resource(c"MotionVectors", std::ptr::null_mut());
        map.set_resource(c"Latewarp.NoWarpMask", std::ptr::null_mut());
        map.set_resource(c"Latewarp.MatrixBuffer", std::ptr::null_mut());

        map.set_pointer(c"Latewarp.WorldToViewMatrix", self.mats[0].as_ptr().cast_mut().cast());
        map.set_pointer(c"Latewarp.ViewToClipMatrix", self.mats[1].as_ptr().cast_mut().cast());
        map.set_pointer(
            c"Latewarp.PrevRenderedWorldToViewMatrix",
            self.mats[2].as_ptr().cast_mut().cast(),
        );
        map.set_pointer(
            c"Latewarp.PrevRenderedViewToClipMatrix",
            self.mats[3].as_ptr().cast_mut().cast(),
        );

        let set_rect = |bx: &std::ffi::CStr,
                        by: &std::ffi::CStr,
                        bw: &std::ffi::CStr,
                        bh: &std::ffi::CStr,
                        w: u32,
                        h: u32| {
            map.set_u32(bx, 0);
            map.set_u32(by, 0);
            map.set_u32(bw, w);
            map.set_u32(bh, h);
        };
        set_rect(
            c"Latewarp.HudlessColor.Subrect.Base.X",
            c"Latewarp.HudlessColor.Subrect.Base.Y",
            c"Latewarp.HudlessColor.Subrect.Width",
            c"Latewarp.HudlessColor.Subrect.Height",
            out_size[0],
            out_size[1],
        );
        set_rect(
            c"Latewarp.Output.Subrect.Base.X",
            c"Latewarp.Output.Subrect.Base.Y",
            c"Latewarp.Output.Subrect.Width",
            c"Latewarp.Output.Subrect.Height",
            out_size[0],
            out_size[1],
        );
        set_rect(
            c"Latewarp.Depth.Subrect.Base.X",
            c"Latewarp.Depth.Subrect.Base.Y",
            c"Latewarp.Depth.Subrect.Width",
            c"Latewarp.Depth.Subrect.Height",
            depth_size[0],
            depth_size[1],
        );

        map.set_i32(c"Latewarp.DepthInverted", i32::from(depth_inverted));
        map.set_i32(c"Latewarp.IsRenderedFrame", 0);
        map.set_u32(c"Latewarp.EvalFlags", 0);
        map.set_u32(c"Latewarp.UsePremultiplyUIAlpha", 0);
        self.frame_id = self.frame_id.wrapping_add(1);
        map.set_u32(c"Latewarp.FrameID", self.frame_id);

        // SAFETY: inputs in NON_PIXEL_SHADER_RESOURCE, output in UNORDERED_ACCESS,
        // `self.mats` lives throughout the evaluate call.
        let r = unsafe { (ngx.evaluate)(list.as_raw(), self.handle, self.params, std::ptr::null()) };
        if !crate::dlss::succeeded(r) {
            tracing::warn!(
                result = format_args!("{r:#x}"),
                "frame warp (Reflex 2): EvaluateFeature failed"
            );
            self.failed = true;
            return false;
        }
        true
    }
}

impl Drop for NgxLatewarpState {
    fn drop(&mut self) {
        self.release_feature();
        if !self.params.is_null()
            && let Some(ngx) = crate::dlss::ngx()
        {
            let _guard = crate::dlss::lock();
            // SAFETY: params allocated by `ngx.allocate`.
            unsafe { (ngx.destroy)(self.params) };
        }
    }
}

// ============================================================================
// 4. GPU Timestamp Timer & Frame Warp Engine
// ============================================================================

struct GpuTimer {
    heap: ID3D12QueryHeap,
    readback: ID3D12Resource,
    ptr: *const u64,
    freq: u64,
    has_sample: bool,
}

// SAFETY: accessed strictly under `ENGINE` mutex.
unsafe impl Send for GpuTimer {}

impl GpuTimer {
    fn new(host: &Host) -> Option<Self> {
        let freq = host.graphics_timestamp_frequency()?;
        let qdesc = D3D12_QUERY_HEAP_DESC {
            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
            Count: 2,
            NodeMask: 0,
        };
        let mut heap: Option<ID3D12QueryHeap> = None;
        // SAFETY: valid device & query heap desc.
        unsafe { host.device.CreateQueryHeap(&qdesc, &mut heap) }.ok()?;
        let heap = heap?;
        let rheap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_READBACK,
            ..Default::default()
        };
        let rdesc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut readback: Option<ID3D12Resource> = None;
        // SAFETY: plain readback buffer creation & persistent map.
        unsafe {
            host.device.CreateCommittedResource(
                &rheap,
                D3D12_HEAP_FLAG_NONE,
                &rdesc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut readback,
            )
        }
        .ok()?;
        let readback = readback?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let range = D3D12_RANGE { Begin: 0, End: 16 };
        // SAFETY: persistent readback mapping.
        unsafe { readback.Map(0, Some(&range), Some(&mut ptr)) }.ok()?;
        Some(Self {
            heap,
            readback,
            ptr: ptr.cast::<u64>(),
            freq,
            has_sample: false,
        })
    }

    fn read_last_us(&self) -> Option<u32> {
        if !self.has_sample || self.freq == 0 {
            return None;
        }
        // SAFETY: mapped readback buffer holds 2 u64 timestamps.
        let (t0, t1) = unsafe { (*self.ptr, *self.ptr.add(1)) };
        if t1 > t0 {
            let us = ((t1 - t0) as f64 * 1_000_000.0 / self.freq as f64).round() as u32;
            (us <= 50_000).then_some(us)
        } else {
            None
        }
    }

    unsafe fn begin(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
        }
    }

    unsafe fn end(&mut self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResolveQueryData(
                &self.heap,
                D3D12_QUERY_TYPE_TIMESTAMP,
                0,
                2,
                &self.readback,
                0,
            );
        }
        self.has_sample = true;
    }
}

/// Inputs captured from `dlssfg` for a single presenting frame.
pub(crate) struct WarpFrameInputs {
    pub(crate) depth: ID3D12Resource,
    pub(crate) depth_size: [u32; 2],
    pub(crate) depth_inverted: bool,
    pub(crate) reset: bool,
    pub(crate) view: View,
    pub(crate) consumed: ConsumedInput,
}

/// Keep even a rejected warp's recorded resources until this list completes.
#[derive(Default)]
pub(crate) struct WarpWork {
    pub(crate) output: Option<ID3D12Resource>,
    filtered: Option<ID3D12Resource>,
    margin: Option<margin::Hold>,
    edges: Option<edges::Hold>,
}

struct FrameWarpEngine {
    margin: margin::Margin,
    edges: edges::Edges,
    ngx: Option<NgxLatewarpState>,
    ngx_tried: bool,
    output: Option<ID3D12Resource>,
    out_size: [u32; 2],
    out_fmt: DXGI_FORMAT,
    /// The picture with the speckle filter and the exposure drawn on it,
    /// for the warp to read; its size and format. Rests as a render target.
    filtered: Option<(ID3D12Resource, [u32; 2], DXGI_FORMAT)>,
    timer: Option<GpuTimer>,
    frame_counter: u64,
}

// SAFETY: Accessed strictly under `ENGINE` mutex.
unsafe impl Send for FrameWarpEngine {}

impl FrameWarpEngine {
    fn new() -> Self {
        Self {
            margin: margin::Margin::default(),
            edges: edges::Edges::default(),
            ngx: None,
            ngx_tried: false,
            output: None,
            out_size: [0, 0],
            out_fmt: DXGI_FORMAT_UNKNOWN,
            filtered: None,
            timer: None,
            frame_counter: 0,
        }
    }

    fn ensure_output(&mut self, device: &ID3D12Device, size: [u32; 2], fmt: DXGI_FORMAT) -> bool {
        if self.output.is_some() && self.out_size == size && self.out_fmt == fmt {
            return true;
        }
        self.output = None;
        let uav_fmt = uav_compatible_format(fmt);
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: uav_fmt,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut out: Option<ID3D12Resource> = None;
        let slow = crate::slowmake::texture(crate::slowmake::What::FrameGen, &desc); // `LNX_SLOW_MAKE`
        // SAFETY: plain UAV-capable default-heap texture creation.
        if unsafe {
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                None,
                &mut out,
            )
        }
        .is_err()
        {
            return false;
        }
        drop(slow);
        self.output = out;
        self.out_size = size;
        self.out_fmt = fmt;
        true
    }

    /// The texture the filtered picture is drawn into.
    fn filtered(&mut self, device: &ID3D12Device, size: [u32; 2], fmt: DXGI_FORMAT) -> Option<ID3D12Resource> {
        if let Some((texture, _, _)) = self.filtered.as_ref().filter(|(_, s, f)| (*s, *f) == (size, fmt)) {
            return Some(texture.clone());
        }
        self.filtered = None;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: fmt,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        let _slow = crate::slowmake::texture(crate::slowmake::What::FrameGen, &desc); // `LNX_SLOW_MAKE`
        // SAFETY: plain creation of a texture.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, None, &mut made)
        }
        .ok()?;
        self.filtered = made.clone().map(|t| (t, size, fmt));
        made
    }

    fn before_resize(&mut self) {
        self.filtered = None;
        self.margin.before_resize();
        if let Some(ref mut ngx) = self.ngx {
            ngx.release_feature();
        }
        self.output = None;
        self.out_size = [0, 0];
    }
}

static ENGINE: OnceLock<Mutex<FrameWarpEngine>> = OnceLock::new();

/// Releases resolution-dependent Frame Warp textures before swapchain resize.
pub(crate) fn before_resize() {
    // A previously active engine can still own the old size after a toggle.
    if let Some(engine) = ENGINE.get() && let Ok(mut eng) = engine.lock() {
        eng.before_resize();
    }
}

fn uav_compatible_format(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
    match fmt {
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM,
        other => other,
    }
}

fn transition(
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(res) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

/// Records NVIDIA Reflex 2 Frame Warp on `list`, warping the HUDless 3D scene
/// (original layouts restored on exit) into a UAV output
/// texture left in `COPY_SOURCE` for the caller to copy to the swapchain back
/// buffer before HUD/UI compositing. Only a returned target view authorizes
/// using work.output. Retain work through the submission fence on all paths.
///
/// With the speckle filter or an exposure on, they are drawn first and the
/// warp reads that picture: a present that is not warped has them, and the
/// filter knows a lone dot only while it is still one pixel.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_warp(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    shown: &crate::resource::HostTexture,
    out_size: [u32; 2],
    color_fmt: DXGI_FORMAT,
    inputs: &WarpFrameInputs,
    path: WarpPath,
    work: &mut WarpWork,
) -> Result<View, Miss> {
    if mode() == Mode::Off {
        return Err(Miss::NoModel);
    }
    if path != WarpPath::Direct && !WITH_FG.load(Ordering::Relaxed) {
        SKIPPED_FRAMES.fetch_add(1, Ordering::Relaxed);
        return Err(Miss::FrameGeneration);
    }

    let now = now_ns();
    let delay_ns =
        (f32::from_bits(INPUT_DELAY_MS_BITS.load(Ordering::Relaxed)) as f64 * 1_000_000.0) as u64;

    let c = inputs.consumed;
    let pred = {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        let reset = inputs.reset || look_locked() || c.generation != GENERATION.load(Ordering::Acquire)
            || c.first != FIRST_PERSON.load(Ordering::Relaxed) || c.vehicle != VEHICLE.load(Ordering::Relaxed);
        tracker.predict(&inputs.view, c, now, delay_ns, reset)
    };
    TRUSTED_NOW.store(pred.trusted, Ordering::Relaxed);
    let [dyaw, dpitch] = pred.turn;
    let turn_deg = dyaw.hypot(dpitch).to_degrees();
    let age_ms = pred.age_ms;
    LAST_AGE_MS_X10.store((age_ms * 10.0).round() as u32, Ordering::Relaxed);
    LAST_WARP_DEG_X100.store((turn_deg * 100.0).round() as u32, Ordering::Relaxed);
    if TRACE.load(Ordering::Relaxed) {
        tracing::info!(frame_ns = c.frame_ns, mouse_ns = c.mouse_ts, pad_ns = c.stick_ts,
            first = c.first, vehicle = c.vehicle, observed = ?pred.observed, raw = ?pred.raw,
            applied = ?pred.turn, next_frame_residual = ?pred.error, radius = path.radius(pred.radius),
            newer = pred.newer, age_ms, "frame warp: camera trace (radians)");
    }

    let (still, warps) = still_after(STILL.load(Ordering::Relaxed), turn_deg);
    STILL.store(still, Ordering::Relaxed);
    if !warps {
        return Err(Miss::Still);
    }

    let mut eng = ENGINE.get_or_init(|| Mutex::new(FrameWarpEngine::new())).lock().unwrap_or_else(|e| e.into_inner());
    if !eng.ngx_tried {
        eng.ngx_tried = true;
        eng.ngx = NgxLatewarpState::new();
    }
    if eng.ngx.as_ref().is_none_or(|ngx| ngx.failed) {
        return Err(Miss::NoModel);
    }
    if !eng.ensure_output(&host.device, out_size, color_fmt) {
        return Err(Miss::Refused);
    }
    let output = eng.output.as_ref().ok_or(Miss::Refused)?.clone();
    let filtered = if crate::planes::exposure_active() {
        Some(eng.filtered(&host.device, out_size, color_fmt).ok_or(Miss::Refused)?)
    } else {
        None
    };
    work.filtered = filtered.clone();

    let target_view = orbit_view(&inputs.view, dyaw, dpitch, path.radius(pred.radius));
    work.output = Some(output.clone());

    eng.frame_counter = eng.frame_counter.wrapping_add(1);
    if eng.timer.is_none() {
        eng.timer = GpuTimer::new(host);
    }
    if let Some(ref timer) = eng.timer
        && let Some(us) = timer.read_last_us()
    {
        LAST_GPU_US.store(us, Ordering::Relaxed);
    }
    let time_this = eng.frame_counter % 8 == 1 && eng.timer.is_some();

    let hudless_tex = filtered.as_ref().unwrap_or(&shown.texture);
    let (read, unread) = crate::barriers::bracket(shown, crate::barriers::ACCESS_SHADER_RESOURCE);
    crate::barriers::record_textures(list, &read);
    let mut drawn = true;
    if let Some(filtered) = &filtered {
        drawn = crate::planes::record(host, list, filtered, out_size, color_fmt, &shown.texture, color_fmt, false);
        // SAFETY: an open list; our texture, in its state of rest.
        unsafe {
            list.ResourceBarrier(&[transition(
                filtered,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            )]);
        }
    }
    // SAFETY: valid open graphics command list, live resources, states restored before return.
    unsafe {
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);

        if time_this && let Some(ref timer) = eng.timer {
            timer.begin(list);
        }
    }

    let pad = edge_pad();
    let padded = if pad == 0 {
        None
    } else {
        eng.margin.record(host, list, hudless_tex, &output, inputs, &target_view, pad)
    };
    let ok = if !drawn {
        false
    } else if let Some((ok, hold)) = padded {
        work.margin = Some(hold);
        ok
    } else if let Some(ngx) = eng.ngx.as_mut() {
        let ok = ngx.evaluate(
            list,
            hudless_tex,
            &inputs.depth,
            &output,
            out_size,
            inputs.depth_size,
            inputs.depth_inverted,
            &target_view,
            &inputs.view,
        );
        if ok && one_outline() {
            let turned = orbit_view(&inputs.view, dyaw, dpitch, 0.0);
            work.edges = eng.edges.record(&host.device, list, hudless_tex, &output, out_size, color_fmt, &turned, &inputs.view);
        }
        ok
    } else {
        false
    };

    // SAFETY: restore the output to its resting copy state on either result.
    unsafe {
        if time_this && let Some(ref mut timer) = eng.timer {
            timer.end(list);
        }
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        if let Some(filtered) = &filtered {
            list.ResourceBarrier(&[transition(
                filtered,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            )]);
        }
    }
    crate::barriers::record_textures(list, &unread);

    if !ok {
        SKIPPED_FRAMES.fetch_add(1, Ordering::Relaxed);
        return Err(Miss::Refused);
    }

    ACTIVE_BACKEND.store(1, Ordering::Relaxed);
    WARPED_FRAMES.fetch_add(1, Ordering::Relaxed);
    Ok(target_view)
}

#[cfg(test)]
mod present_tests {
    use super::*;

    #[test]
    fn presents_are_counted_by_reason_and_jumps_between_them_seen() {
        let mut t = Tally::default();
        t.add(None, 0.5, true);
        t.add(None, 0.6, true);
        t.add(Some(Miss::NoDispatch), 0.6, true);
        t.add(None, 0.4, false);
        assert_eq!((t.presents, t.warped, t.switched, t.no_plane), (4, 3, 2, 1));
        assert!((t.largest_step - 0.6).abs() < 1e-9, "from 0.6 to a present not warped");
        assert_eq!(t.reasons(), "no dispatch 1");
        let line = t.take();
        assert_eq!(line.presents, 4);
        assert_eq!((t.presents, t.last, t.reasons()), (0, Some((true, 0.4)), "none".to_owned()));
        for why in [Miss::FrameGeneration, Miss::Refused] {
            t.add(Some(why), 0.0, true);
        }
        assert_eq!(t.reasons(), "frame generation 1, refused 1");
    }

    #[test]
    fn a_short_stillness_does_not_change_the_picture() {
        assert_eq!(still_after(STILL_PRESENTS, 0.0), (STILL_PRESENTS + 1, false), "never turned: not warped");
        let (mut still, mut warps) = still_after(u32::MAX, 0.3);
        assert_eq!((still, warps), (0, true));
        for _ in 0..STILL_PRESENTS {
            (still, warps) = still_after(still, 0.01);
            assert!(warps);
        }
        assert!(!still_after(still, 0.01).1);
        assert!(still_after(still, 0.02).1);
    }

    #[test]
    fn a_frame_keeps_its_own_input_while_the_next_one_reads_more() {
        let mut t = PoseTracker::new(CameraTuning { orbit: 1.0, stick_pitch: 1.0, steady: false });
        t.push_mouse(10, 5, 0);
        t.consume_mouse(11);
        t.built = Some(t.consumed_now());
        t.drawing = t.built.take();
        // The update thread is in the next frame before this one's camera is read.
        t.push_mouse(20, 9, 0);
        t.consume_mouse(21);
        assert_eq!(t.drawing.map(|c| (c.mouse_x, c.mouse_ts)), Some((5, 11)));
        assert_eq!(t.consumed_now().mouse_x, 9);
    }
}

#[cfg(test)]
mod camera_tests;

#[cfg(test)]
mod ngx_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experimental_paths_preserve_default_and_reject_failed_fields() {
        assert_eq!(WarpPath::for_generation(false, false), Some(WarpPath::FrameGeneration));
        assert_eq!(WarpPath::for_generation(true, false), Some(WarpPath::RotationField));
        assert_eq!(WarpPath::for_generation(true, true), None);
        assert_eq!(WarpPath::Direct.radius(2.0), 2.0);
        assert_eq!(WarpPath::FrameGeneration.radius(2.0), 2.0);
        assert_eq!(WarpPath::RotationField.radius(2.0), 0.0);
        for value in [None, Some(""), Some("-96"), Some("NaN"), Some("1")] {
            assert_eq!(margin_pixels(value), 0);
        }
        assert_eq!(margin_pixels(Some(" 96 ")), 96);
        assert_eq!(margin_pixels(Some("99")), 96);
        assert_eq!(margin_pixels(Some("1024")), 256);
    }

    pub(super) fn test_view(pos: [f64; 3], yaw_right: f64, pitch_up: f64) -> View {
        let base = View {
            to_world: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, -1.0, 0.0, 0.0],
                [pos[0], pos[1], pos[2], 1.0],
            ],
            from_world: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, -1.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [-pos[0], -pos[2], pos[1], 1.0],
            ],
            to_clip: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.7777778, 0.0, 0.0],
                [0.0, 0.0, 0.0001, -1.0],
                [0.0, 0.0, 0.1, 0.0],
            ],
            from_clip: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.5625, 0.0, 0.0],
                [0.0, 0.0, 0.0, 10.0],
                [0.0, 0.0, -1.0, 0.001],
            ],
            near: 0.1,
            far: 1000.0,
            fov: 1.0,
            aspect: 16.0 / 9.0,
        };
        if yaw_right == 0.0 && pitch_up == 0.0 {
            base
        } else {
            build_target_view(&base, yaw_right, pitch_up)
        }
    }

    #[test]
    fn mode_parser_handles_reflex2_aliases_and_defaults_off() {
        assert_eq!(Mode::parse("off"), Some(Mode::Off));
        assert_eq!(Mode::parse("0"), Some(Mode::Off));
        assert_eq!(Mode::parse("default"), Some(Mode::Off));
        assert_eq!(Mode::parse("on"), Some(Mode::On));
        assert_eq!(Mode::parse("1"), Some(Mode::On));
        assert_eq!(Mode::parse("auto"), Some(Mode::On));
        assert_eq!(Mode::parse("nvidia"), Some(Mode::On));
        assert_eq!(Mode::parse("reflex2"), Some(Mode::On));
        assert_eq!(Mode::parse("bogus"), None);
    }

    #[test]
    fn axis_calibrator_learns_scale_and_gates_trust() {
        let mut cal = AxisCalibrator::new(6.0, 4000.0, 2e-5);
        assert!(!cal.is_trusted());
        let true_scale = 0.0018_f64;
        for _ in 0..20 {
            cal.measure(20.0, 20.0 * true_scale);
        }
        assert!(cal.is_trusted());
        assert!((cal.per_unit() - true_scale).abs() < 1e-6);

        // Sudden unpredicted camera jump (cutscene / smoothing mismatch) cuts trust.
        for _ in 0..5 {
            cal.measure(20.0, 20.0 * true_scale * 2.5);
        }
        assert!(!cal.is_trusted());
    }

    #[test]
    fn target_view_rotation_matches_observed_delta() {
        let v0 = test_view([10.0, 20.0, 1.8], 0.0, 0.0);
        let v1 = build_target_view(&v0, 0.03, 0.015);
        let (dyaw, dpitch, pos_jump) = observed_camera_delta(&v0, &v1);
        assert!((dyaw - 0.03).abs() < 1e-5, "dyaw={dyaw}");
        assert!((dpitch - 0.015).abs() < 1e-5, "dpitch={dpitch}");
        assert!(pos_jump < 1e-9);
    }

    #[test]
    fn diagonal_turn_respects_radial_limit() {
        let limit = 1.9_f64.to_radians();
        let [x, y] = radial_clamp([0.2, -0.1], limit);
        assert!(x.hypot(y) < limit && x.hypot(y) > 0.95 * limit);
        assert!((x + 2.0 * y).abs() < 1e-10);
        assert_eq!(radial_clamp([f64::NAN, 0.0], limit), [0.0; 2]);
    }

    #[test]
    fn orbit_preserves_pivot_and_rejects_unrelated_translation() {
        let mut v = test_view([15.0, 10.0, 2.0], 0.0, 0.0);
        let mut orbit = Orbit::default();
        for _ in 0..12 {
            let next = orbit_view(&v, 0.01, 0.003, 3.0);
            for i in 0..3 {
                let pivot = |v: &View| v.to_world[3][i] - 3.0 * v.to_world[2][i];
                assert!((pivot(&v) - pivot(&next)).abs() < 1e-9);
                assert!((dot3(axis(&next, 3), axis(&next, i)) + next.from_world[3][i]).abs() < 1e-9);
            }
            orbit.observe(&v, &next, true);
            v = next;
        }
        assert!((orbit.effective() - 3.0).abs() < 1e-8);
        let mut bad = orbit_view(&v, 0.01, 0.0, 0.0);
        bad.to_world[3][2] += 0.5;
        for _ in 0..3 { orbit.observe(&v, &bad, true); }
        assert_eq!(orbit.effective(), 0.0);
        let far = orbit_view(&v, 0.2, 0.1, 5.5);
        assert!(observed_camera_delta(&v, &far).2 <= 0.050001);
    }

    #[test]
    fn steep_pitch_and_yaw_wrap_use_world_z() {
        let v = test_view([0.0; 3], 3.13, -1.16);
        let next = build_target_view(&v, 0.04, -0.01);
        let (yaw, pitch, _) = observed_camera_delta(&v, &next);
        assert!((yaw - 0.04).abs() < 1e-8 && (pitch + 0.01).abs() < 1e-8);
    }

    #[test]
    fn delayed_input_never_rewinds_past_the_consumed_packet() {
        let mut t = PoseTracker::new(CameraTuning::parse(None, None, false));
        t.push_mouse(10, 3, 5);
        t.consume_mouse(11);
        let base = t.consumed;
        t.push_mouse(12, 10, 20);
        t.push_mouse(13, 20, 30);
        assert_eq!(t.live_mouse_at(5, base), (3, 5));
        assert_eq!(t.live_mouse_at(12, base), (10, 20));
        assert_eq!(t.live_mouse_at(14, base), (20, 30));
        assert_eq!((t.consumed.mouse_x, t.consumed.mouse_y), (3, 5));
    }

    #[test]
    fn missed_present_discards_prediction_even_within_the_camera_time_limit() {
        let mut tracker = PoseTracker::new(CameraTuning::parse(None, None, false));
        let v = test_view([0.0; 3], 0.0, 0.0);
        let c = ConsumedInput { first: true, frame_ns: 10_000_000, ..Default::default() };
        tracker.predict(&v, c, c.frame_ns, 0, false);
        tracker.correction = [0.01, -0.02];
        tracker.latest = Some((v, c));
        tracker.missed_present();
        assert!(tracker.prev_view.is_none() && tracker.prev_consumed.is_none() && tracker.latest.is_none());
        assert_eq!(tracker.correction, [0.0; 2]);
        let c2 = ConsumedInput { frame_ns: 30_000_000, mouse_x: 10, ..c };
        let p = tracker.predict(&build_target_view(&v, 0.01, 0.0), c2, c2.frame_ns, 0, false);
        assert_eq!(p.observed, [0.0; 2]);
        assert_eq!(p.turn, [0.0; 2]);
        assert_eq!(tracker.prev_consumed.unwrap().frame_ns, c2.frame_ns);
    }

    #[test]
    fn newer_view_consumes_its_input_once_and_cuts_clear_prediction() {
        let mut tracker = PoseTracker::new(CameraTuning::parse(None, None, false));
        let v = test_view([0.0; 3], 0.0, 0.0);
        let c = ConsumedInput { first: true, frame_ns: 10_000_000, mouse_ts: 9_000_000,
            scale: [0.001, -0.001], ..Default::default() };
        tracker.predict(&v, c, c.frame_ns, 0, false);
        let c2 = ConsumedInput { frame_ns: 30_000_000, mouse_ts: 29_000_000, mouse_x: 10, ..c };
        let c3 = ConsumedInput { frame_ns: 50_000_000, mouse_ts: 49_000_000, mouse_x: 20, ..c };
        tracker.latest = Some((build_target_view(&v, 0.02, 0.0), c3));
        tracker.push_mouse(48_000_000, 20, 0);
        let pred = tracker.predict(&build_target_view(&v, 0.01, 0.0), c2, 51_000_000, 0, false);
        assert!(pred.newer && (pred.raw[0] - 0.01).abs() < 1e-8);
        assert!(pred.turn[0] > 0.0 && pred.radius == 0.0);
        assert_eq!(tracker.predict(&v, c3, 52_000_000, 0, true).turn, [0.0; 2]);
    }

    #[test]
    fn confidence_and_zoom_recalibrate_without_an_on_off_threshold() {
        let mut a = AxisCalibrator::new(6.0, 4000.0, 2e-5);
        a.observe_mouse(10.0, 0.01, 0.001, 0.0);
        assert!(a.weighted_scale() > 0.0 && a.weighted_scale() < 0.001);
        a.observe_mouse(10.0, -0.005, -0.0005, 0.001);
        assert!(a.weighted_scale() < 0.0 && a.weighted_scale() > -0.0005);
    }

    #[test]
    fn soft_clamp_stays_below_gather_threshold() {
        let lim = 1.9_f64.to_radians();
        assert!((soft_clamp(0.01, lim) - 0.01).abs() < 1e-9);
        assert!(soft_clamp(0.5, lim) < lim);
        assert!(soft_clamp(-0.5, lim) > -lim);
    }
}
