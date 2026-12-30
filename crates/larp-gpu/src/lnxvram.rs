// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM` (docs/lnx-vram.md): one owner for the card's memory budget.
//!
//! Step 1, `LNX_VRAM=report`: nothing changes. A line every 5 s and at exit
//! says how much of the streamed-texture heaps is holes (free space between
//! textures that no heap can give back while a texture is left in it), how
//! full each heap is, and what compaction would free: how many heaps could be
//! emptied by moving the textures out of the emptiest ones into the holes of
//! the others, keeping the reserve free, and how many MB that move copies.
//!
//! The estimate counts bytes, not shapes: a texture needs one hole its own
//! size, so real compaction frees at most what this says.
//!
//! Step 2, `LNX_VRAM=1`: the same line, and compaction runs. Once a second
//! the emptiest heaps under half full that the free space can absorb (the
//! reserve kept free) are marked draining (`crate::texheap::set_draining`:
//! the allocator places nothing new in them), and the textures in them are
//! moved out (`crate::mips::compact`), at most `LNX_VRAM_MOVE_MB` (default
//! 32) copied a pass. A heap is done when it is empty or gone; one still
//! holding textures after 10 passes is given up (its textures are ones
//! compaction may not move). Counted, and said with the line.

pub(crate) mod early;
pub(crate) mod fit;
mod gentle;
pub(crate) mod near;
pub(crate) mod speed;

use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

/// What `LNX_VRAM` asks for (read once).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    Report,
    On,
}

pub(crate) fn mode() -> Mode {
    static M: OnceLock<Mode> = OnceLock::new();
    *M.get_or_init(|| {
        let v = std::env::var("LNX_VRAM").unwrap_or_default().trim().to_ascii_lowercase();
        match v.as_str() {
            "" | "0" | "off" => Mode::Off,
            "report" => Mode::Report,
            "1" | "on" => Mode::On,
            other => {
                tracing::warn!("LNX_VRAM: {other:?} is not report or 1; off");
                Mode::Off
            }
        }
    })
}

/// Starts the report thread the first time it is called with the switch on.
/// Cheap after that (one `OnceLock` read): called at every budget look.
pub(crate) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    // (The host is asked for first: `fit::on` goes by its card.)
    if mode() == Mode::Off || STARTED.get().is_some() || crate::host::host().is_none() {
        return;
    }
    STARTED.get_or_init(|| {
        tracing::info!(
            "LNX_VRAM={}: texture heap holes and what compaction {}; a line every 5 s and at exit",
            if mode() == Mode::On { "1" } else { "report" },
            if mode() == Mode::On { "does (moves textures out of the emptiest heaps)" } else { "would free" }
        );
        crate::stall::on_exit(|| line(true));
        if mode() == Mode::On {
            let spawned = std::thread::Builder::new().name("lnx-vram-compact".into()).spawn(|| {
                if gentle::on() && !crate::texheap::make::recycle_on() {
                    tracing::info!("lnx-vram (LNX_VRAM_GENTLE=1): compaction in small steps from the card's target on (LNX_VRAM_CALM is not used)");
                    gentle::run();
                }
                let mut c = Compactor::default();
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    c.pass();
                }
            });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "LNX_VRAM: the compaction thread was not started: nothing is moved");
            }
        }
        let spawned = std::thread::Builder::new().name("lnx-vram-report".into()).spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                line(false);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "LNX_VRAM: the report thread was not started (line at exit only)");
        }
    });
}

/// What the heaps hold and what compaction would do with them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Plan {
    pub heaps: u64,
    pub blocks: u64,
    pub taken: u64,
    /// Free space in the heaps (all of it, the reserve included).
    pub free: u64,
    /// Heaps by fill: under 25%, 25-50%, 50-75%, 75% and over.
    pub by_fill: [u64; 4],
    /// Heaps compaction would empty, and the bytes it would copy to do it.
    pub freeable: u64,
    pub moved: u64,
}

/// The plan for heaps of `block` bytes holding `fills` bytes each, keeping
/// `reserve` bytes free. Emptying k heaps needs the free space left after it
/// (`free - k * block`) to stay at or over the reserve; the emptiest heaps go
/// first, and only heaps under half full (moving a fuller one costs more
/// copying than it frees).
pub(crate) fn plan(fills: &[u64], block: u64, reserve: u64) -> Plan {
    let mut p = Plan { blocks: fills.len() as u64, ..Plan::default() };
    if block == 0 {
        return p;
    }
    p.heaps = block * p.blocks;
    p.taken = fills.iter().map(|&t| t.min(block)).sum();
    p.free = p.heaps - p.taken;
    for &t in fills {
        let quarter = (t.min(block) * 4 / block).min(3) as usize;
        p.by_fill[quarter] += 1;
    }
    let mut sparse: Vec<u64> = fills.iter().map(|&t| t.min(block)).filter(|&t| t < block / 2).collect();
    sparse.sort_unstable();
    let most = p.free.saturating_sub(reserve) / block;
    for t in sparse.into_iter().take(most as usize) {
        p.freeable += 1;
        p.moved += t;
    }
    p
}

/// The most bytes copied a pass (`LNX_VRAM_MOVE_MB`, 1 to 1024; default 32).
fn move_most() -> u64 {
    static M: OnceLock<u64> = OnceLock::new();
    *M.get_or_init(|| {
        std::env::var("LNX_VRAM_MOVE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|mb| (1..=1024).contains(mb)).unwrap_or(32) << 20
    })
}

/// At most this many heaps drain at once (the allocator's table holds 16).
const DRAIN_MOST: usize = 8;
/// Passes a draining heap is given before it is given up.
const DRAIN_PASSES: u32 = 10;

/// Counts since the start: [passes, handles moved, bytes moved, kept
/// textures dropped, their bytes, textures left in place, heaps emptied,
/// heaps given up].
/// The bytes compaction will give back: the heaps being emptied now, or
/// those [`plan`] finds it could empty, the more (0: none).
static FREEING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Times the texture detail governor waited for compaction (`LNX_VRAM_ORDER`).
static WAITED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `LNX_VRAM_ORDER=1` (with `LNX_VRAM=1`): the texture detail governor
/// (`crate::cardmem`, `LARP_DYNAMIC_VRAM`) waits while compaction is
/// emptying heaps that will cover the excess, up to [`ORDER_GRACE`] past its
/// own hold: holes go first, detail last.
pub(crate) fn order_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = mode() == Mode::On && std::env::var("LNX_VRAM_ORDER").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!("lnx-vram (LNX_VRAM_ORDER=1): texture detail drops only after compaction");
        }
        on
    })
}

/// How long past its hold the governor waits for compaction at most.
pub(crate) const ORDER_GRACE: std::time::Duration = std::time::Duration::from_secs(8);

/// Whether the governor waits now: compaction will give back `freeing`
/// bytes, the use is `over` past the line, and it has been over for
/// `held` against a hold of `hold`.
pub(crate) fn wait_for_compaction(over: u64, freeing: u64, held: std::time::Duration, hold: std::time::Duration) -> bool {
    freeing >= over && held < hold + ORDER_GRACE
}

/// For the governor: wait for compaction now ([`order_on`], [`wait_for_compaction`]); counted.
pub(crate) fn governor_waits(over: u64, held: std::time::Duration, hold: std::time::Duration) -> bool {
    let wait = order_on() && wait_for_compaction(over, FREEING.load(std::sync::atomic::Ordering::Relaxed), held, hold);
    if wait {
        WAITED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    wait
}

static COUNTS: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];

fn count(i: usize, n: u64) {
    COUNTS[i].fetch_add(n, std::sync::atomic::Ordering::Relaxed);
}

/// The heaps draining now, with the passes each has had.
#[derive(Default)]
struct Compactor {
    draining: Vec<(usize, u32)>,
    /// `LNX_VRAM_CALM`: under pressure now (new heaps are picked to empty).
    pressed: bool,
}

/// `LNX_VRAM_CALM=1` (with `LNX_VRAM=1`): compaction picks heaps to empty
/// only while the card is under pressure: from when the use goes past the
/// budget less [`CALM_START`] until there is [`CALM_STOP`] of room again.
/// Heaps already being emptied are finished. Without it, compaction runs
/// whenever there are holes to take back, and with the title freeing and
/// placing textures all the time it copies gigabytes for little.
fn calm_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LNX_VRAM_CALM").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on && mode() == Mode::On {
            tracing::info!("lnx-vram (LNX_VRAM_CALM=1): compaction only while the card is near or past its budget");
        }
        on
    })
}

/// Room left under the budget at which calm compaction starts.
const CALM_START: u64 = 32 << 20;
/// Room under the budget at which calm compaction stops.
const CALM_STOP: u64 = 192 << 20;

/// Whether calm compaction is under pressure after this look: `used` of
/// `budget`, `pressed` before.
pub(crate) fn pressed_after(pressed: bool, used: u64, budget: u64) -> bool {
    if pressed { used + CALM_STOP > budget } else { used + CALM_START > budget }
}

/// Passes calm compaction sat out (no pressure).
static CALM_IDLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Compactor {
    fn pass(&mut self) {
        if crate::texheap::make::recycle_on() {
            static SAID: OnceLock<()> = OnceLock::new();
            SAID.get_or_init(|| tracing::warn!("LNX_VRAM=1: off with LARP_TEX_MAKE=recycle (its parked textures skip the allocator)"));
            return;
        }
        let Some(fills) = crate::texheap::block_fills() else { return };
        count(0, 1);
        // Done: gone, or empty (the allocator may keep one empty heap a pool).
        let before = self.draining.len();
        self.draining.retain(|&(id, _)| fills.iter().any(|&(h, taken)| h == id && taken > 0));
        count(6, (before - self.draining.len()) as u64);
        let before = self.draining.len();
        self.draining.retain_mut(|(_, passes)| {
            *passes += 1;
            *passes <= DRAIN_PASSES
        });
        count(7, (before - self.draining.len()) as u64);
        let reserve = crate::cardmem::figures().map_or(0, |f| f.reserve());
        let block = crate::texheap::block();
        let could = plan(&fills.iter().map(|&(_, t)| t).collect::<Vec<_>>(), block, reserve).freeable * block;
        if calm_on() {
            if let Some(f) = crate::cardmem::figures() {
                self.pressed = pressed_after(self.pressed, f.used, f.budget);
            }
            if !self.pressed && self.draining.is_empty() {
                CALM_IDLE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                FREEING.store(could, std::sync::atomic::Ordering::Relaxed);
                crate::texheap::set_draining(&[]);
                return;
            }
        }
        if self.draining.is_empty() && (!calm_on() || self.pressed) {
            let movable = crate::mips::movable_by_heap();
            self.draining = victims(&fills, crate::texheap::block(), reserve, &movable).into_iter().map(|id| (id, 0)).collect();
        }
        let ids: Vec<usize> = self.draining.iter().map(|&(id, _)| id).collect();
        crate::texheap::set_draining(&ids);
        FREEING.store((ids.len() as u64 * block).max(could), std::sync::atomic::Ordering::Relaxed);
        if ids.is_empty() {
            return;
        }
        let m = crate::mips::compact(&ids, move_most());
        count(1, m.moved);
        count(2, m.bytes);
        count(3, m.dropped);
        count(4, m.dropped_bytes);
        count(5, m.left);
    }
}

/// The heaps to empty now: as [`plan`] picks them, by id, at most [`DRAIN_MOST`];
/// only heaps everything in which compaction may move (`movable`, bytes by heap
/// id, at least what the heap has taken, less a 64 KiB slack for alignment).
pub(crate) fn victims(fills: &[(usize, u64)], block: u64, reserve: u64, movable: &std::collections::HashMap<usize, u64>) -> Vec<usize> {
    let taken: Vec<u64> = fills.iter().map(|&(_, t)| t).collect();
    let n = plan(&taken, block, reserve).freeable as usize;
    let all_movable = |id: usize, t: u64| movable.get(&id).is_some_and(|&m| m + (64 << 10) >= t);
    let mut sparse: Vec<(u64, usize)> =
        fills.iter().filter(|&&(id, t)| t > 0 && t < block / 2 && all_movable(id, t)).map(|&(id, t)| (t, id)).collect();
    sparse.sort_unstable();
    sparse.into_iter().take(n.min(DRAIN_MOST)).map(|(_, id)| id).collect()
}

/// The bytes taken in each heap under half full that would not empty, as not
/// all in it is `movable`.
fn held_by_others(fills: &[(usize, u64)], block: u64, movable: &std::collections::HashMap<usize, u64>) -> Vec<u64> {
    let stuck = |id: usize, t: u64| movable.get(&id).copied().unwrap_or(0) + (64 << 10) < t;
    fills.iter().filter(|&&(id, t)| t < block / 2 && stuck(id, t)).map(|&(_, t)| t).collect()
}

fn line(exit: bool) {
    static LAST: Mutex<u64> = Mutex::new(0);
    let mb = |b: u64| b >> 20;
    let Some(fills) = crate::texheap::block_fills() else {
        tracing::info!("lnx-vram (LNX_VRAM): no streamed texture placed yet");
        return;
    };
    let held = held_by_others(&fills, crate::texheap::block(), &crate::mips::movable_by_heap());
    let fills: Vec<u64> = fills.into_iter().map(|(_, t)| t).collect();
    let reserve = crate::cardmem::figures().map_or(0, |f| f.reserve());
    let p = plan(&fills, crate::texheap::block(), reserve);
    let figures = crate::cardmem::figures().map_or_else(
        || "the system reports no figures".to_owned(),
        |f| {
            format!(
                "in use {} of a budget of {}{} ({} {} MB), target {}, reserve {}",
                mb(f.used),
                mb(f.budget),
                f.budget_note(),
                if f.used > f.budget { "over by" } else { "room" },
                mb(f.used.abs_diff(f.budget)),
                mb(f.target()),
                mb(reserve)
            )
        },
    );
    let most_freed = {
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *last = (*last).max(p.freeable * crate::texheap::block());
        *last
    };
    let c: [u64; 8] = std::array::from_fn(|i| COUNTS[i].load(std::sync::atomic::Ordering::Relaxed));
    let compacted = if mode() == Mode::On {
        format!(
            "; compaction since the start: {} passes, {} textures moved ({} MB copied), {} kept textures dropped ({} MB), {} \
             left in place, heaps emptied {}, given up {}, placements that skipped a draining heap {}; texture detail {} \
             levels down, its drop waited for compaction {} times (LNX_VRAM_ORDER {}); calm (LNX_VRAM_CALM {}) passes sat out {}",
            c[0],
            c[1],
            mb(c[2]),
            c[3],
            mb(c[4]),
            c[5],
            c[6],
            c[7],
            crate::texheap::draining_skips(),
            crate::cardmem::auto_texture_drop(),
            WAITED.load(std::sync::atomic::Ordering::Relaxed),
            if order_on() { "on" } else { "off" },
            if calm_on() { "on" } else { "off" },
            CALM_IDLE.load(std::sync::atomic::Ordering::Relaxed)
        ) + &if gentle::on() { gentle::words() } else { String::new() } + &fit::words() + &speed::words()
    } else {
        String::new()
    };
    tracing::info!(
        "lnx-vram (LNX_VRAM={}){}: card {figures}; streamed texture heaps {} x {} MB = {} MB, textures {} MB, holes {} MB \
         ({}%); heaps by fill <25% {}, 25-50% {}, 50-75% {}, >=75% {}; compaction would empty {} heaps ({} MB given back) by \
         copying {} MB; heaps under half full that hold a texture compaction may not move {} ({} MB in them); most it would \
         have given back so far {} MB{compacted}",
        if mode() == Mode::On { "1" } else { "report" },
        if exit { " at exit" } else { "" },
        p.blocks,
        mb(crate::texheap::block()),
        mb(p.heaps),
        mb(p.taken),
        mb(p.free),
        if p.heaps > 0 { p.free * 100 / p.heaps } else { 0 },
        p.by_fill[0],
        p.by_fill[1],
        p.by_fill[2],
        p.by_fill[3],
        p.freeable,
        mb(p.freeable * crate::texheap::block()),
        mb(p.moved),
        held.len(),
        mb(held.iter().sum()),
        mb(most_freed),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn half_empty_heaps_are_freed_emptiest_first_keeping_the_reserve() {
        // 4 heaps of 64 MB: 60, 40, 10, 5 MB taken. Free 141 MB.
        let fills = [60 * MB, 40 * MB, 10 * MB, 5 * MB];
        let p = plan(&fills, 64 * MB, 0);
        assert_eq!((p.heaps, p.taken, p.free), (256 * MB, 115 * MB, 141 * MB));
        assert_eq!(p.by_fill, [2, 0, 1, 1]);
        // 141 / 64 = 2 heaps; the 5 and 10 MB ones.
        assert_eq!((p.freeable, p.moved), (2, 15 * MB));
        // A 20 MB reserve: 121 / 64 = 1 heap.
        assert_eq!(plan(&fills, 64 * MB, 20 * MB).freeable, 1);
    }

    #[test]
    fn victims_are_the_emptiest_sparse_heaps_by_id() {
        let fills = [(1, 60 * MB), (2, 40 * MB), (3, 10 * MB), (4, 5 * MB), (5, 0)];
        let all: std::collections::HashMap<usize, u64> = fills.iter().copied().collect();
        // Free 64*5-115 = 205 MB: 3 heaps' worth; sparse and not empty: 4, 3.
        assert_eq!(victims(&fills, 64 * MB, 0, &all), vec![4, 3]);
        assert_eq!(victims(&fills, 64 * MB, 200 * MB, &all), Vec::<usize>::new());
        // Heap 4 holds 1 MB compaction may not move: only 3.
        let mut some = all.clone();
        some.insert(4, 4 * MB);
        assert_eq!(victims(&fills, 64 * MB, 0, &some), vec![3]);
    }

    #[test]
    fn a_sparse_heap_is_held_by_what_may_not_move() {
        let movable = [(1, 10 * MB), (2, 4 * MB)].into_iter().collect();
        let fills = [(1, 10 * MB), (2, 6 * MB), (3, 2 * MB), (4, 50 * MB), (5, 0)];
        assert_eq!(held_by_others(&fills, 64 * MB, &movable), [6 * MB, 2 * MB]);
    }

    #[test]
    fn full_or_half_full_heaps_are_never_moved() {
        let p = plan(&[64 * MB, 40 * MB, 33 * MB], 64 * MB, 0);
        assert_eq!((p.freeable, p.moved), (0, 0));
        assert_eq!(plan(&[], 64 * MB, 0), Plan::default());
        assert_eq!(plan(&[MB], 0, 0).freeable, 0);
    }

    #[test]
    fn the_governor_waits_only_while_compaction_covers_the_excess_and_not_forever() {
        use std::time::Duration as D;
        let hold = D::from_secs(2);
        assert!(wait_for_compaction(100 * MB, 128 * MB, D::from_secs(3), hold));
        assert!(!wait_for_compaction(200 * MB, 128 * MB, D::from_secs(3), hold), "not enough freed");
        assert!(!wait_for_compaction(100 * MB, 128 * MB, hold + ORDER_GRACE, hold), "waited long enough");
        assert!(!wait_for_compaction(MB, 0, D::from_secs(3), hold), "nothing being emptied");
    }

    #[test]
    fn calm_compaction_starts_near_the_budget_and_stops_with_room() {
        let budget = 6700 * MB;
        assert!(!pressed_after(false, 6500 * MB, budget), "200 MB room: calm");
        assert!(pressed_after(false, 6680 * MB, budget), "20 MB room: pressed");
        assert!(pressed_after(false, 6800 * MB, budget), "over: pressed");
        assert!(pressed_after(true, 6600 * MB, budget), "100 MB room: keeps going");
        assert!(!pressed_after(true, 6400 * MB, budget), "300 MB room: stops");
    }
}
