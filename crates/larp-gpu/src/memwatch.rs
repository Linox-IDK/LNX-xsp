// GIMZZY - SPDX-License-Identifier: GPL-3.0-or-later
//! `LARP_MEMORY_WATCH` (on unless `0`): the memory figures in the log when the frame rate
//! falls apart, for reports of "it drops to a few frames and the whole PC gets slow".
//!
//! One thread looks every [`EVERY`]. It says one line a [`CALM`] while things run, and one
//! every look while the title's frames are under [`SLOW`] a second after they had been at
//! [`RUNNING`] or more (so not during the first loading). The lines are warnings so that they
//! are in the log without `detailed_log`. Nothing is on a frame's path.
//!
//! GIMZZY: while the title runs and the PC has under [`LOW_MB`] of memory left to give, a line
//! on screen says so for one look, at most once in [`AGAIN`] (`LARP_MEMORY_WARNING=0`: never).

use std::sync::Once;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const EVERY: Duration = Duration::from_secs(10);
const CALM: Duration = Duration::from_secs(60);
const SLOW: f64 = 10.0;
const RUNNING: f64 = 15.0;
const LOW_MB: u64 = 2048;
const AGAIN: Duration = Duration::from_secs(600);

/// Starts the thread once.
pub(crate) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !crate::switch_on("LARP_MEMORY_WATCH") {
            return;
        }
        let _ = std::thread::Builder::new().name("larp-memory-watch".into()).spawn(watch);
    });
}

/// What one look is to say.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Say {
    Nothing,
    Calm,
    Slow,
}

/// `fps` over the last look, whether the title ever ran, and the time since a line.
fn decide(fps: f64, ran: bool, since: Duration) -> Say {
    if ran && fps < SLOW {
        Say::Slow
    } else if since >= CALM {
        Say::Calm
    } else {
        Say::Nothing
    }
}

/// Whether the screen is to say that memory is nearly out: `commit_free` in MB, whether the
/// title ran, and the time since it last said so.
fn warns(commit_free: u64, ran: bool, since: Option<Duration>) -> bool {
    ran && commit_free < LOW_MB && since.is_none_or(|s| s >= AGAIN)
}

fn warning(commit_free: u64) -> crate::overlay::Panel {
    let (what, then) = words(commit_free);
    crate::overlay::notice::warning(&what, &then)
}

/// The warning's two lines. What runs out is Windows' commit limit, not the
/// RAM, which may well be free.
fn words(commit_free: u64) -> (String, String) {
    (
        format!("Windows is almost out of memory: {commit_free} MB left."),
        "The limit is RAM plus page file: close programs or enlarge it.".to_owned(),
    )
}

/// This process's memory: working set and private bytes in MB, page faults so far.
fn process() -> Option<(u64, u64, u32)> {
    // SAFETY: a plain structure of ours, its size given, filled by the call.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb);
        (ok != 0).then(|| (c.WorkingSetSize as u64 >> 20, c.PrivateUsage as u64 >> 20, c.PageFaultCount))
    }
}

/// The PC's memory in MB: free RAM, RAM in all, free commit, commit limit.
fn system() -> Option<[u64; 4]> {
    // SAFETY: a plain structure of ours, its size given, filled by the call.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0)
            .then(|| [m.ullAvailPhys >> 20, m.ullTotalPhys >> 20, m.ullAvailPageFile >> 20, m.ullTotalPageFile >> 20])
    }
}

/// The process's page faults at the last look that got them, and when.
struct Faults(Option<(u32, Instant)>);

impl Faults {
    /// Page faults a second since the last count there was. A look that got none keeps the one
    /// before: the next is measured over the time of both. The count wraps after 2^32.
    fn a_second(&mut self, count: Option<u32>, at: Instant) -> Option<f64> {
        let count = count?;
        let (before, then) = self.0.replace((count, at))?;
        Some(f64::from(count.wrapping_sub(before)) / at.duration_since(then).as_secs_f64().max(1.0))
    }
}

/// The PC's memory for one look, asked for at most once, and only for the warning on screen or a line.
fn look(warning_on: bool, say: Say, system: impl FnOnce() -> Option<[u64; 4]>) -> Option<[u64; 4]> {
    (warning_on || say != Say::Nothing).then(system).flatten()
}

/// The line in the log. What Windows or the card did not tell is "unknown", never 0. `video`: the
/// budget and the use of the card's memory, then of the shared, in MB; `game`: RAM and private
/// bytes in MB; `pc`: see [`system`].
fn line(say: Say, fps: f64, video: Option<[u64; 4]>, game: Option<(u64, u64)>, faults: Option<f64>, pc: Option<[u64; 4]>) -> String {
    let unknown = || "unknown".to_owned();
    let card = video.map_or_else(
        || "card unknown".into(),
        |[budget, used, shared_budget, shared]| format!("card {used} of {budget} MB budget, shared {shared} of {shared_budget} MB"),
    );
    let game = game.map_or_else(unknown, |(working, private)| format!("{working} MB in RAM, {private} MB private"));
    let faults = faults.map_or_else(unknown, |f| format!("{f:.0}"));
    let pc = pc.map_or_else(
        || "PC memory unknown".into(),
        |[free, ram, commit_free, commit]| format!("PC RAM free {free} of {ram} MB, commit free {commit_free} of {commit} MB"),
    );
    let collapsed = if say == Say::Slow { " (FRAMES COLLAPSED)" } else { "" };
    format!("memory{collapsed}: {fps:.1} fps; {card}; game {game}, {faults} page faults/s; {pc}")
}

fn watch() {
    let mut frames = crate::queue::presented();
    let mut looked = Instant::now();
    let mut said = Instant::now();
    let mut faults = Faults(process().map(|p| (p.2, looked)));
    let mut ran = false;
    let on = crate::switch_on("LARP_MEMORY_WARNING");
    let mut warned: Option<Instant> = None;
    let mut showing = false;
    loop {
        std::thread::sleep(EVERY);
        let now = crate::queue::presented();
        let seconds = looked.elapsed().as_secs_f64().max(1.0);
        let fps = now.saturating_sub(frames) as f64 / seconds;
        (frames, looked) = (now, Instant::now());
        let game = process();
        let faults_a_second = faults.a_second(game.map(|g| g.2), looked);
        let say = decide(fps, ran, said.elapsed());
        ran |= fps >= RUNNING;
        if showing {
            crate::overlay::hide_top();
            showing = false;
        }
        let pc = look(on, say, system);
        if on
            && let Some([_, _, free, _]) = pc
            && warns(free, ran, warned.map(|w| w.elapsed()))
        {
            crate::overlay::show_at_top(warning(free));
            (showing, warned) = (true, Some(Instant::now()));
            tracing::warn!("memory: {free} MB of commit left; said on screen");
        }
        if say == Say::Nothing {
            continue;
        }
        said = Instant::now();
        let video = crate::host::host().and_then(|h| h.video_memory()).map(|v| v.map(|b| b >> 20));
        tracing::warn!("{}", line(say, fps, video, game.map(|g| (g.0, g.1)), faults_a_second, pc));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collapse_is_said_at_once_and_loading_is_not_one() {
        let soon = Duration::from_secs(10);
        assert_eq!(decide(0.5, false, soon), Say::Nothing, "the first loading");
        assert_eq!(decide(0.5, true, soon), Say::Slow);
        assert_eq!(decide(30.0, true, soon), Say::Nothing);
        assert_eq!(decide(30.0, true, CALM), Say::Calm);
        assert_eq!(decide(0.0, false, CALM), Say::Calm);
    }

    #[test]
    fn low_memory_is_said_once_in_a_while() {
        assert!(warns(1000, true, None));
        assert!(!warns(1000, false, None), "the first loading");
        assert!(!warns(5000, true, None));
        assert!(!warns(1000, true, Some(Duration::from_secs(60))));
        assert!(warns(1000, true, Some(AGAIN)));
    }

    #[test]
    fn a_look_without_a_count_invents_no_page_faults() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut faults = Faults(Some((1000, start)));
        assert_eq!(faults.a_second(None, at(10)), None);
        assert_eq!(faults.a_second(Some(1020), at(20)), Some(1.0), "20 in the 20 seconds since the last count");
        assert_eq!(faults.a_second(Some(1030), at(30)), Some(1.0));
        // None at the start either: the first count is where it begins.
        let mut faults = Faults(None);
        assert_eq!(faults.a_second(Some(5_000_000), at(10)), None);
        assert_eq!(faults.a_second(Some(5_000_020), at(20)), Some(2.0));
        // The counter itself going round.
        assert_eq!(Faults(Some((u32::MAX - 2, start))).a_second(Some(3), at(1)), Some(6.0));
    }

    #[test]
    fn what_is_not_known_is_not_said_to_be_zero() {
        let (video, game, faults, pc) = (Some([8000, 5000, 16000, 0]), Some((9000, 12000)), Some(0.0), Some([700, 16000, 0, 40000]));
        let all = line(Say::Calm, 30.0, video, game, faults, pc);
        assert_eq!(
            all,
            "memory: 30.0 fps; card 5000 of 8000 MB budget, shared 0 of 16000 MB; game 9000 MB in RAM, 12000 MB private, \
             0 page faults/s; PC RAM free 700 of 16000 MB, commit free 0 of 40000 MB"
        );
        assert!(line(Say::Slow, 1.0, video, game, faults, pc).starts_with("memory (FRAMES COLLAPSED): 1.0 fps"));
        for (one, text) in [
            (line(Say::Calm, 30.0, None, game, faults, pc), "; card unknown;"),
            (line(Say::Calm, 30.0, video, None, faults, pc), "; game unknown, 0 page faults/s;"),
            (line(Say::Calm, 30.0, video, game, None, pc), " private, unknown page faults/s;"),
            (line(Say::Calm, 30.0, video, game, faults, None), "; PC memory unknown"),
        ] {
            assert!(one.contains(text), "{one}");
            assert_eq!(one.matches("unknown").count(), 1, "the rest is still said: {one}");
        }
    }

    #[test]
    fn the_system_is_asked_once_a_look_and_only_for_something() {
        let asked = |on, say| {
            let times = std::cell::Cell::new(0);
            let got = look(on, say, || {
                times.set(times.get() + 1);
                Some([1, 2, 3, 4])
            });
            assert_eq!(got.is_some(), times.get() > 0);
            times.get()
        };
        assert_eq!(asked(false, Say::Nothing), 0);
        assert_eq!(asked(true, Say::Nothing), 1);
        assert_eq!(asked(false, Say::Calm), 1);
        assert_eq!(asked(true, Say::Slow), 1);
    }

    #[test]
    fn the_system_answers() {
        assert!(process().is_some_and(|p| p.0 > 0 && p.1 > 0));
        assert!(system().is_some_and(|m| m[1] > 0 && m[3] >= m[2]));
    }

    #[test]
    fn the_warning_names_the_limit_that_ran_out_and_fits() {
        use crate::overlay::{Face, measure};
        let (what, then) = words(2047);
        assert!(what.contains("2047 MB"), "{what}");
        assert!(then.contains("page file"), "{then}");
        let room = crate::overlay::notice::room();
        assert!(measure(&what, Face::Strong, 20.0, 0.0) <= room, "{what}");
        assert!(measure(&then, Face::Body, 17.0, 0.0) <= room, "{then}");
    }
}
