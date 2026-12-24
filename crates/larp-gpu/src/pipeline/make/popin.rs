//! Leftover pop-in with `LARP_COMPILE_ASYNC=1` (8 Dec 2026). A draw whose
//! pipeline is not made yet is left out while the makers make it, so the
//! object shows up a frame or more late. In play these are mostly first
//! draws of pipelines released after the warm, loaded from their blob (about
//! 8 ms each once the driver's own cache holds them, `LARP_DRIVER_FILL`; the
//! urgent threads took an ask in under a millisecond when free), and, rarer,
//! pipelines compiled anew. Two switches, both off unless set:
//!
//! - `LARP_URGENT_HELP` (`1`: up to [`DEFAULT_HELPERS`] at once; a number
//!   of 2 or more: that many): the ordinary pipeline makers, idle in play
//!   once the warm is over, also take the asks handed to the urgent threads
//!   (`LARP_FIRST_DRAW=verify`) when more of those wait than urgent threads
//!   are free. A new area asks for tens of pipelines at once, and three
//!   urgent threads made them one after another: in one session an ask
//!   waited 655 ms to be taken, and its draws were left out all that time. A
//!   helper makes at normal priority (the makers sit below normal otherwise).
//! - `LARP_ASYNC_GRACE=<ms>` (1 to 30): before a draw is left out, the
//!   thread waits for its pipeline while the frame's grace lasts, one
//!   budget for all title threads together (as `super::wait` keeps its own),
//!   if the pipeline has a blob to load; a compile (a tenth of a second to
//!   seconds) is not waited for. Where the card is the limit, the title's
//!   threads idle most of each frame (the render thread waited on the card
//!   24.4 of 26.9 ms in one profile), but with frame generation Reflex spends
//!   that time asleep before the frame, so a frame with first draws can take
//!   up to the grace longer. In exchange, a pipeline made within it is drawn
//!   in its first frame instead of popping in.
//!
//! The counts are said every 20 s while they change and at the end
//! ("pop-in (LARP_URGENT_HELP, LARP_ASYNC_GRACE)").

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Pending, Queue, REQUESTED};

/// Helpers at once with `LARP_URGENT_HELP=1`.
const DEFAULT_HELPERS: u64 = 4;
/// The most grace a frame can have (`LARP_ASYNC_GRACE`).
const MAX_GRACE_MS: u64 = 30;

/// `LARP_URGENT_HELP`: how many ordinary makers may help at once (0: off).
pub(in crate::pipeline) fn helpers() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| {
        let n = match std::env::var("LARP_URGENT_HELP").as_deref().map(str::trim) {
            Err(_) | Ok("") | Ok("0") => 0,
            Ok("1") => DEFAULT_HELPERS,
            Ok(other) => match other.parse::<u64>() {
                Ok(n) => n.clamp(1, 24),
                Err(_) => {
                    tracing::warn!("pop-in: LARP_URGENT_HELP={other} is neither 1 nor a number of helpers; off");
                    0
                }
            },
        };
        if n != 0 {
            tracing::info!(
                helpers = n,
                "pop-in (LARP_URGENT_HELP): idle pipeline makers help the urgent threads with the asks of draws and \
                 creations in play when more wait than urgent threads are free"
            );
        }
        n
    })
}

/// `LARP_ASYNC_GRACE`: a frame's grace (zero: off).
pub(in crate::pipeline) fn grace() -> Duration {
    static GRACE: OnceLock<Duration> = OnceLock::new();
    *GRACE.get_or_init(|| {
        let ms = match std::env::var("LARP_ASYNC_GRACE").as_deref().map(str::trim) {
            Err(_) | Ok("") | Ok("0") => 0,
            Ok(other) => match other.parse::<u64>() {
                Ok(ms) => ms.min(MAX_GRACE_MS),
                Err(_) => {
                    tracing::warn!("pop-in: LARP_ASYNC_GRACE={other} is not a number of milliseconds; off");
                    0
                }
            },
        };
        if ms != 0 {
            tracing::info!(
                ms_a_frame = ms,
                "pop-in (LARP_ASYNC_GRACE): a draw whose pipeline has a blob to load waits for it while the frame's \
                 grace lasts (all title threads together) before it is left out (LARP_COMPILE_ASYNC)"
            );
        }
        Duration::from_millis(ms)
    })
}

/// A count, its total (µs) and the longest.
struct Timed([AtomicU64; 3]);

impl Timed {
    const fn new() -> Timed {
        Timed([const { AtomicU64::new(0) }; 3])
    }

    fn add(&self, took: Duration) {
        let us = took.as_micros() as u64;
        self.0[0].fetch_add(1, Relaxed);
        self.0[1].fetch_add(us, Relaxed);
        self.0[2].fetch_max(us, Relaxed);
    }

    fn n(&self) -> u64 {
        self.0[0].load(Relaxed)
    }

    fn text(&self) -> String {
        let ms = |i: usize| self.0[i].load(Relaxed) as f64 / 1e3;
        format!("{} in {:.1} ms, longest {:.1} ms", self.n(), ms(1), ms(2))
    }
}

// --- LARP_URGENT_HELP --------------------------------------------------------

/// Ordinary makers helping now; their makes, and their asks' time to taken.
static HELPING: AtomicU64 = AtomicU64::new(0);
static HELPED: Timed = Timed::new();
static HELPED_TAKEN: Timed = Timed::new();

thread_local! {
    /// On an ordinary maker: the ask it just took to help ([`take`]): when it
    /// was handed to the urgent threads (µs, `u64::MAX` unknown) and taken.
    static TOOK: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// Asks handed to the urgent threads and not taken yet.
fn waiting(queue: &Queue) -> u64 {
    queue.urgent.iter().filter(|p| p.queue_state.load(Relaxed) == REQUESTED).count() as u64
}

/// Whether an idle ordinary maker should be woken to help: helpers on, fewer
/// helping than allowed, and more asks waiting than urgent threads free.
/// Under the queue's lock (`super::start_urgent`).
pub(super) fn behind(queue: &Queue) -> bool {
    let max = helpers();
    max != 0 && HELPING.load(Relaxed) < max && waiting(queue) > super::first::urgent_free()
}

/// For an ordinary maker (`Queue::pop`, under the queue's lock): the next ask
/// handed to the urgent threads, if helpers are on, fewer than allowed help
/// now and more asks wait than urgent threads are free (an urgent thread,
/// at the highest priority, is the better maker when one is free). The
/// caller marks it as being made.
pub(super) fn take(queue: &mut Queue) -> Option<Arc<Pending>> {
    if !behind(queue) {
        return None;
    }
    let p = std::iter::from_fn(|| queue.urgent.pop_front()).find(|p| p.queue_state.load(Relaxed) == REQUESTED)?;
    HELPING.fetch_add(1, Relaxed);
    let taken = crate::host::now_us();
    TOOK.set(Some((p.urgent_at.swap(u64::MAX, Relaxed), taken)));
    Some(p)
}

/// On an ordinary maker after it took its next pipeline: whether it took an
/// ask to help ([`take`]); its (handed, taken) µs then, for [`helped`].
pub(in crate::pipeline) fn took() -> Option<(u64, u64)> {
    TOOK.take()
}

/// A helper made the ask it took (`took`: what [`took`] gave) in `made`.
pub(in crate::pipeline) fn helped((handed, taken): (u64, u64), made: Duration) {
    HELPING.fetch_sub(1, Relaxed);
    HELPED.add(made);
    if handed != u64::MAX {
        HELPED_TAKEN.add(Duration::from_micros(taken.saturating_sub(handed)));
    }
}

// --- LARP_ASYNC_GRACE ---------------------------------------------------------

/// Grace waits that ended with the pipeline made, and without.
static GRACE_MADE: Timed = Timed::new();
static GRACE_NOT_MADE: Timed = Timed::new();
/// Draws left out with no grace tried: the frame's was spent; the pipeline
/// had no blob to load (a compile).
static GRACE_SPENT: AtomicU64 = AtomicU64::new(0);
static GRACE_COMPILE: AtomicU64 = AtomicU64::new(0);

/// Waits for `p`, whose draw in frame `frame` would be left out
/// (`LARP_COMPILE_ASYNC`), while the frame's grace lasts, if it has a blob to
/// load; whether it is made now (then the draw goes ahead).
pub(in crate::pipeline) fn grace_wait(p: &Pending, frame: u64) -> bool {
    let grace = grace();
    if grace.is_zero() {
        return false;
    }
    // Made (or passed over) for its blob at the warm and released: a load.
    if !p.warmed.load(Relaxed) {
        GRACE_COMPILE.fetch_add(1, Relaxed);
        return false;
    }
    // The frame the grace belongs to, and what was waited of it (or is
    // taken by a thread waiting now); a thread gives back what it did not use.
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.0 != frame {
            *spent = (frame, Duration::ZERO);
        }
        let left = grace.saturating_sub(spent.1);
        spent.1 += left;
        left
    };
    if left.is_zero() {
        GRACE_SPENT.fetch_add(1, Relaxed);
        return false;
    }
    let started = Instant::now();
    {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineWait, frame);
        let _stutter = crate::stutters::wait(crate::stutters::Wait::Shader);
        super::until_made(p, left);
    }
    let waited = started.elapsed().min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        // A frame that began meanwhile has its own grace.
        if spent.0 == frame {
            spent.1 = spent.1.saturating_sub(left - waited);
        }
    }
    let made = p.made.get().is_some();
    let counted = if made { &GRACE_MADE } else { &GRACE_NOT_MADE };
    counted.add(waited);
    made
}

// --- the line -----------------------------------------------------------------

/// What the last line said (a 20 s line is said only when this changed).
static SAID: AtomicU64 = AtomicU64::new(0);

/// The line: every 20 s while the counts change (`super::super::blobs::save_soon`), and at the end.
pub(in crate::pipeline) fn say(at: &str) {
    if helpers() == 0 && grace().is_zero() {
        return;
    }
    let skipped = super::SKIPPED.load(Relaxed);
    let events = skipped
        + HELPED.n()
        + GRACE_MADE.n()
        + GRACE_NOT_MADE.n()
        + GRACE_SPENT.load(Relaxed)
        + GRACE_COMPILE.load(Relaxed);
    if at != "the end" {
        // At most every 20 s (the caller can come once a second).
        static LAST_MS: AtomicU64 = AtomicU64::new(0);
        let now = crate::host::now_ms();
        if now < LAST_MS.load(Relaxed) + 20_000 || SAID.swap(events, Relaxed) == events {
            return;
        }
        LAST_MS.store(now, Relaxed);
    }
    tracing::info!(
        at,
        draws_left_out = skipped,
        helpers = helpers(),
        helped = %HELPED.text(),
        helped_ask_to_taken = %HELPED_TAKEN.text(),
        grace_ms_a_frame = grace().as_millis() as u64,
        grace_waits_made = %GRACE_MADE.text(),
        grace_waits_not_made = %GRACE_NOT_MADE.text(),
        left_out_grace_spent = GRACE_SPENT.load(Relaxed),
        left_out_compiles = GRACE_COMPILE.load(Relaxed),
        "pop-in (LARP_URGENT_HELP, LARP_ASYNC_GRACE): draws left out while their pipeline is made \
         (LARP_COMPILE_ASYNC); urgent asks made by helping makers, and their time to taken; grace waits that ended \
         with the pipeline made (drawn in its first frame) and without; draws left out with the frame's grace \
         spent, and with a compile to wait for"
    );
}
