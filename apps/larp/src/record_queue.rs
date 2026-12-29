//! A full queue of recording tasks waits for room instead of losing the task
//! (`LNX_RECORD_QUEUE=0`: as the title has it).
//!
//! What the code is (build 1.0.2.1, image offsets; the queue itself is told
//! in `subrender_order.rs`): in a frame's row (+0x43c38a0) the render thread
//! puts each recording task into a ring of 128, and at the row's end a null
//! for every recording thread. Both puts take the ring's lock, look whether
//! 128 are in it, and if so give the lock back and go on: the task, or the
//! null, is gone. The render thread then waits for a task no thread was
//! given, or for a thread that was never told the row is over, for good, and
//! the title's watchdog ends the game half a minute later.
//!
//! The render thread is the only one that puts in a row, so the count can
//! only fall while it looks: before it takes the lock for either put it
//! waits here until there is room. The recording threads take from the ring
//! without it. The threads being stopped for good (+0x43c30f0) have a put of
//! their own, left alone.
//!
//! A wait that finds no room for [`MOST`] is given up and said: the title
//! then does what it did.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use larp_loader::callhook::{self, Regs};

const RING_LEN: u32 = 128;
/// Tasks in the ring (`u32`, changed under its lock).
const COUNT: usize = 0x09c3_be50;
const LOCK: usize = 0x04e9_b640;
/// The calls that take the lock for the two puts: a task's, a null's.
const PUTS: [usize; 2] = [0x043c_3c77, 0x043c_3b41];
/// The two puts, from the lock to the unlock: where, how long, FNV-1a 64.
const CODE: [(usize, usize, u64); 2] =
    [(0x043c_3c77, 0x56, 0x2bb4_349d_788b_c6f9), (0x043c_3b3e, 0x5d, 0x7ff9_68c1_5e0d_9d37)];

/// Well under the watchdog's 30 s.
const MOST: Duration = Duration::from_secs(10);
/// A wait this long is said each time.
const LONG: Duration = Duration::from_millis(100);
/// The fullest the ring was is said from here on, each time it grows by
/// [`STEP`].
const SAID_FROM: u32 = 32;
const STEP: u32 = 8;

static BASE: AtomicUsize = AtomicUsize::new(0);
/// The most tasks in the ring at once, with the one being put.
static PEAK: AtomicU32 = AtomicU32::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);

/// Waits until `count` leaves room: how long it took, `None` if it did not
/// in `most`.
fn room(count: &AtomicU32, most: Duration) -> Option<Duration> {
    let began = Instant::now();
    let mut looks = 0u32;
    while count.load(Relaxed) >= RING_LEN {
        if began.elapsed() >= most {
            return None;
        }
        looks += 1;
        if looks < 64 {
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_micros(100));
        }
    }
    Some(began.elapsed())
}

/// Whether a ring holding `now` is worth a line after `peak`.
fn worth_saying(peak: u32, now: u32) -> bool {
    now >= SAID_FROM && now / STEP > peak / STEP
}

/// (Before the render thread takes the ring's lock for a put.)
unsafe extern "C" fn putting(_regs: *mut Regs) {
    // SAFETY: the title's word in its mapped image, which its threads change
    // with whole writes.
    let count = unsafe { &*((BASE.load(Relaxed) + COUNT) as *const AtomicU32) };
    let now = (count.load(Relaxed) + 1).min(RING_LEN);
    let peak = PEAK.fetch_max(now, Relaxed);
    if worth_saying(peak, now) {
        tracing::info!(most = now, of = RING_LEN, "recording queue: the fullest so far");
    }
    if count.load(Relaxed) < RING_LEN {
        return;
    }
    let waits = WAITS.fetch_add(1, Relaxed) + 1;
    match room(count, MOST) {
        // (The first few, then the long ones: a line costs the render thread too.)
        Some(took) if waits <= 5 || took >= LONG => tracing::warn!(
            waits,
            ms = took.as_secs_f64() * 1e3,
            "recording queue: full, waited for room (the title would have lost a task and stopped)"
        ),
        Some(_) => {}
        None => tracing::error!(waits, s = MOST.as_secs(), "recording queue: full, and no room came: left to the title, which loses the task"),
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Hooks the two puts in the title's image of `size` bytes at `base`.
///
/// # Safety
/// `base` is the title's mapped image, no title code runs yet, and
/// `subrender_order` is done with it (it checks one of the puts as the build
/// has it).
pub unsafe fn install(base: usize, size: usize) {
    if std::env::var("LNX_RECORD_QUEUE").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("title patch: a full recording queue loses tasks, as the title has it (LNX_RECORD_QUEUE=0)");
        return;
    }
    // SAFETY: read only when inside the mapped image.
    let known = COUNT + 4 <= size
        && CODE.iter().all(|&(at, len, fnv)| {
            at + len <= size && fnv1a64(unsafe { std::slice::from_raw_parts((base + at) as *const u8, len) }) == fnv
        });
    if !known {
        tracing::warn!("title patch: recording queue left as it is: the title's bytes are not the ones expected (another build?)");
        return;
    }
    BASE.store(base, Relaxed);
    for put in PUTS {
        // SAFETY: the caller's promise; the call is checked there. One alone
        // is still right: each put waits for itself.
        if let Err(e) = unsafe { callhook::redirect_call(base + put, base + LOCK, putting) } {
            tracing::warn!("title patch: recording queue: title+{put:#x} left as it is: {e}");
            return;
        }
    }
    tracing::info!("title patch: a full recording queue waits for room (LNX_RECORD_QUEUE=0 turns it off)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_ring_waits_until_a_thread_takes_one() {
        let count = AtomicU32::new(RING_LEN);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                count.fetch_sub(1, Relaxed);
            });
            let took = room(&count, Duration::from_secs(20)).expect("room came");
            assert!(took >= Duration::from_millis(5), "{took:?}");
        });
        assert_eq!(count.load(Relaxed), RING_LEN - 1);
    }

    #[test]
    fn it_gives_up_when_none_is_taken() {
        assert!(room(&AtomicU32::new(RING_LEN), Duration::from_millis(5)).is_none());
        assert!(room(&AtomicU32::new(RING_LEN - 1), Duration::ZERO).is_some());
    }

    #[test]
    fn the_peak_is_said_in_steps() {
        assert!(!worth_saying(0, 31));
        assert!(worth_saying(31, 32));
        assert!(!worth_saying(32, 39));
        assert!(worth_saying(39, 40));
        let lines = (1..=RING_LEN).filter(|&n| worth_saying(n - 1, n)).count();
        assert_eq!(lines, 13);
    }

    #[test]
    fn another_build_is_left_alone() {
        let image = [0xccu8; 64];
        // SAFETY: nothing runs in it, and nothing past its end is read.
        unsafe { install(image.as_ptr() as usize, image.len()) };
        assert_eq!(BASE.load(Relaxed), 0);
    }
}
