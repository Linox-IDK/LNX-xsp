// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM_WHO=report`: who took the card memory that is in no pool of
//! [`crate::hostmem`]. The system's count of the card's memory in use is read
//! before and after pipelines are built, upscaler features are made and the
//! swap chain is made or resized; what it grew by is summed by which, and said
//! at the end of the account's line.
//!
//! Builds that overlap are one stretch, so nothing is counted twice. Whatever
//! else allocates during a stretch is counted with it: the figures are rough.

use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy)]
pub(crate) enum Who {
    Pipelines,
    Upscaler,
    SwapChain,
}

const NAMES: [&str; 3] = ["pipelines", "upscaler", "swap chain"];

#[derive(Clone, Copy, Default)]
struct Tally {
    running: u32,
    from: u64,
    bytes: i64,
    made: u64,
}

impl Tally {
    fn enter(&mut self, used: u64) {
        if self.running == 0 {
            self.from = used;
        }
        self.running += 1;
    }

    fn leave(&mut self, used: u64) {
        self.running -= 1;
        self.made += 1;
        if self.running == 0 {
            self.bytes += used as i64 - self.from as i64;
        }
    }
}

static TALLIES: Mutex<[Tally; 3]> = Mutex::new([Tally { running: 0, from: 0, bytes: 0, made: 0 }; 3]);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_VRAM_WHO").is_ok_and(|v| v.trim().eq_ignore_ascii_case("report")))
}

fn used() -> u64 {
    crate::host::host().and_then(|h| h.video_memory_groups()).map_or(0, |[own, _]| own[1])
}

fn tallies() -> std::sync::MutexGuard<'static, [Tally; 3]> {
    TALLIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Leaves the stretch when dropped, so a panic in `make` does not leave it open.
struct Stretch(Who);

impl Drop for Stretch {
    fn drop(&mut self) {
        let now = used();
        tallies()[self.0 as usize].leave(now);
    }
}

/// Runs `make`, counting what the card's memory grew by while it ran.
pub(crate) fn measure<T>(who: Who, make: impl FnOnce() -> T) -> T {
    if !on() {
        return make();
    }
    let now = used();
    tallies()[who as usize].enter(now);
    let _stretch = Stretch(who);
    make()
}

/// The end of the account's line; empty with the switch off.
pub(crate) fn line() -> String {
    if !on() {
        return String::new();
    }
    let all = *tallies();
    let parts: Vec<String> =
        NAMES.iter().zip(all).map(|(n, t)| format!("{n} {} ({} made)", t.bytes / (1 << 20), t.made)).collect();
    let more = crate::pieces::held_line() + &crate::shadow::held_line();
    format!("; grew while making, MB (LNX_VRAM_WHO): {}{more}", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::Tally;

    #[test]
    fn overlapping_builds_count_once() {
        let mut t = Tally::default();
        t.enter(100);
        t.enter(150);
        t.leave(200);
        assert_eq!(t.bytes, 0);
        t.leave(300);
        assert_eq!((t.bytes, t.made), (200, 2));
    }
}
