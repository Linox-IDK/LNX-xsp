//! The free units of a large buffer, and where a new piece goes (`LNX_GEOM_PLACE`, on unless
//! `0`: then the first free run that has room, as before).
//!
//! The first run with room is often a hole much larger than the piece, or bytes whose chunk has
//! no memory while holes elsewhere have it. So a run of about the piece's size is looked for
//! first, among bytes that have memory already; of runs of one size step the lowest is taken,
//! which leaves the buffer's end to run empty. In a model of the streaming (four loads of it)
//! that held 36 to 44 MB less at the peak than the first run did, with no more mappings made.

use std::collections::{BTreeMap, BTreeSet};

/// The runs looked at in a buffer before the first with room is taken.
const LOOKS: usize = 64;

/// Free units: first unit to units, apart, and the same runs by size step.
pub(super) struct Free {
    runs: BTreeMap<u32, u32>,
    by_size: BTreeSet<(u32, u32)>,
}

/// The size step of a run: four to a doubling.
fn step(units: u32) -> u32 {
    let units = units.max(1);
    let doublings = units.ilog2();
    doublings * 4 + ((u64::from(units) << 2 >> doublings) & 3) as u32
}

impl Free {
    pub(super) fn new(units: u32) -> Free {
        let mut free = Free { runs: BTreeMap::new(), by_size: BTreeSet::new() };
        free.insert(0, units);
        free
    }

    fn insert(&mut self, first: u32, units: u32) {
        self.runs.insert(first, units);
        self.by_size.insert((step(units), first));
    }

    fn remove(&mut self, first: u32) -> Option<u32> {
        let units = self.runs.remove(&first)?;
        self.by_size.remove(&(step(units), first));
        Some(units)
    }

    pub(super) fn runs(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.runs.iter().map(|(&first, &units)| (first, units))
    }

    /// Where `n` units go in the first run that has them.
    pub(super) fn first(&self, n: u32) -> Option<u32> {
        self.runs().find(|&(_, units)| units >= n).map(|(first, _)| first)
    }

    /// Where `n` units go in bytes whose chunks (`chunk` units each) all have memory (`has`),
    /// in a run as near their size as there is; with the run's size step.
    pub(super) fn fit(&self, n: u32, chunk: u32, has: &dyn Fn(u32) -> bool) -> Option<(u32, u32)> {
        for &(step, first) in self.by_size.range((step(n), 0)..).take(LOOKS) {
            let end = first + self.runs.get(&first)?;
            let mut at = first;
            while at + n <= end {
                // Past the last chunk without memory that the piece would touch.
                match (at / chunk..=(at + n - 1) / chunk).rev().find(|&c| !has(c)) {
                    None => return Some((step, at)),
                    Some(c) => at = (c + 1) * chunk,
                }
            }
        }
        None
    }

    /// Takes `n` units at `at`, which lie in one run.
    pub(super) fn take(&mut self, at: u32, n: u32) -> bool {
        let Some((&first, &units)) = self.runs.range(..=at).next_back() else { return false };
        if at + n > first + units {
            return false;
        }
        self.remove(first);
        if at > first {
            self.insert(first, at - first);
        }
        if first + units > at + n {
            self.insert(at + n, first + units - at - n);
        }
        true
    }

    /// Units `[first, first + n)` free again, joined with their neighbours.
    pub(super) fn give(&mut self, mut first: u32, mut n: u32) {
        if let Some((&a, &units)) = self.runs.range(..first).next_back()
            && a + units == first
        {
            self.remove(a);
            first = a;
            n += units;
        }
        if let Some(units) = self.remove(first + n) {
            n += units;
        }
        self.insert(first, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Free runs as given in a buffer of 1,000 units.
    fn free(runs: &[(u32, u32)]) -> Free {
        let mut f = Free::new(1000);
        let mut at = 0;
        for &(first, units) in runs {
            if first > at {
                assert!(f.take(at, first - at));
            }
            at = first + units;
        }
        if at < 1000 {
            assert!(f.take(at, 1000 - at));
        }
        f
    }

    #[test]
    fn size_steps_grow_with_the_run() {
        let steps: Vec<u32> = [1, 2, 3, 4, 5, 6, 7, 8, 100, 128, 160, 255, 256].map(step).to_vec();
        assert!(steps.is_sorted() && steps[0] < steps[1]);
        assert_eq!(step(1 << 10) + 4, step(1 << 11));
        assert_ne!(step(1 << 10), step((1 << 10) + (1 << 8)));
        assert_eq!(step(1 << 10), step((1 << 10) + 1));
    }

    #[test]
    fn a_piece_takes_the_run_nearest_its_size() {
        let f = free(&[(0, 200), (300, 40), (400, 600)]);
        assert_eq!(f.fit(40, 100, &|_| true), Some((step(40), 300)));
        assert_eq!(f.first(40), Some(0), "the first run is much larger");
    }

    #[test]
    fn of_runs_of_one_size_the_lowest_is_taken() {
        let f = free(&[(100, 40), (300, 40), (500, 40)]);
        assert_eq!(f.fit(38, 100, &|_| true).map(|p| p.1), Some(100));
    }

    #[test]
    fn a_run_in_the_piece_s_size_step_may_still_be_too_short() {
        let f = free(&[(100, 1024 - 900), (300, 126)]);
        assert_eq!(step(124), step(126));
        assert_eq!(f.fit(126, 1000, &|_| true).map(|p| p.1), Some(300));
    }

    #[test]
    fn only_bytes_with_memory_are_taken() {
        // Chunks of 100 units; 0 and 2 have memory.
        let has = |c: u32| c == 0 || c == 2;
        let f = free(&[(50, 400)]);
        assert_eq!(f.fit(50, 100, &has).map(|p| p.1), Some(50));
        assert_eq!(f.fit(100, 100, &has).map(|p| p.1), Some(200), "the run's part on chunk 2");
        assert_eq!(f.fit(101, 100, &has), None);
        assert_eq!(f.fit(10, 100, &|_| false), None);
    }

    #[test]
    fn taken_units_leave_what_is_around_them_and_come_back_whole() {
        let mut f = Free::new(1000);
        assert!(f.take(200, 100));
        assert_eq!(f.runs().collect::<Vec<_>>(), [(0, 200), (300, 700)]);
        assert!(!f.take(250, 10), "not free");
        assert!(!f.take(190, 20), "past the run's end");
        f.give(200, 100);
        assert_eq!(f.runs().collect::<Vec<_>>(), [(0, 1000)]);
        assert_eq!(f.by_size.len(), 1);
    }

    #[test]
    fn a_long_streaming_run_keeps_the_free_units_right() {
        let mut f = Free::new(1000);
        let (mut taken, mut held) = (Vec::new(), vec![false; 1000]);
        let mut seed = 7u32;
        let mut placed = 0;
        for _ in 0..20_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = (seed >> 16) % 30 + 1;
            if seed >> 31 == 0
                && let Some((_, at)) = f.fit(n, 50, &|c| c != 3)
            {
                assert!(f.take(at, n));
                for u in at..at + n {
                    assert!(!held[u as usize] && u / 50 != 3);
                    held[u as usize] = true;
                }
                taken.push((at, n));
                placed += 1;
            } else if !taken.is_empty() {
                let (at, n) = taken.swap_remove(seed as usize % taken.len());
                held[at as usize..(at + n) as usize].fill(false);
                f.give(at, n);
            }
            let free: u32 = f.runs().map(|r| r.1).sum();
            assert_eq!(free as usize, held.iter().filter(|h| !**h).count());
            assert_eq!(f.by_size.len(), f.runs().count());
        }
        assert!(placed > 5_000, "only {placed} pieces were placed");
    }
}
