//! The settings menu (F1): keys, pads and the mouse on their way to it, and what it asks of this engine ([`Native`]).
//!
//! The window's thread only passes on what it hears; the panels' thread has the menu ([`Side`]), changes the settings and writes the player's files.
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::{Duration, Instant};

use lnx_native_input::pad::{A, B, DOWN, LEFT, LEFT_SHOULDER, PadState, RIGHT, RIGHT_SHOULDER, UP, X, Y};
use lnx_native_input::pad_bindings::{self, Action, Combo};
use lnx_native_input::{dualsense, mnk, vibration};
use lnx_native_menu::does::Pad;
use lnx_native_menu::shown::{Layout, Live};
use lnx_native_menu::{Act, Engine, Functions, Measuring, Menu, Mouse, Ours, Painter, hud::Limit, poll};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{Changed, Pane, lock, picture, say};
use crate::{render, rows, settings, system};

static OPEN: AtomicBool = AtomicBool::new(false);
/// A key is waited for.
static WAITS: AtomicBool = AtomicBool::new(false);
/// Since when.
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
/// The program's own keys, a byte each: first person, the menu, the figures.
static KEYS: AtomicU32 = AtomicU32::new(0);
/// Where the mouse is over the picture: a wheel's message has another place.
static AT: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

pub(super) fn is_open() -> bool {
    OPEN.load(Acquire)
}

pub(super) fn waits_for_key() -> bool {
    WAITS.load(Acquire)
}

/// What the menu hears of.
pub(super) enum Heard {
    /// It opens or closes.
    Turn,
    Press(Act),
    /// A key while one is waited for.
    Key(u8),
    /// A key for LNX-xsp's own menu, which knows itself what it does there.
    Down(u8),
    Mouse(Mouse, [f32; 2]),
    /// An option was changed elsewhere.
    Keep(&'static str, &'static str),
    /// So was a line of the keys' file.
    KeepLine(&'static str, String),
    /// The settings were measured in the game.
    Measured(Vec<lnx_game::tune::Lever>, Result<lnx_game::tune::Verdict, lnx_game::tune::Stop>),
    /// The keyboard has this layout of Windows' (`HKL`), another one than before or not.
    Keyboard(isize),
}

fn hear(what: Heard) {
    say(Changed::Menu(what));
}

/// The keys of the program itself that do something here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum OwnKey {
    Menu,
    Figures,
    FirstPerson,
}

pub(super) fn own_key(vk: usize) -> Option<OwnKey> {
    let [first_person, menu, figures, _] = KEYS.load(Relaxed).to_le_bytes();
    let is = |key: u8| key != 0 && usize::from(key) == vk;
    match () {
        () if is(menu) => Some(OwnKey::Menu),
        () if is(figures) => Some(OwnKey::Figures),
        () if is(first_person) => Some(OwnKey::FirstPerson),
        () => None,
    }
}

/// The keys of the menu, and whether each goes on while it is held.
const PRESSES: [(u8, Act, bool); 13] = [
    (0x26, Act::Up, true),
    (0x28, Act::Down, true),
    (0x25, Act::Left, true),
    (0x27, Act::Right, true),
    (0x0D, Act::Confirm, false),
    (0x1B, Act::Back, false),
    (0x09, Act::NextPage, false),
    (0x21, Act::PrevPage, false),
    (0x22, Act::NextPage, false),
    (b'Q', Act::PrevPage, false),
    (b'E', Act::NextPage, false),
    (0x20, Act::Reset, false),
    (b'F', Act::ResetPage, false),
];

/// A key went down while the menu is open (`first`: it was up before). It is the menu's, whatever it does.
pub(super) fn key(vk: u8, first: bool) -> bool {
    if ours().menu {
        // (Those that move, and the one that takes back a letter, go on while they are held.)
        if first || matches!(vk, 0x25..=0x28 | 0x08) {
            hear(Heard::Down(vk));
        }
        return true;
    }
    if let Some(&(_, act, goes_on)) = PRESSES.iter().find(|(key, ..)| *key == vk)
        && (first || goes_on)
    {
        hear(Heard::Press(act));
    }
    true
}

/// A key went down or up while one is waited for. Shift, Ctrl and Alt count when they are let go: held, they may begin Alt+Tab.
pub(super) fn key_to_bind(vk: u8, down: bool, first: bool) {
    let modifier = matches!(vk, 0x10..=0x12);
    if modifier != down && (first || !down) {
        hear(Heard::Key(vk));
    }
}

/// The button of the mouse that a message presses, as the key that is waited for `since` so long. The second press of a double click on the row that asked
/// for the key is none.
fn button_to_bind(message: u32, wparam: usize, since: Duration) -> Option<u8> {
    const DOUBLE_CLICK: Duration = Duration::from_millis(500);
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const MIDDLE: u8 = 4;
    const SIDES: [u8; 2] = [5, 6];
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => (since > DOUBLE_CLICK).then_some(LEFT),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => Some(RIGHT),
        WM_MBUTTONDOWN => Some(MIDDLE),
        WM_XBUTTONDOWN => Some(SIDES[usize::from((wparam >> 16) as u16 == 2)]),
        _ => None,
    }
}

/// The mouse over the window, whose picture is as large as the window inside.
pub(super) fn pointer(window: HWND, message: u32, wparam: usize, lparam: isize) {
    const LEFT_DOWN: usize = 1;
    if matches!(message, WM_MOUSEMOVE | WM_LBUTTONDOWN) {
        *lock(&AT) = place(window, lparam);
    }
    let at = *lock(&AT);
    if waits_for_key() && matches!(message, WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK | WM_XBUTTONDOWN..=WM_XBUTTONDBLCLK) {
        let since = lock(&SINCE).map_or(Duration::MAX, |at| at.elapsed());
        if let Some(vk) = button_to_bind(message, wparam, since) {
            hear(Heard::Key(vk));
        }
        return;
    }
    match message {
        WM_MOUSEMOVE => hear(Heard::Mouse(Mouse::Move(wparam & LEFT_DOWN != 0), at)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => hear(Heard::Mouse(Mouse::Click, at)),
        WM_MOUSEWHEEL => {
            let notches = i32::from((wparam >> 16) as i16) / WHEEL_DELTA as i32;
            hear(Heard::Mouse(Mouse::Wheel(notches.clamp(-5, 5)), at));
        }
        _ => {}
    }
}

/// Where a message of the mouse's is in the picture.
pub(super) fn place(window: HWND, lparam: isize) -> [f32; 2] {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain question about the engine's window.
    unsafe { GetClientRect(window, &mut r) };
    let [w, h] = picture().map(|n| n as f32);
    let (x, y) = (f32::from(lparam as i16), f32::from((lparam >> 16) as i16));
    [x * w / r.right.max(1) as f32, y * h / r.bottom.max(1) as f32]
}

/// How large the player wants the menu.
pub(super) fn times() -> f32 {
    f32::from_bits(SIZE.load(Relaxed))
}

/// The buttons of a pad for the menu.
const BUTTONS: [(u32, Act); 10] = [
    (UP, Act::Up),
    (DOWN, Act::Down),
    (LEFT, Act::Left),
    (RIGHT, Act::Right),
    (A, Act::Confirm),
    (B, Act::Back),
    (LEFT_SHOULDER, Act::PrevPage),
    (RIGHT_SHOULDER, Act::NextPage),
    (X, Act::Reset),
    (Y, Act::ResetPage),
];
const WAYS: u32 = UP | DOWN | LEFT | RIGHT;

/// What a pad holds for the menu: its buttons, with the left stick as the cross.
pub(super) fn held(pad: &PadState) -> u32 {
    let stick = [(pad.left_y > 0.5, UP), (pad.left_y < -0.5, DOWN), (pad.left_x < -0.5, LEFT), (pad.left_x > 0.5, RIGHT)];
    stick.iter().filter(|(on, _)| *on).fold(pad.buttons, |all, (_, way)| all | way)
}

/// The presses of a pad from what it holds: each button once, a way again and again while it is held.
#[derive(Default)]
struct Pads {
    before: u32,
    again: Option<(u32, Instant)>,
}

impl Pads {
    const AFTER: Duration = Duration::from_millis(350);
    const EVERY: Duration = Duration::from_millis(90);

    fn step(&mut self, held: u32, now: Instant) -> Vec<Act> {
        let mut new = held & !std::mem::replace(&mut self.before, held);
        match self.again {
            _ if new & WAYS != 0 => self.again = Some((new & WAYS & (new & WAYS).wrapping_neg(), now + Self::AFTER)),
            Some((way, _)) if held & way == 0 => self.again = None,
            Some((way, at)) if now >= at => {
                new |= way;
                self.again = Some((way, now + Self::EVERY));
            }
            _ => {}
        }
        // (Both shoulders at once, for the combination that closes the menu, turn no page.)
        if new & (LEFT_SHOULDER | RIGHT_SHOULDER) == LEFT_SHOULDER | RIGHT_SHOULDER {
            new &= !(LEFT_SHOULDER | RIGHT_SHOULDER);
        }
        BUTTONS.iter().filter(|(button, _)| new & button != 0).map(|(_, act)| *act).collect()
    }
}

/// Which of LNX-xsp's own panels stand in the place of this engine's: F9's in that of F3's (`LNX_NATIVE_F9=0`: not), and F10's in that of F1's
/// (`LNX_NATIVE_F10=0`).
pub(super) fn ours() -> Ours {
    static OURS: std::sync::OnceLock<Ours> = std::sync::OnceLock::new();
    *OURS.get_or_init(|| Ours { menu: lnx_native_ours::on("F10"), figures: lnx_native_ours::on("F9") })
}

/// The menu as the panels' thread has it.
pub(super) struct Side {
    menu: Menu,
    painter: Painter,
    /// The menu as it was painted last: where, and where its parts are in it.
    laid: Option<([u32; 2], Layout)>,
    /// The same of LNX-xsp's own: where, how large, and what a click means where.
    hot: Option<([u32; 2], f32, Vec<([f32; 4], u32)>)>,
    pads: Pads,
    /// It is to be painted anew.
    changed: bool,
}

impl Side {
    pub(super) fn new(folder: &Path) -> Side {
        let controls = lnx_native_input::controls_path().unwrap_or_else(|| folder.join("controls.ini"));
        let mut menu = Menu::with(folder, controls, Box::new(Native), ours());
        // (There is no window yet to tell of its keyboard: this thread has the player's.)
        menu.has_keyboard(super::keyboard_here());
        Side { menu, painter: Painter::default(), laid: None, hot: None, pads: Pads::default(), changed: false }
    }

    fn opens(&mut self) {
        self.menu.open();
        // (What is held now, for the combination that opened it, is no press.)
        self.pads = Pads { before: held(&lnx_native_input::pads_now()), again: None };
    }

    fn close(&mut self) {
        self.menu.close();
    }

    pub(super) fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    pub(super) fn painter(&mut self) -> &mut Painter {
        &mut self.painter
    }

    /// A value of the menu's own file that has no row.
    pub(super) fn kept(&self, key: &str) -> Option<&str> {
        self.menu.kept(key)
    }

    pub(super) fn keep_own(&mut self, key: &str, value: Option<&str>) {
        self.menu.keep(key, value);
    }

    pub(super) fn hears(&mut self, what: Heard) {
        match what {
            Heard::Turn if self.menu.is_open() => self.close(),
            Heard::Turn => self.opens(),
            Heard::Measured(levers, end) => {
                if !self.menu.is_open() {
                    self.opens();
                }
                self.menu.measured(&levers, &end);
            }
            Heard::Keep(key, value) => self.menu.choose(key, value),
            Heard::KeepLine(line, value) => self.menu.choose_line(line, &value),
            Heard::Keyboard(layout) => self.menu.has_keyboard(layout),
            _ if !self.menu.is_open() => return,
            Heard::Press(act) => {
                self.menu.from_pad(false);
                self.menu.act(act);
            }
            Heard::Key(vk) => self.menu.key(vk),
            Heard::Down(vk) => {
                self.menu.from_pad(false);
                self.menu.down(vk);
            }
            Heard::Mouse(what, at) if self.menu.is_ours() => {
                let Some((from, scale, hot)) = &self.hot else { return };
                let [x, y] = [0, 1].map(|i| (at[i] - from[i] as f32) / scale);
                // (What was drawn last lies over the rest.)
                let on = hot.iter().rev().find(|([l, t, r, b], _)| x >= *l && x < *r && y >= *t && y < *b).map(|h| h.1);
                if !self.menu.mouse_ours(what, on) {
                    return;
                }
            }
            Heard::Mouse(what, at) => {
                let Some(([x, y], laid)) = &self.laid else { return };
                let (x, y) = (at[0] - *x as f32, at[1] - *y as f32);
                let again = self.menu.mouse(what, laid, x, y);
                if !again {
                    return;
                }
            }
        }
        self.settled();
    }

    /// What came of a file the player was asked for.
    pub(super) fn turn(&mut self) {
        let mut anew = self.menu.turn();
        if self.menu.is_open() {
            // (C, Enter, the mouse's first button. What is held is looked at, as nobody tells of it.)
            let down = |vk: u8| poll::focused() && poll::down(vk);
            let pad = lnx_native_input::pads_now();
            anew |= self.menu.held(down(b'C') || pad.left_trigger > 0.5, down(0x0D) || pad.buttons & A != 0, down(0x01));
        }
        if anew {
            self.settled();
        }
    }

    /// The presses of the pads, which nobody else reads while the menu is open.
    pub(super) fn pads(&mut self, now: Instant) {
        if !self.menu.is_open() {
            return;
        }
        for act in self.pads.step(held(&lnx_native_input::pads_now()), now) {
            self.menu.from_pad(true);
            // (A button of a pad is no key: B leaves the control as it was, and nothing else answers.)
            if self.menu.waits_for_key() {
                if act == Act::Back {
                    self.menu.no_key();
                }
            } else {
                self.menu.act(act);
            }
            self.settled();
        }
    }

    /// Whoever asks from elsewhere knows how it stands.
    fn settled(&mut self) {
        self.changed = true;
        OPEN.store(self.menu.is_open(), Release);
        let waits = self.menu.waits_for_key();
        if waits != waits_for_key() {
            *lock(&SINCE) = waits.then(Instant::now);
            WAITS.store(waits, Release);
            mnk::set_capturing_rebind(waits);
        }
    }

    /// LNX-xsp's own menu for a picture so large, in the middle of it.
    fn sheet(&mut self, picture: [u32; 2]) -> (Pane, u8) {
        let sheet = self.menu.sheet();
        let scale = lnx_native_ours::overlay::middle(&sheet.panel, picture, times());
        let drawn = lnx_native_ours::drawn(&sheet.panel, scale);
        let at = [0, 1].map(|i| picture[i].saturating_sub(drawn.size[i]) / 2);
        self.hot = Some((at, scale, sheet.panel.hot));
        (Pane { solid: sheet.solid, ..Pane::new(at, drawn.size, drawn.texels) }, self.menu.seen_through())
    }

    /// The menu for a picture so large, if it is to be painted anew (`anew`: it is in any case; `numbers`: how the game runs was counted anew), with how much of the game shows around it, in percent;
    /// `Some(None)`: it is closed.
    pub(super) fn paint(&mut self, picture: [u32; 2], anew: bool, numbers: bool, (live, limit): (Live, Option<Limit>)) -> Option<Option<(Pane, u8)>> {
        let again = anew | numbers;
        let changed = std::mem::take(&mut self.changed) || anew && self.menu.is_ours();
        if !changed && !(again && self.menu.is_open()) {
            return None;
        }
        if !self.menu.is_open() {
            (self.laid, self.hot) = (None, None);
            self.painter.closed();
            return Some(None);
        }
        if self.menu.is_ours() {
            // (Nothing on it goes by what the game runs at.)
            return if changed { Some(Some(self.sheet(picture))) } else { None };
        }
        let view = self.menu.view(live, limit);
        let painted = self.painter.menu(&view, picture, times());
        self.laid = painted.as_ref().map(|p| (p.at, p.laid.clone()));
        Some(painted.map(|p| (p.into(), self.menu.seen_through())))
    }
}

/// How large the player wants the menu.
static SIZE: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// This engine, as the menu asks for it.
struct Native;

impl Engine for Native {
    fn give(&self, key: &str, value: &str) -> Result<(), String> {
        settings::try_out(key, value)
    }

    fn own(&self, key: &str) -> Option<f64> {
        settings::own(key)
    }

    fn fixed(&self, key: &str) -> Option<(String, &'static str)> {
        settings::fixed(key)
    }

    fn row(&self, key: &str, value: &str) -> bool {
        rows::set(key, value)
    }

    fn not_here(&self, key: &str) -> Option<&'static str> {
        rows::not_here(key)
    }

    fn pad(&self, what: Pad, value: &str) -> bool {
        let number = value.trim().parse::<f32>().ok();
        match what {
            Pad::Number(key) => dualsense::number_is(key, number),
            Pad::Word(key) => dualsense::say(key, value),
            Pad::Haptics => dualsense::set_haptics(value),
            Pad::Vibration => number.map(|part| vibration::set_strength(vibration::STRENGTH_KEY, 100.0 * part)).is_some(),
            Pad::Instead(key) => lnx_native_input::situations::press_instead(key, number),
            Pad::Extra(name) => {
                let Some(button) = pad_bindings::button_index(name) else { return false };
                pad_bindings::set(Combo { modifier: None, button }, pressed(number.unwrap_or(0.0) as usize));
                true
            }
        }
    }

    fn controls(&self, whole: &str) -> Result<(), String> {
        lnx_native_input::follow_controls(whole)
    }

    fn prompts(&self, value: &str) -> Result<(), String> {
        let mode = mnk::PromptMode::ALL.into_iter().find(|mode| mode.as_str() == value).unwrap_or_default();
        mnk::set_prompt_mode(mode).map(|_| ())
    }

    fn functions(&self, keys: Functions) {
        let keys = [keys.first_person, keys.menu, keys.panel, 0];
        KEYS.store(u32::from_le_bytes(keys), Relaxed);
        lnx_native_input::set_own_keys(&keys);
    }

    fn restart(&self, small: bool) {
        // (What this start was given as variables of the player's files is read there anew, and the console as the menu has it now.)
        let console = if small { "series-s" } else { "series-x" }.to_owned();
        system::again(vec![("LNX_NATIVE_CONSOLE", console)], crate::start::said_by_the_files());
    }

    fn quit(&self) {
        system::end("the player leaves it from the settings");
    }

    fn mine(&self, key: &str) -> Option<lnx_native_menu::Mine> {
        settings::shown().into_iter().find(|of| of.def.key == key).map(|of| lnx_native_menu::Mine { pick: of.pick, usual: of.usual })
    }

    fn choose_mine(&self, key: &str, pick: Option<usize>) -> Result<(), String> {
        settings::choose(key, pick)
    }

    fn runs(&self, key: &str) -> Option<String> {
        match key {
            "upscaler" => render::xess::status(),
            // (Off it says so itself, which the row does already.)
            "frame_generation" | "frame_generator" => Some(render::generate::status()).filter(|_| settings::wanted(lnx_native_game::settings::Target::FrameGeneration).is_some_and(|n| n > 0.0)),
            "total_frame_rate" => render::frames::all_status(),
            "fsr_rr" => render::fsr::regeneration::status(),
            "path_tracing" => render::path_tracing::status(),
            "anti_lag" => render::antilag::status(),
            "neural_rendering" => Some(render::neural::status()),
            "neural_level" => Some(render::neural::level_status()),
            key if key.starts_with("color_") => Some(render::filters_line()),
            _ => None,
        }
    }

    fn before(&self, on: bool) {
        render::show_before_filters(on);
    }

    fn size(&self, of: f32) {
        SIZE.store(of.to_bits(), Relaxed);
    }

    fn large_card(&self) -> bool {
        // (A card of 8 GB has a little less, one of 10 has more than 9.)
        render::card_memory() > 9 << 30
    }

    fn screen(&self) -> Option<(u32, u32)> {
        system::window::first_screen().map(|[w, h]| (w, h))
    }

    fn has_dlss(&self) -> bool {
        render::has_dlss()
    }

    fn may_anti_lag(&self) -> bool {
        render::antilag::may_be()
    }

    fn is_rx_9000(&self) -> bool {
        render::is_rx_9000()
    }

    fn small_console(&self) -> bool {
        system::model().ends_with('S')
    }

    fn can_measure(&self) -> Option<Option<f64>> {
        crate::tune::can_begin()
    }

    fn measure(&self, run: Measuring) {
        crate::tune::begin(run);
    }
}

/// What a button presses that has the number `n` in the menu: the pad's buttons in the order of its lists; 0: what it does by itself.
fn pressed(n: usize) -> Action {
    use lnx_native_input::pad::{LEFT_STICK, MENU, RIGHT_STICK, VIEW};
    const TRIGGERS: [u32; 2] = [lnx_native_input::hotkeys::LT, lnx_native_input::hotkeys::RT];
    const ORDER: [u32; 16] =
        [A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER, TRIGGERS[0], TRIGGERS[1], LEFT_STICK, RIGHT_STICK, UP, DOWN, LEFT, RIGHT, MENU, VIEW];
    n.checked_sub(1).and_then(|i| ORDER.get(i)).map_or(Action::Title, |&button| Action::Pad(button))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window is told of another layout of its keyboard, and asks for it as it gets the focus.
    #[test]
    fn the_window_says_which_keyboard_it_has() {
        assert_eq!(super::super::layout_told(WM_INPUTLANGCHANGE, 0x0409_0409), Some(0x0409_0409));
        assert_eq!(super::super::layout_told(WM_SETFOCUS, 7), Some(super::super::keyboard_here()));
        assert_eq!([WM_KILLFOCUS, WM_KEYDOWN, WM_INPUTLANGCHANGEREQUEST].map(|m| super::super::layout_told(m, 7)), [None; 3]);
    }

    /// Either click is a key while one is waited for, like the other buttons, but for the second press of a double click on the row that asked for it.
    #[test]
    fn a_button_of_the_mouse_is_a_key_while_one_is_waited_for() {
        let long = Duration::from_secs(2);
        let x = |button: usize| button << 16;
        for (message, wparam, vk) in [(WM_LBUTTONDOWN, 1, 1), (WM_RBUTTONDOWN, 2, 2), (WM_RBUTTONDBLCLK, 2, 2), (WM_MBUTTONDOWN, 0, 4), (WM_XBUTTONDOWN, x(1), 5), (WM_XBUTTONDOWN, x(2), 6)] {
            assert_eq!(button_to_bind(message, wparam, long), Some(vk), "{message:#x}");
        }
        for message in [WM_LBUTTONDOWN, WM_LBUTTONDBLCLK] {
            assert_eq!(button_to_bind(message, 1, Duration::from_millis(150)), None, "{message:#x}");
        }
        assert_eq!(button_to_bind(WM_RBUTTONDOWN, 2, Duration::ZERO), Some(2));
        for message in [WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_LBUTTONUP, WM_RBUTTONUP] {
            assert_eq!(button_to_bind(message, 0, long), None, "{message:#x}");
        }
    }

    #[test]
    fn a_way_goes_on_while_it_is_held_and_a_button_does_not() {
        let (mut pads, t) = (Pads::default(), Instant::now());
        let ms = |n: u64| t + Duration::from_millis(n);
        assert_eq!(pads.step(DOWN | A, t), [Act::Down, Act::Confirm]);
        assert!(pads.step(DOWN | A, ms(300)).is_empty());
        assert_eq!(pads.step(DOWN | A, ms(360)), [Act::Down]);
        assert!(pads.step(DOWN | A, ms(400)).is_empty());
        assert_eq!(pads.step(DOWN, ms(460)), [Act::Down]);
        assert!(pads.step(0, ms(470)).is_empty() && pads.step(0, ms(900)).is_empty());
        // The combination that closes the menu turns no page on its way.
        assert!(pads.step(LEFT_SHOULDER | RIGHT_SHOULDER, ms(1000)).is_empty());
        assert_eq!(pads.step(RIGHT_SHOULDER, ms(1010)), []);
        let stick = PadState { left_y: -0.9, ..PadState::default() };
        assert_eq!(held(&stick), DOWN);
    }

    #[test]
    fn an_edges_button_presses_the_one_the_menu_names() {
        assert_eq!([0, 1, 5, 11, 16, 17].map(pressed), [Action::Title, Action::Pad(A), Action::Pad(LEFT_SHOULDER), Action::Pad(UP), Action::Pad(lnx_native_input::pad::VIEW), Action::Title]);
    }

    /// Every row that is not grey has an effect here: this engine knows each setting it is, takes each of its values, and knows each option of the pads and
    /// each row by its name.
    #[test]
    fn every_live_row_is_taken_by_this_engine() {
        for (key, value) in lnx_native_menu::does::every_word() {
            match key {
                lnx_native_menu::does::Goes::Setting(key) => {
                    assert!(settings::knows(key, value), "{key} = {value}");
                    assert!(!settings::nobody_hears(key), "{key}: nothing here hears of it");
                }
                lnx_native_menu::does::Goes::Row(key) => assert!(matches!(rows::about(key).map(|r| r.does), Some(rows::Does::Now(values)) if values.contains(&value)), "{key} = {value}"),
                lnx_native_menu::does::Goes::Pad(Pad::Word(key)) => assert!(dualsense::knows(key, value), "{key} = {value}"),
                lnx_native_menu::does::Goes::Pad(Pad::Number(key)) => assert!(dualsense::is(key) && (value.is_empty() || value.parse::<f32>().is_ok()), "{key} = {value}"),
                lnx_native_menu::does::Goes::Pad(Pad::Extra(name)) => assert!(pad_bindings::button_index(name).is_some(), "{name}"),
                lnx_native_menu::does::Goes::Pad(Pad::Instead(key)) => {
                    assert!(lnx_native_input::situations::is(key) && value.parse::<u8>().is_ok_and(|n| (1..=16).contains(&n)), "{key} = {value}");
                }
                lnx_native_menu::does::Goes::Pad(Pad::Vibration) => assert!(value.parse::<f32>().is_ok(), "{value}"),
                lnx_native_menu::does::Goes::Pad(Pad::Haptics) => assert!(matches!(value, "auto" | "0" | "1"), "{value}"),
            }
        }
    }
}
