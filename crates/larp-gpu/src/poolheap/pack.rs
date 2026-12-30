//! Where the members of the alias pool lie in its heap: each at the lowest place where it
//! overlaps only what it may, in an order. How small the heap ends depends on the order alone,
//! so [`search`] (`LNX_ALIAS_ORDERS`) tries more than the one, largest first: by how much of the
//! pool a member can not overlap, and then again and again with the members that lie highest
//! put first. The order it takes is the same in every run.

/// A member: its bytes, their alignment and its heap.
#[derive(Clone, Copy)]
pub(super) struct Item {
    pub(super) size: u64,
    pub(super) alignment: u64,
    pub(super) heap: usize,
}

/// A layout: each heap's (from, to, member), each member's offset, and the heaps' bytes.
#[derive(Clone)]
pub(super) struct Packed {
    pub(super) placed: Vec<Vec<(u64, u64, usize)>>,
    pub(super) offsets: Vec<u64>,
    pub(super) bytes: u64,
}

/// The times the members that lie highest are put first.
const ROUNDS: usize = 24;

/// The members of `order`, one after the other, each at the lowest offset (0, or the end of one
/// placed) where it overlaps no other by more than `most` says.
pub(super) fn pack(items: &[Item], most: &dyn Fn(usize, usize) -> u64, heaps_n: usize, order: &[usize]) -> Packed {
    let mut placed: Vec<Vec<(u64, u64, usize)>> = vec![Vec::new(); heaps_n];
    let mut ends: Vec<Vec<u64>> = vec![vec![0]; heaps_n];
    let mut offsets = vec![0u64; items.len()];
    for &i in order {
        let Item { size, alignment, heap } = items[i];
        let there = &mut placed[heap];
        let at = ends[heap]
            .iter()
            .map(|&end| end.next_multiple_of(alignment))
            .find(|&at| {
                there
                    .iter()
                    .all(|&(from, to, j)| to <= at || from >= at + size || to.min(at + size) - from.max(at) <= most(i, j))
            })
            .unwrap_or(0);
        offsets[i] = at;
        let end = at + size;
        there.push((at, end, i));
        if let Err(spot) = ends[heap].binary_search(&end) {
            ends[heap].insert(spot, end);
        }
    }
    let bytes = placed.iter().map(|there| there.iter().map(|p| p.1).max().unwrap_or(0)).sum();
    Packed { placed, offsets, bytes }
}

/// The smallest layout of several orders of `first`'s members; `first`'s own where none is
/// smaller.
pub(super) fn search(items: &[Item], most: &dyn Fn(usize, usize) -> u64, heaps_n: usize, first: &[usize]) -> Packed {
    let mut best = pack(items, most, heaps_n, first);
    // The bytes a member may share nothing with: those hard to place first.
    let alone = |i: usize| -> u64 {
        let others = first.iter().filter(|&&j| j != i && items[j].heap == items[i].heap && most(i, j) == 0);
        others.map(|&j| items[j].size).sum()
    };
    let mut by_alone: Vec<(u64, usize)> = first.iter().map(|&i| (alone(i), i)).collect();
    by_alone.sort_by_key(|&(bytes, i)| (std::cmp::Reverse(bytes), std::cmp::Reverse(items[i].size), i));
    let by_alone: Vec<usize> = by_alone.into_iter().map(|(_, i)| i).collect();
    for start in [first, &by_alone] {
        let mut order = start.to_vec();
        for _ in 0..ROUNDS {
            let packed = pack(items, most, heaps_n, &order);
            // Those that reach into the top eighth of their heap go first in the next.
            let high: Vec<bool> = {
                let mut high = vec![false; items.len()];
                for there in &packed.placed {
                    let top = there.iter().map(|p| p.1).max().unwrap_or(0);
                    there.iter().filter(|p| p.1 > top - top / 8).for_each(|p| high[p.2] = true);
                }
                high
            };
            if packed.bytes < best.bytes {
                best = packed;
            }
            let before = order.clone();
            order.sort_by_key(|&i| !high[i]);
            if order == before {
                break;
            }
        }
    }
    best
}

/// A layout in two parts ([`split`]).
pub(super) struct Split {
    /// Twice the heaps: the first part's, then the second part's.
    pub(super) packed: Packed,
    /// Each member's heap among them.
    pub(super) heap_of: Vec<usize>,
    /// The bytes of the first part's heaps and of the second's.
    pub(super) bytes: [u64; 2],
}

/// The members of `used` laid out as if there were no others (`first` is that layout), and those
/// of `rest` where they fit under its top by the same rule; what does not fit goes to a second
/// heap, which nobody has to make before one of its members is asked for (`LNX_POOL_USED`).
pub(super) fn split(items: &[Item], most: &dyn Fn(usize, usize) -> u64, heaps_n: usize, first: Packed, rest: &[usize]) -> Split {
    let Packed { mut placed, mut offsets, bytes: first_bytes } = first;
    let tops: Vec<u64> = placed.iter().map(|there| there.iter().map(|p| p.1).max().unwrap_or(0)).collect();
    let mut heap_of: Vec<usize> = items.iter().map(|i| i.heap).collect();
    let mut over = Vec::new();
    for &i in rest {
        let Item { size, alignment, heap } = items[i];
        let there = &mut placed[heap];
        let at = std::iter::once(0)
            .chain(there.iter().map(|p| p.1.next_multiple_of(alignment)))
            .filter(|&at| at + size <= tops[heap])
            .filter(|&at| {
                there.iter().all(|&(from, to, j)| to <= at || from >= at + size || to.min(at + size) - from.max(at) <= most(i, j))
            })
            .min();
        match at {
            Some(at) => {
                offsets[i] = at;
                there.push((at, at + size, i));
            }
            None => {
                heap_of[i] = heaps_n + heap;
                over.push(i);
            }
        }
    }
    let second = pack(items, most, heaps_n, &over);
    for &i in &over {
        offsets[i] = second.offsets[i];
    }
    placed.extend(second.placed);
    let bytes = [first_bytes, second.bytes];
    Split { packed: Packed { placed, offsets, bytes: bytes[0] + bytes[1] }, heap_of, bytes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_keeps_the_rule_and_the_first_part_is_the_used_ones_alone() {
        let (items, lives) = frame(4, 400);
        let most = |i: usize, j: usize| if lives[i].0 < lives[j].1 && lives[j].0 < lives[i].1 { 0 } else { u64::MAX };
        let order = by_size(&items);
        let (used, rest): (Vec<usize>, Vec<usize>) = order.iter().partition(|&&i| i % 5 != 0);
        let alone = pack(&items, &most, 1, &used);
        let all = pack(&items, &most, 1, &order);
        let s = split(&items, &most, 1, alone.clone(), &rest);
        assert_eq!(s.bytes[0], alone.bytes, "the others do not make it larger");
        assert!(s.bytes[0] < all.bytes);
        assert!(used.iter().all(|&i| s.heap_of[i] == 0 && s.packed.offsets[i] == alone.offsets[i]));
        assert_eq!(s.packed.placed.len(), 2);
        assert_eq!(s.packed.placed.iter().map(Vec::len).sum::<usize>(), items.len(), "every member has a place");
        for (h, there) in s.packed.placed.iter().enumerate() {
            for &(a0, a1, i) in there {
                assert_eq!((h, a0, a1), (s.heap_of[i], s.packed.offsets[i], s.packed.offsets[i] + items[i].size));
                assert!(a0 % items[i].alignment == 0 && a1 <= s.bytes[h]);
                for &(b0, b1, j) in there {
                    assert!(i == j || a1.min(b1).saturating_sub(a0.max(b0)) <= most(i, j), "{i} and {j}");
                }
            }
        }
    }

    #[test]
    fn a_split_with_none_used_or_none_left_is_one_plain_layout() {
        let (items, _) = frame(6, 40);
        let order = by_size(&items);
        let none = |_: usize, _: usize| 0;
        let plain = pack(&items, &none, 1, &order);
        let s = split(&items, &none, 1, plain.clone(), &[]);
        assert_eq!((s.bytes, &s.packed.offsets), ([plain.bytes, 0], &plain.offsets));
        let s = split(&items, &none, 1, pack(&items, &none, 1, &[]), &order);
        assert_eq!((s.bytes, &s.packed.offsets), ([0, plain.bytes], &plain.offsets));
    }

    /// A frame's passes: members of random sizes alive for some of 60 passes, on pages given as
    /// the title's pool gives them; two share memory only when their lives are apart.
    fn frame(seed: u32, n: usize) -> (Vec<Item>, Vec<(u32, u32)>) {
        let mut s = seed;
        let mut next = |most: u32| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) % most
        };
        (0..n)
            .map(|_| {
                let size = [1u64, 2, 4, 8, 16, 32, 64, 130, 260][next(9) as usize] << 16;
                let from = next(60);
                let life = if next(8) == 0 { 40 } else { 1 + next(9) };
                (Item { size: size + (u64::from(next(8)) << 16), alignment: 1 << 16, heap: 0 }, (from, from + life))
            })
            .unzip()
    }

    fn by_size(items: &[Item]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(items[i].size), i));
        order
    }

    fn check(items: &[Item], most: &dyn Fn(usize, usize) -> u64, p: &Packed) {
        assert_eq!(p.placed.iter().map(Vec::len).sum::<usize>(), items.len(), "every member has a place");
        for there in &p.placed {
            for &(a0, a1, i) in there {
                assert_eq!((a0, a1), (p.offsets[i], p.offsets[i] + items[i].size));
                assert_eq!(a0 % items[i].alignment, 0);
                assert!(a1 <= p.bytes);
                for &(b0, b1, j) in there {
                    assert!(i == j || a1.min(b1).saturating_sub(a0.max(b0)) <= most(i, j), "{i} and {j}");
                }
            }
        }
    }

    #[test]
    fn a_member_goes_to_the_lowest_place_it_may_overlap() {
        let items = [2, 1, 1].map(|size| Item { size: size << 16, alignment: 1 << 16, heap: 0 });
        // 1 may lie on 0; 2 on neither.
        let most = |i: usize, j: usize| if i.max(j) == 1 { u64::MAX } else { 0 };
        let p = pack(&items, &most, 1, &[0, 1, 2]);
        assert_eq!(p.offsets, [0, 0, 2 << 16]);
        assert_eq!(p.bytes, 3 << 16);
        check(&items, &most, &p);
    }

    #[test]
    fn a_search_finds_a_smaller_layout_that_keeps_the_rule() {
        let (mut plain, mut searched) = (0, 0);
        for seed in 1..=2 {
            let (items, lives) = frame(seed, 400);
            let most = |i: usize, j: usize| {
                if lives[i].0 < lives[j].1 && lives[j].0 < lives[i].1 { 0 } else { u64::MAX }
            };
            let order = by_size(&items);
            let (a, b) = (pack(&items, &most, 1, &order), search(&items, &most, 1, &order));
            check(&items, &most, &a);
            check(&items, &most, &b);
            assert!(b.bytes <= a.bytes);
            plain += a.bytes;
            searched += b.bytes;
        }
        println!("largest first {} MB, searched {} MB", plain >> 20, searched >> 20);
        assert!(searched < plain, "{searched} of {plain}");
    }

    #[test]
    fn a_bounded_overlap_is_held_to() {
        let (items, lives) = frame(9, 120);
        let most = |i: usize, j: usize| {
            if lives[i].0 < lives[j].1 && lives[j].0 < lives[i].1 { 0 } else { items[i].size.min(items[j].size) / 2 }
        };
        check(&items, &most, &search(&items, &most, 1, &by_size(&items)));
    }

    #[test]
    fn the_layout_is_the_same_every_time() {
        let (items, lives) = frame(3, 100);
        let most =
            |i: usize, j: usize| if lives[i].0 < lives[j].1 && lives[j].0 < lives[i].1 { 0 } else { u64::MAX };
        let order = by_size(&items);
        assert_eq!(search(&items, &most, 1, &order).offsets, search(&items, &most, 1, &order).offsets);
    }

    #[test]
    fn members_left_out_of_the_order_stay_out() {
        let (items, _) = frame(5, 20);
        let p = search(&items, &|_, _| 0, 1, &[3, 4, 5]);
        assert_eq!(p.placed[0].len(), 3);
    }
}
