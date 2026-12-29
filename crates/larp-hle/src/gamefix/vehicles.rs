// SPDX-License-Identifier: GPL-3.0-or-later

//! The freeze near vehicles: a list that leads back into itself.
//!
//! The buffers of the vehicles' shapes come out of one block of memory, whose pieces are in two linked lists: by address,
//! and the free ones. Two threads that made the same piece larger at once could link it twice, and the next thread to walk
//! the list walked it for ever, holding its lock, until the game's watchdog ended it.
//!
//! [`crate::rangelock`] (on by default) keeps the two threads apart, which is the cause. This is for a list that is broken
//! all the same: the three functions that walk one have the walk made here first, over each piece once at most. Where it
//! would not end, or would leave the table, a search says "no room", which the game knows (that part of the vehicle is not
//! drawn), and a piece to be freed stays taken.
//!
//! The walks are described in larp-more-better's `vehfree.rs`; the code is our own. All callers hold the lists' lock.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Caught, Place, at};

/// `(piece, bytes) -> found`: the first free piece that is large enough, from the front and from the back.
/// `push rsi; sub rsp, 20h`.
const FROM_FRONT: Place = Place { at: 0x262_6830, bytes: &[0x56, 0x48, 0x83, 0xec, 0x20] };
const FROM_BACK: Place = Place { at: 0x262_6930, bytes: &[0x56, 0x48, 0x83, 0xec, 0x20] };
/// `(piece)`: gives one back. `push r15; push r14; push r13`.
const GIVE_BACK: Place = Place { at: 0x0ad_5100, bytes: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55] };
pub(super) const PLACES: &[Place] = &[FROM_FRONT, FROM_BACK, GIVE_BACK];

/// In the image: how many pieces the table has (u32), its address, and three numbers (u16): the first of the pieces that
/// stand for free room, the free list's front, and its back.
const COUNT: usize = 0x908_f01c;
const TABLE: usize = 0x908_f020;
const FIRST_FREE: usize = 0x908_f02e;
const FRONT: usize = 0x908_f030;
const BACK: usize = 0x908_f032;

static BASE: AtomicUsize = AtomicUsize::new(0);
static FROM_FRONT_WAS: AtomicUsize = AtomicUsize::new(0);
static FROM_BACK_WAS: AtomicUsize = AtomicUsize::new(0);
static GIVE_BACK_WAS: AtomicUsize = AtomicUsize::new(0);

pub(super) static BROKEN: Caught = Caught::new("times the vehicles' memory list was broken and not walked (each would have been a freeze)");

/// As the game has it in memory. A link of 0xFFFF leads nowhere.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
struct Piece {
    next: u16,
    prev: u16,
    free_next: u16,
    free_prev: u16,
    offset: u32,
    bytes: u32,
    _rest: u32,
}
const _: () = assert!(size_of::<Piece>() == 20);

struct Pieces<'a> {
    table: &'a [Piece],
    first_free: u16,
    front: u16,
    back: u16,
}

/// A list that does not lead where it should.
struct Astray;

impl Pieces<'_> {
    fn get(&self, piece: u16) -> Result<&Piece, Astray> {
        self.table.get(usize::from(piece)).ok_or(Astray)
    }

    fn all_there(&self, links: &[u16]) -> Result<(), Astray> {
        links.iter().try_for_each(|l| self.get(*l).map(drop))
    }

    /// The game's search for free room for `bytes`, and the links it then uses of what it finds.
    fn search(&self, bytes: u32, from_back: bool) -> Result<(), Astray> {
        let (start, end) = if from_back { (self.back, self.front) } else { (self.front, self.back) };
        let onward = |p: &Piece| if from_back { p.free_prev } else { p.free_next };
        let mut at = onward(self.get(start)?);
        for _ in 0..=self.table.len() {
            if at == end {
                return Ok(());
            }
            let p = self.get(at)?;
            if p.bytes >= bytes {
                // It goes in beside what it found, or in its place.
                self.all_there(&[if from_back { p.next } else { p.prev }])?;
                return if p.bytes == bytes { self.all_there(&[p.prev, p.next, p.free_prev, p.free_next]) } else { Ok(()) };
            }
            at = onward(p);
        }
        Err(Astray)
    }

    fn is_free(&self, piece: u16) -> bool {
        piece >= self.first_free && piece != self.front && piece != self.back
    }

    /// What the game reads to give `piece` back.
    fn give_back(&self, piece: u16) -> Result<(), Astray> {
        let p = self.get(piece)?;
        if p.bytes == 0 && [p.next, p.prev, p.free_next, p.free_prev] == [u16::MAX; 4] {
            return Ok(()); // In no list: the game does nothing either.
        }
        let next = self.get(p.next)?;
        self.get(p.prev)?;
        match (self.is_free(p.prev), self.is_free(p.next)) {
            // It joins its neighbours.
            (true, true) => return self.all_there(&[next.next, next.free_next]),
            (true, false) | (false, true) => return Ok(()),
            (false, false) => {}
        }
        // It needs an unused piece to stand for the room...
        let unused = (self.first_free..).zip(self.table.iter().skip(self.first_free.into())).find(|(_, p)| p.bytes == 0);
        if unused.is_none_or(|(i, _)| i == self.front || i == self.back) {
            return Err(Astray);
        }
        // ...and the free one before it, by address, to go in behind.
        let mut at = p.prev;
        for _ in 0..=self.table.len() {
            let p = self.get(at)?;
            if at >= self.first_free {
                return if at == self.back { Err(Astray) } else { self.all_there(&[p.free_next]) };
            }
            at = p.prev;
        }
        Err(Astray)
    }
}

/// Whether the game's walk may be made: `ours` is made first.
fn sound(ours: impl Fn(&Pieces) -> Result<(), Astray>) -> bool {
    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: numbers of the image and the table they lead to, which the calling thread holds the lock of.
    let pieces = unsafe {
        let (count, table) = (*((base + COUNT) as *const u32) as usize, *((base + TABLE) as *const *const Piece));
        if table.is_null() || count == 0 || count > 0x7fff {
            return true; // Not made yet, or not as known: the game's own matter.
        }
        let number = |at: usize| *((base + at) as *const u16);
        Pieces { table: std::slice::from_raw_parts(table, count), first_free: number(FIRST_FREE), front: number(FRONT), back: number(BACK) }
    };
    let sound = ours(&pieces).is_ok();
    if !sound {
        BROKEN.add(1);
    }
    sound
}

fn search(piece: usize, bytes: u64, from_back: bool, was: &AtomicUsize) -> usize {
    if !sound(|p| p.search(bytes as u32, from_back)) {
        return 0;
    }
    // SAFETY: the function as it was, kept before this one was led to.
    let own: extern "system" fn(usize, u64) -> usize = unsafe { std::mem::transmute(was.load(Ordering::Acquire)) };
    own(piece, bytes)
}

extern "system" fn from_front(piece: usize, bytes: u64) -> usize {
    search(piece, bytes, false, &FROM_FRONT_WAS)
}

extern "system" fn from_back(piece: usize, bytes: u64) -> usize {
    search(piece, bytes, true, &FROM_BACK_WAS)
}

extern "system" fn give_back(piece: usize) -> usize {
    if !sound(|p| p.give_back(piece as u16)) {
        return 0;
    }
    // SAFETY: as above.
    let own: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(GIVE_BACK_WAS.load(Ordering::Acquire)) };
    own(piece)
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise. Each of the three works without the others.
    unsafe {
        super::same(base, PLACES)?;
        BASE.store(base, Ordering::Release);
        for (place, ours, was) in [
            (&FROM_FRONT, from_front as *const () as usize, &FROM_FRONT_WAS),
            (&FROM_BACK, from_back as *const () as usize, &FROM_BACK_WAS),
            (&GIVE_BACK, give_back as *const () as usize, &GIVE_BACK_WAS),
        ] {
            larp_loader::detour(base + place.at, place.bytes, &[], ours, was).map_err(at(place.at))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO: u16 = u16::MAX;
    /// Pieces 0 to 3 are vehicles', 4 to 7 stand for free room, 8 is the front and 9 the back.
    const FRONT_IS: u16 = 8;
    const BACK_IS: u16 = 9;

    fn piece(prev: u16, next: u16, free_prev: u16, free_next: u16, bytes: u32) -> Piece {
        Piece { next, prev, free_next, free_prev, offset: 0, bytes, _rest: 0 }
    }

    /// By address: front, vehicle 0 (10), vehicle 1 (20), free 4 (30), vehicle 2 (40), free 5 (50), back.
    fn table() -> [Piece; 10] {
        let none = piece(NO, NO, NO, NO, 0);
        [
            piece(8, 1, NO, NO, 10),
            piece(0, 4, NO, NO, 20),
            piece(4, 5, NO, NO, 40),
            none,
            piece(1, 2, 8, 5, 30),
            piece(2, 9, 4, 9, 50),
            none,
            none,
            piece(NO, 0, NO, 4, 0),
            piece(5, NO, 5, NO, 0),
        ]
    }

    fn pieces(table: &[Piece]) -> Pieces<'_> {
        Pieces { table, first_free: 4, front: FRONT_IS, back: BACK_IS }
    }

    #[test]
    fn a_sound_list_is_left_to_the_game() {
        let table = table();
        for bytes in [1, 30, 31, 50, 51] {
            for from_back in [false, true] {
                assert!(pieces(&table).search(bytes, from_back).is_ok(), "{bytes} {from_back}");
            }
        }
        for piece in 0..4 {
            assert!(pieces(&table).give_back(piece).is_ok(), "{piece}");
        }
    }

    #[test]
    fn a_list_that_leads_back_or_out_is_not_walked() {
        let mut round = table();
        round[5].free_next = 4;
        assert!(pieces(&round).search(60, false).is_err());
        assert!(pieces(&round).search(50, false).is_ok(), "found before it comes round");
        assert!(pieces(&round).search(60, true).is_ok(), "the other way is whole");
        round[4].free_prev = 5;
        assert!(pieces(&round).search(60, true).is_err());
        let mut out = table();
        out[4].free_next = NO;
        assert!(pieces(&out).search(50, false).is_err());
        assert!(pieces(&out).search(30, false).is_err(), "an exact fit is taken out of its lists");
        assert!(pieces(&out).search(20, false).is_ok());
    }

    #[test]
    fn a_piece_is_given_back_only_where_that_ends() {
        let mut round = table();
        round[0].prev = 1;
        round[1].next = 0;
        assert!(pieces(&round).give_back(1).is_err(), "by address, round and round");
        let mut full = table();
        for i in [6, 7] {
            full[i].bytes = 1;
        }
        assert!(pieces(&full).give_back(0).is_err(), "nothing unused to stand for the room");
        assert!(pieces(&full).give_back(1).is_ok(), "it joins the free one beside it");
        let mut out = table();
        out[0].next = NO;
        assert!(pieces(&out).give_back(0).is_err());
        assert!(pieces(&out).give_back(NO).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_games_functions_run_only_on_a_sound_list() {
        use crate::gamefix::image::Image;
        extern "system" fn found(piece: usize, bytes: u64) -> usize {
            piece * 1000 + bytes as usize
        }
        let image = Image::new(PLACES);
        for place in [&FROM_FRONT, &FROM_BACK] {
            image.write(place.at + place.bytes.len(), &[0x48, 0x83, 0xc4, 0x20, 0x5e]); // add rsp, 20h; pop rsi
            image.stand_in(place.at + place.bytes.len() + 5, found as *const () as usize);
        }
        image.write(GIVE_BACK.at + GIVE_BACK.bytes.len(), &[0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f, 0x31, 0xd2]); // pops; xor edx, edx
        image.stand_in(GIVE_BACK.at + GIVE_BACK.bytes.len() + 8, found as *const () as usize);
        let mut table = table();
        image.write(COUNT, &0u32.to_le_bytes());
        image.write(TABLE, &(table.as_mut_ptr() as u64).to_le_bytes());
        for (at, number) in [(FIRST_FREE, 4), (FRONT, FRONT_IS), (BACK, BACK_IS)] {
            image.write(at, &number.to_le_bytes());
        }
        // SAFETY: the test's own image; nothing runs its code yet.
        unsafe { place(image.base) }.unwrap();
        // SAFETY: the code written above.
        let (front, back, give) = unsafe {
            (
                std::mem::transmute::<usize, extern "system" fn(usize, u64) -> usize>(image.base + FROM_FRONT.at),
                std::mem::transmute::<usize, extern "system" fn(usize, u64) -> usize>(image.base + FROM_BACK.at),
                std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(image.base + GIVE_BACK.at),
            )
        };
        assert_eq!(front(3, 60), 3060, "before the table is made");
        image.write(COUNT, &10u32.to_le_bytes());
        assert_eq!((front(3, 60), back(3, 60), give(1)), (3060, 3060, 1000));
        assert_eq!(BROKEN.said(), None);
        table[5].free_next = 4;
        table[4].free_prev = 5;
        table[1].next = NO;
        std::hint::black_box(&mut table);
        assert_eq!((front(3, 60), back(3, 60), give(1)), (0, 0, 0));
        assert_eq!(BROKEN.times.load(Ordering::Relaxed), 3);
    }
}
