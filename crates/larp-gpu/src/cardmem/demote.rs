//! `LARP_CARD_DEMOTE=1` (or `LNX_CARD_DEMOTE=1`): cold copies of title
//! memory let go from the card's memory while its use is over the target.
//!
//! Where a copy of title memory lies is decided once, when it is made
//! ([`super::may_place`]): copies are made as the world loads, before its
//! textures are on the card, so they take the card's memory first and keep
//! it. Once the textures come the card is over its budget (an 8 GB card at
//! 1440p with frame generation: 7.9 GB in use of a 6.7 GB budget), the
//! system moves memory to the PC's on its own, and the title's streamed
//! textures are held at coarser levels.
//!
//! Here, every [`EVERY`] frames while the card's use is over the target, the
//! title buffers' card copies nothing asked for in [`COLD_MS`] and
//! [`COLD_FRAMES`] frames are let go, coldest first, up to
//! `LARP_CARD_DEMOTE_MB` (default [`MOST_MB`]) a pass
//! (`crate::shadow::demote_cold` says which copies may go). The next ask of
//! such memory makes a new copy as any new copy is made: in the PC's memory
//! while `may_place` refuses the card, on the card once there is room.
//! Copies a draw asked for lately stay where they are.
//!
//! An INFO line every 5 s while copies went, and one at exit.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Frames between two passes.
const EVERY: u64 = 30;
/// A copy is cold after this long with no ask...
const COLD_MS: u64 = 5_000;
/// ...and this many frames.
const COLD_FRAMES: u64 = 120;
/// The most a pass lets go, in MB, unless `LARP_CARD_DEMOTE_MB` names another.
const MOST_MB: u64 = 256;

/// Whether the switch is on (`1` or `on`).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_CARD_DEMOTE").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            crate::stall::on_exit(|| line(true));
            tracing::info!("card demote (LARP_CARD_DEMOTE=1): cold copies of title memory leave the card while it is over its target; {} MB a pass at most", most() >> 20);
        }
        on
    })
}

fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        std::env::var("LARP_CARD_DEMOTE_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|mb| (16..=4096).contains(mb))
            .unwrap_or(MOST_MB)
            << 20
    })
}

/// Copies let go and their bytes, copies passed over as written and as
/// held, passes that found the card over its target: since the last line
/// and since the start.
static COUNTS: [[AtomicU64; 5]; 2] = [const { [const { AtomicU64::new(0) }; 5] }; 2];
static LAST_LINE: AtomicU64 = AtomicU64::new(0);

/// Once a frame, before a submission starts (`crate::shadow::let_go_idle`).
pub(crate) fn run() {
    if !on() {
        return;
    }
    let frame = crate::frame::current();
    static LAST: AtomicU64 = AtomicU64::new(0);
    let last = LAST.load(Relaxed);
    if frame < last + EVERY || LAST.compare_exchange(last, frame, Relaxed, Relaxed).is_err() {
        return;
    }
    let Some(f) = super::figures() else { return };
    if f.used <= f.target() {
        line(false);
        return;
    }
    let over = f.used - f.target();
    let [n, bytes, written, held] = crate::shadow::demote_cold(most().min(over + (64 << 20)), COLD_MS, COLD_FRAMES);
    for counts in &COUNTS {
        counts[0].fetch_add(n, Relaxed);
        counts[1].fetch_add(bytes, Relaxed);
        counts[2].fetch_add(written, Relaxed);
        counts[3].fetch_add(held, Relaxed);
        counts[4].fetch_add(1, Relaxed);
    }
    line(false);
}

/// The line: every 5 s while copies went, and at exit (`exit`).
fn line(exit: bool) {
    if !on() {
        return;
    }
    let now = crate::host::now_ms();
    if !exit {
        let last = LAST_LINE.load(Relaxed);
        if now < last + 5_000 || COUNTS[0][4].load(Relaxed) == 0 || LAST_LINE.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
            return;
        }
    }
    let i = usize::from(exit);
    let take = |j: usize| if exit { COUNTS[i][j].load(Relaxed) } else { COUNTS[i][j].swap(0, Relaxed) };
    let (n, bytes, written, held, passes) = (take(0), take(1), take(2), take(3), take(4));
    let (used, budget) = super::figures().map_or((0, 0), |f| (f.used >> 20, f.budget >> 20));
    tracing::info!(
        "card demote (LARP_CARD_DEMOTE){}: {n} cold copies left the card ({} MB) in {passes} passes over the target; \
         passed over: {written} written by shaders, {held} held by a list or a view; the card now {used} of {budget} MB",
        if exit { " at exit, since the start" } else { " the last 5 s" },
        bytes >> 20
    );
}
