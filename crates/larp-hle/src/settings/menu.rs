//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls), or by the mouse. The options
//! are shown by what a player looks for (`larp_game::settings::groups`), as in
//! the launcher: a few places along the top, each with its categories down the
//! side, or by a word typed after F. In the file each option stays in its own
//! section. While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};

use crate::modules::gameinput::mnk;
use larp_game::settings::groups::{Group, MOST_USED, Place};
use larp_game::settings::{Page, When};
use larp_gpu::overlay::{self, Face, Ink, Item, LEAN, Panel, Wipe, cut, measure, tr, tr_value, wrap};

use super::{Pick, QUEUED, State, save, state};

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

/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 10;

/// The pages in the order they are gone through: the most used options, the
/// categories, and the keys after the controls; what a search finds is last,
/// and gone to by itself.
const TABS: [Tab; Group::ALL.len() + 3] = {
    let mut tabs = [Tab::Search; Group::ALL.len() + 3];
    tabs[0] = Tab::Most;
    let (mut from, mut to) = (0, 1);
    while from < Group::ALL.len() {
        tabs[to] = Tab::Options(Group::ALL[from]);
        to += 1;
        if matches!(Group::ALL[from], Group::Controls) {
            tabs[to] = Tab::Keybinds;
            to += 1;
        }
        from += 1;
    }
    tabs
};
const SEARCH: usize = TABS.len() - 1;
/// As long as a search may be.
const FIND_MOST: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tab {
    Most,
    Options(Group),
    Keybinds,
    Search,
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Most => "Most used",
            Tab::Options(group) => group.name(),
            Tab::Keybinds => "Keybinds",
            Tab::Search => "Search",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Tab::Most => "What most players change. Each one is in its own category too.",
            Tab::Options(group) => group.about(),
            Tab::Keybinds => "Keyboard and mouse",
            Tab::Search => "Type what you look for: shadow, DLSS, memory.",
        }
    }

    fn place(self) -> Option<Place> {
        match self {
            Tab::Most => Some(Place::Basics),
            Tab::Options(group) => Some(group.place()),
            Tab::Keybinds => Some(Place::Controls),
            Tab::Search => None,
        }
    }
}

/// The pages of a place.
fn pages_of(place: Place) -> impl Iterator<Item = usize> {
    (0..TABS.len()).filter(move |&i| TABS[i].place() == Some(place))
}

/// What a click means ([`Panel::hot`]): the header's buttons, the value being
/// changed, the search, then a place, a category or a row of the list by its number.
const HIT_RESTART: u32 = 0;
const HIT_QUIT: u32 = 1;
const HIT_LESS: u32 = 2;
const HIT_MORE: u32 = 3;
const HIT_FIND: u32 = 4;
const HIT_PLACE: u32 = 50;
const HIT_TAB: u32 = 100;
const HIT_ROW: u32 = 200;

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; TABS.len()],
    top: [usize; TABS.len()],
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
    typed_held: Vec<u8>,
    /// The category each place was left at, by its page; 0 for none yet.
    left_at: [usize; Place::ALL.len()],
    /// What is searched for, and the page the search was begun on.
    find: String,
    before: usize,
    /// The next panel comes in behind the blade: whether the page is further on, and whether the place is another.
    wipe: Option<(bool, bool)>,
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

/// The share of a poll of the keys (`down`, virtual keys held): F begins a search, whose words
/// are then typed; and while the field of view is being changed, digits and Backspace type its
/// percent. Enter then sets what is shown.
pub fn typed(down: &[u8]) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let pressed: Vec<u8> = down.iter().copied().filter(|vk| !s.menu.typed_held.contains(vk)).collect();
    s.menu.typed_held = down.to_vec();
    if pressed.is_empty() || !s.menu.open || s.menu.capture.is_some() {
        return;
    }
    let did = if s.menu.edit.is_some() {
        type_percent(s, &pressed)
    } else if s.menu.page == SEARCH {
        type_word(s, &pressed)
    } else if pressed.contains(&b'F') {
        find(s);
        true
    } else {
        false
    };
    if did {
        show(s);
    }
}

/// Goes to the search; what was searched for last is still there.
fn find(s: &mut State) {
    if s.menu.page != SEARCH {
        s.menu.before = s.menu.page;
        turn(s, SEARCH, true);
    }
    s.menu.restart = None;
}

fn type_word(s: &mut State, pressed: &[u8]) -> bool {
    let was = s.menu.find.clone();
    for &vk in pressed {
        match vk {
            0x08 => {
                s.menu.find.pop();
            }
            b' ' | b'0'..=b'9' | b'A'..=b'Z' if s.menu.find.len() < FIND_MOST => s.menu.find.push(char::from(vk.to_ascii_lowercase())),
            0x60..=0x69 if s.menu.find.len() < FIND_MOST => s.menu.find.push(char::from(vk - 0x60 + b'0')),
            _ => {}
        }
    }
    if s.menu.find == was {
        return false;
    }
    (s.menu.cursor[SEARCH], s.menu.top[SEARCH]) = (0, 0);
    s.menu.restart = None;
    s.menu.note = None;
    true
}

fn type_percent(s: &mut State, pressed: &[u8]) -> bool {
    let page = s.menu.page;
    let list = on_page(s, page);
    let Some(&o) = list.get(s.menu.cursor[page].min(list.len().saturating_sub(1))) else { return false };
    if s.opts[o].def.target != larp_game::settings::Target::Fov {
        return false;
    }
    let mut did = false;
    for &vk in pressed {
        let digit = match vk {
            b'0'..=b'9' => vk,
            0x60..=0x69 => vk - 0x60 + b'0',
            0x08 => {
                s.menu.typed.pop();
                did = true;
                continue;
            }
            _ => continue,
        };
        if s.menu.typed.len() >= 3 {
            s.menu.typed.clear();
        }
        s.menu.typed.push(char::from(digit));
        did = true;
    }
    if !did {
        return false;
    }
    if let Ok(n) = s.menu.typed.parse::<u32>() {
        let set = f64::from(n.clamp(10, 300)) / 100.0;
        s.menu.edit = s.opts[o].def.choices.iter().position(|c| c.value == set).map(|i| i + 1);
        s.menu.note = Some(tr("Typed {}: Enter sets {}%").replacen("{}", &s.menu.typed, 1).replacen("{}", &n.clamp(10, 300).to_string(), 1));
    } else {
        s.menu.note = Some(tr("Type a number from 10 to 300.").to_owned());
    }
    true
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
    TABS[s.menu.page] == Tab::Keybinds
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

/// Goes to `page`, with the blade if asked.
fn turn(s: &mut State, page: usize, wiped: bool) {
    let from = s.menu.page;
    if page == from {
        return;
    }
    s.menu.page = page;
    s.menu.edit = None;
    s.menu.note = None;
    if let Some(place) = TABS[page].place() {
        s.menu.left_at[place as usize] = page;
    }
    s.menu.wipe = wiped.then_some((page > from, TABS[page].place() != TABS[from].place()));
}

/// The page a place opens on: the category it was left at.
fn door(s: &State, place: Place) -> usize {
    let at = s.menu.left_at[place as usize];
    if TABS[at].place() == Some(place) { at } else { pages_of(place).next().unwrap_or(0) }
}

/// Left and Right go through all the categories, the shoulders, Tab and the page keys through the
/// places. Without the blade while a key repeats: there it would only be in the way.
fn act_on_pages(s: &mut State, act: u32, repeats: bool) -> bool {
    let page = s.menu.page;
    if act & (PREV_PAGE | NEXT_PAGE) != 0 {
        let n = Place::ALL.len();
        let from = TABS[if page == SEARCH { s.menu.before } else { page }].place().map_or(0, |p| p as usize);
        let to = match (page == SEARCH, act & NEXT_PAGE != 0) {
            // Out of the search to where it was begun.
            (true, _) => from,
            (_, true) => (from + 1) % n,
            (_, false) => (from + n - 1) % n,
        };
        let to = door(s, Place::ALL[to]);
        turn(s, to, !repeats);
        return true;
    }
    if act & (LEFT | RIGHT) != 0 && act & (UP | DOWN) == 0 {
        if page != SEARCH {
            let to = if act & RIGHT != 0 { (page + 1) % SEARCH } else { (page + SEARCH - 1) % SEARCH };
            turn(s, to, !repeats);
        }
        return true;
    }
    if act & BACK != 0 && page == SEARCH {
        let to = s.menu.before;
        turn(s, to, true);
        return true;
    }
    false
}

/// The options of page `page`, by index into the state's: not one given
/// at the launch alone.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    let shown = |i: &usize| !s.opts[*i].def.at_launch();
    match TABS[page] {
        Tab::Most => MOST_USED.iter().filter_map(|k| s.opts.iter().position(|o| o.def.key == *k)).filter(shown).collect(),
        Tab::Options(group) => {
            let mut list: Vec<usize> = (0..s.opts.len()).filter(|&i| Group::of(s.opts[i].def) == group).filter(shown).collect();
            list.sort_by_key(|&i| Group::rank(s.opts[i].def));
            list
        }
        Tab::Keybinds => Vec::new(),
        Tab::Search => found(s),
    }
}

/// What the search finds: first where the words are in the name or the category, English or as
/// shown, then where only the explanation has them.
fn found(s: &State) -> Vec<usize> {
    let find = plain(&s.menu.find);
    let words: Vec<&str> = find.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has = |text: String| {
        let text = plain(&text);
        words.iter().all(|w| text.contains(w))
    };
    let (mut first, mut then) = (Vec::new(), Vec::new());
    for (i, o) in s.opts.iter().enumerate().filter(|(_, o)| !o.def.at_launch()) {
        let (def, group) = (o.def, Group::of(o.def));
        if has([def.label, tr(def.label), def.key, group.name(), tr(group.name())].join(" ")) {
            first.push(i);
        } else if has([def.label, def.about, tr(def.about)].join(" ")) {
            then.push(i);
        }
    }
    let order = |i: &usize| (Group::ALL.iter().position(|g| *g == Group::of(s.opts[*i].def)), Group::rank(s.opts[*i].def));
    first.sort_by_key(order);
    then.sort_by_key(order);
    first.extend(then);
    first
}

/// Small letters without their accents: what a plain keyboard types.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '\u{e0}'..='\u{e5}' | '\u{103}' => 'a',
            '\u{e7}' => 'c',
            '\u{e8}'..='\u{eb}' => 'e',
            '\u{ec}'..='\u{ef}' => 'i',
            '\u{f1}' => 'n',
            '\u{f2}'..='\u{f6}' => 'o',
            '\u{f9}'..='\u{fc}' => 'u',
            '\u{219}' | '\u{15f}' => 's',
            '\u{21b}' | '\u{163}' => 't',
            '_' | '-' => ' ',
            c => c,
        })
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
        // Its choices are off, on, vehicles.
        change(s, o, Some(usize::from(crate::firstperson::toggled())));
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
            s.menu.wipe = None;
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

/// Whether the menu shows.
pub fn is_open() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open)
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.capture = None;
    s.menu.restart = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.wipe = None;
    s.menu.swallow = true;
    if s.menu.page == SEARCH {
        // Opened again, the menu is where it was before the search.
        s.menu.page = s.menu.before;
    }
    overlay::hide();
}

/// What the armed header button does.
fn press_header(quit: bool) {
    if quit {
        tracing::info!("settings: menu: quit asked");
        crate::modules::lifecycle::quit();
    } else {
        tracing::info!("settings: menu: restart asked");
        crate::modules::lifecycle::restart();
    }
}

/// A click on what the menu numbered `on`: a header button asks at the first and does it at the
/// second; a place or a category is opened; a row takes the cursor, and one that has it is entered, as by Enter;
/// the ends of a value being changed step it.
pub fn click(on: u32) {
    let mut guard = state();
    let Some(s) = guard.as_mut().filter(|s| s.menu.open) else { return };
    // The button belongs to the key being taken.
    if s.menu.capture.is_some() {
        return;
    }
    match on {
        HIT_RESTART | HIT_QUIT => {
            let quit = on == HIT_QUIT;
            if s.menu.restart == Some(true) && s.menu.quit == quit {
                press_header(quit);
            }
            s.menu.quit = quit;
            s.menu.restart = Some(true);
            s.menu.edit = None;
            s.menu.note = None;
        }
        HIT_LESS | HIT_MORE => {
            s.menu.restart = None;
            if s.menu.edit.is_some() {
                act_on(s, if on == HIT_LESS { LEFT } else { RIGHT }, Duration::ZERO);
            }
        }
        _ if on >= HIT_ROW => {
            let page = s.menu.page;
            let row = (on - HIT_ROW) as usize;
            let rows = if keybinds_shown(s) { keybind_rows() } else { on_page(s, page).len() };
            if row >= rows {
                return;
            }
            s.menu.restart = None;
            if s.menu.cursor[page] == row {
                act_on(s, CONFIRM, Duration::ZERO);
            } else {
                s.menu.edit = None;
                s.menu.note = None;
                s.menu.cursor[page] = row;
            }
        }
        HIT_FIND => find(s),
        _ => {
            s.menu.restart = None;
            s.menu.edit = None;
            let to = if on >= HIT_TAB { (on - HIT_TAB) as usize } else { door(s, Place::ALL[((on - HIT_PLACE) as usize).min(Place::ALL.len() - 1)]) };
            turn(s, to.min(SEARCH), true);
        }
    }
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
    if s.menu.edit.is_none() && act_on_pages(s, act, repeat_for > Duration::ZERO) {
        return;
    }
    if keybinds_shown(s) {
        act_on_keybinds(s, act);
        return;
    }
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&o) = list.get(at) else {
        if act & BACK != 0 {
            close(s);
        }
        return;
    };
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
    tracing::info!(
        "settings: menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
    if s.live && def.key == "upscaler" && s.opts[o].running == to {
        super::taa_again(&mut s.opts);
    }
}

/// What the menu says of when a change takes effect, in its language.
fn when_effect(when: When) -> String {
    match when {
        When::Now => tr("Takes effect at once.").to_owned(),
        When::Reset => tr("Takes effect at once: the title makes its renderer's resources again.").to_owned(),
        When::Start(why) => tr("Takes effect at the next start ({}).").replacen("{}", tr(why), 1),
    }
}

fn when_text(when: When) -> (&'static str, Ink) {
    match when {
        When::Now => ("", Ink::Good),
        When::Reset => ("now, resets", Ink::Good),
        When::Start(_) => ("next start", Ink::Wait),
    }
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

/// The panel's size, and its parts: the header, the places with the search
/// beside them, the sheet with the place's categories, the list and what the
/// option under the cursor does, and the picture right of the sheet's slanted
/// edge.
const WIDTH: f32 = 1240.0;
const HEIGHT: f32 = 720.0;
const HEADER: f32 = 56.0;
/// The sheet's edge at its top and at the panel's foot.
const EDGE: [f32; 2] = [1196.0, 1196.0 - (HEIGHT - HEADER) * LEAN];
/// The places' row, and the search at its right end.
const PLACES: [f32; 2] = [HEADER + 6.0, HEADER + 40.0];
const PLACE_SIZE: f32 = 16.0;
const FIND: [f32; 2] = [946.0, 1176.0];
/// A place's categories: each its name, and what is in it.
const TABS_AT: [f32; 2] = [28.0, 238.0];
const TABS_FROM: f32 = 122.0;
const TAB_SIZE: f32 = 13.0;
const TAB_ROW: f32 = 16.5;
/// Where the page changes: under the places, right of the categories.
const SHEET_FROM: f32 = 106.0;
/// The list: its left and right, and where the values and the last column are.
const LIST: [f32; 2] = [262.0, 1052.0];
const LABEL_AT: f32 = LIST[0] + 18.0;
const VALUE: [f32; 2] = [632.0, 912.0];
const WHEN_TO: f32 = LIST[1] - 14.0;
const NAME_AT: f32 = 132.0;
const LIST_FROM: f32 = 164.0;
const ROW: f32 = 32.0;
/// What the option does, under the list.
const ABOUT_FROM: f32 = LIST_FROM + VISIBLE as f32 * ROW + 14.0;
const ABOUT_WIDTH: f32 = 746.0;
const ABOUT_SIZE: f32 = 15.0;
const ABOUT_ROW: f32 = 19.5;
/// Lines an option may take under its name: there is room for two more, a note and how it stands.
#[cfg(test)]
const ABOUT_ROWS: usize = 7;
const LABEL_SIZE: f32 = 17.0;

/// The panel for the menu as it stands, shown from the next present.
fn show(s: &mut State) {
    let mut p = draw(s);
    p.wipe = wipe_of(s.menu.wipe.take());
    overlay::show(p);
}

/// The blade lands on the sheet's own edge. Another place has other categories: it comes in with them.
fn wipe_of(change: Option<(bool, bool)>) -> Option<Wipe> {
    change.map(|(forward, place)| Wipe { top: SHEET_FROM, left: if place { 0.0 } else { LIST[0] - 14.0 }, right: EDGE[1], forward })
}

fn draw(s: &State) -> Panel {
    let mut p = Panel::new(WIDTH, HEIGHT);
    p.pictured = true;
    ground(&mut p);
    p.ground = p.items.len();
    header(&mut p, s);
    places(&mut p, s);
    categories(&mut p, s);
    let page = s.menu.page;
    let rows = if keybinds_shown(s) { keybind_rows() } else { on_page(s, page).len() };
    p.text(LIST[0], NAME_AT, tr(TABS[page].name()).to_uppercase(), Face::Name, 25.0, Ink::White);
    if rows > 0 {
        let at = s.menu.cursor[page].min(rows - 1);
        p.right(LIST[1], NAME_AT, format!("{} / {rows}", at + 1), Face::Body, 15.0, Ink::Dim);
    }
    p.fill([LIST[0], NAME_AT + 20.0, LIST[1], NAME_AT + 22.0], Ink::Accent);
    scroll_mark(&mut p, s.menu.top[page], rows);
    p.fill([LIST[0], ABOUT_FROM - 8.0, LIST[1] - 20.0, ABOUT_FROM - 7.0], Ink::Shade(30));
    if keybinds_shown(s) { keybinds(&mut p, s) } else { options(&mut p, s) }
    p
}

/// The places, the one shown on a blade, and the search.
fn places(p: &mut Panel, s: &State) {
    let [top, bottom] = PLACES;
    let y = (top + bottom) / 2.0;
    let mut x = 14.0;
    for (i, place) in Place::ALL.into_iter().enumerate() {
        let on = TABS[s.menu.page].place() == Some(place);
        let name = tr(place.name());
        let right = x + place_wide(name);
        if on {
            p.blade([x, top, right, bottom], Ink::Accent);
        }
        p.text(x + 16.0, y, place.kanji(), Face::Kanji, 14.0, if on { Ink::OnAccent } else { Ink::Muted });
        p.text(x + 38.0, y, name, Face::Strong, PLACE_SIZE, if on { Ink::OnAccent } else { Ink::Silver });
        p.hot.push(([x, top, right, bottom], HIT_PLACE + i as u32));
        x = right;
    }
    let searching = s.menu.page == SEARCH;
    let (key, room) = (FIND[0], FIND[1] - FIND[0] - 30.0);
    p.blade([key, y - 10.0, key + 24.0, y + 10.0], if searching { Ink::Accent } else { Ink::Shade(34) });
    p.middle(key + 12.0, y, "F", Face::Strong, 13.0, if searching { Ink::OnAccent } else { Ink::Silver });
    if searching {
        p.text(key + 32.0, y, format!("{}|", s.menu.find), Face::Strong, PLACE_SIZE, Ink::White);
    } else {
        p.text(key + 32.0, y, cut(tr("Find a setting"), Face::Body, 15.0, room), Face::Body, 15.0, Ink::Dim);
    }
    p.fill([key + 30.0, bottom - 3.0, FIND[1], bottom - 1.0], if searching { Ink::Accent } else { Ink::Shade(34) });
    p.hot.push(([key, top, FIND[1], bottom], HIT_FIND));
}

/// How wide a place's blade is around its name.
fn place_wide(name: &str) -> f32 {
    38.0 + measure(name, Face::Strong, PLACE_SIZE, 0.0) + 22.0
}

/// The categories of the place shown.
fn categories(p: &mut Panel, s: &State) {
    let page = s.menu.page;
    let list: Vec<usize> = TABS[page].place().map_or_else(|| vec![SEARCH], |place| pages_of(place).collect());
    let mut top = TABS_FROM;
    for i in list {
        let (tab, on) = (TABS[i], i == page);
        let lines = wrap(tr(tab.about()), Face::Body, TAB_SIZE, TABS_AT[1] - TABS_AT[0] - 30.0);
        let bottom = top + 34.0 + lines.len() as f32 * TAB_ROW;
        if on {
            let at = [TABS_AT[0], top, TABS_AT[1], bottom];
            p.items.push(Item::Slab { at, lean: [0.0; 2], paint: [(Ink::Accent, 0.55), (Ink::Accent, 0.0)] });
            p.fill([at[0], at[1], at[0] + 4.0, at[3]], Ink::Accent);
        }
        let face = if on { Face::Strong } else { Face::Body };
        p.text(TABS_AT[0] + 18.0, top + 16.0, tr(tab.name()), face, LABEL_SIZE, if on { Ink::White } else { Ink::Silver });
        for (n, line) in lines.iter().enumerate() {
            p.text(TABS_AT[0] + 18.0, top + 35.0 + n as f32 * TAB_ROW, line, Face::Body, TAB_SIZE, if on { Ink::Silver } else { Ink::Dim });
        }
        p.hot.push(([TABS_AT[0], top, TABS_AT[1], bottom], HIT_TAB + i as u32));
        top = bottom + 8.0;
    }
}

/// The background, and the sheet the text is on.
fn ground(p: &mut Panel) {
    let picture = overlay::pictured();
    let lean = EDGE[0] - EDGE[1];
    let sheet = |right: f32| ([0.0, HEADER, right, HEIGHT], [0.0, lean]);
    if picture.is_none() {
        // Plain and dark beside the sheet, with a breath of the colour and one large accent.
        p.items.push(Item::Slab { at: [600.0, HEADER, WIDTH, HEIGHT], lean: [0.0; 2], paint: [(Ink::Accent, 0.0), (Ink::Accent, 0.22)] });
        p.text(EDGE[1] + 34.0, 540.0, "刃", Face::Kanji, 190.0, Ink::Rgb([92, 26, 40]));
    }
    p.items.push(Item::Slab { at: [0.0, 0.0, WIDTH, HEADER], lean: [0.0; 2], paint: [(Ink::Shade(0), 0.94), (Ink::Shade(0), 0.7)] });
    let (at, lean) = sheet(EDGE[1]);
    p.items.push(Item::Slab { at, lean, paint: [(Ink::Shade(3), 0.96), (Ink::Shade(3), 0.92)] });
    p.items.push(Item::Slab { at: [at[2], at[1], at[2] + 3.0, at[3]], lean: [lean[1]; 2], paint: [(Ink::Accent, 1.0); 2] });
    // The artist's line, above the corner the signature is in.
    if let Some(Some(credit)) = picture {
        let room = WIDTH - EDGE[1] - 70.0;
        let lines = credit.split(" · ").flat_map(|part| wrap(part, Face::Body, 13.0, room)).collect::<Vec<_>>();
        for (i, line) in lines.iter().rev().enumerate() {
            p.right(WIDTH - 14.0, 660.0 - i as f32 * 17.0, line, Face::Body, 13.0, Ink::Silver);
        }
    }
}

/// The name with the cut through it, a newer release, and the two buttons.
fn header(p: &mut Panel, s: &State) {
    let y = HEADER / 2.0;
    p.text(28.0, y, "LNX-XSP", Face::Name, 25.0, Ink::White);
    let wide = measure("LNX-XSP", Face::Name, 25.0, 0.0);
    p.items.push(Item::Cut { from: [14.0, y + 6.0], to: [44.0 + wide, y - 5.0], thick: 2.6, ink: Ink::Accent });
    let after = 28.0 + wide + 22.0;
    p.text(after, y + 1.0, overlay::LNX_VERSION, Face::Body, 15.0, Ink::Dim);
    let armed = s.menu.restart == Some(true);
    let mut right = WIDTH - 24.0;
    for (quit, asks, says, hit) in
        [(true, "Click again to quit", "Quit game", HIT_QUIT), (false, "Click again to restart", "Restart now", HIT_RESTART)]
    {
        let on = s.menu.restart.is_some() && s.menu.quit == quit;
        let text = tr(if on && armed { asks } else { says });
        let left = right - measure(text, Face::Strong, 15.0, 0.0) - 44.0;
        p.blade([left, 12.0, right, HEADER - 12.0], if on { Ink::Accent } else { Ink::Shade(28) });
        p.middle((left + right) / 2.0, y, text, Face::Strong, 15.0, if on { Ink::OnAccent } else { Ink::Silver });
        p.hot.push(([left, 8.0, right, HEADER - 8.0], hit));
        right = left - 6.0;
    }
    // LNX-xsp: a newer release on GitHub (launch.ps1 looks once a day and
    // passes it as LARP_LATEST_RELEASE; LARP_NO_UPDATE_CHECK=1 turns it off).
    if let Some(latest) = newer_release() {
        let from = after + 60.0;
        let text = format!("{} {latest}  (GitHub > Releases)", tr("Update available:"));
        p.text(from, y + 1.0, cut(&text, Face::Strong, 15.0, right - from - 10.0), Face::Strong, 15.0, Ink::Good);
    }
}

/// Which part of a list longer than the panel is shown.
fn scroll_mark(p: &mut Panel, top: usize, rows: usize) {
    if rows <= VISIBLE {
        return;
    }
    let tall = VISIBLE as f32 * ROW;
    let at = |row: usize| LIST_FROM + tall * row as f32 / rows as f32;
    p.fill([LIST[1] - 3.0, LIST_FROM, LIST[1], LIST_FROM + tall], Ink::Shade(16));
    p.fill([LIST[1] - 3.0, at(top.min(rows - VISIBLE)), LIST[1], at((top + VISIBLE).min(rows))], Ink::Muted);
}

/// The row at `slot` of the list, with its label; its middle is returned.
fn list_row(p: &mut Panel, slot: usize, index: usize, label: &str, selected: bool) -> f32 {
    let top = LIST_FROM + slot as f32 * ROW;
    let y = top + ROW / 2.0;
    if selected {
        let at = [LIST[0], top + 1.0, LIST[1] - 10.0, top + ROW - 1.0];
        p.items.push(Item::Slab { at, lean: [0.0; 2], paint: [(Ink::Accent, 0.42), (Ink::Accent, 0.06)] });
        p.fill([at[0], at[1], at[0] + 4.0, at[3]], Ink::Accent);
    }
    let (face, ink) = if selected { (Face::Strong, Ink::White) } else { (Face::Body, Ink::Silver) };
    p.text(LABEL_AT, y, cut(label, face, LABEL_SIZE, VALUE[0] - LABEL_AT - 12.0), face, LABEL_SIZE, ink);
    p.hot.push(([LIST[0], top, LIST[1], top + ROW], HIT_ROW + index as u32));
    y
}

/// The value being changed on row `y`, on a blade between two marks that step it.
fn changing(p: &mut Panel, y: f32, text: &str) {
    let [left, right] = [VALUE[0] - 12.0, VALUE[1]];
    let (top, bottom) = (y - 13.0, y + 13.0);
    p.blade([left, top, right, bottom], Ink::Accent);
    p.middle(left + 20.0, y, "<", Face::Strong, 18.0, Ink::OnAccent);
    p.middle(right - 20.0, y, ">", Face::Strong, 18.0, Ink::OnAccent);
    p.middle((left + right) / 2.0, y, cut(text, Face::Strong, LABEL_SIZE, right - left - 84.0), Face::Strong, LABEL_SIZE, Ink::OnAccent);
    p.hot.push(([left, top, left + 44.0, bottom], HIT_LESS));
    p.hot.push(([right - 44.0, top, right, bottom], HIT_MORE));
}

/// The lines under the list: the name of what is on the cursor, then its
/// lines, each in its colour, and the keys at the foot.
fn about(p: &mut Panel, name: &str, lines: &[(String, Ink)], hints: &str) {
    p.text(LIST[0], ABOUT_FROM + 8.0, name, Face::Strong, LABEL_SIZE, Ink::White);
    let mut y = ABOUT_FROM + 31.0;
    for (text, ink) in lines {
        for line in wrap(text, Face::Body, ABOUT_SIZE, ABOUT_WIDTH) {
            if y < HEIGHT - 34.0 {
                p.text(LIST[0], y, line, Face::Body, ABOUT_SIZE, *ink);
            }
            y += ABOUT_ROW;
        }
    }
    // The keys: "Enter change     Esc close" as it comes, each pair apart.
    let mut x = TABS_AT[0];
    for pair in hints.split("     ") {
        p.blade([x, HEIGHT - 23.0, x + 8.0, HEIGHT - 13.0], Ink::Accent);
        p.text(x + 14.0, HEIGHT - 18.0, pair, Face::Body, 14.0, Ink::Dim);
        x += 14.0 + measure(pair, Face::Body, 14.0, 0.0) + 24.0;
    }
}

const HINTS: &str = "Up/Down move     Left/Right category     Tab, LB/RB section     Enter change     F find     Esc close";
const HINTS_FINDING: &str = "Type a word     Up/Down move     Enter change     Esc back";
const HINTS_CHANGING: &str = "Left/Right choose     Enter set     Esc cancel";

/// A page of options.
fn options(p: &mut Panel, s: &State) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    for (slot, (i, &o)) in list.iter().enumerate().skip(top).take(VISIBLE).enumerate() {
        let opt = &s.opts[o];
        let selected = i == at && s.menu.restart.is_none();
        let y = list_row(p, slot, i, tr(opt.def.label), selected);
        let room = VALUE[1] - VALUE[0] - 10.0;
        if let Some((text, _)) = &opt.env {
            p.text(VALUE[0], y, cut(text, Face::Strong, LABEL_SIZE, room), Face::Strong, LABEL_SIZE, Ink::Wait);
            p.right(WHEN_TO, y, tr("environment"), Face::Body, 14.0, Ink::Wait);
            continue;
        }
        match s.menu.edit.filter(|_| selected) {
            Some(e) => changing(p, y, &tr_value(&opt.text(pick(e)))),
            None => {
                // What was chosen stands out from what is as it comes.
                let (face, ink) = if opt.wanted.is_some() { (Face::Strong, Ink::White) } else { (Face::Body, Ink::Dim) };
                p.text(VALUE[0], y, cut(&tr_value(&opt.text(opt.wanted)), face, LABEL_SIZE, room), face, LABEL_SIZE, ink);
            }
        }
        // Said of a change alone: one the running game does not have yet.
        let changed = opt.wanted != opt.running || (selected && s.menu.edit.is_some());
        let (when, ink) = when_text(opt.when(s.live));
        if changed && !when.is_empty() {
            p.right(WHEN_TO, y, cut(tr(when), Face::Body, 14.0, WHEN_TO - VALUE[1] - 6.0), Face::Body, 14.0, ink);
        }
    }
    let hints = tr(if s.menu.edit.is_some() { HINTS_CHANGING } else if page == SEARCH { HINTS_FINDING } else { HINTS });
    if s.menu.restart.is_some() {
        let (name, text) = if s.menu.quit { ("Quit game", QUIT) } else { ("Restart now", RESTART) };
        about(p, tr(name), &[(tr(text).to_owned(), Ink::Silver)], hints);
        return;
    }
    let Some(&o) = list.get(at) else {
        let (name, text) = if s.menu.find.trim().is_empty() {
            ("Find a setting", "Type a word: it is looked for in every setting's name and explanation.")
        } else {
            ("Nothing found", "No setting matches. Try one word, such as shadow or DLSS.")
        };
        about(p, tr(name), &[(tr(text).to_owned(), Ink::Silver)], hints);
        return;
    };
    let opt = &s.opts[o];
    // Where it belongs, on the pages that take from all of them.
    if matches!(TABS[page], Tab::Most | Tab::Search) && s.menu.edit.is_none() {
        let group = Group::of(opt.def);
        let (place, name) = (tr(group.place().name()), tr(group.name()));
        let path = if place == name { name.to_owned() } else { format!("{place}  \u{203a}  {name}") };
        p.right(LIST[1] - 20.0, ABOUT_FROM + 8.0, path, Face::Body, 14.0, Ink::Dim);
    }
    // A scale's place, beside the name.
    let steps = opt.def.choices.len();
    if steps > 40
        && let Some(on) = s.menu.edit.map_or(opt.wanted, pick)
    {
        let [left, right] = [VALUE[0] - 12.0, WHEN_TO];
        let y = ABOUT_FROM + 8.0;
        let x = left + (right - left) * on as f32 / (steps - 1) as f32;
        p.fill([left, y - 1.5, right, y + 1.5], Ink::Shade(34));
        p.fill([left, y - 1.5, x, y + 1.5], Ink::Accent);
        p.blade([x - 6.0, y - 9.0, x + 6.0, y + 9.0], Ink::White);
    }
    about(p, tr(opt.def.label), &about_lines(s, opt), hints);
}

const QUIT: &str = "Closes the game. Unsaved progress is lost: save in the game first.";
const RESTART: &str = "Closes the game and starts it again, for settings that wait for the next start. Unsaved progress is lost: save in the game first.";
const UNSURE: &str = "The game's own setting: its effect is not confirmed.";

/// Whether an option is one of the title's own quality settings, found in its
/// code and not each seen to change the picture.
fn unsure(page: Page) -> bool {
    matches!(page, Page::Shadows | Page::Lighting | Page::Textures | Page::Detail | Page::Water | Page::RayTracing | Page::Engine)
}

/// What is said of an option: what it does, when a change takes effect, and
/// how it stands.
fn about_lines(s: &State, o: &super::Opt) -> Vec<(String, Ink)> {
    let mut lines = vec![(tr(o.def.about).to_owned(), Ink::Silver)];
    if unsure(o.def.page) {
        lines.push((tr(UNSURE).to_owned(), Ink::Muted));
    }
    if let (Some((text, _)), Some(var)) = (&o.env, o.def.env) {
        let said = tr("Fixed by {} in the environment; the file's value is not used.").replacen("{}", &format!("{var}={text}"), 1);
        lines.push((said, Ink::Wait));
    } else {
        let when = o.when(s.live);
        let now = matches!(when, When::Now | When::Reset);
        lines.push((when_effect(when), if now { Ink::Good } else { Ink::Wait }));
        let stands = if o.wanted != o.running && !now {
            tr("This run: {}.").replacen("{}", &tr_value(&o.text(o.running)), 1)
        } else {
            super::ours_status(o.def.target)
        };
        if !stands.is_empty() {
            lines.push((stands, Ink::Dim));
        }
    }
    if s.manager.is_none() && o.def.target.in_block() {
        lines.push((tr("No hooks for this build: the title's settings are not changed.").to_owned(), Ink::Wait));
    }
    if let Some(note) = &s.menu.note {
        // First: it answers the last press.
        lines.insert(0, (note.clone(), Ink::Wait));
    }
    lines
}

/// The Keybinds tab.
fn keybinds(p: &mut Panel, s: &State) {
    let page = s.menu.page;
    let (at, top, n) = (s.menu.cursor[page], s.menu.top[page], keybind_rows());
    for (slot, i) in (top..n).take(VISIBLE).enumerate() {
        let selected = i == at && s.menu.restart.is_none();
        let Some(&(name, label)) = mnk::ACTIONS.get(i) else {
            list_row(p, slot, i, tr("Put the shipped keys back"), selected);
            continue;
        };
        let y = list_row(p, slot, i, label, selected);
        if s.menu.capture.is_some_and(|c| c.action == i && c.stage != Stage::Taken) {
            p.blade([VALUE[0] - 12.0, y - 13.0, VALUE[1], y + 13.0], Ink::Accent);
            p.middle((VALUE[0] - 12.0 + VALUE[1]) / 2.0, y, tr("press a key..."), Face::Strong, LABEL_SIZE, Ink::OnAccent);
            continue;
        }
        let keys = mnk::bound(name).into_iter().map(mnk::key_name).collect::<Vec<_>>().join(", ");
        let (text, face, ink) = if keys.is_empty() { (tr("not bound"), Face::Body, Ink::Muted) } else { (keys.as_str(), Face::Strong, Ink::White) };
        p.text(VALUE[0], y, cut(text, face, LABEL_SIZE, LIST[1] - VALUE[0] - 20.0), face, LABEL_SIZE, ink);
    }
    let help: &[&str] = if s.menu.restart.is_some() {
        if s.menu.quit { &[QUIT] } else { &[RESTART] }
    } else if n > 0 {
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
    let mut lines: Vec<_> = help.iter().map(|&l| (tr(l).to_owned(), Ink::Silver)).collect();
    if let Some(note) = &s.menu.note {
        lines.insert(0, (note.clone(), Ink::Wait));
    }
    let name = tr(if n > 0 { "Keyboard and mouse. Saved to bindings.ini at once." } else { "Mouse and keyboard is off." });
    about(p, name, &lines, tr(HINTS));
}

#[cfg(test)]
mod tab_tests {
    use super::*;
    use crate::settings::file::{File, default_text};
    use larp_game::settings::{SETTINGS, setting_with_hdr_steps};
    use larp_gpu::overlay::tr_in;

    fn menu(page: usize) -> State {
        let opt = |def| super::super::Opt { def, wanted: None, running: None, queued: None, title: None, env: None };
        State {
            path: "settings.ini".into(),
            file: File::parse(&default_text()),
            opts: SETTINGS.iter().map(setting_with_hdr_steps).map(opt).collect(),
            menu: Menu { open: true, page, ..Menu::default() },
            manager: None,
            live: true,
            applied: true,
        }
    }

    fn texts(p: &Panel) -> Vec<&str> {
        p.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect()
    }

    #[test]
    fn every_option_is_in_one_category_that_is_gone_to() {
        let mut s = menu(0);
        let mut seen: Vec<usize> = (1..SEARCH).flat_map(|page| on_page(&s, page)).collect();
        seen.sort_unstable();
        let all: Vec<usize> = (0..s.opts.len()).filter(|&i| !s.opts[i].def.at_launch()).collect();
        assert_eq!(seen, all);
        // Right goes through every page and comes round; Left goes back the same way.
        let pages = |s: &mut State, key: u32| -> Vec<usize> {
            (0..SEARCH)
                .map(|_| {
                    act_on(s, key, Duration::ZERO);
                    s.menu.page
                })
                .collect()
        };
        assert_eq!(pages(&mut s, RIGHT), (1..SEARCH).chain([0]).collect::<Vec<_>>());
        assert_eq!(pages(&mut s, LEFT), (0..SEARCH).rev().collect::<Vec<_>>());
        // And each is a click away from its place.
        for page in 0..SEARCH {
            s.menu.page = pages_of(TABS[page].place().unwrap()).next().unwrap();
            assert!(draw(&s).hot.iter().any(|h| h.1 == HIT_TAB + page as u32), "{page}");
        }
        for (i, place) in Place::ALL.into_iter().enumerate() {
            assert_eq!(place as usize, i);
            assert!(draw(&s).hot.iter().any(|h| h.1 == HIT_PLACE + i as u32));
        }
        assert_eq!(TABS.iter().filter(|t| **t == Tab::Keybinds).count(), 1);
        assert_eq!(TABS.iter().position(|t| *t == Tab::Keybinds), TABS.iter().position(|t| *t == Tab::Options(Group::Controls)).map(|i| i + 1));
    }

    #[test]
    fn the_places_are_gone_through_and_keep_their_category() {
        let mut s = menu(0);
        act_on(&mut s, NEXT_PAGE, Duration::ZERO);
        act_on(&mut s, RIGHT, Duration::ZERO);
        let upscaling = TABS.iter().position(|t| *t == Tab::Options(Group::Upscaling)).unwrap();
        assert_eq!(s.menu.page, upscaling);
        assert_eq!(s.menu.wipe, Some((true, false)));
        act_on(&mut s, NEXT_PAGE, Duration::ZERO);
        assert_eq!(TABS[s.menu.page].place(), Some(Place::Detail));
        assert_eq!(s.menu.wipe, Some((true, true)));
        act_on(&mut s, PREV_PAGE, Duration::ZERO);
        assert_eq!((s.menu.page, s.menu.wipe), (upscaling, Some((false, true))));
        // A key held goes on without the blade.
        act_on(&mut s, RIGHT, Duration::from_millis(400));
        assert_eq!(s.menu.wipe, None);
        // The value being changed has Left and Right for itself.
        s.menu.edit = Some(0);
        let page = s.menu.page;
        act_on(&mut s, RIGHT, Duration::ZERO);
        assert_eq!((s.menu.page, s.menu.edit), (page, Some(1)));
    }

    #[test]
    fn a_word_finds_its_settings_and_escape_goes_back() {
        let mut s = menu(4);
        find(&mut s);
        assert!(on_page(&s, SEARCH).is_empty());
        assert!(texts(&draw(&s)).iter().any(|t| t.starts_with("Type a word:")));
        assert!(type_word(&mut s, b"SHADOW") && s.menu.find == "shadow");
        let keys = |s: &State| on_page(s, SEARCH).iter().map(|&o| s.opts[o].def.key).collect::<Vec<_>>();
        assert!(keys(&s).contains(&"directional_shadow_quality"));
        // Names first: not one that only speaks of shadows.
        assert!(Group::of(s.opts[on_page(&s, SEARCH)[0]].def) == Group::Shadows);
        // Enter changes what is found, right there.
        act_on(&mut s, CONFIRM, Duration::ZERO);
        assert!(s.menu.edit.is_some());
        act_on(&mut s, BACK, Duration::ZERO);
        assert_eq!((s.menu.page, s.menu.edit), (SEARCH, None));
        s.menu.find = "zzz".into();
        assert!(on_page(&s, SEARCH).is_empty());
        assert!(texts(&draw(&s)).contains(&"Nothing found"));
        act_on(&mut s, BACK, Duration::ZERO);
        assert_eq!(s.menu.page, 4);
        assert_eq!(plain("Dur\u{e9}e_\u{218}i-\u{c0}"), "duree si a");
    }

    #[test]
    fn the_most_used_say_where_they_belong() {
        let s = menu(0);
        assert!(on_page(&s, 0).len() >= 10);
        assert!(texts(&draw(&s)).contains(&"Picture  \u{203a}  Upscaling"));
    }

    #[test]
    fn the_list_scrolls_with_the_cursor_and_its_rows_are_clicked() {
        let page = (0..TABS.len()).max_by_key(|&p| on_page(&menu(0), p).len()).unwrap();
        let mut s = menu(page);
        let n = on_page(&s, page).len();
        assert!(n > VISIBLE);
        s.menu.cursor[page] = n - 1;
        keep_in_view(&mut s);
        let p = draw(&s);
        let rows: Vec<u32> = p.hot.iter().filter(|h| h.1 >= HIT_ROW).map(|h| h.1 - HIT_ROW).collect();
        assert_eq!(rows, ((n - VISIBLE) as u32..n as u32).collect::<Vec<_>>());
        assert!(texts(&p).contains(&format!("{n} / {n}").as_str()));
    }

    #[test]
    fn a_value_being_changed_has_both_its_steps() {
        let mut s = menu(0);
        assert!(!draw(&s).hot.iter().any(|h| h.1 == HIT_LESS));
        s.menu.edit = Some(1);
        let p = draw(&s);
        assert!([HIT_LESS, HIT_MORE].iter().all(|want| p.hot.iter().any(|h| h.1 == *want)));
        s.menu.restart = Some(true);
        assert!(texts(&draw(&s)).contains(&"Click again to restart"));
    }

    #[test]
    fn every_text_fits_in_every_language() {
        let wide = |text: &str, face, size| measure(text, face, size, 0.0);
        for lang in 0..overlay::LANGUAGES {
            let tr = |s| tr_in(lang, s);
            for tab in TABS {
                let w = wide(tr(tab.name()), Face::Strong, LABEL_SIZE);
                assert!(w <= TABS_AT[1] - TABS_AT[0] - 22.0, "language {lang}: tab {} is {w} wide", tab.name());
            }
            for place in Place::ALL {
                let tall: f32 = pages_of(place)
                    .map(|i| 42.0 + wrap(tr(TABS[i].about()), Face::Body, TAB_SIZE, TABS_AT[1] - TABS_AT[0] - 30.0).len() as f32 * TAB_ROW)
                    .sum();
                assert!(TABS_FROM + tall < HEIGHT - 34.0, "language {lang}: {place:?} is {tall} tall");
            }
            let places: f32 = Place::ALL.iter().map(|p| 60.0 + wide(tr(p.name()), Face::Strong, PLACE_SIZE)).sum();
            assert!(14.0 + places < FIND[0] - 8.0, "language {lang}: the places are {places} wide");
            let buttons: f32 = ["Click again to restart", "Quit game"].iter().map(|b| wide(tr(b), Face::Strong, 15.0) + 50.0).sum();
            assert!(buttons < 700.0, "language {lang}: buttons {buttons}");
            for hints in [HINTS, HINTS_CHANGING, HINTS_FINDING] {
                let w: f32 = tr(hints).split("     ").map(|pair| wide(pair, Face::Body, 14.0) + 38.0).sum();
                assert!(TABS_AT[0] + w < EDGE[1], "language {lang}: {hints}: {w}");
            }
            for def in SETTINGS {
                let w = wide(tr(def.label), Face::Strong, LABEL_SIZE);
                assert!(w <= VALUE[0] - LABEL_AT - 12.0, "language {lang}: {} label is {w} wide", def.key);
                let lines = |t| wrap(tr(t), Face::Body, ABOUT_SIZE, ABOUT_WIDTH).len();
                let all = lines(def.about) + if unsure(def.page) { lines(UNSURE) } else { 0 } + 1;
                assert!(all <= ABOUT_ROWS, "language {lang}: {}: {all} lines", def.key);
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

    /// `LNX_PANEL_SHOTS=<folder>`: the menu as bitmaps, to look at.
    #[test]
    fn shots() {
        let Some(to) = std::env::var_os("LNX_PANEL_SHOTS").map(std::path::PathBuf::from) else { return };
        let to_file = |name: &str| to.join(format!("{name}.bmp"));
        let save = |name: &str, s: &State, scale| overlay::save_bitmap(&draw(s), scale, &to_file(name));
        let page = |tab| TABS.iter().position(|t| *t == tab).unwrap();
        let mut s = menu(0);
        save("f10", &s, 1.0);
        s.menu.edit = Some(2);
        save("f10-changing", &s, 1.0);
        s.menu.edit = None;
        s.menu.restart = Some(true);
        save("f10-restart", &s, 1.0);
        let screen = page(Tab::Options(Group::Display));
        let mut s = menu(screen);
        s.menu.cursor[screen] = on_page(&s, screen).iter().position(|&o| s.opts[o].def.key == "fov").unwrap();
        s.menu.edit = Some(101);
        keep_in_view(&mut s);
        save("f10-scale", &s, 2.0 / 3.0);
        save("f10-keys", &menu(page(Tab::Keybinds)), 1.0);
        let (upscaling, shadows) = (page(Tab::Options(Group::Upscaling)), page(Tab::Options(Group::Shadows)));
        save("f10-upscaling", &menu(upscaling), 1.0);
        save("f10-shadows", &menu(shadows), 1.0);
        let mut s = menu(SEARCH);
        s.menu.find = "shadow".into();
        save("f10-find", &s, 1.0);
        for (name, from, to) in [("place", upscaling, shadows), ("category", shadows, shadows + 1), ("back", shadows, upscaling)] {
            let (old, mut new) = (draw(&menu(from)), draw(&menu(to)));
            new.wipe = wipe_of(Some((to > from, TABS[to].place() != TABS[from].place())));
            for t in [0.1, 0.25, 0.5] {
                overlay::save_wipe(&old, &new, 1.0, t, &to_file(&format!("wipe-{name}-{}", (t * 100.0) as u32)));
            }
        }
        // Over the picture named in this folder's `background.txt`.
        if std::env::var_os("LARP_DATA_DIR").is_some() {
            overlay::set_theme(0, 7);
            save("f10-picture", &menu(shadows), 1.0);
        }
        for scale in [4.0 / 3.0, 2.0] {
            // The second time its ground is kept, as at a press in the game.
            for _ in 0..2 {
                println!("a menu at scale {scale:.2}: {:?}", overlay::time_to_draw(&draw(&menu(1)), scale));
            }
        }
    }
}
