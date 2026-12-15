//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};

use crate::modules::gameinput::mnk;
use larp_game::settings::{Page, When};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone, tr, tr_value};

use super::{Pick, QUEUED, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// Not the menu's: F6 switches the `first_person` option, menu open or not.
pub const FIRST_PERSON: u32 = 0x200;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

const COLUMNS: u16 = 76;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 14;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 34;
const WHEN_AT: u16 = 60;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 4;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; PAGES.len()],
    top: [usize; PAGES.len()],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default).
    edit: Option<usize>,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (a refused change).
    note: Option<String>,
    /// GIMZZY: the Keybinds tab is taking a key for this action.
    capture: Option<Capture>,
    /// GIMZZY: the cursor is on the header's Restart button; true once it was pressed and waits
    /// for the second press.
    restart: Option<bool>,
    /// The header button meant by `restart` is Quit, not Restart.
    quit: bool,
    /// GIMZZY: digits typed into the field of view, and the digit keys held at the last poll.
    typed: String,
    typed_held: u16,
}

/// Taking a key: first everything is let go (the Enter that asked), then the first key down is
/// taken, then everything is let go again, so the key does not also steer the menu.
#[derive(Clone, Copy)]
struct Capture {
    action: usize,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Release,
    Armed,
    Taken,
}

/// The share of a poll of a menu waiting for a key: `down` gives the keys and mouse buttons held.
/// True while the menu's actions are to be left alone.
pub fn capture(down: impl FnOnce() -> Vec<u8>) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return false };
    let down = down();
    let Some(mut c) = s.menu.capture.filter(|_| s.menu.open) else {
        s.menu.capture = None;
        return false;
    };
    match c.stage {
        Stage::Release if down.is_empty() => c.stage = Stage::Armed,
        Stage::Armed => {
            if let Some(&vk) = down.first() {
                c.stage = Stage::Taken;
                take_key(s, c.action, vk);
            }
        }
        Stage::Taken if down.is_empty() => {
            s.menu.capture = None;
            show(s);
            return true;
        }
        _ => {}
    }
    s.menu.capture = Some(c);
    if c.stage == Stage::Taken {
        show(s);
    }
    true
}

/// The share of a poll of the number keys (`down`, virtual keys held): while the field of view
/// is being changed, digits and Backspace type its percent. Enter then sets what is shown.
pub fn typed(down: &[u8]) {
    let held = down.iter().fold(0u16, |all, &vk| match vk {
        0x30..=0x39 => all | 1 << (vk - 0x30),
        0x60..=0x69 => all | 1 << (vk - 0x60),
        0x08 => all | 1 << 10,
        _ => all,
    });
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let pressed = held & !s.menu.typed_held;
    s.menu.typed_held = held;
    if pressed == 0 || !s.menu.open || s.menu.edit.is_none() {
        return;
    }
    let page = s.menu.page;
    let list = on_page(s, page);
    let Some(&o) = list.get(s.menu.cursor[page].min(list.len().saturating_sub(1))) else { return };
    if s.opts[o].def.target != larp_game::settings::Target::Fov {
        return;
    }
    for key in 0..=10u8 {
        if pressed & 1 << key == 0 {
            continue;
        }
        if key == 10 {
            s.menu.typed.pop();
        } else {
            if s.menu.typed.len() >= 3 {
                s.menu.typed.clear();
            }
            s.menu.typed.push(char::from(b'0' + key));
        }
    }
    if let Ok(n) = s.menu.typed.parse::<u32>() {
        let set = f64::from(n.clamp(10, 300)) / 100.0;
        s.menu.edit = s.opts[o].def.choices.iter().position(|c| c.value == set).map(|i| i + 1);
        s.menu.note = Some(tr("Typed {}: Enter sets {}%").replacen("{}", &s.menu.typed, 1).replacen("{}", &n.clamp(10, 300).to_string(), 1));
    } else {
        s.menu.note = Some(tr("Type a number from 10 to 300.").to_owned());
    }
    show(s);
}

/// Escape and F10 cancel, Delete unbinds, anything else becomes the action's one key.
fn take_key(s: &mut State, action: usize, vk: u8) {
    let (name, label) = mnk::ACTIONS[action];
    let keys: &[u8] = match vk {
        0x1B | 0x79 => {
            s.menu.note = Some(tr("Not changed.").to_owned());
            return;
        }
        0x2E => &[],
        _ => &[vk],
    };
    let also: Vec<&str> = mnk::ACTIONS
        .iter()
        .filter(|(n, _)| *n != name && keys.first().is_some_and(|k| mnk::bound(n).contains(k)))
        .map(|&(_, l)| l)
        .collect();
    s.menu.note = Some(match mnk::rebind(name, keys) {
        Ok(()) if keys.is_empty() => format!("{label}: no key now."),
        Ok(()) if also.is_empty() => format!("{label}: {}.", mnk::key_name(vk)),
        Ok(()) => format!("{label}: {}. Also used by {}.", mnk::key_name(vk), also.join(", ")),
        Err(e) => format!("Not written: {e}"),
    });
}

/// The rows of the Keybinds tab: each action, and one that puts the shipped keys back.
fn keybind_rows() -> usize {
    if mnk::file().is_some() { mnk::ACTIONS.len() + 1 } else { 0 }
}

fn keybinds_shown(s: &State) -> bool {
    PAGES[s.menu.page] == Page::Keybinds
}

/// The Keybinds tab's share of [`act_on`].
fn act_on_keybinds(s: &mut State, act: u32) {
    let page = s.menu.page;
    let n = keybind_rows();
    let at = s.menu.cursor[page];
    s.menu.note = None;
    if act & UP != 0 && n > 0 {
        s.menu.cursor[page] = (at + n - 1) % n;
    } else if act & DOWN != 0 && n > 0 {
        s.menu.cursor[page] = (at + 1) % n;
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGES.len();
    } else if act & CONFIRM != 0 && n > 0 {
        if at < mnk::ACTIONS.len() {
            s.menu.capture = Some(Capture { action: at, stage: Stage::Release });
        } else {
            s.menu.note = Some(match mnk::reset_bindings() {
                Ok(()) => tr("The shipped keys are back.").to_owned(),
                Err(e) => format!("Not written: {e}"),
            });
        }
    } else if act & BACK != 0 {
        close(s);
    }
    keep_in_view(s);
}

/// The cursor's row stays in view.
fn keep_in_view(s: &mut State) {
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

const PAGES: [Page; 15] = [
    Page::Picture,
    Page::Controls,
    Page::Keybinds,
    Page::Extras,
    Page::Misc,
    Page::Settings,
    Page::Fixes,
    // The second row of tabs: upscaling, then the game's own quality settings.
    Page::Upscaling,
    Page::Shadows,
    Page::Lighting,
    Page::Textures,
    Page::Detail,
    Page::Water,
    Page::RayTracing,
    Page::Engine,
];

/// The first page of the second row of tabs.
const SECOND_ROW: usize = 7;

/// Columns between two tabs.
const TAB_GAP: u16 = 1;

/// The Keybinds tab under the title and the tabs already in `rows`.
fn show_keybinds(s: &State, mut rows: Vec<Row>) {
    let page = s.menu.page;
    let (at, top, n) = (s.menu.cursor[page], s.menu.top[page], keybind_rows());
    let on = n > 0;
    let head = tr(if on { "Keyboard and mouse. Saved to bindings.ini at once." } else { "Mouse and keyboard is off." });
    let mut first = vec![span(LABEL_AT, head, Tone::Dim)];
    if on {
        first.push(span(WHEN_AT + 6, format!("{}/{n}", at + 1), Tone::Dim));
    }
    rows.push(row(Band::Plain, first));
    rows.push(rule());
    for slot in 0..VISIBLE {
        let i = top + slot;
        if i >= n {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        }
        let selected = i == at && s.menu.restart.is_none();
        let tone = if selected { Tone::Heading } else { Tone::Text };
        let spans = match mnk::ACTIONS.get(i) {
            Some(&(name, label)) => {
                let taking = s.menu.capture.is_some_and(|c| c.action == i && c.stage != Stage::Taken);
                let keys = mnk::bound(name).into_iter().map(mnk::key_name).collect::<Vec<_>>().join(", ");
                let (text, value_tone) = match (taking, keys.is_empty()) {
                    (true, _) => (tr("press a key...").to_owned(), Tone::Later),
                    (false, true) => (tr("not bound").to_owned(), Tone::Dim),
                    (false, false) => (keys, Tone::Value),
                };
                vec![span(LABEL_AT, label, tone), span(VALUE_AT, text, value_tone)]
            }
            None => vec![span(LABEL_AT, tr("Put the shipped keys back"), tone)],
        };
        rows.push(row(if selected { Band::Selected } else { Band::Plain }, spans));
    }
    rows.push(rule());
    let help: &[&str] = if on {
        &[
            "Press Enter, then the key or mouse button you want.",
            "Delete removes the binding. Esc cancels.",
            "Button pictures on screen follow at the next start.",
        ]
    } else {
        &[
            "Set keyboard = on in options.ini and start the game again.",
            "Without the launcher: set LARP_MNK_BINDINGS to a bindings.ini path.",
        ]
    };
    for i in 0..ABOUT_ROWS {
        rows.push(row(Band::Plain, vec![span(LABEL_AT, tr(help.get(i).copied().unwrap_or("")), Tone::Text)]));
    }
    let note = s.menu.note.clone().unwrap_or_default();
    rows.push(row(Band::Plain, vec![span(LABEL_AT, note, Tone::Later)]));
    finish(rows, tr("Up/Down move     Left/Right tab     Enter change     Esc close"));
}

fn tab_name(page: Page) -> &'static str {
    match page {
        Page::Picture => "Picture",
        Page::Upscaling => "Upscaling",
        Page::Controls => "Controls",
        Page::Extras => "Extras",
        Page::Misc => "Misc",
        Page::Settings => "Settings",
        Page::Keybinds => "Keybinds",
        Page::Fixes => "LNX fixes",
        Page::Shadows => "Shadows",
        Page::Lighting => "Lighting",
        Page::Textures => "Textures",
        Page::Detail => "Detail",
        Page::Water => "Water",
        Page::RayTracing => "RT",
        Page::Engine => "Engine",
    }
}

/// The options of page `page`, by index into the state's: not one given
/// at the launch alone.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    (0..s.opts.len())
        .filter(|&i| s.opts[i].def.page == PAGES[page] && !s.opts[i].def.at_launch())
        .collect()
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The menu's share of a poll of the input: `held`, the actions held now,
/// and whether anything at all is pressed. True if the title is to get no
/// input from this poll.
pub fn input(held: u32, anything: bool) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == larp_game::settings::Target::FirstPerson)
    {
        // Its choices are off, on.
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    let mut repeat_for = Duration::ZERO;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER, now));
        }
        Some((d, _, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at, began)) if now >= at => {
            repeat_for = now.duration_since(began);
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY, began));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act, repeat_for);
        if s.menu.open {
            show(s);
        }
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.capture = None;
    s.menu.restart = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = true;
    overlay::hide();
}

/// What the armed header button does.
fn press_header(quit: bool) {
    if quit {
        println!("settings       menu: quit asked");
        crate::modules::lifecycle::quit();
    } else {
        println!("settings       menu: restart asked");
        crate::modules::lifecycle::restart();
    }
}

/// A header button clicked (0 Restart, 1 Quit): the first click asks, the second does it.
pub fn click_header(button: usize) {
    let mut guard = state();
    let Some(s) = guard.as_mut().filter(|s| s.menu.open) else { return };
    let quit = button == 1;
    if s.menu.restart == Some(true) && s.menu.quit == quit {
        press_header(quit);
    }
    s.menu.quit = quit;
    s.menu.restart = Some(true);
    s.menu.edit = None;
    s.menu.capture = None;
    s.menu.note = None;
    show(s);
}

/// The header's Restart and Quit buttons, above the first row: Up from there reaches them, Left
/// and Right choose, Enter twice does it. True if the press was a button's.
fn act_on_restart(s: &mut State, act: u32) -> bool {
    let page = s.menu.page;
    let Some(armed) = s.menu.restart else {
        if act & UP != 0 && s.menu.edit.is_none() && s.menu.cursor[page] == 0 {
            s.menu.restart = Some(false);
            s.menu.quit = false;
            s.menu.note = None;
            return true;
        }
        return false;
    };
    if act & CONFIRM != 0 {
        if armed {
            press_header(s.menu.quit);
        }
        s.menu.restart = Some(true);
    } else if act & (DOWN | BACK) != 0 {
        s.menu.restart = None;
    } else if act & UP != 0 {
        // On round to the last row.
        s.menu.restart = None;
        let rows = if keybinds_shown(s) { keybind_rows() } else { on_page(s, page).len() };
        s.menu.cursor[page] = rows.saturating_sub(1);
        keep_in_view(s);
    } else if act & (LEFT | RIGHT) != 0 {
        s.menu.quit = act & RIGHT != 0;
        s.menu.restart = Some(false);
    } else if act & (PREV_PAGE | NEXT_PAGE) != 0 {
        s.menu.restart = None;
        return false;
    }
    true
}

fn act_on(s: &mut State, act: u32, repeat_for: Duration) {
    if act_on_restart(s, act) {
        return;
    }
    if keybinds_shown(s) {
        act_on_keybinds(s, act);
        return;
    }
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&o) = list.get(at) else { return };
    s.menu.note = None;
    if let Some(e) = s.menu.edit {
        let n = s.opts[o].def.choices.len() + 1;
        let hdr = matches!(s.opts[o].def.key, "hdr_paper_white" | "hdr_peak" | "hdr_full_frame" | "hdr_black_floor" | "fov");
        let step = if hdr {
            match repeat_for.as_millis() {
                0..=749 => 1,
                750..=1499 => 5,
                1500..=2499 => 20,
                _ => 50,
            }
        } else { 1 };
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some(if hdr { e.saturating_sub(step) } else { (e + n - 1) % n });
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some(if hdr { (e + step).min(n - 1) } else { (e + 1) % n });
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGES.len();
    } else if act & CONFIRM != 0 {
        match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
            Some(var) => {
                s.menu.note = Some(format!(
                    "Fixed by {var} in the environment: not changed here."
                ))
            }
            None => {
                s.menu.typed.clear();
                // The field of view left at default starts from 100%, not from the narrowest.
                let hundred = (s.opts[o].def.target == larp_game::settings::Target::Fov && s.opts[o].wanted.is_none())
                    .then(|| s.opts[o].def.choices.iter().position(|c| c.value == 1.0))
                    .flatten();
                s.menu.edit = Some(index(hundred.or(s.opts[o].wanted)));
            }
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    keep_in_view(s);
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
}

/// Words of `text` in lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

/// What the menu says of when a change takes effect, in its language.
fn when_effect(when: When) -> String {
    match when {
        When::Now => tr("Takes effect at once.").to_owned(),
        When::Reset => tr("Takes effect at once: the title makes its renderer's resources again.").to_owned(),
        When::Start(why) => tr("Takes effect at the next start ({}).").replacen("{}", tr(why), 1),
    }
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => ("", Tone::Now),
        When::Reset => ("now, resets", Tone::Now),
        When::Start(_) => ("next start", Tone::Later),
    }
}

/// A value cut to the value column, so it does not run into the next one. The row's description
/// under the list says more.
fn short(text: impl Into<String>) -> String {
    let text = text.into();
    let room = usize::from(WHEN_AT - VALUE_AT) - 5;
    if text.chars().count() <= room {
        return text;
    }
    let mut cut: String = text.chars().take(room - 2).collect();
    cut.truncate(cut.trim_end().len());
    cut + ".."
}

/// LNX-xsp: the release named in LARP_LATEST_RELEASE, when newer than this one.
fn newer_release() -> Option<String> {
    let latest = std::env::var("LARP_LATEST_RELEASE").ok()?;
    let latest = latest.trim().trim_start_matches('v').to_string();
    is_newer(&latest, larp_gpu::overlay::LNX_VERSION).then_some(latest)
}

/// Whether release `a` comes after `b`. The last part is read as decimals
/// (1.0.41 is between 1.0.4 and 1.0.5), the parts before it as numbers.
fn is_newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (parts(a), parts(b));
    if a.len() != b.len() || a.iter().chain(&b).any(|p| p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let last = a.len() - 1;
    for i in 0..a.len() {
        let order = if i < last {
            a[i].parse::<u64>().unwrap_or(0).cmp(&b[i].parse::<u64>().unwrap_or(0))
        } else {
            let n = a[i].len().max(b[i].len());
            format!("{:0<n$}", a[i]).cmp(&format!("{:0<n$}", b[i]))
        };
        if order != std::cmp::Ordering::Equal {
            return order == std::cmp::Ordering::Greater;
        }
    }
    false
}

/// The panel for the menu as it stands, shown from the next present.
fn show(s: &State) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    let armed = s.menu.restart == Some(true);
    let button = format!(" {} ", tr(if armed && !s.menu.quit { "Click again to restart" } else { "Restart now" }));
    let second = format!(" {} ", tr(if armed && s.menu.quit { "Click again to quit" } else { "Quit game" }));
    let button_width = button.chars().count() as u16;
    let title = format!("LNX-xsp {}", larp_gpu::overlay::LNX_VERSION);
    let button_at = 17u16.max(2 + title.chars().count() as u16);
    let lit = s.menu.restart.is_some() && !s.menu.quit;
    let second_lit = s.menu.restart.is_some() && s.menu.quit;
    let second_at = button_at + button_width + 1;
    let tone = |lit| if lit { Tone::Rgb([255, 255, 255]) } else { Tone::Text };
    rows.push(row(
        Band::Header { column: button_at, width: button_width, lit, second: (second_at, second.chars().count() as u16, second_lit) },
        vec![
            span(1, title, Tone::Heading),
            span(button_at, button, tone(lit)),
            span(second_at, second, tone(second_lit)),
            span(COLUMNS - 1 - tr("settings").chars().count() as u16, tr("settings"), Tone::Dim),
        ],
    ));
    // LNX-xsp: a newer release on GitHub (launch.ps1 looks once a day and
    // passes it as LARP_LATEST_RELEASE; LARP_NO_UPDATE_CHECK=1 turns it off).
    if let Some(latest) = newer_release() {
        let text = format!("{} {latest}  (GitHub > Releases)", tr("Update available:"));
        rows.push(row(Band::Plain, vec![span(1, text, Tone::Rgb([120, 230, 140]))]));
    }
    // Two rows of tabs: the layer's pages, then the game's own quality
    // settings. The row with the page shown is drawn with its highlight.
    for range in [0..SECOND_ROW, SECOND_ROW..PAGES.len()] {
        let mut tabs = Vec::new();
        let mut active = None;
        let mut column = 1;
        for i in range {
            let text = format!(" {} ", tr(tab_name(PAGES[i])));
            let width = text.chars().count() as u16;
            if i == page {
                active = Some((column, width));
            }
            tabs.push(span(column, text, if i == page { Tone::Rgb([255, 255, 255]) } else { Tone::Dim }));
            column += width + TAB_GAP;
        }
        rows.push(match active {
            Some((column, width)) => row(Band::Tabs { column, width }, tabs),
            None => row(Band::Plain, tabs),
        });
    }
    if keybinds_shown(s) {
        show_keybinds(s, rows);
        return;
    }
    let about_page = match PAGES[page] {
        Page::Keybinds => "",
        Page::Controls => "Controller, camera and mouse.",
        Page::Extras => "Off unless turned on here. Takes effect at the next start.",
        Page::Misc => "Other things.",
        Page::Settings => "How the menu and panels look.",
        Page::Picture => "Read in the title's code.",
        Page::Upscaling => "Upscaler, frame generation and DLSS 5.",
        Page::Fixes => "LNX-xsp fixes. Default: as extra-env.txt. Next start.",
        Page::Shadows => "The game's shadows. Effect not confirmed for all.",
        Page::Lighting => "Lighting, fog and reflections. Effect not confirmed for all.",
        Page::Textures => "Textures and their distances. Effect not confirmed for all.",
        Page::Detail => "Objects, trees, hair, vehicles. Effect not confirmed for all.",
        Page::Water => "The game's water. Effect not confirmed for all.",
        Page::RayTracing => "The game's ray tracing. Effect not confirmed for all.",
        Page::Engine => "The game's engine switches. Effect not confirmed for all.",
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(LABEL_AT, tr(about_page), Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    for slot in 0..VISIBLE {
        let Some(&o) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let opt = &s.opts[o];
        let selected = top + slot == at && s.menu.restart.is_none();
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = vec![span(LABEL_AT, tr(opt.def.label), label_tone)];
        match (&opt.env, s.menu.edit.filter(|_| selected)) {
            (Some((text, _)), _) => {
                spans.push(span(VALUE_AT, short(text.clone()), Tone::Fixed));
                spans.push(span(WHEN_AT, tr("environment"), Tone::Fixed));
            }
            (None, Some(e)) => {
                spans.push(span(
                    VALUE_AT,
                    format!("< {} >", short(tr_value(&opt.text(pick(e))))),
                    Tone::Value,
                ));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, tr(w), t));
            }
            (None, None) => {
                spans.push(span(VALUE_AT, short(tr_value(&opt.text(opt.wanted))), Tone::Value));
                let (w, t) = when_text(opt.when(s.live));
                spans.push(span(WHEN_AT, tr(w), t));
            }
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let selected = list.get(at).filter(|_| s.menu.restart.is_none()).map(|&o| &s.opts[o]);
    let mut about = selected.map_or_else(Vec::new, |o| wrap(tr(o.def.about), (COLUMNS - 2) as usize));
    if s.menu.restart.is_some() {
        about = if s.menu.quit {
            wrap(tr("Closes the game. Unsaved progress is lost: save in the game first."), (COLUMNS - 2) as usize)
        } else {
            wrap(tr("Closes the game and starts it again, for settings that wait for the next start. Unsaved progress is lost: save in the game first."), (COLUMNS - 2) as usize)
        };
    }
    about.resize(about.len().max(ABOUT_ROWS), String::new());
    for line in about {
        rows.push(row(Band::Plain, vec![span(LABEL_AT, line, Tone::Text)]));
    }
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => match (&o.env, o.def.env) {
            (Some((text, _)), Some(var)) => (
                tr("Fixed by {} in the environment; the file's value is not used.").replacen("{}", &format!("{var}={text}"), 1),
                Tone::Fixed,
                String::new(),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) {
                    Tone::Now
                } else {
                    Tone::Later
                };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    tr("This run: {}.").replacen("{}", &tr_value(&o.text(o.running)), 1)
                } else {
                    super::ours_status(o.def.target)
                };
                (when_effect(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(LABEL_AT, line, effect_tone)]));
    }
    let slider = selected
        .filter(|o| matches!(o.def.key, "hdr_paper_white" | "hdr_peak" | "hdr_full_frame" | "hdr_black_floor" | "fov"))
        .and_then(|o| {
            let at = s.menu.edit.map_or(o.wanted, pick)?;
            let ticks = 16;
            let position = at * (ticks - 1) / o.def.choices.len().saturating_sub(1).max(1);
            let rail = format!("[{}|{}]", "-".repeat(position), "-".repeat(ticks - 1 - position));
            Some(format!("{rail}  {}", tr(o.def.choices[at].text)))
        });
    let line = s.menu.note.clone().or(slider).unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(LABEL_AT, line, Tone::Later)]));
    if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        let last = rows.len() - 1;
        rows[last] = row(
            Band::Plain,
            vec![span(
                LABEL_AT,
                tr("No hooks for this build: the title's settings are not changed."),
                Tone::Fixed,
            )],
        );
    }
    let hints = tr(if s.menu.edit.is_some() {
        "Left/Right choose     Enter set     Esc cancel"
    } else {
        "Up/Down move     Left/Right tab     Enter change     Esc close"
    });
    finish(rows, hints);
}

fn finish(mut rows: Vec<Row>, hints: &str) {
    rows.push(rule());
    rows.push(row(Band::Plain, vec![span(LABEL_AT, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}

#[cfg(test)]
mod tab_tests {
    use super::*;

    #[test]
    fn every_page_has_a_tab_a_cursor_and_room() {
        let menu = Menu::default();
        assert_eq!(menu.cursor.len(), PAGES.len());
        assert_eq!(menu.top.len(), PAGES.len());
        let width = |s: &str| s.chars().count();
        for lang in 0..overlay::LANGUAGES {
            let tr = |s| overlay::tr_in(lang, s);
            for row in [&PAGES[..SECOND_ROW], &PAGES[SECOND_ROW..]] {
                let tabs: usize = row.iter().map(|&p| width(tr(tab_name(p))) + 2 + usize::from(TAB_GAP)).sum();
                assert!(1 + tabs <= usize::from(COLUMNS), "language {lang}: tabs {tabs} wide");
            }
            // Title, both buttons and "settings" on the header row.
            let header = 17 + width(tr("Click again to restart")) + 3 + width(tr("Quit game")) + 3 + width(tr("settings")) + 1;
            assert!(header <= usize::from(COLUMNS), "language {lang}: header {header} wide");
            for hint in ["Up/Down move     Left/Right tab     Enter change     Esc close", "Left/Right choose     Enter set     Esc cancel"] {
                assert!(width(tr(hint)) <= usize::from(COLUMNS - 2), "language {lang}: {hint}");
            }
            for def in larp_game::settings::SETTINGS {
                assert!(width(tr(def.label)) < usize::from(VALUE_AT - LABEL_AT), "language {lang}: {} label too long", def.key);
                let lines = wrap(tr(def.about), usize::from(COLUMNS - 2)).len();
                assert!(lines <= 8, "language {lang}: {}: {lines} lines", def.key);
            }
        }
    }
    #[test]
    fn release_order() {
        assert!(is_newer("1.0.5", "1.0.41"));
        assert!(is_newer("1.0.41", "1.0.4"));
        assert!(!is_newer("1.0.41", "1.0.41"));
        assert!(!is_newer("1.0.4", "1.0.41"));
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(!is_newer("junk", "1.0.4"));
    }
}
