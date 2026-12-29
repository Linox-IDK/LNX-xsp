// SPDX-License-Identifier: GPL-3.0-or-later

//! Two things of the world the game takes to be there: an interior's size, and a part of a person or an object.
//!
//! - **Interiors.** A scan over all interiors (`+0x50e7220`) asks each for its bounds. One whose place is taken but whose
//!   data is not there yet has none, and the scan reads address `0x70`. Such a place now has an empty box, least corner
//!   above greatest, which the scan passes over by itself. Processors with a large cache met it most.
//! - **Parts.** Two short functions look a part up and read it at once: whether a part is inactive (`+0x69af23`), and
//!   whether a person lies hurt on the ground (`+0x44f41a4`). Without the part the answers are now yes and no.
//!
//! Both are from PengVIn, the first there from mythical-larp and VIne-xmem.

use std::sync::atomic::{AtomicU32, Ordering};

use super::{Caught, Place, at};

/// In the scan: `mov rcx, [the interior's data]`, the call for its bounds, and the test that passes over an empty box.
const SCAN: Place = Place {
    at: 0x50e_7321,
    bytes: &[
        0x4a, 0x8b, 0x8c, 0x2b, 0x88, 0x01, 0x00, 0x00, 0xe8, 0xe2, 0x02, 0x00, 0x00, 0xc5, 0xf8, 0x28, 0x08, 0xc5, 0xf8, 0x28, 0x50, 0x10,
        0xc5, 0xf0, 0xc2, 0xc2, 0x02, 0xc5, 0xf8, 0x50, 0xc0, 0xf6, 0xd0, 0xa8, 0x07, 0x0f, 0x85, 0x9c, 0x00, 0x00, 0x00,
    ],
};
const ASKS_AT: usize = 8;
const ASKS: [u8; 5] = [0xe8, 0xe2, 0x02, 0x00, 0x00];
/// What it calls: `lea rax, [rcx+70h]; ret`.
const BOUNDS_OF: Place = Place { at: 0x50e_7610, bytes: &[0x48, 0x8d, 0x41, BOUNDS as u8, 0xc3] };
const BOUNDS: usize = 0x70;
pub(super) const INTERIOR_PLACES: &[Place] = &[SCAN, BOUNDS_OF];

/// `test byte [rax+20h], 1; sete al`, with the part in `rax`.
const INACTIVE: Place = Place { at: 0x69_af23, bytes: &[0xf6, 0x40, 0x20, 0x01, 0x0f, 0x94, 0xc0] };
/// `mov al, [rax+0E5Dh]; and al, 40h; shr al, 6`.
const HURT: Place = Place { at: 0x44f_41a4, bytes: &[0x8a, 0x80, 0x5d, 0x0e, 0x00, 0x00, 0x24, 0x40, 0xc0, 0xe8, 0x06] };
pub(super) const PART_PLACES: &[Place] = &[INACTIVE, HURT];

/// Read with instructions that need it aligned.
#[repr(C, align(16))]
struct Bounds([[f32; 4]; 2]);
static EMPTY: Bounds = Bounds([[1.0, 1.0, 1.0, 0.0], [-1.0, -1.0, -1.0, 0.0]]);

pub(super) static NOT_LOADED: Caught = Caught::new("times an interior was not loaded yet and was passed over (each would have been a crash)");
/// Written by the stubs.
static NO_PART: AtomicU32 = AtomicU32::new(0);

extern "system" fn bounds_of(interior: usize) -> usize {
    if interior == 0 {
        NOT_LOADED.add(1);
        return &raw const EMPTY as usize;
    }
    interior + BOUNDS
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn interiors(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise; a direct call, of a function that takes and answers the same.
    unsafe {
        super::same(base, INTERIOR_PLACES)?;
        larp_loader::call_site(base + SCAN.at + ASKS_AT, &ASKS, bounds_of as *const () as usize).map_err(at(SCAN.at))
    }
}

/// The game's instructions at `place` where there is a part; where there is none, one more in [`NO_PART`] and `answer`.
/// Only `rax` and the flags change, as they do in the game's.
fn part_stub(place: &Place, answer: u8) -> Vec<u8> {
    // test rax, rax; jz none | the game's | ret
    let mut code = vec![0x48, 0x85, 0xc0, 0x74, place.bytes.len() as u8 + 1];
    code.extend(place.bytes);
    code.push(0xc3);
    code.extend([0x48, 0xb8]); // none: mov rax, &NO_PART
    code.extend((std::ptr::from_ref(&NO_PART) as u64).to_le_bytes());
    code.extend([0xf0, 0xff, 0x00]); // lock inc dword [rax]
    code.extend([0xb8, answer, 0, 0, 0, 0xc3]); // mov eax, answer; ret
    code
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn parts(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise; whole instructions, which no branch enters but at the first.
    unsafe {
        super::same(base, PART_PLACES)?;
        for (place, answer) in [(&INACTIVE, 1), (&HURT, 0)] {
            larp_loader::call_stub(base + place.at, place.bytes, &part_stub(place, answer)).map_err(at(place.at))?;
        }
    }
    Ok(())
}

pub(super) fn parts_said() -> Option<String> {
    let times = NO_PART.load(Ordering::Relaxed);
    (times > 0).then(|| format!("game fix: {times} times a body part or component was missing (each would have been a crash)"))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::gamefix::image::Image;

    #[test]
    fn an_interior_without_data_is_passed_over_and_the_others_are_looked_at() {
        let image = Image::new(INTERIOR_PLACES);
        // push rbx; push r13; sub rsp, 28h; mov rbx, rcx; xor r13d, r13d | the scan | mov eax, 1; jmp out
        let before = [0x53, 0x41, 0x55, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xcb, 0x45, 0x31, 0xed];
        let out = [0x48, 0x83, 0xc4, 0x28, 0x41, 0x5d, 0x5b, 0xc3];
        image.write(SCAN.at - before.len(), &before);
        image.write(SCAN.at + SCAN.bytes.len(), &[0xb8, 1, 0, 0, 0]);
        image.write(SCAN.at + SCAN.bytes.len() + 5, &out);
        // Where it passes over: xor eax, eax.
        image.write(0x50e_73e6, &[0x31, 0xc0]);
        image.write(0x50e_73e8, &out);
        // SAFETY: the test's own image; nothing runs its code yet.
        unsafe { interiors(image.base) }.unwrap();
        // SAFETY: the code just written.
        let looked_at: extern "system" fn(*const usize) -> u32 = unsafe { std::mem::transmute(image.base + SCAN.at - before.len()) };

        #[repr(C, align(16))]
        struct Interior([u8; BOUNDS], Bounds);
        let there = Interior([0; BOUNDS], Bounds([[0.0; 4], [2.0; 4]]));
        let empty = Interior([0; BOUNDS], Bounds([[3.0; 4], [2.0; 4]]));
        let scan = |interior: usize| {
            let mut slot = [0usize; 0x190 / 8];
            slot[0x188 / 8] = interior;
            looked_at(slot.as_ptr())
        };
        assert_eq!((scan(&raw const there as usize), scan(&raw const empty as usize)), (1, 0), "as the game has it");
        assert_eq!(NOT_LOADED.said(), None);
        assert_eq!(scan(0), 0);
        assert_eq!(NOT_LOADED.times.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_part_answers_as_it_did_and_a_missing_one_is_inactive_and_not_hurt() {
        let image = Image::new(PART_PLACES);
        let [inactive, hurt] = [&INACTIVE, &HURT].map(|p| {
            image.write(p.at - 7, &[0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xc8]); // sub rsp, 28h; mov rax, rcx
            image.write(p.at + p.bytes.len(), &[0x48, 0x83, 0xc4, 0x28, 0xc3]);
            // SAFETY: the code just written.
            unsafe { std::mem::transmute::<usize, extern "system" fn(*const u8) -> u8>(image.base + p.at - 7) }
        });
        let as_the_game_has_it = || {
            for flags in 0..=255u8 {
                let mut part = vec![!flags; 0xe60];
                (part[0x20], part[0xe5d]) = (flags, flags);
                assert_eq!((inactive(part.as_ptr()), hurt(part.as_ptr())), (u8::from(flags & 1 == 0), flags >> 6 & 1), "{flags:#x}");
            }
        };
        as_the_game_has_it();
        // SAFETY: the test's own image, whose code nothing runs now.
        unsafe { parts(image.base) }.unwrap();
        as_the_game_has_it();
        assert_eq!(parts_said(), None);
        assert_eq!((inactive(std::ptr::null()), hurt(std::ptr::null())), (1, 0));
        assert_eq!(NO_PART.load(Ordering::Relaxed), 2);
    }
}
