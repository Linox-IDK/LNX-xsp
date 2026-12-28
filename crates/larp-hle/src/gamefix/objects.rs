// SPDX-License-Identifier: GPL-3.0-or-later

//! The crash of a view with too much in it.
//!
//! The game notes every object a frame sees in a list with room for 47,500, and the batches they came in in one for 5,500.
//! Two functions add to them and neither looks whether there is room. The entry past the end lies on the list's own "next
//! free place", so what follows writes wherever that object's address points.
//!
//! Both functions are entered here first, and what does not fit is left out of that frame. The function for a batch (up to
//! 320 objects) says what it is about to add, so that others count it; the one for a single object, which may run very
//! often, only reads: a batch leaves the last [`KEPT`] places free, more than there are threads to add one each.
//!
//! The finding is grosterr's and @sanleesam's, in VODKA (pull requests 96 and 3217, for a crash 0-afk620 reported).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::SeqCst};

use super::{Caught, Place, at};

/// `(object) -> entry`: adds one. Neither caller uses the answer.
const ADD: Place = Place { at: 0x25e_6310, bytes: &[0x56, 0x57, 0x53, 0xb8, 0x20, 0, 0, 0] };
/// `(job, batch)`: adds the batch's objects, their count (u32) at 4. The job's first word leads to its settings.
const ADD_BATCH: Place = Place { at: 0x4f2_aad0, bytes: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20] };
pub(super) const PLACES: &[Place] = &[ADD, ADD_BATCH];

/// In the job's settings: the address of the "next free place" of the list its batch goes to.
const GOES_TO: usize = 0x2_8578;
/// The list, its entries' size, and its "next free place" (an address), right behind the last entry.
const LIST: usize = 0x940_bff0;
const ENTRY: usize = 32;
const NEXT: usize = 0x957_f170;
const ENTRIES: usize = (NEXT - LIST) / ENTRY;
/// The number of batches (u32), and how many there is room for.
const BATCHES_USED: usize = 0x940_bfe0;
const BATCHES: usize = 5_500;

/// Places a batch leaves for single objects, and half of them for those that threads are about to add.
const KEPT: usize = 512;

static BASE: AtomicUsize = AtomicUsize::new(0);
static ADD_WAS: AtomicUsize = AtomicUsize::new(0);
static ADD_BATCH_WAS: AtomicUsize = AtomicUsize::new(0);
/// Objects and batches that calls under way are about to add.
static COMING: AtomicUsize = AtomicUsize::new(0);
static BATCHES_COMING: AtomicUsize = AtomicUsize::new(0);

pub(super) static LEFT_OUT: Caught = Caught::new("objects left out of a frame that saw more than the game has room for");

/// Entries in the list whose next one goes to `next`; an address that is none of the list's counts as full.
fn used(base: usize, next: usize) -> usize {
    match next.checked_sub(base + LIST) {
        Some(bytes) if bytes % ENTRY == 0 => (bytes / ENTRY).min(ENTRIES),
        _ => ENTRIES,
    }
}

fn entries_used(base: usize) -> usize {
    // SAFETY: an aligned word of the image, which the game changes in one piece.
    used(base, unsafe { &*((base + NEXT) as *const AtomicUsize) }.load(SeqCst))
}

/// Places held for one call until it has added its own. They are noted before the list is read: whoever reads it last
/// sees every other, in the list or here.
struct Held<'a>(&'a AtomicUsize, usize);

impl<'a> Held<'a> {
    /// `wanted` places below `most`, or as many as there are, if any.
    fn take(coming: &'a AtomicUsize, most: usize, mut wanted: usize, used: impl Fn() -> usize) -> Option<Self> {
        while wanted > 0 {
            let others = coming.fetch_add(wanted, SeqCst);
            let held = Self(coming, wanted);
            let free = most.saturating_sub(used() + others);
            if free >= wanted {
                return Some(held);
            }
            wanted = free;
        }
        None
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(self.1, SeqCst);
    }
}

extern "system" fn add(object: usize) -> usize {
    let base = BASE.load(Relaxed);
    // What is coming first, then the list: a batch done in between is counted twice, never missed.
    let coming = COMING.load(SeqCst);
    if entries_used(base) + coming > ENTRIES - KEPT / 2 {
        LEFT_OUT.add(1);
        return 0;
    }
    // SAFETY: the function as it was, kept before this one was led to.
    let own: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(ADD_WAS.load(Acquire)) };
    own(object)
}

extern "system" fn add_batch(job: *const usize, batch: *mut u32) -> usize {
    // SAFETY: as above.
    let own: extern "system" fn(*const usize, *mut u32) -> usize = unsafe { std::mem::transmute(ADD_BATCH_WAS.load(Acquire)) };
    let base = BASE.load(Relaxed);
    // SAFETY: the job and the batch of this call, which the function reads the same way.
    let (goes_to, found) = unsafe { (*((*job + GOES_TO) as *const usize), *batch.add(1) as usize) };
    if found == 0 || goes_to != base + NEXT {
        return own(job, batch);
    }
    // SAFETY: an aligned number of the image.
    let batches_used = || unsafe { &*((base + BATCHES_USED) as *const AtomicU32) }.load(SeqCst) as usize;
    let one = Held::take(&BATCHES_COMING, BATCHES, 1, batches_used);
    let held = one.as_ref().and_then(|_| Held::take(&COMING, ENTRIES - KEPT, found, || entries_used(base)));
    let fit = held.as_ref().map_or(0, |h| h.1);
    if fit < found {
        LEFT_OUT.add((found - fit) as u64);
        // SAFETY: the job's own batch. With none the function adds nothing.
        unsafe { *batch.add(1) = fit as u32 };
    }
    own(job, batch)
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise. The first detour works without the second.
    unsafe {
        super::same(base, PLACES)?;
        BASE.store(base, Relaxed);
        larp_loader::detour(base + ADD_BATCH.at, ADD_BATCH.bytes, &[], add_batch as *const () as usize, &ADD_BATCH_WAS).map_err(at(ADD_BATCH.at))?;
        larp_loader::detour(base + ADD.at, ADD.bytes, &[], add as *const () as usize, &ADD_WAS).map_err(at(ADD.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_as_large_as_the_game_says() {
        assert_eq!(ENTRIES, 47_500);
        assert_eq!((NEXT - LIST) % ENTRY, 0);
    }

    #[test]
    fn a_place_that_is_none_of_the_lists_counts_as_full() {
        let base = 0x1000;
        assert_eq!(used(base, base + LIST), 0);
        assert_eq!(used(base, base + LIST + 3 * ENTRY), 3);
        for bad in [base + LIST + 1, base + LIST - ENTRY, 0, usize::MAX & !31] {
            assert_eq!(used(base, bad), ENTRIES, "{bad:#x}");
        }
    }

    #[test]
    fn what_others_are_about_to_add_is_counted() {
        let coming = AtomicUsize::new(0);
        let first = Held::take(&coming, 100, 60, || 20).unwrap();
        assert_eq!(first.1, 60);
        let rest = Held::take(&coming, 100, 60, || 20).unwrap();
        assert_eq!(rest.1, 20, "as many as fit");
        assert!(Held::take(&coming, 100, 1, || 20).is_none());
        drop((first, rest));
        assert_eq!(coming.load(Relaxed), 0);
    }

    #[test]
    fn threads_at_the_end_of_the_list_never_pass_it() {
        // The list as the game fills it: a locked add of the whole batch, with nothing looked at.
        let (coming, list) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let most = 10_000;
        std::thread::scope(|s| {
            for t in 0..8usize {
                let (coming, list) = (&coming, &list);
                s.spawn(move || {
                    for i in 0..2_000usize {
                        if let Some(held) = Held::take(coming, most, 1 + (i * 7 + t) % 320, || list.load(SeqCst)) {
                            list.fetch_add(held.1, SeqCst);
                        }
                    }
                });
            }
        });
        assert_eq!(list.load(Relaxed), most, "full, and not one more");
    }

    #[cfg(windows)]
    #[test]
    fn what_does_not_fit_is_left_out() {
        use crate::gamefix::image::Image;
        // The rest of the two functions: they add what they are told without a look.
        extern "system" fn adds_one(_: usize) -> usize {
            // SAFETY: the test's image.
            unsafe { &*((BASE.load(Relaxed) + NEXT) as *const AtomicUsize) }.fetch_add(ENTRY, SeqCst)
        }
        extern "system" fn adds_batch(_: *const usize, batch: *const u32) -> usize {
            // SAFETY: as above, and the test's batch.
            unsafe {
                let found = *batch.add(1) as usize;
                (*((BASE.load(Relaxed) + BATCHES_USED) as *const AtomicU32)).fetch_add(u32::from(found > 0), SeqCst);
                (*((BASE.load(Relaxed) + NEXT) as *const AtomicUsize)).fetch_add(found * ENTRY, SeqCst);
                found
            }
        }
        let image = Image::new(PLACES);
        // pop rbx, rdi, rsi, and for the batch add rsp, 20h first
        image.write(ADD.at + ADD.bytes.len(), &[0x5b, 0x5f, 0x5e]);
        image.stand_in(ADD.at + ADD.bytes.len() + 3, adds_one as *const () as usize);
        image.write(ADD_BATCH.at + ADD_BATCH.bytes.len(), &[0x48, 0x83, 0xc4, 0x20, 0x5b, 0x5f, 0x5e]);
        image.stand_in(ADD_BATCH.at + ADD_BATCH.bytes.len() + 7, adds_batch as *const () as usize);
        let next = image.base + NEXT;
        let filled = |entries: usize, batches: u32| {
            image.write(NEXT, &(image.base + LIST + entries * ENTRY).to_le_bytes());
            image.write(BATCHES_USED, &batches.to_le_bytes());
        };
        filled(0, 0);
        // SAFETY: the test's own image; nothing runs its code yet.
        unsafe { place(image.base) }.unwrap();
        // SAFETY: the code written above.
        let (one, many) = unsafe {
            (
                std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(image.base + ADD.at),
                std::mem::transmute::<usize, extern "system" fn(*const usize, *mut u32) -> usize>(image.base + ADD_BATCH.at),
            )
        };
        let mut settings = vec![0usize; GOES_TO / 8 + 1];
        settings[GOES_TO / 8] = next;
        let job = settings.as_ptr() as usize;
        let batch = |found: u32| many(&job, [0, found].as_mut_ptr());
        let entries = || used(image.base, image.read::<usize>(NEXT));

        assert_eq!((batch(320), one(1) != 0, entries()), (320, true, 321));
        filled(ENTRIES - KEPT - 100, 0);
        assert_eq!((batch(320), entries()), (100, ENTRIES - KEPT), "a batch is cut to what fits");
        assert_eq!(batch(320), 0);
        filled(0, BATCHES as u32);
        assert_eq!((batch(320), entries()), (0, 0), "no room for a batch more");
        filled(ENTRIES - KEPT / 2, 0);
        assert_ne!(one(1), 0);
        assert_eq!((one(1), entries()), (0, ENTRIES - KEPT / 2 + 1));
        assert_eq!(LEFT_OUT.times.load(Relaxed), 220 + 320 + 320 + 1);
        // Another list than this one is the game's own matter.
        settings[GOES_TO / 8] = 0;
        assert_eq!(batch(320), 320);
        assert_eq!((COMING.load(Relaxed), BATCHES_COMING.load(Relaxed)), (0, 0));
    }
}
