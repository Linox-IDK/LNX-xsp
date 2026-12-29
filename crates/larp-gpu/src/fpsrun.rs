//! LNX-xsp: the run in numbers, in `play.log`: the average FPS, the 1% low
//! and the most video memory used. Written at the end, and every ten minutes,
//! since a crash writes no end.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The frame times are counted in steps of this, milliseconds.
const STEP_MS: f32 = 0.25;
/// Steps up to a second. A longer frame is a load, and is not counted.
const STEPS: usize = 4000;
/// The frames from which there is something to say.
const LEAST: u64 = 100;
const EVERY: Duration = Duration::from_secs(600);

/// The frames so far.
pub(crate) struct Run {
    /// Per step: how many frames, and their time together.
    steps: [(u32, f32); STEPS],
    frames: u64,
    ms: f64,
    /// Frames that reached the screen, generated ones too.
    shown: u64,
    memory: u64,
    budget: u64,
}

impl Run {
    const fn new() -> Self {
        Self { steps: [(0, 0.0); STEPS], frames: 0, ms: 0.0, shown: 0, memory: 0, budget: 0 }
    }

    /// One of the title's frames took `ms`, and `shown` frames reached the screen with it.
    fn frame(&mut self, ms: f32, shown: u64) {
        let step = (ms / STEP_MS) as usize;
        if step >= STEPS {
            return;
        }
        self.steps[step].0 += 1;
        self.steps[step].1 += ms;
        self.frames += 1;
        self.ms += f64::from(ms);
        self.shown += shown;
    }

    fn memory(&mut self, used: u64, budget: u64) {
        if used >= self.memory {
            (self.memory, self.budget) = (used, budget);
        }
    }

    /// The rate the slowest hundredth of the frames ran at, on average.
    fn low(&self) -> f64 {
        let wanted = self.frames.div_ceil(100);
        let (mut left, mut ms) = (wanted, 0.0);
        for &(count, sum) in self.steps.iter().rev().filter(|s| s.0 > 0) {
            let take = left.min(u64::from(count));
            ms += f64::from(sum) / f64::from(count) * take as f64;
            left -= take;
            if left == 0 {
                break;
            }
        }
        wanted as f64 * 1000.0 / ms
    }

    fn line(&self) -> Option<String> {
        if self.frames < LEAST || self.ms <= 0.0 {
            return None;
        }
        let average = self.frames as f64 * 1000.0 / self.ms;
        let shown = self.shown as f64 * 1000.0 / self.ms;
        let mut said = format!(
            "{average:.1} average, {:.1} in the slowest 1%, over {:.1} minutes ({} frames; menus count, loads of over a second do not)",
            self.low(),
            self.ms / 60_000.0,
            self.frames
        );
        if shown > average * 1.2 {
            said += &format!("; {shown:.0} shown a second with frame generation");
        }
        if self.memory > 0 {
            let gb = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
            said += &format!("; video memory at most {:.1} of {:.1} GB", gb(self.memory), gb(self.budget));
        }
        Some(said)
    }
}

struct Live {
    run: Run,
    /// The last frame's time and count of presents, and when the run was last told.
    last: Option<(Instant, u64)>,
    told: Option<Instant>,
}

static LIVE: Mutex<Live> = Mutex::new(Live { run: Run::new(), last: None, told: None });

fn live() -> MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One of the title's frames reached the present.
pub(crate) fn frame() {
    let now = Instant::now();
    let presents = crate::overlay::perf::presents();
    let mut held = live();
    if let Some((then, was)) = held.last.replace((now, presents)) {
        held.run.frame(now.duration_since(then).as_secs_f32() * 1000.0, presents.saturating_sub(was));
    }
    if now.duration_since(*held.told.get_or_insert(now)) >= EVERY {
        held.told = Some(now);
        if let Some(line) = held.run.line() {
            tracing::info!("fps so far: {line}");
        }
    }
}

/// The video memory in use now, and what the system allows.
pub(crate) fn memory(used: u64, budget: u64) {
    live().run.memory(used, budget);
}

/// The end of the run.
pub(crate) fn summary() {
    if let Some(line) = live().run.line() {
        tracing::info!("fps this run: {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::Run;

    #[test]
    fn the_average_and_the_slowest_hundredth_are_told() {
        let mut run = Run::new();
        for _ in 0..990 {
            run.frame(20.0, 1);
        }
        for _ in 0..10 {
            run.frame(100.0, 1);
        }
        run.memory(6 << 30, 7 << 30);
        run.memory(5 << 30, 7 << 30);
        let said = run.line().expect("a line");
        assert!(said.contains("48.1 average"), "{said}");
        assert!(said.contains("10.0 in the slowest 1%"), "{said}");
        assert!(said.contains("at most 6.0 of 7.0 GB"), "{said}");
        assert!(!said.contains("frame generation"), "{said}");
    }

    #[test]
    fn loads_are_left_out_and_a_few_frames_say_nothing() {
        let mut run = Run::new();
        for _ in 0..50 {
            run.frame(20.0, 1);
        }
        assert_eq!(run.line(), None);
        for _ in 0..150 {
            run.frame(20.0, 2);
        }
        run.frame(5_000.0, 1);
        let said = run.line().expect("a line");
        assert!(said.contains("50.0 average"), "{said}");
        assert!(said.contains("shown a second with frame generation"), "{said}");
    }
}
