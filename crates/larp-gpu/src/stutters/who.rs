// LNX-xsp: the stutter recorder. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_STUTTERS_WHO=1` (off unless set): what every thread does in the
//! middle of a stutter, in `stutters.stacks.txt` beside `stutters.jsonl`.
//!
//! The recorder sees the waits it is told of. Where none covers a stutter,
//! the time went in the title's own work, and this names it. A thread of
//! ours looks at the moments that matter, while they last:
//! - the title's main thread has waited [`JOIN_MS`] for one of its job
//!   graphs (usually 1 ms, the frame's last one 12 to 14), and again each
//!   [`AGAIN_MS`] more: what its workers do then is what it waits for;
//! - a frame has become a long one ([`bar`]).
//!
//! A look ([`Sampler`]) has the threads that run, those that stand ready
//! with no processor free (many: the processor is full), and those that
//! wait, with their stacks. Cost: a wake every [`EVERY`]; at a look each
//! thread that works is held some tens of microseconds, one at a time. A
//! look a second, [`SAVED`] in a row after a quiet time, [`MOST`] a run.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::judge;
use crate::stallstacks::Sampler;

const EVERY: Duration = Duration::from_millis(3);
const JOIN_MS: u64 = 16;
const AGAIN_MS: u64 = 30;
const SAVED: u64 = 12;
const MOST: u32 = 400;

pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| super::on() && std::env::var("LNX_STUTTERS_WHO").is_ok_and(|v| v.trim() == "1"))
}

/// The main thread's join under way: since when (0: none), and the graph.
static JOIN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The last frame's end, its number, and the usual frame in microseconds.
static FRAME: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn join(since: u64, graph: u64) {
    JOIN[1].store(graph, Relaxed);
    JOIN[0].store(since, Relaxed);
}

pub(super) fn frame(at: u64, number: u64, typical_ms: f64) {
    FRAME[1].store(number, Relaxed);
    FRAME[2].store((typical_ms * 1e3) as u64, Relaxed);
    FRAME[0].store(at, Relaxed);
}

/// From how long (microseconds) a frame under way is a long one.
fn bar(typical_us: u64) -> u64 {
    let ms = typical_us as f64 / 1e3;
    ((ms * judge::LONG_TIMES).max(ms + judge::LONG_PAST_MS) * 1e3) as u64
}

/// What to look at now, if anything not looked at yet.
#[derive(Debug, PartialEq)]
enum Why {
    Join { ms: u64, graph: u64 },
    Frame { ms: u64 },
}

/// The join and the frame looked at last, by their beginnings.
#[derive(Default)]
struct Done {
    join: u64,
    /// Looks at that join so far.
    looks: u64,
    frame: u64,
}

impl Done {
    fn next(&mut self, now: u64, join: [u64; 2], frame: [u64; 3]) -> Option<Why> {
        let waited = now.saturating_sub(join[0]);
        if join[0] != self.join {
            (self.join, self.looks) = (join[0], 0);
        }
        if join[0] != 0 && waited >= (JOIN_MS + self.looks * AGAIN_MS) * 1000 {
            self.looks += 1;
            return Some(Why::Join { ms: waited / 1000, graph: join[1] });
        }
        let runs = now.saturating_sub(frame[0]);
        if frame[0] != 0 && frame[2] != 0 && frame[0] != self.frame && runs >= bar(frame[2]) {
            self.frame = frame[0];
            return Some(Why::Frame { ms: runs / 1000 });
        }
        None
    }
}

/// `file`: beside the recorder's.
pub(super) fn start(file: &std::path::Path) {
    if !on() {
        return;
    }
    let path = file.with_file_name("stutters.stacks.txt");
    let _ = std::fs::rename(&path, path.with_extension("before.txt"));
    let file = match std::fs::File::create(&path) {
        Ok(f) => f,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "stutters (LNX_STUTTERS_WHO): cannot make the file; off");
            return;
        }
    };
    match std::thread::Builder::new().name("lnx-stutter-who".into()).spawn(move || watch(file)) {
        Ok(_) => tracing::info!(path = %path.display(), "stutters (LNX_STUTTERS_WHO): what the threads do in a stutter goes to this file"),
        Err(error) => tracing::warn!(%error, "stutters (LNX_STUTTERS_WHO): no thread; off"),
    }
}

fn watch(mut file: std::fs::File) {
    // Above the title's: with the processor full it would look too late.
    // SAFETY: a plain call on our own thread.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut sampler = Sampler::new();
    let mut done = Done::default();
    // The time the looks taken have used up, a second each.
    let (mut taken, mut used) = (0u32, 0u64);
    while taken < MOST {
        std::thread::sleep(EVERY);
        let now = super::now_us();
        let frame = [0, 1, 2].map(|i| FRAME[i].load(Relaxed));
        let Some(why) = done.next(now, [0, 1].map(|i| JOIN[i].load(Relaxed)), frame) else { continue };
        if !may_look(&mut used, now) {
            continue;
        }
        let Some(lines) = sampler.look() else { continue };
        taken += 1;
        let since_first = now.saturating_sub(super::state().first_us) as f64 / 1e6;
        let frame_ms = now.saturating_sub(frame[0]) as f64 / 1e3;
        let why = match why {
            Why::Join { ms, graph } => format!("main has waited {ms} ms for its job graph {graph:#x}"),
            Why::Frame { ms } => format!("a long frame, {ms} ms so far"),
        };
        // The frame under way is the one after the last present.
        let head = format!(
            "at {since_first:.2} s, frame {} ({frame_ms:.1} ms so far, usual {:.1}): {why}",
            frame[1] + 1,
            frame[2] as f64 / 1e3
        );
        if writeln!(file, "{head}\n{}", lines.join("\n")).is_err() {
            return;
        }
    }
    let _ = writeln!(file, "the most looks of a run ({MOST}) taken");
}

/// A look a second, up to [`SAVED`] saved up.
fn may_look(used: &mut u64, now: u64) -> bool {
    let next = (*used).max(now.saturating_sub(SAVED * 1_000_000)) + 1_000_000;
    let may = next <= now;
    if may {
        *used = next;
    }
    may
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_long_join_and_each_long_frame_is_looked_at_once() {
        let mut d = Done::default();
        let frame = [1_000_000, 7, 35_000];
        assert_eq!(d.next(1_026_000, [1_012_000, 5], frame), None, "14 ms of waiting, 26 of the frame");
        assert_eq!(d.next(1_029_000, [1_012_000, 5], frame), Some(Why::Join { ms: 17, graph: 5 }));
        assert_eq!(d.next(1_050_000, [1_012_000, 5], frame), None);
        let mut long = Done { frame: 1_000_000, ..Done::default() };
        let looks: Vec<u64> = (0..100).filter(|ms| long.next(1_012_000 + ms * 1000, [1_012_000, 5], frame).is_some()).collect();
        assert_eq!(looks, [16, 46, 76], "a very long one again");
        assert_eq!(d.next(1_053_000, [0, 5], frame), Some(Why::Frame { ms: 53 }), "from 1.5 times the usual");
        assert_eq!(d.next(1_090_000, [0, 5], frame), None);
        assert_eq!(d.next(1_090_000, [0, 5], [1_091_000, 8, 35_000]), None);
        assert_eq!(d.next(9_000_000, [0, 5], [1_091_000, 8, 0]), None, "nothing usual yet");
    }

    #[test]
    fn a_burst_does_not_use_up_the_looks_of_the_minute_after() {
        let mut used = 0;
        let start = 100_000_000;
        let burst = (0..60).filter(|i| may_look(&mut used, start + i * 10_000)).count() as u64;
        assert_eq!(burst, SAVED);
        assert!(may_look(&mut used, start + 2_000_000), "two seconds later there is one again");
    }
}
