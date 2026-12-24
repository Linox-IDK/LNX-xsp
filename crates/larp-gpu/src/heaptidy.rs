//! `LNX_HEAP_TIDY` (on unless `0`): free space the layer holds in RAM goes
//! back to the system after a load.
//!
//! Two kinds of it:
//! - **The Rust allocator's.** mimalloc 3 keeps what is freed and hands it
//!   back only when some thread runs a collection whose time has come; nothing
//!   does that by itself (the call at a page's free is commented out in its
//!   source), and an ordinary collection goes over part of the arenas only.
//!   Measured here with 775 MB made on one thread and freed on another: 3 s
//!   later the process still had all of it, and one `mi_collect(true)`, on any
//!   thread, gave back 760 MB. A forced collection takes free blocks only;
//!   what is in use is not moved, so scattered live blocks keep their pages.
//! - **Empty upload heaps.** `LARP_HEAP_AHEAD` keeps every upload heap it made
//!   in the load (up to 1 GB). One that stays empty for a minute beside the
//!   kind's spares goes back (`crate::heaps::release_idle`).
//!
//! When: once the pipelines of the start are made, 30 s later, after
//! `crate::shaderpack` has let much go, and then every [`EVERY`], less often
//! while it brings little ([`next_wait`]). Never while pipelines are made. A
//! thread of its own at the lowest priority.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Between two looks.
const LOOK: Duration = Duration::from_secs(5);
/// From the first collection to the second, which has the load's frees.
const SECOND: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(120);
const SELDOM: Duration = Duration::from_secs(960);
/// A collection that gave back less brought little.
const LITTLE: u64 = 64 << 20;

unsafe extern "C" {
    /// mimalloc's own collection (linked with the `mimalloc` crate): the
    /// calling thread's pages, and every free block of the process's arenas.
    fn mi_collect(force: bool);
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch_on("LARP_HEAP_TIDY"))
}

/// Collections, bytes they gave back, the longest in microseconds; heaps
/// released.
static DONE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static ASKED: AtomicBool = AtomicBool::new(false);

/// Much was freed at once: collect at the next look.
pub(crate) fn ask() {
    ASKED.store(true, Relaxed);
}

/// For the RAM report.
pub(crate) fn text() -> String {
    if !on() {
        return "off".to_owned();
    }
    let n = |i: usize| DONE[i].load(Relaxed);
    format!(
        "{} MB of free space in {} times, longest {:.1} ms, and {} empty upload heaps of 128 MB",
        n(1) >> 20,
        n(0),
        n(2) as f64 / 1e3,
        n(3)
    )
}

/// Starts the thread once, if the switch is on (`crate::ramacct::second`,
/// which runs once).
pub(crate) fn start() {
    if on() {
        let _ = std::thread::Builder::new().name("lnx-heap-tidy".into()).spawn(run);
    }
}

/// How long to wait after a collection that gave back `got` bytes, the last
/// wait having been `last`: [`EVERY`], twice as long each time it brings little.
fn next_wait(got: u64, last: Duration) -> Duration {
    if got >= LITTLE { EVERY } else { (last * 2).clamp(EVERY, SELDOM) }
}

/// Free space given back; the process's committed bytes before less after
/// (other threads allocate meanwhile: about).
fn collect() -> u64 {
    let committed = || crate::ramacct::process()[0];
    let before = committed();
    let t0 = Instant::now();
    // SAFETY: mimalloc's own call, made for any thread at any time.
    unsafe { mi_collect(true) };
    let us = t0.elapsed().as_micros() as u64;
    let got = before.saturating_sub(committed());
    DONE[0].fetch_add(1, Relaxed);
    DONE[1].fetch_add(got, Relaxed);
    DONE[2].fetch_max(us, Relaxed);
    if got >= 16 << 20 {
        tracing::info!(
            "heap tidy (LNX_HEAP_TIDY): {} MB of free space given back to the system in {:.1} ms",
            got >> 20,
            us as f64 / 1e3
        );
    }
    got
}

fn run() {
    crate::ramacct::lowest();
    let mut wait = Duration::ZERO;
    let mut since = Instant::now();
    loop {
        std::thread::sleep(LOOK);
        if crate::pipeline::making() > 0 || crate::pipeline::holding_input() {
            continue;
        }
        let released = crate::heaps::release_idle();
        if released > 0 {
            DONE[3].fetch_add(released, Relaxed);
            tracing::info!("heap tidy (LNX_HEAP_TIDY): {released} upload heaps of 128 MB, empty for a minute, released");
        }
        let asked = ASKED.swap(false, Relaxed);
        if asked || since.elapsed() >= wait {
            let first = wait.is_zero();
            let got = collect();
            wait = if first { SECOND } else { next_wait(got, wait) };
            since = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_that_brings_little_is_made_less_often() {
        assert_eq!(next_wait(LITTLE, SELDOM), EVERY);
        assert_eq!(next_wait(0, SECOND), EVERY);
        assert_eq!(next_wait(0, EVERY), EVERY * 2);
        assert_eq!(next_wait(LITTLE - 1, SELDOM), SELDOM);
    }

    /// What the module rests on, with the real allocator: run alone, as it
    /// reads the whole process's committed memory.
    #[test]
    #[ignore = "measures the whole process: run alone"]
    fn memory_freed_by_another_thread_goes_back() {
        const MB: u64 = 1 << 20;
        let committed = || crate::ramacct::process()[0];
        let start = committed();
        let (to, from) = std::sync::mpsc::channel::<Vec<Vec<u8>>>();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let maker = std::thread::spawn(move || {
            to.send((0..16_000usize).map(|i| vec![1u8; 4_000 + (i * 7919) % 80_000]).collect()).unwrap();
            let _ = wait.recv();
        });
        let mut blocks = from.recv().unwrap();
        let mut i = 0;
        blocks.retain(|_| {
            i += 1;
            i % 50 == 0
        });
        std::thread::sleep(Duration::from_secs(3));
        assert!(committed() > start + 600 * MB, "nothing hands it back by itself");
        let got = collect();
        println!("given back {} MB in {} us", got / MB, DONE[2].load(Relaxed));
        assert!(got > 400 * MB);
        assert!(blocks.iter().all(|b| b.iter().all(|&x| x == 1)), "what is in use is as it was");
        drop(go);
        maker.join().unwrap();
    }
}
