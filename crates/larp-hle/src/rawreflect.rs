//! `LNX_RAW_REFLECTIONS=1` (the menu's `raw_reflections`, off by default):
//! the title's traced reflections go to DLSS Ray Reconstruction as they
//! are, for its network to clean, in place of the title's own cleaning,
//! which was made for a console's budget and smears.
//!
//! Three things of the title's, all values it reads every frame, none of
//! its code:
//! - the reflection trace's grid, half the render size below its highest
//!   quality, is the full one, which is that quality's own value
//!   ([`install`], for the run: the title sizes its targets by it);
//! - the filter over neighbouring pixels takes no samples and its
//!   upscaling pass is off;
//! - the history is cut at every frame, as the title does it after a
//!   change of settings.
//!
//! The last two leave noise that only ray reconstruction takes away, so
//! they are held only while it answers
//! (`larp_gpu::dlss::reconstructing`): when Super Resolution stands in for
//! it, or another upscaler is picked in the menu, the title's own values
//! are back from the next frame on.
//!
//! What it costs: more rays a frame and larger targets.

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// The three grids (x, y, z shifts) of the low, medium and high rows of
/// the title's reflection quality table; the ultra row's are zeros.
const GRIDS: [usize; 3] = [0x6B4_D780, 0x6B4_D880, 0x6B4_D980];
const HALF: [u8; 12] = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const FULL: [u8; 12] = [0; 12];

/// The calls of the two functions whose end holds the values, with their
/// bytes: the reflection's tunables, and the start of its frame.
const TUNED: (usize, [u8; 5]) = (0x577_AB98, [0xE8, 0xA3, 0x08, 0xE7, 0xFB]);
const BEGUN: (usize, [u8; 5]) = (0x22_99F0, [0xE8, 0xEB, 0x14, 0x00, 0x00]);

/// The upscaling pass (a byte), the filter's samples (a u32) and the byte
/// that, when not zero, cuts the history at the next frame's begin.
const UPSCALING: usize = 0x6B4_DF58;
const SAMPLES: usize = 0x6B4_E030;
const CUT: usize = 0x6B4_E038;

pub fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_RAW_REFLECTIONS").is_ok_and(|v| v.trim() == "1"))
}

/// A value of the title's, kept at zero while asked.
#[derive(Debug, Default)]
struct Held(Option<u32>);

impl Held {
    /// What to write over `now`, if anything.
    fn step(&mut self, raw: bool, now: u32) -> Option<u32> {
        if raw {
            (now != 0).then(|| {
                self.0 = Some(now);
                0
            })
        } else {
            self.0.take().filter(|_| now == 0)
        }
    }
}

/// Puts `new` over the bytes `old` at each of `places`: at all, or at none.
///
/// # Safety
/// Each place is readable for `old`'s length, and `write` (place, what is
/// there, what goes there) may be called for it.
unsafe fn all_or_none(
    places: &[usize],
    old: &[u8],
    new: &[u8],
    write: impl Fn(usize, &[u8], &[u8]) -> bool,
) -> Result<(), usize> {
    for &at in places {
        // SAFETY: by contract.
        if unsafe { std::slice::from_raw_parts(at as *const u8, old.len()) } != old {
            return Err(at);
        }
    }
    for (done, &at) in places.iter().enumerate() {
        if !write(at, old, new) {
            for &back in &places[..done] {
                write(back, new, old);
            }
            return Err(at);
        }
    }
    Ok(())
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static RAW: AtomicBool = AtomicBool::new(false);
static HELD: Mutex<(Held, Held)> = Mutex::new((Held(None), Held(None)));

/// Holds the values, or gives them back, by whether ray reconstruction
/// answers now. Runs on the title's threads, after either function.
fn hold(base: usize) -> bool {
    let raw = larp_gpu::dlss::reconstructing();
    if RAW.swap(raw, Ordering::Relaxed) != raw {
        if raw {
            tracing::info!("raw reflections: Ray Reconstruction cleans them; the title's own filter and history are off");
        } else {
            tracing::info!("raw reflections: Ray Reconstruction does not answer; the title's own filter and history are back");
        }
    }
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: globals of the title's mapped image, which its own code
    // writes and reads as plain values at these sizes.
    unsafe {
        let upscaling = (base + UPSCALING) as *mut u8;
        if let Some(v) = held.0.step(raw, u32::from(upscaling.read_volatile())) {
            upscaling.write_volatile(v as u8);
        }
        let samples = (base + SAMPLES) as *mut u32;
        if let Some(v) = held.1.step(raw, samples.read_volatile()) {
            samples.write_volatile(v);
        }
    }
    raw
}

fn tuned(_: usize, _: usize) {
    let base = BASE.load(Ordering::Acquire);
    if base != 0 {
        hold(base);
    }
}

fn begun(_: usize, _: usize) {
    let base = BASE.load(Ordering::Acquire);
    if base != 0 && hold(base) {
        // SAFETY: as in `hold`; the title writes this byte at the
        // frame's begin, which has just run, and reads it at the next.
        unsafe { ((base + CUT) as *mut u8).write_volatile(1) };
    }
}

/// Puts the hooks and the full grid in, if asked and the image is build
/// 1.0.2.1 (`blake3_hex`); the title is as it was if any of it cannot be.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    if !wanted() {
        return;
    }
    if !blake3_hex.to_ascii_lowercase().starts_with(BUILD_1_0_2_1) {
        tracing::warn!("raw reflections (LNX_RAW_REFLECTIONS): not for this build of the title; not used");
        return;
    }
    // The hooks first: until `BASE` is there they do nothing.
    for ((at, old), after) in [(TUNED, tuned as fn(usize, usize)), (BEGUN, begun)] {
        // SAFETY: the caller's promise; the bytes are looked at first.
        let put = unsafe {
            if std::slice::from_raw_parts((base + at) as *const u8, 5) == old {
                larp_loader::call_after(base + at, &old, after, 0).map_err(|e| e.to_string())
            } else {
                Err("other code there".to_owned())
            }
        };
        if let Err(e) = put {
            tracing::warn!("raw reflections (LNX_RAW_REFLECTIONS): title+{at:#x} not hooked: {e}; not used");
            return;
        }
    }
    let grids = GRIDS.map(|g| base + g);
    // SAFETY: the caller's promise: the title's own table, which no thread
    // reads yet; `patch` looks at the bytes again.
    let changed = unsafe {
        all_or_none(&grids, &HALF, &FULL, |at, old, new| larp_loader::patch(at, old, new).is_ok())
    };
    if let Err(at) = changed {
        tracing::warn!("raw reflections (LNX_RAW_REFLECTIONS): title+{:#x} is not as expected; not used", at - base);
        return;
    }
    BASE.store(base, Ordering::Release);
    tracing::info!(
        "raw reflections (LNX_RAW_REFLECTIONS): traced at the full render size; the title's own cleaning goes off \
         while DLSS Ray Reconstruction answers"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_held_at_zero_and_given_back() {
        let mut held = Held::default();
        assert_eq!(held.step(false, 12), None, "off: the title's value is not touched");
        assert_eq!(held.step(true, 12), Some(0));
        assert_eq!(held.step(true, 0), None);
        // The title writes a new value of its own while it is held.
        assert_eq!(held.step(true, 24), Some(0));
        assert_eq!(held.step(false, 0), Some(24), "and that is the one it gets back");
        assert_eq!(held.step(false, 24), None);
        // Its own value is zero: nothing to hold, nothing to give back.
        let mut held = Held::default();
        assert_eq!(held.step(true, 0), None);
        assert_eq!(held.step(false, 0), None);
        // It wrote its own before we gave ours back: its own stands.
        let mut held = Held::default();
        assert_eq!(held.step(true, 12), Some(0));
        assert_eq!(held.step(false, 16), None);
        assert_eq!(held.step(false, 0), None);
    }

    #[test]
    fn the_grids_change_all_or_none() {
        let write = |at: usize, old: &[u8], new: &[u8]| {
            // SAFETY: arrays of the test's own.
            unsafe {
                assert_eq!(std::slice::from_raw_parts(at as *const u8, old.len()), old);
                std::ptr::copy_nonoverlapping(new.as_ptr(), at as *mut u8, new.len());
            }
            true
        };
        let mut rows = [HALF; 3];
        let at: Vec<usize> = rows.iter_mut().map(|r| r.as_mut_ptr() as usize).collect();
        // SAFETY: as above.
        unsafe {
            assert_eq!(all_or_none(&at, &HALF, &FULL, write), Ok(()));
            assert_eq!(std::ptr::read_volatile(&rows), [FULL; 3]);
        }
        let mut rows = [HALF, HALF, FULL];
        let at: Vec<usize> = rows.iter_mut().map(|r| r.as_mut_ptr() as usize).collect();
        // SAFETY: as above.
        unsafe {
            assert_eq!(all_or_none(&at, &HALF, &FULL, write), Err(at[2]), "another build's table");
            assert_eq!(std::ptr::read_volatile(&rows), [HALF, HALF, FULL]);
        }
        let mut rows = [HALF; 3];
        let at: Vec<usize> = rows.iter_mut().map(|r| r.as_mut_ptr() as usize).collect();
        let last = at[2];
        // SAFETY: as above.
        unsafe {
            assert_eq!(all_or_none(&at, &HALF, &FULL, |a, o, n| a != last && write(a, o, n)), Err(last));
            assert_eq!(std::ptr::read_volatile(&rows), [HALF; 3], "taken back");
        }
    }
}
