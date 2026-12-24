//! The log for reading and handing on, without who and which PC it is from.

use regex::{Regex, escape};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Takes the user's and the PC's names out of text.
pub struct Scrubber {
    rules: Vec<(Regex, &'static str)>,
}

impl Scrubber {
    pub fn new(user: &str, pc: &str, profile: &str) -> Scrubber {
        let mut rules = Vec::new();
        let mut rule = |pattern: String, put| rules.extend(Regex::new(&pattern).ok().map(|r| (r, put)));
        // Paths come with one or two backslashes, or slashes.
        if !profile.is_empty() {
            let parts: Vec<String> = profile.split(['\\', '/']).map(escape).collect();
            rule(format!(r"(?i){}(?:~\d+)?\b", parts.join(r"[\\/]+")), "%USERPROFILE%");
        }
        // Any other account's folder keeps its place in the path.
        rule(r"(?i)([\\/]Users[\\/]+)[^\\/\r\n\x22'<>|]+".into(), "$1<user>");
        // A name of a letter or two would take parts of the text with it.
        if user.chars().count() > 2 {
            rule(format!(r"(?i)\b{}\b", escape(user)), "<user>");
        }
        if pc.chars().count() > 2 {
            rule(format!(r"(?i)\b{}\b", escape(pc)), "<pc>");
        }
        // A PC is often named for its owner: PC-Name.
        const COMMON: [&str; 9] = ["desktop", "laptop", "home", "gaming", "game", "office", "work", "tower", "windows"];
        for part in pc.split(['-', '_', ' ']) {
            let word = part.to_lowercase();
            if part.chars().count() > 3 && part.chars().all(char::is_alphabetic) && !COMMON.contains(&word.as_str()) {
                rule(format!(r"(?i)\b{}\b", escape(part)), "<pc>");
            }
        }
        rule(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}".into(), "<mail>");
        Scrubber { rules }
    }

    pub fn here() -> Scrubber {
        let var = |n| std::env::var(n).unwrap_or_default();
        Scrubber::new(&var("USERNAME"), &var("COMPUTERNAME"), &var("USERPROFILE"))
    }

    pub fn clean(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (find, put) in &self.rules {
            out = find.replace_all(&out, *put).into_owned();
        }
        out
    }
}

/// The last `lines` whole lines of the file, reading no more than its last
/// `most` bytes.
pub fn tail(path: &Path, lines: usize, most: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(most);
    // One byte before, to see whether a line starts right there.
    file.seek(SeekFrom::Start(from.saturating_sub(1)))?;
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes)?;
    if from > 0 {
        let start = bytes.iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| i + 1);
        bytes.drain(..start);
    }
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    Ok(all[all.len().saturating_sub(lines)..].join("\n"))
}

/// The first `lines` lines.
pub fn head(path: &Path, lines: usize) -> std::io::Result<String> {
    let mut out = Vec::new();
    for line in BufReader::new(File::open(path)?).split(b'\n').take(lines) {
        out.push(String::from_utf8_lossy(&line?).trim_end().to_owned());
    }
    Ok(out.join("\n"))
}

/// What the last start said of the card and its upscalers, from the log's
/// first lines.
pub fn runtime_lines(head: &str) -> Vec<String> {
    let card = head.lines().find_map(|l| l.split_once("host GPU: ")).map(|(_, l)| l.split(';').next().unwrap_or(l).to_owned());
    let ours = head.lines().filter_map(|l| l.strip_prefix("dlss ")).map(|l| l.trim().to_owned());
    card.into_iter().chain(ours).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_taken_out_in_every_spelling() {
        let s = Scrubber::new("marie", "PC-Lefevre", r"C:\Users\marie");
        for (from, to) in [
            (r"C:\Users\marie\x", r"%USERPROFILE%\x"),
            (r"c:\\users\\MARIE\\x", r"%USERPROFILE%\\x"),
            ("C:/Users/marie/x", "%USERPROFILE%/x"),
            (r"D:\Users\someone.else\x", r"D:\Users\<user>\x"),
            (r"\\?\C:\Users\MARIE~1\x", r"\\?\%USERPROFILE%\x"),
            (r"C:\Users\SOMEON~1\x", r"C:\Users\<user>\x"),
            ("host=PC-LEFEVRE.", "host=<pc>."),
            ("Lefevre's run by Marie", "<pc>'s run by <user>"),
            ("mail a.b@example.org now", "mail <mail> now"),
            ("primaries mariette", "primaries mariette"),
        ] {
            assert_eq!(s.clean(from), to);
        }
    }

    #[test]
    fn unknown_or_short_names_do_not_eat_the_text() {
        let s = Scrubber::new("", "", "");
        assert_eq!(s.clean("a b"), "a b");
        let s = Scrubber::new("pc", "DESKTOP-A1B2C3D", "");
        assert_eq!(s.clean("desktop DESKTOP-A1B2C3D $1"), "desktop <pc> $1");
    }

    #[test]
    fn the_end_of_a_long_log_starts_on_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("play.log");
        std::fs::write(&f, "one\r\ntwo\nthree\nfour\n").unwrap();
        assert_eq!(tail(&f, 2, 1000).unwrap(), "three\nfour");
        assert_eq!(tail(&f, 9, 1000).unwrap(), "one\ntwo\nthree\nfour");
        assert_eq!(tail(&f, 9, 12).unwrap(), "three\nfour");
        assert_eq!(head(&f, 2).unwrap(), "one\ntwo");
    }

    #[test]
    fn the_upscalers_lines_are_picked_out() {
        let text = "build  x\ndlss           frame generation by FSR available: 2x\nsettings  y\n2026Z  INFO main larp_gpu::vendor: host GPU: ACME One (vendor 0x10de), driver 6; SM 6.8, waves\n";
        assert_eq!(runtime_lines(text), ["ACME One (vendor 0x10de), driver 6", "frame generation by FSR available: 2x"]);
    }
}
