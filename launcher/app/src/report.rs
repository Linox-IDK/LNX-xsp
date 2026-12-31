//! A report of a problem: the logs without names, in one zip. It is made
//! here and shown first; it goes nowhere until the player sends it.

use crate::disk;
use crate::check;
use crate::install::Install;
use crate::log::{self, Scrubber};
use crate::play;
use crate::ultrawide;
use crate::win;
use regex::Regex;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Between two reports.
const PAUSE: Duration = Duration::from_secs(5 * 60);
/// What the receiving side takes.
const MOST: u64 = 8 << 20;

/// What a report lacks to be of use, if anything.
pub fn lacking(text: &str, words: usize, letters: usize, what: &str) -> Option<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::lacking(text, words, letters, what).unwrap_or_else(|| lacking_in_rust(text, words, letters, what))
}

pub(crate) fn lacking_in_rust(text: &str, words: usize, letters: usize, what: &str) -> Option<String> {
    const EMPTY: [&str; 14] = [
        "idk", "help", "it crashes", "crash", "crashed", "bug", "broken", "not working", "doesnt work", "does not work", "game crashes",
        "it doesnt work", "fix", "test",
    ];
    let all: Vec<&str> = text.split_whitespace().collect();
    let t = all.join(" ");
    let long = t.chars().count();
    let bare: String = t.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || *c == ' ').collect();
    if EMPTY.contains(&bare.trim()) {
        return Some(format!("{what} says nothing specific."));
    }
    if all.len() < words {
        return Some(format!("{what} has {} words, and at least {words} are needed.", all.len()));
    }
    if long < letters {
        return Some(format!("{what} is too short."));
    }
    let mut run = (None, 0);
    for c in t.chars() {
        run = if run.0 == Some(c) { (run.0, run.1 + 1) } else { (Some(c), 1) };
        if run.1 > 6 {
            return Some(format!("{what} looks like filler."));
        }
    }
    let mut different: Vec<String> = all.iter().map(|w| w.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()).collect();
    different.retain(|w: &String| !w.is_empty());
    different.sort();
    different.dedup();
    if different.len() * 10 < words * 6 {
        return Some(format!("{what} repeats the same words."));
    }
    (t.chars().filter(|c| c.is_alphabetic()).count() * 100 < long * 55).then(|| format!("{what} is mostly not words."))
}

/// Names and the IDs of owned add-ons out of a text.
fn clean(scrub: &Scrubber, text: &str) -> String {
    let text = scrub.clean(text);
    crate::blood::scrub_owned(&text).unwrap_or_else(|| owned_in_rust(&text))
}

pub(crate) fn owned_in_rust(text: &str) -> String {
    // The second form is the store's own line, up to 2.1.1: the ids come after
    // the name's closing bracket.
    let owned = Regex::new(r"LARP_OWNED(?:\) owned=\[[^\]\r\n]*\]|[^\r\n)]*)").unwrap();
    let asked = Regex::new(r"(durable licence asked)[^\r\n]*owned=[^\r\n]*").unwrap();
    let text = owned.replace_all(text, "LARP_OWNED (removed)").into_owned();
    asked.replace_all(&text, "$1 (removed)").into_owned()
}

/// Copies what a report needs into `to`, cleaned; the last `most` bytes of
/// each. Gives the names.
fn gather(i: &Install, to: &Path, most: u64, scrub: &Scrubber) -> Result<Vec<String>, String> {
    let (logs, bin) = (i.script.home.join("logs"), i.root.join("bin"));
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    for (dir, name) in [
        (&logs, "play.log"),
        (&logs, "play.log.err"),
        (&logs, "play-before-restart.log"),
        (&logs, "mem-watch.csv"),
        (&i.root, "options.ini"),
        (&bin, "extra-env.txt"),
        (&bin, "bindings.ini"),
        (&i.script.home, "play-profile.ini"),
    ] {
        files.push((dir.join(name), name.into()));
    }
    for (kind, name) in [("previous", "previous"), ("crashes", "crash")] {
        for f in log::newest(&logs.join(kind), 2) {
            files.push((logs.join(kind).join(&f), format!("{name}-{f}")));
        }
    }
    files.extend(i.settings_file().map(|f| (f, "settings.ini".into())));
    let mut names = Vec::new();
    for (file, name) in files {
        if !fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
            continue;
        }
        let failed = |e| format!("could not read {name}: {e}");
        let mut text = log::tail(&file, usize::MAX, most).map_err(failed)?;
        // A log cut to its end would lose its top, which says what the PC and
        // the build are.
        if fs::metadata(&file).is_ok_and(|m| m.len() > most) {
            text = format!("{}\n[...]\n{text}", log::head(&file, 120).map_err(failed)?);
        }
        disk::write(to.join(&name), clean(scrub, &text)).map_err(|e| format!("could not write {name}: {e}"))?;
        names.push(name);
    }
    Ok(names)
}

/// Windows' own record of the last day's crashes.
fn events(log: &str, query: &str) -> String {
    let query = format!("/q:*[System[{query} and TimeCreated[timediff(@SystemTime) <= 86400000]]]");
    let out = win::quiet(&win::system("wevtutil.exe"), &["qe", log, &query, "/f:text", "/c:20", "/rd:true"], None);
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The PC and the program.
fn system(i: &Install) -> String {
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let get = |key: &str, name: &str| win::machine(key, name).unwrap_or_default();
    let (ram, commit) = win::memory();
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    let mut out = format!("Windows: {} build {}\n", get(nt, "ProductName"), get(nt, "CurrentBuildNumber"));
    out += &format!("RAM: {:.1} GB; commit limit {:.1} GB\n", gb(ram), gb(commit));
    out += &format!("CPU: {}\n", get(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").trim());
    for d in check::drivers() {
        out += &format!("GPU: {}, driver {}\n", d.card, d.version);
    }
    let exe = play::exe(i);
    if let (Ok(m), Some(sum)) = (fs::metadata(&exe), ultrawide::sha(&exe)) {
        out += &format!("{}: {} bytes, sha256 {}\n", play::exe_name(i), m.len(), &sum[..16]);
    }
    let theirs = events("Application", "Provider[@Name='Application Error' or @Name='Windows Error Reporting']");
    for e in theirs.split("Event[").filter(|e| e.contains("larp") || e.contains("lnx.exe") || e.contains("_master.exe")).take(5) {
        out += &format!("\nCrash event:\n{}\n", e.lines().skip(1).take(24).collect::<Vec<_>>().join("\n"));
    }
    for e in events("System", "Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41").split("Event[").skip(1).take(3) {
        let when = e.lines().find_map(|l| l.trim().strip_prefix("Date:")).unwrap_or("").trim();
        out += &format!("\nWindows restarted without a clean shutdown at {when}\n");
    }
    out
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Report {
    pub id: String,
    pub files: Vec<String>,
    pub bytes: u64,
    /// The message it goes with.
    pub text: Vec<(String, String)>,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Report {
    pub fn zip(&self) -> PathBuf {
        self.dir.join(self.zip_name())
    }

    pub fn zip_name(&self) -> String {
        format!("report-{}.zip", self.id)
    }
}

/// Makes the files and the zip in a new folder of `work`. The folder of the
/// report before goes.
pub fn make(i: &Install, work: &Path, stamp: &str, text: [String; 3], scrub: &Scrubber) -> Result<Report, String> {
    for old in fs::read_dir(work).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("report-")) {
        let _ = fs::remove_dir_all(old.path());
    }
    let dir = work.join(format!("report-{stamp}"));
    fs::create_dir_all(&dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    let id = stamp.replace('-', "");
    let system = clean(scrub, &system(i));
    let line = |start: &str| system.lines().find(|l| l.starts_with(start)).unwrap_or("not found").to_owned();
    let [what, doing, often] = text.map(|t| clean(scrub, &t.split_whitespace().collect::<Vec<_>>().join(" ")));
    let mut text = vec![("What happened".to_owned(), what), ("Before it".into(), doing), ("How often".into(), often)];
    text.retain(|(_, t)| !t.is_empty());
    text.extend([("Card".into(), line("GPU:")), ("Program".into(), line(&format!("{}:", play::exe_name(i))))]);
    let mut report = Report { id, files: Vec::new(), bytes: 0, text, dir };
    for most in [3 << 20, 1 << 20] {
        let mut files = gather(i, &report.dir, most, scrub)?;
        if !files.iter().any(|f| f.ends_with(".log")) {
            let _ = fs::remove_dir_all(&report.dir);
            return Err("there are no logs yet: start the game once first".into());
        }
        disk::write(report.dir.join("system.txt"), &system).map_err(|e| e.to_string())?;
        files.push("system.txt".into());
        report.files = files;
        report.bytes = zip(&report)?;
        if report.bytes <= MOST {
            return Ok(report);
        }
    }
    Err("the logs are too large for one report: open the logs folder and hand on the part you need".into())
}

/// Windows' own tar writes the zip.
fn zip(r: &Report) -> Result<u64, String> {
    let _ = fs::remove_file(r.zip());
    let name = r.zip_name();
    let args: Vec<&str> = ["-a", "-c", "-f", &name].into_iter().chain(r.files.iter().map(String::as_str)).collect();
    let out = win::quiet(&win::system("tar.exe"), &args, Some(&r.dir)).map_err(|e| format!("could not make the zip: {e}"))?;
    if !out.status.success() {
        return Err(format!("could not make the zip: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    fs::metadata(r.zip()).map(|m| m.len()).map_err(|e| e.to_string())
}

/// The developer's address for reports, if this package has one.
pub fn address(bin: &Path) -> Option<String> {
    let text = disk::read_to_string(bin.join("webhook.url")).ok()?;
    let line = text.trim_start_matches('\u{FEFF}').lines().next()?.trim().to_owned();
    Regex::new(r"^https://(discord|discordapp|fluxer)\.com/api/webhooks/\d+/[\w-]+$").unwrap().is_match(&line).then_some(line)
}

fn last(i: &Install) -> PathBuf {
    i.script.home.join("report-last.txt")
}

/// Minutes to wait before another report.
pub fn wait(i: &Install) -> Option<u64> {
    let since = fs::metadata(last(i)).ok()?.modified().ok()?.elapsed().ok()?;
    PAUSE.checked_sub(since).filter(|d| !d.is_zero()).map(|d| d.as_secs().div_ceil(60))
}

pub fn sent(i: &Install, stamp: &str) {
    let _ = disk::write(last(i), stamp);
}

fn message(r: &Report) -> String {
    let cut = |t: &str, n: usize| if t.chars().count() <= n { t.to_owned() } else { t.chars().take(n - 1).chain(['…']).collect() };
    let mut fields = r.text.iter();
    let what = fields.next().map(|(_, t)| cut(t, 3500)).unwrap_or_default();
    let fields: Vec<_> = fields.map(|(n, t)| serde_json::json!({ "name": n, "value": cut(t, 1000), "inline": false })).collect();
    serde_json::json!({
        "username": "Larp reports",
        // No text in it can call anyone.
        "allowed_mentions": { "parse": [] },
        "embeds": [{ "title": format!("Report {}", r.id), "description": what, "color": 0xC6263E, "fields": fields }],
    })
    .to_string()
}

/// Sends the report. The address goes in by the pipe, so that it is in no
/// list of running programs and in no error.
pub fn send(r: &Report, address: &str) -> Result<(), String> {
    disk::write(r.dir.join("message.json"), message(r)).map_err(|e| e.to_string())?;
    let zip = r.zip_name();
    let config = format!(
        "url = \"{address}\"\nform = \"payload_json=<message.json;type=application/json\"\nform = \"files[0]=@{zip};type=application/zip\"\n"
    );
    let mut curl = Command::new(win::system("curl.exe"));
    win::no_window(&mut curl);
    let mut curl = curl
        .args(["-q", "-sSf", "--max-time", "180", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--config", "-"])
        .current_dir(&r.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start sending: {e}"))?;
    let given = curl.stdin.take().unwrap().write_all(config.as_bytes());
    let out = curl.wait_with_output().map_err(|e| e.to_string())?;
    if given.is_err() || !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).replace(address, "the address");
        return Err(format!("the report could not be sent: {}", why.trim()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    const GOOD: &str = "After driving through the tunnel at night the whole road turned black and stayed that way until I restarted the game twice.";

    #[test]
    fn a_report_that_says_nothing_is_refused() {
        assert_eq!(lacking(GOOD, 15, 80, "It"), None);
        for bad in ["", "it crashes", "game broken please fix", &"word ".repeat(30), &format!("{GOOD} aaaaaaaaaa"), &"12 34 56 78 90 ".repeat(8)] {
            assert!(lacking(bad, 15, 80, "It").is_some(), "{bad}");
        }
    }

    fn package() -> (tempfile::TempDir, Install) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("pkg");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join(r"bin/launch.ps1"), "").unwrap();
        let i = Install::open(&root, &dir.path().join("roaming")).unwrap();
        (dir, i)
    }

    fn made(i: &Install, dir: &Path) -> Report {
        let logs = i.script.home.join("logs");
        fs::create_dir_all(logs.join("previous")).unwrap();
        fs::write(logs.join("play.log"), "C:\\Users\\marie\\x (LARP_OWNED=1,2,3) on BOX-77\n").unwrap();
        fs::write(logs.join(r"previous/play-20260101-000000.log"), "old").unwrap();
        fs::write(i.root.join("options.ini"), "frame_rate = 60\n").unwrap();
        let scrub = Scrubber::new("marie", "BOX-77", r"C:\Users\marie");
        make(i, &dir.join("work"), "20260101-000000", ["marie saw it".into(), String::new(), "often".into()], &scrub).unwrap()
    }

    #[test]
    fn a_log_too_big_to_send_whole_keeps_its_top() {
        let (dir, i) = package();
        let logs = i.script.home.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let filler = "a line in the middle of a long run\n".repeat(20_000);
        fs::write(logs.join("play.log"), format!("this run: LNX-xsp\n{filler}the last line\n")).unwrap();
        let to = dir.path().join("to");
        fs::create_dir_all(&to).unwrap();
        gather(&i, &to, 64 << 10, &Scrubber::new("", "", "")).unwrap();
        let kept = fs::read_to_string(to.join("play.log")).unwrap();
        assert!(kept.starts_with("this run: LNX-xsp\n") && kept.trim_end().ends_with("the last line"), "{}", &kept[..200]);
        assert!(kept.contains("\n[...]\n") && kept.len() < 80 << 10, "{}", kept.len());
    }

    #[test]
    fn the_ids_of_owned_add_ons_leave_no_report() {
        let logged = "INFO main larp_hle::modules::xstore: store: add-ons the user owns (LARP_OWNED) owned=[\"9ABCDEF01234\", \"9ZZZZZZZZZZZ\"]\n\
                      switches=[(\"LARP_OWNED\", \"9ABCDEF01234\"), (\"LARP_OTHER\", \"1\")]";
        let out = clean(&Scrubber::new("", "", ""), logged);
        assert!(!out.contains("9ABCDEF01234") && !out.contains("9ZZZZZZZZZZZ"), "{out}");
        assert!(out.contains("LARP_OTHER"), "{out}");
        let asked = "INFO store: durable licence asked store_id=9ABCDEF01234 owned=true\nnext line";
        let out = clean(&Scrubber::new("", "", ""), asked);
        assert!(!out.contains("9ABCDEF01234") && out.ends_with("\nnext line"), "{out}");
    }

    #[test]
    fn a_report_has_the_logs_without_names() {
        let (dir, i) = package();
        assert!(make(&i, &dir.path().join("work"), "1", Default::default(), &Scrubber::new("", "", "")).unwrap_err().contains("no logs"));
        let r = made(&i, dir.path());
        assert_eq!(r.files, ["play.log", "options.ini", "previous-play-20260101-000000.log", "system.txt"]);
        let all: String = r.files.iter().map(|f| fs::read_to_string(r.dir.join(f)).unwrap()).collect();
        assert!(!all.contains("marie") && !all.contains("BOX-77") && !all.contains("1,2,3"), "{all}");
        assert_eq!(r.text[0].1, "<user> saw it");
        let names = win::quiet(&win::system("tar.exe"), &["-tf", &r.zip_name()], Some(&r.dir)).unwrap();
        assert_eq!(String::from_utf8_lossy(&names.stdout).lines().collect::<Vec<_>>(), r.files);
        assert!(fs::read(r.zip()).unwrap().starts_with(b"PK"));
    }

    #[test]
    fn only_the_known_kinds_of_address_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let try_it = |t: &str| {
            fs::write(dir.path().join("webhook.url"), t).unwrap();
            address(dir.path())
        };
        assert!(try_it("https://discord.com/api/webhooks/12/ab-c_d\r\n").is_some());
        for bad in ["http://discord.com/api/webhooks/12/ab", "https://example.org/api/webhooks/1/a", "https://discord.com/api/webhooks/1/a\"x", ""] {
            assert_eq!(try_it(bad), None);
        }
    }

    /// To a server of the test's own on this PC.
    #[test]
    fn a_report_is_sent_as_one_message_with_its_zip() {
        let (dir, i) = package();
        let r = made(&i, dir.path());
        for (answer, good) in [("204 No Content", true), ("429 Too Many Requests", false)] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/hook/secret", server.local_addr().unwrap());
            let got = std::thread::spawn(move || {
                let (mut c, _) = server.accept().unwrap();
                c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let (mut all, mut part) = (Vec::new(), [0; 4096]);
                let text = |a: &[u8]| String::from_utf8_lossy(a).into_owned();
                loop {
                    let n = c.read(&mut part).unwrap_or(0);
                    all.extend_from_slice(&part[..n]);
                    let t = text(&all);
                    let size = t.lines().find_map(|l| l.strip_prefix("Content-Length: ")?.trim().parse::<usize>().ok());
                    let body = all.windows(4).position(|w| w == b"\r\n\r\n").map(|at| all.len() - at - 4);
                    if n == 0 || size.is_some_and(|s| body.is_some_and(|b| b >= s)) {
                        break;
                    }
                }
                c.write_all(format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
                text(&all)
            });
            let done = send(&r, &url);
            assert_eq!(done.is_ok(), good, "{done:?}");
            assert!(!format!("{done:?}").contains("secret"));
            let body = got.join().unwrap();
            assert!(body.contains("name=\"payload_json\"") && body.contains("\"allowed_mentions\":{\"parse\":[]}") && body.contains("<user> saw it"));
            assert!(body.contains("filename=\"report-20260101000000.zip\"") && body.contains("PK"));
        }
    }

    #[test]
    fn reports_wait_for_each_other() {
        let (_dir, i) = package();
        assert_eq!(wait(&i), None);
        fs::create_dir_all(&i.script.home).unwrap();
        sent(&i, "now");
        assert_eq!(wait(&i), Some(5));
    }
}
