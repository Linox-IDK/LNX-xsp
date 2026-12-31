//! bindings.ini: which keys press what on the pad. Read and written as the
//! game's own menu does: a line for each action, all else left as it is.

use crate::model::Change;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Action {
    pub name: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Tune {
    pub name: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    pub value: String,
    /// On or off; else a number.
    pub flag: bool,
}

/// Name in the file, name here, and where it is listed.
const ACTIONS: &[(&str, &str, &str)] = &[
    ("MoveUp", "Forward, gas", "Moving"),
    ("MoveDown", "Back, reverse", "Moving"),
    ("MoveLeft", "Left", "Moving"),
    ("MoveRight", "Right", "Moving"),
    ("A", "A: sprint, confirm", "Moving"),
    ("X", "X: jump", "Moving"),
    ("LS", "Left stick click", "Moving"),
    ("Handbrake", "Handbrake", "Moving"),
    ("RT", "RT: shoot, accelerate", "Acting"),
    ("LT", "LT: aim, brake", "Acting"),
    ("B", "B: cancel", "Acting"),
    ("Y", "Y: enter, exit", "Acting"),
    ("LB", "LB: weapon wheel", "Acting"),
    ("RB", "RB", "Acting"),
    ("RS", "Right stick click", "Acting"),
    ("DpadUp", "D-pad up", "D-pad and menus"),
    ("DpadDown", "D-pad down", "D-pad and menus"),
    ("DpadLeft", "D-pad left", "D-pad and menus"),
    ("DpadRight", "D-pad right", "D-pad and menus"),
    ("View", "View", "D-pad and menus"),
    ("Menu", "Menu, pause", "D-pad and menus"),
    ("LookUp", "Right stick up", "Right stick on keys"),
    ("LookDown", "Right stick down", "Right stick on keys"),
    ("LookLeft", "Right stick left", "Right stick on keys"),
    ("LookRight", "Right stick right", "Right stick on keys"),
];

/// Name, label, what it does, the value with no line, and whether it is on or off.
const TUNES: &[(&str, &str, &str, &str, bool)] = &[
    ("Sensitivity", "Mouse speed", "Higher turns faster. 0.045 is the usual one.", "0.045", false),
    ("NativeAim", "The game's own mouse look", "On: the mouse moves the camera directly. Off: it plays the right stick.", "1", true),
    ("InvertY", "Turn up and down around", "Moving the mouse up looks down.", "0", true),
    ("MenuMouse", "Mouse in menus", "A click in a menu presses A.", "0", true),
    ("KeyboardDriving", "Forward and back drive", "In a car, boat or bike the forward and back keys are gas and brake.", "1", true),
];

/// The names the game takes beside letters, digits and 0x codes, with Windows' code of each.
pub const NAMES: &[(&str, u8)] = &[
    ("Mouse1", 1), ("Mouse2", 2), ("Mouse3", 4), ("Mouse4", 5), ("Mouse5", 6),
    ("WheelUp", 0x0E), ("WheelDown", 0x0F),
    ("Backspace", 0x08), ("Tab", 0x09), ("Enter", 0x0D), ("Shift", 0x10), ("Ctrl", 0x11), ("Alt", 0x12),
    ("CapsLock", 0x14), ("Esc", 0x1B), ("Space", 0x20), ("PageUp", 0x21), ("PageDown", 0x22), ("End", 0x23),
    ("Home", 0x24), ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28), ("Insert", 0x2D), ("Delete", 0x2E),
    ("Numpad0", 0x60), ("Numpad1", 0x61), ("Numpad2", 0x62), ("Numpad3", 0x63), ("Numpad4", 0x64), ("Numpad5", 0x65),
    ("Numpad6", 0x66), ("Numpad7", 0x67), ("Numpad8", 0x68), ("Numpad9", 0x69), ("Multiply", 0x6A), ("Add", 0x6B),
    ("Subtract", 0x6D), ("Decimal", 0x6E), ("Divide", 0x6F),
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75), ("F7", 0x76), ("F8", 0x77),
    ("F9", 0x78), ("F10", 0x79), ("F11", 0x7A), ("F12", 0x7B),
    ("LShift", 0xA0), ("RShift", 0xA1), ("LCtrl", 0xA2), ("RCtrl", 0xA3), ("LAlt", 0xA4), ("RAlt", 0xA5),
    ("Semicolon", 0xBA), ("Equals", 0xBB), ("Comma", 0xBC), ("Minus", 0xBD), ("Period", 0xBE), ("Slash", 0xBF),
    ("Tilde", 0xC0), ("LBracket", 0xDB), ("Backslash", 0xDC), ("RBracket", 0xDD), ("Quote", 0xDE),
];

/// A key's name in the game's spelling; `None` if it does not know it.
pub fn key(name: &str) -> Option<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::key(name).unwrap_or_else(|| key_in_rust(name))
}

pub(crate) fn key_in_rust(name: &str) -> Option<String> {
    let name = name.trim();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.to_ascii_uppercase());
    }
    if let Some(hex) = name.strip_prefix("0x").or_else(|| name.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok().filter(|v| (1..255).contains(v)).map(|v| format!("0x{v:02X}"));
    }
    NAMES.iter().find(|n| n.0.eq_ignore_ascii_case(name)).map(|n| n.0.to_owned())
}

/// The value of a line for `name`.
fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (n, v) = line.split('#').next()?.split_once('=')?;
    n.trim().eq_ignore_ascii_case(name).then(|| v.trim())
}

fn keys(text: &str, name: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for v in text.lines().filter_map(|l| value(l, name)) {
        // As the game does: a line with one bad key counts for nothing.
        if let Some(these) = v.split(',').map(key).collect::<Option<Vec<_>>>() {
            all.extend(these);
        }
    }
    all.dedup();
    all
}

pub fn actions(text: &str) -> Vec<Action> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::actions(text).unwrap_or_else(|| actions_in_rust(text))
}

pub(crate) fn actions_in_rust(text: &str) -> Vec<Action> {
    ACTIONS
        .iter()
        .map(|&(name, label, group)| {
            let mut keys = keys(text, name);
            if name == "Handbrake" && keys.is_empty() {
                keys.push("Space".into());
            }
            Action { name, label, group, keys }
        })
        .collect()
}

fn flag(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// A tune's value in the spelling written; `None` if the game does not take it.
fn tuned(is_flag: bool, v: &str) -> Option<String> {
    if is_flag {
        return flag(v.trim()).map(|on| u8::from(on).to_string());
    }
    let n: f32 = v.trim().parse().ok()?;
    (n.is_finite() && n > 0.0 && n <= 10.0).then(|| v.trim().to_owned())
}

pub fn tunes(text: &str) -> Vec<Tune> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::tunes(text).unwrap_or_else(|| tunes_in_rust(text))
}

pub(crate) fn tunes_in_rust(text: &str) -> Vec<Tune> {
    TUNES
        .iter()
        .map(|&(name, label, about, usual, is_flag)| {
            let there = text.lines().filter_map(|l| value(l, name)).filter_map(|v| tuned(is_flag, v)).last();
            Tune { name, label, about, value: there.unwrap_or_else(|| usual.into()), flag: is_flag }
        })
        .collect()
}

/// A change as it will be written, or why not. Empty: no key.
pub fn check(c: &Change) -> Result<(String, String), String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::check_binding(c).unwrap_or_else(|| check_in_rust(c))
}

pub(crate) fn check_in_rust(c: &Change) -> Result<(String, String), String> {
    if let Some(&(name, label, _, _, is_flag)) = TUNES.iter().find(|t| t.0.eq_ignore_ascii_case(&c.key)) {
        let v = tuned(is_flag, &c.value).ok_or_else(|| format!("{label}: \"{}\" is not a value it takes", c.value))?;
        return Ok((name.into(), v));
    }
    // Two more the game's file may have, which are not listed here.
    let known = ACTIONS.iter().map(|a| a.0).chain(["Sprint"]).find(|n| n.eq_ignore_ascii_case(&c.key));
    let name = known.ok_or_else(|| format!("there is no key binding {}", c.key))?;
    if c.value.trim().is_empty() {
        return Ok((name.into(), String::new()));
    }
    let keys = c.value.split(',').map(|k| key(k).ok_or_else(|| format!("{name}: the game does not know the key {}", k.trim())));
    Ok((name.into(), keys.collect::<Result<Vec<_>, _>>()?.join(", ")))
}

/// `text` (its lines ending in \n) with the changes in, each in place of its
/// first line; a line's comment stays.
pub fn set(text: &str, changes: &[Change]) -> Result<String, String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::set_bindings(text, changes).unwrap_or_else(|| set_in_rust(text, changes))
}

pub(crate) fn set_in_rust(text: &str, changes: &[Change]) -> Result<String, String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for c in changes {
        let (name, new) = check(c)?;
        let first = lines.iter().position(|l| value(l, &name).is_some());
        let comment = first.and_then(|i| lines[i].find('#').map(|at| format!(" {}", &lines[i][at..]))).unwrap_or_default();
        let mut n = 0;
        lines.retain(|l| {
            n += 1;
            value(l, &name).is_none() || (Some(n - 1) == first && !new.is_empty())
        });
        if !new.is_empty() {
            let line = format!("{name} = {new}{comment}");
            match first {
                Some(i) => lines[i] = line,
                None => lines.push(line),
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Ok(out)
}

/// The keys the game starts with.
pub const SHIPPED: &str = include_str!("../../../crates/larp-hle/src/modules/gameinput/default-bindings.ini");

#[cfg(test)]
mod tests {
    use super::*;

    fn change(key: &str, value: &str) -> Change {
        Change { key: key.into(), value: value.into() }
    }

    const FILE: &str = "# mine\nA = Shift, Enter # run\nMoveUp = W\nmoveup = Up\nMystery = 1\nSensitivity = 0.08\nB = R, Nope\n";

    #[test]
    fn keys_are_read_as_the_game_reads_them() {
        let all = actions(FILE);
        let of = |n: &str| all.iter().find(|a| a.name == n).unwrap().keys.clone();
        assert_eq!(of("A"), ["Shift", "Enter"]);
        assert_eq!(of("MoveUp"), ["W", "Up"]);
        assert!(of("B").is_empty(), "one bad key spoils the line");
        assert_eq!(of("Handbrake"), ["Space"]);
        assert_eq!(tunes(FILE)[0].value, "0.08");
        assert_eq!(tunes("")[1].value, "1");
    }

    #[test]
    fn a_change_replaces_the_actions_lines_and_nothing_else() {
        let new = set(FILE, &[change("MoveUp", "e, numpad8"), change("A", "Space"), change("InvertY", "on"), change("B", "")]).unwrap();
        assert_eq!(new, "# mine\nA = Space # run\nMoveUp = E, Numpad8\nMystery = 1\nSensitivity = 0.08\nInvertY = 1\n");
    }

    #[test]
    fn what_the_game_would_skip_is_refused() {
        for (k, v) in [("A", "Shift, Bogus"), ("Nothing", "A"), ("Sensitivity", "0"), ("Sensitivity", "fast"), ("InvertY", "2"), ("A", "x\ny")] {
            assert!(set(FILE, &[change(k, v)]).is_err(), "{k} = {v}");
        }
        assert_eq!(key("0x7b").as_deref(), Some("0x7B"));
        assert_eq!(key("0xff"), None);
    }

    /// The game's own list, so that a key added there is missed here.
    #[test]
    fn the_names_are_the_games() {
        let source = include_str!("../../../crates/larp-hle/src/modules/gameinput/mnk.rs");
        let list = source.split_once("const NAMES: &[(&str, u8)] = &[").unwrap().1.split_once("];").unwrap().0;
        let list = list.replace("WHEEL_UP", "0x0E").replace("WHEEL_DOWN", "0x0F");
        let theirs: Vec<(&str, u8)> = list
            .split("(\"")
            .skip(1)
            .map(|p| {
                let (name, code) = p.split_once("\", ").unwrap();
                let code = code.split_once(')').unwrap().0;
                (name, code.strip_prefix("0x").map_or_else(|| code.parse(), |h| u8::from_str_radix(h, 16)).unwrap())
            })
            .collect();
        assert_eq!(theirs, NAMES);
    }

    #[test]
    fn the_shipped_file_has_a_key_for_every_action() {
        for file in [SHIPPED, include_str!("../../bin/bindings.ini")] {
            assert!(actions(&file.replace("\r\n", "\n")).iter().all(|a| !a.keys.is_empty()));
        }
    }
}
