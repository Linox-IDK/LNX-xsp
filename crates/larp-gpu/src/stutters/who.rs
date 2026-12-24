// LNX-xsp: the stutter recorder. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_STUTTERS_WHO=1` (off unless set): what every thread does in the
//! middle of a stutter, in `stutters.stacks.txt` beside `stutters.jsonl`.
//!
//! The recorder sees the waits it is told of. Where none covers a stutter,
//! the time went in the title's own work, and this names it. A thread of
//! ours looks at the moments that matter, while they last:
//! - the title's main thread has waited [`JOIN_MS`] for one of its job
//!   graphs (usually 1 ms): what its workers do then is what it waits for;
//! - a frame has become a long one ([`bar`]).
//!
//! A look ([`Sampler`]) has the threads that run, those that stand ready
//! with no processor free (many: the processor is full), and those that
//! wait, with their stacks. Cost: a wake every [`EVERY`]; at a look each
//! thread that works is held some tens of microseconds, one at a time. At
//! most [`A_MINUTE`] looks a minute and [`MOST`] a run.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::judge;
use crate::stallstacks::Sampler;

const EVERY: Duration = Duration::from_millis(3);
const JOIN_MS: u64 = 10;
const A_MINUTE: u32 = 40;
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
    frame: u64,
}

impl Done {
    fn next(&mut self, now: u64, join: [u64; 2], frame: [u64; 3]) -> Option<Why> {
        let waited = now.saturating_sub(join[0]);
        if join[0] != 0 && join[0] != self.join && waited >= JOIN_MS * 1000 {
            self.join = join[0];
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
    let (mut taken, mut minute) = (0u32, (0u64, 0u32));
    while taken < MOST {
        std::thread::sleep(EVERY);
        let now = super::now_us();
        let frame = [0, 1, 2].map(|i| FRAME[i].load(Relaxed));
        let Some(why) = done.next(now, [0, 1].map(|i| JOIN[i].load(Relaxed)), frame) else { continue };
        if now / 60_000_000 != minute.0 {
            minute = (now / 60_000_000, 0);
        }
        if minute.1 >= A_MINUTE {
            continue;
        }
        minute.1 += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_long_join_and_each_long_frame_is_looked_at_once() {
        let mut d = Done::default();
        let frame = [1_000_000, 7, 35_000];
        assert_eq!(d.next(1_020_000, [1_012_000, 5], frame), None, "8 ms of waiting, 20 of the frame");
        assert_eq!(d.next(1_023_000, [1_012_000, 5], frame), Some(Why::Join { ms: 11, graph: 5 }));
        assert_eq!(d.next(1_050_000, [1_012_000, 5], frame), None);
        assert_eq!(d.next(1_053_000, [0, 5], frame), Some(Why::Frame { ms: 53 }), "from 1.5 times the usual");
        assert_eq!(d.next(1_090_000, [0, 5], frame), None);
        assert_eq!(d.next(1_090_000, [0, 5], [1_091_000, 8, 35_000]), None);
        assert_eq!(d.next(9_000_000, [0, 5], [1_091_000, 8, 0]), None, "nothing usual yet");
    }
}
