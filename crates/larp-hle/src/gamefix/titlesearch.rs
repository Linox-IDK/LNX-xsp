// SPDX-License-Identifier: GPL-3.0-or-later

//! The crash on the title screen of some PCs: a search that finds nothing.
//!
//! The game asks three tables for the type of one of its files (`+0x56ed70`). For the first two it has an answer where
//! there is none; of the third it reads a byte at once (`+0x56edab`), and a second function does the same for the file's
//! size (`+0x28cdebd`). Where the third has nothing either, both get an entry that says so: type 255, which is the game's
//! own "no type", and size 0, its own "nothing".
//!
//! One caller must not get it: the one that enters a pack of the game's files itself (`+0x1deeaea`) writes to an array at
//! the type's place. There the game stops as it did, and the log says that a file is damaged.
//!
//! Found by tomk134 (Polka); the second reader and the caller to leave alone by ka1qux (Clancy).

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Caught, Place, at};

/// `call the third table's search; mov al, [rax+0Eh]`.
const TYPE_OF: Place = Place { at: 0x56_eda6, bytes: &[0xe8, 0x75, 0xe4, 0x35, 0x02, 0x8a, 0x40, 0x0e] };
/// `call the same; cmp byte [rax+0Fh], 0`.
const SIZE_OF: Place = Place { at: 0x28c_deb8, bytes: &[0xe8, 0x63, 0xf3, 0xff, 0xff, 0x80, 0x78, 0x0f, 0x00] };
/// `call the function that enters a pack`.
const ENTERS_PACK: Place = Place { at: 0x1de_eaea, bytes: &[0xe8, 0x31, 0xf7, 0x79, 0x00] };
pub(super) const PLACES: &[Place] = &[TYPE_OF, SIZE_OF, ENTERS_PACK];

/// The third table's search, `(table, entry) -> what is known of it`, and the function that enters a pack.
const SEARCH: usize = 0x28c_d220;
const ENTER_PACK: usize = 0x258_e220;

static NO_ENTRY: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0];
static BASE: AtomicUsize = AtomicUsize::new(0);

pub(super) static NOTHING: Caught = Caught::new("times a file's type or size was asked for and not known (each would have been a crash)");

thread_local! {
    static ENTERING_PACK: Cell<bool> = const { Cell::new(false) };
}

extern "system" fn search(table: usize, entry: u32) -> *const u8 {
    // SAFETY: the game's own function in its mapped image, with its own arguments.
    let own: extern "system" fn(usize, u32) -> *const u8 = unsafe { std::mem::transmute(BASE.load(Ordering::Acquire) + SEARCH) };
    let found = own(table, entry);
    if !found.is_null() {
        return found;
    }
    if ENTERING_PACK.get() {
        tracing::error!("title screen search: a pack of the game's files has no type (entry {entry}); the game stops here. One of its files is damaged or was changed");
        return found;
    }
    NOTHING.add(1);
    NO_ENTRY.as_ptr()
}

extern "system" fn enter_pack(handle: usize, entry: u32) -> usize {
    // SAFETY: as above.
    let own: extern "system" fn(usize, u32) -> usize = unsafe { std::mem::transmute(BASE.load(Ordering::Acquire) + ENTER_PACK) };
    let was = ENTERING_PACK.replace(true);
    let answer = own(handle, entry);
    ENTERING_PACK.set(was);
    answer
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise.
    unsafe { super::same(base, PLACES) }?;
    BASE.store(base, Ordering::Release);
    // The pack's first: without it nobody may hear "no type".
    for (place, ours) in [
        (&ENTERS_PACK, enter_pack as *const () as usize),
        (&SIZE_OF, search as *const () as usize),
        (&TYPE_OF, search as *const () as usize),
    ] {
        let call = place.bytes[..5].try_into().expect("a call is five bytes");
        // SAFETY: the caller's promise; a direct call, compared above, of a function that takes and answers the same.
        unsafe { larp_loader::call_site(base + place.at, call, ours) }.map_err(at(place.at))?;
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::gamefix::image::Image;

    static KNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 42, 1];

    #[test]
    fn nothing_found_is_no_type_and_no_size_but_for_a_pack() {
        extern "system" fn knows_seven(_: usize, entry: u32) -> *const u8 {
            if entry == 7 { KNOWN.as_ptr() } else { std::ptr::null() }
        }
        extern "system" fn enters(_: usize, entry: u32) -> usize {
            usize::from(search(0, entry).is_null())
        }
        let image = Image::new(PLACES);
        image.stand_in(SEARCH, knows_seven as *const () as usize);
        image.stand_in(ENTER_PACK, enters as *const () as usize);
        // Each place as a function: sub rsp, 28h | it | (for the size: setne al) | add rsp, 28h; ret
        for (place, then) in [(&TYPE_OF, &[][..]), (&SIZE_OF, &[0x0f, 0x95, 0xc0][..]), (&ENTERS_PACK, &[][..])] {
            image.write(place.at - 4, &[0x48, 0x83, 0xec, 0x28]);
            image.write(place.at + place.bytes.len(), then);
            image.write(place.at + place.bytes.len() + then.len(), &[0x48, 0x83, 0xc4, 0x28, 0xc3]);
        }
        // SAFETY: the test's own image; nothing runs its code yet.
        unsafe { place(image.base) }.unwrap();
        let ask = |place: &Place, entry: u32| {
            // SAFETY: the code just written.
            let ask: extern "system" fn(usize, u32) -> u8 = unsafe { std::mem::transmute(image.base + place.at - 4) };
            ask(0, entry)
        };
        assert_eq!((ask(&TYPE_OF, 7), ask(&SIZE_OF, 7)), (42, 1), "what is known is told as it is");
        assert_eq!((ask(&TYPE_OF, 8), ask(&SIZE_OF, 8)), (0xff, 0));
        assert_eq!((ask(&ENTERS_PACK, 7), ask(&ENTERS_PACK, 8)), (0, 1), "a pack still finds nothing");
        assert!(!ENTERING_PACK.get());
        assert_eq!(NOTHING.times.load(Ordering::Relaxed), 2);
    }
}
