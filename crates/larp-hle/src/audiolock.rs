// SPDX-License-Identifier: GPL-3.0-or-later

//! A PC whose playback device the game cannot set up no longer makes it stall and stop.
//!
//! The game's mixer (`+0x5267720`) takes a lock and, where it has no output stream, returns without giving it back.
//! That is its state when setting up the default playback device failed. The next thing to mix waits for the lock for
//! good, the sound commands pile up, and the game stops at `+0x4DCBC9D` when they are full, some 15 s in. The mixer
//! has a second way out that does give the lock back and is otherwise the same: the early return's jump is pointed
//! there. The game then runs without sound, and the log says why.
//!
//! The finding and the way out are larp-more-better's. Build 1.0.2.1 only, and only where the code is byte for byte
//! the one read. `LNX_AUDIO_UNLOCK=0` leaves the game's code alone.

use std::sync::atomic::{AtomicBool, Ordering};

use larp_loader::callhook;

/// The first 16 hex digits of build 1.0.2.1's BLAKE3 hash.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// The mixer's `je` to the return that keeps the lock (`je +0x5267CFB`).
const BRANCH: usize = 0x526_7747;
const BRANCH_OLD: [u8; 6] = [0x0F, 0x84, 0xAE, 0x05, 0x00, 0x00];
/// Its way out that gives the lock back: `mov rcx, rdi`, the frame undone, `vzeroupper`, a jump to the unlock.
const EXIT: usize = 0x526_7C7F;
const EXIT_BYTES: [u8; 30] = [
    0x48, 0x89, 0xF9, 0x48, 0x81, 0xC4, 0x68, 0x04, 0x00, 0x00, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41,
    0x5F, 0xC5, 0xF8, 0x77, 0xE9, 0x13, 0x5E, 0xB3, 0xFF,
];
/// `set_no_output(engine, on)`, which the game calls with `on` 1 when it gives up on an output, 0 when it has one.
const NO_OUTPUT: usize = 0x5A6_5430;
const NO_OUTPUT_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];

/// Whether the game has given up on an output.
static SILENT: AtomicBool = AtomicBool::new(false);

/// Says in the log when the game loses its output and when it has one again.
unsafe extern "C" fn output_mode(regs: *mut callhook::Regs) {
    // SAFETY: the thunk passes its saved registers.
    let on = unsafe { (*regs).rdx } & 0xFF != 0;
    if SILENT.swap(on, Ordering::Relaxed) == on {
        return;
    }
    if on {
        tracing::warn!(
            "audio: the game could not set up the playback device and runs without sound. Choose another default device \
             in Windows, or turn its spatial sound on and off again, then start the game again"
        );
    } else {
        tracing::info!("audio: the game has an output again");
    }
}

/// Puts both in.
///
/// # Safety
/// `base` is a mapped image of the build no thread runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: the image's code, read.
    let exit = unsafe { std::slice::from_raw_parts((base + EXIT) as *const u8, EXIT_BYTES.len()) };
    if exit != EXIT_BYTES {
        return Err(format!("the way out at +{EXIT:#x} is {exit:02x?}"));
    }
    // The same length, a jump to another exit of the same function.
    let to = (EXIT - (BRANCH + BRANCH_OLD.len())) as u32;
    let mut new = BRANCH_OLD;
    new[2..].copy_from_slice(&to.to_le_bytes());
    // SAFETY: the caller's promise; `patch` writes only where the bytes are the ones given.
    unsafe { larp_loader::patch(base + BRANCH, &BRANCH_OLD, &new) }.map_err(|e| format!("{e:?}"))?;
    // The word in the log: without it the fix works all the same.
    // SAFETY: as above; the prologue is whole instructions with nothing relative to where they are.
    if let Err(e) = unsafe { callhook::hook_entry(base + NO_OUTPUT, &NO_OUTPUT_ENTRY, output_mode) } {
        tracing::warn!("audio: the game losing its output is not watched: {e}");
    }
    Ok(())
}

/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(hash: &str, base: usize) {
    if !hash.starts_with(BUILD_1_0_2_1) || std::env::var("LNX_AUDIO_UNLOCK").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    // SAFETY: the caller's promise; the offsets are this build's.
    match unsafe { place(base) } {
        Ok(()) => tracing::info!("audio: without a usable playback device the game runs on, silent (LNX_AUDIO_UNLOCK=0: off)"),
        Err(e) => tracing::warn!("audio: the fix for a PC without a usable playback device is not put in: {e}"),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};

    const UNLOCK: usize = 0x4D9_DAB0;
    const EARLY: usize = 0x526_7CFB;
    /// The offset the stand-in's memory starts at, and its size.
    const FROM: usize = 0x4D9_0000;
    const SIZE: usize = 0x100_0000;

    /// The manager of the stand-in: word 0 the lock, word 1 set by a mix, the streams at `+0x52C`.
    type Manager = [u32; 0x52C / 4 + 1];
    const STREAMS: usize = 0x52C / 4;

    type Mix = unsafe extern "system" fn(*mut Manager);
    type Mode = unsafe extern "system" fn(usize, u8) -> u32;

    /// A stand-in for the game at its own offsets, as far as these two functions go. Returns the base they are
    /// counted from, the mixer and the mode function.
    fn image(exit: [u8; 30]) -> (usize, Mix, Mode) {
        // SAFETY: fresh memory of our own, every write within it.
        unsafe {
            let memory = VirtualAlloc(std::ptr::null(), SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            assert!(memory as usize > FROM, "{memory:p}");
            let base = memory as usize - FROM;
            let put = |at: usize, code: &[u8]| std::ptr::copy_nonoverlapping(code.as_ptr(), (base + at) as *mut u8, code.len());

            // push r15, r14, r13, r12, rsi, rdi, rbp, rbx; sub rsp, 468h; mov rdi, rcx; inc [rdi] (the lock);
            // cmp dword [rdi+52Ch], 0
            let head: &[u8] = &[
                0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x68, 0x04, 0x00,
                0x00, 0x48, 0x89, 0xCF, 0xFF, 0x07, 0x83, 0xBF, 0x2C, 0x05, 0x00, 0x00, 0x00,
            ];
            let start = BRANCH - head.len();
            put(start, head);
            put(BRANCH, &BRANCH_OLD);
            // mov dword [rdi+4], 1; jmp the unlocking exit
            let mut mixed = vec![0xC7, 0x47, 0x04, 0x01, 0x00, 0x00, 0x00, 0xE9];
            let after = BRANCH + 6 + mixed.len() + 4;
            mixed.extend_from_slice(&((EXIT - after) as u32).to_le_bytes());
            put(BRANCH + 6, &mixed);
            // The early return: the same epilogue, without the unlock.
            put(EARLY, &exit[3..22]);
            put(EARLY + 19, &[0xC3]);
            put(EXIT, &exit);
            put(UNLOCK, &[0xFF, 0x09, 0xC3]); // dec [rcx]; ret

            // The mode function: its prologue, movzx eax, dl, the epilogue.
            put(NO_OUTPUT, &NO_OUTPUT_ENTRY);
            put(NO_OUTPUT + 7, &[0x0F, 0xB6, 0xC2, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3]);
            (
                base,
                std::mem::transmute::<usize, Mix>(base + start),
                std::mem::transmute::<usize, Mode>(base + NO_OUTPUT),
            )
        }
    }

    /// The lock's count and whether it mixed, after one call with `streams` outputs.
    fn called(mix: Mix, streams: u32) -> (u32, u32) {
        let mut manager: Manager = [0; 0x52C / 4 + 1];
        manager[STREAMS] = streams;
        // SAFETY: the stand-in, with a manager as large as it reads.
        unsafe { mix(&mut manager) };
        (manager[0], manager[1])
    }

    #[test]
    fn without_an_output_the_mixer_gives_its_lock_back() {
        let (base, mix, mode) = image(EXIT_BYTES);
        assert_eq!(called(mix, 0), (1, 0), "the game's code keeps the lock");
        assert_eq!(called(mix, 2), (0, 1));
        // SAFETY: the stand-in, run by nobody else.
        unsafe { place(base) }.expect("put in");
        assert_eq!(called(mix, 0), (0, 0), "given back");
        assert_eq!(called(mix, 2), (0, 1), "with outputs, as before");
        // SAFETY: the stand-in.
        unsafe {
            assert_eq!(mode(0, 1), 1, "the game's function still runs");
            assert!(SILENT.load(Ordering::Relaxed));
            assert_eq!(mode(0, 0), 0);
            assert!(!SILENT.load(Ordering::Relaxed));
        }
    }

    #[test]
    fn a_game_whose_exit_is_not_the_one_read_is_left_as_it_is() {
        let mut other = EXIT_BYTES;
        other[6] = 0x78; // another frame
        let (base, mix, _) = image(other);
        // SAFETY: as above.
        assert!(unsafe { place(base) }.is_err());
        // SAFETY: a read of the stand-in.
        assert_eq!(unsafe { *((base + BRANCH) as *const [u8; 6]) }, BRANCH_OLD);
        let _ = mix;
    }
}
