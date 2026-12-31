//! What the launcher shows of this engine: F10's own rows with the words the files have for them, written into its source (`launcher/app/blood-ui/app/
//! native.blood`), so that the two are one table. The test says when that file is out of date; `LNX_NATIVE_TABLE=1` writes it again.
use super::tests::menu;
use super::*;
use crate::choices::{self, Choices};
use crate::does::{self, Does};
use crate::files::Folder;
use crate::tests::one;
use crate::usual::{IN_CONSOLE_ROW, OPACITIES, OPACITY_DEFAULT, SEE_DEFAULT, SEES, SIZE_DEFAULT, SIZES, Store};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../launcher/app/blood-ui/app/native.blood");

/// A row for the launcher.
struct Row {
    /// `s` settings.ini, `m` menu_style.ini, `n` native-settings.ini, `c` controls.ini.
    file: &'static str,
    key: &'static str,
    section: &'static str,
    variable: &'static str,
    /// The word it has without a choice, where that is one of its values wherever it runs; else none, and what it is then.
    usual: Option<String>,
    without: String,
    /// The word in the file and the name, in the menu's order.
    values: Vec<(String, String)>,
}

/// The values the menu offers, by the words the file has for them. `usual`: the one that is as good as none.
fn of_choices(c: &Choices, usual: Option<usize>, word: impl Fn(usize) -> String) -> Vec<(String, String)> {
    c.list.iter().filter_map(|of| Some((word(of.raw.checked_sub(1).or(usual)?), of.name.clone()))).collect()
}

fn steps(key: &'static str, values: &[u8], usual: u8) -> Row {
    let values = values.iter().map(|v| (v.to_string(), format!("{v}%"))).collect();
    Row { file: "m", key, section: "", variable: "", usual: Some(usual.to_string()), without: String::new(), values }
}

fn row(menu: &Menu, item: Item) -> Option<Row> {
    let variable = |key: &str| does::setting(key).and_then(|s| s.env).unwrap_or("");
    Some(match item {
        Item::Opt(o) => {
            let def = &SETTINGS[o];
            // (What depends on the PC is no value here.)
            let here = matches!(def.key, "resolution" | "upscaler" | "frame_generator");
            let default = choices::default_of(o, None, None, true).filter(|_| !here);
            let c = choices::of_option(def, None, default);
            let usual = default.and_then(|v| def.choices.iter().position(|c| (c.value - v).abs() < 1e-4));
            let mut values = of_choices(&c, usual, |i| def.choices[i].text.to_owned());
            values.retain(|(word, _)| menu.has(item, 1 + def.choices.iter().position(|c| c.text == word).unwrap()));
            let without = match def.key {
                "resolution" => "your screen's size",
                "upscaler" | "frame_generator" => "DLSS where the card has it, else FSR",
                _ if usual.is_none() && def.target.layer_default().is_none() => "the game's own",
                _ => "Auto",
            };
            let first = does::settings_of(item.does(), def.key).first().map_or("", |(key, _)| variable(key));
            let section = match def.page {
                lnx_game::settings::Page::Picture => "picture",
                lnx_game::settings::Page::Untested => "untested",
            };
            Row { file: "s", key: def.key, section, variable: first, usual: usual.map(|i| def.choices[i].text.to_owned()), without: without.to_owned(), values }
        }
        Item::Start(i) => {
            let start = &STARTS[i];
            // (It sets others and puts them back: the launcher's presets are for that.)
            if start.key == "graphics_preset" {
                return None;
            }
            // (No word is the first value's, as it is of a file without the line.)
            let word = |raw: usize| Some(start.values[raw].0).filter(|word| !word.is_empty()).unwrap_or("default").to_owned();
            let values = choices::of_start(i, 0, None).list.into_iter().filter(|c| menu.has(item, c.raw)).map(|c| (word(c.raw), c.name)).collect();
            let set = match item.does() {
                Does::Variable(name, _) => name,
                does => does::settings_of(does, start.key).first().map_or("", |(key, _)| variable(key)),
            };
            Row { file: if start.store == Store::Menu { "m" } else { "c" }, key: start.key, section: "", variable: set, usual: Some(word(0)), without: String::new(), values }
        }
        Item::Mine(i) => {
            let def = &native::SETTINGS[i];
            let said = def.target.layer_default();
            let c = choices::of_mine(def.choices, None, said.unwrap_or(""));
            let usual = def.choices.iter().position(|c| Some(c.text) == said);
            let section = match def.page {
                native::Page::Picture => "picture",
                native::Page::Untested => "untested",
            };
            let values = of_choices(&c, usual, |i| def.choices[i].text.to_owned());
            Row { file: "n", key: def.key, section, variable: def.env.unwrap_or(""), usual: usual.map(|i| def.choices[i].text.to_owned()), without: said.unwrap_or("the game's own").to_owned(), values }
        }
        Item::Own(Own::Background) => {
            let values = BACKGROUNDS.map(|b| (b.to_owned(), tr(b).to_owned())).to_vec();
            Row { file: "m", key: BACKGROUND, section: "", variable: "", usual: Some(BACKGROUNDS[0].to_owned()), without: String::new(), values }
        }
        // (The third is the larger one with an option of settings.ini, which the launcher sets with it.)
        Item::Own(Own::Console) => {
            let values = [("series-s", "Series S"), ("series-x", "Series X"), ("ps5-pro", "PS5 Pro")].map(|(word, name)| (word.to_owned(), name.to_owned())).to_vec();
            Row { file: "m", key: "console", section: "", variable: "", usual: None, without: String::new(), values }
        }
        Item::Own(Own::See) => steps("see", &SEES, SEE_DEFAULT),
        Item::Own(Own::MenuSize) => steps("menu_size", &SIZES, SIZE_DEFAULT),
        Item::Own(Own::MenuOpacity) => steps("menu_opacity", &OPACITIES, OPACITY_DEFAULT),
        Item::Own(Own::KeyboardDriving) => {
            let values = vec![("0".to_owned(), "Off".to_owned()), ("1".to_owned(), "On".to_owned())];
            Row { file: "c", key: "keyboard_driving", section: "", variable: "", usual: None, without: "on, but with the Modern PC keys".to_owned(), values }
        }
        // (Keys, and what is done at once in the game.)
        _ => return None,
    })
}

/// Text as a Blood string, its fields with tabs between them.
fn quoted(fields: &[&str]) -> String {
    assert!(fields.iter().all(|f| !f.contains(['\t', '\n', '|'])), "{fields:?}");
    format!("\"{}\"", fields.join("\t").replace('\\', "\\\\").replace('"', "\\\"").replace('$', "$$").replace('\t', "\\t"))
}

fn list(name: &str, about: &str, of: &[String]) -> String {
    let lines: String = of.iter().map(|line| format!("        {line},\n")).collect();
    format!("\n// {about}\npub fn {name}() -> Vec<str> {{\n    [\n{lines}    ]\n}}\n")
}

fn table(menu: &Menu) -> String {
    let (mut pages, mut rows, mut abouts) = (Vec::new(), Vec::new(), Vec::new());
    let mut had = std::collections::BTreeSet::new();
    for page in &PAGES[1..SEARCH] {
        let place = page.place.expect("a page of the settings").name();
        for item in rows_of(page).filter(|item| item.is_there() && !matches!(item, Item::Fold(_))) {
            let Some(row) = row(menu, item).filter(|_| had.insert(item)) else { continue };
            let id = format!("{}:{}", row.file, row.key);
            let name = label(menu, item);
            let usual = row.usual.as_ref().map_or("", |word| word);
            let mut fields = vec![id.as_str(), row.file, row.key, row.section, &name, row.variable, usual, &row.without];
            fields.extend(row.values.iter().flat_map(|(word, name)| [word.as_str(), name.as_str()]));
            rows.push(quoted(&fields));
            abouts.push(quoted(&[&pages.len().to_string(), &view::about(menu, item).replace('\n', " ")]));
        }
        pages.push(quoted(&[page_name(page), place, page_about(page)]));
    }
    let most: Vec<String> = rows_of(&PAGES[0]).filter_map(|item| row(menu, item)).map(|row| quoted(&[&format!("{}:{}", row.file, row.key)])).collect();
    let mut out = String::from("namespace NativeTable\n\n// Written by a test of native/engine/crates/lnx-native-menu (src/launcher.rs) from the rows of LNX-native's F10. Not edited by hand:\n// run that test with LNX_NATIVE_TABLE=1 after they change.\n");
    out += &list("options", "A row a line: its name here, its file (s settings.ini, m menu_style.ini, n native-settings.ini, c controls.ini), key, section, label,\n// the variable that goes before it, the word that is as good as none (or nothing), what it is without one, then each word and its name.", &rows);
    out += &list("abouts", "Of each, in the same order: its category's number, and what it does.", &abouts);
    out += &list("categories", "Name, place, what is in it.", &pages);
    out += &list("most_used", "The rows of the first page.", &most);
    let pro: Vec<String> = SETTINGS.iter().filter(|def| rows.iter().any(|row| row.starts_with(&format!("\"s:{}\\t", def.key)))).filter_map(|def| Some(quoted(&[&format!("s:{}", def.key), does::of_the_pro(def.key)?]))).collect();
    out += &list("pro", "What an option is without a word where the console is the PS5 Pro.", &pro);
    let picture = SETTINGS.iter().find(|def| def.key == IN_CONSOLE_ROW).expect("the option in the console's row");
    let word = picture.choices.iter().find(|c| c.value != 0.0).expect("its PS5 Pro").text;
    out += &format!("\n// The option that makes the larger console a PS5 Pro, in settings.ini, and its word for that.\npub const PRO: str = \"{IN_CONSOLE_ROW}\"\npub const PRO_WORD: str = \"{word}\"\n");
    out
}

#[test]
fn the_launcher_has_the_rows_of_f10() {
    let _one = one();
    let at = Folder::new("ours-launcher");
    let (menu, _) = menu(&at, "language = en\n");
    let now = table(&menu);
    if std::env::var_os("LNX_NATIVE_TABLE").is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    let there = std::fs::read_to_string(FILE).unwrap_or_default().replace("\r\n", "\n");
    assert!(there == now, "the launcher's table is out of date: run this test with LNX_NATIVE_TABLE=1");
}

/// What the launcher writes without a menu: a line of the keys' file by itself changes no key.
#[test]
fn a_line_of_the_launchers_leaves_the_keys() {
    let _one = one();
    let (none, some) = (Folder::new("ours-launcher-keys"), Folder::new("ours-launcher-line"));
    std::fs::write(some.0.join("controls.ini"), "sensitivity = 2\n").unwrap();
    let (none, some) = (menu(&none, "").0, menu(&some, "").0);
    let keys = |menu: &Menu| menu.controls.whole().lines().filter(|line| !line.starts_with("sensitivity")).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(keys(&none), keys(&some));
    assert_eq!(some.controls.sensitivity(), 2.0);
}
