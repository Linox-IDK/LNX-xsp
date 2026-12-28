// SPDX-License-Identifier: GPL-3.0-or-later

//! LNX-xsp: the crash of a processor with no time left (`0x80000003` at `+0x8f67e7`, build 1.0.2.1).
//!
//! A batch of jobs takes one of a pool's slots, and the title stops itself with a breakpoint where none is free. The last
//! job of another batch would have given one back in a moment: here the thread waits for that, and has the title look
//! again. The switch is `LNX_JOB_SLOTS`, with the larger pool of `larp_hle::gamefix`.
//!
//! The place, the way back and that waiting gets past it are recompdev's, in tequila and VODKA (`frame_batch_take.rs`,
//! GPL-3.0-or-later). The code is our own.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;

/// `mov rcx, [the pool]; mov rax, [rcx+20h]; cmp eax, 1FFFEh; je the stop`.
const LOOKS: (usize, [u8; 22]) = (
    0x8f_6607,
    [0x48, 0x8b, 0x0d, 0x2a, 0x47, 0x0b, 0x09, 0x48, 0x8b, 0x41, 0x20, 0x3d, 0xfe, 0xff, 0x01, 0x00, 0x0f, 0x84, 0xca, 0x01, 0x00, 0x00],
);
const STOP: usize = 0x8f_67e7;
/// The pool's address, in the image; in the pool, the first free slot's number in the low half of a word.
const POOL: usize = 0x99a_ad38;
const FIRST_FREE: usize = 0x20;
const NONE_FREE: u32 = 0x1_fffe;
/// `rsi` where the stop is reached from [`LOOKS`]. The other way to it, for a pool with no memory, comes with 0.
const FROM_LOOKS: u64 = 0xffff_ffff_0000_0000;
/// Longer than any batch takes: then the crash is told as before.
const WAIT: Duration = Duration::from_secs(5);

/// The image, once it is known to be the one (0: off).
static BASE: AtomicUsize = AtomicUsize::new(0);
static TIMES: AtomicU32 = AtomicU32::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);

/// Turns the wait on, if the code of build 1.0.2.1's image at `base` is the one this knows.
///
/// # Safety
/// `base` is that mapped image and no title thread runs yet.
pub unsafe fn enable(base: usize) -> bool {
    // SAFETY: code of the image.
    let known = unsafe { std::slice::from_raw_parts((base + LOOKS.0) as *const u8, LOOKS.1.len()) == LOOKS.1 && *((base + STOP) as *const u8) == 0xcc };
    BASE.store(if known { base } else { 0 }, Ordering::Release);
    known
}

/// How often a batch found no slot, and for how many ms they waited in all.
pub fn waits() -> (u32, u64) {
    (TIMES.load(Ordering::Relaxed), WAITED_US.load(Ordering::Relaxed).div_ceil(1000))
}

/// Whether `first_free` names a slot within `most`. Only sleeps and reads: the thread stopped in the middle of the
/// title's code.
fn wait_for(first_free: impl Fn() -> u32, most: Duration) -> bool {
    let from = Instant::now();
    TIMES.fetch_add(1, Ordering::Relaxed);
    let free = loop {
        if first_free() != NONE_FREE {
            break true;
        }
        if from.elapsed() >= most {
            break false;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    WAITED_US.fetch_add(from.elapsed().as_micros() as u64, Ordering::Relaxed);
    free
}

/// From the exception handler: whether the breakpoint was this one and the thread is now set to look again.
///
/// # Safety
/// `info` is what the system gave the handler.
pub(crate) unsafe fn resume(info: *mut EXCEPTION_POINTERS) -> bool {
    // SAFETY: the system's record and context of the thread it stopped.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let base = BASE.load(Ordering::Acquire);
    if base == 0
        || record.ExceptionCode != windows_sys::Win32::Foundation::EXCEPTION_BREAKPOINT
        // Windows names the breakpoint or the byte behind it.
        || !matches!((record.ExceptionAddress as usize).wrapping_sub(base + STOP), 0 | 1)
        || context.Rax as u32 != NONE_FREE
        || context.Rsi != FROM_LOOKS
    {
        return false;
    }
    let first_free = || {
        // SAFETY: the pool the title has just read the same way.
        unsafe {
            let pool = ((base + POOL) as *const usize).read_volatile();
            (*((pool + FIRST_FREE) as *const AtomicU64)).load(Ordering::Acquire) as u32
        }
    };
    if !wait_for(first_free, WAIT) {
        return false;
    }
    context.Rip = (base + LOOKS.0) as u64;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, RemoveVectoredExceptionHandler};
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    unsafe extern "system" fn ours(info: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: the system's exception pointers.
        if unsafe { resume(info) } { -1 } else { 0 }
    }

    #[test]
    fn a_batch_without_a_slot_waits_for_one_and_looks_again() {
        // SAFETY: a new reservation of our own; two parts of it committed and written, the first with the title's bytes,
        // a way in, and a way out behind the test: `mov ecx, eax`-free, it answers with the slot's number.
        let base = unsafe {
            let base = VirtualAlloc(std::ptr::null(), POOL + 0x1000, MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            for (at, len) in [(0x8f_6000, 0x1000), (POOL & !0xfff, 0x1000)] {
                assert!(!VirtualAlloc((base + at) as *const _, len, MEM_COMMIT, PAGE_EXECUTE_READWRITE).is_null());
            }
            let put = |at: usize, bytes: &[u8]| std::ptr::copy_nonoverlapping(bytes.as_ptr(), (base + at) as *mut u8, bytes.len());
            put(LOOKS.0, &LOOKS.1);
            // pop rsi; ret
            put(LOOKS.0 + LOOKS.1.len(), &[0x5e, 0xc3]);
            // push rsi; mov rsi, FROM_LOOKS; nop x 3 | the title's
            let mut way_in = vec![0x56, 0x48, 0xbe];
            way_in.extend(FROM_LOOKS.to_le_bytes());
            put(LOOKS.0 - way_in.len(), &way_in);
            base
        };
        let pool: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
        let head = &pool[FIRST_FREE / 8];
        head.store(0x7_0000_0000 | u64::from(NONE_FREE), Ordering::Release);
        // SAFETY: the committed word.
        unsafe { ((base + POOL) as *mut usize).write(pool.as_ptr() as usize) };
        // SAFETY: the stand-in; the stop is not there yet.
        assert!(!unsafe { enable(base) }, "code that is not the title's");
        // SAFETY: committed above.
        unsafe { ((base + STOP) as *mut u8).write(0xcc) };
        // SAFETY: the stand-in's bytes are in place.
        assert!(unsafe { enable(base) });
        // SAFETY: our handler, taken out again below.
        let handler = unsafe { AddVectoredExceptionHandler(1, Some(ours)) };
        // SAFETY: the way in, which answers with rax.
        let take: extern "system" fn() -> u64 = unsafe { std::mem::transmute(base + LOOKS.0 - 11) };
        let got = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                head.store(0x8_0000_0002, Ordering::Release);
            });
            take()
        });
        assert_eq!((got, take()), (0x8_0000_0002, 0x8_0000_0002));
        let (times, ms) = waits();
        assert!(times == 1 && ms >= 20, "{times} waits, {ms} ms");
        // SAFETY: our handler and reservation.
        unsafe {
            RemoveVectoredExceptionHandler(handler);
            BASE.store(0, Ordering::Release);
            VirtualFree(base as *mut _, 0, MEM_RELEASE);
        }
        assert!(!wait_for(|| NONE_FREE, Duration::from_millis(5)), "one that never comes is given up on");
    }
}
