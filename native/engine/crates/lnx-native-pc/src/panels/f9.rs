//! How the game runs, as LNX-xsp's own engine shows it (F9): the whole panel, the rates alone, nothing. `LNX_NATIVE_F9=0` has this engine's own counter
//! (F3) back. The numbers and when they are taken are that counter's ([`super::f3`]); the drawing is our engine's (`lnx-native-ours`).
use lnx_native_ours::{self as ours, GRAPH, local_hitches};

use super::Pane;
use super::figures::Figures;
use crate::{render, system};

/// The colours our panel has for what lies in the card's memory, each with its name there.
const FILES: (&str, [u8; 3]) = ("streamed textures", [86, 156, 255]);
const LATER: (&str, [u8; 3]) = ("textures kept for later", [80, 214, 214]);
const FREE: (&str, [u8; 3]) = ("reserved, empty", [112, 132, 162]);
const DRAWN: (&str, [u8; 3]) = ("texture objects", [255, 146, 72]);
const BUFFERS: (&str, [u8; 3]) = ("title memory copies", [96, 206, 124]);
const RAYS: (&str, [u8; 3]) = ("ray tracing", [255, 98, 124]);

/// The slowest hundredth and thousandth of these times, each as the mean of those frames, and the longest; none before there are enough of them.
fn slowest(times: &[f32]) -> Option<[f32; 3]> {
    const LEAST: usize = 100;
    let mut times = times.to_vec();
    times.sort_by(|a, b| b.total_cmp(a));
    let low = |share: f32| {
        let n = ((times.len() as f32 * share).ceil() as usize).max(1);
        times[..n].iter().sum::<f32>() / n as f32
    };
    (times.len() >= LEAST).then(|| [low(0.01), low(0.001), times[0]])
}

/// What generates pictures and what the upscaler is, for the head and the rows.
fn rates(now: &Figures) -> (Option<(f32, f32)>, Option<f64>) {
    let rate = now.frame.filter(|&ms| ms > 0.0).map(|ms| (1000.0 / ms, ms));
    let each = render::figures::runs().each;
    // (Whoever gives the window its pictures itself is not counted here: so many to each frame, then.)
    let shown = rate.filter(|_| each > 0).map(|(fps, _)| render::frames::with_generated().map_or(f64::from(fps) * f64::from(each + 1), f64::from));
    (rate, shown)
}

fn said(now: &Figures, picture: [u32; 2]) -> ours::Figures {
    let minute = render::frames::last_minute();
    let (made, runs, kept) = (render::figures::made(picture), render::figures::runs(), render::figures::kept());
    let (rate, shown) = rates(now);
    let slowest = slowest(&minute);
    let mut pools: Vec<_> = [(FILES, kept.files), (LATER, kept.later), (FREE, kept.free), (DRAWN, kept.drawn), (BUFFERS, kept.buffers), (RAYS, render::figures::for_rays())]
        .into_iter()
        .filter(|(_, bytes)| *bytes > 0)
        .map(|((name, colour), bytes)| (name, bytes, colour))
        .collect();
    pools.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
    ours::Figures {
        name: "LNX-NATIVE".to_owned(),
        rate,
        shown,
        times: now.last[now.last.len().saturating_sub(GRAPH)..].to_vec(),
        slowest,
        hitches: slowest.map_or(0, |_| local_hitches(&minute.into())),
        card: now.card.map(|busy| (busy, None)),
        cpu: now.processor.map(|[game, _]| game),
        waits: (runs.asked > 0 && runs.each == 0).then(render::generate::status),
        upscaler: made.upscaler.map(|(name, _)| format!("{name} {:.0}%", runs.part * 100.0)),
        commit: now.memory.map_or(0, |[game, _]| game),
        video: render::figures::memory().map(|[[used, budget], [shared, shared_budget]]| ([budget, used], [shared_budget, shared], None)),
        idle: None,
        pools,
        pipelines: (render::figures::counted().pipelines, None, now.waiting),
    }
}

/// The panel for a picture so large, in its upper left corner; none where there is no room for it.
pub(super) fn paint(now: &Figures, whole: bool, picture: [u32; 2]) -> Option<Pane> {
    let panel = if whole {
        ours::figures(&said(now, picture))
    } else {
        let (rate, shown) = rates(now);
        ours::rates(rate.map(|r| r.0), shown.map(Some))
    };
    place(&panel, picture)
}

/// As our engine has it: as large as text is on this screen, a little from both edges.
fn place(panel: &ours::overlay::Panel, picture: [u32; 2]) -> Option<Pane> {
    let shown = system::window::inside().map_or(picture[1], |[_, height]| height);
    let (inset, scale) = ours::overlay::corner(panel, picture, system::window::dpi(), shown)?;
    let drawn = ours::drawn(panel, scale);
    (0..2).all(|i| drawn.size[i] + inset <= picture[i]).then(|| Pane::new([inset; 2], drawn.size, drawn.texels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slowest_frames_are_their_mean_and_wait_for_enough_of_them() {
        let mut times = vec![10.0; 199];
        assert_eq!(slowest(&times[..99]), None);
        times.push(90.0);
        assert_eq!(slowest(&times), Some([50.0, 90.0, 90.0]));
    }

    #[test]
    fn the_panel_lies_within_the_picture_whatever_its_size() {
        let now = Figures { frame: Some(16.0), last: vec![16.0; 200], card: Some(97.0), processor: Some([30.0, 40.0]), memory: Some([8 << 30, 9 << 30]), waiting: 12, ..Figures::default() };
        for picture in [[1280, 720], [1920, 1080], [3840, 2160], [3440, 1440]] {
            for whole in [true, false] {
                let pane = paint(&now, whole, picture).unwrap();
                assert_eq!(pane.texels.len(), (pane.size[0] * pane.size[1]) as usize);
                assert!((0..2).all(|i| pane.at[i] + pane.size[i] <= picture[i]), "{picture:?}: {:?} at {:?}", pane.size, pane.at);
                assert!(pane.texels.iter().all(|t| t >> 24 == 255));
            }
        }
        assert!(paint(&now, true, [60, 40]).is_none());
    }
}
