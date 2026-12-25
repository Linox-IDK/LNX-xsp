// LNX-xsp: the stutter recorder. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_STUTTERS` (on unless `0`): every stutter of a run with what it most
//! likely waited for, in `stutters.jsonl` beside the log
//! (`docs/stutters.md`), and a summary in plain words at the end.
//!
//! A stutter is a frame well past the usual one ([`judge`]), not one past a
//! fixed time as `LARP_STALL_STACKS` has it, and nothing is captured for it:
//! the cause comes from what the threads that make a frame waited for, noted
//! where they wait ([`wait`]), and from the card's clock. What no figure
//! covers is said to be unknown.
//!
//! Cost: two clock reads and two atomic writes a wait, on paths that go to
//! the system anyway; a few loads and one lock no other thread takes a
//! frame. A stutter is a copy into a list; a thread of ours writes the file
//! every [`EVERY`], so it is there after a crash too.
//!
//! Not seen: the title's waits for its own threads but its main thread's for
//! its job graphs ([`title_join`]), and its streaming when no thread that
//! makes a frame reads the file itself. [`who`] looks at the threads then.

mod judge;
mod who;

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) use judge::Wait;
use judge::{Event, Frame, Judge, Totals, WAITS};

/// How often the thread writes what was noted.
const EVERY: Duration = Duration::from_secs(2);
/// The most lines a run writes; the summary counts them all.
const LINES_MOST: usize = 20_000;

#[inline]
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch_on("LNX_STUTTERS"))
}

/// Microseconds since the first look, plus one.
fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
}

/// The time in which at least one thread waits: how many do now (the low
/// 8 bits) and since when the first of them does, and the finished
/// stretches' microseconds since the last frame.
struct Union {
    open: AtomicU64,
    done: AtomicU64,
}

impl Union {
    const fn new() -> Union {
        Union { open: AtomicU64::new(0), done: AtomicU64::new(0) }
    }

    fn begin(&self, now: u64) {
        let _ = self.open.fetch_update(Relaxed, Relaxed, |o| Some(if o & 0xff == 0 { now << 8 | 1 } else { o + 1 }));
    }

    fn end(&self, now: u64) {
        let before = self.open.fetch_update(Relaxed, Relaxed, |o| Some(if o & 0xff <= 1 { 0 } else { o - 1 }));
        if let Ok(o) = before
            && o & 0xff == 1
        {
            self.done.fetch_add(now.saturating_sub(o >> 8), Relaxed);
        }
    }

    /// The milliseconds waited for the frame that ends now. A stretch still
    /// open counts so far, and whole in the frame it ends in: a wait that
    /// began behind the last present delays this one.
    fn take(&self, now: u64) -> f64 {
        let open = self.open.load(Relaxed);
        let so_far = if open & 0xff == 0 { 0 } else { now.saturating_sub(open >> 8) };
        (self.done.swap(0, Relaxed) + so_far) as f64 / 1e3
    }
}

static WAITED: [Union; WAITS] = [const { Union::new() }; WAITS];
/// Microseconds the card had nothing of ours queued since the last frame.
static IDLE_US: AtomicU64 = AtomicU64::new(0);
/// The card's budget and use, and the use of the PC's memory shared with
/// it, at the system's last answer; bytes.
static MEMORY: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// A wait noted until it is dropped.
pub struct Waiting(Option<Wait>);

impl Waiting {
    /// Whether it is noted at all.
    pub(crate) fn noted(&self) -> bool {
        self.0.is_some()
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(w) = self.0 {
            WAITED[w as usize].end(now_us());
        }
    }
}

/// Whether this thread is one a frame waits for: the title's main, render,
/// recording and submitting threads.
pub(crate) fn makes_frames() -> bool {
    crate::wcdemand::thread_class() <= 3 || crate::hoststall::frame_thread()
}

/// A thread that makes frames begins to wait for `what`; any other thread's
/// wait is not noted, as no frame stands behind it.
#[inline]
pub(crate) fn wait(what: Wait) -> Waiting {
    if !on() || !makes_frames() {
        return Waiting(None);
    }
    WAITED[what as usize].begin(now_us());
    Waiting(Some(what))
}

/// The title reads a file on this thread (`larp-hle` `files`).
#[inline]
pub fn file_read() -> Waiting {
    wait(Wait::Disk)
}

/// The title's `Sleep(ms)` (`larp-hle` `waits`): noted for its render
/// thread's polls.
#[inline]
pub fn title_sleep(ms: u32) -> Waiting {
    const RENDER: usize = 1;
    if ms > 2 || !on() || crate::wcdemand::thread_class() != RENDER {
        return Waiting(None);
    }
    wait(Wait::Poll)
}

/// The title's main thread begins (`graph`) or ends (`None`) a wait for one
/// of its job graphs (`larp-hle` `joinwake`, so with `LARP_JOIN_WAKE`).
#[inline]
pub fn title_join(graph: Option<u64>) {
    if !on() {
        return;
    }
    let now = now_us();
    let joined = &WAITED[Wait::Join as usize];
    match graph {
        Some(graph) => {
            joined.begin(now);
            who::join(now, graph);
        }
        None => {
            joined.end(now);
            who::join(0, 0);
        }
    }
}

/// Reflex holds the title's main thread before a tick until this is dropped.
#[inline]
pub(crate) fn reflex_sleep() -> Waiting {
    if !on() {
        return Waiting(None);
    }
    WAITED[Wait::Reflex as usize].begin(now_us());
    Waiting(Some(Wait::Reflex))
}

/// The card had nothing of ours queued for `us` microseconds, until now.
#[inline]
pub(crate) fn card_idle(us: u64) {
    IDLE_US.fetch_add(us, Relaxed);
}

/// The system's figures of the card's memory, as asked for elsewhere.
#[inline]
pub(crate) fn memory(budget: u64, used: u64, shared: u64) {
    for (at, now) in MEMORY.iter().zip([budget, used, shared]) {
        at.store(now, Relaxed);
    }
}

/// The card's budget and use at the system's last answer, bytes (zeros before the first).
pub(crate) fn card() -> [u64; 2] {
    [0, 1].map(|i| MEMORY[i].load(Relaxed))
}

/// Bytes the system moved between the two memories: what one lost and the
/// other gained, by [`MEMORY`] before and now.
fn moved(before: [u64; 3], now: [u64; 3]) -> u64 {
    let [(card_lost, card_got), (pc_lost, pc_got)] =
        [1, 2].map(|i| (before[i].saturating_sub(now[i]), now[i].saturating_sub(before[i])));
    card_lost.min(pc_got).max(card_got.min(pc_lost))
}

struct State {
    judge: Judge,
    totals: Totals,
    /// Not written yet, with the seconds into the run.
    lines: Vec<(f64, Event)>,
    taken: usize,
    last_us: u64,
    first_us: u64,
    memory: [u64; 3],
    /// [`Wait::Join`] of the last frame.
    joined: f64,
}

static STATE: Mutex<State> = Mutex::new(State {
    judge: Judge::new(),
    totals: Totals::new(),
    lines: Vec::new(),
    taken: 0,
    last_us: 0,
    first_us: 0,
    memory: [0; 3],
    joined: 0.0,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// When the last long frame ended ([`now_us`]; 0: none yet).
static LONG_AT: AtomicU64 = AtomicU64::new(0);

/// The title's present `number` was made.
pub(crate) fn frame(number: u64) {
    if !on() {
        return;
    }
    let now = now_us();
    let mut s = state();
    if s.last_us == 0 {
        s.first_us = now;
        if !cfg!(test) {
            start();
        }
    }
    let ms = now.saturating_sub(s.last_us) as f64 / 1e3;
    let first = std::mem::replace(&mut s.last_us, now) == 0;
    let memory = [0, 1, 2].map(|i| MEMORY[i].load(Relaxed));
    let before = std::mem::replace(&mut s.memory, memory);
    let waits: [f64; WAITS] = std::array::from_fn(|i| WAITED[i].take(now));
    let joined_before = std::mem::replace(&mut s.joined, waits[Wait::Join as usize]);
    let idle = IDLE_US.swap(0, Relaxed) as f64 / 1e3;
    if first {
        return;
    }
    const MB: f64 = 1048576.0;
    let f = Frame {
        number,
        ms,
        waits,
        joined_before,
        idle,
        moved_mb: if before[0] == 0 { 0.0 } else { moved(before, memory) as f64 / MB },
        over_mb: memory[1].saturating_sub(memory[0]) as f64 / MB,
    };
    if s.judge.long(ms) {
        LONG_AT.store(now, Relaxed);
    }
    if let Some(e) = s.judge.feed(&f) {
        note(&mut s, now, e);
    }
    if who::on() {
        who::frame(now, number, s.judge.typical());
    }
}

fn note(s: &mut State, now: u64, e: Event) {
    s.totals.add(&e);
    if s.taken < LINES_MOST {
        s.taken += 1;
        let at = now.saturating_sub(s.first_us) as f64 / 1e6;
        s.lines.push((at, e));
    }
}

/// The file the log goes to, from the handle the launcher gave us; none
/// where the output is no file (a console).
pub(crate) fn log_file() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(file: *mut std::ffi::c_void, path: *mut u16, len: u32, flags: u32) -> u32;
        fn GetFileType(file: *mut std::ffi::c_void) -> u32;
    }
    const DISK: u32 = 1;
    [std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()].into_iter().find_map(|h| {
        let mut path = [0u16; 1024];
        // SAFETY: a handle of this process (or null, refused) and a buffer of its stated length.
        let n = unsafe {
            if h.is_null() || GetFileType(h) != DISK {
                return None;
            }
            GetFinalPathNameByHandleW(h, path.as_mut_ptr(), path.len() as u32, 0) as usize
        };
        (n > 0 && n < path.len()).then(|| PathBuf::from(std::ffi::OsString::from_wide(&path[..n])))
    })
}

/// Where this run's file goes: `LNX_STUTTERS_FILE`, else beside the log.
fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LNX_STUTTERS_FILE").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    Some(log_file()?.with_file_name("stutters.jsonl"))
}

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// Writes the lines noted since the last time, and `last` behind them.
fn write(last: Option<String>) {
    // The file first: it keeps two writers' lines in order.
    let mut file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let lines = std::mem::take(&mut state().lines);
    let Some(f) = file.as_mut() else { return };
    let mut text: String = lines.iter().map(|(at, e)| judge::json(e, *at) + "\n").collect();
    if let Some(last) = last {
        text += &(last + "\n");
    }
    if !text.is_empty() && f.write_all(text.as_bytes()).is_err() {
        *file = None;
    }
}

/// At the first frame: the file, the thread that writes it and the line at
/// the end.
fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        crate::stall::on_exit(at_exit);
        let spawned = std::thread::Builder::new().name("lnx-stutters".into()).spawn(|| {
            open();
            loop {
                write(None);
                std::thread::sleep(EVERY);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "stutters (LNX_STUTTERS): no thread to write the file; the summary at the end only");
        }
    });
}

fn open() {
    let Some(path) = path() else {
        tracing::info!("stutters (LNX_STUTTERS): no log file to write beside; the summary at the end only");
        return;
    };
    open_at(&path);
    who::start(&path);
}

fn open_at(path: &std::path::Path) {
    // The run before stays, under another name.
    let _ = std::fs::rename(path, path.with_extension("before.jsonl"));
    match std::fs::File::create(path) {
        Ok(mut f) => {
            let unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let _ = writeln!(f, "{{\"type\":\"run\",\"version\":1,\"unix_ms\":{unix_ms}}}");
            *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
            tracing::info!(path = %path.display(), "stutters (LNX_STUTTERS): each with its most likely cause goes to this file; a summary at the end");
        }
        Err(error) => tracing::warn!(path = %path.display(), %error, "stutters (LNX_STUTTERS): cannot make the file; the summary at the end only"),
    }
}

fn at_exit() {
    let (totals, minutes) = {
        let mut s = state();
        let now = s.last_us;
        if let Some(e) = s.judge.end() {
            note(&mut s, now, e);
        }
        (s.totals, s.last_us.saturating_sub(s.first_us) as f64 / 60e6)
    };
    write(Some(judge::json_totals(&totals, minutes)));
    for line in totals.words(minutes) {
        tracing::info!("stutters (LNX_STUTTERS): {line}");
    }
}

/// Whether no long frame ended in the last `within`: a time for work that
/// can wait. Always so with the recorder off.
pub(crate) fn calm(within: Duration) -> bool {
    let at = LONG_AT.load(Relaxed);
    at == 0 || now_us().saturating_sub(at) >= within.as_micros() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_of_several_threads_at_once_count_once() {
        let u = Union::new();
        u.begin(1_000);
        u.begin(2_000);
        u.end(5_000);
        u.end(11_000);
        u.begin(20_000);
        u.end(21_000);
        assert_eq!(u.take(30_000), 11.0);
        assert_eq!(u.take(31_000), 0.0);
    }

    #[test]
    fn a_wait_over_a_present_counts_whole_in_the_frame_it_ends_in() {
        let u = Union::new();
        u.begin(10_000);
        assert_eq!(u.take(15_000), 5.0);
        u.end(40_000);
        assert_eq!(u.take(41_000), 30.0);
    }

    #[test]
    fn an_end_with_no_beginning_does_nothing() {
        let u = Union::new();
        u.end(5);
        assert_eq!(u.take(9), 0.0);
        u.begin(1_000);
        u.end(2_000);
        assert_eq!(u.take(3_000), 1.0);
    }

    #[test]
    fn moved_is_what_one_memory_lost_and_the_other_gained() {
        assert_eq!(moved([9, 100, 50], [9, 60, 80]), 30, "out of the card's");
        assert_eq!(moved([9, 60, 80], [9, 90, 40]), 30, "back into it");
        assert_eq!(moved([9, 60, 80], [9, 90, 120]), 0, "both grew: the title's or our own making");
        assert_eq!(moved([9, 60, 80], [9, 20, 80]), 0, "let go");
    }

    #[test]
    fn a_thread_no_frame_waits_for_notes_nothing() {
        // (A test's thread has no class.)
        assert!(wait(Wait::Card).0.is_none());
        crate::wcdemand::set_thread_class(2);
        assert_eq!(wait(Wait::Card).0, Some(Wait::Card));
        crate::wcdemand::set_thread_class(4);
        assert!(wait(Wait::Card).0.is_none());
    }

    /// The whole way with the real clock: frames, a wait on another thread,
    /// the file; then the end of the run.
    #[test]
    fn a_long_frame_behind_a_shader_is_in_the_file_with_its_cause() {
        let dir = std::env::temp_dir().join(format!("lnx-stutters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("stutters.jsonl");
        std::fs::write(&file, "the run before").unwrap();
        open_at(&file);
        let mut n = 0;
        let mut frames = |count: u32| {
            for _ in 0..count {
                std::thread::sleep(Duration::from_millis(5));
                n += 1;
                frame(n);
            }
        };
        frames(80);
        std::thread::spawn(|| {
            crate::wcdemand::set_thread_class(2);
            let _waiting = wait(Wait::Shader);
            std::thread::sleep(Duration::from_millis(400));
        })
        .join()
        .unwrap();
        frames(2);
        assert!(!calm(Duration::from_secs(60)));
        write(Some("{\"type\":\"summary\"}".into()));
        let text = std::fs::read_to_string(&file).unwrap();
        let before = std::fs::read_to_string(dir.join("stutters.before.jsonl")).unwrap();
        *FILE.lock().unwrap() = None;
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(before, "the run before");
        assert!(text.starts_with("{\"type\":\"run\",\"version\":1,"), "{text}");
        assert!(text.ends_with("{\"type\":\"summary\"}\n"), "{text}");
        assert!(text.lines().any(|l| l.starts_with("{\"type\":\"hitch\"") && l.contains("\"cause\":\"shader\"")), "{text}");
    }

    /// `cargo test --release -p larp-gpu --lib stutters -- --ignored --nocapture`
    #[test]
    #[ignore = "says what the recorder costs"]
    fn what_it_costs() {
        crate::wcdemand::set_thread_class(2);
        const N: u32 = 1_000_000;
        let from = Instant::now();
        for _ in 0..N {
            drop(wait(Wait::Memory));
        }
        println!("a wait noted: {:.0} ns", from.elapsed().as_nanos() as f64 / f64::from(N));
        let from = Instant::now();
        for i in 0..N {
            frame(u64::from(i));
        }
        println!("a frame: {:.0} ns", from.elapsed().as_nanos() as f64 / f64::from(N));
    }
}
