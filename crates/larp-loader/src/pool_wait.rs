//! LNX-xsp: the start-up crash at `+0x31f50` (build 1.0.2.1).
//!
//! The title gives out memory from six pools. Each has a word that its
//! start-up writes; a thread that asks a pool before that finds the word
//! still 0, takes it for "no room" and stops the game with a breakpoint,
//! seconds after the start. Here that thread waits for the word and goes on
//! with it. `LNX_POOL_WAIT=0` turns this off.
//!
//! The cause and the addresses: `paales/Darner` (`94172d25ee`,
//! trustno1-coder, GPL-3.0-or-later), as Vodka Continued 1.1.3 has them.
//! The code is our own: the image is checked once, before the title runs,
//! not again at each breakpoint.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;

const BUILD: &str = "b99f876b74d4a77f";
/// `lea rax, [the words]; mov r14, [rax + r12*8]`, where a pool's word is read.
const READ: (usize, [u8; 11]) = (0x31ee0, [0x48, 0x8d, 0x05, 0x59, 0xc4, 0x77, 0x07, 0x4e, 0x8b, 0x34, 0xe0]);
/// The breakpoint.
const STOP: (usize, [u8; 5]) = (0x31f50, [0xcc, 0x48, 0x89, 0xe9, 0xe8]);
/// Past the read of the word and the test of it, with the word in `r14`.
const GOES_ON: usize = 0x31ef4;
/// The six words.
const WORDS: usize = 0x77a_e340;
const POOLS: u64 = 6;
/// The most a thread waits; the set-up takes far less.
const WAIT: Duration = Duration::from_secs(10);

/// The image, once it is known to be the one (0: off).
static BASE: AtomicUsize = AtomicUsize::new(0);

/// Turns the wait on for the mapped image at `base`, if it is build 1.0.2.1
/// with the code this expects.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn enable(blake3_hex: &str, base: usize) -> bool {
    if std::env::var("LNX_POOL_WAIT").is_ok_and(|v| v.trim() == "0") || !blake3_hex.to_ascii_lowercase().starts_with(BUILD) {
        return false;
    }
    // SAFETY: code of the image the hash says it is.
    let is = |(at, bytes): (usize, &[u8])| unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) } == bytes;
    if !(is((READ.0, &READ.1)) && is((STOP.0, &STOP.1))) {
        return false;
    }
    BASE.store(base, Ordering::Release);
    true
}

/// Whether a breakpoint at `at`, with the pool's word in `r14` and its number
/// in `r12`, is a pool asked before it was made.
fn is_the_break(at: usize, base: usize, r14: u64, r12: u64) -> bool {
    base != 0 && at == base + STOP.0 && r14 == 0 && r12 < POOLS
}

/// `word` once it is written, or `None` if it stays 0 for `most`.
fn wait_for(word: &AtomicU64, most: Duration) -> Option<u64> {
    let from = Instant::now();
    loop {
        match word.load(Ordering::Acquire) {
            0 if from.elapsed() < most => std::thread::sleep(Duration::from_millis(1)),
            0 => return None,
            written => return Some(written),
        }
    }
}

/// From the exception handler: whether the breakpoint was this one and the
/// thread is now set to go on.
///
/// # Safety
/// `info` is what the system gave the handler.
pub(crate) unsafe fn resume(info: *mut EXCEPTION_POINTERS) -> bool {
    // SAFETY: the system's record and context of the thread it stopped.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let base = BASE.load(Ordering::Acquire);
    if record.ExceptionCode != windows_sys::Win32::Foundation::EXCEPTION_BREAKPOINT
        || !is_the_break(record.ExceptionAddress as usize, base, context.R14, context.R12)
    {
        return false;
    }
    // SAFETY: one of the image's six words, aligned, written once by the title.
    let word = unsafe { &*((base + WORDS + context.R12 as usize * 8) as *const AtomicU64) };
    let from = Instant::now();
    let Some(written) = wait_for(word, WAIT) else {
        tracing::warn!(pool = context.R12, "pool wait: the game asked a memory pool that was never made: its stop stands");
        return false;
    };
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Ordering::Relaxed) < 8 {
        tracing::warn!(
            pool = context.R12,
            waited_ms = from.elapsed().as_millis() as u64,
            "pool wait: the game asked a memory pool before it was made; waited for it and went on"
        );
    }
    (context.R14, context.Rip) = (written, (base + GOES_ON) as u64);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS, RemoveVectoredExceptionHandler};
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    /// Where the test's own stub is, in the same committed pages.
    const ENTRY: usize = 0x31000;

    /// A stand-in for the image: the title's bytes at their offsets, a stub
    /// that reaches the breakpoint with an empty pool word in `r14`, and at
    /// the place it goes on at, a return of `r14`.
    fn image() -> usize {
        // SAFETY: a new reservation of our own; two parts of it committed and written.
        unsafe {
            let base = VirtualAlloc(std::ptr::null(), WORDS + 0x1000, MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            assert_ne!(base, 0);
            for (at, len) in [(ENTRY, 0x2000), (WORDS, 0x1000)] {
                assert!(!VirtualAlloc((base + at) as *const _, len, MEM_COMMIT, PAGE_EXECUTE_READWRITE).is_null());
            }
            let put = |at: usize, bytes: &[u8]| std::ptr::copy_nonoverlapping(bytes.as_ptr(), (base + at) as *mut u8, bytes.len());
            put(READ.0, &READ.1);
            put(STOP.0, &STOP.1);
            // push r12; push r14; mov r12d, ecx; xor r14d, r14d; jmp STOP
            let mut stub = vec![0x41, 0x54, 0x41, 0x56, 0x41, 0x89, 0xcc, 0x45, 0x31, 0xf6, 0xe9];
            stub.extend(((STOP.0 - (ENTRY + 15)) as u32).to_le_bytes());
            put(ENTRY, &stub);
            // mov rax, r14; pop r14; pop r12; ret
            put(GOES_ON, &[0x4c, 0x89, 0xf0, 0x41, 0x5e, 0x41, 0x5c, 0xc3]);
            base
        }
    }

    unsafe extern "system" fn ours(info: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: the system's exception pointers.
        if unsafe { resume(info) } { -1 } else { 0 }
    }

    #[test]
    fn a_thread_at_an_unmade_pool_waits_for_it_and_goes_on() {
        let base = image();
        // SAFETY: the stand-in's bytes are in place.
        assert!(!unsafe { enable("0000000000000000", base) }, "another build");
        assert!(unsafe { enable(BUILD, base) });
        // SAFETY: our handler, taken out again below.
        let handler = unsafe { AddVectoredExceptionHandler(1, Some(ours)) };
        let word = base + WORDS + 2 * 8;
        let set_up = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            // SAFETY: the word, committed above.
            unsafe { (*(word as *const AtomicU64)).store(0xABCD, Ordering::Release) };
        });
        // SAFETY: the stub takes the pool's number and returns r14.
        let take: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(base + ENTRY) };
        let got = take(2);
        set_up.join().unwrap();
        // SAFETY: our handler and reservation.
        unsafe {
            RemoveVectoredExceptionHandler(handler);
            BASE.store(0, Ordering::Release);
            VirtualFree(base as *mut _, 0, MEM_RELEASE);
        }
        assert_eq!(got, 0xABCD);
    }

    #[test]
    fn only_that_break_with_an_empty_word_is_ours() {
        assert!(is_the_break(0x1000 + STOP.0, 0x1000, 0, 5));
        assert!(!is_the_break(0x1000 + STOP.0, 0, 0, 5), "not enabled");
        assert!(!is_the_break(0x1000 + STOP.0 + 1, 0x1000, 0, 5));
        assert!(!is_the_break(0x1000 + STOP.0, 0x1000, 7, 5), "a pool with no room is the title's own matter");
        assert!(!is_the_break(0x1000 + STOP.0, 0x1000, 0, 6), "there are six pools");
    }

    #[test]
    fn a_word_that_stays_empty_is_given_up_on() {
        let word = AtomicU64::new(0);
        assert_eq!(wait_for(&word, std::time::Duration::from_millis(5)), None);
    }
}
