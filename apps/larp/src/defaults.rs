//! The proven switch set, on by default for `larp run` (7 Dec).
//!
//! [`apply`] is the first thing `main` does: before the logger, the profiler
//! hook and the command line are touched, and before any thread of ours
//! exists. Every switch below is read lazily (a `OnceLock` or a function
//! called once the title is being prepared), never before `main`: there is
//! no pre-`main` initialiser in the program (no `ctor`, no `.CRT$XCU` entry
//! of ours; the C++ shim reads no environment), and clap takes none of them
//! from the environment. So setting a variable here is exactly the same as
//! the user having set it before starting the program.
//!
//! For each name of [`DEFAULTS`] that is NOT set, it is set to the value.
//! A name the user set, to anything (`0`, `off`, empty included), is left as
//! the user set it, with one exception that changes no behaviour: for the
//! names in [`QUIET_OFF`], whose parsers take `0` or `off` as off but say a
//! warning for it, a value of `0` or `off` removes the variable instead
//! (unset is off for each of them, silently). Every other name's parser
//! takes `0` as off as it stands.
//!
//! `LARP_DEFAULTS=off` (or `0`): nothing is set or removed (upstream behaviour unless
//! switches are set by hand). Unset, `report` or anything else: the defaults
//! apply. Either way one line says which names were defaulted and which were
//! left as the user set them. Only for the `run` subcommand: the offline
//! commands (`translate` among them, whose output `LARP_INTERP_HIGH_HALF`
//! and `LARP_MESH_EXACT` change) see the environment as given.

use larp_core::logging;

/// The switch set of the best four-lap flight (F17), less its preference
/// (`BORDERLESS`, `NO_VIGNETTE`), tooling (`DRIVE_*`, `MOUSE_CAPTURE`) and
/// report-only switches. Names without the `LARP_` prefix, ours whole (`LNX_`).
// GIMZZY: BULK_CORES and the record side's core reserve are opt-in (on a 13900KF they
// bound the render thread to cores 6-15 and the job pools to 0-5). HEAP_AHEAD is on as in 3.0.0 (fewer stutters; DILIH
// measured memory growing 100-120 MB a minute with it).
const DEFAULTS: &[(&str, &str)] = &[
    ("COPY_SLABS", "verify"),
    ("HEAP_AHEAD", "1"),
    ("BUFFER_AHEAD", "1"),
    ("ONE_MAKER", "1"),
    ("VIEW_SHAPES", "1"),
    ("VIEW_FINISH_GUARD", "1"),
    ("RECSET_GUARD", "1"),
    ("STALL_STACKS", "report"),
    ("KEEP_DRAWN", "1"),
    ("CARD_WAIT", "1"),
    ("HOOK_CATCH", "1"),
    ("FEED_ON_STALL", "1"),
    ("PRESENT_SIZE", "output"),
    ("SEND_AS_PREPARED", "1"),
    ("FIRST_DRAW", "verify"),
    ("PATCH_CLZERO", "1"),
    ("PATCH_WAITS", "1"),
    ("INTERP_HIGH_HALF", "1"),
    ("MESH_EXACT", "1"),
    ("AUDIO_PRIORITY", "1"),
    ("AUDIO_BUFFER_MS", "1"),
    ("XMA_HOLD_MS", "1"),
    ("XMA_REFILL", "1"),
    ("READBACK_LOCK", "1"),
    ("FAST_HEAP_TABLES", "1"),
    ("VIEW_STRIPES", "1"),
    ("OPT_VIEW_MIRROR", "1"),
    ("OPT_RELEASE_HELD", "1"),
    // Added 7 Dec after the four-lap flight N5 (and A1, LV1, DP1): fewer
    // frame-to-frame jumps and a lower worst 1 % on warm laps than F17.
    ("ALIAS_SHARE", "1"),
    ("FEED_MERGE", "1"),
    ("VIEW_PADDING", "1"),
    ("RANGE_LOCK", "1"),
    ("RANGE_PATCH", "1"),
    ("ROWS_KEEP", "1"),
    ("JOIN_WAKE", "1"),
    // GIMZZY 3.1: only the priority half of the record side (DILIH 55b60ca); no cores are reserved.
    ("RECORD_SIDE", "1"),
    ("RECORD_SIDE_PARTS", "priority"),
    // DILIH 1.2.3's other winners (55b60ca, 1fcb30a). DENORMALS=flush is already the default here, and
    // Memory Saver stays on "auto" (on up to 32 GB), which the F10 menu can change.
    ("PRIORITY_BOOST", "keep"),
    ("WC_KEEP", "1"),
    // The stuck weather of this game version.
    ("WEATHER_FIX", "1"),
    // LNX-xsp 1.0.6: the switches 1.0.4 and 1.0.5 shipped on in extra-env.txt, proven
    // there, now defaults so the file holds only a player's own choices. Each takes 0 as off.
    // Recording on worker threads (Vodka): smoother, higher 1% lows.
    ("DEFER_LISTS", "1"),
    // Tiled shadows as lane pairs (LarpCity): no stair-step shadows on NVIDIA.
    ("TILED_SHADOWS", "pairs"),
    // Frame targets kept in VRAM, cold memory evicted first (LarpCity).
    ("RESIDENCY_TIERS", "1"),
    // Frame generation: one graphics-queue submit or present at a time (LarpCity).
    // Measured 14 Dec 2026: idle 4.8 ms a frame with it, 8.9 ms without.
    ("GRAPHICS_QUEUE_LOCK", "1"),
    // Streamed texture detail steps down while VRAM stays full (MiniXS).
    ("DYNAMIC_VRAM", "1"),
    // Saves: the newest complete save is read, never a half-written one (Gimzzy + LarpCity).
    ("SAVE_NEWEST", "1"),
    // Game-data copies held under 72% of the VRAM budget (MiniXS).
    ("PLACE_LINE", "72"),
    // Less RAM, after larp-more-better (GPL-3.0-or-later). The graphics driver's shader
    // cache out of the working set, paused while pipelines are made.
    ("DRIVER_CACHE_TRIM", "1"),
    // The console's physical memory charged as it is first mapped, not at allocation.
    ("XMEM_LAZY_COMMIT", "1"),
    // FPS mode: fewer people and cars, cheaper shadows and reflections. F10 > Extras turns it off.
    ("LNX_FPS_MODE", "1"),
];

/// The variable a name of [`DEFAULTS`] stands for: one of ours is written whole.
fn variable(name: &str) -> String {
    if name.starts_with("LNX_") { name.to_owned() } else { format!("LARP_{name}") }
}

/// Names whose parser takes `0` or `off` as off with a warning ("none of
/// report and 1; off"): a user's `0`/`off` is removed so the switch is
/// unset, which each parser takes as off without one. Not
/// `RECORD_SIDE_PARTS`: unset there means both parts, so its `0` is kept
/// (no part: the closest to off it has).
const QUIET_OFF: &[&str] = &[
    "VIEW_FINISH_GUARD",
    "KEEP_DRAWN",
    "BULK_CORES",
    "CARD_WAIT",
    "PRESENT_SIZE",
    "SEND_AS_PREPARED",
    "FIRST_DRAW",
    "RECORD_SIDE",
    "RECORD_SIDE_POOLS",
    "READBACK_LOCK",
    "FAST_HEAP_TABLES",
    "PRIORITY_BOOST",
    "WC_KEEP",
];

/// What [`apply`] did, said by [`say`] once the logger is up.
pub struct Applied {
    line: Option<String>,
    /// The variables that were set here (the log's header tells them apart
    /// from the player's).
    pub set: Vec<String>,
}

/// Whether the command line asks for the `run` subcommand (the first
/// argument that is not an option; the front end has no global options
/// taking a value).
fn is_run() -> bool {
    std::env::args_os().skip(1).find(|a| !a.to_string_lossy().starts_with('-')).is_some_and(|a| a == "run")
}

/// Sets the defaults. Call first in `main`, while the process has no thread
/// of ours (see the module's text).
pub fn apply() -> Applied {
    if !is_run() {
        return Applied { line: None, set: Vec::new() };
    }
    let off = std::env::var("LARP_DEFAULTS")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0"));
    let (mut defaulted, mut kept, mut cleared) = (Vec::new(), Vec::new(), Vec::new());
    let mut set = Vec::new();
    for &(name, value) in DEFAULTS {
        let var = variable(name);
        match std::env::var_os(&var) {
            None if off => {}
            None => {
                // SAFETY: no other thread of this program exists yet (first
                // call of `main`, before the logger, the profiler hook and any
                // spawn); on Windows the variable lives in the process block,
                // which the system locks for each call.
                unsafe { std::env::set_var(&var, value) };
                defaulted.push(format!("{name}={value}"));
                set.push(var);
            }
            Some(v) => {
                let text = v.to_string_lossy().into_owned();
                let low = text.trim().to_ascii_lowercase();
                if !off && QUIET_OFF.contains(&name) && (low == "0" || low == "off") {
                    // SAFETY: as above.
                    unsafe { std::env::remove_var(&var) };
                    cleared.push(format!("{name}={text}"));
                } else {
                    kept.push(format!("{name}={text}"));
                }
            }
        }
    }
    let line = if off {
        logging::listed(
            &format!("defaults: LARP_DEFAULTS=off, none applied; of the {} default names, set by the user:", DEFAULTS.len()),
            &kept,
        )
    } else {
        let said = std::env::var("LARP_DEFAULTS").map(|v| v.trim().to_owned()).unwrap_or_else(|_| "unset".into());
        let mut line = logging::listed(
            &format!("defaults: LARP_DEFAULTS {said}: {} of {} switches set by default:", defaulted.len(), DEFAULTS.len()),
            &defaulted,
        );
        for (head, names) in [("  left as set by you or the launcher:", &kept), ("  set to 0 or off by you, so unset:", &cleared)] {
            if !names.is_empty() {
                line.push('\n');
                line.push_str(&logging::listed(head, names));
            }
        }
        line
    };
    Applied { line: Some(line), set }
}

/// Says it (after `larp_core::logging::init`).
pub fn say(applied: &Applied) {
    if let Some(line) = &applied.line {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_mode_is_a_default_under_its_own_name() {
        assert!(DEFAULTS.contains(&("LNX_FPS_MODE", "1")));
        assert_eq!(variable("LNX_FPS_MODE"), "LNX_FPS_MODE");
        assert_eq!(variable("HEAP_AHEAD"), "LARP_HEAP_AHEAD");
    }
}
