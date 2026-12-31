//! Writes `../app/table.blood`: the game's own table of options (`larp_game`), which
//! only Rust has, and the version, as text the Blood window reads. With `--check` it only says
//! whether the file there is still right.

use larp_game::settings::file;
use larp_game::settings::groups::{Group, MOST_USED, Place};
use larp_game::settings::{SETTINGS, Setting, Target, setting_with_hdr_steps};

/// Text as a Blood string.
fn quoted(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out + "\""
}

/// Fields as one string, a tab between them.
fn fields(of: &[&str]) -> String {
    assert!(of.iter().all(|t| !t.contains(['\t', '\n'])), "a tab or a line end in {of:?}");
    quoted(&of.join("\t"))
}

fn list(name: &str, about: &str, of: Vec<String>) -> String {
    let lines: String = of.iter().map(|l| format!("        {l},\n")).collect();
    format!("\n// {about}\npub fn {name}() -> Vec<str> {{\n    [\n{lines}    ]\n}}\n")
}

fn option(s: &Setting) -> String {
    let layer = s.target.layer_default();
    let (var, values) = match s.target {
        Target::Switch(var, values, _) => (var, values),
        _ => ("", &[][..]),
    };
    let mut f = vec![s.key, file::section(s.page), s.label, s.env.unwrap_or_default()];
    f.extend([if layer.is_some() { "1" } else { "0" }, layer.unwrap_or_default(), var]);
    let count = values.len().to_string();
    f.push(&count);
    f.extend(values);
    let choices: Vec<(&str, String)> = s.choices.iter().map(|c| (c.text, c.value.to_string())).collect();
    f.extend(choices.iter().flat_map(|(t, v)| [*t, v.as_str()]));
    fields(&f)
}

fn main() {
    let table: Vec<&Setting> = SETTINGS.iter().filter(|s| !s.at_launch()).map(setting_with_hdr_steps).collect();
    let mut out = String::from("namespace Table\n\n// Written by table/ from the game's own table (crates/larp-game). Not edited by\n// hand: run `cargo run` in table/ after the options change.\n");
    out += &list("options", "An option a line, its fields as `rows` and `apply` of the logic take them.", table.iter().map(|s| option(s)).collect());
    let abouts = table.iter().map(|s| {
        let group = Group::ALL.iter().position(|g| *g == Group::of(s)).expect("a category");
        fields(&[&group.to_string(), &Group::rank(s).min(9999).to_string(), s.about])
    });
    out += &list("abouts", "Of each option, in the same order: its category's number, its rank there, what it does.", abouts.collect());
    out += &list("categories", "Name, place, what is in it.", Group::ALL.iter().map(|g| fields(&[g.name(), g.place().name(), g.about()])).collect());
    out += &list("places", "Name and kanji.", Place::ALL.iter().map(|p| fields(&[p.name(), p.kanji()])).collect());
    out += &list("most_used", "The options most players change.", MOST_USED.iter().map(|k| quoted(k)).collect());
    out += &format!("\n// The settings file as the game first writes it.\npub fn first_settings() -> str {{\n    {}\n}}\n", quoted(&file::default_text()));

    let overlay = include_str!("../../../../../crates/larp-gpu/src/overlay.rs");
    let version = overlay.split_once("pub const LNX_VERSION: &str = \"").and_then(|(_, rest)| rest.split_once('"')).expect("LNX_VERSION").0;
    out += &format!("\n// This package's version.\npub fn version() -> str {{\n    {}\n}}\n", quoted(version));

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../app/table.blood");
    if std::env::args().any(|a| a == "--check") {
        let there = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
        if there != out {
            eprintln!("table.blood is out of date: run `cargo run` in table/");
            std::process::exit(1);
        }
        println!("table.blood is right");
        return;
    }
    std::fs::write(path, out).expect("table.blood");
    println!("{} options", table.len());
}
