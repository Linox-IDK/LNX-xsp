//! The drawing of our panels: `crates/larp-gpu/src/overlay` as it stands there, file by file. What is not here is how that engine lays a picture over
//! its frames, which this one does in its own way.
#![allow(dead_code, clippy::all, reason = "another crate's source")]

#[path = "../../../../../crates/larp-gpu/src/overlay/draw.rs"]
pub(crate) mod draw;
#[path = "../../../../../crates/larp-gpu/src/overlay/face.rs"]
mod face;
#[path = "../../../../../crates/larp-gpu/src/overlay/font.rs"]
mod font;
#[path = "../../../../../crates/larp-gpu/src/overlay/lang.rs"]
mod lang;
#[path = "../../../../../crates/larp-gpu/src/overlay/notice.rs"]
mod notice;
#[path = "../../../../../crates/larp-gpu/src/overlay/page.rs"]
pub mod page;
#[path = "../../../../../crates/larp-gpu/src/overlay/picture.rs"]
mod picture;
#[path = "../../../../../crates/larp-gpu/src/overlay/sheet.rs"]
pub(crate) mod sheet;
#[path = "../../../../../crates/larp-gpu/src/overlay/stand_in.rs"]
mod stand_in;
#[path = "../../../../../crates/larp-gpu/src/overlay/store.rs"]
mod store;
#[path = "../../../../../crates/larp-gpu/src/overlay/theme.rs"]
mod theme;
#[path = "../../../../../crates/larp-gpu/src/overlay/wipe.rs"]
mod wipe;

pub use draw::{Align, Form, Ink, Item, LEAN, Panel};
pub use face::{Face, cut, measure, wrap};
pub use lang::{LANGUAGES, tr, tr_in, tr_value};
pub use picture::Art;
pub use stand_in::StandIn;
pub use theme::pictured;
pub use wipe::Wipe;

pub(crate) use theme::Picture;
use theme::{ACCENT, IMAGE, PICTURE, THEME, back, ground_of, picked, shade};

/// Beside our name, in the window that asks for a picture.
const LNX_VERSION: &str = "native";

/// Sets the background of every panel (`which` 0) or their language (1). (The window to browse for a picture is [`browse`].)
pub fn set_theme(which: usize, index: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    if which < THEME.len() && THEME[which].swap(index, Relaxed) != index && which == 0 {
        *IMAGE.lock().unwrap_or_else(|e| e.into_inner()) = if index == PICTURE { picture::load() } else { None };
    }
}

/// Between the panel in the corner and the picture's edges, before scaling, and the scale for it: as that engine has them (its `overlay.rs`). `dpi` is the
/// screen's, `shown` how high the picture is in the window. None: there is no room.
pub fn corner(panel: &Panel, [width, height]: [u32; 2], dpi: u32, shown: u32) -> Option<(u32, f32)> {
    const INSET: f32 = 16.0;
    const AT_96_DPI: f32 = 0.75;
    let stretch = if shown > 0 { height as f32 / shown as f32 } else { 1.0 };
    let usual = ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0);
    let room = |out: u32, len: f32| out as f32 * 0.98 / (len + 2.0 * INSET);
    let scale = usual.min(room(width, panel.width)).min(room(height, panel.height));
    (scale > 0.3).then(|| ((INSET * scale).round() as u32, scale))
}

/// The scale of the settings in the middle of the picture, `times` as large as they are by themselves: as that engine has it (its `overlay.rs`).
pub fn middle(panel: &Panel, [width, height]: [u32; 2], times: f32) -> f32 {
    let room = |out: u32, len: f32| out as f32 * 0.98 / len;
    (height as f32 / 1080.0 * times).min(room(width, panel.width)).min(room(height, panel.height))
}

/// `panel` at `scale`, on its ground: nothing of the game is seen through it.
pub fn drawn(panel: &Panel, scale: f32) -> crate::Drawn {
    let of = draw::raster(panel, scale);
    let texel = |&[r, g, b]: &[u8; 3]| 0xFF00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    crate::Drawn { size: [of.width, of.height], texels: of.pixels.iter().map(texel).collect() }
}

/// `panel` without its ground.
pub fn drawn_clear(panel: &Panel, scale: f32) -> crate::Drawn {
    let texel = |&[r, g, b, a]: &[u8; 4]| {
        let by = |v: u8| (u32::from(v) * u32::from(a) + 127) / 255;
        u32::from(a) << 24 | by(r) << 16 | by(g) << 8 | by(b)
    };
    crate::Drawn { size: draw::size(panel, scale), texels: draw::raster_see_through(panel, scale).iter().map(texel).collect() }
}

/// Draws `panel` to a bitmap file, for looking at it without the game (tests).
#[doc(hidden)]
pub fn save_bitmap(panel: &Panel, scale: f32, path: &std::path::Path) {
    write_bitmap(&draw::raster(panel, scale), path);
}

fn write_bitmap(p: &Picture, path: &std::path::Path) {
    let pitch = (p.width as usize * 3).next_multiple_of(4);
    let mut out = Vec::with_capacity(54 + pitch * p.height as usize);
    out.extend(b"BM");
    for v in [(54 + pitch * p.height as usize) as u32, 0, 54, 40, p.width, p.height.wrapping_neg(), 1 | 24 << 16, 0, 0, 2835, 2835, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in p.pixels.chunks(p.width as usize) {
        let from = out.len();
        out.extend(row.iter().flat_map(|&[r, g, b]| [b, g, r]));
        out.resize(from + pitch, 0);
    }
    std::fs::write(path, out).expect("the bitmap written");
}
