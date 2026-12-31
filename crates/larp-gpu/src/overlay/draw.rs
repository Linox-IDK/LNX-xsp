//! A panel as a list of shapes and texts, and its drawing into pixels.
//!
//! Lengths are before scaling. A shape's edges fall between pixels where the
//! scale puts them there: a pixel takes as much of the shape's colour as the
//! shape covers of it.

use super::face::{self, Face};
use std::sync::Mutex;

use super::{ACCENT, Art, Picture, back, ground_of, shade};

/// A colour of the panels' set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ink {
    /// The background, so many steps lighter.
    Shade(u8),
    /// The picked colour: what is chosen, what acts.
    Accent,
    /// Text on [`Ink::Accent`].
    OnAccent,
    White,
    Silver,
    Dim,
    Muted,
    /// "Takes effect at once"; all is well.
    Good,
    /// "Takes effect at the next start"; fixed elsewhere.
    Wait,
    /// Something is wrong.
    Bad,
    Rgb([u8; 3]),
}

impl Ink {
    pub(super) fn rgb(self) -> [u8; 3] {
        match self {
            Ink::Shade(by) => shade(by),
            Ink::Accent => ACCENT,
            Ink::OnAccent => {
                let [r, g, b] = ACCENT.map(u32::from);
                if (r * 3 + g * 6 + b) / 10 > 150 { [22, 19, 26] } else { [255, 255, 255] }
            }
            Ink::White => [242, 238, 244],
            Ink::Silver => [216, 213, 220],
            Ink::Dim => [168, 161, 174],
            Ink::Muted => [125, 118, 131],
            Ink::Good => [132, 204, 148],
            Ink::Wait => [226, 178, 108],
            Ink::Bad => [255, 84, 84],
            Ink::Rgb(c) => c,
        }
    }
}

/// How a leaning edge falls: this much to the left for each length down.
pub const LEAN: f32 = 0.26;

/// Where a text's `x` is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Middle,
}

/// What an [`Item::Round`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Box,
    /// A triangle that points right.
    Right,
    /// And one that points left.
    Left,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A shape with a level top and bottom: `at` is left, top, right, bottom,
    /// the sides where the bottom has them; `lean` is how far right of that
    /// the top's left and right ends are. Its colour runs from the first paint
    /// at the left to the second at the right; a paint is a colour and how
    /// much of it is laid on (0 to 1).
    Slab { at: [f32; 4], lean: [f32; 2], paint: [(Ink, f32); 2] },
    /// A cut: a line thickest in its middle, its ends points.
    Cut { from: [f32; 2], to: [f32; 2], thick: f32, ink: Ink },
    /// A picture that fills the box `at`, its shape kept; `look` is what part
    /// of its height, from the top, is in the box's middle where not all fits.
    /// `round` is the radius of its corners.
    Art { at: [f32; 4], art: Art, look: f32, round: f32 },
    /// A picture whole, in the middle of the box `at`.
    Whole { at: [f32; 4], art: Art },
    /// A box or a triangle that fills `at`, its corners round.
    Round { at: [f32; 4], radius: f32, form: Form, paint: (Ink, f32) },
    /// A round piece of thicker glass in the middle of `at`. The glass panel's
    /// shader makes it (`super::glass`); on a plain panel it is a disc.
    Lens { at: [f32; 4], paint: (Ink, f32) },
    /// What is inside these corners, whose last is joined to the first. Its
    /// sides do not cross.
    Shape { corners: Vec<[f32; 2]>, paint: (Ink, f32) },
    /// The circle in the middle of `at`, blurred: `soft` is how far (a
    /// Gaussian's deviation).
    Soft { at: [f32; 4], soft: f32, paint: (Ink, f32) },
    /// All that comes after it throws a soft shadow, so far right and down, on
    /// what came before it. Only on a see-through panel ([`super::clear`]), and
    /// once.
    Shadow { by: [f32; 2], soft: f32, much: f32 },
    /// A line of text; `y` is the middle of its capitals.
    Text { x: f32, y: f32, text: String, face: Face, size: f32, track: f32, ink: Ink, align: Align },
}

/// A panel: its size, what is on it (later over earlier), and the parts of
/// it a click means something on, by the caller's number for each.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Panel {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
    pub hot: Vec<([f32; 4], u32)>,
    /// Drawn over the user's picture, if one is chosen.
    pub pictured: bool,
    /// The first so many items are its ground: the same at the next drawing,
    /// most likely, and so kept drawn.
    pub ground: usize,
    /// Comes in behind a blade, in place of the panel before it.
    pub wipe: Option<super::Wipe>,
    /// The title's picture is to show through it (`super::glass`). Only the
    /// low panel can; any other is drawn as without it.
    pub glass: bool,
}

impl Panel {
    pub fn new(width: f32, height: f32) -> Panel {
        Panel { width, height, ..Panel::default() }
    }

    /// An upright box of one colour.
    pub fn fill(&mut self, at: [f32; 4], ink: Ink) {
        self.items.push(Item::Slab { at, lean: [0.0; 2], paint: [(ink, 1.0); 2] });
    }

    /// A box whose sides lean with the blade; `at` is the box it stands in.
    pub fn blade(&mut self, at: [f32; 4], ink: Ink) {
        let lean = (at[3] - at[1]) * LEAN;
        self.items.push(Item::Slab { at: [at[0], at[1], at[2] - lean, at[3]], lean: [lean; 2], paint: [(ink, 1.0); 2] });
    }

    pub fn text(&mut self, x: f32, y: f32, text: impl Into<String>, face: Face, size: f32, ink: Ink) {
        self.items.push(Item::Text { x, y, text: text.into(), face, size, track: 0.0, ink, align: Align::Left });
    }

    pub fn right(&mut self, x: f32, y: f32, text: impl Into<String>, face: Face, size: f32, ink: Ink) {
        self.items.push(Item::Text { x, y, text: text.into(), face, size, track: 0.0, ink, align: Align::Right });
    }

    pub fn middle(&mut self, x: f32, y: f32, text: impl Into<String>, face: Face, size: f32, ink: Ink) {
        self.items.push(Item::Text { x, y, text: text.into(), face, size, track: 0.0, ink, align: Align::Middle });
    }

    /// A small wide-set heading in capitals.
    pub fn heading(&mut self, x: f32, y: f32, text: &str, size: f32, ink: Ink) {
        self.items.push(Item::Text { x, y, text: text.to_uppercase(), face: Face::Strong, size, track: size * 0.16, ink, align: Align::Left });
    }

    /// The caller's number of what is at `(x, y)`, the last put there first.
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<u32> {
        self.hot.iter().rev().find(|([l, t, r, b], _)| (*l..*r).contains(&x) && (*t..*b).contains(&y)).map(|h| h.1)
    }
}

/// Of [`raster`] a pixel is a colour; on a panel without a ground it has a
/// fourth byte, how much of it is covered, and its colour is times that.
struct Canvas<const N: usize> {
    width: usize,
    height: usize,
    pixels: Vec<[u8; N]>,
    /// [`Item::Lens`]es are drawn as discs.
    discs: bool,
}

/// A colour as what is laid on a pixel: all of it covered.
fn whole<const N: usize>(colour: [u8; 3]) -> [u8; N] {
    std::array::from_fn(|n| colour.get(n).copied().unwrap_or(255))
}

fn mix<const N: usize>(under: [u8; N], over: [u8; N], by: f32) -> [u8; N] {
    std::array::from_fn(|n| (f32::from(under[n]) + (f32::from(over[n]) - f32::from(under[n])) * by + 0.5) as u8)
}

/// How much of pixel `p` lies between `from` and `to`.
fn within(p: usize, from: f32, to: f32) -> f32 {
    ((p as f32 + 1.0).min(to) - (p as f32).max(from)).clamp(0.0, 1.0)
}

/// How far `p` is outside a shape in the box `at` (inside: less than 0) whose
/// corners have this radius.
fn beyond(p: [f32; 2], [l, t, r, b]: [f32; 4], radius: f32, form: Form) -> f32 {
    let half = [(r - l) / 2.0, (b - t) / 2.0];
    let radius = radius.clamp(0.0, half[0].min(half[1]));
    let [x, y] = [p[0] - (l + r) / 2.0, p[1] - (t + b) / 2.0];
    if form == Form::Box {
        let d = [x.abs() - half[0] + radius, y.abs() - half[1] + radius];
        return d[0].max(0.0).hypot(d[1].max(0.0)) + d[0].max(d[1]).min(0.0) - radius;
    }
    // Pointing right, the upper half: a level middle, an upright side at the
    // left, a leaning one from its top to the point. The round corners are of
    // a smaller triangle, `radius` inside this one.
    let (x, y) = (if form == Form::Left { -x } else { x }, y.abs());
    let long = (2.0 * half[0]).hypot(half[1]);
    // The leaning side's way out.
    let out = [half[1] / long, 2.0 * half[0] / long];
    let radius = radius.min(half[1] * 2.0 * half[0] / (long + half[1]) * 0.9);
    // The corners of the smaller one: at the left, and the point.
    let left = -half[0] + radius;
    let point = half[0] - radius / out[0];
    let top = (point - left) * out[0] / out[1];
    let side = (x - point) * out[0] + y * out[1];
    // How far along the leaning side: 0 at the point, 1 at the corner at the left.
    let along = ((x - point) * (left - point) + y * top) / ((left - point).powi(2) + top * top);
    let outside = if side <= 0.0 && x >= left {
        side.max(left - x)
    } else if x < left && y <= top {
        left - x
    } else {
        let k = along.clamp(0.0, 1.0);
        (x - point - (left - point) * k).hypot(y - top * k)
    };
    outside - radius
}

/// The circle in the middle of the box `at`: its middle, and its radius.
pub(super) fn circle([l, t, r, b]: [f32; 4]) -> [f32; 3] {
    [(l + r) / 2.0, (t + b) / 2.0, ((r - l).min(b - t) / 2.0).max(0.0)]
}

impl<const N: usize> Canvas<N> {
    fn draw(&mut self, items: &[Item], scale: f32) {
        for item in items {
            match item {
                Item::Slab { at, lean, paint } => self.slab(at.map(|v| v * scale), lean.map(|v| v * scale), *paint),
                Item::Cut { from, to, thick, ink } => self.cut(from.map(|v| v * scale), to.map(|v| v * scale), thick * scale, *ink),
                Item::Art { at, art, look, round } => self.art(at.map(|v| v * scale), art, *look, round * scale),
                Item::Round { at, radius, form, paint } => self.round(at.map(|v| v * scale), radius * scale, *form, *paint),
                Item::Lens { at, paint } if self.discs => {
                    let [x, y, r] = circle(*at).map(|v| v * scale);
                    self.round([x - r, y - r, x + r, y + r], r, Form::Box, *paint);
                }
                Item::Lens { .. } | Item::Shadow { .. } => {}
                Item::Shape { corners, paint } => self.shape(corners, scale, *paint),
                Item::Soft { at, soft, paint } => self.soft(circle(*at).map(|v| v * scale), soft * scale, *paint),
                Item::Whole { at: [l, t, r, b], art } => {
                    let ([w, h], [x, y]) = art.within([r - l, b - t]);
                    self.art([l + x, t + y, l + x + w, t + y + h].map(|v| v * scale), art, 0.5, 0.0);
                }
                Item::Text { x, y, text, face, size, track, ink, align } => {
                    let wide = match align {
                        Align::Left => 0.0,
                        Align::Right => face::measure(text, *face, *size, *track),
                        Align::Middle => face::measure(text, *face, *size, *track) / 2.0,
                    };
                    self.text((x - wide) * scale, y * scale, text, *face, size * scale, track * scale, *ink);
                }
            }
        }
    }

    fn slab(&mut self, at: [f32; 4], lean: [f32; 2], paint: [(Ink, f32); 2]) {
        let [x0, y0, x1, y1] = at;
        let [from, to] = paint.map(|(ink, much)| (whole(ink.rgb()), much));
        for y in y0.max(0.0) as usize..(y1.ceil().max(0.0) as usize).min(self.height) {
            let tall = within(y, y0, y1);
            let up = 1.0 - ((y as f32 + 0.5 - y0) / (y1 - y0)).clamp(0.0, 1.0);
            let (l, r) = (x0 + lean[0] * up, x1 + lean[1] * up);
            let (first, last) = (l.max(0.0) as usize, (r.ceil().max(0.0) as usize).min(self.width));
            if first >= last {
                continue;
            }
            let row = &mut self.pixels[y * self.width + first..y * self.width + last];
            if from == to && from.1 >= 1.0 && tall >= 1.0 && row.len() > 2 {
                // The two ends, and all between them whole.
                let n = row.len();
                row[0] = mix(row[0], from.0, within(first, l, r));
                row[n - 1] = mix(row[n - 1], from.0, within(last - 1, l, r));
                row[1..n - 1].fill(from.0);
                continue;
            }
            for (i, pixel) in row.iter_mut().enumerate() {
                let x = first + i;
                // In steps: fewer colours for the HDR encoder to work out.
                let along = (((x as f32 + 0.5 - l) / (r - l)).clamp(0.0, 1.0) * 48.0).round() / 48.0;
                let much = (from.1 + (to.1 - from.1) * along) * tall * within(x, l, r);
                if much > 0.0 {
                    *pixel = mix(*pixel, mix(from.0, to.0, along), much);
                }
            }
        }
    }

    fn round(&mut self, at: [f32; 4], radius: f32, form: Form, (ink, much): (Ink, f32)) {
        let colour = whole(ink.rgb());
        let [x0, y0, x1, y1] = at;
        for y in y0.max(0.0) as usize..(y1.ceil().max(0.0) as usize).min(self.height) {
            for x in x0.max(0.0) as usize..(x1.ceil().max(0.0) as usize).min(self.width) {
                let cover = (0.5 - beyond([x as f32 + 0.5, y as f32 + 0.5], at, radius, form)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let pixel = &mut self.pixels[y * self.width + x];
                    *pixel = mix(*pixel, colour, cover * much);
                }
            }
        }
    }

    /// For each pixel exactly as much as the shape covers of it: each side adds
    /// what lies right of it in its rows, or takes it away, by whether it goes
    /// down or up; the sum along a row is the cover.
    fn shape(&mut self, corners: &[[f32; 2]], scale: f32, (ink, much): (Ink, f32)) {
        let Some(last) = corners.last() else { return };
        let bounds = |n: usize, most: usize| {
            let (least, far) = corners.iter().fold((f32::MAX, f32::MIN), |(l, f), c| (l.min(c[n] * scale), f.max(c[n] * scale)));
            (least.floor().max(0.0) as usize, (far.ceil().max(0.0) as usize).min(most))
        };
        let ((left, right), (top, bottom)) = (bounds(0, self.width), bounds(1, self.height));
        if left >= right || top >= bottom {
            return;
        }
        let (wide, high) = (right - left, bottom - top);
        let stride = wide + 2;
        let mut sums = vec![0.0f32; stride * high];
        let on = |c: &[f32; 2]| [c[0] * scale - left as f32, c[1] * scale - top as f32];
        let mut from = on(last);
        for corner in corners {
            let to = on(corner);
            let (sign, a, b) = if from[1] < to[1] { (1.0, from, to) } else { (-1.0, to, from) };
            from = to;
            if a[1] >= b[1] {
                continue;
            }
            let slope = (b[0] - a[0]) / (b[1] - a[1]);
            for y in a[1].max(0.0) as usize..(b[1].ceil().max(0.0) as usize).min(high) {
                let (y0, y1) = (a[1].max(y as f32), b[1].min(y as f32 + 1.0));
                if y0 >= y1 {
                    continue;
                }
                let tall = (y1 - y0) * sign;
                // (Past the panel's sides it counts as on them.)
                let [x0, x1] = [y0, y1].map(|y| (a[0] + (y - a[1]) * slope).clamp(0.0, wide as f32));
                let (x0, x1) = (x0.min(x1), x0.max(x1));
                let row = &mut sums[y * stride..(y + 1) * stride];
                // What of the pixels up to `x` is right of the side: grows with the square, then evenly.
                let area = |x: f32| if x <= x0 { 0.0 } else if x >= x1 { x - (x0 + x1) / 2.0 } else { (x - x0).powi(2) / (2.0 * (x1 - x0)) };
                let mut before = 0.0;
                let mut filled = 0.0;
                for (x, sum) in row.iter_mut().enumerate().take(x1 as usize + 2).skip(x0 as usize) {
                    let now = area(x as f32 + 1.0);
                    let cover = now - before;
                    *sum += (cover - filled) * tall;
                    (before, filled) = (now, cover);
                }
            }
        }
        let colour = whole(ink.rgb());
        for (y, sums) in sums.chunks(stride).enumerate() {
            let at = (top + y) * self.width + left;
            let mut cover = 0.0;
            for (pixel, sum) in self.pixels[at..at + wide].iter_mut().zip(sums) {
                cover += sum;
                let much = f32::abs(cover).min(1.0) * much;
                if much > 0.002 {
                    *pixel = mix(*pixel, colour, much);
                }
            }
        }
    }

    fn soft(&mut self, [x, y, radius]: [f32; 3], soft: f32, (ink, much): (Ink, f32)) {
        let (colour, soft) = (whole(ink.rgb()), soft.max(0.3));
        let reach = radius + 3.0 * soft;
        let side = |middle: f32, most: usize| (middle - reach).max(0.0) as usize..((middle + reach).ceil().max(0.0) as usize).min(most);
        for py in side(y, self.height) {
            for px in side(x, self.width) {
                // The edge is as good as straight, so it falls as a Gaussian's sum does.
                let out = ((px as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y) - radius) / soft;
                let much = much * (1.0 - normal(out));
                if much > 0.002 {
                    let pixel = &mut self.pixels[py * self.width + px];
                    *pixel = mix(*pixel, colour, much);
                }
            }
        }
    }

    fn art(&mut self, at: [f32; 4], art: &Art, look: f32, round: f32) {
        let at = at.map(f32::round);
        let [x0, y0, x1, y1] = at.map(|v| v as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let wide = (x1 - x0) as usize;
        // (Only for a small one: it is made whole, also what of it is past the panel.)
        let fine = (round > 0.0 && wide.max((y1 - y0) as usize) <= 512).then(|| art.finely([wide, (y1 - y0) as usize], look));
        for y in y0.max(0)..y1.min(self.height as i32) {
            for x in x0.max(0)..x1.min(self.width as i32) {
                let (colour, mut much) = match &fine {
                    Some(fine) => {
                        let [r, g, b, cover] = fine[(y - y0) as usize * wide + (x - x0) as usize];
                        ([r, g, b].map(|v| (v + 0.5) as u8), cover)
                    }
                    None => art.at((x - x0, y - y0), (x1 - x0, y1 - y0), look),
                };
                if round > 0.0 {
                    much *= (0.5 - beyond([x as f32 + 0.5, y as f32 + 0.5], at, round, Form::Box)).clamp(0.0, 1.0);
                }
                let pixel = &mut self.pixels[y as usize * self.width + x as usize];
                let colour = whole(colour);
                *pixel = if much >= 1.0 { colour } else { mix(*pixel, colour, much) };
            }
        }
    }

    fn cut(&mut self, from: [f32; 2], to: [f32; 2], thick: f32, ink: Ink) {
        let colour = whole(ink.rgb());
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        if dx <= 0.0 {
            return;
        }
        for x in from[0].max(0.0) as usize..(to[0].ceil().max(0.0) as usize).min(self.width) {
            let t = ((x as f32 + 0.5 - from[0]) / dx).clamp(0.0, 1.0);
            let half = thick / 2.0 * (1.0 - (2.0 * t - 1.0).abs().powi(3));
            let mid = from[1] + dy * t;
            for y in (mid - half).max(0.0) as usize..((mid + half).ceil().max(0.0) as usize).min(self.height) {
                let at = y * self.width + x;
                self.pixels[at] = mix(self.pixels[at], colour, within(y, mid - half, mid + half));
            }
        }
    }

    fn text(&mut self, x: f32, y: f32, text: &str, face: Face, px: f32, track: f32, ink: Ink) {
        let colour = whole(ink.rgb());
        // Capitals are 0.7 of the em: the baseline is half that below their middle.
        let base = (y + px * 0.35).round() as i32;
        for (pen, glyph) in face::glyphs(text, face, px, track) {
            let from = ((x + pen) * face::FINE as f32).round() as i32 + glyph.left;
            let (left, inset) = (from.div_euclid(face::FINE as i32), from.rem_euclid(face::FINE as i32) as usize);
            let columns = (inset + glyph.width as usize).div_ceil(face::FINE);
            for (gy, map) in glyph.cover.chunks((glyph.width as usize).max(1)).enumerate() {
                let py = base - glyph.up + gy as i32;
                if !(0..self.height as i32).contains(&py) {
                    continue;
                }
                for gx in 0..columns {
                    let px = left + gx as i32;
                    if !(0..self.width as i32).contains(&px) {
                        continue;
                    }
                    let fine = (gx * face::FINE).saturating_sub(inset)..((gx + 1) * face::FINE - inset).min(map.len());
                    let cover: u32 = map[fine].iter().map(|&c| u32::from(c.min(64))).sum();
                    if cover > 0 {
                        let at = py as usize * self.width + px as usize;
                        self.pixels[at] = mix(self.pixels[at], colour, cover as f32 / (64 * face::FINE) as f32);
                    }
                }
            }
        }
    }
}

/// How much of a Gaussian is below `x` deviations (to some ten-thousandths; 0 and 1 past three).
fn normal(x: f32) -> f32 {
    if x.abs() >= 3.0 {
        return if x > 0.0 { 1.0 } else { 0.0 };
    }
    let a = x.abs();
    let t = 1.0 + a * (0.196854 + a * (0.115194 + a * (0.000344 + a * 0.019527)));
    let above = 0.5 / t.powi(4);
    if x > 0.0 { 1.0 - above } else { above }
}

/// The pixels across and down of `panel`, `scale` for a length of one.
pub(super) fn size(panel: &Panel, scale: f32) -> [u32; 2] {
    [panel.width, panel.height].map(|v| (v * scale).round().max(1.0) as u32)
}

/// What is on `panel` without a ground under it: for each pixel its colour
/// times how much of it is covered, and how much that is. Lenses are left to the shader.
pub(super) fn raster_clear(panel: &Panel, scale: f32) -> Vec<[u8; 4]> {
    clear(&panel.items, size(panel, scale), scale, false)
}

fn clear(items: &[Item], size: [u32; 2], scale: f32, discs: bool) -> Vec<[u8; 4]> {
    let [width, height] = size.map(|v| v as usize);
    let mut c = Canvas { width, height, pixels: vec![[0; 4]; width * height], discs };
    c.draw(items, scale);
    c.pixels
}

/// `over` laid on `under`, both colours times their cover, and their cover.
pub(super) fn laid(under: [u8; 4], over: [u8; 4]) -> [u8; 4] {
    let left = 255 - u32::from(over[3]);
    std::array::from_fn(|n| (u32::from(over[n]) + (u32::from(under[n]) * left + 127) / 255).min(255) as u8)
}

/// A see-through panel, as [`raster_clear`] has it, with the shadow it asks
/// for ([`Item::Shadow`]) in it, and its lenses as discs.
pub(super) fn raster_see_through(panel: &Panel, scale: f32) -> Vec<[u8; 4]> {
    let of = size(panel, scale);
    let asks = panel.items.iter().enumerate().find_map(|(n, i)| match i {
        Item::Shadow { by, soft, much } => Some((n, *by, *soft, *much)),
        _ => None,
    });
    let Some((n, by, soft, much)) = asks else {
        return clear(&panel.items, of, scale, true);
    };
    let mut pixels = clear(&panel.items[..n], of, scale, true);
    let over = clear(&panel.items[n + 1..], of, scale, true);
    let [width, height] = of.map(|v| v as usize);
    let shadow = shadow(&over, width, soft * scale);
    let (wide, high) = (width.div_ceil(2), height.div_ceil(2));
    // Where a pixel's shadow is read, in its places of two by two: the lower of the two, and how much of the next.
    let place = |at: usize, by: f32, most: usize| {
        let p = ((at as f32 + 0.5 - by * scale) / 2.0 - 0.5).clamp(0.0, (most - 1) as f32);
        (p as usize, (p as usize + 1).min(most - 1), p.fract())
    };
    let columns: Vec<_> = (0..width).map(|x| place(x, by[0], wide)).collect();
    for (y, (row, over)) in pixels.chunks_mut(width).zip(over.chunks(width)).enumerate() {
        let (above, below, down) = place(y, by[1], high);
        let [above, below] = [above, below].map(|y| &shadow[y * wide..(y + 1) * wide]);
        for ((pixel, over), &(l, r, along)) in row.iter_mut().zip(over).zip(&columns) {
            let [a, b, c, d] = [above[l], above[r], below[l], below[r]].map(f32::from);
            let dark = (a + (b - a) * along) * (1.0 - down) + (c + (d - c) * along) * down;
            *pixel = laid(laid(*pixel, [0, 0, 0, (dark * much + 0.5) as u8]), *over);
        }
    }
    pixels
}

/// The soft shadow of `pixels` ([`raster_clear`]'s, `width` to a row): how much
/// of what is around each place is covered, `soft` pixels around it. It has half
/// as many places each way; there is nothing finer in it.
pub(super) fn shadow(pixels: &[[u8; 4]], width: usize, soft: f32) -> Vec<u8> {
    let height = pixels.len() / width;
    let (w, h) = (width.div_ceil(2), height.div_ceil(2));
    let small: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w * 2, i / w * 2);
            let at = |dx: usize, dy: usize| f32::from(pixels[(y + dy).min(height - 1) * width + (x + dx).min(width - 1)][3]);
            (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0
        })
        .collect();
    let soft = (soft / 2.0).max(0.1);
    let reach = (soft * 3.0).ceil() as usize;
    let parts: Vec<f32> = (0..=reach).map(|n| (-0.5 * (n as f32 / soft).powi(2)).exp()).collect();
    let all = parts[0] + 2.0 * parts[1..].iter().sum::<f32>();
    // Along the rows, and then the same along the columns.
    let along = |from: &[f32], step: usize, of: &dyn Fn(usize) -> (usize, usize)| -> Vec<f32> {
        let one = |i: usize| {
            let (at, count) = of(i);
            let mut sum = from[i] * parts[0];
            for (n, by) in parts.iter().enumerate().skip(1) {
                if n <= at {
                    sum += from[i - n * step] * by;
                }
                if at + n < count {
                    sum += from[i + n * step] * by;
                }
            }
            sum / all
        };
        (0..from.len()).map(one).collect()
    };
    let rows = along(&small, 1, &|i| (i % w, w));
    along(&rows, w, &|i| (i / w, h)).into_iter().map(|v| v.round() as u8).collect()
}

/// Draws `panel`, `scale` pixels for a length of one.
pub(super) fn raster(panel: &Panel, scale: f32) -> Picture {
    let [width, height] = size(panel, scale);
    let mut c = Canvas { width: width as usize, height: height as usize, pixels: Vec::new(), discs: true };
    let (ground, over) = panel.items.split_at(panel.ground.min(panel.items.len()));
    if ground.is_empty() {
        c.pixels = back(width, height, panel.pictured);
    } else {
        static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let of = (width, height, ground_of());
        match kept.as_ref().filter(|k| k.of == of && k.items == ground) {
            Some(k) => c.pixels.clone_from(&k.pixels),
            None => {
                c.pixels = back(width, height, panel.pictured);
                c.draw(ground, scale);
                *kept = Some(Kept { of, items: ground.to_vec(), pixels: c.pixels.clone() });
            }
        }
    }
    c.draw(over, scale);
    Picture { width, height, pixels: c.pixels }
}

/// A ground as it was drawn last, and what it was drawn from.
struct Kept {
    of: (u32, u32, (usize, Option<u64>)),
    items: Vec<Item>,
    pixels: Vec<[u8; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &Picture, x: u32, y: u32) -> [u8; 3] {
        p.pixels[(y * p.width + x) as usize]
    }

    #[test]
    fn a_blade_leans_and_its_edges_are_shared() {
        const RED: Ink = Ink::Rgb([200, 0, 0]);
        let mut panel = Panel::new(100.0, 40.0);
        panel.blade([10.0, 0.0, 90.0, 40.0], RED);
        panel.fill([0.0, 0.0, 1.5, 1.0], Ink::Rgb([255, 255, 255]));
        for scale in [1.0, 1.5] {
            let p = raster(&panel, scale);
            assert_eq!((p.width, p.height), ((100.0 * scale) as u32, (40.0 * scale) as u32));
            let px = |x: f32, y: f32| at(&p, (x * scale) as u32, (y * scale) as u32);
            assert_eq!(px(50.0, 20.0), [200, 0, 0]);
            assert_eq!(px(12.0, 38.0), [200, 0, 0], "the bottom reaches left");
            assert_ne!(px(12.0, 2.0), [200, 0, 0], "the top does not");
            assert_eq!(px(87.0, 1.0), [200, 0, 0], "the top reaches right");
            assert_ne!(px(87.0, 38.0), [200, 0, 0], "the bottom does not");
        }
        let half = at(&raster(&panel, 1.0), 1, 0);
        assert!(half[0] > 100 && half[0] < 160, "half covered: {half:?}");
    }

    #[test]
    fn a_whole_picture_is_in_the_middle_and_lets_the_ground_through() {
        let art = Art::made(20, 10, [200, 100, 0], |x| if x < 10 { 255 } else { 0 });
        let mut panel = Panel::new(100.0, 100.0);
        panel.fill([0.0, 0.0, 100.0, 100.0], Ink::Rgb([0, 0, 50]));
        panel.items.push(Item::Whole { at: [10.0, 10.0, 90.0, 90.0], art });
        let p = raster(&panel, 1.0);
        assert_eq!(at(&p, 20, 50), [200, 100, 0]);
        assert_eq!(at(&p, 80, 50), [0, 0, 50], "nothing of the picture there");
        for y in [20, 80] {
            assert_eq!(at(&p, 20, y), [0, 0, 50], "above and below it");
        }
    }

    #[test]
    fn a_kept_ground_is_drawn_anew_when_it_changes() {
        let draw = |ground: Ink, size: f32| {
            let mut panel = Panel::new(size, 10.0);
            panel.fill([0.0, 0.0, size, 10.0], ground);
            panel.ground = 1;
            panel.fill([0.0, 0.0, 5.0, 10.0], Ink::Rgb([1, 2, 3]));
            let p = raster(&panel, 1.0);
            assert_eq!(at(&p, 2, 5), [1, 2, 3]);
            at(&p, 15, 5)
        };
        assert_eq!(draw(Ink::Rgb([9, 9, 9]), 20.0), [9, 9, 9]);
        assert_eq!(draw(Ink::Rgb([9, 9, 9]), 20.0), [9, 9, 9]);
        assert_eq!(draw(Ink::Rgb([70, 0, 0]), 20.0), [70, 0, 0]);
        assert_eq!(draw(Ink::Rgb([70, 0, 0]), 30.0), [70, 0, 0]);
    }

    #[test]
    fn a_picture_fills_its_box_and_nothing_else() {
        // Three rows, red green blue, in a wide box: the row looked at.
        let art = Art::of([[255, 0, 0], [0, 255, 0], [0, 0, 255]].map(|c| [c; 3]).concat(), 3);
        for (look, colour) in [(0.0, [252, 0, 0]), (0.5, [0, 252, 0]), (1.0, [0, 0, 252])] {
            let mut panel = Panel::new(40.0, 20.0);
            panel.fill([0.0, 0.0, 40.0, 20.0], Ink::Rgb([1, 1, 1]));
            panel.items.push(Item::Art { at: [5.0, 5.0, 35.0, 15.0], art: art.clone(), look, round: 0.0 });
            let p = raster(&panel, 1.0);
            assert_eq!([at(&p, 5, 10), at(&p, 34, 10)], [colour; 2]);
            assert_eq!([at(&p, 4, 10), at(&p, 35, 10), at(&p, 20, 4), at(&p, 20, 15)], [[1, 1, 1]; 4]);
        }
    }

    #[test]
    fn round_corners_and_triangles() {
        let white = (Ink::Rgb([255; 3]), 1.0);
        for scale in [1.0, 2.0] {
            let drawn = |form, radius| {
                let mut panel = Panel::new(60.0, 40.0);
                panel.fill([0.0, 0.0, 60.0, 40.0], Ink::Rgb([0; 3]));
                panel.items.push(Item::Round { at: [10.0, 10.0, 40.0, 30.0], radius, form, paint: white });
                raster(&panel, scale)
            };
            let lit = |p: &Picture, x: f32, y: f32| at(p, (x * scale) as u32, (y * scale) as u32)[1];
            let p = drawn(Form::Box, 10.0);
            assert!([(25.0, 20.0), (10.5, 20.0), (25.0, 10.5), (39.4, 20.0)].iter().all(|&(x, y)| lit(&p, x, y) > 240));
            assert_eq!([lit(&p, 11.0, 11.0), lit(&p, 39.0, 29.0), lit(&p, 41.0, 20.0), lit(&p, 25.0, 9.0)], [0; 4], "cut corners");
            assert_eq!(lit(&drawn(Form::Box, 0.0), 10.0, 10.0), 255, "square without a radius");
            let (right, left) = (drawn(Form::Right, 2.0), drawn(Form::Left, 2.0));
            assert_eq!([lit(&right, 12.0, 20.0), lit(&right, 12.5, 14.0), lit(&right, 34.0, 20.0)], [255; 3]);
            assert_eq!([lit(&right, 34.0, 12.0), lit(&right, 10.0, 10.0), lit(&right, 39.5, 20.0)], [0; 3], "round, and nothing beside it");
            for y in 0..right.height {
                for x in 0..(50.0 * scale) as u32 {
                    let other = at(&left, (50.0 * scale) as u32 - 1 - x, y);
                    assert!(at(&right, x, y)[0].abs_diff(other[0]) < 3, "the same the other way round, at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_shadow_is_soft_and_all_around() {
        let mut pixels = vec![[0; 4]; 41 * 41];
        for (i, p) in pixels.iter_mut().enumerate() {
            p[3] = if (16..24).contains(&(i % 41)) && (16..24).contains(&(i / 41)) { 255 } else { 0 };
        }
        let s = shadow(&pixels, 41, 3.0);
        assert_eq!(s.len(), 21 * 21);
        let at = |x: usize, y: usize| s[y * 21 + x];
        assert!(at(9, 9) > 100 && at(0, 0) == 0 && at(20, 9) == 0);
        assert_eq!([at(6, 9), at(9, 6), at(9, 13)], [at(13, 9); 3], "the same to every side");
        assert!((9..20).all(|x| at(x, 9) >= at(x + 1, 9)), "less and less");
    }

    /// How much of each pixel white things cover.
    fn cover(items: Vec<Item>, [width, height]: [f32; 2], scale: f32) -> Vec<u8> {
        let panel = Panel { items, ..Panel::new(width, height) };
        raster_see_through(&panel, scale).iter().map(|p| p[3]).collect()
    }

    const WHITE: (Ink, f32) = (Ink::Rgb([255; 3]), 1.0);

    #[test]
    fn a_shape_covers_what_is_inside_its_corners_and_no_more() {
        let shape = |corners: &[[f32; 2]], much| Item::Shape { corners: corners.to_vec(), paint: (WHITE.0, much) };
        // A box between pixels: a half, a quarter at its corners.
        let square = [[1.5, 1.5], [4.5, 1.5], [4.5, 4.5], [1.5, 4.5]];
        let mut other_way = square;
        other_way.reverse();
        for corners in [square, other_way] {
            let c = cover(vec![shape(&corners, 1.0)], [6.0, 6.0], 1.0);
            let near = |x: usize, y: usize, want: u8| assert!(c[y * 6 + x].abs_diff(want) <= 1, "({x}, {y}): {}", c[y * 6 + x]);
            for (x, y, want) in [(0, 0, 0), (1, 1, 64), (2, 1, 128), (4, 3, 128), (2, 2, 255), (3, 3, 255), (5, 3, 0), (3, 5, 0)] {
                near(x, y, want);
            }
        }
        // Whatever leans: as much in all as it is large, at any scale, also with a hole and a bay.
        let area = |corners: &[[f32; 2]]| {
            let next = corners.iter().cycle().skip(1);
            (corners.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() / 2.0).abs()
        };
        let ring: Vec<[f32; 2]> = (0..=60).map(|n| (n, 18.0)).chain((0..=60).rev().map(|n| (n, 11.0)))
            .map(|(n, r)| { let a = n as f32 * std::f32::consts::TAU / 60.0; [20.3 + r * a.cos(), 20.7 + r * a.sin()] }).collect();
        let needle = vec![[2.0, 3.3], [30.0, 20.0], [39.0, 38.0], [28.0, 21.5]];
        let bay = vec![[3.0, 3.0], [37.0, 5.0], [20.0, 12.0], [36.0, 36.0], [5.0, 30.0]];
        for corners in [ring, needle, bay] {
            for scale in [0.7, 1.0, 4.0 / 3.0, 2.0] {
                let sum = cover(vec![shape(&corners, 1.0)], [41.0, 41.0], scale).iter().map(|c| f32::from(*c) / 255.0).sum::<f32>();
                let want = area(&corners) * scale * scale;
                assert!((sum - want).abs() < want * 0.01 + 1.0, "{sum} for {want} at {scale}");
            }
        }
        assert_eq!(cover(vec![shape(&square, 0.5)], [6.0, 6.0], 1.0)[14].abs_diff(128), 0, "half laid on");
    }

    #[test]
    fn a_shape_past_the_panel_is_cut() {
        let shape = |corners: Vec<[f32; 2]>| Item::Shape { corners, paint: WHITE };
        let all = cover(vec![shape(vec![[-50.0, -50.0], [90.0, -50.0], [90.0, 90.0], [-50.0, 90.0]])], [20.0, 10.0], 1.3);
        assert!(all.iter().all(|c| *c == 255));
        // Half of it, from corner to corner and beyond.
        let half = cover(vec![shape(vec![[-10.0, -10.0], [40.0, 40.0], [-10.0, 40.0]])], [20.0, 20.0], 1.0);
        assert!((0..400).all(|i| { let (x, y) = (i % 20, i / 20); half[i] == if x < y { 255 } else if x > y { 0 } else { half[i] } }));
        assert!((0..20).all(|n| half[n * 21].abs_diff(128) <= 1));
        for corners in [vec![], vec![[3.0, 3.0]], vec![[3.0, 3.0], [9.0, 9.0]], vec![[-9.0, 2.0], [-3.0, 2.0], [-3.0, 8.0]], vec![[4.0, 30.0], [8.0, 30.0], [8.0, 40.0]]] {
            assert!(cover(vec![shape(corners.clone())], [20.0, 20.0], 1.0).iter().all(|c| *c == 0), "{corners:?}");
        }
    }

    #[test]
    fn a_soft_disc_fades_evenly() {
        let c = cover(vec![Item::Soft { at: [10.0, 10.0, 90.0, 90.0], soft: 6.0, paint: (WHITE.0, 0.6) }], [100.0, 100.0], 1.0);
        let along: Vec<u8> = (50..100).map(|x| c[50 * 100 + x]).collect();
        assert_eq!((along[0], along[20]), (153, 153));
        assert!(along[39].abs_diff(79) <= 5 && along[40].abs_diff(74) <= 5, "half at the edge: {along:?}");
        assert!(along.windows(2).all(|w| w[0] >= w[1] && w[0] - w[1] < 12), "{along:?}");
        assert!([0.0f32, 0.5, 1.0, 2.0, 2.99].iter().zip([0.5, 0.6915, 0.8413, 0.9772, 0.9986]).all(|(x, want)| (normal(*x) - want).abs() < 0.0005 && (normal(-x) - 1.0 + want).abs() < 0.0005));
    }

    #[test]
    fn only_what_comes_after_it_throws_the_shadow() {
        let block = |x: f32| Item::Slab { at: [x, 10.0, x + 8.0, 30.0], lean: [0.0; 2], paint: [WHITE; 2] };
        let of = |items: Vec<Item>| { let panel = Panel { items, ..Panel::new(80.0, 41.0) }; raster_see_through(&panel, 1.0) };
        let p = of(vec![block(8.0), Item::Shadow { by: [4.0, 6.0], soft: 2.0, much: 0.5 }, block(50.0)]);
        let at = |x: usize, y: usize| p[y * 80 + x];
        assert_eq!([at(12, 20), at(54, 20)], [[255; 4]; 2], "both are as they were");
        assert_eq!(at(12, 34), [0; 4], "no shadow of the first");
        let dark = at(58, 33);
        assert!(dark[..3] == [0; 3] && dark[3] > 90 && dark[3] <= 128, "{dark:?}");
        assert_eq!([at(54, 4), at(44, 20), at(70, 20)], [[0; 4]; 3], "right of it and below it only");
        // On another panel there is none, and nothing is hurt.
        raster(&Panel { items: vec![Item::Shadow { by: [4.0; 2], soft: 2.0, much: 0.5 }, block(5.0)], ..Panel::new(20.0, 20.0) }, 1.0);
    }

    #[test]
    fn a_picture_with_round_corners() {
        let mut panel = Panel::new(40.0, 40.0);
        panel.fill([0.0, 0.0, 40.0, 40.0], Ink::Rgb([0; 3]));
        panel.items.push(Item::Art { at: [0.0, 0.0, 40.0, 40.0], art: Art::made(8, 8, [252; 3], |_| 255), look: 0.5, round: 8.0 });
        let p = raster(&panel, 1.0);
        assert_eq!([at(&p, 0, 0), at(&p, 39, 39)], [[0; 3]; 2]);
        assert_eq!([at(&p, 20, 0), at(&p, 0, 20), at(&p, 5, 5)], [[252; 3]; 3]);
    }

    #[test]
    fn a_picture_made_smaller_is_the_mean_of_what_is_under_it() {
        let art = Art::of((0..64 * 64).map(|i| if (i + i / 64) % 2 == 0 { [0; 3] } else { [200; 3] }).collect(), 64);
        let mut panel = Panel::new(16.0, 16.0);
        panel.items.push(Item::Art { at: [0.0, 0.0, 16.0, 16.0], art, look: 0.5, round: 0.0 });
        let p = raster(&panel, 1.0);
        assert!(p.pixels.iter().all(|c| *c == [100; 3]), "{:?}", &p.pixels[..4]);
    }

    #[test]
    fn what_reaches_past_the_panel_is_cut() {
        let mut panel = Panel::new(30.0, 20.0);
        panel.fill([-20.0, -20.0, 200.0, 200.0], Ink::White);
        panel.blade([-5.0, 10.0, 90.0, 60.0], Ink::Accent);
        panel.items.push(Item::Cut { from: [-10.0, -4.0], to: [70.0, 44.0], thick: 6.0, ink: Ink::Good });
        panel.text(-8.0, 2.0, "over all edges", Face::Name, 40.0, Ink::Silver);
        assert_eq!(raster(&panel, 1.3).pixels.len(), 39 * 26);
    }

    #[test]
    fn the_last_put_down_is_what_a_click_hits() {
        let mut panel = Panel::new(100.0, 100.0);
        panel.hot = vec![([0.0, 0.0, 100.0, 50.0], 1), ([40.0, 10.0, 60.0, 20.0], 2)];
        assert_eq!(panel.hit(50.0, 15.0), Some(2));
        assert_eq!(panel.hit(10.0, 15.0), Some(1));
        assert_eq!(panel.hit(10.0, 80.0), None);
    }

    #[test]
    fn text_is_drawn_and_ends_where_it_is_told_to() {
        let mut panel = Panel::new(200.0, 30.0);
        panel.right(190.0, 15.0, "60 fps", Face::Strong, 18.0, Ink::Rgb([255, 255, 255]));
        let p = raster(&panel, 1.0);
        let lit: Vec<u32> = (0..200).filter(|&x| (0..30).any(|y| at(&p, x, y)[1] > 200)).collect();
        assert!(lit.first().is_some_and(|&x| x > 120), "{lit:?}");
        assert!(lit.last().is_some_and(|&x| (182..=191).contains(&x)), "{lit:?}");
    }
}
