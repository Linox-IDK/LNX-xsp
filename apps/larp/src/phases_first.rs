//! `LNX_PHASES_LONG_FIRST=1`: a recording thread about to take the oldest
//! task of a row may take a long one further back instead, by rules.
//!
//! `subrender_order.rs` tells what the ring, the tasks and the row are. Its
//! own order (the default, and what runs with this switch unset) sorts every
//! task in the ring by length and looks at nothing else. Here the title's
//! order stays, and a task is only moved to the front when a thread is about
//! to take one, and only if ([`pick`]):
//! - it took [`LONG_US`] or more in the rows before, and is longer than the
//!   oldest by more than an eighth;
//! - what it waits for is there. A list may name a semaphore (its first
//!   word), which the thread that took the task waits on before it records:
//!   a task moved ahead of the one that releases it would hold its thread;
//! - no null lies between: a row's end is never passed;
//! - it is fewer than [`REACH`] numbers above the oldest;
//! - it does not build ray-tracing structures while an older one that does
//!   is not done, and does not need the view heap's buffer pass while that
//!   is still to be taken and an older one needs it too
//!   (`larp_hle::recorder`). A task not measured yet counts as doing both;
//! - at most [`AHEAD`] run ahead at once, and two threads always take the
//!   oldest;
//! - enough command chunks are left for all. The title deals shares to the
//!   oldest tasks and a reserve to the rest, and a task that finds the
//!   reserve empty sleeps until it is among the oldest. The two threads that
//!   take the oldest keep the row going then. (The default order raises the
//!   reserve; this one leaves the title's.)
//!
//! What is submitted, and in which order, is the title's: the render thread
//! goes by the tasks' records, not by the ring.
//!
//! Two calls of the recording threads are replaced, no more: the one that
//! locks the ring before a take, and the one that records a task. Both are
//! ordinary calls to ordinary functions, so ours are plain functions of the
//! same signature: no register is saved by hand, no return address changed.
//! The code around both is compared first; on any difference nothing is
//! placed.
//!
//! The idea and its hazards were learnt from Mandy's
//! `LEONIDA_PHASES_LONG_FIRST`, itself after skuza-oss/vodka
//! (GPL-3.0-or-later both); the code is ours.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::time::Instant;

use larp_hle::recorder;
use larp_loader::callhook;

use crate::subrender_order as row;
use row::{REACH, RING_LEN};

/// A task shorter than this is never moved. (Lists are only written down on
/// these threads, so tasks are shorter than in layers that translate there.)
const LONG_US: u32 = 1_000;
/// Tasks ahead of their turn at once, at most.
const AHEAD: usize = 4;
/// Threads that always take the oldest.
const KEEPERS: usize = 2;
/// Chunks of the reserve below which nothing is moved, at most; less where
/// the title deals a small one.
const FEW_CHUNKS: u32 = 8;

/// The call that locks the ring before a take, and the code from the task
/// taken to the call that records it, with the wait for its semaphore.
const TAKE_CALL: usize = 0x043c_42ac;
const TAKEN_CODE: (usize, usize, u64) = (0x043c_42e1, 0x33, 0xbbdd_3ba5_e216_258e);
/// In a task: its number in the row (`u32`).
const NUMBER: usize = 0x2c;

/// What `LNX_PHASES_LONG_FIRST` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// As without it: `LARP_RECORD_ORDER` chooses.
    Unset,
    /// The title's order.
    Title,
    /// Long ones first, held to the rules here.
    Held,
}

fn parse(text: Option<&str>) -> Option<Asked> {
    match text.map(str::trim) {
        None | Some("") => Some(Asked::Unset),
        Some("0") => Some(Asked::Title),
        Some("1") => Some(Asked::Held),
        Some(_) => None,
    }
}

pub fn asked() -> Asked {
    let text = std::env::var("LNX_PHASES_LONG_FIRST").ok();
    parse(text.as_deref()).unwrap_or_else(|| {
        tracing::warn!("recording tasks: LNX_PHASES_LONG_FIRST={} is not 0 or 1; as if unset", text.unwrap_or_default());
        Asked::Unset
    })
}

/// A task in the ring, as a thread about to take one sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Queued {
    number: u32,
    /// How long its list took in the rows before (0: not known).
    us: u32,
    ready: bool,
    asks: bool,
    builds: bool,
}

/// What the tasks being recorded hold back.
#[derive(Clone, Copy, Debug, Default)]
struct Now {
    pass_due: bool,
    asking: bool,
    building: bool,
}

/// The place in `queue` (the ring from its oldest task to the row's end) of
/// the task to take, and whether a longer one was left for the buffer pass
/// or for the order of the builds.
fn pick(queue: &[Queued], now: Now) -> (usize, bool) {
    let Some(oldest) = queue.first() else { return (0, false) };
    let mut best = (0, if oldest.ready { oldest.us } else { 0 });
    let mut left = false;
    let (mut asked, mut built) = (now.asking || oldest.asks, now.building || oldest.builds);
    for (at, q) in queue.iter().enumerate().skip(1) {
        if q.number.wrapping_sub(oldest.number) >= REACH as u32 {
            break;
        }
        if q.ready && q.us >= LONG_US && q.us > best.1.saturating_add(best.1 / 8) {
            if (q.builds && built) || (q.asks && asked && now.pass_due) {
                left = true;
            } else {
                best = (at, q.us);
            }
        }
        asked |= q.asks;
        built |= q.builds;
    }
    (best.0, left)
}

/// How many of `threads` may run a task ahead of its turn at once.
fn most_ahead(threads: usize) -> usize {
    threads.saturating_sub(KEEPERS).min(AHEAD)
}

/// Whether too few chunks are left to move a task: `left` in the reserve,
/// `dealt` the most seen in it.
fn few_chunks(left: u32, dealt: u32) -> bool {
    left < (dealt / 3).clamp(1, FEW_CHUNKS)
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicU32 = AtomicU32::new(0);
/// Tasks under way that were moved, that need the pass, that build.
static UNDER_WAY: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// Whether the list at each place ([`row::place`]) ever built a structure.
static BUILDS: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
static DEALT: AtomicU32 = AtomicU32::new(0);

/// Since the last line: tasks recorded, moved, takes that left a longer one
/// for the pass or the builds, for want of chunks; the longest task's
/// microseconds.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// What a thread took: moved ahead, needs the pass, builds.
type Taken = [bool; 3];

thread_local! {
    static TAKEN: Cell<Taken> = const { Cell::new([false; 3]) };
}

/// The task under way, counted until this is dropped.
struct UnderWay(Taken);

impl Drop for UnderWay {
    fn drop(&mut self) {
        for (count, on) in UNDER_WAY.iter().zip(self.0) {
            count.fetch_sub(u32::from(on), Relaxed);
        }
    }
}

/// The ring's words and the tasks', in the title's image or a test's memory.
#[derive(Clone, Copy)]
struct Ring {
    base: usize,
    entries: usize,
    taken: usize,
    count: usize,
    tasks: usize,
}

impl Ring {
    fn of(base: usize) -> Self {
        Self {
            base,
            entries: base + row::RING,
            taken: base + row::TAKEN,
            count: base + row::COUNT,
            tasks: base + row::TASKS,
        }
    }

    fn is_task(&self, task: usize) -> bool {
        task.checked_sub(self.tasks).is_some_and(|at| at % row::TASK == 0 && at / row::TASK < RING_LEN)
    }

    /// Looks at the ring and moves the task to take now to its front; what
    /// the front holds then. `may_move`: asked only if there is more than one.
    ///
    /// # Safety
    /// These are the title's ring and tasks, and this thread holds the
    /// ring's lock and takes its front next.
    unsafe fn choose(&self, may_move: impl FnOnce() -> bool, now: impl FnOnce() -> Now, few: impl FnOnce() -> bool) -> Taken {
        // SAFETY: the ring's words, under its lock.
        let (taken, count) = unsafe { (row::read::<u32>(self.taken) as usize, row::read::<u32>(self.count) as usize) };
        if count == 0 || count > RING_LEN || taken >= RING_LEN {
            return [false; 3];
        }
        let slot = |k: usize| (self.entries as *mut u64).wrapping_add((taken + 1 + k) % RING_LEN);
        let look = if count > 1 && may_move() { count } else { 1 };
        let mut tasks = [0u64; RING_LEN];
        let mut queue = [Queued::default(); RING_LEN];
        let mut n = 0;
        while n < look {
            // SAFETY: an entry of the ring.
            let task = unsafe { slot(n).read() };
            if !self.is_task(task as usize) {
                // A null: the row's end.
                break;
            }
            // SAFETY: a task made and not taken; its list lives as long.
            let q = unsafe { self.look(task) };
            if n > 0 && q.number <= queue[n - 1].number {
                // Not the ring this is written for: the title's order.
                n = 1;
                break;
            }
            (tasks[n], queue[n]) = (task, q);
            n += 1;
        }
        if n == 0 {
            return [false; 3];
        }
        let (mut at, left) = if n > 1 { pick(&queue[..n], now()) } else { (0, false) };
        COUNTS[2].fetch_add(u64::from(left), Relaxed);
        if at > 0 && few() {
            at = 0;
            COUNTS[3].fetch_add(1, Relaxed);
        }
        if at > 0 {
            // SAFETY: entries of the ring, under its lock; the same tasks,
            // the others in their order.
            unsafe {
                for k in (1..=at).rev() {
                    slot(k).write(tasks[k - 1]);
                }
                slot(0).write(tasks[at]);
            }
            COUNTS[1].fetch_add(1, Relaxed);
        }
        [at > 0, queue[at].asks, queue[at].builds]
    }

    /// # Safety
    /// `task` is a task made and not done, whose list lives.
    unsafe fn look(&self, task: u64) -> Queued {
        // SAFETY: the task's words, and its list's; the semaphore a list
        // names lives as long as the list, and its first word is the count
        // the title's threads step (below 0: released ahead, no wait).
        let (number, ready, key) = unsafe {
            let list = row::read::<u64>(task as usize) as usize;
            let waits = row::read::<usize>(list);
            let ready = waits == 0 || (*(waits as *const AtomicI32)).load(Acquire) < 0;
            (row::read::<u32>(task as usize + NUMBER), ready, row::key_of(self.base, task))
        };
        match row::place(key, false).filter(|_| row::took(key) != 0) {
            Some(i) => Queued {
                number,
                us: row::took(key),
                ready,
                asks: recorder::asks(i as u16 + 1),
                builds: BUILDS[i].load(Relaxed),
            },
            None => Queued { number, us: 0, ready, asks: true, builds: true },
        }
    }
}

/// In place of the recording threads' call that locks the ring before they
/// take its front: the lock, then the choice of the front.
extern "system" fn lock_and_choose(lock: usize) -> usize {
    let base = BASE.load(Relaxed);
    // SAFETY: the function the title's call named.
    let title: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(base + row::LOCK) };
    let locked = title(lock);
    let under_way = |k: usize| UNDER_WAY[k].load(Relaxed);
    // SAFETY: this thread holds the ring's lock and takes its front next.
    let taken = unsafe {
        Ring::of(base).choose(
            || under_way(0) < MOST.load(Relaxed),
            || Now { pass_due: recorder::pass_due(), asking: under_way(1) != 0, building: under_way(2) != 0 },
            || {
                // SAFETY: the title's reserve word, stepped with interlocked instructions.
                let left = (*((base + row::RESERVE) as *const AtomicU32)).load(Relaxed);
                few_chunks(left, DEALT.fetch_max(left, Relaxed).max(left))
            },
        )
    };
    // Under the lock: who takes next finds it counted.
    for (count, on) in UNDER_WAY.iter().zip(taken) {
        count.fetch_add(u32::from(on), Relaxed);
    }
    TAKEN.set(taken);
    locked
}

/// In place of the recording threads' call that records a task: the same
/// call, timed, with its task named to the layer.
extern "system" fn record(task: usize, context: usize, second: usize) -> usize {
    let base = BASE.load(Relaxed);
    // SAFETY: the function the title's call named.
    let title: extern "system" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(base + row::RUN) };
    let _under_way = UnderWay(TAKEN.take());
    // SAFETY: the task the thread took from the ring.
    let key = unsafe { row::key_of(base, task as u64) };
    let place = row::place(key, true);
    let work = recorder::working(place.map_or(0, |i| i as u16 + 1));
    let began = Instant::now();
    let result = title(task, context, second);
    let us = began.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
    if let Some(i) = place
        && work.built()
        && !BUILDS[i].swap(true, Relaxed)
    {
        tracing::debug!(list = i, "recording tasks: this one builds ray-tracing structures; it stays behind older ones that do");
    }
    drop(work);
    row::learn(key, us);
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[4].fetch_max(u64::from(us), Relaxed);
    report();
    result
}

/// Every 30 s, what was done per frame.
fn report() {
    static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(30);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    let s = STARTED.get_or_init(Instant::now).elapsed().as_secs();
    let next = NEXT.load(Relaxed);
    if s < next || NEXT.compare_exchange(next, s + 30, Relaxed, Relaxed).is_err() {
        return;
    }
    let now = recorder::frames();
    let frames = now.saturating_sub(FRAMES.swap(now, Relaxed)).max(1);
    let [tasks, moved, held, short, longest] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    let per = |n: u64| n as f64 / frames as f64;
    tracing::info!(
        "recording tasks (LNX_PHASES_LONG_FIRST=1) per frame over {frames} frames: {:.1} recorded, {:.2} started ahead of their turn, \
         {:.2} takes left a longer one in place (buffer pass or structure builds), {:.2} for want of command chunks; the longest \
         took {:.1} ms",
        per(tasks),
        per(moved),
        per(held),
        per(short),
        longest as f64 / 1e3,
    );
}

/// Replaces the two calls in the image at `base`.
///
/// # Safety
/// `base` is the title's mapped image, `subrender_order`'s check found its
/// code as the build has it, the recording threads are set up
/// (`subrender::count`), and no title code runs yet.
pub unsafe fn install(base: usize) {
    let (at, len, fnv) = TAKEN_CODE;
    let code = |at: usize, len: usize| row::bytes(base, at, len);
    let calls = [(row::RUN_CALL, row::RUN, record as *const () as usize), (TAKE_CALL, row::LOCK, lock_and_choose as *const () as usize)];
    let known = row::fnv1a64(code(at, len)) == fnv
        && calls.iter().all(|&(site, target, _)| callhook::is_call_to(code(site, 5), base + site, base + target));
    if !known {
        tracing::warn!("recording tasks: the title's code is not the build's here; its own order stays (LNX_PHASES_LONG_FIRST=1)");
        return;
    }
    let threads = crate::subrender::count();
    let most = most_ahead(threads);
    BASE.store(base, Relaxed);
    MOST.store(most as u32, Relaxed);
    for (site, _, ours) in calls {
        let mut old = [0u8; 5];
        old.copy_from_slice(code(site, 5));
        // SAFETY: the caller's promise; ours has the signature of the
        // function called there. The first alone only times the tasks.
        if let Err(e) = unsafe { larp_loader::call_site(base + site, &old, ours) } {
            tracing::warn!(
                "recording tasks: the call at {:#x} not replaced: {e}; the title's own order stays (LNX_PHASES_LONG_FIRST=1)",
                row::PREFERRED + site
            );
            return;
        }
    }
    tracing::info!(
        threads,
        "recording tasks: long ones ahead of their turn, at most {most} at once, by rules (LNX_PHASES_LONG_FIRST=1; =0: the \
         title's order; unset: longest first, all of them)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(number: u32, us: u32) -> Queued {
        Queued { number, us, ready: true, ..Queued::default() }
    }

    const DUE: Now = Now { pass_due: true, asking: false, building: false };

    #[test]
    fn the_switch() {
        assert_eq!(parse(None), Some(Asked::Unset));
        assert_eq!(parse(Some(" ")), Some(Asked::Unset));
        assert_eq!(parse(Some("0")), Some(Asked::Title));
        assert_eq!(parse(Some(" 1 ")), Some(Asked::Held));
        assert_eq!(parse(Some("yes")), None);
    }

    #[test]
    fn the_longest_is_taken_if_long_and_clearly_longer() {
        assert_eq!(pick(&[], DUE), (0, false));
        assert_eq!(pick(&[q(0, 200), q(1, 5_000), q(2, 9_000)], DUE), (2, false));
        assert_eq!(pick(&[q(0, 200), q(1, 900)], DUE), (0, false), "short");
        assert_eq!(pick(&[q(0, 8_000), q(1, 9_000)], DUE), (0, false), "near equal");
    }

    #[test]
    fn one_that_waits_stays_and_an_oldest_that_waits_is_passed() {
        let waits = Queued { ready: false, ..q(1, 9_000) };
        assert_eq!(pick(&[q(0, 200), waits, q(2, 3_000)], DUE), (2, false));
        assert_eq!(pick(&[Queued { ready: false, ..q(0, 9_000) }, q(1, 2_000)], DUE), (1, false));
    }

    #[test]
    fn none_is_taken_beyond_reach() {
        assert_eq!(pick(&[q(5, 200), q(5 + REACH as u32, 9_000)], DUE).0, 0);
        assert_eq!(pick(&[q(5, 200), q(4 + REACH as u32, 9_000)], DUE).0, 1);
    }

    #[test]
    fn builders_keep_their_order() {
        let b = |n, us| Queued { builds: true, ..q(n, us) };
        assert_eq!(pick(&[b(0, 200), b(1, 9_000), q(2, 3_000)], DUE), (2, true));
        assert_eq!(pick(&[q(0, 200), b(1, 100), b(2, 9_000)], DUE), (0, true));
        assert_eq!(pick(&[q(0, 200), b(1, 9_000)], DUE), (1, false));
        assert_eq!(pick(&[q(0, 200), b(1, 9_000)], Now { building: true, ..DUE }), (0, true), "one is under way");
    }

    #[test]
    fn who_needs_the_pass_keeps_its_order_until_it_is_taken() {
        let a = |n, us| Queued { asks: true, ..q(n, us) };
        assert_eq!(pick(&[a(0, 200), a(1, 9_000)], DUE), (0, true));
        assert_eq!(pick(&[q(0, 200), a(1, 9_000)], Now { asking: true, ..DUE }), (0, true));
        assert_eq!(pick(&[a(0, 200), a(1, 9_000)], Now { pass_due: false, asking: true, building: false }), (1, false));
    }

    #[test]
    fn two_threads_keep_to_the_oldest() {
        assert_eq!([0, 2, 5, 6, 7, 8].map(most_ahead), [0, 0, 3, 4, 4, 4]);
    }

    #[test]
    fn few_chunks_by_what_the_title_deals() {
        assert!(few_chunks(7, 100) && !few_chunks(8, 100));
        assert!(few_chunks(2, 9) && !few_chunks(3, 9));
        assert!(few_chunks(0, 0) && few_chunks(0, 1));
    }

    /// A ring as the title lays it out, in memory of the test's.
    struct Title {
        words: Box<[u32; 2]>,
        entries: Box<[u64; RING_LEN]>,
        tasks: Box<[[u64; 6]; RING_LEN]>,
        lists: Vec<Box<[u64; 4]>>,
    }

    impl Title {
        /// `lists`: each task's function; `end`: tasks before a null.
        fn new(taken: usize, functions: &[u64], end: usize) -> Self {
            let mut t = Title {
                words: Box::new([taken as u32, functions.len() as u32]),
                entries: Box::new([0; RING_LEN]),
                tasks: Box::new([[0; 6]; RING_LEN]),
                lists: functions.iter().map(|&f| Box::new([0, f, 0, 0])).collect(),
            };
            for n in 0..functions.len() {
                t.tasks[n][0] = t.lists[n].as_ptr() as u64;
                t.tasks[n][5] = (n as u64) << 32;
                t.entries[(taken + 1 + n) % RING_LEN] = if n == end { 0 } else { t.tasks[n].as_ptr() as u64 };
            }
            t
        }

        fn choose(&mut self, may_move: bool, few: bool) -> Taken {
            let words = self.words.as_mut_ptr() as usize;
            let ring = Ring { base: 0, entries: self.entries.as_mut_ptr() as usize, taken: words, count: words + 4, tasks: self.tasks.as_ptr() as usize };
            // SAFETY: the test's memory, laid out as the title's, one thread.
            unsafe { ring.choose(|| may_move, Now::default, || few) }
        }

        /// The tasks' numbers in the ring's order (`None`: a null).
        fn order(&self) -> Vec<Option<usize>> {
            let (taken, count) = (self.words[0] as usize, self.words[1] as usize);
            (0..count)
                .map(|k| {
                    let task = self.entries[(taken + 1 + k) % RING_LEN];
                    self.tasks.iter().position(|t| t.as_ptr() as u64 == task)
                })
                .collect()
        }
    }

    /// Functions no other test uses, the third long.
    fn functions(from: u64) -> [u64; 4] {
        let f = [from, from + 1, from + 2, from + 3];
        for (f, us) in f.iter().zip([300, 400, 9_000, 500]) {
            row::learn(1 << 63 | f << 32, us);
        }
        f
    }

    #[test]
    fn the_long_one_goes_to_the_front_and_the_others_keep_their_order() {
        // Over the ring's end.
        let mut t = Title::new(RING_LEN - 3, &functions(0x5000), usize::MAX);
        assert_eq!(t.choose(true, false), [true, false, false]);
        assert_eq!(t.order(), [Some(2), Some(0), Some(1), Some(3)]);
    }

    #[test]
    fn nothing_is_moved_without_room_or_chunks_or_past_the_rows_end() {
        for (may_move, few, end) in [(false, false, usize::MAX), (true, true, usize::MAX), (true, false, 1)] {
            let mut t = Title::new(3, &functions(0x6000), end);
            let before = t.order();
            assert!(!t.choose(may_move, few)[0]);
            assert_eq!(t.order(), before);
        }
        let mut empty = Title::new(3, &[], usize::MAX);
        assert_eq!(empty.choose(true, false), [false; 3]);
    }

    #[test]
    fn one_whose_semaphore_is_not_released_stays() {
        let released = AtomicI32::new(0);
        let mut t = Title::new(0, &functions(0x7000), usize::MAX);
        t.lists[2][0] = &raw const released as u64;
        assert!(!t.choose(true, false)[0]);
        released.store(-1, Relaxed);
        assert!(t.choose(true, false)[0]);
    }

    #[test]
    fn a_list_not_measured_yet_is_not_moved_and_holds_builders_back() {
        let t = Title::new(0, &[0x7f00], usize::MAX);
        let ring = Ring { base: 0, entries: 0, taken: 0, count: 0, tasks: 0 };
        // SAFETY: the test's task and list.
        let q = unsafe { ring.look(t.tasks[0].as_ptr() as u64) };
        assert_eq!(q, Queued { number: 0, us: 0, ready: true, asks: true, builds: true });
    }
}
