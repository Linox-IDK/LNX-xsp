//! Looks for what keeps the game from starting, and mends what it safely
//! can: only after a click, and only for the player's own account.

use crate::card::Card;
use crate::install::Install;
#[cfg(windows)]
use crate::play;
use crate::win;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Good,
    Note,
    Bad,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub mark: Mark,
    pub text: String,
    /// What the window's button for it asks for.
    pub fix: Option<&'static str>,
}

fn finding(mark: Mark, text: impl Into<String>) -> Finding {
    Finding { mark, text: text.into(), fix: None }
}

/// From this age in days a newer driver is suggested where the player looks (Check this PC): it may
/// run better. Only from the next does a window stop a start for it ([`crate::warn`]), which is
/// worth it later: an old driver makes a report hard to judge.
pub const AGING: i64 = 90;
pub const OLD: i64 = 180;

/// A card's driver, from Windows' list of display adapters.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Driver {
    pub card: String,
    pub version: String,
    /// Days since it was made.
    pub age: Option<i64>,
    /// The maker's and the card's number.
    pub device: Option<(u32, u32)>,
}

/// What is known of the driver of one card. Windows keeps the entries of cards taken out, and
/// two cards may have one name.
#[derive(Debug, PartialEq)]
pub enum Found<'a> {
    Nothing,
    One(&'a Driver),
    /// Entries of different versions: which one is in use is not known.
    Unclear,
}

/// The driver of `card`: by its numbers, and by its name only where an entry or the card has none.
pub fn driver_of<'a>(all: &'a [Driver], card: &Card) -> Found<'a> {
    let numbered: Vec<&Driver> = all.iter().filter(|d| d.device.is_some() && d.device == card.device).collect();
    let named = || all.iter().filter(|d| d.card == card.name && (d.device.is_none() || card.device.is_none())).collect();
    let found: Vec<&Driver> = if numbered.is_empty() { named() } else { numbered };
    match found[..] {
        [] => Found::Nothing,
        [first, ref more @ ..] if more.iter().all(|d| d.version == first.version) => Found::One(first),
        _ => Found::Unclear,
    }
}

/// The numbers in a driver's `MatchingDeviceId`, `pci\ven_10de&dev_2d04&...`.
fn device(id: &str) -> Option<(u32, u32)> {
    let id = id.to_ascii_lowercase();
    let after = |mark: &str| u32::from_str_radix(id.split_once(mark)?.1.get(..4)?, 16).ok();
    Some((after("ven_")?, after("dev_")?))
}

pub fn drivers() -> Vec<Driver> {
    let mut all: Vec<Driver> = Vec::new();
    for n in 0..32 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{n:04}");
        let Some(card) = win::machine(&key, "DriverDesc") else { continue };
        if ["Basic", "Remote", "Virtual"].iter().any(|w| card.contains(w)) {
            continue;
        }
        let age = win::machine(&key, "DriverDate").and_then(|d| made(&d)).map(|d| win::today() - d);
        let device = win::machine(&key, "MatchingDeviceId").and_then(|id| device(&id));
        let version = win::machine(&key, "DriverVersion").unwrap_or_default();
        if !all.iter().any(|d| (&d.card, &d.version, d.device) == (&card, &version, device)) {
            all.push(Driver { version, age, device, card });
        }
    }
    all
}

/// The day of a driver's date, `9-24-2026`.
fn made(date: &str) -> Option<i64> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::made_day(date).unwrap_or_else(|| made_in_rust(date))
}

pub(crate) fn made_in_rust(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|n| n.trim().parse::<i64>().ok());
    let (m, d, y) = (p.next()??, p.next()??, p.next()??);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (p.next().is_none() && (1..=days).contains(&d)).then(|| win::day(y, m, d))
}

/// NVIDIA's own number for a driver: 32.0.16.1664 is 616.64.
pub fn nvidia_number(version: &str) -> Option<String> {
    let mut parts = version.rsplit('.');
    let (last, before) = (parts.next()?, parts.next()?);
    if last.is_empty() || before.is_empty() {
        return None;
    }
    let last = format!("{:0>4}", last);
    let digits = before.bytes().chain(last.bytes()).all(|b| b.is_ascii_digit());
    (digits && last.len() == 4).then(|| format!("{}{}.{}", &before[before.len() - 1..], &last[..2], &last[2..]))
}

/// The series with fewer reported crashes where DLSS generates frames ([`crate::warn`]): on those
/// cards its age alone is no reason to hurry someone off it.
pub fn kept_on_purpose(card: &str, number: &str) -> bool {
    number.starts_with("617.") && (card.contains("RTX 50") || card.contains("RTX 40"))
}

/// Why another NVIDIA driver would be better, if so.
pub fn driver_advice(all: &[Driver]) -> Option<String> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::driver_advice(all).unwrap_or_else(|| driver_advice_in_rust(all))
}

pub(crate) fn driver_advice_in_rust(all: &[Driver]) -> Option<String> {
    let mut nvidia = all.iter().filter(|d| d.card.contains("NVIDIA"));
    let d = nvidia.next()?;
    // Entries of different versions: one of them may be of a card taken out.
    if nvidia.any(|other| other.version != d.version) {
        return None;
    }
    let number = nvidia_number(&d.version)?;
    if number.starts_with("616.") && d.card.contains("RTX 50") {
        return Some(format!("NVIDIA driver {number} can crash RTX 50 cards while shaders are built. Another version is safer."));
    }
    d.age.filter(|&a| a > AGING && !kept_on_purpose(&d.card, &number)).map(|_| format!("NVIDIA driver {number} is more than 3 months old. A newer one may run better."))
}

/// An entry of a folder: its path, and whether it is a folder (`None`: neither that nor a file).
type Entry = (PathBuf, Option<bool>);

fn entries(dir: &Path) -> io::Result<Vec<io::Result<Entry>>> {
    let entry = |e: fs::DirEntry| e.file_type().map(|t| (e.path(), (t.is_dir() || t.is_file()).then(|| t.is_dir())));
    Ok(fs::read_dir(dir)?.map(|e| e.and_then(entry)).collect())
}

/// What a look for downloaded files found.
#[derive(Debug, Default, PartialEq)]
struct Scan {
    marked: Vec<PathBuf>,
    /// Folders and files that could not be looked at.
    unread: usize,
}

impl Scan {
    fn look(&mut self, dir: &Path, entries: &impl Fn(&Path) -> io::Result<Vec<io::Result<Entry>>>, marked: &impl Fn(&Path) -> io::Result<bool>) {
        let Ok(all) = entries(dir) else {
            self.unread += 1;
            return;
        };
        for e in all {
            match e {
                Ok((path, Some(true))) => self.look(&path, entries, marked),
                Ok((path, Some(false))) => match marked(&path) {
                    Ok(true) => self.marked.push(path),
                    Ok(false) => {}
                    Err(_) => self.unread += 1,
                },
                Ok((_, None)) => {}
                Err(_) => self.unread += 1,
            }
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn finding(&self) -> Finding {
        match crate::blood::marked_files(self.marked.len(), self.unread) {
            Some((mark, button, text)) => Finding {
                mark: [Mark::Good, Mark::Note, Mark::Bad][usize::from(mark.min(2))],
                text,
                fix: button.then_some("unblock"),
            },
            None => self.finding_in_rust(),
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn finding_in_rust(&self) -> Finding {
        let unread = match self.unread {
            0 => String::new(),
            n => format!(" {n} {} in the bin folder could not be looked at.", if n == 1 { "place" } else { "places" }),
        };
        match self.marked.len() {
            0 if self.unread == 0 => finding(Mark::Good, "No file is marked as downloaded from the internet."),
            0 => finding(Mark::Note, format!("It is not known whether a file is marked as downloaded from the internet.{unread}")),
            n => Finding {
                fix: Some("unblock"),
                ..finding(Mark::Bad, format!("{n} {} marked as downloaded, and Windows may refuse to load them.{unread}", if n == 1 { "file is" } else { "files are" }))
            },
        }
    }
}

fn mark_of(file: &Path) -> PathBuf {
    let mut m = file.as_os_str().to_owned();
    m.push(":Zone.Identifier");
    m.into()
}

/// The files of `bin` that Windows holds for downloaded.
fn blocked(bin: &Path) -> Scan {
    // ERROR_INVALID_NAME: a drive whose files cannot carry a mark (exFAT).
    let none = |e: &io::Error| e.kind() == io::ErrorKind::NotFound || cfg!(windows) && e.raw_os_error() == Some(123);
    let marked = |f: &Path| match fs::File::open(mark_of(f)) {
        Ok(_) => Ok(true),
        Err(e) if none(&e) => Ok(false),
        Err(e) => Err(e),
    };
    let mut scan = Scan::default();
    scan.look(bin, &entries, &marked);
    scan
}

/// Takes the mark of a download from the files of `bin`; says for how many.
pub fn unblock(bin: &Path) -> Result<String, String> {
    let scan = blocked(bin);
    for f in &scan.marked {
        fs::remove_file(mark_of(f)).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    let done = format!("{} files are no longer marked as downloaded.", scan.marked.len());
    Ok(match scan.unread {
        0 => done,
        n => format!("{done} {n} could not be looked at."),
    })
}

#[cfg(windows)]
const PREFERENCES: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[cfg(windows)]
/// The programs that Windows does not start on the strong card.
fn weak(root: HKEY, programs: &[PathBuf]) -> Vec<String> {
    let set = |p: &String| win::registry(root, PREFERENCES, p).is_some_and(|v| v.contains("GpuPreference=2"));
    programs.iter().map(|p| p.display().to_string()).filter(|p| !set(p)).collect()
}

#[cfg(windows)]
fn programs(i: &Install) -> Vec<PathBuf> {
    [Some(play::exe(i)), i.game().ok().map(|(exe, _)| exe)].into_iter().flatten().collect()
}

#[cfg(windows)]
fn prefer(root: HKEY, programs: &[PathBuf]) -> Result<usize, String> {
    let all = weak(root, programs);
    for p in &all {
        win::set_registry(root, PREFERENCES, p, "GpuPreference=2;")?;
    }
    Ok(all.len())
}

#[cfg(windows)]
/// Has Windows start the game on the strong card, for this account.
pub fn prefer_strong_card(i: &Install) -> Result<usize, String> {
    prefer(HKEY_CURRENT_USER, &programs(i))
}

/// Whether Resizable BAR is off, from nvidia-smi's memory report.
#[cfg(windows)]
fn small_bar(report: &str) -> Option<bool> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::small_bar(report).unwrap_or_else(|| small_bar_in_rust(report))
}

pub(crate) fn small_bar_in_rust(report: &str) -> Option<bool> {
    let total = |part: &str| -> Option<u64> {
        let after = report.split_once(part)?.1;
        let line = after.lines().find(|l| l.trim_start().starts_with("Total"))?;
        line.split_once(':')?.1.trim().strip_suffix("MiB")?.trim().parse().ok()
    };
    let (vram, bar) = (total("FB Memory Usage")?, total("BAR1 Memory Usage")?);
    Some(vram > 2048 && bar < 1024)
}

/// Whether Resizable BAR is off, as NVIDIA's own tool tells it.
#[cfg(windows)]
pub fn rebar_off() -> Option<bool> {
    let smi = win::quiet(&win::system("nvidia-smi.exe"), &["-q", "-d", "MEMORY"], None).ok()?;
    small_bar(&String::from_utf8_lossy(&smi.stdout))
}

#[cfg(not(windows))]
pub fn rebar_off() -> Option<bool> {
    None
}

/// What was found out on the PC.
#[derive(Debug, Clone)]
pub struct PcFacts {
    pub build: u32,
    /// Files of the package that are not there.
    pub missing: Vec<String>,
    /// The finding about files marked as downloaded: how sure, whether there is a button, the words.
    pub marked: (u8, bool, String),
    /// Each graphics card Windows lists, with its driver's version.
    pub drivers: Vec<(String, String)>,
    /// The card in use is listed with more than one driver version.
    pub unclear: bool,
    pub card: String,
    pub advice: Option<String>,
    /// Programs Windows is not told to start on the strong card.
    pub weak: usize,
    pub rebar_off: Option<bool>,
}

#[cfg(windows)]
pub fn run(i: &Install, card: &Card) -> Vec<Finding> {
    let bin = i.root.join("bin");
    let build = win::machine(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
    let program = play::exe_name(i);
    let missing: Vec<String> =
        [program.as_str(), "SDL3.dll", r"D3D12\D3D12Core.dll"].into_iter().filter(|f| !bin.join(f).is_file()).map(str::to_owned).collect();
    let marked = blocked(&bin).finding();
    let marked = (marked.mark as u8, marked.fix.is_some(), marked.text);
    let all = drivers();
    let facts = PcFacts {
        build,
        missing,
        marked,
        drivers: all.iter().map(|d| (d.card.clone(), d.version.clone())).collect(),
        unclear: driver_of(&all, card) == Found::Unclear,
        card: card.name.clone(),
        advice: driver_advice(&all),
        weak: weak(HKEY_CURRENT_USER, &programs(i)).len(),
        rebar_off: rebar_off(),
    };
    findings_of(&facts)
}

/// The lines for what was found: Blood's (`blood/findings.blood`), or these.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn findings_of(facts: &PcFacts) -> Vec<Finding> {
    crate::blood::findings(facts).unwrap_or_else(|| findings_in_rust(facts))
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn findings_in_rust(facts: &PcFacts) -> Vec<Finding> {
    let mut all = Vec::new();
    let build = facts.build;
    all.push(if build >= 19045 {
        finding(Mark::Good, format!("Windows build {build} is new enough."))
    } else {
        finding(Mark::Bad, format!("Windows build {build} is too old. Update to Windows 10 22H2 or Windows 11."))
    });
    all.push(if facts.missing.is_empty() {
        finding(Mark::Good, "The program's files are all there.")
    } else {
        finding(
            Mark::Bad,
            format!(
                "Missing in the bin folder: {}. Your antivirus may have taken them away. Restore them there (or make this folder an exception), or unpack the zip again.",
                facts.missing.join(", ")
            ),
        )
    });
    let (mark, button, words) = &facts.marked;
    all.push(Finding { mark: [Mark::Good, Mark::Note, Mark::Bad][usize::from((*mark).min(2))], fix: button.then_some("unblock"), text: words.clone() });
    let drivers = &facts.drivers;
    for (card, version) in drivers {
        let number = if card.contains("NVIDIA") { nvidia_number(version) } else { None };
        all.push(finding(Mark::Note, format!("{card}, driver {}.", number.as_deref().unwrap_or(version))));
    }
    if !drivers.iter().any(|d| d.0.contains("NVIDIA")) {
        all.push(finding(Mark::Bad, "No NVIDIA card was found. The game is tested on NVIDIA RTX cards only."));
    } else if drivers.iter().any(|d| d.0 != drivers[0].0) {
        all.push(finding(Mark::Note, "This PC has more than one graphics card, and Windows may start the game on the wrong one."));
    }
    if facts.unclear {
        all.push(finding(Mark::Note, format!("Windows lists more than one driver version for {}, so its driver was not judged.", facts.card)));
    }
    if let Some(why) = &facts.advice {
        all.push(Finding { fix: Some("driver"), ..finding(Mark::Bad, why.clone()) });
    }
    all.push(if facts.weak == 0 {
        finding(Mark::Good, "Windows starts the game on the strong graphics card.")
    } else {
        Finding { fix: Some("card"), ..finding(Mark::Bad, "Windows is not told to start the game on the strong graphics card.") }
    });
    // An RTX 20 card and older has no Resizable BAR to turn on.
    let can = drivers.iter().any(|d| crate::warn::has_rebar(&d.0));
    match facts.rebar_off {
        Some(true) if can => all.push(finding(
            Mark::Bad,
            "Resizable BAR is off, so textures load much slower. Turn on \"Re-Size BAR Support\" and \"Above 4G Decoding\" in the BIOS (CSM must be off).",
        )),
        Some(false) => all.push(finding(Mark::Good, "Resizable BAR is on.")),
        _ => {}
    }
    all
}

#[cfg(not(windows))]
pub fn prefer_strong_card(_: &Install) -> Result<usize, String> {
    Err("this only works on Windows".into())
}

#[cfg(not(windows))]
pub fn run(i: &Install, _: &Card) -> Vec<Finding> {
    vec![
        finding(Mark::Note, "This is Linux: the launcher works, but the game itself starts on Windows only."),
        if play::exe(i).is_file() {
            finding(Mark::Good, "The program is in the package's bin folder.")
        } else {
            finding(Mark::Note, format!("{} is not in the package's bin folder.", play::exe_name(i)))
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, RegCloseKey, RegLoadAppKeyW};
    #[cfg(windows)]
    use windows::core::HSTRING;

    #[test]
    fn drivers_carry_nvidias_own_number() {
        assert_eq!(nvidia_number("32.0.16.1664").as_deref(), Some("616.64"));
        assert_eq!(nvidia_number("32.0.15.6603").as_deref(), Some("566.03"));
        assert_eq!(nvidia_number("32.0.15.303").as_deref(), Some("503.03"));
        for version in ["x", "", "32.0.16.", "32.0..1664", ".", "32.0.16.16x4", "32.0.16.16640"] {
            assert_eq!(nvidia_number(version), None, "{version}");
        }
    }

    #[test]
    fn a_driver_is_advised_against_when_it_crashes_or_is_old() {
        let d = |card: &str, version: &str, age| vec![Driver { card: card.into(), version: version.into(), age: Some(age), device: None }];
        assert!(driver_advice(&d("NVIDIA GeForce RTX 5070", "32.0.16.1664", 3)).unwrap().contains("616.64"));
        assert_eq!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.16.1664", 3)), None);
        assert_eq!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.15.6603", 90)), None);
        for age in [91, 180, 181] {
            assert!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.15.6603", age)).is_some(), "{age}");
        }
        assert_eq!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.16.1742", 400)), None, "617.42 is kept on purpose");
        assert_eq!(driver_advice(&d("AMD Radeon", "1.2.3.4", 900)), None);
        assert_eq!(made("1-2-1970"), Some(1));
        assert_eq!(made("3-1-2024").unwrap() - made("2-28-2024").unwrap(), 2);
    }

    #[test]
    fn only_a_day_of_the_calendar_is_a_drivers_date() {
        assert!(made("2-29-2024").is_some());
        assert!(made("9-24-2026").is_some());
        for date in ["2-29-2025", "2-29-1900", "13-1-2026", "0-1-2026", "4-31-2026", "1-0-2026", "9-24-2026-extra", "9-24", "", "9--2026", "a-b-c"] {
            assert_eq!(made(date), None, "{date}");
        }
    }

    #[test]
    fn a_look_that_missed_something_is_not_a_clean_one() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.dll"), "a").unwrap();
        assert_eq!(blocked(dir.path()).finding().mark, Mark::Good);
        let missing = blocked(&dir.path().join("gone"));
        assert_eq!(missing.unread, 1);
        assert_eq!(missing.finding().mark, Mark::Note);

        // A folder with a file that is fine, an entry and a folder that cannot be read, and a file held by another program.
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let entries = |dir: &Path| match dir.to_str().unwrap() {
            "bin" => Ok(vec![Ok(("fine".into(), Some(false))), Err(denied()), Ok(("shut".into(), Some(true))), Ok(("held".into(), Some(false)))]),
            _ => Err(denied()),
        };
        let look = |fine: bool| {
            let mut scan = Scan::default();
            scan.look(Path::new("bin"), &entries, &|f| if f == Path::new("held") { Err(denied()) } else { Ok(fine) });
            scan
        };
        assert_eq!(look(false), Scan { marked: vec![], unread: 3 });
        assert!(!look(false).finding().text.contains("No file is marked"));
        let some = look(true).finding();
        assert_eq!((some.mark, some.fix), (Mark::Bad, Some("unblock")));
        assert!(some.text.contains("3 places"), "{}", some.text);
    }

    #[test]
    fn a_cards_driver_is_found_by_its_numbers_and_never_guessed() {
        assert_eq!(device(r"pci\ven_10de&dev_2d04&subsys_53511462"), Some((0x10de, 0x2d04)));
        assert_eq!(device(r"PCI\VEN_1002&DEV_747E"), Some((0x1002, 0x747e)));
        for id in ["", "root\\basicdisplay", r"pci\ven_10de", r"pci\ven_10de&dev_2d"] {
            assert_eq!(device(id), None, "{id}");
        }
        let name = "NVIDIA GeForce RTX 4070 Laptop GPU";
        let d = |version: &str, number: Option<u32>| Driver { card: name.into(), version: version.into(), age: Some(3), device: number.map(|n| (0x10de, n)) };
        let card = |number: Option<u32>| Card { name: name.into(), family: crate::card::Family::Rtx40, vram_mb: 8188, device: number.map(|n| (0x10de, n)) };
        // Two cards of one name: each has its own driver.
        let two = [d("1", Some(0x2820)), d("2", Some(0x2860))];
        assert_eq!(driver_of(&two, &card(Some(0x2860))), Found::One(&two[1]));
        assert_eq!(driver_of(&two, &card(Some(0x9999))), Found::Nothing);
        assert_eq!(driver_of(&two, &card(None)), Found::Unclear);
        // The same card listed twice, once with a driver from before.
        assert_eq!(driver_of(&[d("1", Some(0x2860)), d("2", Some(0x2860))], &card(Some(0x2860))), Found::Unclear);
        let same = [d("2", Some(0x2860)), d("2", Some(0x2860))];
        assert_eq!(driver_of(&same, &card(Some(0x2860))), Found::One(&same[0]));
        // Without numbers the name is what there is.
        let bare = [d("2", None)];
        assert_eq!(driver_of(&bare, &card(Some(0x2860))), Found::One(&bare[0]));
        assert_eq!(driver_of(&[], &card(None)), Found::Nothing);
        assert_eq!(driver_advice(&[d("32.0.15.6603", None), d("32.0.16.1742", None)]), None, "which one is in use is not known");
    }

    #[cfg(windows)]
    #[test]
    fn a_small_bar_is_seen() {
        let report = |bar| format!("    FB Memory Usage\n        Total : 16376 MiB\n        Used : 1 MiB\n    BAR1 Memory Usage\n        Total : {bar} MiB\n");
        assert_eq!(small_bar(&report(256)), Some(true));
        assert_eq!(small_bar(&report(16384)), Some(false));
        assert_eq!(small_bar(""), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_mark_of_a_download_is_found_and_taken_away() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("in")).unwrap();
        let (a, b) = (dir.path().join("a.dll"), dir.path().join(r"in/b.dll"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        fs::write(mark_of(&b), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert_eq!(blocked(dir.path()), Scan { marked: vec![b.clone()], unread: 0 });
        assert!(unblock(dir.path()).unwrap().starts_with("1 files"));
        assert_eq!(blocked(dir.path()), Scan::default());
        assert_eq!(fs::read(&b).unwrap(), b"b");
    }

    /// In a registry file of the test's own, not the account's.
    #[cfg(windows)]
    #[test]
    fn the_strong_card_is_asked_for_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = HKEY::default();
        // SAFETY: the file is the test's, and the key is closed below.
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.path().join("hive").as_os_str()), &mut root, KEY_ALL_ACCESS.0, 0, None).ok().unwrap() };
        let programs = [PathBuf::from(r"D:\a b\lnx.exe"), PathBuf::from(r"D:\g\title.exe")];
        assert_eq!(prefer(root, &programs), Ok(2));
        assert_eq!(win::registry(root, PREFERENCES, r"D:\a b\lnx.exe").as_deref(), Some("GpuPreference=2;"));
        assert_eq!(prefer(root, &programs), Ok(0));
        // SAFETY: opened above.
        unsafe { RegCloseKey(root).ok().unwrap() };
    }
}
