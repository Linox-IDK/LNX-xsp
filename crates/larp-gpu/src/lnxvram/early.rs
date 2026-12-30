// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_EARLY_ROOM=1` (or `LARP_EARLY_ROOM=1`; off unless set): room is made on
//! the card before Windows makes it.
//!
//! Past the budget Windows moves whole heaps to the PC's memory when it likes,
//! whatever lies in them, and a frame that needs one waits. Here far streamed
//! textures are put in the PC's memory by us, in small steps, from
//! [`BEFORE`] MB under the budget on (another number from 64 to 2048 in the
//! switch names another start). The card reads them there over the bus: slower,
//! so only what the title itself takes to be far goes, the textures for which
//! it asks two or more levels less than there are (`crate::mips::Places`).
//!
//! - **New ones** that are far when they are made are made there at once: no
//!   copy, and the card's use does not rise for them first.
//! - **Those on the card** follow, [`STEP_BYTES`] a frame at most and
//!   `gentle::Tokens` over time, those in the heaps with the least else in
//!   them first, so that heaps empty (`LNX_VRAM_GENTLE` gives them back).
//! - **Back**: one whose every level is asked for again goes back to the card.
//!   (Most never need it: a level change makes a new texture, on the card.)
//!
//! It moves by the order every level change goes by (`crate::mips::relocate`),
//! never a texture a change is open on. It stops at [`MOST_MB`] MB
//! (`LNX_EARLY_ROOM_MAX_MB`), and while the PC is short: under [`RAM_LEAST`] of
//! free memory, or under [`SHARED_LEAST`] left of what Windows lets the card
//! use of it.
//!
//! What it cannot do: bring a card far over its budget under it. In two runs
//! far textures were 74 to 143 MB. What it does not know: what was drawn.
//!
//! The idea of moving first, and of stopping while the PC is short, is from
//! reading WingVIn's; there it is the driver that places new memory.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::gentle::Tokens;

const BEFORE: u64 = 448;
const MOST_MB: u64 = 512;
const RAM_LEAST: u64 = 2 << 30;
const SHARED_LEAST: u64 = 1 << 30;
const STEP_BYTES: u64 = 8 << 20;
const STEP_TEXTURES: usize = 16;
/// Between two looks at all textures, at the memory, and between two steps.
const LOOK: Duration = Duration::from_secs(2);
const MEMORY: Duration = Duration::from_millis(250);
const TURN: Duration = Duration::from_millis(4);
const SAY: Duration = Duration::from_secs(30);
/// Under the budget: only while no frame was long for this time.
const CALM: Duration = Duration::from_secs(1);

/// The start, in bytes under the budget; `None`: off.
fn before() -> Option<u64> {
    static ASKED: OnceLock<Option<u64>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var("LNX_EARLY_ROOM").or_else(|_| std::env::var("LARP_EARLY_ROOM")).unwrap_or_default();
        let before = parse(&asked);
        if before.is_none() && !matches!(asked.trim(), "" | "0" | "off") {
            tracing::warn!("LNX_EARLY_ROOM: {asked:?} is not 0, 1 or a number of MB from 64 to 2048; off");
        }
        before
    })
}

fn parse(asked: &str) -> Option<u64> {
    match asked.trim() {
        "1" | "on" => Some(BEFORE << 20),
        n => n.parse().ok().filter(|mb| (64..=2048).contains(mb)).map(|mb: u64| mb << 20),
    }
}

/// The most in the PC's memory.
fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let asked = std::env::var("LNX_EARLY_ROOM_MAX_MB").or_else(|_| std::env::var("LARP_EARLY_ROOM_MAX_MB"));
        asked.ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|mb| (16..=4096).contains(mb)).unwrap_or(MOST_MB) << 20
    })
}

pub(crate) fn on() -> bool {
    before().is_some()
}

/// Far textures go to the PC's memory now ([`run`] says so).
static OPEN: AtomicBool = AtomicBool::new(false);
/// Textures in the PC's memory now, and their bytes.
static THERE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether a texture that is far is to be made in the PC's memory.
pub(crate) fn takes_new() -> bool {
    OPEN.load(Relaxed) && THERE[1].load(Relaxed) < most()
}

/// A texture was made in the PC's memory; as part of a move or not.
pub(crate) fn made(bytes: u64, moving: bool) {
    THERE[0].fetch_add(1, Relaxed);
    THERE[1].fetch_add(bytes, Relaxed);
    if !moving {
        count(NEW, 1);
        count(NEW_BYTES, bytes);
    }
}

/// One of them is let go.
pub(crate) fn gone(bytes: u64) {
    THERE[0].fetch_sub(1, Relaxed);
    THERE[1].fetch_sub(bytes, Relaxed);
}

/// Since the start: textures made there and their bytes; moved there; moved
/// back; moves with no room; changed on the way; looks that found the PC short.
static COUNTS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
const NEW: usize = 0;
const NEW_BYTES: usize = 1;
const OUT: usize = 2;
const OUT_BYTES: usize = 3;
const BACK: usize = 4;
const BACK_BYTES: usize = 5;
const REFUSED: usize = 6;
const CHANGED: usize = 7;
const PC_SHORT: usize = 8;
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

fn count(what: usize, n: u64) {
    COUNTS[what].fetch_add(n, Relaxed);
}

/// What `LNX_EARLY_ROOM` has done, for a line or a menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RoomSummary {
    /// Now in the PC's memory by our choice: textures and their bytes, which
    /// the card's use is less by.
    pub in_pc: u64,
    pub in_pc_bytes: u64,
    /// Since the start: bytes made there at once, moved there, and moved back.
    pub made_there_bytes: u64,
    pub moved_out_bytes: u64,
    pub moved_back_bytes: u64,
}

/// [`RoomSummary`] now; none with the switch off. Cheap: a few counters.
pub(crate) fn summary() -> Option<RoomSummary> {
    on().then(|| {
        let c = |i: usize| COUNTS[i].load(Relaxed);
        RoomSummary {
            in_pc: THERE[0].load(Relaxed),
            in_pc_bytes: THERE[1].load(Relaxed),
            made_there_bytes: c(NEW_BYTES),
            moved_out_bytes: c(OUT_BYTES),
            moved_back_bytes: c(BACK_BYTES),
        }
    })
}

/// For `LNX_VRAM_FULL`'s sample, with the comma before it; empty when off.
pub(crate) fn json() -> String {
    summary().map_or_else(String::new, |s| {
        format!(
            ",\"early_room\":{{\"in_pc\":{},\"in_pc_bytes\":{},\"made_there\":{},\"moved_out\":{},\"moved_back\":{}}}",
            s.in_pc, s.in_pc_bytes, s.made_there_bytes, s.moved_out_bytes, s.moved_back_bytes
        )
    })
}

fn line(exit: bool) {
    let Some(s) = summary() else { return };
    let c = |i: usize| COUNTS[i].load(Relaxed);
    tracing::info!(
        "early room (LNX_EARLY_ROOM){}: {} far textures, {} MB, in the PC's memory now (at most {} MB); since the start: made \
         there {} ({} MB), moved there {} ({} MB), moved back {} ({} MB), no room {}, changed on the way {}, looks with the PC \
         short of memory {}; longest step {:.1} ms on its own thread",
        if exit { " at exit" } else { "" },
        s.in_pc,
        s.in_pc_bytes >> 20,
        most() >> 20,
        c(NEW),
        s.made_there_bytes >> 20,
        c(OUT),
        s.moved_out_bytes >> 20,
        c(BACK),
        s.moved_back_bytes >> 20,
        c(REFUSED),
        c(CHANGED),
        c(PC_SHORT),
        LONGEST_US.load(Relaxed) as f64 / 1000.0
    );
}

/// Starts the thread at the first call with the switch on and a host device.
/// Cheap otherwise: called at every look at the budget.
pub(crate) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    let Some(before) = before() else { return };
    if STARTED.get().is_some() || crate::host::made().is_none() {
        return;
    }
    STARTED.get_or_init(|| {
        tracing::info!(
            "early room (LNX_EARLY_ROOM): from {} MB under the budget far textures go to the PC's memory, at most {} MB; a line \
             every 30 s and at exit",
            before >> 20,
            most() >> 20
        );
        crate::stall::on_exit(|| line(true));
        if let Err(e) = std::thread::Builder::new().name("lnx-early-room".into()).spawn(move || run(before)) {
            tracing::warn!(error = %e, "LNX_EARLY_ROOM: its thread was not started: nothing is moved");
        }
    });
}

/// Whether far textures go to the PC's memory: with the card's use past
/// `budget` less `before`, and enough left on the PC (`None`: not known,
/// which does not hold it back).
fn wanted(used: u64, budget: u64, before: u64, ram: Option<u64>, shared_left: Option<u64>) -> Wanted {
    if used <= budget.saturating_sub(before) {
        Wanted::No
    } else if ram.is_some_and(|b| b < RAM_LEAST) || shared_left.is_some_and(|b| b < SHARED_LEAST) {
        Wanted::PcShort
    } else {
        Wanted::Yes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    No,
    PcShort,
    Yes,
}

/// `far` in the order they are to go, the last first (as
/// `crate::mips::relocate` takes them): those in the heaps with the fewest
/// bytes that stay, and of one heap the largest.
fn ordered(far: Vec<crate::mips::Placed>, fills: &[(usize, u64, u32)]) -> Vec<u64> {
    let mut stay: std::collections::HashMap<usize, u64> = fills.iter().map(|&(id, taken, _)| (id, taken)).collect();
    for t in &far {
        if let Some(s) = stay.get_mut(&t.heap) {
            *s = s.saturating_sub(t.bytes);
        }
    }
    let mut far: Vec<_> =
        far.into_iter().map(|t| (stay.get(&t.heap).copied().unwrap_or(u64::MAX), t.heap, std::cmp::Reverse(t.bytes), t.handle)).collect();
    far.sort_unstable_by(|a, b| b.cmp(a));
    far.into_iter().map(|t| t.3).collect()
}

fn run(before: u64) {
    let started = Instant::now();
    let mut tokens = Tokens { left: 0, at: Duration::ZERO };
    let (mut out, mut back) = (Vec::<u64>::new(), Vec::<u64>::new());
    let (mut said, mut asked, mut looked) = (Instant::now(), None::<Instant>, None::<Instant>);
    let (mut frame, mut over) = (0, false);
    loop {
        std::thread::sleep(if out.is_empty() && back.is_empty() { MEMORY } else { TURN });
        if said.elapsed() >= SAY {
            said = Instant::now();
            line(false);
        }
        // A step a frame, and none while no frame begins.
        let now = crate::frame::current();
        if std::mem::replace(&mut frame, now) == now {
            continue;
        }
        if asked.is_none_or(|t| t.elapsed() >= MEMORY) {
            asked = Some(Instant::now());
            let Some(f) = crate::cardmem::figures() else { continue };
            // (Windows moves what is past its own budget, whatever `LNX_CARD_CAP_MB` makes of it.)
            let budget = f.budget.min(f.system);
            let shared = crate::host::host().and_then(|h| h.video_memory_groups()).map(|g| g[1][0].saturating_sub(g[1][1]));
            let want = wanted(f.used, budget, before, crate::host::available_physical_ram(), shared);
            if want == Wanted::PcShort {
                count(PC_SHORT, 1);
            }
            over = f.used > budget;
            OPEN.store(want == Wanted::Yes, Relaxed);
        }
        let open = takes_new();
        if !open {
            out.clear();
        }
        if out.is_empty() && back.is_empty() && looked.is_none_or(|t| t.elapsed() >= LOOK) && (open || THERE[0].load(Relaxed) > 0) {
            looked = Some(Instant::now());
            let Some(places) = crate::mips::places() else { continue };
            back = places.back;
            if open {
                out = ordered(places.far, &crate::texheap::pool_fills().unwrap_or_default());
            }
        }
        if !over && !crate::stutters::calm(CALM) {
            continue;
        }
        // What is near again goes first.
        let to_card = !back.is_empty();
        let queue = if to_card { &mut back } else { &mut out };
        let left = tokens.refill(started.elapsed()).min(STEP_BYTES);
        if queue.is_empty() || left == 0 {
            continue;
        }
        let from = queue.len().saturating_sub(STEP_TEXTURES);
        let at = Instant::now();
        let step = crate::mips::replace(&queue[from..], left, to_card);
        LONGEST_US.fetch_max(at.elapsed().as_micros() as u64, Relaxed);
        queue.truncate(queue.len() - step.looked);
        tokens.spend(step.bytes);
        let (moved, bytes) = if to_card { (BACK, BACK_BYTES) } else { (OUT, OUT_BYTES) };
        count(moved, step.moved);
        count(bytes, step.bytes);
        count(REFUSED, step.refused);
        count(CHANGED, step.changed);
        // (Refused by the PC once, the rest would be too: looked at again later.)
        if !to_card && step.refused > 0 {
            out.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mips::Placed;

    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;

    #[test]
    fn the_switch_is_on_off_or_a_number_of_mb() {
        assert_eq!(parse("1"), Some(448 * MB));
        assert_eq!(parse(" 700 "), Some(700 * MB));
        for off in ["", "0", "off", "2", "63", "2049", "x"] {
            assert_eq!(parse(off), None, "{off}");
        }
    }

    #[test]
    fn it_begins_before_the_budget_and_not_on_a_pc_short_of_memory() {
        let ask = |used, ram, shared| wanted(used * MB, 6600 * MB, 448 * MB, ram, shared);
        assert_eq!(ask(6152, None, None), Wanted::No);
        assert_eq!(ask(6153, None, None), Wanted::Yes);
        assert_eq!(ask(7200, Some(8 * GB), Some(14 * GB)), Wanted::Yes);
        assert_eq!(ask(7200, Some(GB), Some(14 * GB)), Wanted::PcShort);
        assert_eq!(ask(7200, Some(8 * GB), Some(GB / 2)), Wanted::PcShort);
        assert_eq!(ask(100, Some(0), Some(0)), Wanted::No);
    }

    #[test]
    fn the_heaps_nearest_to_empty_go_first() {
        let t = |handle, heap, mb| Placed { handle, heap, bytes: mb * MB };
        // Heap 1 keeps 20 MB, heap 2 keeps 1 MB; 5 is in a heap of its own.
        let far = vec![t(1, 1, 4), t(2, 2, 2), t(3, 2, 5), t(4, 1, 6), t(5, 9, 40)];
        let mut order = ordered(far, &[(1, 30 * MB, 0), (2, 8 * MB, 0)]);
        order.reverse();
        assert_eq!(order, [3, 2, 4, 1, 5]);
    }
}
