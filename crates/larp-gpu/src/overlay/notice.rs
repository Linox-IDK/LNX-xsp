//! The panels in the middle of the top: how far the shaders being built are,
//! and a warning.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::{Face, Ink, LEAN, Panel, cut, tr};

const WIDTH: f32 = 640.0;
const RIGHT: f32 = WIDTH - 24.0;
/// Where the text starts, right of the kanji.
const TEXT: f32 = 84.0;
/// The bar's blades.
const BLADES: usize = 36;

/// The ground of a notice: the picked colour along its left, the kanji on it.
fn ground(height: f32, kanji: &str, ink: Ink) -> Panel {
    let mut p = Panel::new(WIDTH, height);
    p.items.push(super::Item::Slab { at: [0.0, 0.0, 58.0 - height * LEAN, height], lean: [0.0, height * LEAN], paint: [(ink, 1.0); 2] });
    p.middle(26.0, height / 2.0, kanji, Face::Kanji, 28.0, if ink == Ink::Accent { Ink::OnAccent } else { Ink::Shade(0) });
    p
}

/// `n` with its thousands apart.
pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// How long the `waiting` take at the pace of `seen` (when, and how many were
/// made by then, oldest first): none before there are ten seconds of it.
pub(crate) fn time_left(seen: &VecDeque<(Instant, u64)>, waiting: u64) -> Option<Duration> {
    let (&(from, first), &(to, last)) = (seen.front()?, seen.back()?);
    let over = to.duration_since(from).as_secs_f64();
    let made = last.saturating_sub(first);
    (over >= 10.0 && made > 0).then(|| Duration::from_secs_f64(waiting as f64 * over / made as f64))
}

fn said_left(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    if minutes <= 1 { tr("less than a minute left").to_owned() } else { tr("about {} min left").replacen("{}", &minutes.to_string(), 1) }
}

/// The shaders being built: `made` of `of`, how long it still takes where
/// that is known, and whether the title waits for it at its menu.
pub(crate) fn progress(made: u64, of: u64, left: Option<Duration>, held: bool) -> Panel {
    let mut p = ground(if held { 122.0 } else { 96.0 }, "抜", Ink::Accent);
    p.text(TEXT, 27.0, tr("Building shaders").to_uppercase(), Face::Name, 21.0, Ink::White);
    let share = if of == 0 { 1.0 } else { made as f32 / of as f32 };
    p.right(RIGHT, 27.0, format!("{}%", (share * 100.0) as u32), Face::Name, 23.0, Ink::White);
    // One blade for each part; the one being drawn is lit in part.
    let step = (RIGHT - TEXT) / BLADES as f32;
    for i in 0..BLADES {
        let x = TEXT + i as f32 * step;
        let lit = (share * BLADES as f32 - i as f32).clamp(0.0, 1.0);
        let at = |to: f32| [x, 45.0, x + to, 58.0];
        p.items.push(super::Item::Slab { at: at(step - 4.0), lean: [13.0 * LEAN; 2], paint: [(Ink::Shade(30), 1.0); 2] });
        if lit > 0.0 {
            p.items.push(super::Item::Slab { at: at((step - 4.0) * lit), lean: [13.0 * LEAN; 2], paint: [(Ink::Accent, 1.0); 2] });
        }
    }
    p.text(TEXT, 77.0, format!("{} / {}", grouped(made), grouped(of)), Face::Strong, 17.0, Ink::Silver);
    let after = if made >= of { Some(tr("Almost done").to_owned()) } else { left.map(said_left) };
    if let Some(after) = after {
        p.right(RIGHT, 77.0, after, Face::Body, 17.0, Ink::Dim);
    }
    if held {
        let line = cut(tr("The menu answers when this is done."), Face::Body, 16.0, RIGHT - TEXT);
        p.text(TEXT, 102.0, line, Face::Body, 16.0, Ink::Dim);
    }
    p
}

/// A warning: what is wrong, and what to do about it.
pub(crate) fn warning(what: &str, then: &str) -> Panel {
    let mut p = ground(80.0, "封", Ink::Wait);
    p.text(TEXT, 28.0, cut(what, Face::Strong, 20.0, RIGHT - TEXT), Face::Strong, 20.0, Ink::White);
    p.text(TEXT, 54.0, cut(then, Face::Body, 17.0, RIGHT - TEXT), Face::Body, 17.0, Ink::Silver);
    p
}

/// The width a notice's line has.
#[cfg(test)]
pub(crate) fn room() -> f32 {
    RIGHT - TEXT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{Item, LANGUAGES, measure, tr_in};

    #[test]
    fn the_time_left_follows_the_pace() {
        let t = Instant::now();
        let seen = |s: u64, made| VecDeque::from([(t, 1000), (t + Duration::from_secs(s), made)]);
        assert_eq!(time_left(&seen(20, 3000), 6000), Some(Duration::from_secs(60)));
        assert_eq!(time_left(&seen(4, 3000), 6000), None, "too early to say");
        assert_eq!(time_left(&seen(20, 1000), 6000), None, "nothing made");
        assert_eq!(time_left(&VecDeque::new(), 6000), None);
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!([0, 999, 1000, 94261, 1_234_567].map(grouped), ["0", "999", "1 000", "94 261", "1 234 567"]);
    }

    #[test]
    fn the_progress_never_says_all_before_it_is() {
        let says = |p: &Panel, t: &str| p.items.iter().any(|i| matches!(i, Item::Text { text, .. } if text == t));
        assert!(says(&progress(95_390, 95_391, None, true), "99%"));
        assert!(says(&progress(95_391, 95_391, None, true), "100%"));
        assert!(says(&progress(94_261, 95_391, None, true), "94 261 / 95 391"));
        assert!(says(&progress(0, 0, None, false), "100%"));
    }

    #[test]
    fn the_lines_fit_in_every_language() {
        for lang in 0..LANGUAGES {
            let title = measure(&tr_in(lang, "Building shaders").to_uppercase(), Face::Name, 21.0, 0.0);
            assert!(title < RIGHT - TEXT - 80.0, "language {lang}: the title is {title} wide");
            let held = measure(tr_in(lang, "The menu answers when this is done."), Face::Body, 16.0, 0.0);
            assert!(held <= RIGHT - TEXT, "language {lang}: {held}");
        }
    }

    /// `LNX_PANEL_SHOTS=<folder>`: the notices as bitmaps, to look at.
    #[test]
    fn shots() {
        let Some(to) = std::env::var_os("LNX_PANEL_SHOTS").map(std::path::PathBuf::from) else { return };
        let left = Some(Duration::from_secs(400));
        for (name, p) in [
            ("progress", progress(94_261, 95_391, Some(Duration::from_secs(20)), true)),
            ("progress-early", progress(12_400, 95_391, left, true)),
            ("progress-in-play", progress(8, 24, None, false)),
            ("warning", warning("Windows is almost out of memory: 812 MB left.", "The limit is RAM plus page file: close programs or enlarge it.")),
        ] {
            crate::overlay::save_bitmap(&p, 0.75, &to.join(format!("{name}.bmp")));
        }
    }
}
