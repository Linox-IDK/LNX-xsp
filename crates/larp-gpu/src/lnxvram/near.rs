// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_NEAR_KEEP=1` (off): a full card keeps the streamed textures that are
//! near, and Windows is told which heaps of them to take first.
//!
//! Past its budget Windows moves heaps to the PC's memory by itself. Buffers,
//! geometry and targets are ranked above the streamed textures
//! (`crate::residency`), so what is past the budget comes out of those, and
//! all their heaps have the same rank: one full of what is around the camera
//! goes as easily as one full of what was left behind.
//!
//! Here, every [`EVERY`] while the use is past the layer's target:
//!
//! - each heap's bytes are sorted by how far the title takes them to be: it
//!   asks for a texture's levels by distance, so all levels asked for is near,
//!   two or more left out is far (`crate::mips::reach_by_heap`). A kept
//!   texture, which nothing shows, is far. What is not known counts as near;
//! - the heaps worth least by that, as many as cover what is past the budget
//!   and [`SPARE`], are ranked under all else on the card ([`pick`]). The
//!   others stay at the usual rank: nothing is ranked up.
//!
//! With the use at the target for [`CALM`] every heap has the usual rank again.
//!
//! Only the rank changes: no texture is moved, freed or made coarser here, so
//! nothing the card may be using is touched. What it cannot do: rank a texture
//! alone (the rank is a heap's, and a heap holds near and far ones), or know
//! what was drawn (shaders reach textures through tables the layer does not
//! follow). The line says how much nearer the kept heaps are than the ranked
//! down ones; if the two figures are close, the ranking does nothing useful.
//!
//! The nearest textures keep their levels by `LNX_VRAM_FIT` ([`super::fit`]).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);
const SAY: Duration = Duration::from_secs(30);
/// At or under the target for this long: every heap at the usual rank again.
const CALM: Duration = Duration::from_secs(10);
/// Ranked down beyond what is past the budget.
const SPARE: u64 = 128 << 20;
/// A heap ranked down stays so until it is worth this much more, of 1000:
/// heaps of about the same worth do not change places at every look.
const STAY: u64 = 80;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("LNX_NEAR_KEEP").ok().as_deref()))
}

fn wanted(asked: Option<&str>) -> bool {
    asked.map(str::trim) == Some("1")
}

/// A heap's bytes by how far their textures are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bytes {
    pub near: u64,
    pub middle: u64,
    pub far: u64,
}

#[derive(Clone, Copy, Debug)]
struct Heap {
    id: usize,
    taken: u64,
    of: Bytes,
}

impl Heap {
    /// What the card loses with it, in bytes: all of what is near or not
    /// known, half of what is between.
    fn worth(&self) -> u64 {
        self.taken.saturating_sub(self.of.far).saturating_sub(self.of.middle / 2)
    }

    /// That in a thousandth of a heap: a half-empty one is worth less.
    fn rank(&self, block: u64) -> u64 {
        self.worth() * 1000 / block.max(1)
    }
}

/// The heaps to rank down: those worth least until `excess` bytes of heaps are
/// covered, at most half of them, and none that is worth the mean or more.
/// `down`: those ranked down now ([`STAY`]).
fn pick(heaps: &[Heap], block: u64, excess: u64, down: &HashSet<usize>) -> HashSet<usize> {
    let mean = heaps.iter().map(|h| h.rank(block)).sum::<u64>() / heaps.len().max(1) as u64;
    let mut order: Vec<(u64, usize)> = heaps
        .iter()
        .map(|h| (h.rank(block).saturating_sub(if down.contains(&h.id) { STAY } else { 0 }), h.id))
        .filter(|&(rank, _)| rank < mean)
        .collect();
    order.sort_unstable();
    let most = (excess.div_ceil(block.max(1)) as usize).min(heaps.len() / 2);
    order.into_iter().take(most).map(|(_, id)| id).collect()
}

/// Of the bytes taken in `heaps`, those near or not known, in percent.
fn near_percent<'a>(heaps: impl Iterator<Item = &'a Heap>) -> u64 {
    let (near, all) = heaps.fold((0, 0), |(near, all), h| {
        (near + h.taken.saturating_sub(h.of.far + h.of.middle), all + h.taken)
    });
    near * 100 / all.max(1)
}

/// Looks with the card past its target; heaps ranked down, and back up; ranks
/// the runtime refused (must be zero); the longest look in microseconds.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const LOOKS: usize = 0;
const DOWN: usize = 1;
const UP: usize = 2;
const FAILED: usize = 3;
const LONGEST_US: usize = 4;

/// At the last look: heaps in all and ranked down; the bytes taken in those
/// down, and by distance in all; what is near in those down, and in the rest,
/// percent.
static NOW: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

fn values(of: &[AtomicU64]) -> Vec<u64> {
    of.iter().map(|v| v.load(Relaxed)).collect()
}

/// For `LNX_VRAM_FULL`'s sample, with the comma before it; empty when off.
pub(crate) fn json() -> String {
    if !on() {
        return String::new();
    }
    json_of(&values(&COUNTS), &values(&NOW))
}

fn json_of(c: &[u64], n: &[u64]) -> String {
    format!(
        ",\"near_keep\":{{\"heaps\":{},\"down\":{},\"down_bytes\":{},\"near\":{},\"middle\":{},\"far\":{},\
         \"near_pct_down\":{},\"near_pct_rest\":{},\"looks\":{},\"ranked_down\":{},\"ranked_back\":{},\"refused\":{}}}",
        n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], c[LOOKS], c[DOWN], c[UP], c[FAILED]
    )
}

fn line(exit: bool) {
    let (c, n) = (values(&COUNTS), values(&NOW));
    let mb = |b: u64| b >> 20;
    tracing::info!(
        "near keep (LNX_NEAR_KEEP=1){}: {} of {} streamed texture heaps ranked down now, {} MB in them; textures, MB: near {}, \
         between {}, far {}; near or not known: {} % of the heaps ranked down, {} % of the others; since the start: looks at a \
         full card {}, heaps ranked down {}, back {}, longest look {:.1} ms on its own thread; MUST BE ZERO: ranks refused {}",
        if exit { " at exit" } else { "" },
        n[1],
        n[0],
        mb(n[2]),
        mb(n[3]),
        mb(n[4]),
        mb(n[5]),
        n[6],
        n[7],
        c[LOOKS],
        c[DOWN],
        c[UP],
        c[LONGEST_US] as f64 / 1000.0,
        c[FAILED]
    );
}

/// Starts the thread at the first call with the switch on and a host device.
/// Cheap otherwise: called at every look at the budget.
pub(crate) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if !on() || STARTED.get().is_some() || crate::host::made().is_none() {
        return;
    }
    STARTED.get_or_init(|| {
        tracing::info!(
            "near keep (LNX_NEAR_KEEP=1): on a full card the streamed texture heaps with the least near in them are \
             the first Windows is to take; a line every 30 s and at exit"
        );
        crate::stall::on_exit(|| line(true));
        if let Err(e) = std::thread::Builder::new().name("lnx-near-keep".into()).spawn(run) {
            tracing::warn!(error = %e, "LNX_NEAR_KEEP: its thread was not started: no heap is ranked");
        }
    });
}

fn run() {
    let mut down = HashSet::new();
    let (mut said, mut full, mut frame) = (Instant::now(), None::<Instant>, 0);
    loop {
        std::thread::sleep(EVERY);
        if said.elapsed() >= SAY {
            said = Instant::now();
            line(false);
        }
        // Nothing to do while no frame begins.
        let now = crate::frame::current();
        if std::mem::replace(&mut frame, now) == now {
            continue;
        }
        let Some(f) = crate::cardmem::figures() else { continue };
        if f.used > f.target() {
            full = Some(Instant::now());
        }
        if full.is_some_and(|at| at.elapsed() < CALM) {
            let at = Instant::now();
            // (The system takes what is past its own budget, whatever `LNX_CARD_CAP_MB` makes of it.)
            look(&mut down, f.used.saturating_sub(f.budget.min(f.system)) + SPARE);
            COUNTS[LONGEST_US].fetch_max(at.elapsed().as_micros() as u64, Relaxed);
        } else if !down.is_empty() {
            apply(&mut down, HashSet::new());
            NOW[1].store(0, Relaxed);
            NOW[2].store(0, Relaxed);
        }
    }
}

/// Looks at the heaps and ranks them.
fn look(down: &mut HashSet<usize>, excess: u64) {
    let (Some(fills), Some(mut by)) = (crate::texheap::pool_fills(), crate::mips::reach_by_heap()) else { return };
    let heaps = known(fills, &mut by);
    let next = pick(&heaps, crate::texheap::block(), excess, down);
    apply(down, next);
    let is_down = |h: &&Heap| down.contains(&h.id);
    let sum = |f: fn(&Heap) -> u64| heaps.iter().map(f).sum::<u64>();
    let now = [
        heaps.len() as u64,
        down.len() as u64,
        heaps.iter().filter(is_down).map(|h| h.taken).sum(),
        sum(|h| h.of.near),
        sum(|h| h.of.middle),
        sum(|h| h.of.far),
        near_percent(heaps.iter().filter(is_down)),
        near_percent(heaps.iter().filter(|h| !is_down(h))),
    ];
    for (to, value) in NOW.iter().zip(now) {
        to.store(value, Relaxed);
    }
    COUNTS[LOOKS].fetch_add(1, Relaxed);
}

/// The heaps with something in them. (An empty one goes back to the system by
/// itself or takes the next texture: it is not ranked.)
fn known(fills: Vec<(usize, u64, u32)>, by: &mut HashMap<usize, Bytes>) -> Vec<Heap> {
    let heap = |(id, taken, _)| Heap { id, taken, of: by.remove(&id).unwrap_or_default() };
    fills.into_iter().filter(|f| f.1 > 0).map(heap).collect()
}

/// Ranks the heaps of `next` down and those of `down` not in it back. Every
/// one of `next` is ranked each time: a heap may have gone and another have
/// come at its address.
fn apply(down: &mut HashSet<usize>, next: HashSet<usize>) {
    let Some(host) = crate::host::made() else { return };
    let rank = |id: usize, far: bool| {
        // (None: it has gone back to the system, and its rank with it.)
        if let Some(heap) = crate::texheap::heap_named(id)
            && !crate::residency::rank_far(&host.device, &heap, far)
        {
            COUNTS[FAILED].fetch_add(1, Relaxed);
        }
    };
    for &id in down.difference(&next) {
        rank(id, false);
        COUNTS[UP].fetch_add(1, Relaxed);
    }
    for &id in &next {
        rank(id, true);
    }
    COUNTS[DOWN].fetch_add(next.difference(down).count() as u64, Relaxed);
    *down = next;
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const BLOCK: u64 = 32 * MB;

    /// Heaps of (near, middle, far, not known) MB, numbered from 1.
    fn heaps(of: &[[u64; 4]]) -> Vec<Heap> {
        of.iter()
            .enumerate()
            .map(|(i, &[near, middle, far, other])| Heap {
                id: i + 1,
                taken: (near + middle + far + other) * MB,
                of: Bytes { near: near * MB, middle: middle * MB, far: far * MB },
            })
            .collect()
    }

    fn picked(h: &[Heap], excess: u64, down: &[usize]) -> Vec<usize> {
        let mut ids: Vec<usize> = pick(h, BLOCK, excess, &down.iter().copied().collect()).into_iter().collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn off_unless_it_is_1() {
        assert!(wanted(Some(" 1 ")));
        assert!(![None, Some(""), Some("0"), Some("on")].into_iter().any(wanted));
    }

    #[test]
    fn the_heaps_with_the_most_that_is_far_go_first_and_no_more_than_needed() {
        let h = heaps(&[[30, 0, 0, 0], [2, 0, 28, 0], [10, 0, 20, 0], [0, 30, 0, 0], [28, 0, 2, 0], [30, 0, 0, 0]]);
        assert_eq!(picked(&h, 32 * MB, &[]), [2]);
        assert_eq!(picked(&h, 33 * MB, &[]), [2, 3], "a part of a heap is a heap");
        assert_eq!(picked(&h, 90 * MB, &[]), [2, 3, 4]);
        assert_eq!(picked(&h, 900 * MB, &[]), [2, 3, 4], "never more than half");
        assert_eq!(picked(&h, 0, &[]), [0usize; 0]);
    }

    #[test]
    fn heaps_that_are_all_alike_are_not_ranked() {
        let h = heaps(&[[20, 0, 10, 0]; 8]);
        assert!(picked(&h, 900 * MB, &[]).is_empty());
        assert!(picked(&[], 900 * MB, &[]).is_empty());
    }

    #[test]
    fn what_is_not_known_counts_as_near() {
        let h = heaps(&[[0, 0, 0, 30], [30, 0, 0, 0], [10, 0, 20, 0], [30, 0, 0, 0]]);
        assert_eq!(picked(&h, 900 * MB, &[]), [3]);
        assert_eq!(near_percent(h.iter().take(1)), 100);
        assert_eq!(near_percent(h.iter().skip(2).take(1)), 33);
        assert_eq!(near_percent([].iter()), 0);
    }

    #[test]
    fn heaps_of_about_the_same_worth_do_not_change_places() {
        // 1 is worth a little more than 2: whichever is down stays down.
        let h = heaps(&[[11, 0, 20, 0], [10, 0, 20, 0], [30, 0, 0, 0], [30, 0, 0, 0]]);
        assert_eq!(picked(&h, 32 * MB, &[]), [2]);
        assert_eq!(picked(&h, 32 * MB, &[1]), [1]);
        // The camera came to 1: it is let up.
        let h = heaps(&[[28, 0, 3, 0], [10, 0, 20, 0], [30, 0, 0, 0], [30, 0, 0, 0]]);
        assert_eq!(picked(&h, 32 * MB, &[1]), [2]);
    }

    /// It goes between two fields of a line of `vram.jsonl`.
    #[test]
    fn the_sample_has_its_figures_in_place() {
        let text = json_of(&[10, 11, 12, 13, 14], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(text.starts_with(",\"near_keep\":{\"heaps\":1,\"down\":2,\"down_bytes\":3,\"near\":4,"), "{text}");
        assert!(text.ends_with("\"looks\":10,\"ranked_down\":11,\"ranked_back\":12,\"refused\":13}"), "{text}");
    }

    #[test]
    fn a_heap_none_of_ours_lies_in_is_near_and_an_empty_one_is_left_out() {
        let mut by = HashMap::from([(7, Bytes { far: 5 * MB, ..Default::default() })]);
        let h = known(vec![(7, 6 * MB, 0), (8, 9 * MB, 2), (9, 0, 0)], &mut by);
        assert_eq!(h.iter().map(|h| (h.id, h.worth() / MB)).collect::<Vec<_>>(), [(7, 1), (8, 9)]);
    }
}
