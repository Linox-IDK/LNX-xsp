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
//! - `LNX_VRAM_WAITING=1` (off): when no heap can be picked, up to
//!   [`WAITERS`] sparse ones that only passing things hold: a texture with a
//!   change open, or one no handle shows (let go, or not shown yet). They take
//!   no new texture, and nothing is moved out of one until all left in it may
//!   move, so a wait that comes to nothing has copied nothing. It lasts
//!   [`WAIT`]; a heap whose wait failed rests twice as long each time.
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
/// `LNX_VRAM_WAITING`: heaps waited for at once, and for how long.
const WAITERS: usize = 2;
const WAIT: Duration = Duration::from_secs(3);
/// A failed wait's rest doubles this many times at most (32 minutes).
const RESTS: u32 = 5;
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

fn waiting_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_VRAM_WAITING").is_ok_and(|v| v.trim() == "1"))
}

/// All that `h` has taken may move (64 KiB less is alignment).
fn all_moves(h: &Heap, movable: &HashMap<usize, u64>) -> bool {
    movable.get(&h.id).is_some_and(|&m| m + (64 << 10) >= h.taken)
}

/// For a wait: the bytes by heap [`pick`] is to take as movable, all of a
/// heap's where nothing known to stay is in it.
fn passing(heaps: &[Heap], held: &HashMap<usize, crate::mips::Held>) -> HashMap<usize, u64> {
    let stays = |h: &Heap| held.get(&h.id).is_some_and(|h| h.shared + h.fixed > 0);
    heaps.iter().filter(|h| !stays(h)).map(|h| (h.id, h.taken)).collect()
}

/// How long a heap rests after its `fails`th failed wait (from 1).
fn rest(fails: u32) -> Duration {
    COOL * (1 << fails.saturating_sub(1).min(RESTS))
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
        .filter(|h| all_moves(h, movable))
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
static COUNTS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];
const MOVED: usize = 0;
const BYTES: usize = 1;
const REFUSED: usize = 2;
const CHANGED: usize = 3;
const EMPTIED: usize = 4;
const GIVEN_UP: usize = 5;
const HELD: usize = 6;
const LANDED_BACK: usize = 7;
/// `LNX_VRAM_WAITING`: heaps waited for, those that could then be emptied (or
/// were by themselves), those that could not.
const WAITED: usize = 8;
const CLEARED: usize = 9;
const IN_VAIN: usize = 10;

/// The longest step, in microseconds of this thread's time.
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

fn count(what: usize, n: u64) {
    COUNTS[what].fetch_add(n, Relaxed);
}

/// For the line of [`super`].
pub(super) fn words() -> String {
    let c: [u64; 11] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    format!(
        "; gentle compaction (LNX_VRAM_GENTLE=1): heaps emptied {}, given up {}; {} textures moved ({} MB copied), {} found no \
         room, {} changed on the way; longest step {:.1} ms on its own thread; steps held back by a \
         long frame {}; MUST BE ZERO: moved into a heap being emptied {}; heaps waited for (LNX_VRAM_WAITING {}) {}, then free to empty {}, in vain {}",
        c[EMPTIED],
        c[GIVEN_UP],
        c[MOVED],
        c[BYTES] >> 20,
        c[REFUSED],
        c[CHANGED],
        LONGEST_US.load(Relaxed) as f64 / 1000.0,
        c[HELD],
        c[LANDED_BACK],
        if waiting_on() { "on" } else { "off" },
        c[WAITED],
        c[CLEARED],
        c[IN_VAIN]
    )
}

/// The heaps being emptied, and what is left to move out of them.
struct Work {
    started: Instant,
    draining: Vec<(usize, Instant)>,
    /// Handles whose textures lie in them.
    queue: Vec<u64>,
    cooled: HashMap<usize, Instant>,
    /// Of `draining`, those waited for: nothing is moved out of them yet.
    waiting: Vec<usize>,
    /// Failed waits by heap.
    fails: HashMap<usize, u32>,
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
        waiting: Vec::new(),
        fails: HashMap::new(),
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
        let mut ids = pick(&heaps, block, reserve, most, &movable);
        if ids.is_empty() && waiting_on() {
            self.fails.retain(|id, _| heaps.iter().any(|h| h.id == *id));
            let mut passing = passing(&heaps, &crate::mips::held_by_heap());
            passing.retain(|id, _| !self.cooled.contains_key(id));
            ids = pick(&heaps, block, reserve, most, &passing);
            ids.truncate(WAITERS);
            self.waiting.clone_from(&ids);
            count(WAITED, ids.len() as u64);
        }
        if ids.is_empty() {
            return;
        }
        crate::texheap::set_draining(&ids);
        self.draining = ids.iter().map(|&id| (id, Instant::now())).collect();
        self.looked = Some(Instant::now());
        let ready = self.ready();
        self.queue = if ready.is_empty() { Vec::new() } else { crate::mips::handles_in(&ready) };
    }

    /// The heaps being emptied in which nothing is waited for.
    fn ready(&self) -> Vec<usize> {
        self.ids().into_iter().filter(|id| !self.waiting.contains(id)).collect()
    }

    /// The heaps waited for: those gone, empty or all movable by now are
    /// waited for no more, and one waited for long enough is let go.
    fn look_at_waiting(&mut self, heaps: &[Heap]) {
        if self.waiting.is_empty() {
            return;
        }
        let movable = crate::mips::movable_by_heap();
        for id in std::mem::take(&mut self.waiting) {
            let Some(since) = self.draining.iter_mut().find(|d| d.0 == id).map(|d| &mut d.1) else { continue };
            if heaps.iter().find(|h| h.id == id && h.taken > 0).is_none_or(|h| all_moves(h, &movable)) {
                count(CLEARED, 1);
                *since = Instant::now(); // (its time to empty begins)
                self.fails.remove(&id);
            } else if since.elapsed() >= WAIT {
                count(IN_VAIN, 1);
                let fails = self.fails.entry(id).or_insert(0);
                *fails += 1;
                self.cooled.insert(id, Instant::now() + rest(*fails));
                self.draining.retain(|d| d.0 != id);
            } else {
                self.waiting.push(id);
            }
        }
    }

    /// Lets go of the heaps that are empty or gone, and of those that did not
    /// empty in time; looks for what is left in the others.
    fn settle(&mut self) {
        let Some(heaps) = heaps() else { return };
        self.look_at_waiting(&heaps);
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
        let ready = self.ready();
        if self.queue.is_empty() && !ready.is_empty() {
            self.queue = crate::mips::handles_in(&ready);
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
    fn only_heaps_held_by_passing_things_are_waited_for() {
        use crate::mips::Held;
        let h = heaps(&[(0, 10), (0, 4), (0, 6), (0, 5)]);
        let held: HashMap<usize, Held> = [
            (2, Held { movable: 3 * MB, busy: MB, ..Held::default() }),
            (3, Held { movable: 5 * MB, shared: MB, ..Held::default() }),
            (4, Held { movable: 4 * MB, fixed: MB, ..Held::default() }),
        ]
        .into_iter()
        .collect();
        let strict = held.iter().map(|(&id, h)| (id, h.movable)).collect();
        assert!(pick(&h, 32 * MB, 0, 8 * MB, &strict).is_empty());
        assert_eq!(pick(&h, 32 * MB, 0, 8 * MB, &passing(&h, &held)), [2]);
    }

    #[test]
    fn a_heap_waited_for_in_vain_rests_longer_each_time() {
        assert_eq!(rest(1), COOL);
        assert_eq!(rest(2), COOL * 2);
        assert_eq!(rest(6), COOL * 32);
        assert_eq!(rest(60), COOL * 32);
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
