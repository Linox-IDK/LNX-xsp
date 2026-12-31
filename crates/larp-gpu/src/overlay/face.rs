//! The overlay's text: Windows' own fonts through GDI, each glyph drawn once
//! per size as a map of how much of each pixel it covers. Where a font or a
//! glyph is not there, the overlay's own font ([`super::font`]) stands in.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Gdi::*;

use super::font;

/// A voice of the panels' text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// What is read.
    Body,
    /// What is read first: labels, buttons.
    Strong,
    /// Names: heavy, leaning.
    Name,
    /// The kanji accents. Nothing is drawn where Windows has no such font.
    Kanji,
    /// Plain and even, as on road signs and dials.
    Dial,
}

#[cfg(test)]
const FACES: [Face; 5] = [Face::Body, Face::Strong, Face::Name, Face::Kanji, Face::Dial];

impl Face {
    /// The font's name, weight, and whether it leans.
    fn font(self) -> (&'static str, i32, bool) {
        match self {
            Face::Body => ("Segoe UI", 400, false),
            Face::Strong => ("Segoe UI Semibold", 600, false),
            Face::Name => ("Segoe UI Black", 900, true),
            Face::Kanji => ("Yu Gothic", 700, false),
            Face::Dial => ("Bahnschrift", 400, false),
        }
    }
}

/// A glyph's map has this many columns to a pixel: letters stand where the
/// text's width puts them, to a quarter of a pixel, not each at a whole one.
pub(super) const FINE: usize = 4;

/// A glyph at one size: its map (0 to 64 for each of its fine columns), and
/// where its left top is from the pen on the baseline: `left` in fine columns,
/// `up` in pixels above it.
pub(super) struct Glyph {
    pub width: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub height: u32,
    pub left: i32,
    pub up: i32,
    pub cover: Vec<u8>,
}

/// The size the advances are measured at: text is as wide at every scale.
const MEASURE: u32 = 512;
/// Glyphs kept; past this all are let go.
const KEPT: usize = 6000;

/// GDI objects, each used under [`GDI`]'s lock.
struct Gdi {
    dc: HDC,
    fonts: HashMap<(Face, u32), HFONT>,
    glyphs: HashMap<(Face, u32, char), Option<Arc<Glyph>>>,
    advances: HashMap<(Face, char), f32>,
}
// SAFETY: a memory DC and fonts, used by one thread at a time under the lock.
unsafe impl Send for Gdi {}

static GDI: Mutex<Option<Gdi>> = Mutex::new(None);

const WIDE: MAT2 = MAT2 { eM11: FIXED { fract: 0, value: FINE as i16 }, ..UPRIGHT };
const UPRIGHT: MAT2 = MAT2 {
    eM11: FIXED { fract: 0, value: 1 },
    eM12: FIXED { fract: 0, value: 0 },
    eM21: FIXED { fract: 0, value: 0 },
    eM22: FIXED { fract: 0, value: 1 },
};

impl Gdi {
    fn new() -> Gdi {
        // SAFETY: a memory DC of the screen's kind, kept for the process.
        Gdi { dc: unsafe { CreateCompatibleDC(None) }, fonts: HashMap::new(), glyphs: HashMap::new(), advances: HashMap::new() }
    }

    /// Selects `face` with an em of `px` pixels.
    fn select(&mut self, face: Face, px: u32) {
        let font = *self.fonts.entry((face, px)).or_insert_with(|| {
            let (name, weight, italic) = face.font();
            let mut f = LOGFONTW {
                lfHeight: -(px as i32),
                lfWeight: weight,
                lfItalic: italic.into(),
                lfCharSet: DEFAULT_CHARSET,
                lfOutPrecision: OUT_TT_ONLY_PRECIS,
                lfQuality: ANTIALIASED_QUALITY,
                ..Default::default()
            };
            for (to, from) in f.lfFaceName.iter_mut().zip(name.encode_utf16()) {
                *to = from;
            }
            // SAFETY: a whole LOGFONTW.
            unsafe { CreateFontIndirectW(&f) }
        });
        // SAFETY: the DC and a font of ours, both kept.
        unsafe { SelectObject(self.dc, font.into()) };
    }

    /// Whether the selected font has `c`.
    fn has(&self, c: char) -> bool {
        let mut unit = [0u16; 2];
        if c.encode_utf16(&mut unit).len() != 1 {
            return false;
        }
        let mut index = 0xFFFFu16;
        const MARK_MISSING: u32 = 1;
        // SAFETY: one character in, one index out; the text ends in a zero.
        let n = unsafe { GetGlyphIndicesW(self.dc, windows::core::PCWSTR(unit.as_ptr()), 1, &mut index, MARK_MISSING) };
        n == 1 && index != 0xFFFF
    }

    fn advance(&mut self, face: Face, c: char) -> f32 {
        if let Some(&a) = self.advances.get(&(face, c)) {
            return a;
        }
        self.select(face, MEASURE);
        let mut m = GLYPHMETRICS::default();
        // SAFETY: the metrics alone are asked for.
        let got = self.has(c) && unsafe { GetGlyphOutlineW(self.dc, c as u32, GGO_METRICS, &mut m, 0, None, &UPRIGHT) } != u32::MAX;
        let a = if got { f32::from(m.gmCellIncX) / MEASURE as f32 } else { own_advance(face) };
        self.advances.insert((face, c), a);
        a
    }

    fn glyph(&mut self, face: Face, px: u32, c: char) -> Option<Arc<Glyph>> {
        if let Some(g) = self.glyphs.get(&(face, px, c)) {
            return g.clone();
        }
        self.select(face, px);
        let drawn = if self.has(c) { self.outline(c) } else { own(face, px, c) }.map(Arc::new);
        if self.glyphs.len() >= KEPT {
            self.glyphs.clear();
        }
        self.glyphs.insert((face, px, c), drawn.clone());
        drawn
    }

    /// `c` from the selected font.
    fn outline(&self, c: char) -> Option<Glyph> {
        let mut m = GLYPHMETRICS::default();
        // SAFETY: the size is asked for first, then the map into a buffer of it.
        unsafe {
            let size = GetGlyphOutlineW(self.dc, c as u32, GGO_GRAY8_BITMAP, &mut m, 0, None, &WIDE);
            if size == u32::MAX || size == 0 {
                return None;
            }
            let mut bytes = vec![0u8; size as usize];
            if GetGlyphOutlineW(self.dc, c as u32, GGO_GRAY8_BITMAP, &mut m, size, Some(bytes.as_mut_ptr().cast()), &WIDE) == u32::MAX {
                return None;
            }
            // The map's rows are whole words.
            let pitch = m.gmBlackBoxX.next_multiple_of(4) as usize;
            let width = m.gmBlackBoxX as usize;
            let cover = bytes.chunks(pitch).take(m.gmBlackBoxY as usize).flat_map(|row| row[..width.min(row.len())].iter().copied()).collect::<Vec<_>>();
            (cover.len() == width * m.gmBlackBoxY as usize).then_some(Glyph {
                width: m.gmBlackBoxX,
                height: m.gmBlackBoxY,
                left: m.gmptGlyphOrigin.x,
                up: m.gmptGlyphOrigin.y,
                cover,
            })
        }
    }
}

/// The overlay's own font: an advance, in ems.
fn own_advance(face: Face) -> f32 {
    if face == Face::Kanji { 1.0 } else { 0.6 }
}

/// `c` in the overlay's own font, its capitals as high as the fonts' (0.7 em).
fn own(face: Face, px: u32, c: char) -> Option<Glyph> {
    if c == ' ' || face == Face::Kanji {
        return None;
    }
    let bits = font::glyph(c);
    let (gw, gh) = (bits[0].len(), bits.len());
    // Pixels for one of the font's: fourteen of its rows are a capital.
    let k = px as f32 * 0.7 / 14.0;
    let wide = k * FINE as f32;
    let (width, height) = ((gw as f32 * wide).ceil() as u32, (gh as f32 * k).ceil() as u32);
    let mut cover = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            // Four by four samples.
            let hits = (0..16)
                .filter(|s| {
                    let gx = (x as f32 + (s % 4) as f32 / 4.0 + 0.125) / wide;
                    let gy = (y as f32 + (s / 4) as f32 / 4.0 + 0.125) / k;
                    bits.get(gy as usize).and_then(|r| r.get(gx as usize)).copied().unwrap_or(false)
                })
                .count();
            cover.push((hits * 4) as u8);
        }
    }
    Some(Glyph { width, height, left: (px as f32 * 0.04 * FINE as f32) as i32, up: (14.0 * k).round() as i32, cover })
}

fn with<T>(f: impl FnOnce(&mut Gdi) -> T) -> T {
    let mut held = GDI.lock().unwrap_or_else(|e| e.into_inner());
    f(held.get_or_insert_with(Gdi::new))
}

/// How wide `text` is at `size`, with `track` between characters.
pub fn measure(text: &str, face: Face, size: f32, track: f32) -> f32 {
    with(|g| text.chars().map(|c| g.advance(face, c) * size + track).sum::<f32>()) - if text.is_empty() { 0.0 } else { track }
}

/// `text`, cut with two points where it is wider than `width`.
pub fn cut(text: &str, face: Face, size: f32, width: f32) -> String {
    if measure(text, face, size, 0.0) <= width {
        return text.to_owned();
    }
    let room = width - measure("..", face, size, 0.0);
    let mut out = String::new();
    let mut at = 0.0;
    for c in text.chars() {
        at += with(|g| g.advance(face, c)) * size;
        if at > room {
            break;
        }
        out.push(c);
    }
    out.truncate(out.trim_end().len());
    out + ".."
}

/// The words of `text` in lines no wider than `width`.
pub fn wrap(text: &str, face: Face, size: f32, width: f32) -> Vec<String> {
    let space = measure(" ", face, size, 0.0);
    let mut lines = Vec::new();
    let (mut line, mut at) = (String::new(), 0.0);
    for word in text.split_whitespace() {
        let w = measure(word, face, size, 0.0);
        if !line.is_empty() && at + space + w > width {
            lines.push(std::mem::take(&mut line));
            at = 0.0;
        }
        if !line.is_empty() {
            line.push(' ');
            at += space;
        }
        line.push_str(word);
        at += w;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// `text`'s glyphs at an em of `px` pixels, each with its pen from the text's
/// left in pixels. `track` is in pixels too.
pub(super) fn glyphs(text: &str, face: Face, px: f32, track: f32) -> Vec<(f32, Arc<Glyph>)> {
    with(|g| {
        let mut pen = 0.0;
        let mut out = Vec::new();
        for c in text.chars() {
            if let Some(glyph) = g.glyph(face, px.round().max(1.0) as u32, c) {
                out.push((pen, glyph));
            }
            pen += g.advance(face, c) * px + track;
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wider_text_measures_wider_and_scales_with_the_size() {
        for face in FACES {
            let one = measure("抜", face, 20.0, 0.0);
            assert!(one > 0.0);
            assert!((measure("抜刀", face, 20.0, 0.0) - 2.0 * one).abs() < 0.01 || face != Face::Kanji);
        }
        let small = measure("Shadows", Face::Body, 10.0, 0.0);
        assert!((measure("Shadows", Face::Body, 30.0, 0.0) - 3.0 * small).abs() < 0.01);
        assert_eq!(measure("", Face::Body, 10.0, 3.0), 0.0);
    }

    #[test]
    fn a_cut_text_and_wrapped_lines_fit() {
        let text = "How wide the camera sees, as a part of the game's own: any whole number";
        let cut = cut(text, Face::Body, 15.0, 120.0);
        assert!(cut.ends_with("..") && measure(&cut, Face::Body, 15.0, 0.0) <= 120.0, "{cut}");
        assert_eq!(super::cut("60", Face::Body, 15.0, 120.0), "60");
        let lines = wrap(text, Face::Body, 15.0, 150.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| measure(l, Face::Body, 15.0, 0.0) <= 150.0));
        assert_eq!(lines.join(" "), text);
    }

    #[test]
    fn a_letter_no_font_has_is_still_drawn() {
        let g = own(Face::Body, 16, 'H').expect("our own font");
        assert!(g.cover.iter().any(|&c| c == 64) && g.up > 8);
        assert!(own(Face::Kanji, 16, '刃').is_none(), "no box for a missing accent");
    }
}
