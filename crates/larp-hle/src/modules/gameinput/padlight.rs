//! The light bar's colour over time, for the pads that have one: the title sets a colour at once,
//! the bar goes to it in a short eased fade. Colours that follow each other fast (flashing lights)
//! fade fast, a change after a calm time takes longer. `LARP_PAD_LIGHT_FADE=0`: no fade.
//!
//! Only sums on the pad thread's own tick: nothing waits, and between two colours nothing is sent.

use std::time::{Duration, Instant};

pub(super) type Rgb = [u8; 3];

/// The fade of colours that follow each other fast, and of a change after a calm time.
const SHORTEST: Duration = Duration::from_millis(200);
const LONGEST: Duration = Duration::from_millis(700);
/// The least time between two colours sent in a fade: 50 a second, few enough for Bluetooth.
const STEP: Duration = Duration::from_millis(20);

/// `LARP_PAD_LIGHT_FADE=0` turns the fades off.
pub(super) fn fades() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("LARP_PAD_LIGHT_FADE").map_or(true, |v| v.trim() != "0")
    });
    *ON
}

/// How long the fade to a new colour takes, `since` the colour before it was asked for: half that
/// time, so that a flash still reaches its colour. The first colour counts as calm.
fn length(since: Option<Duration>) -> Duration {
    since.map_or(LONGEST, |since| (since / 2).clamp(SHORTEST, LONGEST))
}

/// The colour at `t` (0 to 1) of the way, easing out: most of the change comes first, so a flash
/// stays quick, and a colour the title moves a little every frame is followed closely.
fn mix(from: Rgb, to: Rgb, t: f32) -> Rgb {
    let left = 1.0 - t.clamp(0.0, 1.0);
    let eased = 1.0 - left * left * left;
    std::array::from_fn(|i| {
        let (from, to) = (f32::from(from[i]), f32::from(to[i]));
        (from + (to - from) * eased).round() as u8
    })
}

/// A fade under way.
struct Fade {
    from: Rgb,
    start: Instant,
    length: Duration,
}

/// One pad's light bar.
pub(super) struct Light {
    /// What the bar shows: the last colour sent; `None`: not known.
    shown: Option<Rgb>,
    /// The title's colour, and when it was asked for.
    target: Option<(Rgb, Instant)>,
    fade: Option<Fade>,
    sent: Option<Instant>,
}

impl Light {
    /// A bar that shows `shown`.
    pub(super) fn new(shown: Option<Rgb>) -> Light {
        Light { shown, target: None, fade: None, sent: None }
    }

    /// The colour to send now, if any, with the title asking for `wanted` (`None`: nothing yet,
    /// the bar stays as it is).
    pub(super) fn step(&mut self, wanted: Option<Rgb>, now: Instant, fade: bool) -> Option<Rgb> {
        let wanted = wanted?;
        if self.target.is_none_or(|(target, _)| target != wanted) {
            let since = self.target.map(|(_, at)| now.saturating_duration_since(at));
            // A change in the middle of a fade goes on from the colour on the bar.
            self.fade = self
                .shown
                .filter(|_| fade)
                .map(|from| Fade { from, start: now, length: length(since) });
            self.target = Some((wanted, now));
        }
        let colour = match &self.fade {
            Some(fade) => {
                if self.sent.is_some_and(|sent| now.saturating_duration_since(sent) < STEP) {
                    return None;
                }
                let gone = now.saturating_duration_since(fade.start);
                let colour = mix(fade.from, wanted, gone.as_secs_f32() / fade.length.as_secs_f32());
                if gone >= fade.length {
                    self.fade = None;
                }
                colour
            }
            None => wanted,
        };
        if self.shown == Some(colour) {
            return None;
        }
        self.shown = Some(colour);
        self.sent = Some(now);
        Some(colour)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [255, 0, 0];
    const BLUE: Rgb = [0, 0, 255];

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Ticks once a millisecond for `time`; what was sent, and when.
    fn run(light: &mut Light, wanted: Rgb, from: Instant, time: u64) -> Vec<(u64, Rgb)> {
        (0..time)
            .filter_map(|t| Some((t, light.step(Some(wanted), from + ms(t), true)?)))
            .collect()
    }

    #[test]
    fn mix_starts_and_ends_on_the_colours_and_eases_out() {
        assert_eq!(mix(RED, BLUE, 0.0), RED);
        assert_eq!(mix(RED, BLUE, 1.0), BLUE);
        assert_eq!(mix(RED, BLUE, 7.0), BLUE);
        // Half the time, seven eighths of the way.
        assert_eq!(mix(RED, BLUE, 0.5), [32, 0, 223]);
    }

    #[test]
    fn fast_changes_fade_fast_and_calm_ones_slowly() {
        assert_eq!(length(Some(ms(16))), SHORTEST);
        assert_eq!(length(Some(ms(500))), ms(250));
        assert_eq!(length(Some(ms(700))), ms(350));
        assert_eq!(length(Some(ms(60_000))), LONGEST);
        assert_eq!(length(None), LONGEST);
    }

    #[test]
    fn a_fade_moves_one_way_at_a_limited_rate_ends_exact_then_is_silent() {
        let start = Instant::now();
        let mut light = Light::new(Some(RED));
        let sent = run(&mut light, BLUE, start, 2000);
        assert!(sent.len() > 10);
        assert!(sent.windows(2).all(|w| w[1].0 - w[0].0 >= 20));
        assert!(sent.windows(2).all(|w| w[1].1[0] <= w[0].1[0] && w[1].1[2] >= w[0].1[2]));
        let (at, last) = *sent.last().unwrap();
        assert_eq!(last, BLUE);
        assert!(at <= 720);
    }

    #[test]
    fn flashes_nearly_reach_their_colours() {
        let mut now = Instant::now();
        let mut light = Light::new(Some(RED));
        for flash in 0..8 {
            let wanted = if flash % 2 == 0 { BLUE } else { RED };
            let sent = run(&mut light, wanted, now, 250);
            // The first one follows a calm time and is slower.
            if flash > 0 {
                assert_eq!(sent.last().unwrap().1, wanted);
            }
            now += ms(250);
        }
    }

    #[test]
    fn a_change_in_a_fade_goes_on_from_the_colour_shown() {
        let start = Instant::now();
        let mut light = Light::new(Some(RED));
        let sent = run(&mut light, BLUE, start, 100);
        let shown = sent.last().unwrap().1;
        let back = run(&mut light, RED, start + ms(100), 40);
        let step = back.first().unwrap().1;
        assert!(step[0] >= shown[0] && step[0] - shown[0] < 100, "{shown:?} to {step:?}");
    }

    #[test]
    fn without_fades_or_a_known_colour_the_change_is_at_once() {
        let now = Instant::now();
        let mut light = Light::new(Some(RED));
        assert_eq!(light.step(None, now, false), None);
        assert_eq!(light.step(Some(BLUE), now, false), Some(BLUE));
        assert_eq!(light.step(Some(BLUE), now + ms(1), false), None);
        assert_eq!(light.step(Some(RED), now + ms(2), false), Some(RED));
        assert_eq!(Light::new(None).step(Some(BLUE), now, true), Some(BLUE));
    }
}
