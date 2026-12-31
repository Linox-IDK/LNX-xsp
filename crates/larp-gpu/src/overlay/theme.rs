//! What every panel is drawn on and in: the picked background, or the player's own picture, and the picked colour. The second engine's panels
//! (`native/engine/crates/lnx-native-ours`) have this file too.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::picture;

/// The picked background, as an index into [`BACKGROUNDS`], and the menu's
/// language (LNX-xsp).
pub(super) static THEME: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

/// dark, black, navy, purple, green, red, gray.
const BACKGROUNDS: [[u8; 3]; 7] =
    [[11, 10, 14], [0, 0, 0], [10, 18, 40], [24, 12, 36], [10, 26, 18], [34, 10, 14], [36, 38, 42]];
/// Crimson, the launcher's own: the colour of what is picked and what acts,
/// in the menu, the compiling panel and F9 alike.
pub(super) const ACCENT: [u8; 3] = [198, 38, 62];

/// The background choice that is the user's own picture.
pub(super) const PICTURE: usize = BACKGROUNDS.len();
/// That picture, while it is the choice; read again each time it is chosen.
pub(super) static IMAGE: Mutex<Option<picture::Image>> = Mutex::new(None);

pub(super) fn picked(which: usize) -> usize {
    THEME[which].load(Ordering::Relaxed)
}

/// The background, `by` steps lighter.
pub(super) fn shade(by: u8) -> [u8; 3] {
    BACKGROUNDS.get(picked(0)).unwrap_or(&BACKGROUNDS[0]).map(|c| c.saturating_add(by))
}

/// What is behind a panel of `width` x `height` pixels: the background, or
/// for a panel that takes it (`pictured`, or any where the picture names no
/// artist, who could not be named on a small one) the user's picture,
/// darkened.
pub(super) fn back(width: u32, height: u32, pictured: bool) -> Vec<[u8; 3]> {
    let image = IMAGE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(image) = image.as_ref().filter(|i| pictured || i.credit.is_none()) else {
        return vec![shade(0); (width * height) as usize];
    };
    // The menu lays its own dark over it; the others have none.
    let much = if pictured { 85 } else { 30 };
    let dark = shade(0);
    (0..width * height)
        .map(|at| {
            let under = image.fit(at % width, at / width, width, height);
            // Low bits dropped: fewer colours for the HDR encoder to work out.
            std::array::from_fn(|n| ((u16::from(under[n]) * much + u16::from(dark[n]) * (100 - much)) / 100) as u8 & 0xFC)
        })
        .collect()
}

/// What [`back`] and the inks are made from now: the pick and the picture.
pub(super) fn ground_of() -> (usize, Option<u64>) {
    (picked(0), IMAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|i| i.number))
}

/// Whether the menu shows the user's picture, and the artist's line to show
/// with it, if the picture came with one.
pub fn pictured() -> Option<Option<String>> {
    IMAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|i| i.credit.clone())
}

/// A panel drawn: `width` x `height` pixels, RGB, rows top to bottom.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
}
