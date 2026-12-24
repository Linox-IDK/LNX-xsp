// LNX-xsp: SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_JOB_TIME=1` (off unless set; report only): what the title's job
//! workers were doing while its main thread waited long for a job graph.
//!
//! In the stutters while driving, main waits for one of its graphs with every
//! worker of both pools busy and dozens of jobs queued, and the graph's last
//! node is an empty one, so naming the last node says nothing. This keeps
//! every job's function and time, and for each such wait of [`LONG_MS`] or
//! more writes one line to the log: how busy each pool's workers were, which
//! functions took their time (how often, how long in all, the longest), how
//! much of it they were on a processor, and what still ran at the end. A
//! line every 5 s has the usual load by function, to compare with.
//!
//! The function is the one that does the work, not the title's generic runner
//! (`Job_RunTaskAndContinue`: job+0x18 the task, its function at +0x30;
//! `Job_RunJobAndRelease`: job+0x18 the job, its function at +0xb0; both read
//! from the runners' code), and a graph's node by its own (node+0x50). Time
//! in a job started inside another counts once, for the inner one.
//!
//! Places: the job and the node call of `graphnodes.rs`, and the wait's begin
//! and end of `joinwake.rs` (so `LARP_JOIN_WAKE` has to be on). Cost: two
//! clocks and two thread times a job, written to the worker's own ring.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::time::Duration;

use crate::graphnodes::{RUN_JOB_AND_RELEASE, RUN_TASK_AND_CONTINUE, load, ticks_per_ms, tsc};

/// The waits told of. (The frame's last graph takes 12 to 14 ms as a rule.)
const LONG_MS: u64 = 16;
/// Lines for long waits in 5 s, at most.
const LINES: u32 = 12;
/// Work shorter than this is not kept (microseconds).
const SHORT_US: u64 = 5;
const CAP: usize = 8192;
const PASS: Duration = Duration::from_millis(50);
/// A wait is worked out this much after its end: a job that ran over the end
/// is written when it is done.
const AFTER_MS: u64 = 300;
const KEPT_MS: u64 = 3000;
const NAMED: usize = 10;

static ON: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);

pub(crate) fn asked() -> bool {
    std::env::var("LNX_JOB_TIME").is_ok_and(|v| v.trim() == "1")
}

#[inline]
pub(crate) fn on() -> bool {
    ON.load(Relaxed)
}

/// One piece of work a worker did.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Work {
    from: u64,
    to: u64,
    function: u64,
    /// Of `to - from`, not in work begun inside it.
    own: u64,
    /// Of `to - from`, on a processor (all of it, what is inside too).
    ran: u64,
    /// Not begun inside other work.
    outer: bool,
}

const WORDS: usize = 5;

/// A worker's work, written by it alone.
struct Ring {
    pool: u64,
    head: AtomicUsize,
    slots: Box<[[AtomicU64; WORDS]]>,
}

impl Ring {
    fn new(pool: u64) -> Ring {
        Ring { pool, head: AtomicUsize::new(0), slots: (0..CAP).map(|_| [const { AtomicU64::new(0) }; WORDS]).collect() }
    }

    fn push(&self, w: Work) {
        let head = self.head.load(Relaxed);
        let words = [w.from, w.to, w.function, w.own << 1 | u64::from(w.outer), w.ran];
        for (slot, word) in self.slots[head % CAP].iter().zip(words) {
            slot.store(word, Relaxed);
        }
        self.head.store(head.wrapping_add(1), Release);
    }

    /// What was written since `at`; what the worker overwrote is lost.
    fn since(&self, at: &mut usize, out: &mut Vec<Work>) -> u64 {
        let head = self.head.load(Acquire);
        // Half a ring of room for what is written while we read.
        let first = (*at).max(head.saturating_sub(CAP / 2));
        let lost = (first - *at) as u64;
        out.extend((first..head).map(|i| {
            let [from, to, function, own, ran] = self.slots[i % CAP].each_ref().map(|w| w.load(Relaxed));
            Work { from, to, function, own: own >> 1, ran, outer: own & 1 != 0 }
        }));
        *at = head;
        lost
    }
}

static RINGS: Mutex<Vec<&'static Ring>> = Mutex::new(Vec::new());

thread_local! {
    static RING: Cell<Option<&'static Ring>> = const { Cell::new(None) };
    /// Time in the work begun inside the one under way, and how deep it is.
    static INSIDE: Cell<(u64, u32)> = const { Cell::new((0, 0)) };
}

fn on_processor() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0;
    // SAFETY: a plain query of our own thread.
    unsafe { QueryThreadCycleTime(windows_sys::Win32::System::Threading::GetCurrentThread(), &mut cycles) };
    cycles
}

/// The function that does a job's work. Called before the job runs.
///
/// # Safety
/// `job` is the job the worker is about to run.
pub(crate) unsafe fn function_of(job: u64) -> u64 {
    // SAFETY: the job's function, then what that runner itself reads first.
    unsafe {
        let runner: u64 = load(job);
        match runner.wrapping_sub(BASE.load(Relaxed) as u64) {
            RUN_TASK_AND_CONTINUE => load(load::<u64>(job + 0x18) + 0x30),
            RUN_JOB_AND_RELEASE => load(load::<u64>(job + 0x18) + 0xb0),
            _ => runner,
        }
    }
}

/// Runs `work` and keeps its time under `function`; `pool` as `graphnodes`.
#[inline]
pub(crate) fn timed<R>(function: u64, pool: u64, work: impl FnOnce() -> R) -> R {
    let outside = INSIDE.try_with(|c| {
        let was = c.get();
        c.set((0, was.1 + 1));
        was
    });
    let (from, cycles) = (tsc(), on_processor());
    let result = work();
    let (to, ran) = (tsc(), on_processor().saturating_sub(cycles));
    let took = to.saturating_sub(from);
    let Ok(outside) = outside else { return result };
    let inside = INSIDE.try_with(|c| c.replace((outside.0 + took, outside.1))).map_or(0, |c| c.0);
    let own = took.saturating_sub(inside);
    if outside.1 == 0 || own * 1000 >= SHORT_US * ticks_per_ms() {
        let ring = RING.try_with(|r| {
            r.get().unwrap_or_else(|| {
                let ring: &'static Ring = Box::leak(Box::new(Ring::new(pool)));
                RINGS.lock().unwrap_or_else(|e| e.into_inner()).push(ring);
                r.set(Some(ring));
                ring
            })
        });
        if let Ok(ring) = ring {
            ring.push(Work { from, to, function, own, ran, outer: outside.1 == 0 });
        }
    }
    result
}

// ---- the main thread's waits ----

#[derive(Clone, Copy, Default)]
struct Join {
    from: u64,
    to: u64,
    /// Where main waits (the return address less the image).
    place: u64,
    pools: u64,
}

thread_local! {
    static JOIN: Cell<Join> = const { Cell::new(Join { from: 0, to: 0, place: 0, pools: 0 }) };
}
static JOINS: Mutex<Vec<Join>> = Mutex::new(Vec::new());

/// The title's main thread begins to wait for a graph.
#[inline]
pub(crate) fn join_begins(place: u64, from: u64) {
    if on() {
        begun(place, from);
    }
}

// (Out of line: with the switch off the title's wait pays one load.)
#[cold]
#[inline(never)]
fn begun(place: u64, from: u64) {
    let _ = JOIN.try_with(|j| j.set(Join { from, to: 0, place, pools: crate::joinwake::snapshot() }));
}

/// And has it.
#[inline]
pub(crate) fn join_ends(to: u64) {
    if on() {
        ended(to);
    }
}

#[cold]
#[inline(never)]
fn ended(to: u64) {
    let join = JOIN.try_with(Cell::take).unwrap_or_default();
    if join.from != 0 && to.saturating_sub(join.from) >= LONG_MS * ticks_per_ms() {
        JOINS.lock().unwrap_or_else(|e| e.into_inner()).push(Join { to, ..join });
    }
}

// ---- the report ----

/// A function's share of a stretch of time, in ticks.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Share {
    times: u32,
    total: u64,
    longest: u64,
    /// `total`, as far as it was on a processor.
    ran: u64,
}

/// What the workers (each its pool and its work) did in `from..to`.
#[derive(Default, Debug)]
struct Account {
    /// By pool 0 and 1: workers seen, and their time in work.
    pools: [(u64, u64); 2],
    functions: Vec<(u64, Share)>,
    /// Still under way at the end: function, how long before the end it began.
    last: Vec<(u64, u64)>,
}

fn account<'a>(from: u64, to: u64, workers: impl Iterator<Item = (u64, &'a [Work])>) -> Account {
    let mut out = Account::default();
    let mut functions: HashMap<u64, Share> = HashMap::new();
    for (pool, works) in workers {
        let Some(sum) = out.pools.get_mut(pool as usize) else { continue };
        sum.0 += 1;
        for w in works.iter().filter(|w| w.to > from && w.from < to) {
            let within = w.to.min(to) - w.from.max(from);
            if w.outer {
                sum.1 += within;
            }
            let took = (w.to - w.from).max(1);
            // (Where in the work its inner ones lay is not kept: evenly.)
            let part = |of: u64| (u128::from(of) * u128::from(within) / u128::from(took)) as u64;
            let own = part(w.own);
            let s = functions.entry(w.function).or_default();
            s.times += 1;
            s.total += own;
            s.longest = s.longest.max(w.own);
            s.ran += (u128::from(own) * u128::from(w.ran.min(took)) / u128::from(took)) as u64;
            // (Not work that only holds the inner one that is under way.)
            if w.to >= to && w.own * 2 >= took {
                out.last.push((w.function, to - w.from.min(to)));
            }
        }
    }
    out.functions = functions.into_iter().collect();
    out.functions.sort_by_key(|(f, s)| (std::cmp::Reverse(s.total), *f));
    out.last.sort_by_key(|l| std::cmp::Reverse(l.1));
    out
}

fn named(functions: &[(u64, Share)], base: u64, tick: f64) -> String {
    let mut text = String::new();
    for (f, s) in functions.iter().take(NAMED) {
        let _ = write!(
            text,
            "{}title+{:#x} x{} {:.1} ms (longest {:.1}, on a processor {:.0} %)",
            if text.is_empty() { "" } else { "; " },
            f.wrapping_sub(base),
            s.times,
            s.total as f64 / tick,
            s.longest as f64 / tick,
            100.0 * s.ran as f64 / s.total.max(1) as f64
        );
    }
    text
}

struct Worker {
    ring: &'static Ring,
    at: usize,
    works: Vec<Work>,
}

fn report() {
    let base = BASE.load(Relaxed) as u64;
    let tick = ticks_per_ms() as f64;
    let mut workers: Vec<Worker> = Vec::new();
    let mut waits: Vec<Join> = Vec::new();
    let (mut window, mut lines) = (tsc(), 0u32);
    loop {
        std::thread::sleep(PASS);
        {
            let rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
            for &ring in rings.iter().skip(workers.len()) {
                workers.push(Worker { ring, at: 0, works: Vec::new() });
            }
        }
        for w in &mut workers {
            LOST.fetch_add(w.ring.since(&mut w.at, &mut w.works), Relaxed);
        }
        let now = tsc();
        waits.append(&mut JOINS.lock().unwrap_or_else(|e| e.into_inner()));
        while let Some(j) = waits.first().copied().filter(|j| now.saturating_sub(j.to) >= AFTER_MS * ticks_per_ms()) {
            waits.remove(0);
            lines += 1;
            if lines > LINES {
                continue;
            }
            let a = account(j.from, j.to, workers.iter().map(|w| (w.ring.pool, &w.works[..])));
            let took = (j.to - j.from).max(1);
            let busy = a.pools.map(|(n, t)| 100.0 * t as f64 / (n.max(1) * took) as f64);
            let last: Vec<String> =
                a.last.iter().take(4).map(|(f, ago)| format!("title+{:#x} (for {:.1} ms)", f.wrapping_sub(base), *ago as f64 / tick)).collect();
            tracing::info!(
                "job time (LNX_JOB_TIME): main waited {:.1} ms at title+{:#x}; at its start {}; meanwhile workers in work: pool 0 {:.0} %, pool 1 {:.0} %; by function: {}; at the end still in work: {}",
                took as f64 / tick,
                j.place,
                crate::joinwake::describe(j.pools),
                busy[0],
                busy[1],
                named(&a.functions, base, tick),
                if last.is_empty() { "nothing".into() } else { last.join(", ") },
            );
        }
        if now.saturating_sub(window) >= 5000 * ticks_per_ms() {
            let a = account(window, now, workers.iter().map(|w| (w.ring.pool, &w.works[..])));
            let took = now - window;
            let busy = a.pools.map(|(n, t)| 100.0 * t as f64 / (n.max(1) * took) as f64);
            tracing::info!(
                "job time (LNX_JOB_TIME): 5 s: workers in work: pool 0 {:.0} % of {}, pool 1 {:.0} % of {}; by function: {}; long waits {}, told {}; lost {}",
                busy[0],
                a.pools[0].0,
                busy[1],
                a.pools[1].0,
                named(&a.functions, base, tick),
                lines,
                lines.min(LINES),
                LOST.load(Relaxed),
            );
            (window, lines) = (now, 0);
        }
        // Kept for the 5 s line and the waits still open.
        let old = window.saturating_sub(KEPT_MS * ticks_per_ms());
        for w in &mut workers {
            let gone = w.works.partition_point(|x| x.to < old);
            if gone > CAP {
                w.works.drain(..gone);
            }
        }
    }
}

/// The hooks stand: begin.
pub(crate) fn start(base: usize) {
    BASE.store(base, Relaxed);
    ON.store(true, Relaxed);
    let run = || {
        crate::graphnodes::below_normal();
        report();
    };
    match std::thread::Builder::new().name("lnx-job-time".into()).spawn(run) {
        Ok(_) => tracing::info!(
            "job time (LNX_JOB_TIME=1): on: a line for each wait of the title's main thread of {LONG_MS} ms or more (at most {LINES} in 5 s), and one every 5 s"
        ),
        Err(error) => {
            ON.store(false, Relaxed);
            tracing::warn!(%error, "job time (LNX_JOB_TIME): no thread; off");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(from: u64, to: u64, function: u64) -> Work {
        Work { from, to, function, own: to - from, ran: to - from, outer: true }
    }

    #[test]
    fn a_waits_account_has_only_what_lay_in_it() {
        let a = [work(0, 50, 1), work(90, 110, 2), work(150, 250, 3)];
        // Inner work of 60 in a job of 100, half of it off the processor.
        let b = [Work { ran: 30, outer: false, ..work(100, 160, 4) }, Work { own: 40, ..work(100, 200, 5) }];
        let other = [work(100, 200, 9)];
        let got = account(100, 200, [(0, &a[..]), (1, &b[..]), (3, &other[..])].into_iter());
        assert_eq!(got.pools, [(1, 60), (1, 100)]);
        assert_eq!(
            got.functions,
            [
                (4, Share { times: 1, total: 60, longest: 60, ran: 30 }),
                (3, Share { times: 1, total: 50, longest: 100, ran: 50 }),
                (5, Share { times: 1, total: 40, longest: 40, ran: 40 }),
                (2, Share { times: 1, total: 10, longest: 20, ran: 10 }),
            ]
        );
        assert_eq!(got.last, [(3, 50)], "the job that only held another is not named");
    }

    #[test]
    fn work_inside_work_counts_once() {
        let spin = |ms: u64| {
            let t = std::time::Instant::now();
            while t.elapsed() < Duration::from_millis(ms) {
                std::hint::spin_loop();
            }
        };
        timed(1, 0, || {
            spin(10);
            timed(2, 0, || spin(20));
        });
        let ring = RING.get().expect("this thread's ring");
        let (mut at, mut got) = (0, Vec::new());
        assert_eq!(ring.since(&mut at, &mut got), 0);
        assert_eq!(got.iter().map(|w| (w.function, w.outer)).collect::<Vec<_>>(), [(2, false), (1, true)]);
        let (inner, outer) = (got[0], got[1]);
        assert_eq!(outer.own, (outer.to - outer.from) - (inner.to - inner.from));
        assert!(inner.own > outer.own && outer.own > 0);
        assert!(inner.ran > 0, "the thread's time is read");
    }

    #[test]
    fn a_full_ring_loses_the_oldest_and_says_so() {
        let ring = Ring::new(0);
        for i in 0..CAP as u64 + 10 {
            ring.push(work(i, i + 1, i));
        }
        let (mut at, mut got) = (0, Vec::new());
        let lost = ring.since(&mut at, &mut got);
        assert_eq!(lost as usize, CAP / 2 + 10);
        assert_eq!((got.len(), got[got.len() - 1].function), (CAP / 2, CAP as u64 + 9));
        assert_eq!(ring.since(&mut at, &mut got), 0);
    }

    /// The runners' layouts, as their code reads them.
    #[test]
    fn the_function_behind_a_runner_is_named() {
        BASE.store(0x1000_0000, Relaxed);
        let task = [0u64, 0, 0, 0, 0, 0, 0x77];
        let mut inner = [0u64; 0x20];
        inner[0xb0 / 8] = 0x88;
        let job = |runner: u64, at: u64| [runner, 0, 0, at];
        let a = job(0x1000_0000 + RUN_TASK_AND_CONTINUE, task.as_ptr() as u64);
        let b = job(0x1000_0000 + RUN_JOB_AND_RELEASE, inner.as_ptr() as u64);
        let c = job(0x1234, 0);
        // SAFETY: laid out as the title's.
        let got = [&a, &b, &c].map(|j| unsafe { function_of(j.as_ptr() as u64) });
        assert_eq!(got, [0x77, 0x88, 0x1234]);
    }
}
