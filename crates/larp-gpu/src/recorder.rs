//! Which of the title's recording tasks the work at hand belongs to, and what
//! of it rests on the order of recording: for `LNX_PHASES_LONG_FIRST=1`
//! (`phases_first.rs` in apps/larp), which starts long tasks ahead of their
//! turn and must know which ones to leave where they are.
//!
//! Two things a list does here go by the order lists are recorded in, not by
//! the order they are submitted in:
//! - the pass over the view heap's buffers, taken once a frame by the first
//!   list that needs it (`draw.rs`, `heap_buffers`);
//! - builds and copies of ray-tracing structures, which read the layer's map
//!   as the ones recorded before left it (`rt.rs`).
//!
//! A task's lists may be translated by a thread of ours (`list/thin.rs`), so
//! each recording carries its task's place along. Places are 1 and up (0:
//! none, and then nothing is noted: with the switch off this does nothing).

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Places there are, with 0 for none.
const PLACES: usize = 257;
/// A task that asked for the pass this many frames ago or fewer is taken to
/// ask again.
const LATELY: u64 = 8;

thread_local! {
    static PLACE: Cell<u16> = const { Cell::new(0) };
    static BUILT: Cell<bool> = const { Cell::new(false) };
}

/// The frame after the one each task last asked for the pass in (0: never).
static ASKED: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
/// The frame the pass was last taken in.
static PASS: AtomicU64 = AtomicU64::new(u64::MAX);

/// This thread works for the task at a place until this is dropped.
pub struct Working {
    before: (u16, bool),
}

impl Working {
    /// Whether a structure was built or copied on this thread meanwhile.
    pub fn built(&self) -> bool {
        BUILT.get()
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        PLACE.set(self.before.0);
        BUILT.set(self.before.1);
    }
}

pub fn working(place: u16) -> Working {
    Working { before: (PLACE.replace(place), BUILT.replace(false)) }
}

/// The place this thread works for (0: none).
pub(crate) fn place() -> u16 {
    PLACE.get()
}

/// A structure is built or copied by the title's call on this thread.
pub(crate) fn builds() {
    BUILT.set(true);
}

/// A list needs the pass: whether it is the one to take it.
pub(crate) fn asks_for_the_pass(frame: u64) -> bool {
    let place = usize::from(PLACE.get());
    if place != 0
        && let Some(asked) = ASKED.get(place)
    {
        asked.store(frame.wrapping_add(1), Relaxed);
    }
    PASS.swap(frame, Relaxed) != frame
}

/// Whether the pass is still to be taken this frame.
pub fn pass_due() -> bool {
    PASS.load(Relaxed) != crate::frame::current()
}

/// Whether the task at `place` asked for the pass lately.
pub fn asks(place: u16) -> bool {
    asked_lately(ASKED.get(usize::from(place)).map_or(0, |a| a.load(Relaxed)), crate::frame::current())
}

fn asked_lately(asked: u64, now: u64) -> bool {
    asked != 0 && now.saturating_sub(asked - 1) <= LATELY
}

/// Frames begun so far.
pub fn frames() -> u64 {
    crate::frame::current()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_and_its_builds_end_with_the_work() {
        assert_eq!(place(), 0);
        let outer = working(7);
        builds();
        {
            let inner = working(9);
            assert_eq!((place(), inner.built()), (9, false));
        }
        assert_eq!((place(), outer.built()), (7, true));
        drop(outer);
        assert_eq!((place(), BUILT.get()), (0, false));
    }

    #[test]
    fn a_task_asks_until_it_has_not_for_a_while() {
        assert!(!asked_lately(0, 0));
        assert!(asked_lately(101, 100));
        assert!(asked_lately(101, 108));
        assert!(!asked_lately(101, 109));
    }

    #[test]
    fn the_first_to_ask_in_a_frame_takes_the_pass() {
        let _work = working(200);
        assert!(asks_for_the_pass(1_000_000));
        assert!(!asks_for_the_pass(1_000_000));
        assert!(asks_for_the_pass(1_000_001));
        assert_eq!(ASKED[200].load(Relaxed), 1_000_002);
    }
}
