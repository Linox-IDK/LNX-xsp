//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;

pub const DOWN: u32 = 2;

pub const LEFT: u32 = 4;

pub const RIGHT: u32 = 8;

pub const CONFIRM: u32 = 0x10;

pub const BACK: u32 = 0x20;

pub const TOGGLE: u32 = 0x100;

/// Upper bound on post-close input swallowing: long enough for
/// a slow controller close chord (e.g. holding View+Menu for ~1 s so View does
/// not leak into the title and open the map), yet short enough that a genuinely
/// stuck key or button cannot permanently lock out input devices (#1254).
pub(crate) const SWALLOW_MAX: Duration = Duration::from_secs(2);

/// Tracks every digital input held when closing the F1 menu (or finishing a
/// key rebind) so held keys/buttons are swallowed until released or
/// [`SWALLOW_MAX`] elapses. Analog stick/trigger drift or unrelated inputs
/// pressed after close cannot hold input blocked (#1254).
#[derive(Clone, Debug)]
pub(crate) struct Swallow {
    actions: u32,
    pad_buttons: u32,
    vks: Vec<u8>,
    deadline: Instant,
}

impl Swallow {
    pub(crate) fn start(actions: u32, pad_buttons: u32, raw_vks: &[u8], now: Instant) -> Self {
        Self {
            actions,
            pad_buttons,
            vks: raw_vks.to_vec(),
            deadline: now + SWALLOW_MAX,
        }
    }

    fn any_held(&self, held: u32, pad_buttons: u32, raw_vks: &[u8]) -> bool {
        (held & self.actions) != 0
            || (pad_buttons & self.pad_buttons) != 0
            || self.vks.iter().any(|vk| raw_vks.contains(vk))
    }

    pub(crate) fn active(&self, held: u32, pad_buttons: u32, raw_vks: &[u8], now: Instant) -> bool {
        if now >= self.deadline {
            return false;
        }
        self.any_held(held, pad_buttons, raw_vks)
    }
}

/// The see-through choices of the menu's background, in percent.
pub(super) const SEES: [u8; 9] = [0, 10, 20, 30, 40, 50, 60, 70, 80];

/// Darner's: a fifth of the game shows through.
pub(super) const SEE_DEFAULT: u8 = 20;

/// The menu's sizes, in percent of the size it had so far.
pub(super) const SIZES: [u8; 7] = [80, 90, 100, 110, 120, 130, 140];

pub(super) const SIZE_DEFAULT: u8 = 100;

/// How solid the menu's panel is, in percent: the ground under its cards (the text and controls stay solid).
pub(super) const OPACITIES: [u8; 7] = [70, 75, 80, 85, 90, 95, 100];

/// The panel's ground so far: 242 of 255.
pub(super) const OPACITY_DEFAULT: u8 = 95;

/// What the mouse did over the game's window, for the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAct {
    Move,
    /// A move with the left button down.
    Drag,
    Click,
    /// The wheel turned: notches, up positive.
    Wheel(i32),
}
