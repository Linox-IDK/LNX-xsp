//! What the settings page shows, and what a save writes: the options of the
//! game's own table (`larp_game::settings`), read and written with its own
//! code, beside the few options.ini has for the start script.

use crate::install::Script;
use crate::docs;
use larp_game::settings::file::{self, File};
use larp_game::settings::groups::{Group, Place};
use larp_game::settings::{SETTINGS, Setting, Target, parse, setting_with_hdr_steps};
use std::sync::LazyLock;

/// The three files, as text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Files {
    pub settings: String,
    pub options: String,
    pub env: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Row {
    pub key: String,
    pub label: String,
    pub about: String,
    /// `default` or one of `choices` (a number of MB where `number`).
    pub value: String,
    pub choices: Vec<String>,
    /// What `default` gives; `None` if it is not offered.
    pub default: Option<String>,
    pub number: bool,
    /// Another file fixes it: which, and how to free it.
    pub locked: Option<String>,
    /// The file says something the game does not take.
    pub unknown: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Category {
    pub name: String,
    /// The place it is in, by its name, and what is in it.
    pub place: String,
    pub about: String,
    pub rows: Vec<Row>,
}

/// One option's new value. The key says which file it is in.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub key: String,
    pub value: String,
}

/// One switch's new state (`None`: off).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SwitchChange {
    pub name: String,
    pub value: Option<String>,
}

/// The game's options, those of its menu.
pub fn table() -> &'static [&'static Setting] {
    static TABLE: LazyLock<Vec<&'static Setting>> =
        LazyLock::new(|| SETTINGS.iter().filter(|s| !s.at_launch()).map(setting_with_hdr_steps).collect());
    &TABLE
}

/// An option only options.ini has.
struct StartOption {
    key: &'static str,
    label: &'static str,
    about: &'static str,
    /// The first is what the script takes with none given. Empty: `default` or a number of MB.
    choices: &'static [&'static str],
}

const START: &[StartOption] = &[
    StartOption {
        key: "shader_wait",
        label: "Shader compiling at the start",
        about: "Full waits until every shader is built, then plays smoothly. Skip plays at once and stutters until they are done.",
        choices: &["full", "skip"],
    },
    StartOption {
        key: "keyboard",
        label: "Mouse and keyboard",
        about: "Off if you play on a controller and want the mouse left alone. The keys themselves are under Keybinds.",
        choices: &["on", "off"],
    },
    StartOption {
        key: "stream_budget",
        label: "Texture and geometry budget (MB)",
        about: "For a card whose memory fills: a number below the game's own (6236 as a Series X, 3977 as a Series S). The game drops texture detail to fit. Leave it at default otherwise.",
        choices: &[],
    },
    StartOption {
        key: "texture_disk_cache",
        label: "Textures kept on the drive, limit (GB)",
        about: "Textures the game has unpacked once are kept on the drive with the shader cache, so they load faster next time. Default is 16. A lower limit gives the room back at the next start. Off keeps none. It always leaves 10 GB of the drive free.",
        choices: &["default", "off", "4", "8", "16", "32", "64", "128", "256"],
    },
    StartOption {
        key: "recording_threads",
        label: "Recording threads",
        about: "Threads the game records its drawing on. Default is 8. If the game freezes for seconds in busy places, try 5.",
        choices: &["default", "5", "6", "7", "8"],
    },
    StartOption {
        key: "detailed_log",
        label: "Detailed log",
        about: "Writes much more to the log, for finding a bug. Bigger files, and it may cost some FPS.",
        choices: &["off", "on"],
    },
];

/// An option of the menu that options.ini has too: its value there that
/// leaves the menu's in force.
fn neutral(key: &str) -> Option<&'static str> {
    match key {
        "ray_tracing" => Some("full"),
        "graphics" => Some("default"),
        _ => None,
    }
}

/// options.ini's value for such an option, where it wins.
fn overruled(files: &Files, script: &Script, key: &str) -> Option<String> {
    let neutral = neutral(key)?;
    if !script.options.iter().any(|o| o == key) {
        return None;
    }
    docs::option(&files.options, key).filter(|v| v != neutral)
}

/// An option's value in settings.ini as the game reads it (the last line
/// it can use), and a value it cannot use, if that is the last.
fn read(file: &File, s: &Setting) -> (String, Option<String>) {
    let (mut value, mut unknown) = ("default".to_owned(), None);
    for e in file.entries().filter(|e| e.key == s.key) {
        match parse(s, e.value) {
            Some(pick) => (value, unknown) = (pick.map_or("default", |i| s.choices[i].text).to_owned(), None),
            None => unknown = Some(e.value.to_owned()),
        }
    }
    (value, unknown)
}

/// Frame generation's multiplier in settings.ini's `text`: 0 while it is off
/// or left to the game.
pub fn frame_gen(text: &str) -> u32 {
    let file = File::parse(text);
    let chosen = file.entries().filter(|e| e.key == "frame_generation").last();
    chosen.and_then(|e| e.value.trim().strip_suffix('x')?.parse().ok()).unwrap_or(0)
}

/// Whether settings.ini's `text` has frames generated, and by DLSS.
pub fn dlss_frame_gen(text: &str) -> bool {
    let file = File::parse(text);
    let generator = file.entries().filter(|e| e.key == "frame_generator").last();
    frame_gen(text) >= 2 && !generator.is_some_and(|e| matches!(e.value.trim(), "fsr" | "skodar" | "mvfg"))
}

/// What an option left at default does.
fn default_of(s: &Setting, env: &str) -> String {
    if let Target::Switch(var, values, _) = s.target
        && let Some(v) = docs::switch(env, var)
    {
        let at = values.iter().position(|x| x.eq_ignore_ascii_case(&v));
        let shown = at.and_then(|i| s.choices.get(i)).map_or(v.as_str(), |c| c.text);
        return format!("{shown}, from extra-env.txt");
    }
    match s.target.layer_default() {
        // The switch would come from extra-env.txt, and is not there.
        Some("extra-env.txt" | "") => s.choices.first().map_or("off", |c| c.text).to_owned(),
        Some(ours) => ours.to_owned(),
        None => "the game's own".to_owned(),
    }
}

fn row(files: &Files, file: &File, script: &Script, s: &Setting) -> Row {
    let (mut value, unknown) = read(file, s);
    let mut choices: Vec<String> = s.choices.iter().map(|c| c.text.to_owned()).collect();
    let mut default = Some(default_of(s, &files.env));
    let mut locked = s.env.and_then(|var| Some((var, docs::switch(&files.env, var)?)));
    if s.key == "frame_rate" {
        // The script gives options.ini's to the game: at every start, or while settings.ini says default.
        let given = docs::option(&files.options, "frame_rate").unwrap_or_else(|| "60".into());
        if script.rate_from_options {
            choices.retain(|c| script.rates.contains(c));
            value = given;
            locked = None;
        } else if value == "default" {
            value = given;
        }
        default = None;
    }
    if let Some(v) = overruled(files, script, s.key) {
        value = v;
        locked = None;
    }
    Row {
        key: s.key.into(),
        label: s.label.into(),
        about: s.about.into(),
        value,
        choices,
        default,
        number: false,
        locked: locked.map(|(var, v)| format!("{var}={v} in extra-env.txt wins over this. Turn it off in Switches to choose here.")),
        unknown,
    }
}

pub fn view(files: &Files, script: &Script) -> Vec<Category> {
    let start = START.iter().filter(|o| script.options.iter().any(|k| k == o.key)).map(|o| {
        let there = docs::option(&files.options, o.key);
        let known = there.clone().filter(|v| start_takes(o, v));
        Row {
            key: o.key.into(),
            label: o.label.into(),
            about: o.about.into(),
            unknown: there.filter(|_| known.is_none()),
            value: known.unwrap_or_else(|| o.choices.first().unwrap_or(&"default").to_string()),
            choices: o.choices.iter().map(|c| c.to_string()).collect(),
            default: o.choices.is_empty().then(|| "the game's own".into()),
            number: o.choices.is_empty(),
            locked: None,
        }
    });
    let mut all = Vec::new();
    let file = File::parse(&files.settings);
    for g in Group::ALL {
        let mut of: Vec<_> = table().iter().filter(|s| Group::of(s) == g).collect();
        of.sort_by_key(|s| Group::rank(s));
        let rows = of.into_iter().map(|s| row(files, &file, script, s)).collect();
        all.push(Category { name: g.name().into(), place: g.place().name().into(), about: g.about().into(), rows });
    }
    let after = all.iter().rposition(|c| c.place == Place::Speed.name()).map_or(all.len(), |i| i + 1);
    let about = "Shader building, memory budget, log".into();
    all.insert(after, Category { name: "At the start".into(), place: Place::Speed.name().into(), about, rows: start.collect() });
    all
}

/// Whether launch.ps1 takes the value.
fn start_takes(o: &StartOption, value: &str) -> bool {
    if o.choices.is_empty() {
        return value == "default" || (value.len() <= 7 && !value.starts_with('0') && !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()));
    }
    o.choices.contains(&value)
}

/// The files with the changes in; `Err` changes nothing.
pub fn apply(files: &Files, changes: &[Change], switches: &[SwitchChange], script: &Script) -> Result<Files, String> {
    let mut new = files.clone();
    let mut file: Option<File> = None;
    for Change { key, value } in changes {
        if let Some(o) = START.iter().find(|o| o.key == key) {
            if !start_takes(o, value) {
                return Err(format!("{}: \"{value}\" is not a value it takes", o.label));
            }
            new.options = docs::set_option(&new.options, key, value);
            continue;
        }
        let s = table().iter().find(|s| s.key == key).ok_or_else(|| format!("there is no option {key}"))?;
        // The game's own reader decides, and its spelling is written.
        let text = match parse(s, value) {
            Some(pick) => pick.map_or("default", |i| s.choices[i].text),
            None => return Err(format!("{}: \"{value}\" is not a value it takes", s.label)),
        };
        if key == "frame_rate" && script.rate_from_options {
            if !script.rates.iter().any(|r| r == text) {
                return Err(format!("{}: the start script does not take {text}", s.label));
            }
            new.options = docs::set_option(&new.options, key, text);
        }
        if let Some(neutral) = neutral(key)
            && overruled(&new, script, key).is_some()
        {
            new.options = docs::set_option(&new.options, key, neutral);
        }
        file.get_or_insert_with(|| {
            let first = files.settings.trim().is_empty().then(file::default_text);
            File::parse(first.as_deref().unwrap_or(&files.settings))
        })
        .set(key, text, s.page);
    }
    if let Some(file) = file {
        new.settings = file.text();
    }
    for SwitchChange { name, value } in switches {
        if !docs::is_switch(name) {
            return Err(format!("{name}: a switch's name starts with LARP_ or LNX_"));
        }
        if let Some(v) = value
            && (v.trim().is_empty() || v.chars().any(char::is_control))
        {
            return Err(format!("{name}: give it a value, on one line"));
        }
        new.env = docs::set_switch(&new.env, name, value.as_deref().map(str::trim));
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::{SETTINGS, file};

    fn script(rate_from_options: bool) -> Script {
        Script {
            home: "h".into(),
            cache_pick: "c".into(),
            rate_from_options,
            rates: ["30", "40", "60"].map(String::from).into(),
            options: ["frame_rate", "stream_budget", "keyboard", "ray_tracing", "graphics"].map(String::from).into(),
            safe: false,
        }
    }

    fn row(files: &Files, s: &Script, key: &str) -> Row {
        view(files, s).into_iter().flat_map(|c| c.rows).find(|r| r.key == key).unwrap_or_else(|| panic!("no row {key}"))
    }

    fn one(key: &str, value: &str) -> Vec<Change> {
        vec![Change { key: key.into(), value: value.into() }]
    }

    #[test]
    fn every_option_of_the_games_menu_is_there_once() {
        let rows: Vec<Row> = view(&Files::default(), &script(false)).into_iter().flat_map(|c| c.rows).collect();
        for s in SETTINGS.iter().filter(|s| !s.at_launch()) {
            assert_eq!(rows.iter().filter(|r| r.key == s.key).count(), 1, "{}", s.key);
        }
    }

    #[test]
    fn the_file_is_read_as_the_game_reads_it() {
        let files = Files { settings: "upscaler = fsr\nUPSCALER = off\nupscaler = DLSS ; x\nreflex = fast\nupscaler = bad\n".into(), ..Files::default() };
        let up = row(&files, &script(false), "upscaler");
        assert_eq!(up.value, "dlss");
        assert_eq!(up.unknown.as_deref(), Some("bad"));
        let r = row(&files, &script(false), "reflex");
        assert_eq!((r.value.as_str(), r.unknown.as_deref()), ("default", Some("fast")));
    }

    #[test]
    fn a_save_keeps_comments_unknown_keys_and_old_sections() {
        let files = Files { settings: "; mine\n[untested]\nold_key = 3\nwater_quality = default # wet\n".into(), ..Files::default() };
        let new = apply(&files, &one("water_quality", "low"), &[], &script(false)).unwrap();
        assert_eq!(new.settings, "; mine\n[untested]\nold_key = 3\nwater_quality = low # wet\n");
        assert_eq!((new.options, new.env), (files.options, files.env));
    }

    #[test]
    fn the_menu_colour_of_an_older_file_is_neither_shown_nor_rewritten() {
        let files = Files { settings: "[settings]\nmenu_color = purple ; mine\nmenu_background = dark\n".into(), ..Files::default() };
        let new = apply(&files, &one("menu_background", "picture"), &[], &script(false)).unwrap();
        assert_eq!(new.settings, "[settings]\nmenu_color = purple ; mine\nmenu_background = picture\n");
        assert!(apply(&files, &one("menu_color", "red"), &[], &script(false)).is_err());
    }

    #[test]
    fn a_first_save_starts_from_the_games_own_defaults() {
        let new = apply(&Files::default(), &one("reflex", "boost"), &[], &script(false)).unwrap();
        assert!(new.settings.contains("\nreflex = boost\n"));
        assert_eq!(new.settings.lines().count(), file::default_text().lines().count());
    }

    #[test]
    fn a_value_the_game_does_not_take_changes_nothing() {
        for (k, v) in [("upscaler", "magic"), ("nothing", "on"), ("stream_budget", "-5"), ("keyboard", "maybe"), ("reflex", "on\nx = 1")] {
            assert!(apply(&Files::default(), &one(k, v), &[], &script(false)).is_err(), "{k} = {v}");
        }
        let bad = SwitchChange { name: "PATH".into(), value: Some("x".into()) };
        assert!(apply(&Files::default(), &[], &[bad], &script(false)).is_err());
        let line = SwitchChange { name: "LNX_VRAM".into(), value: Some("1\nLARP_X=1".into()) };
        assert!(apply(&Files::default(), &[], &[line], &script(false)).is_err());
    }

    #[test]
    fn a_start_option_has_no_name_of_the_menus() {
        for o in START {
            assert!(SETTINGS.iter().all(|s| s.key != o.key), "{}", o.key);
        }
    }

    /// The shipped start script knows the key, or it would leave the choice alone.
    #[test]
    fn the_texture_caches_limit_can_be_chosen() {
        let script = Script::read(include_str!("../../bin/launch.ps1"), std::path::Path::new("h"));
        let files = Files { options: include_str!("../../options.ini").into(), ..Files::default() };
        let r = row(&files, &script, "texture_disk_cache");
        assert_eq!((r.value.as_str(), r.unknown), ("default", None));
        for v in ["off", "8", "256"] {
            let new = apply(&files, &one("texture_disk_cache", v), &[], &script).unwrap();
            assert_eq!(row(&new, &script, "texture_disk_cache").value, v);
        }
        assert!(apply(&files, &one("texture_disk_cache", "7.5"), &[], &script).is_err());
    }

    #[test]
    fn the_frame_rate_goes_where_the_script_takes_it_from() {
        let files = Files { settings: "frame_rate = 30\n".into(), options: "frame_rate = 60\n".into(), env: String::new() };
        assert_eq!(row(&files, &script(true), "frame_rate").value, "60");
        assert_eq!(row(&files, &script(false), "frame_rate").value, "30");
        // The script stops at a rate it does not know, so none is offered or written.
        assert_eq!(row(&files, &script(true), "frame_rate").choices, ["30", "40", "60"]);
        assert!(apply(&files, &one("frame_rate", "120"), &[], &script(true)).is_err());
        let new = apply(&files, &one("frame_rate", "40"), &[], &script(true)).unwrap();
        assert_eq!((new.settings.as_str(), new.options.as_str()), ("frame_rate = 40\n", "frame_rate = 40\n"));
        let new = apply(&files, &one("frame_rate", "120"), &[], &script(false)).unwrap();
        assert_eq!((new.settings.as_str(), new.options.as_str()), ("frame_rate = 120\n", "frame_rate = 60\n"));
    }

    #[test]
    fn an_option_in_both_files_is_one_row_and_the_new_value_wins() {
        let files = Files { settings: "ray_tracing = full\n".into(), options: "ray_tracing = off\n".into(), env: String::new() };
        assert_eq!(row(&files, &script(false), "ray_tracing").value, "off");
        let new = apply(&files, &one("ray_tracing", "reduced"), &[], &script(false)).unwrap();
        assert_eq!((new.settings.as_str(), new.options.as_str()), ("ray_tracing = reduced\n", "ray_tracing = full\n"));
        assert_eq!(row(&new, &script(false), "ray_tracing").value, "reduced");
    }

    #[test]
    fn a_switch_that_wins_locks_the_row_and_one_that_only_sets_the_default_does_not() {
        let files = Files { env: "LARP_SHARPENING=0.5\nLARP_TEX_PACK=tighter\n".into(), ..Files::default() };
        assert!(row(&files, &script(false), "upscaler_sharpening").locked.unwrap().contains("LARP_SHARPENING"));
        let t = row(&files, &script(false), "fix_tex_pack");
        assert_eq!(t.locked, None);
        assert!(t.default.unwrap().contains("tighter"));
    }

    #[test]
    fn switches_are_saved_with_the_rest() {
        let files = Files { env: "# note\nLNX_VRAM=1\n".into(), ..Files::default() };
        let off = SwitchChange { name: "LNX_VRAM".into(), value: None };
        let new = apply(&files, &[], &[off], &script(false)).unwrap();
        assert_eq!(new.env, "# note\n#LNX_VRAM=1\n");
        assert_eq!(new.settings, "", "nothing written for no change");
    }

    #[test]
    fn frame_generation_is_read_as_its_multiplier() {
        for (text, times) in [("frame_generation = 3x\n", 3), ("frame_generation=4x\r\n", 4), ("frame_generation = off\n", 0), ("frame_generation = default\n", 0), ("; frame_generation = 4x\n", 0), ("", 0)] {
            assert_eq!(frame_gen(text), times, "{text:?}");
        }
    }

    #[test]
    fn dlss_generates_unless_another_generator_is_chosen() {
        assert!(dlss_frame_gen("frame_generation = 2x\n"));
        assert!(dlss_frame_gen("frame_generation = 3x\nframe_generator = dlss\n"));
        assert!(!dlss_frame_gen("frame_generation = 2x\nframe_generator = fsr\n"));
        assert!(!dlss_frame_gen("frame_generation = off\n"));
    }
}
