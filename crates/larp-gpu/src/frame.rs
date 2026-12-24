//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

mod pacer;

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);

/// When the last frame began, for even pacing ([`even_pacing`]).
static LAST_BEGIN: Mutex<Option<Instant>> = Mutex::new(None);

/// `LARP_EVEN_PACING=1`: frames begin at least one interval apart, never sooner to catch up (see
/// [`wait`]). Off unless set. (Zelbrad/VIda-LARP 6426a77, as larp-frontier v2026.12.07.03 ports it.)
fn even_pacing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_EVEN_PACING").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("frame pacing: even (a frame begins at least one interval after the last, never sooner to catch up)");
        }
        on
    })
}

/// The flip event: the title waits for it before each present.
const FLIP: u32 = 2;

/// `LNX_FRAME_PACING` ([`pacer`]) as the menu sets it: 0 not set, 1 off, 2 on.
static PACING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PACER: Mutex<pacer::Paced> = Mutex::new(pacer::Paced::new());

/// Turns even frames under the cap on or off, at once; `None`: as
/// `LNX_FRAME_PACING` says (off unless `1`).
pub fn set_pacing(on: Option<bool>) {
    PACING.store(on.map_or(0, |on| 1 + u8::from(on)), Ordering::Relaxed);
}

/// Frame generation shows frames at its own pace, so the pacer rests.
fn pacing() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = match PACING.load(Ordering::Relaxed) {
        0 => *ENV.get_or_init(|| std::env::var("LNX_FRAME_PACING").is_ok_and(|v| v.trim() == "1")),
        set => set == 2,
    };
    on && crate::dlssfg::generated_each() == 0
}

fn paced() -> std::sync::MutexGuard<'static, pacer::Paced> {
    PACER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sleeps until `due`, its last millisecond awake: a sleep ends up to half a
/// millisecond late.
fn sleep_until(due: Instant) {
    const AWAKE: Duration = Duration::from_millis(1);
    let left = due.saturating_duration_since(Instant::now());
    if left > AWAKE {
        std::thread::sleep(left - AWAKE);
    }
    while Instant::now() < due {
        std::hint::spin_loop();
    }
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let interval = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    tracing::info!(?interval, "frame interval: asked by the title");
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// The clock's interval now (a sixtieth before the title set one).
fn clock_interval() -> Duration {
    clock().as_ref().map_or(SIXTIETH, |c| c.interval)
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let (mut tick, mut wait) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if limit < clock_interval() {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    let even = origin && even_pacing() && limit >= clock_interval();
    // `LNX_FRAME_PACING`: a flip the pacer holds goes when it says.
    let flip = kind == FLIP && limit >= clock_interval() && pacing();
    let arrived = Instant::now();
    let due = if flip { paced().arrived(arrived, clock_interval()) } else { None };
    if let Some(due) = due {
        wait = due.saturating_duration_since(arrived).min(limit);
        // (The tick that passed, if one did.)
        if tick > last(kind).load(Ordering::Relaxed) + 1 {
            tick -= 1;
        }
    } else if even {
        // Even pacing (`LARP_EVEN_PACING=1`): a frame begins one interval after the last one
        // began, or at once if it is late, but never sooner. On the grid a late frame is
        // followed by one begun at once to catch up (presents 14 ms apart after 45 ms ones at a
        // 33 ms cap), which frame generation shows as a judder.
        let begun = *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        wait = begun.map_or(Duration::ZERO, |b| (b + clock_interval()).saturating_duration_since(now));
    } else if limit >= wait
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    crate::framewaits::slept(wait.min(limit).as_micros() as u64);
    let hr = if wait > limit {
        std::thread::sleep(limit);
        TIMEOUT
    } else {
        if due.is_some() {
            sleep_until(arrived + wait);
        } else {
            std::thread::sleep(wait);
        }
        last(kind).fetch_max(tick, Ordering::Relaxed);
        if flip {
            paced().went(Instant::now(), clock_interval());
        } else if kind == FLIP {
            paced().off();
        }
        if even {
            // The begin kept on the even schedule when on time (the sleep's few hundred
            // microseconds over do not add up), moved to now when late.
            let now = Instant::now();
            let mut begun = LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
            let target = begun.map_or(now, |b| b + clock_interval());
            *begun = Some(if now.saturating_duration_since(target) < Duration::from_millis(2) { target } else { now });
        }
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        crate::reflex::submit_begin();
        crate::submitphases::origin(); // `LARP_SUBMIT_PHASES`, `LARP_HEAP_FEED_CUT`
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Times the title's own call with frames of 22 to 34 ms, as ready and paced.
    #[test]
    #[ignore = "takes 15 s and wants an idle PC"]
    fn flips_go_evenly_on_this_pc() {
        let run = |on| {
            set_pacing(Some(on));
            let mut seed = 1u32;
            let mut went = Vec::new();
            for _ in 0..260 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                std::thread::sleep(Duration::from_micros(u64::from(22_000 + (seed >> 16) % 12_000)));
                assert_eq!(wait(std::ptr::null_mut(), FLIP, 1000, std::ptr::null(), 0, std::ptr::null_mut()), S_OK);
                went.push(Instant::now());
            }
            let long: Vec<f64> = went.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).skip(60).collect();
            let mut change: Vec<f64> = long.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
            change.sort_by(f64::total_cmp);
            let (middle, high) = (change[change.len() / 2], change[change.len() * 95 / 100]);
            let fps = 1000.0 * long.len() as f64 / long.iter().sum::<f64>();
            println!("pacing {on}: {fps:.1} fps, change between frames {middle:.2} ms, 95th percentile {high:.2}");
            (fps, middle)
        };
        let (as_ready, paced) = (run(false), run(true));
        set_pacing(None);
        assert!(paced.1 < as_ready.1 * 0.5 && paced.0 > as_ready.0 * 0.85);
    }
}
