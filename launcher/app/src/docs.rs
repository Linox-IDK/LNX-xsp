//! The text files the game and its scripts read, edited a line at a time:
//! every other line, comment and unknown key stays as it was.

/// A file's text and what is needed to write it back the way it came.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    pub bom: bool,
    pub crlf: bool,
    /// Not UTF-8: each byte is one character, so that it goes back as it was.
    pub bytes: bool,
    pub text: String,
}

impl Text {
    /// `Err` for UTF-16, which the game does not read either.
    pub fn decode(bytes: &[u8]) -> Result<Text, String> {
        if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
            return Err("the file is saved as UTF-16; save it as UTF-8 in your editor".into());
        }
        let (bom, rest) = match bytes.strip_prefix(b"\xEF\xBB\xBF") {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let (bytes, text) = match std::str::from_utf8(rest) {
            Ok(t) => (false, t.to_owned()),
            Err(_) => (true, rest.iter().map(|&b| char::from(b)).collect()),
        };
        let crlf = text.contains("\r\n");
        Ok(Text { bom, crlf, bytes, text: text.replace("\r\n", "\n") })
    }

    pub fn encode(&self) -> Vec<u8> {
        let text = if self.crlf { self.text.replace('\n', "\r\n") } else { self.text.clone() };
        let mut out = if self.bom { b"\xEF\xBB\xBF".to_vec() } else { Vec::new() };
        if self.bytes {
            out.extend(text.chars().map(|c| u8::try_from(c).unwrap_or(b'?')));
        } else {
            out.extend(text.into_bytes());
        }
        out
    }
}

/// The key, the value and the comment of a line of options.ini.
fn option_line(line: &str) -> Option<(&str, &str, &str)> {
    let at = line.find([';', '#']).unwrap_or(line.len());
    let (key, value) = line[..at].split_once('=')?;
    Some((key.trim(), value.trim(), line[at..].trim_end()))
}

/// The last value of `key` in options.ini, as launch.ps1 reads it.
pub fn option(text: &str, key: &str) -> Option<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::option(text, key).unwrap_or_else(|| option_in_rust(text, key))
}

pub(crate) fn option_in_rust(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(option_line).filter(|(k, ..)| k.eq_ignore_ascii_case(key)).last().map(|(_, v, _)| v.to_ascii_lowercase())
}

/// The lines, with one more: an empty text or a missing last newline does
/// not join it to another.
fn joined(lines: Vec<String>) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `text` with `key = value` in place of the key's last line, its comment
/// kept; a key the file does not have goes at the end.
pub fn set_option(text: &str, key: &str, value: &str) -> String {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::set_option(text, key, value).unwrap_or_else(|| set_option_in_rust(text, key, value))
}

pub(crate) fn set_option_in_rust(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    match lines.iter().rposition(|l| option_line(l).is_some_and(|(k, ..)| k.eq_ignore_ascii_case(key))) {
        Some(i) => {
            let comment = option_line(&lines[i]).map_or("", |(.., c)| c);
            lines[i] = format!("{key} = {value} {comment}").trim_end().to_owned();
        }
        None => lines.push(format!("{key} = {value}")),
    }
    joined(lines)
}

/// A switch's name and value as launch.ps1 takes them from a line.
fn switch_line(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once('=')?;
    let name = name.trim();
    is_switch(name).then_some((name, value.trim()))
}

/// The same of a line that is commented out. A comment that only talks
/// about a switch has more than one word after the sign.
fn switch_off_line(line: &str) -> Option<(&str, &str)> {
    let hit = switch_line(line.trim_start().strip_prefix('#')?.trim_start_matches('#'))?;
    (!hit.1.is_empty() && !hit.1.contains(char::is_whitespace)).then_some(hit)
}

/// Whether launch.ps1 takes a line of this name (`(?:LARP|LNX)_\w+`).
pub fn is_switch(name: &str) -> bool {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::is_switch(name).unwrap_or_else(|| is_switch_in_rust(name))
}

pub(crate) fn is_switch_in_rust(name: &str) -> bool {
    ["LARP_", "LNX_"].iter().any(|p| name.strip_prefix(p).is_some_and(|rest| !rest.is_empty()))
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// One switch of extra-env.txt.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Switch {
    pub name: String,
    pub value: String,
    /// Off: its line is commented out.
    pub on: bool,
    /// The comment lines right above it.
    pub note: String,
}

/// The switches of extra-env.txt in their order, the ones commented out too.
pub fn switches(text: &str) -> Vec<Switch> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::switches(text).unwrap_or_else(|| switches_in_rust(text))
}

pub(crate) fn switches_in_rust(text: &str) -> Vec<Switch> {
    let mut all: Vec<Switch> = Vec::new();
    let mut note: Vec<&str> = Vec::new();
    for line in text.lines() {
        let (hit, on) = match switch_line(line) {
            Some(hit) => (Some(hit), true),
            None => (switch_off_line(line), false),
        };
        if let Some((name, value)) = hit {
            let new = Switch { name: name.into(), value: value.into(), on, note: note.join(" ") };
            match all.iter_mut().find(|s| s.name == name) {
                // The last line in force counts; one commented out only while no other is there.
                Some(s) if on || !s.on => {
                    s.value = new.value;
                    s.on = on;
                    if !new.note.is_empty() {
                        s.note = new.note;
                    }
                }
                Some(_) => {}
                None => all.push(new),
            }
            note.clear();
        } else if let Some(words) = line.trim_start().strip_prefix('#') {
            note.push(words.trim());
        } else {
            note.clear();
        }
    }
    all
}

/// The active value of a switch.
pub fn switch(text: &str, name: &str) -> Option<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::switch(text, name).unwrap_or_else(|| switch_in_rust(text, name))
}

pub(crate) fn switch_in_rust(text: &str, name: &str) -> Option<String> {
    text.lines().filter_map(switch_line).filter(|(n, _)| *n == name).last().map(|(_, v)| v.to_owned()).filter(|v| !v.is_empty())
}

/// `text` with the switch on at `value`, or (`None`) commented out.
pub fn set_switch(text: &str, name: &str, value: Option<&str>) -> String {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::set_switch(text, name, value).unwrap_or_else(|| set_switch_in_rust(text, name, value))
}

pub(crate) fn set_switch_in_rust(text: &str, name: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let ours = |l: &String| switch_line(l).is_some_and(|(n, _)| n == name);
    let Some(value) = value else {
        for l in lines.iter_mut().filter(|l| ours(l)) {
            l.insert(0, '#');
        }
        return joined(lines);
    };
    let line = format!("{name}={value}");
    let at = lines.iter().rposition(ours).or_else(|| lines.iter().rposition(|l| switch_off_line(l).is_some_and(|(n, _)| n == name)));
    match at {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    joined(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_back_byte_for_byte() {
        for bytes in [
            &b"; one\r\nkey = 1\r\n"[..],
            b"\xEF\xBB\xBF# caf\xC3\xA9\nA=1\n",
            b"; caf\xE9 saved as ANSI\r\nkey = 1\r\n",
            b"",
        ] {
            assert_eq!(Text::decode(bytes).unwrap().encode(), bytes);
        }
    }

    #[test]
    fn a_utf16_file_is_refused() {
        assert!(Text::decode(b"\xFF\xFEa\0").is_err());
    }

    #[test]
    fn an_option_is_replaced_in_place_and_all_else_stays() {
        let text = "; top\nframe_rate = 60 ; mine\nmystery = 7\nFrame_Rate=40\n";
        assert_eq!(option(text, "frame_rate").as_deref(), Some("40"));
        let new = set_option(text, "frame_rate", "30");
        assert_eq!(new, "; top\nframe_rate = 60 ; mine\nmystery = 7\nframe_rate = 30\n");
        let kept = set_option("keyboard = on ; pad off\nx = 1\n", "keyboard", "off");
        assert_eq!(kept, "keyboard = off ; pad off\nx = 1\n");
    }

    #[test]
    fn an_option_the_file_lacks_goes_at_the_end() {
        assert_eq!(set_option("a = 1", "b", "2"), "a = 1\nb = 2\n");
        assert_eq!(option("; b = 3\n", "b"), None);
    }

    const ENV: &str = "# top note\n\n# Cheaper multiplies.\nLARP_LEGACY_MUL=near\n#LNX_GPU=fast\n# see LNX_VRAM = all of it\nOTHER=1\nLNX_VRAM=1\nLNX_VRAM=report\n";

    #[test]
    fn switches_are_read_with_their_notes_and_the_ones_turned_off() {
        let all = switches(ENV);
        let names: Vec<_> = all.iter().map(|s| (s.name.as_str(), s.value.as_str(), s.on)).collect();
        assert_eq!(names, [("LARP_LEGACY_MUL", "near", true), ("LNX_GPU", "fast", false), ("LNX_VRAM", "report", true)]);
        assert_eq!(all[0].note, "Cheaper multiplies.");
    }

    #[test]
    fn a_switch_turned_off_is_commented_out_and_comes_back_on_its_line() {
        let off = set_switch(ENV, "LARP_LEGACY_MUL", None);
        assert!(off.contains("# Cheaper multiplies.\n#LARP_LEGACY_MUL=near\n#LNX_GPU"));
        assert_eq!(set_switch(&off, "LARP_LEGACY_MUL", Some("near")), ENV);
        // Off means every line of it, or an earlier one would take over.
        let gone = set_switch(ENV, "LNX_VRAM", None);
        assert!(gone.ends_with("OTHER=1\n#LNX_VRAM=1\n#LNX_VRAM=report\n"));
    }

    #[test]
    fn a_new_switch_goes_at_the_end_and_a_value_changes_the_line_that_counts() {
        assert_eq!(set_switch("A=1\n", "LNX_NEW", Some("2")), "A=1\nLNX_NEW=2\n");
        assert!(set_switch(ENV, "LNX_VRAM", Some("2")).ends_with("LNX_VRAM=1\nLNX_VRAM=2\n"));
    }
}
