// SPDX-License-Identifier: GPL-3.0-or-later

//! LNX-xsp: a game that has crashed closes (`LNX_CRASH_CLOSE`: seconds, 15 unless set; `0`: as long as it takes).
//!
//! Behind our crash report the title's own handler runs. It waits for things that may never come on a PC (an upload, a
//! lock of a stuck thread), and the game stayed on the screen, not responding, until somebody ended it. A thread of ours,
//! made at the start, ends the process where the handler has not come back in time. Where it has, nothing is different:
//! Windows ends the process as ever, with the same exit code.
//!
//! The report has a time too, far longer than it and its memory dump take: it can meet the same locks.
//!
//! The idea is ParkerMcI's, in DropItLikeItsHot, by way of Suspect (both GPL-3.0-or-later). The code is our own.

use std::fs::File;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::thread::Thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, TerminateProcess};

const DEFAULT_S: u64 = 15;
/// What the report gets beside the time for its dump.
const REPORT: Duration = Duration::from_secs(30);

/// The title's own handler of a crash.
pub type Handler = unsafe extern "system" fn(*const EXCEPTION_POINTERS) -> i32;
const GOES_ON: i32 = -1; // EXCEPTION_CONTINUE_EXECUTION

/// What is added to the crash log at the end: made beforehand, since then the heap may be locked for good.
struct Words {
    log: File,
    line: String,
}

/// The thread that ends the process, and the time a handler has. None: switched off.
static WATCH: OnceLock<Option<(Thread, Duration)>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
/// When the process is ended (ms since [`START`], 0: it is not), and its exit code.
static DUE: AtomicU64 = AtomicU64::new(0);
static CODE: AtomicU32 = AtomicU32::new(1);
static WORDS: AtomicPtr<Words> = AtomicPtr::new(std::ptr::null_mut());
/// The thread that is in its crash (0: none).
static CRASHED: AtomicU32 = AtomicU32::new(0);

fn seconds(value: Option<&str>) -> u64 {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "off" => 0,
        Some(v) => v.parse().map_or(DEFAULT_S, |s: u64| s.min(600)),
        None => DEFAULT_S,
    }
}

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Makes the thread; before any title code runs.
pub(crate) fn start() {
    WATCH.get_or_init(|| {
        now_ms();
        let time = seconds(std::env::var("LNX_CRASH_CLOSE").ok().as_deref());
        if time == 0 {
            return None;
        }
        let thread = std::thread::Builder::new().name("lnx-crash-end".into()).stack_size(128 << 10).spawn(watch).ok()?;
        Some((thread.thread().clone(), Duration::from_secs(time)))
    });
}

/// Sleeps until a time is set, then until it is over. Uses no lock and no heap.
fn watch() {
    loop {
        let due = DUE.load(Ordering::Acquire);
        let now = now_ms();
        if due == 0 {
            std::thread::park();
        } else if now < due {
            std::thread::park_timeout(Duration::from_millis(due - now));
        } else {
            let words = WORDS.swap(std::ptr::null_mut(), Ordering::AcqRel);
            if !words.is_null() {
                // SAFETY: made by `end_in`, and taken by this swap alone.
                let words = unsafe { &*words };
                let _ = (&words.log).write_all(words.line.as_bytes());
            }
            // SAFETY: our own process.
            unsafe { TerminateProcess(GetCurrentProcess(), CODE.load(Ordering::Relaxed)) };
        }
    }
}

/// The process ends in `time` unless `what` is over by then.
fn end_in(watch: &Thread, time: Duration, what: &str) {
    DUE.store(now_ms() + time.as_millis() as u64, Ordering::Release);
    watch.unpark();
    // With the end set: a lock that is met here costs no more than that time.
    let line = format!("larp: {what} was not over after {} s, the game was closed (LNX_CRASH_CLOSE)\n", time.as_secs());
    let words = crate::crash::open_log().map_or(std::ptr::null_mut(), |log| Box::into_raw(Box::new(Words { log, line })));
    let old = WORDS.swap(words, Ordering::AcqRel);
    if !old.is_null() {
        // SAFETY: made here, and taken by this swap alone.
        drop(unsafe { Box::from_raw(old) });
    }
}

/// For the filter of exceptions nobody handled: writes our report ([`crate::report_unhandled`]), then lets `title` run,
/// both for a limited time.
///
/// # Safety
/// `info` comes from the system, for an exception of this thread; `title` is the handler the title gave.
pub unsafe fn report_and_end(info: *const EXCEPTION_POINTERS, title: Option<Handler>) -> i32 {
    // SAFETY: the caller's promise, here and below.
    let own = |info| title.map_or(0, |title| unsafe { title(info) });
    // SAFETY: a plain question.
    let thread = unsafe { GetCurrentThreadId() };
    let Some((watch, time)) = WATCH.get().and_then(Option::as_ref).filter(|_| CRASHED.load(Ordering::Acquire) != thread) else {
        // Switched off, or a crash inside this thread's own, whose end is set.
        // SAFETY: as above.
        unsafe { crate::report_unhandled(info) };
        return own(info);
    };
    // One at a time: the end of the first would cut the report of the second.
    while CRASHED.compare_exchange(0, thread, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        std::thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: as above; a crash without a record has no code.
    let code = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) }.map_or(1, |r| r.ExceptionCode as u32);
    CODE.store(code.max(1), Ordering::Relaxed);
    end_in(watch, crate::crash_dump::longest() + REPORT, "the crash report");
    // SAFETY: as above.
    unsafe { crate::report_unhandled(info) };
    end_in(watch, *time, "the game's own crash handler");
    let answer = own(info);
    if answer == GOES_ON {
        DUE.store(0, Ordering::Release);
        CRASHED.store(0, Ordering::Release);
    }
    // Otherwise Windows ends the process now, and we do if it cannot.
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_fifteen_seconds_unless_set() {
        assert_eq!([None, Some(""), Some("x"), Some("60"), Some(" 0 "), Some("off"), Some("9999")].map(seconds), [15, 15, 15, 60, 0, 0, 600]);
    }

    /// Run by the test below in a process of its own: crashes in the way `LNX_TEST_CRASH` says.
    #[test]
    #[ignore = "ends its process; the_game_closes_after_a_crash runs it"]
    fn crashes() {
        unsafe extern "system" fn hangs(_: *const EXCEPTION_POINTERS) -> i32 {
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        unsafe extern "system" fn takes_it(_: *const EXCEPTION_POINTERS) -> i32 {
            GOES_ON
        }
        start();
        crate::log_crashes_to(std::env::var_os("LNX_TEST_LOG").unwrap().into());
        let mut record = windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD {
            ExceptionCode: 0xC000_0005_u32 as i32,
            // SAFETY: plain numbers and empty pointers.
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: plain numbers, filled in with this thread's own state.
        let mut context: Box<windows_sys::Win32::System::Diagnostics::Debug::CONTEXT> = Box::new(unsafe { std::mem::zeroed() });
        // SAFETY: the state just made, which `repr` aligns.
        unsafe { windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext(&mut *context) };
        let info = EXCEPTION_POINTERS { ExceptionRecord: &raw mut record, ContextRecord: &raw mut *context };
        let how: Handler = if std::env::var("LNX_TEST_CRASH").unwrap() == "hangs" { hangs } else { takes_it };
        // SAFETY: an exception as the system hands one over.
        assert_eq!(unsafe { report_and_end(&info, Some(how)) }, GOES_ON);
        std::thread::sleep(Duration::from_millis(2500));
        std::process::exit(77);
    }

    #[test]
    fn the_game_closes_after_a_crash_unless_it_goes_on() {
        let folder = std::env::temp_dir().join(format!("lnx-crash-end-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let run = |how: &str| {
            let log = folder.join(format!("{how}.log"));
            let from = Instant::now();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["crash_end::tests::crashes", "--exact", "--ignored", "--nocapture"])
                .envs([("LNX_TEST_CRASH", how), ("LNX_CRASH_CLOSE", "1"), ("LARP_CRASH_DUMP", "0")])
                .env("LNX_TEST_LOG", &log)
                .output()
                .unwrap();
            (out.status.code().map(|c| c as u32), from.elapsed(), std::fs::read_to_string(log).unwrap_or_default())
        };
        let (hung, took, log) = run("hangs");
        assert_eq!(hung, Some(0xC000_0005), "ended with the crash's own number");
        assert!(took >= Duration::from_secs(1) && took < Duration::from_secs(40), "{took:?}");
        assert!(log.contains("unhandled exception") && log.contains("the game's own crash handler was not over after 1 s"), "{log}");
        let (went_on, _, log) = run("goes on");
        assert_eq!(went_on, Some(77), "a crash the title got over ends nothing: {log}");
        let _ = std::fs::remove_dir_all(folder);
    }
}
