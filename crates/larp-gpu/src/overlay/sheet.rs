//! What the performance panel says and how it is drawn, from plain numbers: this engine's ([`super::perf`]) and the second engine's
//! (`native/engine/crates/lnx-native-ours`, which has this file too).

use super::notice::grouped;
use super::{Face, Ink, Item, LEAN, Panel, cut, measure, tr};

/// The panel's width, its margin, and its right edge's place.
const WIDTH: f32 = 372.0;
const LEFT: f32 = 20.0;
const RIGHT: f32 = WIDTH - 20.0;
/// The size of a row's text and the row's height.
const TEXT: f32 = 17.0;
const ROW: f32 = 22.0;
/// The graph's bars, one for each frame, and its height.
pub const GRAPH: usize = 111;
const TALL: f32 = 44.0;

/// A panel being filled from the top down.
struct Sheet {
    panel: Panel,
    y: f32,
}

impl Sheet {
    /// The middle of the next row, which is taken.
    fn row(&mut self) -> f32 {
        self.y += ROW;
        self.y - ROW / 2.0
    }

    /// A row of a label at the left and its value at the right.
    fn line(&mut self, label: &str, value: impl Into<String>, ink: Ink) {
        self.named(tr(label), Ink::Dim, value, ink);
    }

    fn named(&mut self, label: &str, of: Ink, value: impl Into<String>, ink: Ink) {
        let y = self.row();
        let value = value.into();
        let room = RIGHT - LEFT - 8.0 - measure(&value, Face::Strong, TEXT, 0.0);
        self.panel.text(LEFT, y, cut(label, Face::Body, TEXT, room), Face::Body, TEXT, of);
        self.panel.right(RIGHT, y, value, Face::Strong, TEXT, ink);
    }

    /// The start of a part: its name, and a line from there on.
    fn part(&mut self, name: &str) {
        self.y += 8.0;
        let y = self.row();
        let name = tr(name);
        self.panel.blade([LEFT, y - 5.0, LEFT + 8.0, y + 5.0], Ink::Accent);
        self.panel.heading(LEFT + 14.0, y, name, 12.5, Ink::Muted);
        let from = LEFT + 26.0 + measure(&name.to_uppercase(), Face::Strong, 12.5, 2.0);
        self.panel.fill([from, y, RIGHT, y + 1.0], Ink::Shade(26));
    }

    /// A bar across: the parts laid on it from the left (each's share of
    /// it, and its colour), and a light mark at `mark`.
    fn meter(&mut self, parts: &[(f32, Ink)], mark: f32, thick: f32) {
        let along = |share: f32| LEFT + (RIGHT - LEFT) * share.clamp(0.0, 1.0);
        let (top, bottom) = (self.y + 1.0, self.y + 1.0 + thick);
        self.panel.fill([LEFT, top, RIGHT, bottom], Ink::Shade(26));
        let mut at = 0.0;
        for &(share, ink) in parts {
            self.panel.fill([along(at), top, along(at + share), bottom], ink);
            at += share;
        }
        let x = along(mark).min(RIGHT - 2.0);
        self.panel.fill([x, top - 2.0, x + 2.0, bottom + 2.0], Ink::White);
        self.y += thick + 4.0;
    }
}

/// A frame time as the rate it makes and itself, the time with a decimal
/// under 100 ms.
fn rate_and_time(ms: f32) -> String {
    let time = if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") };
    format!("{:.0} fps   {time} ms", 1000.0 / ms.max(0.001))
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 30)
}

/// A size as the pools' rows give it: GB with a decimal from 1 GB on,
/// else MB.
fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
}

/// The rate frame generation presents at, in the head.
const GENERATED: Ink = Ink::Good;

/// The free space of the layer's heaps, what is under [`ROW_LEAST`]
/// together, and the card's memory no pool names.
pub const FREE: [u8; 3] = [112, 132, 162];
const OTHER: [u8; 3] = [136, 140, 150];
const UNNAMED: [u8; 3] = [84, 92, 110];

/// A pool with less than this on the card has no row of its own.
const ROW_LEAST: u64 = 64 << 20;

/// What the whole panel says, read before it is drawn.
pub struct Figures {
    /// Whose numbers these are, at the head.
    pub name: String,
    /// The last second's rate, and a frame's time; the rate shown while
    /// frame generation runs.
    pub rate: Option<(f32, f32)>,
    pub shown: Option<f64>,
    /// The last frames' times, oldest first.
    pub times: Vec<f32>,
    /// The last minute's: the slowest hundredth and thousandth, each as
    /// the mean of those frames' times (at least one frame), the longest,
    /// and the hitches.
    pub slowest: Option<[f32; 3]>,
    pub hitches: usize,
    /// The card's busy percent and the MB a frame copies, where that is counted; the game's
    /// share of the processor's cores.
    pub card: Option<(f32, Option<f32>)>,
    pub cpu: Option<f32>,
    /// While DLSS frame generation waits (`crate::dlssfg::off_reason`), what for.
    pub waits: Option<String>,
    pub upscaler: Option<String>,
    /// The process's committed private memory, labelled Commit: it counts
    /// pages committed whether in the PC's physical memory or not, so it
    /// reads above the resident figure (`crate::host::private_bytes`: one
    /// counter, no walk of the working set on the present thread).
    pub commit: u64,
    /// The card's own memory and the PC's shared with it, each budget and
    /// use, and what the layer aims to stay under (`crate::cardmem`), if it does.
    pub video: Option<([u64; 2], [u64; 2], Option<u64>)>,
    /// Of the card's memory: idle for over half a minute, and not known (`crate::vramfull`).
    pub idle: Option<[u64; 2]>,
    /// The card's memory by the layer's pools, and the free space of its
    /// heaps, largest first.
    pub pools: Vec<(&'static str, u64, [u8; 3])>,
    /// Host pipelines made and loaded so far, being made now (where that is
    /// known), and waiting (the last holds those being made too).
    pub pipelines: (u64, Option<u64>, u64),
}

/// The rate alone, and beside it the one shown with frame generation's
/// frames (none known yet: a dash).
pub fn compact(rate: Option<f32>, generated: Option<Option<f64>>) -> Panel {
    let text = rate.map_or_else(|| "-".to_owned(), |r| format!("{r:.0}"));
    let mut p = Panel::new(0.0, 46.0);
    p.fill([0.0, 0.0, 5.0, 46.0], Ink::Accent);
    let mut x = 18.0;
    let mut put = |p: &mut Panel, text: &str, ink: Ink, unit: &str| {
        p.text(x, 23.0, text, Face::Name, 27.0, ink);
        // No narrower than two digits: the panel does not jump about.
        x += measure(text, Face::Name, 27.0, 0.0).max(measure("00", Face::Name, 27.0, 0.0)) + 7.0;
        p.text(x, 26.0, unit, Face::Strong, 15.0, Ink::Dim);
        x += measure(unit, Face::Strong, 15.0, 0.0) + 18.0;
    };
    put(&mut p, &text, Ink::White, "FPS");
    if let Some(shown) = generated {
        put(&mut p, &shown.map_or_else(|| "-".to_owned(), |s| format!("{s:.0}")), GENERATED, "FG FPS");
    }
    p.width = x;
    p
}

pub fn whole(f: &Figures) -> Panel {
    let mut s = Sheet { panel: Panel::new(WIDTH, 0.0), y: 76.0 };
    // The rate, large, on a blade of the picked colour.
    s.panel.items.push(Item::Slab { at: [0.0, 0.0, 128.0, 66.0], lean: [0.0, 66.0 * LEAN], paint: [(Ink::Accent, 1.0); 2] });
    s.panel.fill([0.0, 66.0, WIDTH, 67.0], Ink::Accent);
    let rate = f.rate.map_or_else(|| "-".to_owned(), |r| format!("{:.0}", r.0));
    s.panel.middle(68.0, 33.0, rate, Face::Name, 44.0, Ink::OnAccent);
    s.panel.text(158.0, 22.0, "FPS", Face::Name, 18.0, Ink::White);
    if let Some(shown) = f.shown {
        s.panel.text(158.0, 47.0, format!("FG {shown:.0}"), Face::Strong, 18.0, GENERATED);
    }
    if let Some((_, ms)) = f.rate {
        s.panel.right(RIGHT, 22.0, format!("{ms:.1} ms"), Face::Strong, 18.0, Ink::White);
    }
    s.panel.right(RIGHT, 47.0, f.name.as_str(), Face::Body, 14.0, Ink::Muted);
    // The frames' times, a bar each, the top of the graph the
    // longest (at least 33.3 ms, a frame at 30 fps); one more than
    // half again as long as the median is a hitch.
    let mut sorted = f.times.clone();
    sorted.sort_by(f32::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let top = sorted.last().copied().unwrap_or(0.0).max(1000.0 / 30.0);
    let base = s.y + TALL;
    s.panel.fill([LEFT, base, RIGHT, base + 1.0], Ink::Shade(34));
    let from = RIGHT - 3.0 * f.times.len() as f32;
    for (i, &ms) in f.times.iter().enumerate() {
        let x = from + 3.0 * i as f32;
        let ink = if ms > 1.5 * median { Ink::Accent } else { Ink::Muted };
        s.panel.fill([x, base - (ms / top).clamp(0.02, 1.0) * TALL, x + 2.0, base], ink);
    }
    s.y = base + 6.0;
    let slow = f.slowest.map(|times| times.map(rate_and_time));
    for (i, (label, ink)) in [("1% low", Ink::White), ("0.1% low", Ink::White), ("longest", Ink::Dim)].into_iter().enumerate() {
        s.line(label, slow.as_ref().map_or("-", |t| &t[i]), ink);
    }
    if slow.is_some() {
        let ink = if f.hitches > 10 { Ink::Bad } else if f.hitches > 0 { Ink::Wait } else { Ink::White };
        s.line("hitches /min", f.hitches.to_string(), ink);
    }

    s.part("Load");
    if let Some((busy, copied)) = f.card {
        s.line("GPU", copied.map_or_else(|| format!("{busy:.0}%"), |copied| format!("{busy:.0}%   {copied:.0} {}", tr("MB/frame"))), Ink::White);
    }
    // With the card's, which side limits.
    if let Some(cpu) = f.cpu {
        s.line("CPU (game)", format!("{cpu:.0}%"), Ink::White);
        if let Some((busy, _)) = f.card {
            let limit = if busy >= 95.0 { "GPU" } else if busy < 80.0 { "CPU / sync" } else { "-" };
            s.line("limited by", tr(limit), Ink::Dim);
        }
    }
    if let Some(upscaler) = &f.upscaler {
        s.line("upscaler", upscaler, Ink::White);
    }
    if let Some(why) = &f.waits {
        s.line("FG off", format!("{} {why}", tr("waiting:")), Ink::Dim);
    }
    let (there, making, waiting) = f.pipelines;
    s.line("pipelines", grouped(there), Ink::White);
    if waiting > 0 {
        let text = making.map_or_else(|| grouped(waiting), |making| {
            tr("{} now, {} queued").replacen("{}", &making.to_string(), 1).replacen("{}", &grouped(waiting.saturating_sub(making)), 1)
        });
        s.line("compiling", text, Ink::Wait);
    }

    s.part("Memory");
    s.line("RAM (commit)", format!("{:.1} GB", gb(f.commit)), Ink::White);
    if let Some(([budget, used], [shared_budget, shared], target)) = f.video {
        let over = |used: u64, budget: u64| if used > budget { Ink::Bad } else { Ink::White };
        // Used, then what the layer aims for and what Windows gives the game.
        s.line("VRAM used", format!("{:.1} GB", gb(used)), over(used, budget));
        match target {
            Some(target) => s.line("aim / budget", format!("{:.1} / {:.1} GB", gb(target), gb(budget)), Ink::Dim),
            None => s.line("budget", format!("{:.1} GB", gb(budget)), Ink::Dim),
        }
        if let Some([idle, unknown]) = f.idle {
            s.line("Idle memory", size(idle), Ink::White);
            s.line("Unknown Bytes", size(unknown), Ink::White);
        }
        memory(&mut s, budget, used, &f.pools);
        if shared >= 1 << 29 {
            s.line("shared", format!("{:.1} / {:.1} GB", gb(shared), gb(shared_budget)), over(shared, shared_budget));
        }
        // LNX-xsp: past the budget, by how much, and what helps: Windows
        // then moves memory to the PC's RAM, the stutters and low 1% lows.
        if used > budget {
            s.y += 6.0;
            let top = s.y;
            s.panel.fill([0.0, top, WIDTH, top + 2.0 * ROW + 6.0], Ink::Rgb([74, 14, 22]));
            s.y += 3.0;
            s.named(tr("OVER BUDGET BY"), Ink::White, format!("{:.1} GB", gb(used - budget)), Ink::White);
            s.named(tr("lower textures or res"), Ink::Silver, "", Ink::White);
        }
    }
    s.panel.height = s.y + 14.0;
    s.panel
}

/// The card's memory by the layer's pools: a bar of them stacked, largest
/// first, and the memory no pool names after them, on a scale whose whole
/// width is the larger of `budget` and `used` (or of what the pools hold),
/// with a mark at the budget; then, largest first, a row for each of
/// [`ROW_LEAST`] or more, and the smaller ones, whatever they are, in one.
fn memory(s: &mut Sheet, budget: u64, used: u64, pools: &[(&'static str, u64, [u8; 3])]) {
    let named: u64 = pools.iter().map(|p| p.1).sum();
    let unnamed = used.saturating_sub(named);
    let scale = budget.max(used).max(named).max(1);
    let share = |bytes: u64| (bytes as f64 / scale as f64) as f32;
    let mut stacked: Vec<_> = pools.iter().map(|&(_, bytes, c)| (share(bytes), Ink::Rgb(c))).collect();
    stacked.push((share(unnamed), Ink::Rgb(UNNAMED)));
    s.y += 4.0;
    s.meter(&stacked, share(budget), 8.0);
    s.y += 4.0;
    let mut parts = pools.to_vec();
    if unnamed > 0 {
        let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
        parts.insert(at, ("driver, DLSS, other", unnamed, UNNAMED));
    }
    let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
    parts.retain(|p| p.1 >= ROW_LEAST);
    if small > 0 {
        parts.push(("the smaller ones", small, OTHER));
    }
    for (name, bytes, c) in parts {
        let y = s.row();
        s.panel.blade([LEFT, y - 5.0, LEFT + 10.0, y + 5.0], Ink::Rgb(c));
        s.panel.text(LEFT + 17.0, y, cut(tr(name), Face::Body, 16.0, 230.0), Face::Body, 16.0, Ink::Silver);
        s.panel.right(RIGHT, y, size(bytes), Face::Body, 16.0, Ink::Silver);
    }
}

/// Frames over twice the mean of the 8 frames before them (LNX-xsp).
pub fn local_hitches(frames: &std::collections::VecDeque<f32>) -> usize {
    const BEFORE: usize = 8;
    let mut sum = 0.0f32;
    let mut count = 0;
    for (i, &ms) in frames.iter().enumerate() {
        if i >= BEFORE {
            if ms > 2.0 * sum / BEFORE as f32 {
                count += 1;
            }
            sum -= frames[i - BEFORE];
        }
        sum += ms;
    }
    count
}

#[cfg(test)]
mod hitch_tests {
    use super::*;

    #[test]
    fn a_change_of_pace_is_not_a_hitch() {
        let mut f: std::collections::VecDeque<f32> = std::iter::repeat_n(8.3, 600).collect();
        f.extend(std::iter::repeat_n(33.3, 1200));
        let at_change = local_hitches(&f);
        assert!(at_change <= 3, "a change of pace: a few frames, not {at_change}");
        f.push_back(150.0);
        f.extend(std::iter::repeat_n(33.3, 20));
        assert_eq!(local_hitches(&f), at_change + 1, "a real spike counts");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(used: u64) -> Figures {
        let mb = |n: u64| n << 20;
        Figures {
            name: "LNX-XSP".into(),
            rate: Some((61.4, 16.3)),
            shown: Some(121.0),
            times: (0..GRAPH).map(|i| if i % 37 == 5 { 41.0 } else { 15.0 + (i % 5) as f32 }).collect(),
            slowest: Some([24.1, 38.0, 112.0]),
            hitches: 3,
            card: Some((97.0, Some(12.0))),
            cpu: Some(38.0),
            waits: None,
            upscaler: Some("DLSS 67%".into()),
            commit: mb(14_200),
            video: Some(([mb(7200), mb(used)], [mb(16_000), mb(700)], Some(mb(6900)))),
            idle: None,
            pools: vec![("streamed", mb(2900), [86, 156, 255]), ("textures", mb(1500), [255, 146, 72]), ("geometry", mb(800), [184, 124, 255]), ("upload", mb(20), [1, 2, 3])],
            pipelines: (95_391, Some(4), 1130),
        }
    }

    fn texts(p: &Panel) -> Vec<&str> {
        p.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect()
    }

    #[test]
    fn the_panel_says_every_figure() {
        let p = whole(&sample(6400));
        let says = texts(&p);
        for want in ["61", "FG 121", "16.3 ms", "3", "97%   12 MB/frame", "38%", "DLSS 67%", "13.9 GB", "6.2 GB", "6.7 / 7.0 GB", "95 391", "4 now, 1 126 queued"] {
            assert!(says.contains(&want), "{want} in {says:?}");
        }
        assert!(!says.contains(&"OVER BUDGET BY"));
        assert!(texts(&whole(&sample(7700))).contains(&"0.5 GB"), "how far over");
    }

    #[test]
    fn a_panel_of_the_first_moment_is_drawn_too() {
        let mut f = sample(100);
        (f.rate, f.shown, f.slowest, f.card, f.cpu, f.video) = (None, None, None, None, None, None);
        f.times.clear();
        assert!(texts(&whole(&f)).contains(&"-"));
        assert!(texts(&compact(None, Some(None))).contains(&"FG FPS"));
        assert!(!texts(&compact(Some(60.0), None)).contains(&"FG FPS"));
    }

    /// `LNX_PANEL_SHOTS=<folder>`: the panel as bitmaps, to look at.
    #[test]
    fn shots() {
        let Some(to) = std::env::var_os("LNX_PANEL_SHOTS").map(std::path::PathBuf::from) else { return };
        crate::overlay::save_bitmap(&whole(&sample(6400)), 0.75, &to.join("f9.bmp"));
        crate::overlay::save_bitmap(&whole(&sample(7700)), 1.5, &to.join("f9-over.bmp"));
        crate::overlay::save_bitmap(&compact(Some(61.0), Some(Some(121.0))), 0.75, &to.join("f9-compact.bmp"));
    }
}
