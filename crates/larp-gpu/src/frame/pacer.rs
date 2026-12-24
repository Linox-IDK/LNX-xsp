// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_FRAME_PACING=1`: even frames when the PC does not reach the cap.
//!
//! The clock of [`super`] only holds back frames that are too fast for the
//! cap. Under it each frame is shown the moment it is ready, and its length
//! is whatever that frame cost: at a cap of 60 this PC's logs have frames of
//! 30 to 45 ms that differ from one to the next by 4 to 14 ms at the 95th
//! percentile, and by under 1 ms where the cap is reached.
//!
//! The pacer holds frames to an interval of its own, the shortest at which
//! about one frame in ten ([`LATE_SHARE`]) comes late. Each late frame makes
//! the interval a little longer and each one in time a little shorter, by
//! steps in the ratio that comes to rest at that share. A late frame is shown
//! at once and the next interval starts from it: no short frame to catch up.
//!
//! It works between two limits. The cap is one: an interval close to it is
//! left to the clock. The other keeps it from costing much: the interval is
//! not made longer than [`MOST_OVER`] times what frames have taken.

use std::time::{Duration, Instant};

/// The share of frames that may come late.
const LATE_SHARE: f64 = 0.1;
/// How much of the interval a late frame and one in time move it by, together.
const STEP: f64 = 0.02;
/// Steps down grow up to this many times while no frame is late, for a scene
/// that became lighter.
const FASTEST: f64 = 8.0;
/// The interval at most, over what frames have taken lately.
const MOST_OVER: f64 = 1.04;
/// Frames looked at before pacing starts, over an interval of the cap's
/// times [`START_OVER`]; it stops at [`STOP_OVER`].
const LEARN: usize = 30;
const START_OVER: f64 = 1.06;
const STOP_OVER: f64 = 1.03;
/// A wake later than the time by less than this is the timer's, not the frame's.
const SLACK: f64 = 0.0005;
/// Longer than this is a pause, not a frame.
const PAUSE: f64 = 0.25;
/// The longest interval held (15 frames a second).
const LONGEST: f64 = 1.0 / 15.0;

#[derive(Default)]
pub(super) struct Pacer {
    /// The interval held, seconds; 0 while learning.
    held: f64,
    /// When the last frame was to go (or went, if late).
    anchor: Option<Instant>,
    /// When the last frame went.
    went: Option<Instant>,
    /// The frame being held: when it arrived and when it is to go.
    waiting: Option<(Instant, Instant)>,
    /// The last frames' lengths while learning.
    learned: Vec<f64>,
    /// What frames take, from one going to the next arriving, averaged.
    work: f64,
    /// Frames in time since the last late one.
    in_time: u32,
}

impl Pacer {
    /// A frame arrived at `now` under a cap of `cap`: when it is to go, or
    /// `None` where the clock paces it.
    pub(super) fn arrived(&mut self, now: Instant, cap: Duration) -> Option<Instant> {
        self.waiting = None;
        let went = self.went?;
        if now.saturating_duration_since(went).as_secs_f64() > PAUSE {
            *self = Self::default();
            return None;
        }
        if self.held == 0.0 {
            return None;
        }
        let due = self.anchor? + Duration::from_secs_f64(self.held.max(cap.as_secs_f64()));
        self.waiting = Some((now, due));
        Some(due)
    }

    /// The frame that arrived last went at `now`.
    pub(super) fn went(&mut self, now: Instant, cap: Duration) {
        let cap = cap.as_secs_f64();
        let since = |t: Option<Instant>| t.map(|t| now.saturating_duration_since(t).as_secs_f64());
        let long = since(self.went);
        self.went = Some(now);
        let (Some((arrived, due)), Some(anchor)) = (self.waiting.take(), self.anchor) else {
            self.anchor = Some(now);
            if let Some(long) = long {
                self.learn(long, cap);
            }
            return;
        };
        // The schedule goes on from the time meant, so the timer's lateness
        // does not add up; from now, if the frame itself was late.
        let on_time = now.saturating_duration_since(due).as_secs_f64() < SLACK;
        self.anchor = Some(if on_time { due } else { now });
        let work = arrived.saturating_duration_since(anchor).as_secs_f64();
        self.work += (work.min(self.work * 2.0) - self.work) / LEARN as f64;
        if arrived.saturating_duration_since(due).as_secs_f64() > SLACK {
            self.in_time = 0;
            let longer = self.held * (1.0 + STEP * (1.0 - LATE_SHARE));
            self.held = longer.min(self.work * MOST_OVER).max(self.held).min(LONGEST);
        } else {
            self.in_time += 1;
            let quicker = (1.0 + f64::from(self.in_time) * LATE_SHARE).min(FASTEST);
            self.held *= 1.0 - STEP * LATE_SHARE * quicker;
        }
        if self.held < cap * STOP_OVER {
            *self = Self { anchor: self.anchor, went: self.went, ..Self::default() };
        }
    }

    /// A frame `long` seconds long, not held: once enough are seen, and most
    /// of them do not reach the cap, pacing starts at the middle one.
    fn learn(&mut self, long: f64, cap: f64) {
        if self.learned.len() == LEARN {
            self.learned.remove(0);
        }
        self.learned.push(long);
        if self.learned.len() < LEARN {
            return;
        }
        let mut sorted = self.learned.clone();
        sorted.sort_by(f64::total_cmp);
        let middle = sorted[LEARN / 2];
        if middle > cap * START_OVER {
            self.held = middle.min(LONGEST);
            self.work = middle;
            self.in_time = 0;
            self.learned.clear();
        }
    }

    /// The interval held, if one is.
    pub(super) fn held(&self) -> Option<Duration> {
        (self.held > 0.0).then(|| Duration::from_secs_f64(self.held))
    }
}

/// The pacer with what it did since its last line in the log.
pub(super) struct Paced {
    pacer: Option<Pacer>,
    frames: u32,
    held: u32,
    late: u32,
    waited: Duration,
}

impl Paced {
    pub(super) const fn new() -> Self {
        Self { pacer: None, frames: 0, held: 0, late: 0, waited: Duration::ZERO }
    }

    pub(super) fn arrived(&mut self, now: Instant, cap: Duration) -> Option<Instant> {
        let due = self.pacer.get_or_insert_default().arrived(now, cap);
        if let Some(due) = due {
            self.held += 1;
            self.late += u32::from(due < now);
            self.waited += due.saturating_duration_since(now);
        }
        due
    }

    pub(super) fn went(&mut self, now: Instant, cap: Duration) {
        let pacer = self.pacer.get_or_insert_default();
        pacer.went(now, cap);
        self.frames += 1;
        if self.frames == 600 {
            if self.held > 0 {
                tracing::info!(
                    "frame pacing (LNX_FRAME_PACING): of 600 frames {} held to an even interval, {} of them late, {:.2} ms \
                     waited each; the interval now {}",
                    self.held,
                    self.late,
                    self.waited.as_secs_f64() * 1000.0 / f64::from(self.held),
                    pacer.held().map_or("the cap's".to_owned(), |d| format!("{:.1} ms", d.as_secs_f64() * 1000.0)),
                );
            }
            *self = Self { pacer: self.pacer.take(), ..Self::new() };
        }
    }

    /// Switched off, or frame generation runs: what was learned goes.
    pub(super) fn off(&mut self) {
        if self.pacer.is_some() {
            *self = Self::new();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAP: Duration = Duration::from_micros(16_667);

    /// What a run looked like: frames a second, and the change from one frame to the next, ms, in
    /// the middle and at the 95th percentile.
    struct Run {
        fps: f64,
        change: f64,
        change95: f64,
        held: Option<Duration>,
    }

    /// Frames that take `work` ms each, `ahead` of which the title makes before it waits for one
    /// to go. `paced`: by the pacer; else by the cap's grid, as the clock does.
    fn run(work: &[f64], ahead: usize, paced: bool) -> Run {
        let start = Instant::now();
        let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
        let ms = |t: Instant| t.duration_since(start).as_secs_f64() * 1000.0;
        let cap = CAP.as_secs_f64() * 1000.0;
        let mut pacer = Pacer::default();
        let mut went = vec![0.0f64];
        let mut ready = 0.0f64;
        for w in work {
            let last = *went.last().unwrap();
            ready = ready.max(went[went.len().saturating_sub(1 + ahead)]) + w;
            let arrives = ready.max(last + 0.5);
            let grid = ((last / cap + 1e-6).floor() + 1.0) * cap;
            let goes = match paced.then(|| pacer.arrived(at(arrives), CAP)).flatten() {
                Some(due) => ms(due).max(arrives),
                None => grid.max(arrives),
            };
            if paced {
                pacer.went(at(goes), CAP);
            }
            went.push(goes);
        }
        let long: Vec<f64> = went.windows(2).map(|w| w[1] - w[0]).skip(100).collect();
        let mut change: Vec<f64> = long.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        change.sort_by(f64::total_cmp);
        Run {
            fps: 1000.0 * long.len() as f64 / long.iter().sum::<f64>(),
            change: change[change.len() / 2],
            change95: change[change.len() * 95 / 100],
            held: pacer.held(),
        }
    }

    /// Frame times around `base` ms with noise and one hitch in a hundred.
    fn frames(base: f64, n: usize) -> Vec<f64> {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        (0..n)
            .map(|_| {
                let noise = (0..6).map(|_| random()).sum::<f64>() - 3.0;
                base + noise * 2.2 + if random() < 0.01 { 8.0 + 30.0 * random() } else { 0.0 }
            })
            .collect()
    }

    #[test]
    fn frames_under_the_cap_go_evenly_for_little() {
        let work = frames(38.0, 4000);
        for ahead in [0, 1, 2] {
            let (as_ready, paced) = (run(&work, ahead, false), run(&work, ahead, true));
            assert!(paced.change < as_ready.change * 0.35, "{ahead}: {} to {}", as_ready.change, paced.change);
            assert!(paced.change95 < as_ready.change95 * 0.85, "{ahead}: {} to {}", as_ready.change95, paced.change95);
            assert!(paced.fps > as_ready.fps * 0.95, "{ahead}: {} to {} fps", as_ready.fps, paced.fps);
        }
    }

    #[test]
    fn frames_that_reach_the_cap_are_left_to_the_clock() {
        let paced = run(&frames(10.0, 2000), 1, true);
        assert_eq!(paced.held, None);
        assert!((paced.fps - 60.0).abs() < 0.2, "{} fps", paced.fps);
    }

    #[test]
    fn a_lighter_scene_is_followed() {
        let mut work = frames(42.0, 1000);
        work.extend(frames(24.0, 400));
        let held = run(&work, 1, true).held.expect("24 ms is still under the cap").as_secs_f64() * 1000.0;
        assert!((22.0..27.0).contains(&held), "{held} ms after 400 frames of 24 ms");
        work.extend(frames(9.0, 400));
        assert_eq!(run(&work, 1, true).held, None, "the cap is reached again");
    }

    #[test]
    fn alternating_frames_cost_no_more_than_a_tenth() {
        let work: Vec<f64> = frames(34.0, 4000).iter().enumerate().map(|(i, w)| w + if i % 2 == 0 { 5.0 } else { -5.0 }).collect();
        let (as_ready, paced) = (run(&work, 0, false), run(&work, 0, true));
        assert!(paced.fps > as_ready.fps * 0.88, "{} to {} fps", as_ready.fps, paced.fps);
        assert!(paced.change < as_ready.change * 0.5, "{} to {}", as_ready.change, paced.change);
    }

    #[test]
    fn after_a_pause_it_learns_again() {
        let start = Instant::now();
        let mut p = Pacer::default();
        let mut t = start;
        for _ in 0..100 {
            t += Duration::from_millis(30);
            let goes = p.arrived(t, CAP).map_or(t, |due| due.max(t));
            p.went(goes, CAP);
            t = goes;
        }
        assert!(p.held().is_some());
        t += Duration::from_secs(2);
        assert_eq!(p.arrived(t, CAP), None);
        p.went(t, CAP);
        assert_eq!(p.held(), None);
    }
}
