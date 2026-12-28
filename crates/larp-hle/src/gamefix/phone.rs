// SPDX-License-Identifier: GPL-3.0-or-later

//! The phone: its photos, and the scene's brightness as it comes up.
//!
//! - **Photos.** The shutter lays a white flash over the picture, which fades in about a fifth of a second. The photo is
//!   copied from that picture a fixed eight frames after the press: gone at 30 FPS, still there at 60 and more, where
//!   every photo gets a white veil. The copy now waits until the flash has faded.
//! - **Brightness.** Taking the phone out and putting it away sets and clears the blur behind it, and both make the game
//!   forget how bright the scene was. The picture jumps for a moment. For the phone's blur alone, the game now remembers.
//!
//! Both are PengVIn's findings. Its wait for the flash ends after 45 frames, which is too few above 225 FPS: here 120.

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use super::{Place, at};

/// `vmovaps xmm0, [rdi+10FE0h]`, the flash's colour, with its strength (f32) at [`FLASH`]: what `rdi` leads to.
const FLASH_DRAWN: Place = Place { at: 0x17c_1aa2, bytes: &[0xc5, 0xf8, 0x28, 0x87, 0xe0, 0x0f, 0x01, 0x00] };
/// The call of the copy, right after the flash is drawn.
const COPIES: Place = Place { at: 0x17c_1b25, bytes: &[0xe8, 0xa6, 0xe9, 0x0f, 0x01] };
const COPY: usize = 0x28c_04d0;
const FLASH: u32 = 0x1_0fec;
/// About one step of 255.
const FADED: f32 = 0.004;
/// Then the copy is made whatever the flash (half a second at 240 FPS, two at 60).
const MOST_FRAMES: u8 = 120;

static FRAMES_WAITED: AtomicU32 = AtomicU32::new(0);

/// In place of the call: on to the copy once the flash has faded, back to the game before. Changes `rax`, `r11` and the
/// flags, which a call may.
fn copy_stub(copy: usize, waited: &'static AtomicU32) -> Vec<u8> {
    let mut code = vec![0x49, 0xbb]; // mov r11, waited
    code.extend((std::ptr::from_ref(waited) as u64).to_le_bytes());
    code.extend([0x81, 0xbf]); // cmp dword [rdi+FLASH], FADED (numbers above 0 compare as their bits)
    code.extend(FLASH.to_le_bytes());
    code.extend(FADED.to_bits().to_le_bytes());
    code.extend([0x7e, 0x0a]); // jle now
    code.extend([0x41, 0xff, 0x03]); // inc dword [r11]
    code.extend([0x41, 0x83, 0x3b, MOST_FRAMES]); // cmp dword [r11], MOST_FRAMES
    code.extend([0x73, 0x01]); // jae now
    code.push(0xc3); // ret
    code.extend([0x41, 0x83, 0x23, 0x00]); // now: and dword [r11], 0
    code.extend([0x48, 0xb8]); // mov rax, copy
    code.extend((copy as u64).to_le_bytes());
    code.extend([0xff, 0xe0]); // jmp rax
    code
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn photo(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise.
    unsafe {
        super::same(base, &[FLASH_DRAWN, COPIES])?;
        larp_loader::call_stub(base + COPIES.at, COPIES.bytes, &copy_stub(base + COPY, &FRAMES_WAITED)).map_err(at(COPIES.at))
    }
}

/// `(name)`: sets the look a script asks for. `sub rsp, 28h; mov edx, ecx`.
const SET_LOOK: Place = Place { at: 0x3c2_3680, bytes: &[0x48, 0x83, 0xec, 0x28, 0x89, 0xca] };
/// `()`: clears it. `mov rax, 3F800000FFFFFFFFh`.
const CLEAR_LOOK: Place = Place { at: 0x3c3_5f40, bytes: &[0x48, 0xb8, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x80, 0x3f] };
/// The number (i32) of the look a script has set, -1 for none.
const LOOK: usize = 0xab4_bb04;
/// For how many frames more the brightness is taken anew (u32), and what the two functions write there.
const ANEW: usize = 0x765_9800;
const ANEW_ASKED: u32 = 3;
/// The name of the phone's blur.
const PHONES: u32 = 0x89fc_4a95;
/// All of the game's code this relies on, as (offset, length, FNV-1a): the two functions, the one that asks for the
/// brightness anew, and the one that reads the number.
const RELIES_ON: [(usize, usize, u64); 4] = [
    (0x3c2_3680, 0x30, 0x2ed4_31b6_379c_cea2),
    (0x3c3_5f40, 0x2c, 0xac2b_57c5_5cde_c7c1),
    (0x5b7_d8f0, 7, 0x6479_7bed_5051_5227),
    (0x555_30a0, 0x1a5, 0x9e59_3af1_0098_09ac),
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static SET_LOOK_WAS: AtomicUsize = AtomicUsize::new(0);
static CLEAR_LOOK_WAS: AtomicUsize = AtomicUsize::new(0);
/// The number the phone's blur has, once it was set.
static PHONES_LOOK: AtomicI32 = AtomicI32::new(-1);

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// Makes `call`, and takes back what it asked of `anew`; a frame that counted it down meanwhile keeps its count.
fn remembering<T>(anew: &AtomicU32, call: impl FnOnce() -> T) -> T {
    let before = anew.load(Relaxed);
    let answer = call();
    let _ = anew.compare_exchange(ANEW_ASKED, before, Relaxed, Relaxed);
    answer
}

fn anew() -> &'static AtomicU32 {
    // SAFETY: an aligned number of the game's in its mapped image.
    unsafe { &*((BASE.load(Acquire) + ANEW) as *const AtomicU32) }
}

fn look() -> i32 {
    // SAFETY: as above.
    unsafe { &*((BASE.load(Acquire) + LOOK) as *const AtomicI32) }.load(Relaxed)
}

extern "system" fn set_look(name: u32) -> u64 {
    // SAFETY: the function as it was, kept before this one was led to.
    let own: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(SET_LOOK_WAS.load(Acquire)) };
    if name != PHONES {
        return own(name);
    }
    let answer = remembering(anew(), || own(name));
    PHONES_LOOK.store(look(), Relaxed);
    answer
}

extern "system" fn clear_look() -> u64 {
    // SAFETY: as above.
    let own: extern "system" fn() -> u64 = unsafe { std::mem::transmute(CLEAR_LOOK_WAS.load(Acquire)) };
    let is = look();
    if is < 0 || is != PHONES_LOOK.load(Relaxed) {
        return own();
    }
    remembering(anew(), || own())
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn light(base: usize) -> Result<(), String> {
    for (place, len, hash) in RELIES_ON {
        // SAFETY: the caller's promise.
        if fnv1a(unsafe { super::code(base + place, len) }) != hash {
            return Err(format!("the code at +{place:#x} is not the one known"));
        }
    }
    // SAFETY: as above.
    unsafe { lead_to_ours(base) }
}

/// # Safety
/// As [`super::install`]. The clear alone does nothing of its own: the phone's look is known from the set.
unsafe fn lead_to_ours(base: usize) -> Result<(), String> {
    BASE.store(base, Release);
    // SAFETY: the caller's promise.
    unsafe {
        larp_loader::detour(base + CLEAR_LOOK.at, CLEAR_LOOK.bytes, &[], clear_look as *const () as usize, &CLEAR_LOOK_WAS).map_err(at(CLEAR_LOOK.at))?;
        larp_loader::detour(base + SET_LOOK.at, SET_LOOK.bytes, &[], set_look as *const () as usize, &SET_LOOK_WAS).map_err(at(SET_LOOK.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_known_by_its_fnv1a() {
        // The algorithm's own test values.
        assert_eq!((fnv1a(b""), fnv1a(b"foobar")), (0xcbf2_9ce4_8422_2325, 0x8594_4171_f739_67e8));
    }

    #[test]
    fn a_count_that_went_on_meanwhile_is_kept() {
        let anew = AtomicU32::new(1);
        remembering(&anew, || anew.store(ANEW_ASKED, Relaxed));
        assert_eq!(anew.load(Relaxed), 1);
        remembering(&anew, || anew.store(ANEW_ASKED - 1, Relaxed));
        assert_eq!(anew.load(Relaxed), ANEW_ASKED - 1);
    }

    #[cfg(windows)]
    mod run {
        use super::*;
        use crate::gamefix::image::Image;

        static COPIED: AtomicU32 = AtomicU32::new(0);
        extern "system" fn copies(a: usize, b: usize, c: usize, d: usize) {
            assert_eq!((a & 0xff, b, c, d), (1, 2, 3, 4), "the copy's arguments");
            COPIED.fetch_add(1, Relaxed);
        }

        #[test]
        fn a_photo_waits_for_the_flash_but_not_for_ever() {
            let image = Image::new(&[FLASH_DRAWN, COPIES]);
            image.stand_in(COPY, copies as *const () as usize);
            // push rdi; sub rsp, 20h; mov rdi, [rsp+50h] (the fifth argument) | the call | add rsp, 20h; pop rdi; ret
            let before = [0x57, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x7c, 0x24, 0x50];
            image.write(COPIES.at - before.len(), &before);
            image.write(COPIES.at + 5, &[0x48, 0x83, 0xc4, 0x20, 0x5f, 0xc3]);
            // SAFETY: the test's own image; nothing runs its code yet.
            unsafe { photo(image.base) }.unwrap();
            // SAFETY: the code just written.
            let frame: extern "system" fn(usize, usize, usize, usize, *const u8) = unsafe { std::mem::transmute(image.base + COPIES.at - before.len()) };
            let mut pass = vec![0u8; FLASH as usize + 4];
            let mut copied_with = |strength: f32| {
                pass[FLASH as usize..].copy_from_slice(&strength.to_le_bytes());
                let was = COPIED.load(Relaxed);
                frame(1, 2, 3, 4, pass.as_ptr());
                COPIED.load(Relaxed) > was
            };
            assert!(copied_with(0.0) && copied_with(-0.0) && copied_with(FADED));
            assert!(!copied_with(0.5) && !copied_with(0.13) && !copied_with(0.0041));
            assert!(copied_with(0.0));
            let frames = (1..).find(|_| copied_with(0.5)).unwrap();
            assert_eq!(frames, usize::from(MOST_FRAMES));
            assert!(!copied_with(0.5), "and it counts anew");
        }

        #[test]
        fn only_the_phones_look_leaves_the_brightness_alone() {
            // What is behind the first bytes: the look's number is its name's last byte, and the brightness is asked anew.
            extern "system" fn sets(name: u32) -> u64 {
                BASE_LOOK(name as i32 & 0xff);
                1
            }
            extern "system" fn clears() -> u64 {
                BASE_LOOK(-1);
                2
            }
            #[allow(non_snake_case)]
            fn BASE_LOOK(is: i32) {
                // SAFETY: the test's image.
                unsafe { &*((BASE.load(Acquire) + LOOK) as *const AtomicI32) }.store(is, Relaxed);
                anew().store(ANEW_ASKED, Relaxed);
            }
            let image = Image::new(&[SET_LOOK, CLEAR_LOOK]);
            image.write(LOOK, &(-1i32).to_le_bytes());
            image.write(ANEW, &0u32.to_le_bytes());
            image.write(SET_LOOK.at + SET_LOOK.bytes.len(), &[0x48, 0x83, 0xc4, 0x28]);
            image.stand_in(SET_LOOK.at + SET_LOOK.bytes.len() + 4, sets as *const () as usize);
            image.stand_in(CLEAR_LOOK.at + CLEAR_LOOK.bytes.len(), clears as *const () as usize);
            assert!(light_refuses(&image), "code that is not the game's");
            // SAFETY: the test's own image; nothing runs its code yet.
            unsafe { lead_to_ours(image.base) }.unwrap();
            // SAFETY: the code written above.
            let (set, clear) = unsafe {
                (
                    std::mem::transmute::<usize, extern "system" fn(u32) -> u64>(image.base + SET_LOOK.at),
                    std::mem::transmute::<usize, extern "system" fn() -> u64>(image.base + CLEAR_LOOK.at),
                )
            };
            let step = |call: &dyn Fn() -> u64| {
                anew().store(0, Relaxed);
                (call(), anew().load(Relaxed))
            };
            assert_eq!(step(&|| set(5)), (1, ANEW_ASKED), "another look");
            assert_eq!(step(&|| clear()), (2, ANEW_ASKED));
            assert_eq!(step(&|| set(PHONES)), (1, 0));
            assert_eq!(step(&|| clear()), (2, 0));
            assert_eq!(step(&|| clear()), (2, ANEW_ASKED), "with none set it is the game's own");
        }

        fn light_refuses(image: &Image) -> bool {
            for (at, len, _) in RELIES_ON {
                image.commit(at, len);
            }
            // SAFETY: the test's own image.
            unsafe { light(image.base) }.is_err()
        }
    }
}
