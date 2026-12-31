//! Settings and keys as one file to hand on: `[larp-settings]`,
//! `[settings]` and `[bindings]`, the format other builds write too.

use crate::keys;
use crate::model::{Change, table};
use larp_game::settings::parse;

/// Never shared: the screen's size, and switches for one card.
const EXCLUDED: [&str; 3] = ["resolution", "dlss_mfg_unlock", "mfg_unlocker"];

fn pair(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split([';', '#']).next()?.split_once('=')?;
    let k = k.trim();
    (!k.is_empty() && !k.starts_with('[')).then(|| (k, v.trim()))
}

pub fn export(settings: &str, bindings: &str) -> String {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::export_settings(settings, bindings).unwrap_or_else(|| export_in_rust(settings, bindings))
}

pub(crate) fn export_in_rust(settings: &str, bindings: &str) -> String {
    let mut out = String::from("; settings to share: open them in the launcher, Help & tools > Share settings\n[larp-settings]\nformat = larp-settings\nversion = 1\n\n[settings]\n");
    for (k, v) in settings.lines().filter_map(pair).filter(|(k, v)| !EXCLUDED.contains(k) && *v != "default") {
        out += &format!("{k} = {v}\n");
    }
    out += "\n[bindings]\n";
    for (k, v) in bindings.lines().filter_map(pair) {
        out += &format!("{k} = {v}\n");
    }
    out
}

#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Import {
    pub settings: Vec<Change>,
    pub keys: Vec<Change>,
    /// Lines the game would not take, left out.
    pub skipped: Vec<String>,
}

pub fn read(text: &str) -> Result<Import, String> {
    let (mut section, mut ours, mut all) = (String::new(), false, Import::default());
    let put = |list: &mut Vec<Change>, new: Change| {
        list.retain(|c| c.key != new.key);
        list.push(new);
    };
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = pair(line) else { continue };
        let new = Change { key: key.into(), value: value.into() };
        match section.as_str() {
            "larp-settings" if key == "format" => ours = value == "larp-settings",
            "settings" if !EXCLUDED.contains(&key) => match table().iter().any(|s| s.key == key && parse(s, value).is_some()) {
                true => put(&mut all.settings, new),
                false => all.skipped.push(format!("{key} = {value}")),
            },
            "bindings" => match keys::check(&new) {
                Ok(_) => put(&mut all.keys, new),
                Err(_) => all.skipped.push(format!("{key} = {value}")),
            },
            _ => {}
        }
    }
    if !ours {
        return Err("that is not a settings file made by this launcher".into());
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "; notes\n[upscaling]\nupscaler = dlss ; mine\nresolution = 3840x2160\nreflex = default\nframe_rate = 60\n";

    #[test]
    fn what_goes_out_comes_back() {
        let file = export(SETTINGS, "# keys\nA = Shift, Enter\nSensitivity = 0.05\n");
        assert!(!file.contains("3840") && !file.contains("reflex"));
        let back = read(&file.replace('\n', "\r\n")).unwrap();
        let pairs = |l: &[Change]| l.iter().map(|c| format!("{}={}", c.key, c.value)).collect::<Vec<_>>();
        assert_eq!(pairs(&back.settings), ["upscaler=dlss", "frame_rate=60"]);
        assert_eq!(pairs(&back.keys), ["A=Shift, Enter", "Sensitivity=0.05"]);
        assert!(back.skipped.is_empty());
    }

    #[test]
    fn lines_the_game_does_not_take_are_left_out_and_said() {
        let file = "[larp-settings]\nformat = larp-settings\n[settings]\nupscaler = magic\nnope = 1\nresolution = 1x1\n[bindings]\nA = Banana\n";
        let back = read(file).unwrap();
        assert!(back.settings.is_empty() && back.keys.is_empty());
        assert_eq!(back.skipped, ["upscaler = magic", "nope = 1", "A = Banana"]);
    }

    #[test]
    fn another_file_is_refused() {
        assert!(read("[settings]\nupscaler = dlss\n").is_err());
        assert!(read("hello").is_err());
    }
}
