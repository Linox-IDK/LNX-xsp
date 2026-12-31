//! The performance panel, in the output's top left corner
//! ([`super::show_in_corner`]): the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it
//! runs, in brackets after the title's) and a graph of the last frames'
//! times, the same pair
//! for the slowest hundredth and thousandth of the last minute's frames and
//! for its longest frame, how busy the card is and what a frame copies, the
//! process's and the card's memory (the card's as use / the limit of the
//! kept textures / budget), what of the card's memory each of the layer's
//! pools holds (`crate::hostmem`), and the host pipelines made and being
//! made. Toggled with F9 (`larp_hle`'s
//! gameinput), shown from the start with `LARP_PERF_OVERLAY=1`. The
//! settings menu, in the middle, shows beside it.
//!
//! Hidden, a present reads one atomic here. Shown, each of the title's
//! frames at the host's present notes its time ([`frame`]), and four times a
//! second the panel is made anew from counts kept elsewhere: atomics, the
//! frame line's per-second figures ([`second`]) and the system's memory
//! queries; no lock of the submission path is taken.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Toggles of the panel so far, odd while it shows; [`UNREAD`] until the
/// environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let on = std::env::var("LARP_PERF_OVERLAY").is_ok_and(|v| !matches!(v.trim(), "" | "0"));
    let _ = TOGGLES.compare_exchange(UNREAD, u32::from(on), Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// [`TOGGLES`] modulo this says what shows: 0 nothing, 1 the whole panel,
/// 2 the compact one.
const STATES: u32 = 3;
const HIDDEN: u32 = 0;
const COMPACT: u32 = 2;

/// Steps the panel: hidden, whole, compact, hidden.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let _sampler = sampler::lock();
    if TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1) % STATES == HIDDEN {
        super::hide_corner();
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// Frames shown by a present beyond the one it was given: those Streamline's
/// frame generation adds to it.
pub(crate) fn presented_more(n: u64) {
    PRESENTS.fetch_add(n, Ordering::Relaxed);
}

/// Presents so far, generated frames with them (`crate::fpsrun`).
pub(crate) fn presents() -> u64 {
    PRESENTS.load(Ordering::Relaxed)
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent, and the megabytes of title
/// memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
pub(crate) fn second(busy_percent: f64, copied_mb: f64) {
    BUSY.store((busy_percent as f32).to_bits(), Ordering::Relaxed);
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
    cpu_second();
}

/// LNX-xsp: the game's CPU use over the last second, as a share of all the
/// PC's cores (`u32::MAX`: not known yet).
static CPU: AtomicU32 = AtomicU32::new(u32::MAX);

fn cpu_second() {
    use std::sync::Mutex;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    static LAST: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (zero, zero, zero, zero);
    // SAFETY: the current process's pseudo-handle and four FILETIMEs of ours.
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) } == 0 {
        return;
    }
    let busy = ft(k) + ft(u); // 100 ns units
    let now = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((then, was)) = *last {
        let wall = now.duration_since(then).as_nanos() as f64 / 100.0;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        if wall > 0.0 {
            let share = (busy.saturating_sub(was) as f64 / (wall * cores) * 100.0).clamp(0.0, 100.0);
            CPU.store((share as f32).to_bits(), Ordering::Relaxed);
        }
    }
    *last = Some((now, busy));
}

pub(crate) use sampler::frame;

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::super::Panel;
    use super::super::sheet::{FREE, Figures, GRAPH, compact, local_hitches, whole};
    use crate::hostmem::{Place, Pool};
    use super::{BUSY, COMPACT, COPIED, CPU, HIDDEN, Ordering, PRESENTS, STATES, TOGGLES, toggles};

    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    /// The lows have a figure from this many frames on.
    const LOWS_LEAST: usize = 100;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        /// The [`TOGGLES`] it was started at: shown again, it starts anew.
        toggles: u32,
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        /// The presents' count at the last refreshes, oldest first.
        presents: VecDeque<(Instant, u64)>,
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame() {
        if toggles() % STATES == HIDDEN {
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        if t % STATES == HIDDEN {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.toggles != t) {
            *held = Some(Sampler {
                toggles: t,
                last: now,
                times: VecDeque::with_capacity(GRAPH + 1),
                minute: VecDeque::new(),
                minute_ms: 0.0,
                refreshed: None,
                presents: VecDeque::with_capacity(PRESENT_SAMPLES + 1),
            });
        }
        let s = held.as_mut().expect("made above");
        if s.refreshed.is_some() {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            if s.times.len() > GRAPH {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.push_back((now, PRESENTS.load(Ordering::Relaxed)));
        if s.presents.len() > PRESENT_SAMPLES {
            s.presents.pop_front();
        }
        super::super::show_in_corner(s.panel());
    }

    /// A pool's colour, distinct from the others' on the panel's dark
    /// ground.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => [86, 156, 255],
            Pool::Textures => [255, 146, 72],
            Pool::Copies => [96, 206, 124],
            Pool::FedHeap => [236, 206, 76],
            Pool::Geometry => [184, 124, 255],
            Pool::RayTracing => [255, 98, 124],
            Pool::Bind => [80, 214, 214],
            Pool::FrameGen => [244, 124, 206],
            Pool::Sharpen => [140, 232, 176],
            Pool::Upload => [168, 196, 92],
            Pool::ReadBack => [204, 164, 126],
            Pool::Diagnostics => [164, 164, 196],
            Pool::AliasPool => [226, 232, 120],
        }
    }

    impl Sampler {
        fn panel(&self) -> Panel {
            // The title's frames of the last second; and while frame
            // generation runs what the swap chain was given.
            let each = crate::dlssfg::generated_each();
            let shown = match (self.presents.front(), self.presents.back()) {
                (Some(&(t0, c0)), Some(&(t1, c1))) if each > 0 && t1 > t0 => {
                    Some((c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64())
                }
                _ => None,
            };
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            let rate = (n > 0).then(|| (n as f32 * 1000.0 / sum, sum / n as f32));
            if self.toggles % STATES == COMPACT {
                return compact(rate.map(|r| r.0), (each > 0).then_some(shown));
            }
            let mut slowest: Vec<f32> = self.minute.iter().copied().collect();
            slowest.sort_by(|a, b| b.total_cmp(a));
            let low = |share: f32| {
                let k = ((slowest.len() as f32 * share).ceil() as usize).max(1);
                slowest[..k].iter().sum::<f32>() / k as f32
            };
            let enough = slowest.len() >= LOWS_LEAST;
            // LNX-xsp: hitches in the last minute: frames over twice the
            // mean of the 8 frames before them, so a change of pace (a
            // 120 fps menu, then 30 fps play) is not counted.
            // LARP_HITCH_GLOBAL=1: the old count, over the minute's median.
            let hitches = if !enough {
                0
            } else if std::env::var("LARP_HITCH_GLOBAL").is_ok_and(|v| v.trim() == "1") {
                let mid = slowest[slowest.len() / 2]; // already sorted, slowest first
                slowest.iter().take_while(|&&ms| ms > 2.0 * mid).count()
            } else {
                local_hitches(&self.minute)
            };
            // The card's last second, from the frame line.
            let [busy, copied, cpu] = [&BUSY, &COPIED, &CPU].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            let video = crate::host::host().and_then(|h| h.video_memory_groups()).map(|g| {
                let target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
                ([g[0][0], g[0][1]], [g[1][0], g[1][1]], Some(target))
            });
            let a = crate::hostmem::now();
            let mut pools: Vec<_> = a.largest(Place::Card).into_iter().map(|(p, bytes)| (p.name(), bytes, colour(p))).collect();
            if a.free[Place::Card as usize] > 0 {
                pools.push(("reserved, empty", a.free[Place::Card as usize], FREE));
            }
            pools.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            whole(&Figures {
                name: format!("LNX-XSP {}", crate::overlay::LNX_VERSION),
                rate,
                shown,
                times: self.times.iter().copied().collect(),
                slowest: enough.then(|| [low(0.01), low(0.001), slowest[0]]),
                hitches,
                card: (!busy.is_nan()).then_some((busy, Some(copied))),
                cpu: (!cpu.is_nan()).then_some(cpu),
                waits: crate::dlssfg::off_reason().map(|why| why.to_string()),
                upscaler: crate::dlss::panel_label().map(|l| l.to_string()),
                commit: crate::host::private_bytes(),
                video,
                idle: crate::vramfull::idle_summary().map(|idle| [idle.idle_30s_bytes, idle.unknown_bytes]),
                pools,
                pipelines: (made + loaded, Some(making), waiting),
            })
        }
    }
}
