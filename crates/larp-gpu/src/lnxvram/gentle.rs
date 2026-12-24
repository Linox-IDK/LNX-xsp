// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM_GENTLE=1` (with `LNX_VRAM=1`; unset it goes with
//! `LNX_VRAM_FIT`, [`super::fit`]): compaction in
//! small steps, from the layer's target on, in place of the pass a second.
//!
//! Why: with `LNX_VRAM_CALM=1` the passes begin 32 MB under the system's
//! budget. The layer holds its use at its target, some 300 MB lower, so in a
//! run of seven minutes they sat out 371 of 416 while 6 or 7 near-empty heaps
//! (192 to 224 MB) could have gone back for 7 to 15 MB of copies. And a pass
//! queued up to 32 MB of moves at once, whose textures the submitting thread
//! then had to make in one frame.
//!
//! What is done here:
//! - **When**: from the target on, only while no frame was long in the last
//!   second (`crate::stutters`). Past the budget it does not wait for that.
//! - **What**: heaps at most a quarter full, so a heap comes back for a
//!   quarter of its bytes copied at most (past the budget: under half full);
//!   everything in them movable; with room for twice what moves in the other
//!   heaps in use of the same pool ([`pick`]).
//! - **How much**: a step a frame, [`STEP_TEXTURES`] textures and
//!   [`STEP_BYTES`] at most, and [`Tokens`] over time.
//! - **How**: a texture's new place is made on this thread, with no lock held,
//!   and only where a heap in use has room (`crate::texheap::fitting`): a move
//!   never makes a heap. Then, under the handles' lock, the handle is looked
//!   at again and shown its new texture (`crate::mips::relocate`), by the
//!   order every level change goes by: the copy ahead of all that may read it,
//!   views made again once it has run, the old texture let go after the last
//!   submission that may name it.
//! - A heap that is not empty after [`GIVE_UP`] takes textures again and is
//!   left alone for [`COOL`].
//!
//! The governor's wait for compaction (`LNX_VRAM_ORDER`) goes by the pass a
//! second, which does not run here: with this switch it never waits.
//!
//! Making the new texture outside the lock and looking again under it, and a
//! refused heap's rest, are from reading larp-more-better's compaction.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The most moved in one frame.
const STEP_BYTES: u64 = 8 << 20;
const STEP_TEXTURES: usize = 8;
const GIVE_UP: Duration = Duration::from_secs(10);
const COOL: Duration = Duration::from_secs(60);
/// No long frame for this long.
const CALM: Duration = Duration::from_secs(1);
/// Between two looks for heaps to empty, and between two steps' looks at the
/// frame.
const LOOK: Duration = Duration::from_secs(1);
const TURN: Duration = Duration::from_millis(4);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        super::mode() == super::Mode::On
            && match std::env::var("LNX_VRAM_GENTLE").as_deref().map(str::trim) {
                Ok("1" | "on") => true,
                Ok(v) if !v.is_empty() => false,
                _ => super::fit::on(),
            }
    })
}

/// A heap of the streamed textures' pools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Heap {
    pub id: usize,
    pub taken: u64,
    /// Its pool: a texture moves within its own only.
    pub pool: u32,
}

/// The heaps to empty, the emptiest first: with at most `most_taken` bytes in
/// them, all movable (`movable`, by heap; 64 KiB less is alignment), while the
/// heaps left keep `reserve` free in all, and the ones in use of the heap's own
/// pool twice what moves there (room is not always in one piece).
pub(crate) fn pick(heaps: &[Heap], block: u64, reserve: u64, most_taken: u64, movable: &HashMap<usize, u64>) -> Vec<usize> {
    let free = |h: &Heap| block.saturating_sub(h.taken);
    let all: u64 = heaps.iter().map(free).sum();
    let mut sparse: Vec<&Heap> = heaps
        .iter()
        .filter(|h| h.taken > 0 && h.taken <= most_taken)
        .filter(|h| movable.get(&h.id).is_some_and(|&m| m + (64 << 10) >= h.taken))
        .collect();
    sparse.sort_unstable_by_key(|h| (h.taken, h.id));
    let mut picked: Vec<&Heap> = Vec::new();
    for h in sparse {
        if picked.len() == super::DRAIN_MOST || (picked.len() as u64 + 1) * block + reserve > all {
            break;
        }
        let moves: u64 = h.taken + picked.iter().filter(|p| p.pool == h.pool).map(|p| p.taken).sum::<u64>();
        let stays = |s: &&Heap| s.pool == h.pool && s.taken > 0 && s.id != h.id && picked.iter().all(|p| p.id != s.id);
        let room: u64 = heaps.iter().filter(stays).map(free).sum();
        if room >= 2 * moves {
            picked.push(h);
        }
    }
    picked.iter().map(|h| h.id).collect()
}

/// Bytes that may be copied: [`Tokens::RATE`] a second, at most
/// [`Tokens::MOST`] saved up.
pub(crate) struct Tokens {
    pub left: u64,
    pub at: Duration,
}

impl Tokens {
    pub(crate) const RATE: u64 = 8 << 20;
    pub(crate) const MOST: u64 = 64 << 20;

    /// What may be copied at `now`.
    pub(crate) fn refill(&mut self, now: Duration) -> u64 {
        let since = now.saturating_sub(self.at).as_millis() as u64;
        self.at = now;
        self.left = self.left.saturating_add(since.saturating_mul(Self::RATE) / 1000).min(Self::MOST);
        self.left
    }

    pub(crate) fn spend(&mut self, bytes: u64) {
        self.left = self.left.saturating_sub(bytes);
    }
}

/// Since the start: textures moved, their bytes, moves refused for want of
/// room, handles found changed on the way, heaps emptied, heaps given up,
/// steps held back by a long frame; must be zero: textures placed in a heap
/// being emptied.
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const MOVED: usize = 0;
const BYTES: usize = 1;
const REFUSED: usize = 2;
const CHANGED: usize = 3;
const EMPTIED: usize = 4;
const GIVEN_UP: usize = 5;
const HELD: usize = 6;
const LANDED_BACK: usize = 7;

/// The longest step, in microseconds of this thread's time.
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

fn count(what: usize, n: u64) {
    COUNTS[what].fetch_add(n, Relaxed);
}

/// For the line of [`super`].
pub(super) fn words() -> String {
    let c: [u64; 8] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    format!(
        "; gentle compaction (LNX_VRAM_GENTLE=1): heaps emptied {}, given up {}; {} textures moved ({} MB copied), {} found no \
         room, {} changed on the way; longest step {:.1} ms on its own thread; steps held back by a \
         long frame {}; MUST BE ZERO: moved into a heap being emptied {}",
        c[EMPTIED],
        c[GIVEN_UP],
        c[MOVED],
        c[BYTES] >> 20,
        c[REFUSED],
        c[CHANGED],
        LONGEST_US.load(Relaxed) as f64 / 1000.0,
        c[HELD],
        c[LANDED_BACK]
    )
}

/// The heaps being emptied, and what is left to move out of them.
struct Work {
    started: Instant,
    draining: Vec<(usize, Instant)>,
    /// Handles whose textures lie in them.
    queue: Vec<u64>,
    cooled: HashMap<usize, Instant>,
    tokens: Tokens,
    frame: u64,
    looked: Option<Instant>,
}

/// The compaction thread's work, for the run.
pub(super) fn run() {
    let mut w = Work {
        started: Instant::now(),
        draining: Vec::new(),
        queue: Vec::new(),
        cooled: HashMap::new(),
        tokens: Tokens { left: 0, at: Duration::ZERO },
        frame: 0,
        looked: None,
    };
    loop {
        std::thread::sleep(if w.draining.is_empty() { LOOK } else { TURN });
        w.turn();
    }
}

impl Work {
    fn ids(&self) -> Vec<usize> {
        self.draining.iter().map(|d| d.0).collect()
    }

    fn turn(&mut self) {
        let frame = crate::frame::current();
        if std::mem::replace(&mut self.frame, frame) == frame {
            return; // a step a frame, and none while no frame begins
        }
        let Some(f) = crate::cardmem::figures() else { return };
        let pressed = f.used > f.budget;
        if self.draining.is_empty() {
            if f.used > f.target() {
                self.begin(pressed, f.reserve());
            }
            return;
        }
        // Once a second: heaps that are done, or never will be.
        if self.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            self.looked = Some(Instant::now());
            self.settle();
        }
        if !pressed && !crate::stutters::calm(CALM) {
            count(HELD, 1);
            return;
        }
        self.step();
    }

    /// Picks the heaps to empty now.
    fn begin(&mut self, pressed: bool, reserve: u64) {
        if !pressed && !crate::stutters::calm(CALM) {
            return;
        }
        self.cooled.retain(|_, until| *until > Instant::now());
        let Some(heaps) = heaps() else { return };
        let block = crate::texheap::block();
        let mut movable = crate::mips::movable_by_heap();
        movable.retain(|id, _| !self.cooled.contains_key(id));
        let most = if pressed { block / 2 } else { block / 4 };
        let ids = pick(&heaps, block, reserve, most, &movable);
        if ids.is_empty() {
            return;
        }
        crate::texheap::set_draining(&ids);
        self.draining = ids.iter().map(|&id| (id, Instant::now())).collect();
        self.looked = Some(Instant::now());
        self.queue = crate::mips::handles_in(&ids);
    }

    /// Lets go of the heaps that are empty or gone, and of those that did not
    /// empty in time; looks for what is left in the others.
    fn settle(&mut self) {
        let Some(heaps) = heaps() else { return };
        let before = self.draining.len();
        self.draining.retain(|&(id, _)| heaps.iter().any(|h| h.id == id && h.taken > 0));
        count(EMPTIED, (before - self.draining.len()) as u64);
        let before = self.draining.len();
        let cooled = &mut self.cooled;
        self.draining.retain(|&(id, since)| {
            let stays = since.elapsed() < GIVE_UP;
            if !stays {
                cooled.insert(id, Instant::now() + COOL);
            }
            stays
        });
        count(GIVEN_UP, (before - self.draining.len()) as u64);
        let ids = self.ids();
        crate::texheap::set_draining(&ids);
        if self.queue.is_empty() && !ids.is_empty() {
            self.queue = crate::mips::handles_in(&ids);
        }
    }

    fn step(&mut self) {
        let most = self.tokens.refill(self.started.elapsed()).min(STEP_BYTES);
        if self.queue.is_empty() || most == 0 {
            return;
        }
        let from = self.queue.len().saturating_sub(STEP_TEXTURES);
        let ids = self.ids();
        let at = Instant::now();
        let step = crate::mips::relocate(&self.queue[from..], &ids, most);
        LONGEST_US.fetch_max(at.elapsed().as_micros() as u64, Relaxed);
        self.queue.truncate(self.queue.len() - step.looked);
        self.tokens.spend(step.bytes);
        count(MOVED, step.moved);
        count(BYTES, step.bytes);
        count(REFUSED, step.refused);
        count(CHANGED, step.changed);
        count(LANDED_BACK, step.landed_back);
    }
}

fn heaps() -> Option<Vec<Heap>> {
    Some(crate::texheap::pool_fills()?.into_iter().map(|(id, taken, pool)| Heap { id, taken, pool }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn heaps(of: &[(u32, u64)]) -> Vec<Heap> {
        of.iter().enumerate().map(|(i, &(pool, mb))| Heap { id: i + 1, taken: mb * MB, pool }).collect()
    }

    /// Everything in them movable.
    fn all(h: &[Heap]) -> HashMap<usize, u64> {
        h.iter().map(|h| (h.id, h.taken)).collect()
    }

    #[test]
    fn the_emptiest_heaps_go_while_the_reserve_stays() {
        // Free: 2 + 10 + 30 + 28 + 31 = 101 MB.
        let h = heaps(&[(0, 30), (0, 22), (0, 2), (0, 4), (0, 1)]);
        assert_eq!(pick(&h, 32 * MB, 0, 8 * MB, &all(&h)), [5, 3], "a third leaves too little room for what moves");
        assert_eq!(pick(&h, 32 * MB, 60 * MB, 8 * MB, &all(&h)), [5]);
        assert_eq!(pick(&h, 32 * MB, 80 * MB, 8 * MB, &all(&h)), Vec::<usize>::new());
    }

    #[test]
    fn a_heap_over_the_limit_is_left() {
        let h = heaps(&[(0, 9), (0, 12), (0, 14)]);
        assert!(pick(&h, 32 * MB, 0, 8 * MB, &all(&h)).is_empty());
        assert_eq!(pick(&h, 32 * MB, 0, 16 * MB, &all(&h)), [1]);
    }

    #[test]
    fn room_in_another_pool_or_in_an_empty_heap_is_no_room() {
        // Pool 0 has plenty; pool 2's other heap is full.
        let h = heaps(&[(0, 10), (0, 10), (2, 32), (2, 2)]);
        assert!(pick(&h, 32 * MB, 0, 8 * MB, &all(&h)).is_empty());
        let h = heaps(&[(0, 32), (0, 0), (0, 2)]);
        assert!(pick(&h, 32 * MB, 0, 8 * MB, &all(&h)).is_empty(), "from one heap into an empty one gives nothing back");
    }

    #[test]
    fn a_heap_with_a_texture_that_may_not_move_is_left() {
        let h = heaps(&[(0, 10), (0, 4), (0, 6)]);
        let mut m = all(&h);
        m.insert(2, 3 * MB);
        assert_eq!(pick(&h, 32 * MB, 0, 8 * MB, &m), [3]);
        m.remove(&3);
        assert!(pick(&h, 32 * MB, 0, 8 * MB, &m).is_empty());
    }

    #[test]
    fn copying_is_bounded_over_time() {
        let mut t = Tokens { left: 0, at: Duration::ZERO };
        assert_eq!(t.refill(Duration::from_secs(1)), 8 * MB);
        t.spend(10 * MB);
        assert_eq!(t.refill(Duration::from_secs(1)), 0, "a texture larger than what is left takes it all");
        assert_eq!(t.refill(Duration::from_millis(1500)), 4 * MB);
        assert_eq!(t.refill(Duration::from_secs(1000)), 64 * MB);
    }
}
