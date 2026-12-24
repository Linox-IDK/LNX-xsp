//! LNX-xsp: the F10 menu in other languages. Each file pairs an English
//! text (`= `) with its translation on the next line (`> `); what a file
//! does not have stays in English. The language is picked in F10 >
//! Controls > Menu & language (`set_theme(1, ..)`).

use std::collections::HashMap;
use std::sync::OnceLock;

/// The menu's languages in the option's order: English (none), French,
/// Romanian, Spanish, Portuguese (Brazil), German, Italian.
const FILES: [&str; 6] = [
    include_str!("lang/fr.txt"),
    include_str!("lang/ro.txt"),
    include_str!("lang/es.txt"),
    include_str!("lang/pt.txt"),
    include_str!("lang/de.txt"),
    include_str!("lang/it.txt"),
];

fn table(file: &'static str) -> HashMap<&'static str, &'static str> {
    let mut out = HashMap::new();
    let mut english = None;
    for line in file.lines() {
        if let Some(en) = line.strip_prefix("= ") {
            english = Some(en.trim_end());
        } else if let (Some(tr), Some(en)) = (line.strip_prefix("> "), english.take()) {
            out.insert(en, tr.trim_end());
        }
    }
    out
}

fn tables() -> &'static [HashMap<&'static str, &'static str>; FILES.len()] {
    static T: OnceLock<[HashMap<&'static str, &'static str>; FILES.len()]> = OnceLock::new();
    T.get_or_init(|| FILES.map(table))
}

/// `english` in the menu's language, or as it is.
pub fn tr(english: &str) -> &str {
    tr_in(super::picked(1), english)
}

/// `english` in language `lang` (0 English, then `FILES` in order).
pub fn tr_in(lang: usize, english: &str) -> &str {
    match lang {
        0 => english,
        n => tables().get(n - 1).and_then(|t| t.get(english).copied()).unwrap_or(english),
    }
}

/// The menu's languages besides English.
pub const LANGUAGES: usize = FILES.len() + 1;

/// A shown value: `default (x)` and `title (x)` with both parts translated.
pub fn tr_value(text: &str) -> String {
    for word in ["default", "title"] {
        if let Some(inner) = text.strip_prefix(word).and_then(|r| r.strip_prefix(" (")).and_then(|r| r.strip_suffix(')')) {
            return format!("{} ({})", tr(word), tr(inner));
        }
    }
    tr(text).to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_pair_is_whole() {
        for (i, file) in super::FILES.iter().enumerate() {
            let (mut en, mut tr) = (0, 0);
            for line in file.lines() {
                en += usize::from(line.starts_with("= "));
                tr += usize::from(line.starts_with("> "));
            }
            assert_eq!(en, tr, "file {i}: {en} English lines, {tr} translations");
            assert_eq!(super::table(file).len(), en, "file {i}: an English text twice");
        }
    }

    #[test]
    fn the_font_has_every_letter() {
        for file in super::FILES {
            for c in file.chars().filter(|c| !c.is_ascii()) {
                assert!(super::super::font::has(c), "no glyph for {c:?}");
            }
        }
    }
}
