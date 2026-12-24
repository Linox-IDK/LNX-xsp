//! What turn is still to come, evenly (`LNX_FRAME_WARP_STEADY=0`: as before, the stick's curve
//! times a gain learned from the camera).
//!
//! - The title eases its stick camera in and out, which no gain of the stick follows. The stick
//!   is led by the turn the camera was last seen to make, as far as it is still held.
//! - A picture is warped now sooner, now later after its input was read, by milliseconds that do
//!   not show on the screen, where pictures follow each other evenly. A lead as long as each wait
//!   shakes the picture by the difference; it is made as long as the usual wait.
//! - A turn too slow to be late by a visible amount is left alone: the model moves whole pixels,
//!   and one pixel now and then is a shimmer.
//!
//! LARP More Better and VODKA (GPL-3.0-or-later, both after tomk134/vodka-fw) came to the same
//! three first; this is our own.

use super::ConsumedInput;

/// `LNX_FRAME_WARP_STEADY` is not `0`.
pub(super) fn on() -> bool {
    std::env::var("LNX_FRAME_WARP_STEADY").map_or(true, |v| v.trim() != "0")
}

/// A reading older than this says nothing (seconds).
const STALE: f64 = 0.15;

fn seconds(from: u64, to: u64) -> f64 {
    to.saturating_sub(from) as f64 * 1e-9
}

/// Eases `mean` towards `x`; the first value is taken whole.
fn ease(mean: &mut f64, x: f64, part: f64) {
    *mean = if *mean == 0.0 { x } else { *mean + (x - *mean) * part };
}

/// How much of a turn at `rate` (radians a second) is worth leading: none up to 1 degree a
/// second, all from 4.
fn worth(rate: [f64; 2]) -> f64 {
    let t = ((rate[0].hypot(rate[1]).to_degrees() - 1.0) / 3.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The camera's turn and the pace of the frames, as seen so far.
#[derive(Default)]
pub(super) struct Pace {
    /// The camera's turn (radians a second), when it was seen, and the usual frame (seconds).
    rate: [f64; 2],
    seen_at: u64,
    frame: f64,
    /// The stick over the last frame, shaped ([`super::stick_curve`]).
    held: [f64; 2],
    /// The usual wait from an input's reading to the warp (seconds).
    wait: f64,
}

impl Pace {
    /// A frame's camera turned by `turn` since the one before while the stick's sum grew by
    /// `stick`; `c` and `p` are the inputs the two were made from.
    pub(super) fn frame(&mut self, turn: [f64; 2], stick: [f64; 2], c: ConsumedInput, p: ConsumedInput, now: u64) {
        let dt = seconds(p.frame_ns, c.frame_ns);
        if dt <= 0.0 {
            return;
        }
        ease(&mut self.frame, dt, 0.1);
        let read = seconds(p.stick_ts, c.stick_ts);
        if p.stick_ts != 0 && read > 0.0 {
            self.held = stick.map(|s| s / read);
        }
        let fresh = self.seen_at != 0 && seconds(self.seen_at, now) < STALE;
        let seen = turn.map(|t| t / self.frame);
        // Slow turns over a quarter of a second, where unevenness is all there is to see; fast
        // ones over about a frame, where the start and the stop are.
        let speed = seen[0].hypot(seen[1]).max(self.rate[0].hypot(self.rate[1])).to_degrees();
        let over = 0.25 - 0.21 * ((speed - 4.0) / 36.0).clamp(0.0, 1.0);
        let part = if fresh { 1.0 - (-dt / over).exp() } else { 1.0 };
        for (rate, seen) in self.rate.iter_mut().zip(seen) {
            *rate = if *rate * seen < 0.0 { seen } else { *rate + (seen - *rate) * part };
        }
        self.seen_at = now;
    }

    /// The turn from the input of `from` to `now`. `mouse` is the mouse's own, measured; else
    /// the stick's, held at `stick` now. `read` is when this frame's input was read (`from` is
    /// later where a newer camera is known).
    pub(super) fn lead(&mut self, mouse: Option<[f64; 2]>, stick: [f64; 2], read: u64, from: u64, now: u64) -> [f64; 2] {
        let wait = seconds(read, now);
        if !(0.002..0.1).contains(&wait) {
            return mouse.unwrap_or_default();
        }
        ease(&mut self.wait, wait, 0.08);
        let even = (self.wait / wait).clamp(0.6, 1.6);
        let left = seconds(from, now);
        if let Some(turn) = mouse {
            let part = if left > 0.0 { worth(turn.map(|t| t / left)) } else { 1.0 };
            return turn.map(|t| t * even * part);
        }
        if self.seen_at == 0 || seconds(self.seen_at, now) >= STALE {
            return [0.0; 2];
        }
        // Let go or turned about, the stick leads nowhere; pushed on, a little further.
        let rate: [f64; 2] = std::array::from_fn(|i| {
            let (held, now) = (self.held[i], stick[i]);
            if held.abs() < 0.02 || held * now <= 0.0 { 0.0 } else { self.rate[i] * (now / held).min(1.25) }
        });
        let part = worth(rate);
        rate.map(|r| r * left * even * part)
    }
}

/// How evenly the camera turns from picture to picture, as drawn and as shown, for the log: the
/// change of the step between pictures. Shown above drawn: the warp shakes the picture.
#[derive(Default)]
pub(super) struct Shake {
    added: [f64; 2],
    steps: Option<([f64; 2], [f64; 2])>,
    drawn: f64,
    shown: f64,
    count: u32,
}

impl Shake {
    pub(super) fn cut(&mut self) {
        self.steps = None;
        self.added = [0.0; 2];
    }

    /// A picture whose camera turned by `turn` since the last is shown `added` further.
    pub(super) fn shown(&mut self, turn: [f64; 2], added: [f64; 2]) {
        let shown = std::array::from_fn(|i| turn[i] + added[i] - self.added[i]);
        self.added = added;
        if let Some((last_drawn, last_shown)) = self.steps.replace((turn, shown)) {
            let change = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
            self.drawn += change(turn, last_drawn);
            self.shown += change(shown, last_shown);
            self.count += 1;
        }
    }

    /// Drawn and shown since the last ask, in degrees (root mean square).
    pub(super) fn take(&mut self) -> [f64; 2] {
        let n = f64::from(self.count.max(1));
        let out = [self.drawn, self.shown].map(|s| (s / n).sqrt().to_degrees());
        (self.drawn, self.shown, self.count) = (0.0, 0.0, 0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::test_view;
    use super::super::{CameraTuning, PoseTracker, STICK_SCALE, stick_curve};
    use super::*;

    /// A pad held over at 34 pictures a second, the camera easing in to `speed` degrees a
    /// second, the frame's input read `wait` before the warp, give or take `uneven`
    /// milliseconds. The shake drawn and shown, and the last lead (degrees).
    fn run(steady: bool, speed: f64, uneven: f64) -> ([f64; 2], f64) {
        let mut tracker = PoseTracker::new(CameraTuning { orbit: 0.0, stick_pitch: 1.0, steady });
        let (frame, poll) = (29_400_000u64, 4_000_000u64);
        let shaped = stick_curve(0.8, 0.0).0;
        let turn_at = |ns: u64| {
            let t = ns as f64 * 1e-9;
            speed.to_radians() * (t - 0.25 * (1.0 - (-t / 0.25).exp()))
        };
        let mut seed = 7u32;
        let mut last = 0.0;
        for n in 1..240u64 {
            let read = n * frame / poll * poll;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let late = (f64::from(seed >> 16) / 65535.0 * 2.0 - 1.0) * uneven;
            let now = n * frame + (25_000_000.0 + late * 1e6) as u64;
            let sum = |ns: u64| (shaped * ns as f64 * 1e-9 * STICK_SCALE) as i64;
            tracker.stick_rx = 0.8;
            tracker.stick_last_ts_ns = now / poll * poll;
            tracker.consumed.stick_x = sum(now / poll * poll);
            let input = ConsumedInput { frame_ns: n * frame + 1, stick_ts: read, stick_x: sum(read), ..Default::default() };
            let view = test_view([0.0; 3], turn_at(read), 0.0);
            last = tracker.predict(&view, input, now, 0, false).turn[0].to_degrees();
            if n == 60 {
                tracker.shake.take();
            }
        }
        (tracker.shake.take(), last)
    }

    #[test]
    fn uneven_waits_shake_the_picture_less() {
        let (before, _) = run(false, 15.0, 8.0);
        let (after, lead) = run(true, 15.0, 8.0);
        println!("drawn, shown (degrees): before {before:?}, steady {after:?}, lead {lead}");
        assert!(after[1] < 0.6 * before[1], "{after:?} against {before:?}");
        // It still leads by the 25 ms and more the input is old.
        assert!((0.25..0.6).contains(&lead), "{lead}");
    }

    #[test]
    fn a_turn_too_slow_to_see_is_left_alone() {
        assert_eq!(run(true, 0.8, 5.0).1, 0.0);
    }

    #[test]
    fn a_stick_let_go_leads_nowhere() {
        let mut pace = Pace { rate: [1.0, 0.0], seen_at: 1, frame: 0.03, held: [0.5, 0.0], wait: 0.03 };
        assert_eq!(pace.lead(None, [0.0; 2], 1, 1, 30_000_001), [0.0; 2]);
        assert_eq!(pace.lead(None, [-0.5, 0.0], 1, 1, 30_000_001), [0.0; 2]);
        assert!(pace.lead(None, [0.5, 0.0], 1, 1, 30_000_001)[0] > 0.02);
    }

    #[test]
    fn the_shake_is_that_of_the_steps() {
        let mut shake = Shake::default();
        for n in 0..10 {
            shake.shown([0.01, 0.0], [if n % 2 == 0 { 0.002 } else { 0.0 }, 0.0]);
        }
        let [drawn, shown] = shake.take();
        assert!(drawn < 1e-9 && shown > 0.1);
    }
}
