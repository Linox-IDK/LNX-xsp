//! The title's first-person view, which no control of its reaches
//! (`larp_game::hooks::FirstPerson`): the settings' `first_person`, its
//! row of the menu, or F6. LNX-xsp: or only while the player sits in a
//! vehicle (`crate::vehicle`, build 1.0.2.1).
//!
//! The title's own test for that view is true when its view mode is 2; its
//! camera selector then picks the first-person camera. While the option is
//! on, the mode is kept at 2 from the selector's entry ([`selecting`]),
//! which runs on the title's camera thread; switched off, the value found
//! there is put back. A short black cut, as when the title changes view.
//! The hook: `apps/larp` `hooks.rs` `first_person`.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

const FIRST_PERSON: u32 = 2;

/// The option's choices, by their place in it.
pub const OFF: u8 = 0;
pub const ON_ALWAYS: u8 = 1;
pub const VEHICLES: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(OFF);
/// The choice F6 goes back to.
static LAST_CHOSEN: AtomicU8 = AtomicU8::new(ON_ALWAYS);
/// Whether the view is first person now.
static ON: AtomicBool = AtomicBool::new(false);
/// The mode is ours, and what the title's was.
static HELD: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(0);

/// The option's value (`crate::settings`).
pub fn set(mode: u8) {
    MODE.store(mode, Ordering::Release);
    if mode != OFF {
        LAST_CHOSEN.store(mode, Ordering::Release);
    }
    show(wants(mode, crate::vehicle::in_vehicle(), on()));
}

fn show(on: bool) {
    if ON.swap(on, Ordering::AcqRel) != on {
        larp_gpu::framewarp::set_first_person(on);
    }
}

/// Whether the view is to be first person. `seated` is `None` where it cannot
/// be told (a pause, a menu): the view stays as it `was`.
fn wants(mode: u8, seated: Option<bool>, was: bool) -> bool {
    match mode {
        ON_ALWAYS => true,
        VEHICLES => seated.unwrap_or(was),
        _ => false,
    }
}

fn after_f6(mode: u8, chosen: u8) -> u8 {
    if mode == OFF { chosen } else { OFF }
}

/// The choice F6 gives next.
pub fn toggled() -> u8 {
    after_f6(MODE.load(Ordering::Acquire), LAST_CHOSEN.load(Ordering::Acquire))
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// At the entry of the title's camera selector: the view mode at `mode`
/// is made first person while the option is on, and the title's own again
/// once it is off.
///
/// # Safety
/// `mode` is the title's view mode, readable and writable, on the thread
/// that selects the camera.
pub unsafe fn selecting(mode: *mut u32) {
    // SAFETY: the caller's view mode.
    let now = unsafe { mode.read_unaligned() };
    let chosen = MODE.load(Ordering::Acquire);
    if chosen == VEHICLES {
        show(wants(chosen, crate::vehicle::in_vehicle(), on()));
    }
    if on() {
        if now != FIRST_PERSON {
            if !HELD.swap(true, Ordering::Relaxed) {
                SAVED.store(now, Ordering::Relaxed);
            }
            // SAFETY: as above.
            unsafe { mode.write_unaligned(FIRST_PERSON) };
        }
    } else if HELD.swap(false, Ordering::Relaxed) {
        // SAFETY: as above.
        unsafe { mode.write_unaligned(SAVED.load(Ordering::Relaxed)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_vehicles_it_follows_the_seat_and_a_pause_changes_nothing() {
        assert!(!wants(OFF, Some(true), true));
        assert!(wants(ON_ALWAYS, Some(false), false));
        assert!(wants(VEHICLES, Some(true), false));
        assert!(!wants(VEHICLES, Some(false), true));
        assert!(wants(VEHICLES, None, true));
        assert!(!wants(VEHICLES, None, false));
    }

    #[test]
    fn f6_switches_off_and_back_to_what_was_chosen() {
        assert_eq!(after_f6(VEHICLES, VEHICLES), OFF);
        assert_eq!(after_f6(ON_ALWAYS, ON_ALWAYS), OFF);
        assert_eq!(after_f6(OFF, VEHICLES), VEHICLES);
        assert_eq!(after_f6(OFF, ON_ALWAYS), ON_ALWAYS);
    }

    #[test]
    fn holds_first_person_and_gives_the_titles_mode_back() {
        let mut mode = 1u32;
        // SAFETY: a u32 of the test's own.
        let mut select = || unsafe {
            selecting(&mut mode);
            mode
        };
        assert_eq!(select(), 1);
        set(ON_ALWAYS);
        assert_eq!(select(), FIRST_PERSON);
        // Held: a second look does not take 2 for the title's mode.
        assert_eq!(select(), FIRST_PERSON);
        set(OFF);
        assert_eq!(select(), 1);
        assert_eq!(select(), 1);
    }
}
