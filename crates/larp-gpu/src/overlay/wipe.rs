//! The menu's page change: a blade goes across the sheet, with the new page
//! behind it and the old one before it, and lands on the sheet's own edge.
//!
//! Nothing is drawn for it. Both pages are pictures in upload buffers
//! already; each present copies bands of the one, of the blade and of the
//! other, which together cover the panel once. After [`LASTS`] the present
//! copies the one picture again, as it does without a wipe.

use std::time::{Duration, Instant};

use super::draw::LEAN;
use super::{ACCENT, Picture};

/// Long enough to be seen at 30 frames a second, short enough not to be waited for.
const LASTS: Duration = Duration::from_millis(240);
/// Before scaling: a band's height, in which the blade's edge is one step, and the blade's width.
const BAND: f32 = 5.0;
const BLADE: f32 = 26.0;

/// Where a page change is seen, before scaling: under `top` and right of `left`; the blade ends with
/// its foot at `right`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wipe {
    pub top: f32,
    pub left: f32,
    pub right: f32,
    /// Left to right, for a page further on; back the other way.
    pub forward: bool,
}

/// A wipe on its way.
#[derive(Debug, Clone, Copy)]
pub(super) struct Running {
    pub wipe: Wipe,
    began: Instant,
}

impl Running {
    /// `None` where Windows is told to show no animations: the page then changes at once.
    pub fn start(wipe: Wipe) -> Option<Running> {
        moving().then(|| Running { wipe, began: Instant::now() })
    }

    /// How far it is, 0 to 1; `None` once over.
    pub fn at(&self) -> Option<f32> {
        let t = self.began.elapsed().as_secs_f32() / LASTS.as_secs_f32();
        (t < 1.0).then_some(t)
    }

    /// In its first half another page is simply put behind the blade, which goes on: no jump, no wait.
    pub fn goes_on(&self) -> bool {
        self.at().is_some_and(|t| t < 0.5)
    }
}

/// Windows' "Animation effects".
fn moving() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    // SAFETY: the call writes one BOOL into `on`.
    let asked = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    asked.is_err() || on.as_bool()
}

/// What a box is copied from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum From {
    New,
    Old,
    Blade,
}

/// A box of the panel: left, top, right, bottom in its pixels, and where it starts in its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Part {
    pub from: From,
    pub at: [u32; 4],
    pub source: [u32; 2],
}

fn band(scale: f32) -> u32 {
    (BAND * scale).round().max(1.0) as u32
}

/// The boxes of a panel of `size` pixels at `t` of the way: they cover it once, without overlap.
pub(super) fn parts(size: [u32; 2], scale: f32, wipe: Wipe, t: f32) -> Vec<Part> {
    let [width, height] = size;
    let (top, left) = (((wipe.top * scale) as u32).min(height), ((wipe.left * scale) as u32).min(width));
    let mut all = Vec::new();
    let mut put = |from, at: [u32; 4], source| {
        if at[0] < at[2] && at[1] < at[3] {
            all.push(Part { from, at, source });
        }
    };
    let new = |at: [u32; 4]| (From::New, at, [at[0], at[1]]);
    for (from, at, source) in [new([0, 0, width, top]), new([0, top, left, height])] {
        put(from, at, source);
    }
    // Fast off the mark, slow at the end.
    let gone = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let along = if wipe.forward { gone } else { 1.0 - gone };
    let blade = BLADE * scale;
    let first = left as f32 - (height - top) as f32 * LEAN - blade;
    let foot = first + (wipe.right * scale - first) * along;
    let tall = band(scale);
    let mut y = top;
    while y < height {
        let to = (y + tall).min(height);
        let middle = (y + to) as f32 / 2.0;
        let down = (middle - top as f32) / (height - top) as f32;
        // Thickest in its middle, as every cut here; what is cut off is its trailing side.
        let wide = blade * (1.0 - 0.7 * (2.0 * down - 1.0).powi(2));
        let edge = foot + (height as f32 - middle) * LEAN;
        let (from, till) = if wipe.forward { (edge + blade - wide, edge + blade) } else { (edge, edge + wide) };
        let clamp = |x: f32| (x.round().max(left as f32) as u32).min(width);
        let (a, b) = (clamp(from), clamp(till));
        // Where in the strip the box's left side is.
        let inside = (a as f32 - edge.round()).max(0.0) as u32;
        let most = strip_width(scale);
        let b = b.min(a + most.saturating_sub(inside));
        let sides = if wipe.forward { [From::New, From::Old] } else { [From::Old, From::New] };
        put(sides[0], [left, y, a, to], [left, y]);
        put(From::Blade, [a, y, b, to], [inside, if wipe.forward { 0 } else { tall }]);
        put(sides[1], [b, y, width, to], [b, y]);
        y = to;
    }
    all
}

fn strip_width(scale: f32) -> u32 {
    (BLADE * scale).ceil() as u32 + 1
}

/// The blade, one band tall, going right, and under that going left: white at its edge, red behind it.
pub(super) fn strip(scale: f32) -> Picture {
    let (width, tall) = (strip_width(scale), band(scale));
    let mix = |a: [u8; 3], b: [u8; 3], by: f32| -> [u8; 3] { std::array::from_fn(|n| (f32::from(a[n]) + (f32::from(b[n]) - f32::from(a[n])) * by) as u8) };
    let row: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            let on = ((x as f32 + 0.5) / (BLADE * scale)).min(1.0);
            if on < 0.8 { mix([58, 14, 24], ACCENT, on / 0.8) } else { mix([255, 51, 80], [255, 255, 255], ((on - 0.8) / 0.12).min(1.0)) }
        })
        .collect();
    let back: Vec<[u8; 3]> = row.iter().rev().copied().collect();
    let pixels = [row, back].iter().flat_map(|r| (0..tall).flat_map(|_| r.iter().copied())).collect();
    Picture { width, height: tall * 2, pixels }
}

/// The panel at `t` of the way, put together as the copies do it (for tests).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn composed(old: &Picture, new: &Picture, scale: f32, wipe: Wipe, t: f32) -> Picture {
    let blade = strip(scale);
    let mut pixels = vec![[0; 3]; new.pixels.len()];
    for part in parts([new.width, new.height], scale, wipe, t) {
        let from = match part.from {
            From::New => new,
            From::Old => old,
            From::Blade => &blade,
        };
        let [l, top, r, bottom] = part.at;
        for y in top..bottom {
            let source = ((part.source[1] + y - top) * from.width + part.source[0]) as usize;
            let to = (y * new.width + l) as usize;
            let n = (r - l) as usize;
            pixels[to..to + n].copy_from_slice(&from.pixels[source..source + n]);
        }
    }
    Picture { width: new.width, height: new.height, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORWARD: Wipe = Wipe { top: 100.0, left: 250.0, right: 1024.0, forward: true };

    #[test]
    fn the_boxes_cover_the_panel_once_and_stay_in_their_sources() {
        for scale in [0.5, 2.0 / 3.0, 1.0, 4.0 / 3.0, 2.0] {
            let size = [(1240.0 * scale) as u32, (720.0 * scale) as u32];
            let blade = strip(scale);
            assert_eq!(blade.pixels.len(), (blade.width * blade.height) as usize);
            for forward in [true, false] {
                for step in 0..=20 {
                    let wipe = Wipe { forward, ..FORWARD };
                    let all = parts(size, scale, wipe, step as f32 / 20.0);
                    let mut seen = vec![0u8; (size[0] * size[1]) as usize];
                    for p in &all {
                        let [l, t, r, b] = p.at;
                        assert!(r <= size[0] && b <= size[1], "{p:?}");
                        if p.from == From::Blade {
                            assert!(p.source[0] + r - l <= blade.width && p.source[1] + b - t <= blade.height, "{p:?} of {}", blade.width);
                        } else {
                            assert_eq!(p.source, [l, t]);
                        }
                        for y in t..b {
                            for x in l..r {
                                seen[(y * size[0] + x) as usize] += 1;
                            }
                        }
                    }
                    assert!(seen.iter().all(|&n| n == 1), "scale {scale}, forward {forward}, step {step}");
                    assert!(all.len() < 500, "{} copies", all.len());
                }
            }
        }
    }

    #[test]
    fn the_new_page_is_behind_the_blade_and_all_there_is_at_the_end() {
        let page = |c: u8| Picture { width: 1240, height: 720, pixels: vec![[c; 3]; 1240 * 720] };
        let (old, new) = (page(1), page(2));
        let at = |p: &Picture, x: u32, y: u32| p.pixels[(y * p.width + x) as usize][0];
        for forward in [true, false] {
            let wipe = Wipe { forward, ..FORWARD };
            let start = composed(&old, &new, 1.0, wipe, 0.0);
            assert_eq!([at(&start, 700, 50), at(&start, 100, 400), at(&start, 700, 400)], [2, 2, 1], "the rail answers at once");
            let half = composed(&old, &new, 1.0, wipe, 0.2);
            assert_eq!([at(&half, 260, 715), at(&half, 1000, 715)], if forward { [2, 1] } else { [1, 2] });
            let end = composed(&old, &new, 1.0, wipe, 1.0);
            assert_eq!(at(&end, 640, 400), 2);
        }
    }
}
