// SPDX-License-Identifier: GPL-3.0-or-later

//! Two small ones that cost nothing.
//!
//! - **Glass seen from under water.** With the camera under water the game draws glass a second time, after the water, over
//!   a copy of the scene that is to show through it. Then it puts its black picture over that copy. The test that decides
//!   it now leaves that second time out. From Kelvaroq-Resurrectum, after Coroq.
//! - **Mission waits.** A script can ask how many frames a second the game runs for: 30, 40 or 60 on the console. Without a
//!   limit the answer is 1,000, and a script that turns seconds into frames with it waits many times too long. Without a
//!   limit they now hear 60. A limit that is set is told as it is. From Coroq.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{Place, at};

/// `mov eax, esi; or eax, 20h; cmp eax, 2Bh`: whether what is drawn (`esi`) is glass or a mirror.
const BLACK: Place = Place { at: 0x20_5046, bytes: &[0x89, 0xf0, 0x83, 0xc8, 0x20, 0x83, 0xf8, 0x2b] };
/// `lea eax, [rsi-0Bh]; and al, 0DFh; or al, dil`: the same, and not the second time (`dil`).
const NOT_TWICE: [u8; 8] = [0x8d, 0x46, 0xf5, 0x24, 0xdf, 0x40, 0x08, 0xf8];
/// The test, what puts the two numbers in `esi` and `edi`, and what is done with the answer.
pub(super) const GLASS_PLACES: &[Place] = &[
    BLACK,
    Place { at: 0x20_4cc0, bytes: &[0x89, 0xd6] },
    Place { at: 0x20_4cd8, bytes: &[0x44, 0x89, 0xcf, 0x44, 0x89, 0xc5] },
    Place { at: 0x20_504e, bytes: &[0x0f, 0x84, 0xea, 0x02, 0x00, 0x00, 0x89, 0xe9, 0x89, 0xfa, 0x41, 0x89, 0xd8] },
];

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn glass(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise; as many bytes of whole instructions, which change `eax` and the flags as those did.
    unsafe {
        super::same(base, GLASS_PLACES)?;
        larp_loader::patch(base + BLACK.at, BLACK.bytes, &NOT_TWICE).map_err(at(BLACK.at))
    }
}

/// The scripts' question: `call the rate; mov rcx, [rsi+8]; cdqe; mov [rcx], rax`.
const ASKS: Place = Place { at: 0x3e8_7e6e, bytes: &[0xe8, 0x5d, 0x77, 0x02, 0x00, 0x48, 0x8b, 0x4e, 0x08, 0x48, 0x98, 0x48, 0x89, 0x01] };
const ASKS_CALL: [u8; 5] = [0xe8, 0x5d, 0x77, 0x02, 0x00];
/// `() -> i32`.
const RATE: usize = 0x3ea_f5d0;
/// The game's fastest mode.
const FASTEST: i32 = 60;
/// Above every limit there is to choose: none is set.
const HIGHEST_LIMIT: i32 = 360;

static RATE_AT: AtomicUsize = AtomicUsize::new(0);

fn told(rate: i32) -> i32 {
    if rate > HIGHEST_LIMIT { FASTEST } else { rate }
}

extern "system" fn rate_for_scripts() -> i32 {
    static SAID: AtomicBool = AtomicBool::new(false);
    // SAFETY: the game's function, kept before the call was led here.
    let own: extern "system" fn() -> i32 = unsafe { std::mem::transmute(RATE_AT.load(Ordering::Acquire)) };
    let rate = own();
    if told(rate) != rate && !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("mission waits: a script asked for the frame rate and hears {} in place of {rate}", told(rate));
    }
    told(rate)
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn rate(base: usize) -> Result<(), String> {
    RATE_AT.store(base + RATE, Ordering::Release);
    // SAFETY: the caller's promise; a direct call, of a function that takes and answers the same.
    unsafe {
        super::same(base, &[ASKS])?;
        larp_loader::call_site(base + ASKS.at, &ASKS_CALL, rate_for_scripts as *const () as usize).map_err(at(ASKS.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_told_as_it_is_and_none_as_sixty() {
        assert_eq!([30, 40, 60, 120, 240, 360, 1000].map(told), [30, 40, 60, 120, 240, 360, 60]);
    }

    #[cfg(windows)]
    mod run {
        use super::*;
        use crate::gamefix::image::Image;

        #[test]
        fn a_script_hears_sixty_where_the_game_runs_for_a_thousand() {
            extern "system" fn a_thousand() -> i32 {
                1000
            }
            let image = Image::new(&[ASKS]);
            image.stand_in(RATE, a_thousand as *const () as usize);
            // push rsi; sub rsp, 20h; mov rsi, rcx | the question | add rsp, 20h; pop rsi; ret
            image.write(ASKS.at - 8, &[0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce]);
            image.write(ASKS.at + ASKS.bytes.len(), &[0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3]);
            // SAFETY: the code just written.
            let ask: extern "system" fn(*const usize) = unsafe { std::mem::transmute(image.base + ASKS.at - 8) };
            let mut answer = 0u64;
            let mut hears = || {
                ask([0, &raw mut answer as usize].as_ptr());
                answer
            };
            assert_eq!(hears(), 1000);
            // SAFETY: the test's own image, whose code nothing runs now.
            unsafe { rate(image.base) }.unwrap();
            assert_eq!(hears(), 60);
        }

        #[test]
        fn glass_is_black_behind_but_not_when_drawn_a_second_time() {
            let image = Image::new(GLASS_PLACES);
            // A page of the test's own for the test's code: push rsi; push rdi; mov esi, ecx; mov edi, edx | it |
            // sete al; movzx eax, al; pop rdi; pop rsi; ret
            let black = |what: u32, again: u32| {
                let mut code = vec![0x56, 0x57, 0x89, 0xce, 0x89, 0xd7];
                code.extend(image.read::<[u8; 8]>(BLACK.at));
                code.extend([0x0f, 0x94, 0xc0, 0x0f, 0xb6, 0xc0, 0x5f, 0x5e, 0xc3]);
                image.write(0x1000, &code);
                // SAFETY: the code just written.
                let is: extern "system" fn(u32, u32) -> u32 = unsafe { std::mem::transmute(image.base + 0x1000) };
                is(what, again) != 0
            };
            // Glass, a mirror; opaque things and what covers the screen.
            let kinds = [(0x0b, true), (0x2b, true), (0x0c, false), (0x0e, false), (0x2c, false)];
            for (what, glass) in kinds {
                assert_eq!((black(what, 0), black(what, 1)), (glass, glass), "{what:#x} as the game has it");
            }
            // SAFETY: the test's own image, whose code nothing runs now.
            unsafe { super::super::glass(image.base) }.unwrap();
            for (what, glass) in kinds {
                // Only the flag's low byte is the flag.
                assert_eq!((black(what, 0x5500), black(what, 0x5501)), (glass, false), "{what:#x}");
            }
        }
    }
}
