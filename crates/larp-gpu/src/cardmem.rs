//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`larp run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target. `LNX_CARD_TARGET_PCT` names
//! the target as a share of the budget instead ([`target_pct`]).
//! `LNX_CARD_CAP_MB` names a use the target is not to fall under, whatever
//! the system's budget ([`Cap`]).
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), which the
//!   title then streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// `LARP_CARD_FRAME_MS=report`: the card's time per game frame.
pub(crate) mod frametime;

/// `LARP_PLACE_LINE=report|<percent>`, `LARP_PLACE_MOVE=1`: the copies
/// [`may_place`] leaves in the PC's memory, the line itself, and moves.
pub(crate) mod placeline;

/// `LARP_CARD_DEMOTE=1`: cold copies of title memory let go from the card
/// while its use is over the target, to be made again in the PC's memory.
pub(crate) mod demote;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The card's room under its target at the last look; `u64::MAX` where the
/// system reports no figures (MiniXS 2.2, for `crate::pager`'s loan).
static ROOM: AtomicU64 = AtomicU64::new(u64::MAX);

/// At the last look: a budget under 9 GiB with the use past its target
/// (`crate::heaps`' tight release, read without a look on every free).
static SMALL_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn small_over_target() -> bool {
    SMALL_OVER.load(Relaxed)
}

/// [`ROOM`] without a look: safe under the title's pager lock.
pub(crate) fn room() -> u64 {
    ROOM.load(Relaxed)
}

/// The launch names a budget of the card's memory (`larp run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget the layer works by: the system's, lifted where
    /// `LNX_CARD_CAP_MB` asks for more ([`working`]), or the launch's where
    /// that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
    /// The least target, with `LNX_CARD_CAP_MB` in effect; else 0.
    least_target: u64,
}

impl Figures {
    /// What the layer aims to stay under: the budget less a sixteenth of
    /// it, at least [`MARGIN_LEAST`]; with `LNX_CARD_TARGET_PCT`, that share
    /// of the budget. Not under `LNX_CARD_CAP_MB` where that is in effect.
    pub(crate) fn target(&self) -> u64 {
        target_for(self.budget, target_pct()).max(self.least_target)
    }

    /// Where the budget comes from, when it is not the system's own.
    pub(crate) fn budget_note(&self) -> String {
        match self.budget.cmp(&self.system) {
            std::cmp::Ordering::Less => " (--card-budget)".to_owned(),
            std::cmp::Ordering::Equal => String::new(),
            std::cmp::Ordering::Greater => format!(" (LNX_CARD_CAP_MB; the system's {})", self.system >> 20),
        }
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`].
    pub(crate) fn reserve(&self) -> u64 {
        match reserve_switch() {
            Some(ReserveSwitch::Bytes(b)) => b,
            _ => self.default_reserve(),
        }
    }

    /// Today's reserve (`LARP_CARD_RESERVE_MB` unset).
    fn default_reserve(&self) -> u64 {
        // Asked once: the card does not change in a session.
        static SMALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let small = crate::host::host().is_some_and(|h| *SMALL.get_or_init(|| small_card(h.adapter_memory())));
        reserve_for(self.budget, small)
    }
}

/// The target of `budget`: `pct` percent of it where a share is named (the
/// margin is then what is left, with no least), else the budget less a
/// sixteenth, at least [`MARGIN_LEAST`].
fn target_for(budget: u64, pct: Option<u8>) -> u64 {
    match pct {
        Some(pct) => (u128::from(budget) * u128::from(pct) / 100) as u64,
        None => budget.saturating_sub((budget / 16).max(MARGIN_LEAST)),
    }
}

/// The shares `LNX_CARD_TARGET_PCT` takes, in percent of the budget.
const TARGET_PCT: std::ops::RangeInclusive<u8> = 90..=98;

/// The share `v` names; `None`: not a whole number in [`TARGET_PCT`].
fn parse_target_pct(v: &str) -> Option<u8> {
    v.trim().parse().ok().filter(|pct| TARGET_PCT.contains(pct))
}

/// `LNX_CARD_TARGET_PCT=90..98`: the target as a share of the budget, read
/// once. Unset, empty or anything else: `None`, the usual margin.
fn target_pct() -> Option<u8> {
    static SET: std::sync::OnceLock<Option<u8>> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let v = std::env::var("LNX_CARD_TARGET_PCT").unwrap_or_default();
        let pct = parse_target_pct(&v);
        if let Some(pct) = pct {
            tracing::info!("card memory: the target is {pct} % of the budget (LNX_CARD_TARGET_PCT)");
        } else if !v.trim().is_empty() {
            tracing::warn!("LNX_CARD_TARGET_PCT: {v:?} is not a whole number from 90 to 98; the usual target holds");
        }
        pct
    })
}

/// `LNX_CARD_CAP_MB=<n>`: the use the layer may always aim for, in bytes.
///
/// The system's budget is advice, not a wall: a card with 7890 MB of its own
/// has a budget of 7123 MB at the start that falls by hundreds of MB while
/// the title runs, and the layer would follow it down. With the switch the
/// target stays at `use_to` (the budget is lifted to go with it, so every
/// line drawn from the budget moves too). It is a floor: a budget whose own
/// target is higher is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cap {
    use_to: u64,
    /// The card's own memory: the lifted budget is not past it.
    card: u64,
}

/// What `LNX_CARD_CAP_MB` leaves of the card's own memory to the system and
/// other programs. It is what the system itself holds back when nothing
/// presses it (7890 MB of memory, 7123 MB of budget), so the switch asks for
/// no more than the system gave at the start.
const CAP_LEAVES: u64 = 768 << 20;

/// The cap `mb` names on a card with `card` bytes of its own; `None` where
/// the card is too small for one, or its memory is not known.
fn cap_for(mb: u64, card: u64) -> Option<Cap> {
    let most = card.saturating_sub(CAP_LEAVES);
    let use_to = mb.saturating_mul(1 << 20).min(most);
    (use_to > 0).then_some(Cap { use_to, card })
}

/// The number of MB `v` names; `None`: not a whole number over 0.
fn parse_cap_mb(v: &str) -> Option<u64> {
    v.trim().parse().ok().filter(|&mb| mb > 0)
}

/// The budget whose target (at `pct`) is `target`, rounded down: its own
/// target is never past `target` ([`Figures::target`] makes up the rest).
fn budget_for(target: u64, pct: Option<u8>) -> u64 {
    let share = |parts: u128, whole: u128| (u128::from(target) * whole / parts) as u64;
    match pct {
        Some(pct) => share(pct.into(), 100),
        None => share(15, 16).max(target.saturating_add(MARGIN_LEAST)),
    }
}

/// The budget the layer works by and the least target that goes with it,
/// from the system's budget, the launch's (`asked`, 0: none) and the cap.
/// The launch's budget is an upper bound of everything: where it is under
/// the lifted budget, the cap is not in effect.
fn working(system: u64, asked: u64, cap: Option<Cap>, pct: Option<u8>) -> (u64, u64) {
    let bound = |budget: u64| if asked == 0 { budget } else { budget.min(asked) };
    let Some(cap) = cap.filter(|c| target_for(system, pct) < c.use_to) else { return (bound(system), 0) };
    let lifted = budget_for(cap.use_to, pct).min(cap.card).max(system);
    if bound(lifted) < lifted { (bound(system), 0) } else { (lifted, cap.use_to) }
}

/// `LNX_CARD_CAP_MB`, read once, with `card` bytes of the card's own memory.
/// Unset, empty or invalid: `None`.
fn cap(card: impl FnOnce() -> u64) -> Option<Cap> {
    static SET: std::sync::OnceLock<Option<Cap>> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let v = std::env::var("LNX_CARD_CAP_MB").unwrap_or_default();
        if v.trim().is_empty() {
            return None;
        }
        let Some(mb) = parse_cap_mb(&v) else {
            tracing::warn!("LNX_CARD_CAP_MB: {v:?} is not a whole number of MB; off");
            return None;
        };
        let card = card();
        let cap = cap_for(mb, card);
        match cap {
            Some(c) => tracing::info!(
                "card memory: the target is at least {} MB whatever the system's budget (LNX_CARD_CAP_MB={mb}; the card \
                 has {} MB, {} of them left to the system)",
                c.use_to >> 20,
                card >> 20,
                CAP_LEAVES >> 20
            ),
            None => tracing::warn!("LNX_CARD_CAP_MB={mb}: off, the card has {} MB of its own", card >> 20),
        }
        cap
    })
}

#[cfg(test)]
mod cap_tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn figures(system: u64, asked: u64, cap: Option<Cap>, pct: Option<u8>) -> (u64, u64) {
        let (budget, least) = working(system, asked, cap, pct);
        (budget, target_for(budget, pct).max(least))
    }

    #[test]
    fn the_cap_leaves_768_mb_of_the_card() {
        assert_eq!(cap_for(7000, 7890 * MB).map(|c| c.use_to), Some(7000 * MB));
        assert_eq!(cap_for(7800, 7890 * MB).map(|c| c.use_to), Some(7122 * MB));
        assert_eq!(cap_for(u64::MAX, 7890 * MB).map(|c| c.use_to), Some(7122 * MB));
        assert_eq!(cap_for(7000, 512 * MB), None);
        assert_eq!(cap_for(7000, 0), None);
    }

    #[test]
    fn the_target_is_the_cap_while_the_system_gives_less() {
        let cap = cap_for(7000, 7890 * MB);
        for pct in [None, Some(90), Some(95), Some(98)] {
            for system in [0, 3000, 6500, 6800, 7123] {
                let (budget, target) = figures(system * MB, 0, cap, pct);
                assert_eq!(target, 7000 * MB, "{pct:?} {system}");
                assert!(budget > target && budget <= 7890 * MB, "{pct:?} {system}");
            }
        }
        // The lifted budget stops at the card's own memory; the target holds.
        let big = cap_for(23_000, 24_000 * MB);
        assert_eq!(figures(20_000 * MB, 0, big, None), (24_000 * MB, 23_000 * MB));
    }

    #[test]
    fn a_budget_with_a_higher_target_is_left_alone() {
        let cap = cap_for(5000, 7890 * MB);
        assert_eq!(working(7123 * MB, 0, cap, None), (7123 * MB, 0));
        assert_eq!(working(6500 * MB, 0, None, None), (6500 * MB, 0));
    }

    #[test]
    fn a_lower_launch_budget_wins() {
        let cap = cap_for(7000, 7890 * MB);
        assert_eq!(working(6600 * MB, 4000 * MB, cap, None), (4000 * MB, 0));
        assert_eq!(working(6600 * MB, 7200 * MB, cap, None), (6600 * MB, 0));
        assert_eq!(figures(6600 * MB, 7800 * MB, cap, None).1, 7000 * MB);
        assert_eq!(working(6600 * MB, 7200 * MB, None, None), (6600 * MB, 0));
    }

    #[test]
    fn the_budget_for_a_target_gives_it_and_never_more() {
        for pct in [None, Some(90), Some(97)] {
            for target in [1, 300 * MB, 3840 * MB, 7000 * MB, 7001 * MB + 3] {
                let given = target_for(budget_for(target, pct), pct);
                assert!(given <= target && target - given <= 1, "{pct:?} {target} {given}");
            }
        }
    }

    #[test]
    fn only_whole_numbers_of_mb_are_taken() {
        assert_eq!(parse_cap_mb(" 7000 "), Some(7000));
        for v in ["", "0", "-1", "7.1", "7GB", "on"] {
            assert_eq!(parse_cap_mb(v), None, "{v:?}");
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn with_no_share_the_margin_is_a_sixteenth_and_at_least_256_mb() {
        assert_eq!(target_for(8 << 30, None), (8 << 30) - (512 << 20));
        assert_eq!(target_for(2 << 30, None), (2 << 30) - MARGIN_LEAST);
        assert_eq!(target_for(100 << 20, None), 0);
    }

    #[test]
    fn a_named_share_is_the_target_at_any_budget() {
        assert_eq!(target_for(10_000 << 20, Some(97)), 9_700 << 20);
        assert_eq!(target_for(1_000 << 20, Some(98)), 980 << 20);
        assert_eq!(target_for(0, Some(98)), 0);
        assert!(target_for(u64::MAX, Some(98)) < u64::MAX);
    }

    #[test]
    fn only_whole_shares_from_90_to_98_are_taken() {
        assert_eq!(parse_target_pct("90"), Some(90));
        assert_eq!(parse_target_pct(" 98 "), Some(98));
        for v in ["", " ", "89", "99", "100", "0", "-95", "95.5", "95%", "300", "on"] {
            assert_eq!(parse_target_pct(v), None, "{v:?}");
        }
    }
}

/// A sixteenth of the budget; on a card under [`SMALL_CARD_MEMORY`] (6 to 12 GB) a
/// thirty-second, so idle space in the texture heaps does not push it over the budget
/// (larp #3630, as Liveleek extends it).
fn reserve_for(budget: u64, small: bool) -> u64 {
    if small {
        (budget / 32).clamp(128 << 20, RESERVE_MOST)
    } else {
        (budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

fn small_card(physical: u64) -> bool {
    physical != 0 && physical < SMALL_CARD_MEMORY
}

const SMALL_CARD_MEMORY: u64 = 14 << 30;

#[cfg(test)]
mod small_card_tests {
    use super::*;

    #[test]
    fn a_12_gb_card_holds_half_the_reserve_a_16_gb_card_does() {
        assert!(small_card(12 << 30) && !small_card(16 << 30) && !small_card(0));
        assert_eq!(reserve_for(10_496 << 20, true), 328 << 20);
        assert_eq!(reserve_for(10_496 << 20, false), 656 << 20);
    }
}

// ---------------------------------------------------------------------------
// `LARP_CARD_RESERVE_MB=report|<n>`: the room the budget holds back.
//
// Unset (or `0`, `off`): today's reserve. `report`: an INFO line every 5 s
// and at exit with what the target margin (budget less target) and the
// reserve (the texture heaps' free space asked for near the target,
// `crate::mips` `Store::trim`) hold now, the heaps made past the target,
// refused textures and looks with the use over the budget. `<n>` (MB, 1 to
// 4096): the same, and the reserve is n MB in place of a sixteenth of the
// budget (no clamp). Must be zero: textures refused
// (`crate::texheap::REFUSED`), looks with the use over the budget.

#[derive(Clone, Copy)]
enum ReserveSwitch {
    Report,
    Bytes(u64),
}

/// The switch, read once; with it set the report starts then.
fn reserve_switch() -> Option<ReserveSwitch> {
    static SET: std::sync::OnceLock<Option<ReserveSwitch>> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let v = std::env::var("LARP_CARD_RESERVE_MB").unwrap_or_default().trim().to_ascii_lowercase();
        let mode = match v.as_str() {
            "" | "0" | "off" => return None,
            "report" => ReserveSwitch::Report,
            n => match n.parse::<u64>() {
                Ok(mb) if (1..=4096).contains(&mb) => ReserveSwitch::Bytes(mb << 20),
                _ => {
                    tracing::warn!("LARP_CARD_RESERVE_MB: {v:?} is not report or 1-4096 MB; off");
                    return None;
                }
            },
        };
        tracing::info!(
            "LARP_CARD_RESERVE_MB={v}: {}; an INFO line every 5 s and at exit",
            match mode {
                ReserveSwitch::Report => "report only".to_owned(),
                ReserveSwitch::Bytes(b) => format!("the texture heaps' reserve near the target is {} MB", b >> 20),
            }
        );
        crate::stall::on_exit(|| reserve_line(true));
        let spawned = std::thread::Builder::new().name("larp-reserve-report".into()).spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                reserve_line(false);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "LARP_CARD_RESERVE_MB: the report thread was not started (line at exit only)");
        }
        Some(mode)
    })
}

/// Looks at the system with the use over the budget (not the target), and
/// the most it was over, bytes; since the start.
static OVER_BUDGET: AtomicU64 = AtomicU64::new(0);
static OVER_BUDGET_MOST: AtomicU64 = AtomicU64::new(0);

/// The reserve's line.
fn reserve_line(exit: bool) {
    static LAST: Mutex<[u64; 4]> = Mutex::new([0; 4]);
    let Some(mode) = reserve_switch() else { return };
    let mb = |b: u64| b >> 20;
    let now = [
        crate::texheap::PAST_TARGET_ALL.load(Relaxed),
        crate::texheap::REFUSED.load(Relaxed),
        OVER_BUDGET.load(Relaxed),
        crate::texheap::blocks().map_or(0, |[blocks, ..]| blocks),
    ];
    let before = {
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = if exit { [0, 0, 0, 0] } else { *last };
        *last = now;
        before
    };
    let Some(f) = figures() else {
        tracing::info!("card reserve (LARP_CARD_RESERVE_MB): the system reports no figures");
        return;
    };
    let [heaps, taken] = crate::texheap::bytes().unwrap_or_default();
    let free = heaps.saturating_sub(taken);
    let asked = (f.used + f.reserve()).saturating_sub(f.target());
    tracing::info!(
        "card reserve (LARP_CARD_RESERVE_MB={}){}: budget {} (the system's {}), in use {}, target {}; the margin \
         (budget less target) {} MB, of it unused now {} MB; the reserve {} MB (today's would be {} MB), the texture \
         heaps {} MB with {} MB free ({} MB of it the reserve, {} MB asked free now: use + reserve - target); pool heaps \
         {} ({:+} since the last line), textures placed in a heap made past the target {}; must be zero: textures \
         refused {}, looks with the use over the budget {} (most over {} MB, since the start {})",
        match mode {
            ReserveSwitch::Report => "report".to_owned(),
            ReserveSwitch::Bytes(b) => mb(b).to_string(),
        },
        if exit { " at exit, counts since the start" } else { "" },
        mb(f.budget),
        mb(f.system),
        mb(f.used),
        mb(f.target()),
        mb(f.budget.saturating_sub(f.target())),
        mb(f.budget.saturating_sub(f.used.max(f.target()))),
        mb(f.reserve()),
        mb(f.default_reserve()),
        mb(heaps),
        mb(free),
        mb(free.min(f.reserve())),
        mb(asked),
        now[3],
        now[3] as i64 - before[3] as i64,
        now[0] - before[0],
        now[1] - before[1],
        now[2] - before[2],
        mb(OVER_BUDGET_MOST.load(Relaxed)),
        now[2],
    );
}

/// The least margin between the budget and the target, where
/// `LNX_CARD_TARGET_PCT` names none.
const MARGIN_LEAST: u64 = 256 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
    /// `LARP_DYNAMIC_VRAM=1` ([`DynamicGovernor`]).
    governor: DynamicGovernor,
}

static LOOK: Mutex<Look> =
    Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0, governor: DynamicGovernor::new() });

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none.
fn look() -> (Option<Figures>, u64) {
    crate::lnxvram::start();
    crate::lnxvram::near::start();
    crate::lnxvram::early::start();
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = crate::host::host().and_then(|h| {
        let [system, used, ..] = h.video_memory()?;
        let (budget, least_target) = working(system, asked, cap(|| h.adapter_memory()), target_pct());
        Some(Figures { budget, system, used, least_target })
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    ROOM.store(l.figures.map_or(u64::MAX, |f| f.target().saturating_sub(f.used)), Relaxed);
    SMALL_OVER.store(l.figures.is_some_and(|f| f.budget > 0 && f.budget < 9 << 30 && f.used > f.target()), Relaxed);
    PLACED_SINCE.store(0, Relaxed);
    let now = Instant::now();
    (l.frame, l.at) = (frame, Some(now));
    add(LOOKS, 1);
    // `LARP_DYNAMIC_VRAM=1`: the streamed textures' detail follows the pressure.
    if dynamic_vram_enabled() {
        let figures = l.figures;
        if let Some((old, new, reason)) = l.governor.step(figures, now) {
            AUTO_TEXTURE_DROP.store(u64::from(new), Relaxed);
            tracing::info!(
                used_mb = figures.map_or(0, |f| f.used >> 20),
                target_mb = figures.map_or(0, |f| f.target() >> 20),
                budget_mb = figures.map_or(0, |f| f.budget >> 20),
                "card memory: dynamic VRAM (LARP_DYNAMIC_VRAM): streamed textures {old} -> {new} levels below \
                 the title's choice ({reason})"
            );
        }
    }
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    // `LARP_CARD_RESERVE_MB`: the use over the budget itself (a must-be-zero).
    if let Some(f) = l.figures
        && f.used > f.budget
        && reserve_switch().is_some()
    {
        OVER_BUDGET.fetch_add(1, Relaxed);
        OVER_BUDGET_MOST.fetch_max(f.used - f.budget, Relaxed);
    }
    // `LARP_STREAM_FOLLOW`: the title's streaming budgets follow these figures.
    if let Some(f) = &l.figures {
        crate::pager::follow(f.budget, f.target(), f.used);
        crate::lnxvram::fit::looked(f);
        crate::lnxvram::speed::looked(f);
    }
    // `LARP_PLACE_LINE`: the same must-be-zero, counted apart.
    if let Some(f) = &l.figures {
        placeline::looked(f);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// The texture detail the player asked for (`larp_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/larp` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses: the player's ([`ask_texture_drop`]) or the governor's
/// ([`DynamicGovernor`]), the larger, at most [`MOST_TEXTURE_DROP`].
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed).max(AUTO_TEXTURE_DROP.load(Relaxed)).min(u64::from(MOST_TEXTURE_DROP)) as u32
}

/// What the title's squared distance is multiplied with where it chooses a
/// streamed texture's level: 1, or a little more while the card stays past
/// its budget (`LNX_VRAM_FIT`, `crate::lnxvram::fit`).
pub fn texture_reach() -> f32 {
    crate::lnxvram::fit::reach()
}

/// `LNX_SPEED_TEXTURES`: the streamed textures' level while driving fast
/// (`apps/larp` `hooks.rs` `speed_band`).
pub use crate::lnxvram::speed::{Motion, band as speed_band, wanted as speed_textures};

/// GIMZZY: `LARP_DYNAMIC_VRAM=1` (off unless set). After MiniXS's dynamic VRAM pressure governor
/// (Androtim/MiniXS 1beb5a4, GPL-3.0): the streamed textures' detail is taken down a level when
/// the card's memory stays over the system's budget (2 s, then 4 s between steps) or over the
/// layer's target (5 s, then 6 s), and given back a level when there is room again (a sixth of
/// the budget, 512 MB to 1 GB, for 15 s, then 10 s between steps). MiniXS's stages 1-2 cap
/// texture sizes, which GIMZZY has no cap for: here each stage is one level, at most two.
static AUTO_TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

const HARD_OVER_BUDGET_HOLD: Duration = Duration::from_secs(2);
const HARD_OVER_BUDGET_COOLDOWN: Duration = Duration::from_secs(4);
const SOFT_OVER_TARGET_HOLD: Duration = Duration::from_secs(5);
const SOFT_OVER_TARGET_COOLDOWN: Duration = Duration::from_secs(6);
const RECOVERY_HOLD: Duration = Duration::from_secs(15);
const RECOVERY_COOLDOWN: Duration = Duration::from_secs(10);
const RECOVERY_MARGIN_MIN: u64 = 512 << 20;
const RECOVERY_MARGIN_MAX: u64 = 1024 << 20;

/// Whether `LARP_DYNAMIC_VRAM=1` ([`AUTO_TEXTURE_DROP`]).
pub fn dynamic_vram_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_DYNAMIC_VRAM").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!("card memory: dynamic VRAM (LARP_DYNAMIC_VRAM=1): streamed texture detail follows the pressure");
        }
        on
    })
}

/// The levels the governor takes off now (for the panel).
pub fn auto_texture_drop() -> u32 {
    AUTO_TEXTURE_DROP.load(Relaxed) as u32
}

/// MiniXS's hysteresis state machine, its stage the levels taken off ([`AUTO_TEXTURE_DROP`]).
#[derive(Debug, Clone, Copy)]
struct DynamicGovernor {
    stage: u32,
    over_budget_since: Option<Instant>,
    over_target_since: Option<Instant>,
    under_recovery_since: Option<Instant>,
    last_change: Option<Instant>,
}

impl DynamicGovernor {
    const fn new() -> Self {
        Self { stage: 0, over_budget_since: None, over_target_since: None, under_recovery_since: None, last_change: None }
    }

    fn reset_sustained(&mut self) {
        self.over_budget_since = None;
        self.over_target_since = None;
        self.under_recovery_since = None;
    }

    fn cooldown_elapsed(&self, now: Instant, cooldown: Duration) -> bool {
        self.last_change.is_none_or(|last| now.saturating_duration_since(last) >= cooldown)
    }

    fn up(&mut self, now: Instant, reason: &'static str) -> Option<(u32, u32, &'static str)> {
        let old = self.stage;
        self.stage += 1;
        self.reset_sustained();
        self.last_change = Some(now);
        Some((old, self.stage, reason))
    }

    fn step(&mut self, figures: Option<Figures>, now: Instant) -> Option<(u32, u32, &'static str)> {
        let Some(f) = figures.filter(|f| f.budget > 0) else {
            self.reset_sustained();
            return None;
        };
        let most = MOST_TEXTURE_DROP;
        if f.used > f.budget {
            self.under_recovery_since = None;
            self.over_target_since.get_or_insert(now);
            let since = *self.over_budget_since.get_or_insert(now);
            let held = now.saturating_duration_since(since);
            if self.stage < most
                && held >= HARD_OVER_BUDGET_HOLD
                && self.cooldown_elapsed(now, HARD_OVER_BUDGET_COOLDOWN)
                && !crate::lnxvram::governor_waits(f.used - f.budget, held, HARD_OVER_BUDGET_HOLD)
            {
                return self.up(now, "over the system's budget");
            }
            return None;
        }
        if f.used > f.target() {
            self.over_budget_since = None;
            self.under_recovery_since = None;
            let since = *self.over_target_since.get_or_insert(now);
            let held = now.saturating_duration_since(since);
            if self.stage < most
                && held >= SOFT_OVER_TARGET_HOLD
                && self.cooldown_elapsed(now, SOFT_OVER_TARGET_COOLDOWN)
                && !crate::lnxvram::governor_waits(f.used - f.target(), held, SOFT_OVER_TARGET_HOLD)
            {
                return self.up(now, "over the target for a while");
            }
            return None;
        }
        self.over_budget_since = None;
        self.over_target_since = None;
        let margin = (f.budget / 6).clamp(RECOVERY_MARGIN_MIN, RECOVERY_MARGIN_MAX);
        if f.used.saturating_add(margin) <= f.budget && self.stage > 0 {
            let since = *self.under_recovery_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= RECOVERY_HOLD && self.cooldown_elapsed(now, RECOVERY_COOLDOWN) {
                let old = self.stage;
                self.stage -= 1;
                self.under_recovery_since = None;
                self.last_change = Some(now);
                return Some((old, self.stage, "room again"));
            }
        } else {
            self.under_recovery_since = None;
        }
        None
    }
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        "not in effect: the title's band choice is not the layer's on this build".to_owned()
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    f.used + grown + bytes <= f.target()
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
/// `LARP_PLACE_LINE=<percent>` names another share ([`placeline::line_for`];
/// unset it is the four fifths).
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    // Checked and counted in one step: two threads cannot both take the last of the room
    // (larp-amd PR 727, TibixDev).
    let line = placeline::line_for(f.budget);
    PLACED_SINCE
        .fetch_update(Relaxed, Relaxed, |since| (f.used + since + bytes <= line).then_some(since + bytes))
        .is_ok()
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`): on a card whose
/// budget is under [`SHARE_UNDER`]. Sharing saves memory and nothing else,
/// so a card with room keeps a host copy of its own for each resource.
/// `LARP_ALIAS_SHARE=1` or `0` says it for the run, whatever the card;
/// `report` and `verify` share nothing (the layout is still made, without
/// heaps, and counted or checked: `crate::poolheap`); `textures` shares the
/// textures' host copies only ([`alias_mode`]).
pub(crate) fn share_pool() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> = std::sync::LazyLock::new(|| match alias_mode() {
        AliasMode::On | AliasMode::Textures => Some(true),
        AliasMode::Off | AliasMode::Report | AliasMode::Verify => Some(false),
        AliasMode::Auto => None,
    });
    // By the first figures there are, and then for the run: the budget
    // moves while the title runs, and a pool laid out is not taken apart.
    static BY_BUDGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_BUDGET.get() {
        Some(&share) => share,
        None => figures().is_some_and(|f| *BY_BUDGET.get_or_init(|| f.budget < SHARE_UNDER)),
    })
}

/// What `LARP_ALIAS_SHARE` asks for (6 Dec 2026).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AliasMode {
    /// Unset (or a value none of these): by the budget ([`SHARE_UNDER`]).
    Auto,
    /// `1`: shared, whatever the card (as before).
    On,
    /// `0`: not shared.
    Off,
    /// `report`: not shared; the layout made without heaps and its MB by
    /// class counted (`crate::poolheap::line`).
    Report,
    /// `verify`: as `report`, and every page-sharing pair of the layout
    /// checked against the title's barriers in submission order
    /// (`crate::poolheap`, must-be-zero counters).
    Verify,
    /// `textures`: the textures' host copies shared; buffers keep memory of
    /// their own (zeroed). The checks of `verify` run on the texture pairs.
    Textures,
}

/// [`AliasMode`] for the run.
pub(crate) fn alias_mode() -> AliasMode {
    static MODE: std::sync::LazyLock<AliasMode> = std::sync::LazyLock::new(|| {
        let mode = match std::env::var("LARP_ALIAS_SHARE").as_deref() {
            Ok("1") => AliasMode::On,
            Ok("0") => AliasMode::Off,
            Ok("report") => AliasMode::Report,
            Ok("verify") => AliasMode::Verify,
            Ok("textures") => AliasMode::Textures,
            _ => AliasMode::Auto,
        };
        if matches!(mode, AliasMode::Report | AliasMode::Verify | AliasMode::Textures) {
            tracing::info!(
                ?mode,
                "alias pool (LARP_ALIAS_SHARE): {}; a line every 20 s once a layout is made",
                match mode {
                    AliasMode::Report => "report: nothing shared, the layout made without heaps and counted by class",
                    AliasMode::Verify => "verify: nothing shared, every page-sharing pair checked against the title's barriers",
                    _ => "textures: textures' host copies shared, buffers on their own; the pairs checked",
                }
            );
        }
        mode
    });
    *MODE
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_pool`]): as a Series S, with a host copy each, the layer held
/// 9.4 to 9.7 GB on the card. (The system's budget is under the card's
/// size: a card of 10 GB has about 9.)
const SHARE_UNDER: u64 = 10 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

/// [`PLACED_SINCE`] now.
pub(crate) fn placed_since() -> u64 {
    PLACED_SINCE.load(Relaxed)
}

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
const COUNTS: usize = 9;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture",
            mb(crate::texheap::block()),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB",
        mb(f.target()),
        mb(f.budget),
        f.budget_note(),
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
    )
}
