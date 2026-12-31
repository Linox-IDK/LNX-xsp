//! Panels of text the layer draws over the frame it presents: the settings
//! menu (`larp_hle::settings`) in the middle, the performance panel
//! ([`perf`]) in the top left corner, and the pipelines' progress
//! (`crate::pipeline`) in the middle of the top, and a plugin's low on the
//! left and low on the right, each shown and hidden on its own.
//! Drawn on the host side, at the output size, after the title's frame is
//! copied into the swap chain's buffer.
//!
//! A panel is opaque, but for a low one that asks for glass ([`glass`]) and
//! the one low on the right, which is see-through ([`clear`]):
//! shapes and texts ([`draw`]). It is drawn into pixels on the processor once per
//! change of its content, into an upload buffer of its own, and each
//! present while it shows copies that buffer into the back buffer
//! (`CopyTextureRegion`), on either path a picture reaches the swap chain
//! by (`Host::present`, and frame generation's own presents). With none
//! shown, the present reads one flag and nothing else is done; nothing runs
//! on the recording threads.

mod clear;
mod draw;
pub use draw::{Align, Form, Ink, Item, LEAN, Panel};
mod face;
pub use face::{Face, cut, measure, wrap};
mod font;
mod glass;
mod lang;
pub use lang::{LANGUAGES, tr, tr_in, tr_value};
pub(crate) mod notice;
pub mod perf;
mod picture;
pub use picture::Art;
mod stand_in;
pub use stand_in::StandIn;
mod store;
mod wipe;
pub use wipe::Wipe;

/// Release shown by the in-game panels and their dialogs.
pub const RELEASE_VERSION: &str = "V4.5.2";
/// LNX-xsp: this fork's release, on the F9 panel.
pub const LNX_VERSION: &str = "2.2.0";

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// A place a panel is drawn at, each with a panel of its own: the middle
/// of the output (the menu's, [`show`]), its top left corner
/// ([`show_in_corner`]), the middle of its top ([`show_at_top`]), left of
/// the panel in the middle ([`show_beside`]), and so far from the bottom left
/// corner ([`show_low`]) and from the bottom right one ([`show_low_right`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Top = 2,
    Beside = 3,
    Low = 4,
    LowRight = 5,
}

/// In the order they are drawn: where the middle's is, the one beside it goes by.
const PLACES: [Place; 6] = [Place::Middle, Place::Corner, Place::Top, Place::Beside, Place::Low, Place::LowRight];

/// A place's panel: whether it shows, and the panel with its number (one
/// more at each show, over all places).
struct Slot {
    shown: AtomicBool,
    panel: Mutex<Option<(u64, Panel)>>,
}

static SLOTS: [Slot; PLACES.len()] = [const { Slot { shown: AtomicBool::new(false), panel: Mutex::new(None) } }; PLACES.len()];
/// Whether any panel shows: the one thing the present reads while none does.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Held while a place's flag and [`SHOWN`] change together, so that one
/// place hiding does not clear [`SHOWN`] while the other is being shown.
static CHANGING: Mutex<()> = Mutex::new(());
static NUMBER: AtomicU64 = AtomicU64::new(0);

fn put(place: Place, panel: Panel) {
    let slot = &SLOTS[place as usize];
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *slot.panel.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, panel));
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    slot.shown.store(true, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
}

fn take_away(place: Place) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SLOTS[place as usize].shown.store(false, Ordering::Release);
    SHOWN.store(SLOTS.iter().any(|s| s.shown.load(Ordering::Acquire)), Ordering::Release);
}

/// Shows `panel` in the middle from the next present on, in place of the
/// one shown there.
pub fn show(panel: Panel) {
    put(Place::Middle, panel);
}

/// Shows no panel in the middle from the next present on.
pub fn hide() {
    take_away(Place::Middle);
}

/// Shows `panel` left of the one in the middle from the next present on, their
/// tops level: while that one shows, and where there is room.
pub fn show_beside(panel: Panel) {
    put(Place::Beside, panel);
}

/// Shows no panel beside the middle's from the next present on.
pub fn hide_beside() {
    take_away(Place::Beside);
}

/// Where the panel of [`show_low`] is: from the output's left and from its
/// bottom, before scaling.
static LOW_AT: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

/// Shows `panel` on the left from the next present on, in place of the one
/// there: its bottom left corner `left` and `bottom` from the output's, before
/// scaling. Only while no panel is in the middle: that one, or the one beside
/// it, could lie on it.
pub fn show_low(panel: Panel, left: f32, bottom: f32) {
    *LOW_AT.lock().unwrap_or_else(|e| e.into_inner()) = [left.max(0.0), bottom.max(0.0)];
    put(Place::Low, panel);
}

/// Shows no panel there from the next present on.
pub fn hide_low() {
    take_away(Place::Low);
    // Nothing of it is kept while it does not show.
    glass::let_go();
    copy::let_go_low();
}

/// Where a picture of `size` for [`show_low`] goes on an output of
/// `width` x `height`, if there is room.
fn low_at(size: (u32, u32), width: u32, height: u32) -> Option<(u32, u32)> {
    let [left, bottom] = LOW_AT.lock().unwrap_or_else(|e| e.into_inner()).map(|v| (v * low_scale(height)).round() as u32);
    let y = height.checked_sub(size.1.checked_add(bottom)?)?;
    (left.checked_add(size.0)? <= width).then_some((left, y))
}

/// Where the panel of [`show_low_right`] is: from the output's right and from
/// its bottom, before scaling.
static LOW_RIGHT_AT: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

/// Shows `panel` on the right from the next present on, in place of the one
/// there: its bottom right corner `right` and `bottom` from the output's,
/// before scaling. It has no ground: the title's picture is seen wherever
/// nothing is on it. As the low one it is seen only while no panel is in the
/// middle. Nothing is done if the user has turned it off.
pub fn show_low_right(panel: Panel, right: f32, bottom: f32) {
    if clear::on() {
        *LOW_RIGHT_AT.lock().unwrap_or_else(|e| e.into_inner()) = [right.max(0.0), bottom.max(0.0)];
        put(Place::LowRight, panel);
    }
}

/// Shows no panel there from the next present on.
pub fn hide_low_right() {
    take_away(Place::LowRight);
    clear::let_go();
}

/// Where a picture of `size` for [`show_low_right`] goes on an output of
/// `width` x `height`, if there is room.
fn low_right_at(size: (u32, u32), width: u32, height: u32) -> Option<(u32, u32)> {
    let [right, bottom] = LOW_RIGHT_AT.lock().unwrap_or_else(|e| e.into_inner()).map(|v| (v * low_scale(height)).round() as u32);
    Some((width.checked_sub(size.0.checked_add(right)?)?, height.checked_sub(size.1.checked_add(bottom)?)?))
}

/// As the title's own things there: one for each 1080 rows.
fn low_scale(height: u32) -> f32 {
    height as f32 / 1080.0
}

/// Shows `panel` in the top left corner from the next present on, in place
/// of the one shown there.
pub(crate) fn show_in_corner(panel: Panel) {
    put(Place::Corner, panel);
}

/// Shows no panel in the corner from the next present on.
pub(crate) fn hide_corner() {
    take_away(Place::Corner);
}

/// Shows `panel` in the middle of the top from the next present on, in
/// place of the one shown there.
pub(crate) fn show_at_top(panel: Panel) {
    put(Place::Top, panel);
}

/// Shows no panel at the top from the next present on.
pub(crate) fn hide_top() {
    take_away(Place::Top);
}

/// Whether a panel is to be drawn.
pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

/// The picked background, as an index into [`BACKGROUNDS`], and the menu's
/// language (LNX-xsp).
static THEME: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

/// dark, black, navy, purple, green, red, gray.
const BACKGROUNDS: [[u8; 3]; 7] =
    [[11, 10, 14], [0, 0, 0], [10, 18, 40], [24, 12, 36], [10, 26, 18], [34, 10, 14], [36, 38, 42]];
/// Crimson, the launcher's own: the colour of what is picked and what acts,
/// in the menu, the compiling panel and F9 alike.
const ACCENT: [u8; 3] = [198, 38, 62];

/// The background choice that is the user's own picture.
const PICTURE: usize = BACKGROUNDS.len();
/// That picture, while it is the choice; read again each time it is chosen.
static IMAGE: Mutex<Option<picture::Image>> = Mutex::new(None);

/// Sets the background of every panel (`which` 0) or the menu's language (1).
/// Choosing the picture in the menu opens a window to browse for it.
pub fn set_theme(which: usize, index: usize) {
    let Some(slot) = THEME.get(which) else { return };
    if slot.swap(index, Ordering::Relaxed) == index || which != 0 {
        return;
    }
    let image = if index == PICTURE { picture::load() } else { None };
    *IMAGE.lock().unwrap_or_else(|e| e.into_inner()) = image;
    // Not at the start, where no menu shows.
    if index == PICTURE && SLOTS[Place::Middle as usize].shown.load(Ordering::Acquire) {
        browse();
    }
}

/// The browse window on a thread of its own: the game goes on meanwhile.
fn browse() {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        if picture::browse().is_some() && picked(0) == PICTURE {
            let image = picture::load();
            *IMAGE.lock().unwrap_or_else(|e| e.into_inner()) = image;
            // The menu drawn again, now with the picture.
            let panel = SLOTS[Place::Middle as usize].panel.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some((_, panel)) = panel.filter(|_| SLOTS[Place::Middle as usize].shown.load(Ordering::Acquire)) {
                show(panel);
            }
        }
        OPEN.store(false, Ordering::Release);
    });
}

fn picked(which: usize) -> usize {
    THEME[which].load(std::sync::atomic::Ordering::Relaxed)
}

/// The background, `by` steps lighter.
fn shade(by: u8) -> [u8; 3] {
    BACKGROUNDS.get(picked(0)).unwrap_or(&BACKGROUNDS[0]).map(|c| c.saturating_add(by))
}

/// What is behind a panel of `width` x `height` pixels: the background, or
/// for a panel that takes it (`pictured`, or any where the picture names no
/// artist, who could not be named on a small one) the user's picture,
/// darkened.
fn back(width: u32, height: u32, pictured: bool) -> Vec<[u8; 3]> {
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
fn ground_of() -> (usize, Option<u64>) {
    (picked(0), IMAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|i| i.number))
}

/// Whether the menu shows the user's picture, and the artist's line to show
/// with it, if the picture came with one.
pub fn pictured() -> Option<Option<String>> {
    IMAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|i| i.credit.clone())
}

/// The scale a panel in the middle is drawn at: one for each 1080 rows of the
/// output, less where it would not fit.
fn middle_scale(panel: &Panel, width: u32, height: u32) -> f32 {
    let (w, h) = (width as f32, height as f32);
    (h / 1080.0).min(w * 0.98 / panel.width).min(h * 0.98 / panel.height)
}

/// Between the panel in the middle and the one beside it.
const BESIDE: f32 = 18.0;

/// The scale a panel beside the one in the middle is drawn at, if there is
/// room for it: that one's, or less, so that it fits left of `left`.
fn beside_scale(panel: &Panel, left: u32, scale: f32) -> Option<f32> {
    let room = (left as f32 / scale - 1.5 * BESIDE) / panel.width;
    (room >= 0.6).then_some(scale * room.min(1.0))
}

/// A panel drawn: `width` x `height` pixels, RGB, rows top to bottom.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
}

/// How a back buffer's texel is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Rgba8,
    Bgra8,
    Rgb10a2,
    /// Four half floats; the colours are made linear.
    Rgba16f,
}

impl Texel {
    pub(crate) fn bytes(self) -> usize {
        if self == Texel::Rgba16f { 8 } else { 4 }
    }
}

/// An f32 in [0, 1] as an IEEE half (normal values and zero only).
fn half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    ((exp as u16) << 10) | ((bits >> 13) & 0x3FF) as u16
}

/// Writes `picture` into `to`, rows `pitch` bytes apart, as `texel`s.
/// The colours are display values: stored as they are in the eight- and
/// ten-bit formats (which the title's frame fills with display values),
/// made linear for the float one, and PQ at paper white in ten bits on an
/// HDR10 output.
///
/// # Safety
/// `to` must be writable for `pitch * picture.height` bytes, and `pitch`
/// at least `picture.width * texel.bytes()`.
pub(crate) unsafe fn encode(picture: &Picture, texel: Texel, to: *mut u8, pitch: usize) {
    // A ten-bit back buffer in HDR10 holds PQ: the panel at paper white, not at 10,000 nits.
    let pq = (texel == Texel::Rgb10a2 && crate::hdr::hdr_active()).then(crate::hdr::paper_white);
    // SAFETY: caller upholds `to` and `pitch` bounds.
    unsafe { encode_with_pq(picture, texel, pq, to, pitch) };
}

/// [`encode`] with explicit HDR10 PQ paper white (`Some(nits)` for `Rgb10a2` on HDR10).
///
/// # Safety
/// Same as [`encode`].
unsafe fn encode_with_pq(picture: &Picture, texel: Texel, pq: Option<f32>, to: *mut u8, pitch: usize) {
    // Cache [r, g, b] -> PQ word so panel redraws (a few dozen unique colours across
    // hundreds of thousands of pixels at 4K) avoid millions of `f64::powf` calls on the
    // present thread while holding `dlssfg::PRESENTING`.
    let mut pq_cache = if pq.is_some() {
        std::collections::HashMap::with_capacity(256)
    } else {
        std::collections::HashMap::new()
    };
    let mut last_rgb = [0u8; 3];
    let mut last_pq = pq.map_or(0, |white| crate::hdr::pq_word(last_rgb, white));
    if pq.is_some() {
        pq_cache.insert(last_rgb, last_pq);
    }
    let linear = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let linear_half = (texel == Texel::Rgba16f)
        .then(|| std::array::from_fn::<u16, 256, _>(|v| half(linear(v as u8))));
    let half_one = half(1.0);
    for y in 0..picture.height as usize {
        let row = &picture.pixels[y * picture.width as usize..(y + 1) * picture.width as usize];
        // SAFETY: inside the caller's rows.
        let out = unsafe { to.add(y * pitch) };
        for (x, &[r, g, b]) in row.iter().enumerate() {
            // SAFETY: as above; `x` is below the width.
            unsafe {
                match texel {
                    Texel::Rgba8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([r, g, b, 255]),
                    Texel::Bgra8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([b, g, r, 255]),
                    Texel::Rgb10a2 => {
                        let ten = |v: u8| u32::from(v) * 1023 / 255;
                        let v = match pq {
                            Some(white) => {
                                let rgb = [r, g, b];
                                if rgb == last_rgb {
                                    last_pq
                                } else {
                                    let w = *pq_cache
                                        .entry(rgb)
                                        .or_insert_with(|| crate::hdr::pq_word(rgb, white));
                                    last_rgb = rgb;
                                    last_pq = w;
                                    w
                                }
                            }
                            None => ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30,
                        };
                        out.add(4 * x).cast::<u32>().write_unaligned(v);
                    }
                    Texel::Rgba16f => {
                        let lut = linear_half.as_ref().unwrap();
                        let v = [
                            lut[usize::from(r)],
                            lut[usize::from(g)],
                            lut[usize::from(b)],
                            half_one,
                        ];
                        out.add(8 * x).cast::<[u16; 4]>().write_unaligned(v);
                    }
                }
            }
        }
    }
}

/// The panel to draw at `place`: its number, its picture and its scale
/// (`scale_of` gives it, or none if the panel does not fit), unless it is the
/// one numbered `drawn`; and how it comes in. Drawn outside the place's lock, which [`show`] takes.
fn picture(place: Place, drawn: u64, scale_of: impl FnOnce(&Panel) -> Option<f32>) -> Option<(u64, Picture, f32, Option<Wipe>)> {
    let (number, panel) = {
        let panel = SLOTS[place as usize].panel.lock().unwrap_or_else(|e| e.into_inner());
        let (number, panel) = panel.as_ref()?;
        if *number == drawn {
            return None;
        }
        (*number, panel.clone())
    };
    let scale = scale_of(&panel)?;
    Some((number, draw::raster(&panel, scale), scale, panel.wipe))
}

pub(crate) use copy::record;

/// GIMZZY: where the middle panel was last copied: its left and top in the back buffer, its scale,
/// and the back buffer's size. For the mouse on it.
static PLACED_AT: Mutex<Option<(u32, u32, f32, u32, u32)>> = Mutex::new(None);

/// The number ([`Panel::hot`]) of what the panel in the middle has under the point `(x, y)` of a
/// window's client area of `client` size.
pub fn hit(x: i32, y: i32, client: (i32, i32)) -> Option<u32> {
    let placed = (*PLACED_AT.lock().unwrap_or_else(|e| e.into_inner()))?;
    let (u, v) = on_panel(placed, (x, y), client)?;
    SLOTS[Place::Middle as usize].panel.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.1.hit(u, v)
}

/// The window's point in the back buffer, then on the panel before scaling.
fn on_panel(placed: (u32, u32, f32, u32, u32), at: (i32, i32), client: (i32, i32)) -> Option<(f32, f32)> {
    let (left, top, scale, back_w, back_h) = placed;
    if client.0 <= 0 || client.1 <= 0 || scale <= 0.0 {
        return None;
    }
    let u = (at.0 as f32 * back_w as f32 / client.0 as f32 - left as f32) / scale;
    let v = (at.1 as f32 * back_h as f32 / client.1 as f32 - top as f32) / scale;
    Some((u, v))
}

/// Draws `panel` to a bitmap file, for looking at it without the game (tests).
#[doc(hidden)]
pub fn save_bitmap(panel: &Panel, scale: f32, path: &std::path::Path) {
    write_bitmap(&draw::raster(panel, scale), path);
}

/// [`save_bitmap`] of an output `width` x `height`, with the panel in the
/// middle and the one beside it, or the low ones, where they show (tests).
#[doc(hidden)]
pub fn save_output(width: u32, height: u32, path: &std::path::Path) {
    let shown = |place: Place| {
        let slot = &SLOTS[place as usize];
        let panel = slot.panel.lock().unwrap_or_else(|e| e.into_inner()).clone();
        panel.filter(|_| slot.shown.load(Ordering::Acquire)).map(|p| p.1)
    };
    let mut out = Picture { width, height, pixels: vec![[60, 70, 80]; (width * height) as usize] };
    let mut lay = |p: &Picture, x: u32, y: u32| {
        for (row, from) in p.pixels.chunks(p.width as usize).enumerate() {
            let at = ((y + row as u32) * width + x) as usize;
            out.pixels[at..at + from.len()].copy_from_slice(from);
        }
    };
    let Some(middle) = shown(Place::Middle) else {
        let scale = low_scale(height);
        if let Some(low) = shown(Place::Low) {
            let drawn = draw::raster(&low, scale);
            if let Some((x, y)) = low_at((drawn.width, drawn.height), width, height) {
                lay(&drawn, x, y);
            }
        }
        if let Some(low) = shown(Place::LowRight) {
            let [w, h] = draw::size(&low, scale);
            if let Some((x, y)) = low_right_at((w, h), width, height) {
                for (i, over) in draw::raster_see_through(&low, scale).into_iter().enumerate() {
                    let (px, py) = (x + i as u32 % w, y + i as u32 / w);
                    let under = &mut out.pixels[(py * width + px) as usize];
                    let [r, g, b] = *under;
                    let [r, g, b, _] = draw::laid([r, g, b, 255], over);
                    *under = [r, g, b];
                }
            }
        }
        write_bitmap(&out, path);
        return;
    };
    let scale = middle_scale(&middle, width, height);
    let drawn = draw::raster(&middle, scale);
    let (left, top) = ((width - drawn.width) / 2, (height - drawn.height) / 2);
    lay(&drawn, left, top);
    if let Some(beside) = shown(Place::Beside)
        && let Some(own) = beside_scale(&beside, left, scale)
    {
        let drawn = draw::raster(&beside, own);
        lay(&drawn, left - drawn.width - (BESIDE * scale) as u32, top);
    }
    write_bitmap(&out, path);
}

fn write_bitmap(p: &Picture, path: &std::path::Path) {
    let pitch = (p.width as usize * 3).next_multiple_of(4);
    let size = 54 + pitch * p.height as usize;
    let mut out = Vec::with_capacity(size);
    out.extend(b"BM");
    for v in [size as u32, 0, 54, 40, p.width, p.height.wrapping_neg(), 1 | 24 << 16, 0, 0, 2835, 2835, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in p.pixels.chunks(p.width as usize) {
        let from = out.len();
        out.extend(row.iter().flat_map(|&[r, g, b]| [b, g, r]));
        out.resize(from + pitch, 0);
    }
    std::fs::write(path, out).expect("the bitmap written");
}

/// [`save_bitmap`] of `new` coming in over `old`, `t` of the way (tests).
#[doc(hidden)]
pub fn save_wipe(old: &Panel, new: &Panel, scale: f32, t: f32, path: &std::path::Path) {
    let (old, drawn) = (draw::raster(old, scale), draw::raster(new, scale));
    let wipe = new.wipe.expect("a panel that wipes in");
    write_bitmap(&wipe::composed(&old, &drawn, scale, wipe, t), path);
}

/// A see-through panel's size in pixels, and for each its colour times its
/// cover, and its cover, for looking at it over any picture (tests).
#[doc(hidden)]
pub fn see_through(panel: &Panel, scale: f32) -> ([u32; 2], Vec<[u8; 4]>) {
    (draw::size(panel, scale), draw::raster_see_through(panel, scale))
}

/// How long `panel` takes to draw (tests).
#[doc(hidden)]
pub fn time_to_draw(panel: &Panel, scale: f32) -> std::time::Duration {
    let began = std::time::Instant::now();
    std::hint::black_box(draw::raster(panel, scale));
    began.elapsed()
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn a_click_is_found_through_the_windows_stretch() {
        // A panel at (500, 200) of a 2560x1440 picture at scale 2, in a 1280x720 window.
        let placed = (500, 200, 2.0, 2560, 1440);
        assert_eq!(on_panel(placed, (300, 150), (1280, 720)), Some((50.0, 50.0)));
        assert_eq!(on_panel(placed, (300, 150), (0, 0)), None);
    }

    #[test]
    fn the_menu_fits_every_output() {
        let panel = Panel::new(1240.0, 720.0);
        assert_eq!(middle_scale(&panel, 1920, 1080), 1.0);
        assert_eq!(middle_scale(&panel, 3840, 2160), 2.0);
        assert_eq!(middle_scale(&panel, 5120, 1440), 1440.0 / 1080.0);
        for (w, h) in [(1280, 720), (1024, 768), (640, 480), (800, 1280)] {
            let s = middle_scale(&panel, w, h);
            assert!(s > 0.0 && 1240.0 * s <= w as f32 && 720.0 * s <= h as f32, "{w}x{h}: {s}");
        }
    }

    #[test]
    fn a_low_panel_keeps_its_place_at_every_height() {
        *LOW_AT.lock().unwrap() = [30.0, 240.0];
        let at = |w: u32, h: u32| {
            let s = low_scale(h);
            low_at(((300.0 * s) as u32, (80.0 * s) as u32), w, h)
        };
        assert_eq!(at(1920, 1080), Some((30, 760)));
        assert_eq!(at(3840, 2160), Some((60, 1520)));
        assert_eq!(at(5120, 1440), Some((40, 1440 - 320 - 106)));
        assert_eq!(low_at((300, 900), 1920, 1080), None, "too high");
        assert_eq!(low_at((1900, 80), 1920, 1080), None, "too wide");
    }

    #[test]
    fn a_panel_low_on_the_right_keeps_its_place_at_every_height() {
        *LOW_RIGHT_AT.lock().unwrap() = [30.0, 24.0];
        let at = |w: u32, h: u32| {
            let s = low_scale(h);
            low_right_at(((400.0 * s) as u32, (390.0 * s) as u32), w, h)
        };
        assert_eq!(at(1920, 1080), Some((1490, 666)));
        assert_eq!(at(3840, 2160), Some((2980, 1332)));
        assert_eq!(at(5120, 1440), Some((5120 - 533 - 40, 1440 - 520 - 32)));
        assert_eq!(low_right_at((400, 1070), 1920, 1080), None, "too high");
        assert_eq!(low_right_at((1900, 80), 1920, 1080), None, "too wide");
    }

    #[test]
    fn a_panel_beside_the_menu_fits_or_is_left_out() {
        let (menu, beside) = (Panel::new(900.0, 784.0), Panel::new(440.0, 784.0));
        let at = |w: u32, h: u32| {
            let scale = middle_scale(&menu, w, h);
            let left = (w - (900.0 * scale).round() as u32) / 2;
            let own = beside_scale(&beside, left, scale)?;
            assert!((440.0 * own).round() as u32 + (BESIDE * scale) as u32 <= left, "{w}x{h}");
            Some(own / scale)
        };
        assert_eq!(at(1920, 1080), Some(1.0));
        assert_eq!(at(3840, 2160), Some(1.0));
        assert!(at(1920, 1200).is_some_and(|k| k > 0.8 && k < 1.0));
        assert_eq!(at(1024, 768), None);
    }
}

/// The copy of the drawn panel into the back buffer (D3D12).
mod copy {
    use std::sync::Mutex;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::core::Interface;

    use super::wipe::{From, Part, Running, parts, strip};
    use super::{clear, glass, BESIDE, PLACES, Panel, Picture, Place, SLOTS, Texel, beside_scale, encode, low_at, low_scale, middle_scale, picture};

    /// A picture in an upload buffer, laid out as a texture.
    type Laid = (ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT);

    /// A place's drawn panel: an upload buffer laid out as a texture of the
    /// back buffer's format, for one output, and the number of the panel in
    /// it. A changed panel is drawn into a new buffer; the one before lives
    /// on with the lists that copy from it.
    struct Drawn {
        output: (u32, u32, i32),
        buffer: Option<Laid>,
        number: u64,
        /// How far the picture stands in from the output's edges (the
        /// corner's panel).
        inset: u32,
        /// The scale it was drawn at.
        scale: f32,
        /// The panel before this one while the blade goes over it, and the blade.
        wiped: Option<(Running, Laid)>,
        blade: Option<Laid>,
    }

    /// How `picture` lies in a buffer of its own.
    fn footprint(picture: &Picture, format: DXGI_FORMAT, texel: Texel) -> D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        let pitch = (picture.width * texel.bytes() as u32).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: picture.width, Height: picture.height, Depth: 1, RowPitch: pitch },
        }
    }

    /// `picture` in a new upload buffer.
    fn lay(host: &crate::host::Host, picture: &Picture, format: DXGI_FORMAT, texel: Texel) -> Option<Laid> {
        let footprint = footprint(picture, format, texel);
        let pitch = footprint.Footprint.RowPitch;
        let (resource, data) = host.upload_buffer(crate::hostmem::Pool::Upload, u64::from(pitch) * u64::from(picture.height))?;
        // SAFETY: the new buffer, mapped, is `pitch` bytes a row for the
        // picture's rows, and nothing reads it yet.
        unsafe { encode(picture, texel, data, pitch as usize) };
        Some((resource, footprint))
    }

    /// Between the corner's panel and the output's edges, before scaling.
    const CORNER_INSET: f32 = 16.0;

    /// The scale the corner's panel is drawn at: the monitor's scale for
    /// text (its DPI over 96) times how much the picture is stretched into
    /// the window, so that the panel is as large on the screen as the
    /// system's setting asks of text. At 96 DPI it is 3/4: the font's lines
    /// are 18 pixels, a little above the system's own text. In eighths, so
    /// that the panel's edges fall the same from one drawing to the next.
    fn corner_scale(back_height: u32) -> f32 {
        const AT_96_DPI: f32 = 0.75;
        let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, back_height));
        let stretch = if client_height > 0 { back_height as f32 / client_height as f32 } else { 1.0 };
        ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0)
    }

    static DRAWN: [Mutex<Option<Drawn>>; PLACES.len()] = [const { Mutex::new(None) }; PLACES.len()];

    fn texel(format: DXGI_FORMAT) -> Option<Texel> {
        Some(match format {
            DXGI_FORMAT_R8G8B8A8_UNORM => Texel::Rgba8,
            DXGI_FORMAT_B8G8R8A8_UNORM => Texel::Bgra8,
            DXGI_FORMAT_R10G10B10A2_UNORM => Texel::Rgb10a2,
            DXGI_FORMAT_R16G16B16A16_FLOAT => Texel::Rgba16f,
            _ => return None,
        })
    }

    /// Records into `list` the copies of the panels shown into `back` (in
    /// the copy-destination state, `width` x `height` of `format`), drawing
    /// a panel first if it changed. Returns what the list reads, which
    /// the caller keeps until the list has run; `None` if nothing was
    /// recorded.
    pub(crate) fn record(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Pageable>> {
        let texel = texel(format)?;
        let buffers: Vec<ID3D12Pageable> = PLACES
            .iter()
            .filter(|&&place| SLOTS[place as usize].shown.load(std::sync::atomic::Ordering::Acquire))
            .filter_map(|&place| record_one(host, list, back, format, texel, width, height, place))
            .flatten()
            .collect();
        (!buffers.is_empty()).then_some(buffers)
    }

    fn shows(place: Place) -> bool {
        SLOTS[place as usize].shown.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Lets go of the low panel's picture, once it is gone.
    pub(super) fn let_go_low() {
        *DRAWN[Place::Low as usize].lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// [`record`] for the low panel if it asks for glass; `None` if it is to
    /// be drawn plain, or not at all.
    fn low_as_glass(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Pageable>> {
        if shows(Place::Middle) {
            glass::let_go();
            return None;
        }
        // (A copy: [`super::show_low`] need not wait for the drawing.)
        let (number, panel) = SLOTS[Place::Low as usize].panel.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|(_, p)| p.glass)?;
        let place_of = |[w, h]: [u32; 2]| low_at((w, h), width, height);
        let kept = glass::record(host, list, back, format, texel, (number, &panel), low_scale(height), place_of, || shows(Place::Low))?;
        // The plain picture from before the glass was ready.
        let_go_low();
        Some(kept)
    }

    /// [`record`] for the panel at `place`.
    #[allow(clippy::too_many_arguments)]
    fn record_one(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
        place: Place,
    ) -> Option<Vec<ID3D12Pageable>> {
        if place == Place::LowRight {
            return clear::record(host, list, back, format, texel, width, height);
        }
        if place == Place::Low
            && let Some(kept) = low_as_glass(host, list, back, format, texel, width, height)
        {
            return Some(kept);
        }
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        // (Gone since [`record`] looked: nothing is made again for it.)
        if place == Place::Low && !shows(place) {
            return None;
        }
        let output = (width, height, format.0);
        if drawn.as_ref().is_some_and(|d| d.output != output) {
            *drawn = None;
        }
        let d = drawn.get_or_insert_with(|| Drawn { output, buffer: None, number: 0, inset: 0, scale: 0.0, wiped: None, blade: None });
        // Where the middle's is on this very output, if it shows.
        let middle = (*super::PLACED_AT.lock().unwrap_or_else(|e| e.into_inner()))
            .filter(|m| (m.3, m.4) == (width, height) && SLOTS[Place::Middle as usize].shown.load(std::sync::atomic::Ordering::Acquire));
        if place == Place::Beside && middle.is_none() {
            return None;
        }
        if place == Place::Low && SLOTS[Place::Middle as usize].shown.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let scale_of = |panel: &Panel| match place {
            Place::Middle => Some(middle_scale(panel, width, height)),
            Place::Beside => beside_scale(panel, middle?.0, middle?.2),
            Place::Low | Place::LowRight => Some(low_scale(height)),
            Place::Corner | Place::Top => {
                // As the monitor's text, less where the panel would not fit.
                let room = |out: u32, len: f32| out as f32 * 0.98 / (len + 2.0 * CORNER_INSET);
                let fits = room(width, panel.width).min(room(height, panel.height));
                let scale = corner_scale(height).min(fits);
                (scale > 0.3).then_some(scale)
            }
        };
        if let Some((number, picture, scale, wipe)) = picture(place, d.number, scale_of) {
            let laid = lay(host, &picture, format, texel)?;
            let before = d.buffer.replace(laid).filter(|(_, f)| (f.Footprint.Width, f.Footprint.Height) == (picture.width, picture.height));
            if d.scale != scale {
                (d.wiped, d.blade) = (None, None);
            }
            // A page change under a blade just on its way goes behind that one.
            if let (Some(wipe), Some(before)) = (wipe, before)
                && !d.wiped.as_ref().is_some_and(|(w, _)| w.goes_on() && w.wipe.forward == wipe.forward)
            {
                d.wiped = Running::start(wipe).map(|w| (w, before));
                if d.blade.is_none() && d.wiped.is_some() {
                    d.blade = lay(host, &strip(scale), format, texel);
                }
            }
            d.number = number;
            d.scale = scale;
            d.inset = if matches!(place, Place::Middle | Place::Beside | Place::Low) { 0 } else { (CORNER_INSET * scale) as u32 };
        }
        let (buffer, footprint) = d.buffer.as_ref()?;
        let f = footprint.Footprint;
        let inset = d.inset;
        if f.Width + inset > width || f.Height + inset > height {
            return None;
        }
        let (x, y) = match place {
            Place::Middle => ((width - f.Width) / 2, (height - f.Height) / 2),
            Place::Corner => (inset, inset),
            Place::Top => ((width - f.Width) / 2, inset),
            Place::Beside => {
                let (left, top, scale, ..) = middle?;
                (left.checked_sub(f.Width + (BESIDE * scale) as u32)?, top.min(height - f.Height))
            }
            Place::Low => low_at((f.Width, f.Height), width, height)?,
            // (Never drawn here: above.)
            Place::LowRight => return None,
        };
        if place == Place::Middle {
            *super::PLACED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y, d.scale, width, height));
        }
        if d.wiped.as_ref().is_some_and(|(w, _)| w.at().is_none()) {
            d.wiped = None;
        }
        if let (Some((running, old)), Some(blade), Some(new)) = (&d.wiped, &d.blade, &d.buffer)
            && let Some(t) = running.at()
        {
            copy_wiped(list, back, (x, y), &parts([f.Width, f.Height], d.scale, running.wipe, t), [new, old, blade]);
            return Some([new, old, blade].iter().filter_map(|l| l.0.cast().ok()).collect());
        }
        copy_box(list, back, (x, y), (buffer, footprint), None);
        Some(vec![buffer.cast().ok()?])
    }

    /// Records the copies of a wipe's boxes, each from its own of the three pictures.
    fn copy_wiped(list: &ID3D12GraphicsCommandList, back: &ID3D12Resource, (x, y): (u32, u32), all: &[Part], [new, old, blade]: [&Laid; 3]) {
        for part in all {
            let from = match part.from {
                From::New => new,
                From::Old => old,
                From::Blade => blade,
            };
            let [l, top, r, bottom] = part.at;
            let [sx, sy] = part.source;
            let of = D3D12_BOX { left: sx, top: sy, front: 0, right: sx + r - l, bottom: sy + bottom - top, back: 1 };
            copy_box(list, back, (x + l, y + top), (&from.0, &from.1), Some(&of));
        }
    }

    /// Records the copy of a picture, or of a box of it, to `(x, y)` of `back`, where it has room.
    fn copy_box(
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        (x, y): (u32, u32),
        (buffer, footprint): (&ID3D12Resource, &D3D12_PLACED_SUBRESOURCE_FOOTPRINT),
        part: Option<&D3D12_BOX>,
    ) {
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: an open list; the back buffer is a copy destination and
        // holds the box at (x, y); the caller keeps the buffer until
        // the list has run.
        unsafe { list.CopyTextureRegion(&to, x, y, 0, &from, part.map(std::ptr::from_ref)) };
    }

    #[cfg(test)]
    mod tests {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::core::Interface;

        use super::super::wipe::{Wipe, composed};
        use super::*;

        /// The copies as recorded, run on the card and read back: the same picture as put together here.
        #[test]
        #[ignore = "requires a hardware D3D12 adapter"]
        fn the_card_puts_a_wipe_together_as_the_processor_does() {
            const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
            let mut device: Option<ID3D12Device> = None;
            // SAFETY: plain creations on a device of our own; every buffer is as large as what is written to it.
            unsafe {
                if let Ok(debug) = {
                    let mut d: Option<ID3D12Debug> = None;
                    D3D12GetDebugInterface(&mut d).map(|()| d.unwrap())
                } {
                    debug.EnableDebugLayer();
                    println!("the debug layer looks on");
                }
                D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
                let device = device.unwrap();
                let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                let make = |heap, dimension, width: u64, height, format, layout, state| {
                    let desc = D3D12_RESOURCE_DESC {
                        Dimension: dimension,
                        Width: width,
                        Height: height,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: layout,
                        ..Default::default()
                    };
                    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                    let mut made: Option<ID3D12Resource> = None;
                    device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).unwrap();
                    made.unwrap()
                };
                let buffer = |heap, size, state| make(heap, D3D12_RESOURCE_DIMENSION_BUFFER, size, 1, DXGI_FORMAT_UNKNOWN, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, state);
                let laid = |p: &Picture| -> Laid {
                    let f = footprint(p, FORMAT, Texel::Rgba8);
                    let b = buffer(D3D12_HEAP_TYPE_UPLOAD, u64::from(f.Footprint.RowPitch * p.height), D3D12_RESOURCE_STATE_GENERIC_READ);
                    let mut data = std::ptr::null_mut();
                    b.Map(0, None, Some(&mut data)).unwrap();
                    encode(p, Texel::Rgba8, data.cast(), f.Footprint.RowPitch as usize);
                    (b, f)
                };
                // A panel for 1440 rows, each pixel its own.
                let scale = 4.0 / 3.0;
                let (width, height) = ((1240.0 * scale) as u32, (720.0 * scale) as u32);
                let page = |k: u32| Picture { width, height, pixels: (0..width * height).map(|i| [(i % 251) as u8, (i / 251 % 255) as u8, k as u8]).collect() };
                let (old, new, blade) = (page(10), page(200), strip(scale));
                let sources = [&new, &old, &blade].map(laid);
                let back = make(
                    D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DIMENSION_TEXTURE2D, u64::from(width), height, FORMAT,
                    D3D12_TEXTURE_LAYOUT_UNKNOWN, D3D12_RESOURCE_STATE_COPY_DEST,
                );
                let wipe = Wipe { top: 106.0, left: 248.0, right: 1023.0, forward: true };
                let all = parts([width, height], scale, wipe, 0.3);
                let began = std::time::Instant::now();
                copy_wiped(&list, &back, (0, 0), &all, sources.each_ref());
                println!("MEASURED {} copies recorded in {:?}", all.len(), began.elapsed());
                let to = D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 {
                        Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                            pResource: std::mem::transmute_copy(&back),
                            Subresource: 0,
                            StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                            StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                        }),
                    },
                    ..Default::default()
                };
                list.ResourceBarrier(&[to]);
                let f = footprint(&new, FORMAT, Texel::Rgba8);
                let pitch = f.Footprint.RowPitch as usize;
                let read = buffer(D3D12_HEAP_TYPE_READBACK, (pitch * height as usize) as u64, D3D12_RESOURCE_STATE_COPY_DEST);
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&back),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&read),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: f },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.Close().expect("the copies are as D3D12 wants them");
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
                queue.Signal(&fence, 1).unwrap();
                while fence.GetCompletedValue() < 1 {
                    std::thread::yield_now();
                }
                device.GetDeviceRemovedReason().unwrap();
                let mut data = std::ptr::null_mut();
                read.Map(0, None, Some(&mut data)).unwrap();
                let want = composed(&old, &new, scale, wipe, 0.3);
                for y in 0..height as usize {
                    let row = std::slice::from_raw_parts(data.cast::<[u8; 4]>().byte_add(y * pitch), width as usize);
                    for (x, got) in row.iter().enumerate() {
                        assert_eq!(got[..3], want.pixels[y * width as usize + x], "at ({x}, {y})");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod hdr_encode_tests {
    use super::*;

    #[test]
    fn hdr10_pq_encode_cache_matches_pq_word_exactly() {
        let palette = [
            [0, 0, 0],
            [18, 20, 24],
            [255, 255, 255],
            [255, 180, 40],
            [80, 200, 120],
            [220, 60, 60],
        ];
        let width = 32u32;
        let height = 8u32;
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                let idx = if x < 16 { (y as usize) % palette.len() } else { ((x + y) as usize) % palette.len() };
                pixels.push(palette[idx]);
            }
        }
        let pic = Picture { width, height, pixels };
        let pitch = (width as usize * 4).next_multiple_of(256);
        let mut buf = vec![0u8; pitch * height as usize];
        let white = 150.0f32;
        // SAFETY: `buf` is `pitch * height` bytes and `pitch >= width * 4`.
        unsafe { encode_with_pq(&pic, Texel::Rgb10a2, Some(white), buf.as_mut_ptr(), pitch) };
        for y in 0..height as usize {
            for x in 0..width as usize {
                let off = y * pitch + x * 4;
                let got = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
                let want = crate::hdr::pq_word(pic.pixels[y * width as usize + x], white);
                assert_eq!(got, want, "mismatch at ({x}, {y})");
            }
        }
    }
}
