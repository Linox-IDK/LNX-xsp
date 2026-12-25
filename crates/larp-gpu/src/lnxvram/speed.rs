// LNX-xsp: our own video memory manager. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_SPEED_TEXTURES` (on unless `0`): streamed textures keep their detail
//! while driving fast.
//!
//! Every time the title would raise a streamed texture's band (0 to 3, a mip
//! level each, 3 the finest) it asks `tex_stream_band_motion_demote_q` first.
//! From 28 m/s (100 km/h) in a road vehicle that answers band 0, the coarsest,
//! for whatever is under 7 m in radius or has no entity, band 1 where the
//! camera looks aside, and at most band 2 for the rest. So a sign or a prop is
//! not only kept from getting sharper as it comes near: what detail it had is
//! taken away.
//!
//! Here instead, by the card's memory at the last look:
//!
//! - room for [`FULL_ROOM`] more under the layer's target, and under twice the
//!   title's speed: the band as asked for;
//! - else up to band 2, half the finest's size on each side, a quarter of its
//!   memory;
//! - well past the budget ([`well_past`]): up to band 1, and no lower than the
//!   texture already is, so nothing is taken away and little added.
//!
//! None of it is more than the title asks for by itself at the same place
//! under 100 km/h, and the title's streaming budgets hold as before.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

/// The room under the target from which the finest band is given at speed.
const FULL_ROOM: u64 = 1 << 30;

/// What the title goes by, read as the band is chosen.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// The vehicle's speed and the least that counts as fast, in m/s.
    pub speed: f32,
    pub least: f32,
    /// Whether the player drives a road vehicle.
    pub driving: bool,
    /// Whether the camera looks away from where it goes.
    pub aside: bool,
}

/// How much the card's memory allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Room {
    Full,
    Near,
    Past,
}

/// A thirty-second of the budget (some 210 MB on an 8 GB card): the use of a
/// full card goes about its budget by that much all the time.
fn well_past(used: u64, budget: u64) -> bool {
    used > budget.saturating_add(budget / 32)
}

fn room(used: u64, target: u64, budget: u64) -> Room {
    if well_past(used, budget) {
        Room::Past
    } else if used.saturating_add(FULL_ROOM) <= target {
        Room::Full
    } else {
        Room::Near
    }
}

/// The title's own rule. `radius`: the entity's, `None` without one.
fn titles(new: u8, old: u8, radius: Option<f32>, m: &Motion) -> u8 {
    if new <= old || !fast(m) {
        new
    } else if radius.is_none_or(|r| r < 7.0) {
        0
    } else if m.aside {
        1
    } else {
        new.min(2)
    }
}

/// A speed that is not a number is not fast, as in the title.
fn fast(m: &Motion) -> bool {
    m.driving && m.speed >= m.least
}

/// Ours, for a band that rises at speed.
fn ours(new: u8, old: u8, m: &Motion, room: Room) -> u8 {
    match room {
        Room::Full if m.speed < 2.0 * m.least => new,
        Room::Full | Room::Near => new.min(2),
        Room::Past => new.min(old.max(1)),
    }
}

/// [`Room`] at the last look (0 full, 1 near, 2 past). Near until the first.
static ROOM: AtomicU8 = AtomicU8::new(1);
/// Bands chosen at speed that the title would have made coarser; of them,
/// those it would have made coarser than the texture already was.
static KEPT: AtomicU64 = AtomicU64::new(0);
static NOT_LOWERED: AtomicU64 = AtomicU64::new(0);

/// The card's memory was looked at (`crate::cardmem`, once a frame).
pub(crate) fn looked(f: &crate::cardmem::Figures) {
    if f.budget != 0 {
        ROOM.store(room(f.used, f.target(), f.budget) as u8, Relaxed);
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !matches!(std::env::var("LNX_SPEED_TEXTURES").as_deref().map(str::trim), Ok("0" | "off")))
}

/// Whether the title's rule is to be replaced; said once, as the hook is placed.
pub fn wanted() -> bool {
    tracing::info!(on = on(), "streamed textures keep their detail at speed (LNX_SPEED_TEXTURES)");
    on()
}

/// The band of a texture at `old` that is asked for at `new`.
#[inline]
pub fn band(new: u8, old: u8, radius: impl FnOnce() -> Option<f32>, m: &Motion) -> u8 {
    if new <= old || !fast(m) {
        return new;
    }
    let room = match ROOM.load(Relaxed) {
        0 => Room::Full,
        1 => Room::Near,
        _ => Room::Past,
    };
    let (theirs, given) = (titles(new, old, radius(), m), ours(new, old, m, room));
    if given > theirs {
        if KEPT.fetch_add(1, Relaxed) == 0 {
            tracing::info!(
                speed = m.speed,
                least = m.least,
                ?room,
                "streamed textures: the first kept sharper at speed than the title would (LNX_SPEED_TEXTURES)"
            );
        }
        if theirs < old {
            NOT_LOWERED.fetch_add(1, Relaxed);
        }
    }
    given
}

/// For the end of the `lnx-vram` line: empty until a band was kept.
pub(crate) fn words() -> String {
    match KEPT.load(Relaxed) {
        0 => String::new(),
        n => format!(
            "; at speed (LNX_SPEED_TEXTURES): {n} times a finer level than the title's, {} of them where it would have \
             lowered the texture",
            NOT_LOWERED.load(Relaxed)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const DRIVE: Motion = Motion { speed: 40.0, least: 28.0, driving: true, aside: false };

    #[test]
    fn the_titles_rule_is_as_its_code_has_it() {
        assert_eq!(titles(3, 2, Some(1.0), &DRIVE), 0, "a sign loses what it had");
        assert_eq!(titles(3, 0, None, &DRIVE), 0);
        assert_eq!(titles(3, 0, Some(7.0), &DRIVE), 2);
        assert_eq!(titles(1, 0, Some(f32::NAN), &DRIVE), 1);
        assert_eq!(titles(3, 2, Some(20.0), &Motion { aside: true, ..DRIVE }), 1);
        assert_eq!(titles(1, 3, None, &DRIVE), 1, "one that falls is left alone");
        for m in [
            Motion { speed: 27.9, ..DRIVE },
            Motion { driving: false, ..DRIVE },
            Motion { speed: f32::NAN, ..DRIVE },
        ] {
            assert_eq!(titles(3, 0, None, &m), 3);
        }
    }

    #[test]
    fn a_rising_band_is_never_lowered_nor_more_than_asked() {
        for room in [Room::Full, Room::Near, Room::Past] {
            for speed in [28.0, 55.9, 56.0, 90.0] {
                for old in 0..3u8 {
                    for new in old + 1..=3 {
                        let b = ours(new, old, &Motion { speed, ..DRIVE }, room);
                        assert!(b >= old && b <= new, "{room:?} {speed} {old} {new}: {b}");
                    }
                }
            }
        }
        assert_eq!(ours(3, 0, &DRIVE, Room::Full), 3);
        assert_eq!(ours(3, 0, &Motion { speed: 60.0, ..DRIVE }, Room::Full), 2);
        assert_eq!(ours(3, 0, &DRIVE, Room::Near), 2);
        assert_eq!(ours(3, 0, &DRIVE, Room::Past), 1);
        assert_eq!(ours(3, 2, &DRIVE, Room::Past), 2);
    }

    #[test]
    fn room_goes_by_the_card() {
        // The 8 GB card of the logs, 25 Dec: about its budget, and well past it.
        assert_eq!(room(6922 * MB, 6440 * MB, 6779 * MB), Room::Near);
        assert_eq!(room(7032 * MB, 6300 * MB, 6634 * MB), Room::Past);
        // A 16 GB card with the same scene.
        assert_eq!(room(8500 * MB, 14000 * MB, 15000 * MB), Room::Full);
        assert_eq!(room(13500 * MB, 14000 * MB, 15000 * MB), Room::Near);
    }

    #[test]
    fn slow_or_falling_bands_never_ask_for_the_radius() {
        let never = || -> Option<f32> { panic!("read") };
        assert_eq!(band(3, 0, never, &Motion { speed: 10.0, ..DRIVE }), 3);
        assert_eq!(band(1, 2, never, &DRIVE), 1);
        assert_eq!(band(2, 2, never, &DRIVE), 2);
    }
}
