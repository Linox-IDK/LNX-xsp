//! The free pieces of a class of card slabs, by the heap they lie in, and when a class grows or
//! gives a heap back (`LNX_SLAB_WHEN_FULL`, `LNX_SLAB_TRIM`; both on unless `0`).
//!
//! At the card's target the class used to get no heap at all. The copies were made all the same,
//! each a committed buffer of its own on the thread that asked: in one run 3,746 of them, 4.6 s
//! together, the longest 168 ms, for the same bytes on the card. So the 64 KiB class and the
//! small ones now grow there too, a little at a time, from the worker.
//!
//! What grows must also shrink: pieces go out from the lowest heap first, so the last heaps made
//! run empty, and one whose pieces are all free goes back while the card is near its target.

use std::collections::BTreeMap;

use super::{BIG, CLASSES};

/// Free pieces, by heap and then by piece.
pub(super) struct Stock<T> {
    free: BTreeMap<(u32, u32), T>,
    /// Per heap: its pieces in all, and those free.
    heaps: BTreeMap<u32, [u32; 2]>,
}

impl<T> Stock<T> {
    pub(super) fn new() -> Stock<T> {
        Stock { free: BTreeMap::new(), heaps: BTreeMap::new() }
    }

    pub(super) fn len(&self) -> usize {
        self.free.len()
    }

    /// A new piece of `heap`.
    pub(super) fn made(&mut self, heap: u32, id: u32, piece: T) {
        self.heaps.entry(heap).or_default()[0] += 1;
        self.put(heap, id, piece);
    }

    /// A piece handed out comes back.
    pub(super) fn put(&mut self, heap: u32, id: u32, piece: T) {
        if self.free.insert((heap, id), piece).is_none() {
            self.heaps.entry(heap).or_default()[1] += 1;
        }
    }

    /// A free piece, of the lowest heap that has one.
    pub(super) fn take(&mut self) -> Option<T> {
        let ((heap, _), piece) = self.free.pop_first()?;
        if let Some(h) = self.heaps.get_mut(&heap) {
            h[1] -= 1;
        }
        Some(piece)
    }

    /// The last heap made whose pieces are all free, with them, if `keep` pieces stay without it.
    pub(super) fn spare(&self, keep: usize) -> Option<u32> {
        self.heaps
            .iter()
            .rev()
            .find(|(_, [all, free])| all == free && self.free.len() >= keep + *all as usize)
            .map(|(&heap, _)| heap)
    }

    /// The pieces of a [`Stock::spare`] heap, which is no longer this stock's.
    pub(super) fn remove(&mut self, heap: u32) -> Vec<T> {
        self.heaps.remove(&heap);
        let after = self.free.split_off(&(heap, 0));
        let (gone, rest): (Vec<_>, Vec<_>) = after.into_iter().partition(|((h, _), _)| *h == heap);
        self.free.extend(rest);
        gone.into_iter().map(|(_, piece)| piece).collect()
    }
}

/// How a class grows: the pieces of its next heap, and the stock under which it is made.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Growth {
    pub(super) pieces: u64,
    pub(super) below: u64,
}

/// The bytes a class grows by where the card has no room for a whole heap.
const GROW_FULL: u64 = 2 << 20;

/// Class `i`, whose heaps hold `per` pieces: with `room` on the card for one, or without.
pub(super) fn growth(i: usize, per: u64, room: bool, when_full: bool) -> Option<Growth> {
    if room {
        return Some(Growth { pieces: per, below: per / 2 });
    }
    if !when_full {
        return None;
    }
    match i {
        // Its pieces are all below 64 KiB: its usual heap is as small.
        BIG.. => Some(Growth { pieces: per, below: per / 2 }),
        0 => {
            let pieces = (GROW_FULL / super::class_bytes(0)).min(per);
            Some(Growth { pieces, below: pieces })
        }
        _ => None,
    }
}

/// The classes a copy of class `i` may be served from, the best first.
pub(super) fn served_by(i: usize) -> impl Iterator<Item = usize> {
    // A small class run dry takes the next one's piece: a buffer of its own costs 64 KiB, and a
    // call into the system on the thread that asks.
    let small = i >= BIG;
    (i..if small { CLASSES } else { i + 1 }).chain(small.then_some(0))
}

#[cfg(test)]
mod tests {
    use super::super::{BIG, CLASSES, class_bytes};
    use super::*;

    fn stock(heaps: &[(u32, u32)]) -> Stock<u32> {
        let mut s = Stock::new();
        let mut id = 0;
        for &(heap, pieces) in heaps {
            for _ in 0..pieces {
                s.made(heap, id, id);
                id += 1;
            }
        }
        s
    }

    #[test]
    fn pieces_go_out_from_the_lowest_heap_first() {
        let mut s = stock(&[(1, 2), (2, 2)]);
        assert_eq!([s.take(), s.take(), s.take()], [Some(0), Some(1), Some(2)]);
        s.put(1, 1, 1);
        assert_eq!([s.take(), s.take(), s.take()], [Some(1), Some(3), None]);
    }

    #[test]
    fn only_a_heap_with_all_its_pieces_free_is_spare() {
        let mut s = stock(&[(1, 2), (2, 2)]);
        assert_eq!(s.take(), Some(0));
        assert_eq!(s.spare(0), Some(2));
        assert_eq!((s.take(), s.take()), (Some(1), Some(2)));
        assert_eq!(s.spare(0), None, "each heap has a piece out");
        s.put(1, 0, 0);
        assert_eq!(s.spare(0), None, "heap 1 still has a piece out");
        s.put(1, 1, 1);
        assert_eq!(s.spare(0), Some(1));
    }

    #[test]
    fn a_spare_heap_leaves_the_stock_asked_for() {
        let s = stock(&[(1, 4), (2, 2)]);
        assert_eq!(s.spare(4), Some(2));
        assert_eq!(s.spare(5), None);
    }

    #[test]
    fn a_removed_heap_is_gone_with_its_pieces() {
        let mut s = stock(&[(1, 1), (2, 2)]);
        assert_eq!(s.remove(2), vec![1, 2]);
        assert_eq!(s.len(), 1);
        assert_eq!(s.spare(0), Some(1));
    }

    #[test]
    fn a_class_grows_by_whole_heaps_while_the_card_has_room() {
        assert_eq!(growth(0, 256, true, true), Some(Growth { pieces: 256, below: 128 }));
        assert_eq!(growth(3, 8, true, false), Some(Growth { pieces: 8, below: 4 }));
    }

    #[test]
    fn at_the_target_the_common_classes_grow_a_little() {
        let g = growth(0, 256, false, true).expect("the 64 KiB class grows");
        assert_eq!(g.pieces * class_bytes(0), 2 << 20);
        assert_eq!(g.below, g.pieces);
        assert_eq!(growth(0, 256, false, false), None, "switched off");
        assert_eq!(growth(3, 8, false, true), None, "a rare class: committed as before");
        for i in BIG..CLASSES {
            let g = growth(i, (1 << 20) / class_bytes(i), false, true).expect("a small class grows");
            assert!(g.pieces * class_bytes(i) <= 1 << 20);
        }
    }

    #[test]
    fn a_small_copy_may_take_a_larger_piece() {
        assert_eq!(served_by(0).collect::<Vec<_>>(), [0]);
        assert_eq!(served_by(3).collect::<Vec<_>>(), [3]);
        assert_eq!(served_by(BIG + 1).collect::<Vec<_>>(), [BIG + 1, BIG + 2, BIG + 3, 0]);
        let small = served_by(BIG).map(class_bytes).collect::<Vec<_>>();
        assert!(small.is_sorted());
    }
}
