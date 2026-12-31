//! The mod menu: a plugin DLL the player puts in `bin\mods`, never part of the
//! package. What it can do comes from the list beside it, `Acheron.json`: the
//! DLL itself is not loaded here. What shall be on from the start goes into
//! `Acheron.ini`, which it reads when the game starts.

use crate::disk;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::Change;

/// The version of the layer's plugin interface (`crates/larp-hle/src/plugin/api.rs`).
const INTERFACE: u32 = 1;
const HEAD: &str = "# What the mod menu does from the start. The launcher's Mods page writes this.\n";

#[derive(Debug, Clone, Default, Serialize)]
pub struct Mods {
    /// The DLL is there.
    pub there: bool,
    /// Why it will not work, or cannot be shown.
    pub problem: Option<String>,
    pub version: String,
    pub key: String,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Deserialize)]
struct List {
    version: String,
    interface: u32,
    key: String,
    groups: Vec<Group>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Group {
    pub name: String,
    pub features: Vec<Feature>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Feature {
    pub name: String,
    pub about: String,
    /// Its name in the settings file, if it can be on from the start.
    #[serde(default)]
    pub preset: Option<String>,
    /// What it can be, each with its name; the first is no preset. None for a
    /// switch: `on`, or empty for off.
    #[serde(default)]
    pub values: Vec<(String, String)>,
    /// What the settings file has it at; empty for no preset.
    #[serde(default, skip_deserializing)]
    pub value: String,
}

impl Feature {
    fn takes(&self, value: &str) -> bool {
        value.is_empty() || if self.values.is_empty() { value == "on" } else { self.values.iter().any(|v| v.0 == value) }
    }
}

/// The plugin's folder in the package's `bin`.
pub fn folder(bin: &Path) -> PathBuf {
    bin.join("mods")
}

pub fn settings(bin: &Path) -> PathBuf {
    folder(bin).join("Acheron.ini")
}

/// What is in the folder; `ini` is the text of the settings file.
pub fn look(bin: &Path, ini: &str) -> Mods {
    let folder = folder(bin);
    if !folder.join("Acheron.dll").is_file() {
        return Mods::default();
    }
    let mut mods = Mods { there: true, ..Mods::default() };
    let list = disk::read_to_string(folder.join("Acheron.json"))
        .map_err(|_| "Acheron.json, the list of what it can do, is not beside Acheron.dll. The menu works without it, but nothing can be chosen here".to_owned())
        .and_then(|text| serde_json::from_str::<List>(text.trim_start_matches('\u{feff}')).map_err(|_| "Acheron.json cannot be read: take the one that came with the DLL".to_owned()));
    match list {
        Err(why) => mods.problem = Some(why),
        Ok(list) => {
            if list.interface != INTERFACE {
                mods.problem = Some("this Acheron is made for another version of LNX-xsp and will not be loaded".into());
            }
            (mods.version, mods.key, mods.groups) = (list.version, list.key, list.groups);
        }
    }
    for f in mods.groups.iter_mut().flat_map(|g| &mut g.features) {
        if let Some(key) = &f.preset {
            let value = ini.lines().rev().find_map(|l| entry(l).filter(|e| e.0 == key)).map_or("", |e| e.1);
            f.value = if f.takes(value) { value.to_owned() } else { String::new() };
        }
    }
    mods
}

/// The name and value of a line of the settings file.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split('#').next()?.split_once('=')?;
    Some((name.trim(), value.trim()))
}

/// The settings file's text with `changes` made: only what is listed, and only
/// values it takes. Other lines stay.
pub fn set(ini: &str, changes: &[Change], mods: &Mods) -> Result<String, String> {
    for c in changes {
        let feature = mods.groups.iter().flat_map(|g| &g.features).find(|f| f.preset.as_ref() == Some(&c.key));
        if !feature.is_some_and(|f| f.takes(&c.value)) {
            return Err(format!("the mod menu has no {} = {}", c.key, c.value));
        }
    }
    Ok(crate::blood::set_mod_lines(ini, changes).unwrap_or_else(|| lines_in_rust(ini, changes)))
}

/// The settings file with the changes in.
pub(crate) fn lines_in_rust(ini: &str, changes: &[Change]) -> String {
    let mut lines: Vec<String> = if ini.trim().is_empty() { HEAD } else { ini }.lines().map(str::to_owned).collect();
    for c in changes {
        lines.retain(|l| entry(l).is_none_or(|e| e.0 != c.key));
        if !c.value.is_empty() {
            lines.push(format!("{} = {}", c.key, c.value));
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const LIST: &str = r#"{ "version": "0.1.0", "interface": 1, "key": "F4", "groups": [
        { "name": "Player", "features": [
            { "name": "God mode", "about": "Nothing hurts.", "preset": "god" },
            { "name": "Fill ammunition", "about": "Rounds." } ] },
        { "name": "Weather", "features": [
            { "name": "Weather", "about": "Holds it.", "preset": "weather", "values": [["", "The game decides"], ["am_fog", "Fog"]] } ] } ] }"#;

    fn bin(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(folder(dir.path())).unwrap();
        for (name, text) in files {
            fs::write(folder(dir.path()).join(name), text).unwrap();
        }
        dir
    }
    fn change(key: &str, value: &str) -> Change {
        Change { key: key.into(), value: value.into() }
    }

    #[test]
    fn without_the_dll_it_is_missing() {
        assert!(!look(Path::new("Z:/none"), "").there);
        assert!(!look(bin(&[("Acheron.json", LIST)]).path(), "").there);
    }

    #[test]
    fn the_list_is_read_and_a_bad_one_said_so() {
        let with = |list: &str| look(bin(&[("Acheron.dll", ""), ("Acheron.json", list)]).path(), "god = on\nweather = am_hail");
        let m = with(LIST);
        assert!(m.there && m.problem.is_none());
        assert_eq!((m.groups[0].features[0].value.as_str(), m.groups[1].features[0].value.as_str()), ("on", ""), "a value it does not take is none");
        assert!(m.groups[0].features[1].preset.is_none());
        assert!(with("{").problem.is_some());
        let other = with(&LIST.replace("\"interface\": 1", "\"interface\": 2"));
        assert!(other.there && other.problem.unwrap().contains("another version"));
        assert!(look(bin(&[("Acheron.dll", "")]).path(), "").problem.is_some());
    }

    #[test]
    fn presets_go_in_and_out_and_the_rest_stays() {
        let m = look(bin(&[("Acheron.dll", ""), ("Acheron.json", LIST)]).path(), "");
        let one = set("", &[change("god", "on"), change("weather", "am_fog")], &m).unwrap();
        assert_eq!(one, format!("{HEAD}god = on\nweather = am_fog\n"));
        let two = set(&format!("{one}own = line\n"), &[change("god", "")], &m).unwrap();
        assert_eq!(two, format!("{HEAD}weather = am_fog\nown = line\n"));
        for bad in [change("god", "off\nfly = on"), change("weather", "am_hail"), change("fly", "on")] {
            assert!(set("", &[bad], &m).is_err());
        }
    }

    #[test]
    fn the_interface_is_the_layers() {
        let api = include_str!("../../../crates/larp-hle/src/plugin/api.rs");
        assert!(api.contains(&format!("pub const VERSION: u32 = {INTERFACE};")));
    }
}
