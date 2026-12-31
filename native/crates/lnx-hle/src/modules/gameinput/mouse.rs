//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// Longest gas ramp `controls.ini` may ask for.
pub(crate) const GAS_RAMP_MAX_MS: u16 = 5000;

pub(crate) const MIN_SENS: f32 = 0.05;

pub(crate) const MAX_SENS: f32 = 10.0;

/// The controls `controls.ini` binds and F1's keys page rebinds, in order.
pub(crate) const CONTROLS: &[ControlMeta] = &[
    ControlMeta {
        key: "move_up",
        aliases: &["moveup"],
        default_text: "W",
    },
    ControlMeta {
        key: "move_down",
        aliases: &["movedown"],
        default_text: "S",
    },
    ControlMeta {
        key: "move_left",
        aliases: &["moveleft"],
        default_text: "A",
    },
    ControlMeta {
        key: "move_right",
        aliases: &["moveright"],
        default_text: "D",
    },
    ControlMeta {
        key: "sprint",
        aliases: &["a"],
        default_text: "Shift",
    },
    ControlMeta {
        key: "jump",
        aliases: &["x"],
        default_text: "Space",
    },
    ControlMeta {
        key: "reload",
        aliases: &["b"],
        default_text: "R",
    },
    ControlMeta {
        key: "enter_vehicle",
        aliases: &["y"],
        default_text: "F",
    },
    ControlMeta {
        key: "interact",
        aliases: &[],
        default_text: "E",
    },
    ControlMeta {
        key: "weapon_wheel",
        aliases: &["lb"],
        default_text: "Tab",
    },
    ControlMeta {
        key: "cover",
        aliases: &["rb"],
        default_text: "Q",
    },
    ControlMeta {
        key: "crouch",
        aliases: &["ls"],
        default_text: "Ctrl",
    },
    ControlMeta {
        key: "look_behind",
        aliases: &["rs"],
        default_text: "C",
    },
    ControlMeta {
        key: "focus",
        aliases: &[],
        default_text: "CapsLock",
    },
    ControlMeta {
        key: "menu",
        aliases: &["start"],
        default_text: "Esc",
    },
    ControlMeta {
        key: "view",
        aliases: &["back", "select"],
        default_text: "V",
    },
    ControlMeta {
        key: "dpad_up",
        aliases: &["dpadup"],
        default_text: "Up",
    },
    ControlMeta {
        key: "dpad_down",
        aliases: &["dpaddown"],
        default_text: "Down",
    },
    ControlMeta {
        key: "dpad_left",
        aliases: &["dpadleft"],
        default_text: "Left",
    },
    ControlMeta {
        key: "dpad_right",
        aliases: &["dpadright"],
        default_text: "Right",
    },
    ControlMeta {
        key: "shoot_key",
        aliases: &["rt"],
        default_text: "X",
    },
    ControlMeta {
        key: "aim_key",
        aliases: &["lt"],
        default_text: "Z",
    },
    ControlMeta {
        key: "handbrake",
        aliases: &[],
        default_text: "Space",
    },
    ControlMeta {
        key: "right_stick_mouse",
        aliases: &["rightstickmouse"],
        default_text: "Alt",
    },
    ControlMeta {
        key: "walk",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "horn",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "radio_wheel",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "headlights",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "left_stick_drag",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "right_stick_drag",
        aliases: &[],
        default_text: "none",
    },
    ControlMeta {
        key: "flight_throttle_up",
        aliases: &["flightthrottleup"],
        default_text: "MOUSE1, NUMADD",
    },
    ControlMeta {
        key: "flight_throttle_down",
        aliases: &["flightthrottledown"],
        default_text: "MOUSE2, NUMSUBTRACT",
    },
    ControlMeta {
        key: "flight_yaw_left",
        aliases: &["flightyawleft"],
        default_text: "Q, NUM7",
    },
    ControlMeta {
        key: "flight_yaw_right",
        aliases: &["flightyawright"],
        default_text: "E, NUM9",
    },
    ControlMeta {
        key: "flight_pitch_down",
        aliases: &["flightpitchdown"],
        default_text: "W, NUM8",
    },
    ControlMeta {
        key: "flight_pitch_up",
        aliases: &["flightpitchup"],
        default_text: "S, NUM5",
    },
    ControlMeta {
        key: "flight_roll_left",
        aliases: &["flightrollleft"],
        default_text: "A, NUM4",
    },
    ControlMeta {
        key: "flight_roll_right",
        aliases: &["flightrollright"],
        default_text: "D, NUM6",
    },
    ControlMeta {
        key: "flight_fire",
        aliases: &["flightfire"],
        default_text: "SPACE, NUM0",
    },
    ControlMeta {
        key: "flight_gear",
        aliases: &["flightgear"],
        default_text: "G",
    },
    // Keys of this program's own ([`FUNCTION_KEYS`]), no control of the title's.
    ControlMeta {
        key: "first_person_key",
        aliases: &[],
        default_text: "F7",
    },
    ControlMeta {
        key: "menu_key",
        aliases: &[],
        default_text: "F1",
    },
    ControlMeta {
        key: "panel_key",
        aliases: &[],
        default_text: "F3",
    },
];

/// The function keys that can be changed, for a mod may have the same one: what switches the first-person view, what
/// opens the settings menu and what shows the frame-rate counter. One of F1 to F12 that
/// nothing else here uses ([`refused`]), or none, but for the settings menu, which always has one
/// ([`always_has_a_key`]). They are of no layout: a change of one leaves the layout what it is, and a layout chosen
/// leaves them.
const FUNCTION_KEYS: [(&str, u8); 3] =
    [("first_person_key", 0x76), ("menu_key", 0x70), ("panel_key", 0x72)];

/// Their places in it.
const EYES: usize = 0;


const SETTINGS: usize = 1;

const PANEL: usize = 2;

fn function_place(control: &str) -> Option<usize> {
    FUNCTION_KEYS.iter().position(|(key, _)| *key == control)
}

/// Whether the control is one of this program's own keys ([`FUNCTION_KEYS`]).
pub(crate) fn is_function_key(control: &str) -> bool {
    function_place(control).is_some()
}

/// Whether `vk` can be one of [`FUNCTION_KEYS`]: F1 to F12.
fn of_function_keys(vk: u8) -> bool {
    matches!(vk, 0x70..=0x7B)
}

/// What the file's text for one of [`FUNCTION_KEYS`] gives it, 0 for none; nothing for a key it cannot be.
fn function_key(text: &str) -> Option<u8> {
    match clean_binding(text)?.as_str() {
        "none" => Some(0),
        name => parse_vk(name).filter(|&vk| of_function_keys(vk)),
    }
}

/// [`FUNCTION_KEYS`] by the file's lines, their own without one.
///
/// The settings menu has its key first, always one, and nothing takes it: a menu that cannot be opened could not be
/// used to mend it. Then the counter. The other, where it names a key of these two, keeps its own, or has none where
/// that one is gone too.
fn function_keys(entries: &HashMap<String, String>) -> [u8; 3] {
    let named = FUNCTION_KEYS.map(|(key, _)| entries.get(key).and_then(|text| function_key(text)));
    // The key a place has beside those `taken`.
    let beside = |place: usize, taken: &[u8]| {
        let free = |vk: &u8| *vk == 0 || !taken.contains(vk);
        named[place].filter(free).or(Some(FUNCTION_KEYS[place].1).filter(free)).unwrap_or(0)
    };
    let menu = named[SETTINGS].filter(|&vk| vk != 0).unwrap_or(FUNCTION_KEYS[SETTINGS].1);
    let panel = beside(PANEL, &[menu]);
    [beside(EYES, &[menu, panel]), menu, panel]
}

fn parse_vk(name: &str) -> Option<u8> {
    let s = name.trim().to_ascii_uppercase();
    if s.len() == 1 {
        let b = s.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(b);
        }
    }
    if let Some(hex) = s.strip_prefix("0X") {
        if let Ok(v) = u8::from_str_radix(hex, 16) {
            return Some(v);
        }
    }
    match s.as_str() {
        "MOUSE1" | "LMB" | "LEFTMOUSE" => Some(0x01),
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => Some(0x02),
        "MOUSE3" | "MMB" => Some(0x04),
        "MOUSE4" | "XBUTTON1" => Some(0x05),
        "MOUSE5" | "XBUTTON2" => Some(0x06),
        "SPACE" | "SPACEBAR" => Some(0x20),
        "SHIFT" => Some(0x10),
        "LSHIFT" | "LEFT_SHIFT" | "LEFTSHIFT" => Some(0xA0),
        "RSHIFT" | "RIGHT_SHIFT" | "RIGHTSHIFT" => Some(0xA1),
        "CTRL" | "CONTROL" => Some(0x11),
        "LCTRL" | "LCONTROL" | "LEFT_CTRL" | "LEFTCTRL" => Some(0xA2),
        "RCTRL" | "RCONTROL" | "RIGHT_CTRL" | "RIGHTCTRL" => Some(0xA3),
        "ALT" | "MENU" => Some(0x12),
        "LALT" | "LMENU" | "LEFT_ALT" | "LEFTALT" => Some(0xA4),
        "RALT" | "RMENU" | "RIGHT_ALT" | "RIGHTALT" => Some(0xA5),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "BACKSPACE" | "BACK" => Some(0x08),
        "UP" | "ARROW_UP" => Some(0x26),
        "DOWN" | "ARROW_DOWN" => Some(0x28),
        "LEFT" | "ARROW_LEFT" => Some(0x25),
        "RIGHT" | "ARROW_RIGHT" => Some(0x27),
        "CAPSLOCK" | "CAPS" => Some(0x14),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "NUM0" | "NUMPAD0" => Some(0x60),
        "NUM1" | "NUMPAD1" => Some(0x61),
        "NUM2" | "NUMPAD2" => Some(0x62),
        "NUM3" | "NUMPAD3" => Some(0x63),
        "NUM4" | "NUMPAD4" => Some(0x64),
        "NUM5" | "NUMPAD5" => Some(0x65),
        "NUM6" | "NUMPAD6" => Some(0x66),
        "NUM7" | "NUMPAD7" => Some(0x67),
        "NUM8" | "NUMPAD8" => Some(0x68),
        "NUM9" | "NUMPAD9" => Some(0x69),
        "NUMMULTIPLY" | "NUMPADMULTIPLY" | "NUM*" => Some(0x6A),
        "NUMADD" | "NUMPADADD" | "NUMPLUS" | "NUM+" => Some(0x6B),
        "NUMSUBTRACT" | "NUMPADSUBTRACT" | "NUMMINUS" | "NUM-" => Some(0x6D),
        "NUMDECIMAL" | "NUMPADDECIMAL" | "NUM." => Some(0x6E),
        "NUMDIVIDE" | "NUMPADDIVIDE" | "NUM/" => Some(0x6F),
        "MINUS" | "-" => Some(0xBD),
        "EQUALS" | "PLUS" | "=" => Some(0xBB),
        "COMMA" | "," => Some(0xBC),
        "PERIOD" | "DOT" | "." => Some(0xBE),
        "SLASH" | "/" => Some(0xBF),
        "SEMICOLON" | ";" => Some(0xBA),
        "LBRACKET" | "[" => Some(0xDB),
        "RBRACKET" | "]" => Some(0xDD),
        "BACKSLASH" | "\\" => Some(0xDC),
        "GRAVE" | "TILDE" | "`" => Some(0xC0),
        "QUOTE" | "'" => Some(0xDE),
        _ => None,
    }
}

fn vk_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    match vk {
        0x01 => "Mouse1".to_owned(),
        0x02 => "Mouse2".to_owned(),
        0x04 => "Mouse3".to_owned(),
        0x05 => "Mouse4".to_owned(),
        0x06 => "Mouse5".to_owned(),
        0x20 => "Space".to_owned(),
        0x10 => "Shift".to_owned(),
        0xA0 => "LShift".to_owned(),
        0xA1 => "RShift".to_owned(),
        0x11 => "Ctrl".to_owned(),
        0xA2 => "LCtrl".to_owned(),
        0xA3 => "RCtrl".to_owned(),
        0x12 => "Alt".to_owned(),
        0xA4 => "LAlt".to_owned(),
        0xA5 => "RAlt".to_owned(),
        0x09 => "Tab".to_owned(),
        0x0D => "Enter".to_owned(),
        0x1B => "Esc".to_owned(),
        0x08 => "Backspace".to_owned(),
        0x26 => "Up".to_owned(),
        0x28 => "Down".to_owned(),
        0x25 => "Left".to_owned(),
        0x27 => "Right".to_owned(),
        0x14 => "CapsLock".to_owned(),
        0x2D => "Insert".to_owned(),
        0x2E => "Delete".to_owned(),
        0x24 => "Home".to_owned(),
        0x23 => "End".to_owned(),
        0x21 => "PageUp".to_owned(),
        0x22 => "PageDown".to_owned(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "NumMultiply".to_owned(),
        0x6B => "NumAdd".to_owned(),
        0x6D => "NumSubtract".to_owned(),
        0x6E => "NumDecimal".to_owned(),
        0x6F => "NumDivide".to_owned(),
        0xBD => "Minus".to_owned(),
        0xBB => "Equals".to_owned(),
        0xBC => "Comma".to_owned(),
        0xBE => "Period".to_owned(),
        0xBF => "Slash".to_owned(),
        0xBA => "Semicolon".to_owned(),
        0xDB => "LBracket".to_owned(),
        0xDD => "RBracket".to_owned(),
        0xDC => "Backslash".to_owned(),
        0xC0 => "Grave".to_owned(),
        0xDE => "Quote".to_owned(),
        other => format!("0x{other:02X}"),
    }
}

/// What the player's own keyboard prints on key `vk`, where that is a sign of its layout: the keys right of the letters,
/// left of the 1 and beside the left Shift. Their names here are a US keyboard's: on an AZERTY one `$` was called
/// "Semicolon", and `!` had no name at all. `to_char` is the layout's (`MapVirtualKeyExW`): the character without
/// Shift, its highest bit set for an accent that waits for a letter. None for a key with no sign, which keeps its name.
fn sign_on_key(vk: u8, to_char: impl Fn(u8) -> u32) -> Option<String> {
    if !matches!(vk, 0xBA..=0xC2 | 0xDB..=0xDF | 0xE1 | 0xE2) {
        return None;
    }
    let sign = char::from_u32(to_char(vk) & 0xFFFF).filter(|c| !c.is_control() && !c.is_whitespace())?;
    // A letter as the other keys' (`Ù`), unless its capital is two (`ß`).
    let mut capital = sign.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(one), None) => Some(one.to_string()),
        _ => Some(sign.to_string()),
    }
}

/// What the layout of the window in front (none: this thread's) has on key `vk` ([`sign_on_key`]).
#[cfg(windows)]
fn layout_char(vk: u8) -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries; with no window in front the thread is 0, which is this one.
    unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()));
        MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_CHAR, layout)
    }
}

/// The keys the layout `layout` of Windows' (a handle, `HKL`) has where a US keyboard has its letters.
#[cfg(windows)]
fn letters_of(layout: isize) -> Letters {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK, MapVirtualKeyExW};
    // SAFETY: a plain query.
    letters_in_layout(|scan| unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK, layout as _) })
}

/// `text` ([`binding_text`]) with each key as the player's keyboard has it ([`sign_on_key`]). Signs stand between
/// points: a comma among commas is not seen.
fn as_printed(text: &str, to_char: impl Fn(u8) -> u32) -> String {
    let mut apart = ", ";
    let keys: Vec<String> = text
        .split(',')
        .map(str::trim)
        .map(|name| match parse_vk(name).and_then(|vk| sign_on_key(vk, &to_char)) {
            Some(sign) => {
                apart = " \u{b7} ";
                sign
            }
            None => name.to_owned(),
        })
        .collect();
    keys.join(apart)
}

fn normalize_rebind_vk(vk: u8) -> u8 {
    match vk {
        0xA0 | 0xA1 => 0x10, // LShift / RShift -> Shift
        0xA2 | 0xA3 => 0x11, // LCtrl / RCtrl -> Ctrl
        0xA4 | 0xA5 => 0x12, // LAlt / RAlt -> Alt
        other => other,
    }
}

pub(crate) fn parse_ini_text(text: &str) -> HashMap<String, String> {
    let mut custom = HashMap::new();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let t = line.split([';', '#']).next().unwrap_or("").trim();
        if t.is_empty() || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let key = k.trim().trim_start_matches('\u{FEFF}').to_ascii_lowercase();
            let val = v.trim().to_owned();
            if !key.is_empty() && !val.is_empty() {
                custom.insert(key, val);
            }
        }
    }
    custom
}

/// A `controls.ini`'s bytes as text, as [`read_controls`] decodes them.
pub(crate) fn decode_controls(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], word: fn([u8; 2]) -> u16| {
        let words = rest.chunks_exact(2).map(|c| word([c[0], c[1]]));
        char::decode_utf16(words)
            .map(|c| c.unwrap_or('\u{FFFD}'))
            .collect()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The keys `text` of a ready-made layout, by the names of a US keyboard, as they are on one with `letters`: the same
/// places, under the same fingers.
fn placed(text: &str, letters: &Letters) -> String {
    let one = |name: &str| match parse_vk(name) {
        Some(vk @ b'A'..=b'Z') => vk_name(letters[usize::from(vk - b'A')]),
        _ => name.to_owned(),
    };
    text.split(',').map(|name| one(name.trim())).collect::<Vec<_>>().join(", ")
}

/// The controls that do something in a seat or a puzzle only: their keys do another thing on foot, in the ready-made
/// layouts too.
fn not_on_foot(control: &str) -> bool {
    control.starts_with("flight")
        || matches!(control, "handbrake" | "horn" | "radio_wheel" | "headlights" | "left_stick_drag" | "right_stick_drag")
}

/// The lines of the controls on foot, by all their names, without those of `but`.
fn lines_on_foot(but: &[&str]) -> Vec<&'static str> {
    let rows = CONTROLS.iter().filter(|m| !is_function_key(m.key) && !not_on_foot(m.key) && !but.contains(&m.key));
    let names = rows.flat_map(|m| std::iter::once(m.key).chain(m.aliases.iter().copied()));
    names.chain(ROWLESS.iter().map(|(key, _)| *key).filter(|key| !but.contains(key))).collect()
}

/// The keys that `lines` of a file name.
fn keys_named(custom: &HashMap<String, String>, lines: &[&str]) -> Vec<u8> {
    let texts = lines.iter().filter_map(|line| custom.get(*line));
    texts.flat_map(|text| text.split(',').filter_map(|name| parse_vk(name.trim()))).collect()
}

/// Updates `key = value` inside an INI text in place while preserving comments,
/// sections, and unrelated lines. Removes duplicate `aliases` so old alias keys
/// cannot shadow a newly edited value.
fn upsert_ini_key(text: &str, key: &str, aliases: &[&str], value: &str) -> String {
    let matches_target = |k: &str| -> bool {
        k.eq_ignore_ascii_case(key) || aliases.iter().any(|a| k.eq_ignore_ascii_case(a))
    };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for raw_line in text.trim_start_matches('\u{FEFF}').lines() {
        let trimmed = raw_line.trim();
        let code = trimmed.split([';', '#']).next().unwrap_or("").trim();
        if !code.is_empty()
            && !code.starts_with('[')
            && let Some((lhs, _)) = code.split_once('=')
            && matches_target(lhs.trim())
        {
            if !replaced {
                out_lines.push(format!("{key} = {value}"));
                replaced = true;
            }
            continue;
        }
        out_lines.push(raw_line.to_owned());
    }
    if !replaced {
        if out_lines.is_empty() {
            out_lines.push(
                "# Mouse & Keyboard controls for lnx (editable live via F1 -> Keys)"
                    .to_owned(),
            );
        }
        out_lines.push(format!("{key} = {value}"));
    }
    let mut joined = out_lines.join(eol);
    joined.push_str(eol);
    joined
}

/// Whether the line `key` is one of the aircraft's keys (`flight_mouse` is a switch).
fn flies(key: &str) -> bool {
    key.starts_with("flight") && !matches!(key, "flight_mouse" | "flightmouse")
}

/// One of the aircraft's keys in a file and it is the whole of them ([`bindings_with`]): before a file gets its first, it says
/// them all, as they are on a keyboard with `letters`.
fn say_what_flies(raw_text: &mut String, entries: &mut HashMap<String, String>, letters: &Letters) {
    if parse_ini_text(raw_text).keys().any(|key| flies(key)) {
        return;
    }
    for (key, keys) in CLASSIC_PRESET.iter().filter(|(key, _)| flies(key)) {
        let here = placed(keys, letters);
        *raw_text = upsert_ini_key(raw_text, key, &[], &here);
        entries.insert((*key).to_owned(), here);
    }
}

/// A key text from a settings file checked and written the way the file
/// keeps it: each key name known (`none` for unbound), none otherwise.
pub(crate) fn clean_binding(text: &str) -> Option<String> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("unbound") {
        return Some("none".to_owned());
    }
    let names: Option<Vec<String>> = t.split(',').map(|p| parse_vk(p.trim()).map(vk_name)).collect();
    names.filter(|n| !n.is_empty()).map(|n| n.join(", "))
}

/// The Classic PC layout, mapped onto the title's Default pad scheme.
///
/// `controls.ini` names follow the pad buttons (`sprint` is Xbox A, ...).
/// Under the title's Default pad scheme those buttons perform different actions
/// (A jumps, L3 sprints, B crouches, X is melee, Y interacts). This table binds
/// traditional PC keys to the ini names that emit the matching pad button.
const CLASSIC_PRESET: &[(&str, &str)] = &[
    ("move_up", "W"),
    ("move_down", "S"),
    ("move_left", "A"),
    ("move_right", "D"),
    ("walk", "G"),
    // Space -> A (jump / climb; handbrake in a vehicle): the ini's `sprint`.
    ("sprint", "SPACE"),
    // X is melee in the game's Default layout.
    ("jump", "B"),
    // Shift -> L3 (run). Not `sprint` (that is A).
    ("crouch", "SHIFT"),
    // Ctrl -> B (crouch / rest).
    ("reload", "CTRL"),
    // F / E -> Y (interact on foot, enter / exit vehicle).
    ("enter_vehicle", "F, E"),
    ("interact", "none"),
    ("weapon_wheel", "TAB"),
    // The middle button can press RB while the other hand holds Tab (LB).
    ("cover", "Q, MOUSE3"),
    ("look_behind", "C"),
    ("focus", "CAPSLOCK"),
    ("confirm", "ENTER"),
    ("cancel", "BACKSPACE"),
    ("view", "V, M"),
    ("menu", "ESC"),
    ("pause", "P"),
    ("map", "none"),
    ("dpad_up", "UP, T"),
    ("dpad_down", "DOWN"),
    ("dpad_left", "LEFT"),
    ("dpad_right", "RIGHT"),
    ("aim_key", "Z"),
    ("shoot_key", "X"),
    ("handbrake", "SPACE"),
    ("right_stick_mouse", "ALT"),
    ("horn", "G"),
    // Q in a vehicle -> D-pad Left (radio on foot; indicator / vehicle menu at the wheel).
    ("radio_wheel", "Q"),
    ("headlights", "H"),
    // Added after the profile shipped (see `PRESET_ADDITIONS`): puzzle drag
    // on the mouse's side buttons, and classic PC flight keys (pilot seat only).
    ("left_stick_drag", "MOUSE4"),
    ("right_stick_drag", "R, MOUSE5"),
    // The two clicks work the throttle, as the game's prompt says; W/S lower and raise the nose, A/D roll,
    // Q/E work the rudder. The numpad has all of it too.
    ("flight_throttle_up", "MOUSE1, NUMADD"),
    ("flight_throttle_down", "MOUSE2, NUMSUBTRACT"),
    ("flight_yaw_left", "Q, NUM7"),
    ("flight_yaw_right", "E, NUM9"),
    ("flight_pitch_down", "W, NUM8"),
    ("flight_pitch_up", "S, NUM5"),
    ("flight_roll_left", "A, NUM4"),
    ("flight_roll_right", "D, NUM6"),
    ("flight_fire", "SPACE, NUM0"),
    ("flight_gear", "G"),
];

/// Lines of the layouts that have no row in F1, and the keys they have without one.
const ROWLESS: [(&str, &str); 5] = [("melee", "none"), ("confirm", "ENTER"), ("cancel", "BACKSPACE"), ("pause", "P"), ("map", "M")];

/// `text` without the lines that set any of `names` (comments and the rest stay).
fn remove_ini_keys(text: &str, names: &[&str]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let kept: Vec<&str> = text
        .trim_start_matches('\u{FEFF}')
        .lines()
        .filter(|raw_line| {
            let code = raw_line.split([';', '#']).next().unwrap_or("").trim();
            if code.is_empty() || code.starts_with('[') {
                return true;
            }
            match code.split_once('=') {
                Some((lhs, _)) => !names.iter().any(|n| lhs.trim().eq_ignore_ascii_case(n)),
                None => true,
            }
        })
        .collect();
    let mut joined = kept.join(eol);
    if !joined.is_empty() {
        joined.push_str(eol);
    }
    joined
}

/// Classic PC's flight keys in 2.1.0 (W / S throttle, IJKL pitch and roll),
/// written into players' files then; they move to the current ones.
const CLASSIC_FLIGHT_210: &[(&str, &str)] = &[
    ("flight_throttle_up", "W, NUMADD"),
    ("flight_throttle_down", "S, NUMSUBTRACT"),
    ("flight_yaw_left", "A, NUM7"),
    ("flight_yaw_right", "D, NUM9"),
    ("flight_pitch_down", "NUM8, I"),
    ("flight_pitch_up", "NUM5, K"),
    ("flight_roll_left", "NUM4, J"),
    ("flight_roll_right", "NUM6, L"),
];

const PREVIOUS_CLASSIC_FLIGHT: &[(&str, &str)] = &[
    ("flight_throttle_up", "NUMADD"),
    ("flight_throttle_down", "NUMSUBTRACT"),
    ("flight_yaw_left", "Q, NUM7"),
    ("flight_yaw_right", "E, NUM9"),
    ("flight_pitch_down", "W, NUM8"),
    ("flight_pitch_up", "S, NUM5"),
    ("flight_roll_left", "A, NUM4"),
    ("flight_roll_right", "D, NUM6"),
];

fn default_controls_ini_text(keyboard_driving: bool) -> String {
    let mut lines = vec![
        "# Mouse & Keyboard controls for lnx (editable live via F1 -> Keys)".to_owned(),
        "enabled = 1".to_owned(),
        "sensitivity = 1.00".to_owned(),
        "invert_y = 0".to_owned(),
        "wheel_invert = 0".to_owned(),
        "vehicle_auto_center = 1".to_owned(),
        format!(
            "keyboard_driving = {}",
            if keyboard_driving { "1" } else { "0" }
        ),
    ];
    for m in CONTROLS.iter().filter(|m| m.default_text != "none") {
        lines.push(format!("{} = {}", m.key, m.default_text));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
