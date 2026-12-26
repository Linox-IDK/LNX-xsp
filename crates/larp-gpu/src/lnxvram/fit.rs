// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM_FIT` (on by itself on a card with less than [`SMALL`] of its own
//! memory; `0` off, `1` on whatever the card): closer to the system's budget,
//! idle space first and texture detail last.
//!
//! What a run on an 8 GB card at 1440p had, 7,032 MB in use of a budget of
//! 6,634: 322 MB of holes in the streamed textures' heaps and 295 MB of idle
//! space in the 128 MB heaps of placed buffers. (About 2,250 MB were in no pool
//! of the layer's: the driver, DLSS and, some 600 to 800 MB of it going by 34
//! earlier runs with and without, frame generation. Nothing here reaches
//! those.) So:
//!
//! 1. With `LNX_VRAM=1`, compaction in small steps ([`super::gentle`]) unless
//!    `LNX_VRAM_GENTLE=0`: it begins at the layer's target, not at the budget.
//! 2. The card's heaps of placed buffers are [`BUFFER_HEAP`] long, not 128 MB
//!    (`crate::heaps`): one that empties goes back sooner, and the newest has
//!    less room nobody took.
//! 3. Only when the use stays past the budget for [`OVER`] all the same: the
//!    distance at which streamed textures step down a level shrinks to 82 %,
//!    then 67 % of the title's ([`REACH`]). The nearest keep every level, and
//!    no texture is ever more than one level (half the resolution) under the
//!    title's choice. It comes back a step at a time once the use has been at
//!    the target for [`UNDER`]. Not with `LARP_DYNAMIC_VRAM=1`, which takes
//!    whole levels off near ones too.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Cards with less than this of their own memory.
const SMALL: u64 = 10 << 30;
pub(crate) const BUFFER_HEAP: u64 = 64 << 20;
/// By step, what the title's squared distances are multiplied with: its
/// levels change at 100, 82 and 67 % of its distances.
const REACH: [f32; 3] = [1.0, 1.5, 2.25];
/// Past the budget for this long: a step down (compaction has had its time).
const OVER: Duration = Duration::from_secs(20);
/// At or under the target for this long: a step back.
const UNDER: Duration = Duration::from_secs(30);

/// What the switch says, with the card's own memory (0: not known).
fn wanted(asked: Option<&str>, card: u64) -> bool {
    match asked.map(str::trim) {
        Some("0" | "off") => false,
        Some("1" | "on") => true,
        _ => card != 0 && card < SMALL,
    }
}

/// Never makes the host device: `false` until there is one.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let Some(host) = crate::host::made() else { return false };
    *ON.get_or_init(|| {
        let card = host.adapter_memory();
        let on = wanted(std::env::var("LNX_VRAM_FIT").ok().as_deref(), card);
        tracing::info!(on, card_mb = card >> 20, "card memory: fit to the budget (LNX_VRAM_FIT)");
        on
    })
}

/// The step in force, and how often one was taken.
static STEP: AtomicU32 = AtomicU32::new(0);
static STEPS: AtomicU64 = AtomicU64::new(0);

/// What the title's squared distance is multiplied with where it chooses a
/// streamed texture's level (`apps/larp` `hooks.rs` `stream_band`).
pub(crate) fn reach() -> f32 {
    REACH[(STEP.load(Relaxed) as usize).min(REACH.len() - 1)]
}

/// Since when the use is past the budget, and at or under the target.
#[derive(Default)]
struct Watch {
    step: u32,
    over: Option<Instant>,
    under: Option<Instant>,
}

impl Watch {
    const fn new() -> Self {
        Self { step: 0, over: None, under: None }
    }

    /// The step after a look at `now`.
    fn look(&mut self, used: u64, target: u64, budget: u64, now: Instant) -> u32 {
        self.over = (used > budget).then(|| self.over.unwrap_or(now));
        self.under = (used <= target).then(|| self.under.unwrap_or(now));
        let held = |since: Option<Instant>, long| since.is_some_and(|at| now.duration_since(at) >= long);
        let next = if held(self.over, OVER) {
            (self.step + 1).min(REACH.len() as u32 - 1)
        } else if held(self.under, UNDER) {
            self.step.saturating_sub(1)
        } else {
            return self.step;
        };
        (self.over, self.under) = (None, None);
        self.step = next;
        next
    }
}

/// The card's memory was looked at (`crate::cardmem`, once a frame).
pub(crate) fn looked(f: &crate::cardmem::Figures) {
    static WATCH: Mutex<Watch> = Mutex::new(Watch::new());
    if f.budget == 0 || !on() || crate::cardmem::dynamic_vram_enabled() {
        return;
    }
    let step = WATCH.lock().unwrap_or_else(|e| e.into_inner()).look(f.used, f.target(), f.budget, Instant::now());
    let before = STEP.swap(step, Relaxed);
    if before != step {
        STEPS.fetch_add(1, Relaxed);
        tracing::info!(
            used_mb = f.used >> 20,
            target_mb = f.target() >> 20,
            budget_mb = f.budget >> 20,
            "card memory (LNX_VRAM_FIT): streamed textures step down a level at {} % of the title's distances (was {} %)",
            percent(step),
            percent(before)
        );
    }
}

/// `step`'s distances, in percent of the title's.
fn percent(step: u32) -> u32 {
    (100.0 / REACH[(step as usize).min(REACH.len() - 1)].sqrt()).round() as u32
}

/// For the end of the `lnx-vram` line.
pub(crate) fn words() -> String {
    if !on() {
        return String::new();
    }
    format!(
        "; fit (LNX_VRAM_FIT on): textures step down at {} % of the title's distances, changed {} times",
        percent(STEP.load(Relaxed)),
        STEPS.load(Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn small_cards_have_it_by_themselves() {
        assert!(wanted(None, 7890 * MB));
        assert!(wanted(Some(""), 7890 * MB));
        assert!(!wanted(None, 12 << 30) && !wanted(None, 0));
        assert!(!wanted(Some(" 0 "), 7890 * MB));
        assert!(wanted(Some("1"), 24 << 30));
    }

    #[test]
    fn detail_goes_only_after_long_past_the_budget_and_comes_back() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut w = Watch::new();
        let (target, budget) = (6300 * MB, 6600 * MB);
        assert_eq!(w.look(7000 * MB, target, budget, at(0)), 0);
        assert_eq!(w.look(7000 * MB, target, budget, at(19)), 0);
        // A moment back under the budget begins the wait again.
        assert_eq!(w.look(6500 * MB, target, budget, at(20)), 0);
        assert_eq!(w.look(7000 * MB, target, budget, at(21)), 0);
        assert_eq!(w.look(7000 * MB, target, budget, at(41)), 1);
        assert_eq!(w.look(7000 * MB, target, budget, at(42)), 1);
        assert_eq!(w.look(7000 * MB, target, budget, at(62)), 2);
        assert_eq!(w.look(7000 * MB, target, budget, at(63)), 2);
        assert_eq!(w.look(7000 * MB, target, budget, at(200)), 2, "never further");
        // Between the target and the budget it stays.
        assert_eq!(w.look(6500 * MB, target, budget, at(300)), 2);
        assert_eq!(w.look(6500 * MB, target, budget, at(900)), 2);
        assert_eq!(w.look(6200 * MB, target, budget, at(901)), 2);
        assert_eq!(w.look(6200 * MB, target, budget, at(931)), 1);
        assert_eq!(w.look(6200 * MB, target, budget, at(932)), 1);
        assert_eq!(w.look(6200 * MB, target, budget, at(962)), 0);
    }

    /// The title's thresholds are four times apart in squared distance: at any
    /// step a texture is at most one band under the title's.
    #[test]
    fn no_texture_loses_more_than_a_level() {
        let band = |d2: f32| 3 - [4.0f32, 16.0, 64.0].iter().position(|&t| t > d2).unwrap_or(3);
        for r in REACH {
            for i in 0..2000 {
                let d2 = i as f32 * 0.05;
                let (own, now) = (band(d2), band(d2 * r));
                assert!(now <= own && own - now <= 1, "{d2} {r}");
            }
            assert_eq!(band(1.0 * r), 3, "the nearest keep every level");
        }
        assert_eq!([0, 1, 2].map(percent), [100, 82, 67]);
    }
}
