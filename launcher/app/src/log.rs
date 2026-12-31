//! The log for reading and handing on, without who and which PC it is from.

use regex::{Regex, escape};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Takes the user's and the PC's names out of text.
pub struct Scrubber {
    rules: Vec<(Regex, &'static str)>,
    /// The user, the PC and the user's folder, for Blood (`blood/scrub.blood`).
    names: [String; 3],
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
        Scrubber { rules, names: [user, pc, profile].map(str::to_owned) }
    }

    pub fn here() -> Scrubber {
        let var = |n| std::env::var(n).unwrap_or_default();
        if cfg!(windows) {
            Scrubber::new(&var("USERNAME"), &var("COMPUTERNAME"), &var("USERPROFILE"))
        } else {
            let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
            Scrubber::new(&var("USER"), host.trim(), &var("HOME"))
        }
    }

    pub fn clean(&self, text: &str) -> String {
        let [user, pc, profile] = &self.names;
        crate::blood::scrub(text, user, pc, profile).unwrap_or_else(|| self.clean_in_rust(text))
    }

    pub(crate) fn clean_in_rust(&self, text: &str) -> String {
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
    match text_of(path).and_then(|p| crate::blood::log_tail(p, lines, most)) {
        Some(out) => out,
        None => tail_in_rust(path, lines, most),
    }
}

/// A path as the text Blood takes; none while Rust is to do the reading.
fn text_of(path: &Path) -> Option<&str> {
    crate::blood::files_on().then(|| path.to_str()).flatten()
}

pub(crate) fn tail_in_rust(path: &Path, lines: usize, most: u64) -> std::io::Result<String> {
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
    match text_of(path).and_then(|p| crate::blood::log_head(p, lines)) {
        Some(out) => out,
        None => head_in_rust(path, lines),
    }
}

pub(crate) fn head_in_rust(path: &Path, lines: usize) -> std::io::Result<String> {
    let mut out = Vec::new();
    for line in BufReader::new(File::open(path)?).split(b'\n').take(lines) {
        out.push(String::from_utf8_lossy(&line?).trim_end().to_owned());
    }
    Ok(out.join("\n"))
}

/// What the last start said of the card and its upscalers, from the log's
/// first lines.
pub fn runtime_lines(head: &str) -> Vec<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::runtime_lines(head).unwrap_or_else(|| runtime_lines_in_rust(head))
}

pub(crate) fn runtime_lines_in_rust(head: &str) -> Vec<String> {
    let card = head.lines().find_map(|l| l.split_once("host GPU: ")).map(|(_, l)| l.split(';').next().unwrap_or(l).to_owned());
    // The program's own lines: `... lnx::run: dlss: ...` (`larp::run` while it
    // was larp.exe), and up to 2.1.1 a bare `dlss           ...`. The layer's reports (larp_gpu) are not these.
    let timed = |l| str::split_once(l, ": dlss: ").filter(|(at, _)| at.contains(" lnx::") || at.contains(" larp::")).map(|(_, said)| said);
    let ours = head.lines().filter_map(|l| l.strip_prefix("dlss ").or_else(|| timed(l))).map(|l| l.trim().to_owned());
    card.into_iter().chain(ours).collect()
}

/// Where a run's lines are while it goes: the start script keeps the
/// program's own in `<log>.err` and puts them into the log when the game
/// ends.
pub fn live(log: &Path) -> std::path::PathBuf {
    let mut running = log.as_os_str().to_owned();
    running.push(".err");
    let running = std::path::PathBuf::from(running);
    if running.is_file() { running } else { log.to_owned() }
}

/// The newest `most` logs of a folder, by the time in their names.
pub fn newest(dir: &Path, most: usize) -> Vec<String> {
    let ours = text_of(dir).and_then(|d| crate::blood::newest_logs(d, most));
    ours.unwrap_or_else(|| newest_in_rust(dir, most))
}

pub(crate) fn newest_in_rust(dir: &Path, most: usize) -> Vec<String> {
    let names = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    let mut all: Vec<String> = names.filter(|n| n.ends_with(".log")).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.truncate(most);
    all
}

/// The time of a log line, `2026-01-02T03:04:05.678Z`, in seconds.
pub fn seconds(line: &str) -> Option<i64> {
    let b = line.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[10] != b'T' || b[13] != b':' {
        return None;
    }
    let n = |from: usize, to: usize| line.get(from..to)?.parse::<i64>().ok();
    let day = crate::win::day(n(0, 4)?, n(5, 7)?, n(8, 10)?);
    Some(((day * 24 + n(11, 13)?) * 60 + n(14, 16)?) * 60 + n(17, 19)?)
}

fn after<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    line.split_once(mark).map(|(_, rest)| rest)
}

const NOT_NUMBER: fn(char) -> bool = |c| !c.is_ascii_digit() && c != '.';

/// The number a text starts with.
fn number(text: &str) -> Option<f64> {
    text.split(NOT_NUMBER).next()?.parse().ok()
}

/// The number right before `mark`.
fn before(line: &str, mark: &str) -> Option<f64> {
    line.split_once(mark)?.0.rsplit(NOT_NUMBER).next()?.parse().ok()
}

/// One line of a run's summary: what, how it was, and whether it is a problem.
pub type Fact = (&'static str, String, bool);

/// A run in a few lines: how long, how fast, its memory, what went wrong.
pub fn summary(text: &str) -> Vec<Fact> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::summary(text).unwrap_or_else(|| summary_in_rust(text))
}

pub(crate) fn summary_in_rust(text: &str) -> Vec<Fact> {
    let mut out: Vec<Fact> = Vec::new();
    let mut times = text.lines().filter_map(seconds);
    if let Some(first) = times.next() {
        let s = times.last().unwrap_or(first) - first;
        out.push(("Length", format!("{} min {} s", s / 60, s % 60), false));
    }
    // Only frames that draw the world, and not the first minute of them.
    let rate = |l: &str| {
        let rest = after(l, "larp_gpu::host: ")?;
        (before(rest, " draws/frame")? >= 500.0).then_some((before(rest, " fps, ")?, before(rest, " ms/frame").unwrap_or(0.0)))
    };
    let mut rates: Vec<(f64, f64)> = text.lines().filter_map(rate).collect();
    if rates.len() > 14 {
        rates.drain(..12);
    }
    rates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let rate = match rates.get(rates.len() / 2) {
        Some(mid) => format!("{} FPS most of the time ({} ms), from {} to {}", mid.0, mid.1, rates[0].0, rates[rates.len() - 1].0),
        None => "Not measured: the run did not get into the world".into(),
    };
    out.push(("Frame rate", rate, false));
    if let Some(left) = text.lines().rev().find_map(|l| before(l, " being made")).filter(|n| *n > 1000.0) {
        out.push(("Shaders", format!("{left} were still to be built at the end"), true));
    }
    if let Some(l) = text.lines().rev().find(|l| l.contains("lnx-vram (LNX_VRAM=") && l.contains("at exit"))
        && let (Some(used), Some(of)) = (after(l, "card in use ").and_then(number), after(l, " of a budget of ").and_then(number))
    {
        let over = after(l, "(over by ").and_then(number);
        let more = over.map(|o| format!(", {o} MB too much")).unwrap_or_default();
        out.push(("Card memory", format!("{used} of {of} MB at the end{more}"), over.is_some()));
    }
    let drops = text.lines().filter(|l| l.contains("LARP_DYNAMIC_VRAM): streamed textures ")).count();
    let detail = if drops == 0 { "Full all the time".into() } else { format!("Changed {drops} times, to save memory") };
    out.push(("Texture detail", detail, drops > 0));
    let errors = text.lines().filter(|l| l.contains(" ERROR ") && !l.contains("stock ran dry")).count();
    out.push(("Errors", if errors == 0 { "None".into() } else { errors.to_string() }, errors > 0));
    if text.contains("device removed") || text.contains("DEVICE_REMOVED") {
        out.push(("Graphics card", "It was reset in the middle of the run (device removed)".into(), true));
    }
    if let Some(n) = text.lines().rev().find_map(|l| after(l, "stall stacks (short): summary at exit: ").and_then(number)) {
        out.push(("Long frames", format!("{n} (over 120 ms)"), n > 20.0));
    }
    if !text.contains("at exit") {
        out.push(("End", "No closing lines: the game may have crashed, or still runs".into(), true));
    }
    out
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

    #[test]
    fn the_upscalers_lines_are_picked_out_of_timed_lines_too() {
        let text = "2026-12-27T20:00:00.1Z  INFO main lnx::run: dlss: frame generation by FSR available: 2x\n\
                    2026-12-27T20:00:00.2Z  INFO main larp_gpu::dlss: dlss: a report of every frame\n\
                    2026-12-27T20:00:00.3Z  WARN main larp::hooks: dlss: not used: no hook\n\
                    2026-12-27T20:00:00.4Z  INFO main larp_gpu::vendor: host GPU: ACME One (vendor 0x10de), driver 6; x";
        assert_eq!(runtime_lines(text), ["ACME One (vendor 0x10de), driver 6", "frame generation by FSR available: 2x", "not used: no hook"]);
    }

    #[test]
    fn a_running_games_lines_are_read_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("play.log");
        std::fs::write(&log, "").unwrap();
        assert_eq!(live(&log), log);
        std::fs::write(dir.path().join("play.log.err"), "x").unwrap();
        assert_eq!(live(&log), dir.path().join("play.log.err"));
    }

    #[test]
    fn a_run_is_told_in_a_few_lines() {
        let fps = |n: u32, fps: &str, draws| format!("2026-01-01T10:{:02}:{:02}.0Z  INFO larp_gpu::host: {fps} fps, 16.6 ms/frame (3.1 ms preparing), {draws} draws/frame; x\n", n / 60, n % 60);
        let mut text = fps(0, "999.0", 20);
        for n in 1..=15 {
            text += &fps(n * 5, if n <= 12 { "5.0" } else { "60.5" }, 900);
        }
        text += "2026-01-01T10:02:05.0Z ERROR x: bad\n2026-01-01T10:02:05.0Z ERROR x: stock ran dry\n";
        text += "2026-01-01T10:02:06.0Z  INFO lnx-vram (LNX_VRAM=1) at exit: card in use 7000 of a budget of 6800 (over by 200 MB)\n";
        let all = summary(&text);
        let of = |n: &str| all.iter().find(|f| f.0 == n).map(|f| (f.1.as_str(), f.2));
        assert_eq!(of("Length"), Some(("2 min 6 s", false)));
        assert_eq!(of("Frame rate"), Some(("60.5 FPS most of the time (16.6 ms), from 60.5 to 60.5", false)));
        assert_eq!(of("Card memory"), Some(("7000 of 6800 MB at the end, 200 MB too much", true)));
        assert_eq!(of("Errors"), Some(("1", true)));
        assert_eq!(of("End"), None);
        assert!(summary("").iter().any(|f| f.0 == "End" && f.2));
    }

    #[test]
    fn the_newest_logs_come_first() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["play-20260101-000000.log", "play-20260301-000000.log", "play-20260201-000000.log", "x.txt"] {
            std::fs::write(dir.path().join(n), "").unwrap();
        }
        assert_eq!(newest(dir.path(), 2), ["play-20260301-000000.log", "play-20260201-000000.log"]);
        assert!(newest(&dir.path().join("none"), 2).is_empty());
    }
}
