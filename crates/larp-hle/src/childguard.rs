// SPDX-License-Identifier: GPL-3.0-or-later

//! A part of a thing in the world that is no longer there is left out, instead of the game stopping on it.
//!
//! In the game's code a thing made of parts hands its state on to each part (`+0xdab0ee`) and then asks each what it
//! is (`+0xdab157`), both through the part's own table of functions. Where a part is gone and its memory has been
//! cleared, the table is 0 and the game stops with `0xc0000005 (read 0x28)`; on the console the memory kept its old
//! contents. At both places the table is looked at first, and a part without one is passed over: nothing of it is
//! called or written.
//!
//! The finding is larp-more-better's. Build 1.0.2.1 only, and only where the code is byte for byte the one read.
//! `LNX_CHILD_GUARD=0` leaves the game's code alone.

use std::sync::atomic::{AtomicU32, Ordering};

/// The first 16 hex digits of build 1.0.2.1's BLAKE3 hash.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// Parts passed over since the start, written by the two stubs.
static SKIPPED: AtomicU32 = AtomicU32::new(0);

/// `mov rax, [r15]` / `call [rax+0x28]`: the part in `r15`.
const PASS_ON: usize = 0x00da_b0ee;
const PASS_ON_OLD: [u8; 6] = [0x49, 0x8b, 0x07, 0xff, 0x50, 0x28];
/// From the place the stub returns to, to the loop's test (`+0xdab11f`).
const PASS_ON_SKIP: u8 = 0x2c;
/// `mov edx, 0x1d458290`, the first of three questions: the part in `rdi`.
const ASK: usize = 0x00da_b157;
const ASK_OLD: [u8; 5] = [0xba, 0x90, 0x82, 0x45, 0x1d];
/// From the place the stub returns to, to the next part (`+0xdab196`).
const ASK_SKIP: u8 = 0x3a;

/// Counts one and returns `skip` bytes further on than called from. `rax` is free at both places: they are calls of
/// the game's, or lie after them.
fn leave_out(skip: u8) -> Vec<u8> {
    let mut code = vec![0x48, 0xb8]; // mov rax, &SKIPPED
    code.extend_from_slice(&(std::ptr::from_ref(&SKIPPED) as u64).to_le_bytes());
    code.extend_from_slice(&[0xf0, 0xff, 0x00]); // lock inc dword [rax]
    code.extend_from_slice(&[0x48, 0x83, 0x04, 0x24, skip, 0xc3]); // add qword [rsp], skip; ret
    code
}

/// In place of [`PASS_ON_OLD`]: the call where the part has a table, a jump so the function returns as before.
fn pass_on_stub() -> Vec<u8> {
    // mov rax, [r15]; test rax, rax; jz leave; jmp [rax+0x28]
    let mut code = vec![0x49, 0x8b, 0x07, 0x48, 0x85, 0xc0, 0x74, 0x03, 0xff, 0x60, 0x28];
    code.extend(leave_out(PASS_ON_SKIP));
    code
}

/// In place of [`ASK_OLD`]: the constant where the part has a table.
fn ask_stub() -> Vec<u8> {
    // cmp qword [rdi], 0; je leave; mov edx, 0x1d458290; ret
    let mut code = vec![0x48, 0x83, 0x3f, 0x00, 0x74, 0x06];
    code.extend_from_slice(&ASK_OLD);
    code.push(0xc3);
    code.extend(leave_out(ASK_SKIP));
    code
}

/// Puts the guard at the two sites.
///
/// # Safety
/// Each is mapped code no thread runs yet.
unsafe fn place(pass_on: usize, ask: usize) -> Result<(), larp_loader::DetourError> {
    // SAFETY: the caller's promise; `call_stub` writes only where the bytes are the ones given.
    unsafe {
        larp_loader::call_stub(pass_on, &PASS_ON_OLD, &pass_on_stub())?;
        larp_loader::call_stub(ask, &ASK_OLD, &ask_stub())
    }
}

/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(hash: &str, base: usize) {
    if !hash.starts_with(BUILD_1_0_2_1) || std::env::var("LNX_CHILD_GUARD").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    // SAFETY: the caller's promise; the sites are this build's.
    match unsafe { place(base + PASS_ON, base + ASK) } {
        Ok(()) => tracing::info!("child guard: a part that is gone is passed over (LNX_CHILD_GUARD=0: off)"),
        Err(e) => tracing::warn!("child guard: not put in: {e:?}"),
    }
}

/// A line for the log and the crash report, once a part has been passed over.
fn said() -> Option<String> {
    let skipped = SKIPPED.load(Ordering::Relaxed);
    (skipped > 0).then(|| format!("child guard: {skipped} times a part that was gone was passed over"))
}

/// For the crash report.
pub fn crash_lines(line: &mut dyn FnMut(String)) {
    if let Some(said) = said() {
        line(said);
    }
}

/// For the end of a run.
pub fn summary() {
    if let Some(said) = said() {
        tracing::info!("{said}");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};

    /// A child of the tests': its first word is its table of methods, or 0 once it is gone.
    #[repr(C)]
    struct Child {
        table: *const usize,
        calls: u32,
    }

    extern "system" fn method(child: *mut Child) {
        // SAFETY: the fake code passes the child it was given.
        unsafe { (*child).calls += 1 };
    }

    type Code = unsafe extern "system" fn(*mut Child) -> u32;

    /// Code with `site` in it, after `head`: it answers with `after` (which ends in a jump to the end, written
    /// here) when the site goes on, and with 2 where a skip of `skip` bytes lands. Returns it and the site.
    fn fake(head: &[u8], site: &[u8], after: &[u8], skip: u8) -> (Code, usize) {
        // push r15; push rdi; sub rsp, 0x28
        let mut code = vec![0x41, 0x57, 0x57, 0x48, 0x83, 0xec, 0x28];
        code.extend_from_slice(head);
        let at = code.len();
        code.extend_from_slice(site);
        code.extend_from_slice(after);
        let jump = code.len();
        code.extend_from_slice(&[0xeb, 0]);
        // A call written over the site returns to its sixth byte.
        let landing = at + 5 + usize::from(skip);
        code.resize(landing, 0xcc);
        code.extend_from_slice(&[0xb8, 2, 0, 0, 0]); // mov eax, 2
        let end = code.len();
        code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x28, 0x5f, 0x41, 0x5f, 0xc3]); // add rsp; pop; pop; ret
        code[jump + 1] = (end - jump - 2) as u8;
        // SAFETY: a fresh page of our own, at least as large as the code.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len());
            (std::mem::transmute::<*mut std::ffi::c_void, Code>(page), page as usize + at)
        }
    }

    #[test]
    fn a_child_that_is_gone_is_left_out_and_any_other_is_asked_as_before() {
        // mov r15, rcx | the site | mov eax, 1
        let (pass_on, pass_on_site) = fake(&[0x49, 0x89, 0xcf], &PASS_ON_OLD, &[0xb8, 1, 0, 0, 0], PASS_ON_SKIP);
        // mov rdi, rcx | the site | mov eax, edx
        let (ask, ask_site) = fake(&[0x48, 0x89, 0xcf], &ASK_OLD, &[0x89, 0xd0], ASK_SKIP);
        // SAFETY: code of this test's, run by nobody yet.
        unsafe { place(pass_on_site, ask_site) }.expect("placed");

        let table = [method as *const () as usize; 8];
        let mut here = Child { table: table.as_ptr(), calls: 0 };
        let mut gone = Child { table: std::ptr::null(), calls: 0 };
        // SAFETY: the fake code, with a child laid out as it reads one.
        unsafe {
            assert_eq!((pass_on(&mut here), here.calls), (1, 1), "a child that is there gets its call");
            assert_eq!(ask(&mut here), 0x1d45_8290, "and its question");
            let skipped = SKIPPED.load(Ordering::Relaxed);
            assert_eq!((pass_on(&mut gone), gone.calls), (2, 0));
            assert_eq!(ask(&mut gone), 2);
            assert_eq!(SKIPPED.load(Ordering::Relaxed), skipped + 2);
        }
    }

    #[test]
    fn code_that_is_not_the_one_read_is_left_as_it_is() {
        let other = [0x90u8; 6];
        let (run, site) = fake(&[0x49, 0x89, 0xcf], &other, &[0xb8, 1, 0, 0, 0], PASS_ON_SKIP);
        // SAFETY: as above.
        assert!(unsafe { place(site, site) }.is_err());
        let mut here = Child { table: std::ptr::null(), calls: 0 };
        // SAFETY: the code is untouched: no call in it.
        assert_eq!(unsafe { run(&mut here) }, 1);
    }
}
