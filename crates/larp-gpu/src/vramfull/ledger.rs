// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! When each block of the card's memory was last used, for `LNX_VRAM_FULL`.
//! It only measures. With the switch off there are no marks, and a use is one
//! look at an empty `Option`.
//!
//! A use is what the layer sees while the title's commands are recorded: a
//! texture or buffer bound, drawn into, copied, or named by a barrier. It is
//! the time of the recording, some milliseconds before the card runs it.
//!
//! What is not seen: shaders also pick textures and buffers from the view heap
//! by a number they work out themselves, and no call says which. So a block is
//! one of three ([`Reach`]):
//!
//! - every use of it is seen: it is idle since the last one;
//! - it may be picked too: a use seen lately says it is in use, but none seen
//!   does not say it is idle. Its bytes are *unknown*, and also *unseen* by the
//!   time since the last use seen;
//! - nothing follows it: unknown, and nothing more.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};

use crate::hostmem::{Place, Pool};

/// The moments here are tenths of a second since the start, plus one: 0 is never.
pub(crate) fn stamp() -> u64 {
    (crate::host::moment() & 0xffff_ffff) + 1
}

/// A use within this is no idleness (tenths).
const FRESH: u64 = 50;
/// The times the bytes are counted over (tenths): 5, 30 and 120 s.
const OVER: [u64; 3] = [FRESH, 300, 1200];

/// What the uses seen of a block say of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Reach {
    /// Nothing follows its uses.
    Nothing = 0,
    /// Every use is seen.
    All = 1,
    /// Shaders may also pick it by a number: not every use is seen.
    Picked = 2,
}

/// The chunks of a reserved buffer: when each was last used.
pub(crate) struct Chunks {
    seen: Box<[AtomicU64]>,
    bytes: u64,
}

impl Chunks {
    pub(crate) fn new(width: u64, bytes: u64) -> Arc<Chunks> {
        Arc::new(Chunks { seen: (0..width.div_ceil(bytes.max(1))).map(|_| AtomicU64::new(0)).collect(), bytes: bytes.max(1) })
    }

    /// The `len` bytes at `at` (one at least) are used now.
    pub(crate) fn used(&self, at: u64, len: u64) {
        self.used_at(at, len, stamp());
    }

    fn used_at(&self, at: u64, len: u64, now: u64) {
        let last = at.saturating_add(len.max(1) - 1) / self.bytes;
        for c in at / self.bytes..=last {
            let Some(seen) = self.seen.get(c as usize) else { return };
            note(seen, now);
        }
    }
}

/// Stored only where it changes: threads that use the same block leave its line shared.
fn note(at: &AtomicU64, now: u64) {
    if at.load(Relaxed) != now {
        at.store(now, Relaxed);
    }
}

/// A block of memory alive.
pub(crate) struct Mark {
    pub(super) pool: Pool,
    pub(super) place: Place,
    pub(super) bytes: u64,
    pub(super) shape: Option<crate::vramwho::Kind>,
    /// The address of its host object (0: none): compared, never followed.
    pub(super) object: usize,
    pub(super) born: u64,
    seen: AtomicU64,
    /// The last time it could have been picked, for a block of [`Reach::All`]
    /// (a pass over every buffer view of the heap named it).
    open: AtomicU64,
    /// Texture views of it that lists may name now ([`Viewed`]).
    views: AtomicU32,
    reach: AtomicU8,
    /// Its uses are noted by chunk instead.
    chunk: Option<(Arc<Chunks>, u32)>,
}

impl Mark {
    pub(super) fn new(pool: Pool, place: Place, bytes: u64, shape: Option<crate::vramwho::Kind>, object: usize) -> Mark {
        Mark {
            pool,
            place,
            bytes,
            shape,
            object,
            born: stamp(),
            seen: AtomicU64::new(0),
            open: AtomicU64::new(0),
            views: AtomicU32::new(0),
            reach: AtomicU8::new(Reach::Nothing as u8),
            chunk: None,
        }
    }

    pub(super) fn by_chunk(mut self, chunks: Arc<Chunks>, index: u32) -> Mark {
        self.chunk = Some((chunks, index));
        self.reach(Reach::Picked);
        self
    }

    /// Its uses are noted from now on. Of two that share it, the less sure one stands.
    pub(crate) fn reach(&self, reach: Reach) {
        self.reach.fetch_max(reach as u8, Relaxed);
    }

    /// It is used now.
    pub(crate) fn used(&self) {
        note(&self.seen, stamp());
    }

    /// Shaders may pick it now; nothing says that one does.
    pub(crate) fn open(&self) {
        note(&self.open, stamp());
    }

    fn now(&self) -> Uses {
        let seen = match &self.chunk {
            // (A use from before it was made is of the block that was there.)
            Some((chunks, i)) => chunks.seen.get(*i as usize).map_or(0, |s| s.load(Relaxed)),
            None => self.seen.load(Relaxed),
        };
        Uses {
            reach: match self.reach.load(Relaxed) {
                1 => Reach::All,
                2 => Reach::Picked,
                _ => Reach::Nothing,
            },
            born: self.born,
            seen: if seen < self.born { 0 } else { seen },
            open: self.open.load(Relaxed),
            viewed: self.views.load(Relaxed) > 0,
        }
    }

    /// `kept`: since when no handle of the title's names it (0: one does).
    pub(super) fn judge(&self, kept: u64, now: u64) -> Judged {
        self.now().judge(kept, now)
    }
}

/// A texture view lists may name: its texture is in use while this is held.
/// (The layer lets such a view go a few frames after its last use.)
pub(crate) struct Viewed(Arc<Mark>);

impl Viewed {
    pub(super) fn new(mark: Arc<Mark>) -> Viewed {
        mark.used();
        mark.views.fetch_add(1, Relaxed);
        Viewed(mark)
    }
}

impl Drop for Viewed {
    fn drop(&mut self) {
        self.0.used();
        self.0.views.fetch_sub(1, Relaxed);
    }
}

/// What was noted of a block.
#[derive(Clone, Copy)]
struct Uses {
    reach: Reach,
    born: u64,
    seen: u64,
    open: u64,
    viewed: bool,
}

/// How long a block has not been used, in tenths of a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Judged {
    /// Certain, and at least this long.
    Idle(u64),
    /// No use seen for this long, but it may have been picked.
    Unseen(u64),
    /// No use was ever seen, or nothing follows it.
    Unknown,
}

impl Uses {
    fn judge(self, kept: u64, now: u64) -> Judged {
        let ago = |at: u64| now.saturating_sub(at);
        if self.viewed {
            return Judged::Idle(0);
        }
        if kept != 0 {
            return Judged::Idle(ago(kept.max(self.seen)));
        }
        let seen = (self.seen != 0).then(|| ago(self.seen));
        match (self.reach, seen) {
            (Reach::Nothing, _) => Judged::Unknown,
            (_, Some(seen)) if seen <= FRESH => Judged::Idle(seen),
            (Reach::Picked, Some(seen)) => Judged::Unseen(seen),
            (Reach::Picked, None) => Judged::Unknown,
            (Reach::All, _) => {
                let closed = ago(self.open.max(self.seen).max(self.born));
                match seen {
                    // It could be picked until just now.
                    _ if self.open == 0 || closed > FRESH => Judged::Idle(closed),
                    Some(seen) => Judged::Unseen(seen),
                    None => Judged::Unknown,
                }
            }
        }
    }
}

/// Bytes by how long they were not used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Bytes {
    /// All of which something certain is known, used or idle.
    known: u64,
    /// Certainly not used for over 5, 30 and 120 s.
    pub(super) idle: [u64; 3],
    /// Unknown, and no use seen for over 5, 30 and 120 s.
    pub(super) unseen: [u64; 3],
}

impl Bytes {
    pub(super) fn add(&mut self, bytes: u64, judged: Judged) {
        let (to, ago) = match judged {
            Judged::Idle(ago) => {
                self.known += bytes;
                (&mut self.idle, ago)
            }
            Judged::Unseen(ago) => (&mut self.unseen, ago),
            Judged::Unknown => return,
        };
        for (sum, over) in to.iter_mut().zip(OVER) {
            *sum += if ago > over { bytes } else { 0 };
        }
    }

    /// Of `all` the pool holds, what nothing certain is known of, blocks that were not followed too.
    pub(super) fn unknown(&self, all: u64) -> u64 {
        all.saturating_sub(self.known)
    }

    pub(super) fn json(&self, all: u64) -> String {
        let [i5, i30, i120] = self.idle;
        let [u5, u30, u120] = self.unseen;
        format!(
            "\"idle_5s\":{i5},\"idle_30s\":{i30},\"idle_120s\":{i120},\"unknown\":{},\"unseen_5s\":{u5},\"unseen_30s\":{u30},\
             \"unseen_120s\":{u120}",
            self.unknown(all)
        )
    }
}

impl Judged {
    /// For one block's row, in seconds.
    pub(super) fn json(self) -> String {
        match self {
            Judged::Idle(ago) => format!("\"idle_s\":{}", ago / 10),
            Judged::Unseen(ago) => format!("\"idle_s\":null,\"unseen_s\":{}", ago / 10),
            Judged::Unknown => "\"idle_s\":null".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000;

    fn uses(reach: Reach, seen: u64) -> Uses {
        Uses { reach, born: 100, seen, open: 0, viewed: false }
    }

    #[test]
    fn what_nothing_follows_stays_unknown() {
        assert_eq!(uses(Reach::Nothing, 0).judge(0, NOW), Judged::Unknown);
        assert_eq!(uses(Reach::Nothing, NOW).judge(0, NOW), Judged::Unknown);
    }

    #[test]
    fn a_block_that_may_be_picked_is_never_called_idle() {
        assert_eq!(uses(Reach::Picked, NOW - 50).judge(0, NOW), Judged::Idle(50), "a use seen lately is certain");
        assert_eq!(uses(Reach::Picked, NOW - 51).judge(0, NOW), Judged::Unseen(51));
        assert_eq!(uses(Reach::Picked, 0).judge(0, NOW), Judged::Unknown);
    }

    #[test]
    fn a_kept_texture_is_idle_since_it_was_let_go() {
        assert_eq!(uses(Reach::Picked, NOW - 900).judge(NOW - 400, NOW), Judged::Idle(400));
        assert_eq!(uses(Reach::Picked, NOW - 300).judge(NOW - 400, NOW), Judged::Idle(300), "a view lasted a little longer");
        assert_eq!(uses(Reach::Picked, 0).judge(NOW - 400, NOW), Judged::Idle(400));
    }

    #[test]
    fn a_texture_with_a_view_in_use_is_in_use() {
        let u = Uses { viewed: true, ..uses(Reach::Picked, NOW - 9000) };
        assert_eq!(u.judge(NOW - 400, NOW), Judged::Idle(0));
    }

    #[test]
    fn a_block_whose_every_use_is_seen_is_idle_since_the_last_or_since_it_was_made() {
        assert_eq!(uses(Reach::All, NOW - 700).judge(0, NOW), Judged::Idle(700));
        assert_eq!(uses(Reach::All, 0).judge(0, NOW), Judged::Idle(NOW - 100));
    }

    #[test]
    fn a_copy_the_heap_pass_names_is_unknown_until_the_pass_names_it_no_more() {
        let open = |seen, open| Uses { open, ..uses(Reach::All, seen) }.judge(0, NOW);
        assert_eq!(open(NOW - 700, NOW - 1), Judged::Unseen(700));
        assert_eq!(open(0, NOW - 1), Judged::Unknown);
        assert_eq!(open(NOW - 700, NOW - 200), Judged::Idle(200));
        assert_eq!(open(NOW - 10, NOW - 1), Judged::Idle(10), "used itself lately");
    }

    #[test]
    fn bytes_are_counted_over_each_time_and_the_rest_is_unknown() {
        let mut b = Bytes::default();
        b.add(1, Judged::Idle(50));
        b.add(10, Judged::Idle(51));
        b.add(100, Judged::Idle(301));
        b.add(1000, Judged::Idle(1201));
        b.add(10_000, Judged::Unseen(400));
        b.add(100_000, Judged::Unknown);
        assert_eq!(b.idle, [1110, 1100, 1000]);
        assert_eq!(b.unseen, [10_000, 10_000, 0]);
        // 111_111 followed, and 5 the ledger never heard of.
        assert_eq!(b.unknown(111_116), 110_005);
        assert_eq!(b.unknown(0), 0, "the pool shrank between the two looks");
        assert_eq!(
            b.json(111_116),
            "\"idle_5s\":1110,\"idle_30s\":1100,\"idle_120s\":1000,\"unknown\":110005,\"unseen_5s\":10000,\
             \"unseen_30s\":10000,\"unseen_120s\":0"
        );
    }

    #[test]
    fn a_row_says_null_where_it_is_not_known() {
        assert_eq!(Judged::Idle(129).json(), "\"idle_s\":12");
        assert_eq!(Judged::Unseen(129).json(), "\"idle_s\":null,\"unseen_s\":12");
        assert_eq!(Judged::Unknown.json(), "\"idle_s\":null");
    }

    #[test]
    fn a_use_marks_the_chunks_it_touches_and_none_past_the_end() {
        let c = Chunks::new(40, 10);
        c.used_at(9, 2, 7);
        c.used_at(30, 0, 8);
        c.used_at(35, u64::MAX, 9);
        c.used_at(400, 1, 9);
        let seen: Vec<u64> = c.seen.iter().map(|s| s.load(Relaxed)).collect();
        assert_eq!(seen, [7, 7, 0, 9]);
    }

    #[test]
    fn a_chunk_given_out_again_does_not_take_the_old_ones_use() {
        let c = Chunks::new(20, 10);
        let mark = Mark::new(Pool::Geometry, Place::Card, 10, None, 0).by_chunk(c.clone(), 1);
        let born = mark.born;
        c.used_at(10, 1, born.saturating_sub(1));
        assert_eq!(mark.judge(0, born + 500), Judged::Unknown);
        c.used_at(10, 1, born);
        assert_eq!(mark.judge(0, born + 20), Judged::Idle(20));
        assert_eq!(mark.judge(0, born + 500), Judged::Unseen(500));
    }

    #[test]
    fn of_two_that_share_a_block_the_less_sure_one_stands() {
        let mark = Mark::new(Pool::AliasPool, Place::Card, 1, None, 0);
        mark.reach(Reach::Picked);
        mark.reach(Reach::All);
        assert_eq!(mark.now().reach, Reach::Picked);
    }

    #[test]
    fn a_view_held_keeps_its_texture_in_use() {
        let mark = Arc::new(Mark::new(Pool::Streamed, Place::Card, 1, None, 0));
        mark.reach(Reach::Picked);
        let view = Viewed::new(mark.clone());
        assert_eq!(mark.judge(0, mark.born + 9000), Judged::Idle(0));
        drop(view);
        assert_eq!(mark.judge(0, stamp() + 9000), Judged::Unseen(9000));
    }
}
