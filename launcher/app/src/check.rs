//! Looks for what keeps the game from starting, and mends what it safely
//! can: only after a click, and only for the player's own account.

use crate::install::Install;
#[cfg(windows)]
use crate::play;
use crate::win;
use std::fs;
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

/// A card's driver, from Windows' list of display adapters.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Driver {
    pub card: String,
    pub version: String,
    /// Days since it was made.
    pub age: Option<i64>,
}

pub fn drivers() -> Vec<Driver> {
    let mut all: Vec<Driver> = Vec::new();
    for n in 0..32 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{n:04}");
        let Some(card) = win::machine(&key, "DriverDesc") else { continue };
        if ["Basic", "Remote", "Virtual"].iter().any(|w| card.contains(w)) || all.iter().any(|d| d.card == card) {
            continue;
        }
        let age = win::machine(&key, "DriverDate").and_then(|d| made(&d)).map(|d| win::today() - d);
        all.push(Driver { version: win::machine(&key, "DriverVersion").unwrap_or_default(), age, card });
    }
    all
}

/// The day of a driver's date, `9-24-2026`.
fn made(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|n| n.trim().parse::<i64>().ok());
    let (m, d, y) = (p.next()??, p.next()??, p.next()??);
    Some(win::day(y, m, d))
}

/// NVIDIA's own number for a driver: 32.0.16.1664 is 616.64.
pub fn nvidia_number(version: &str) -> Option<String> {
    let mut parts = version.rsplit('.');
    let (last, before) = (parts.next()?, parts.next()?);
    let last = format!("{:0>4}", last);
    let digits = before.bytes().chain(last.bytes()).all(|b| b.is_ascii_digit());
    (digits && last.len() == 4 && !before.is_empty()).then(|| format!("{}{}.{}", &before[before.len() - 1..], &last[..2], &last[2..]))
}

/// The series the crash figures favour where DLSS generates frames ([`crate::warn`]): on those
/// cards its age alone is no reason to leave it for a newer one.
pub fn kept_on_purpose(card: &str, number: &str) -> bool {
    number.starts_with("617.") && (card.contains("RTX 50") || card.contains("RTX 40"))
}

/// Why another NVIDIA driver would be better, if so.
pub fn driver_advice(all: &[Driver]) -> Option<String> {
    let d = all.iter().find(|d| d.card.contains("NVIDIA"))?;
    let number = nvidia_number(&d.version)?;
    if number.starts_with("616.") && d.card.contains("RTX 50") {
        return Some(format!("NVIDIA driver {number} can crash RTX 50 cards while shaders are built. Another version is safer."));
    }
    d.age.filter(|&a| a > 90 && !kept_on_purpose(&d.card, &number)).map(|_| format!("NVIDIA driver {number} is more than 3 months old. A newer one may run better."))
}

fn walk(dir: &Path, all: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), all),
            Ok(t) if t.is_file() => all.push(e.path()),
            _ => {}
        }
    }
}

fn mark_of(file: &Path) -> PathBuf {
    let mut m = file.as_os_str().to_owned();
    m.push(":Zone.Identifier");
    m.into()
}

/// The files of `bin` that Windows holds for downloaded.
fn blocked(bin: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    walk(bin, &mut all);
    all.retain(|f| fs::File::open(mark_of(f)).is_ok());
    all
}

/// Takes the mark of a download from the files of `bin`; gives how many.
pub fn unblock(bin: &Path) -> Result<usize, String> {
    let all = blocked(bin);
    for f in &all {
        fs::remove_file(mark_of(f)).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(all.len())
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

#[cfg(windows)]
pub fn run(i: &Install) -> Vec<Finding> {
    let bin = i.root.join("bin");
    let mut all = Vec::new();
    let build = win::machine(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
    all.push(if build >= 19045 {
        finding(Mark::Good, format!("Windows build {build} is new enough."))
    } else {
        finding(Mark::Bad, format!("Windows build {build} is too old. Update to Windows 10 22H2 or Windows 11."))
    });
    let missing: Vec<&str> = ["larp.exe", "SDL3.dll", r"D3D12\D3D12Core.dll"].into_iter().filter(|f| !bin.join(f).is_file()).collect();
    all.push(if missing.is_empty() {
        finding(Mark::Good, "The program's files are all there.")
    } else {
        finding(
            Mark::Bad,
            format!(
                "Missing in the bin folder: {}. Your antivirus may have taken them away. Restore them there (or make this folder an exception), or unpack the zip again.",
                missing.join(", ")
            ),
        )
    });
    all.push(match blocked(&bin).len() {
        0 => finding(Mark::Good, "No file is marked as downloaded from the internet."),
        n => Finding {
            fix: Some("unblock"),
            ..finding(Mark::Bad, format!("{n} {} marked as downloaded, and Windows may refuse to load them.", if n == 1 { "file is" } else { "files are" }))
        },
    });
    let drivers = drivers();
    for d in &drivers {
        let number = if d.card.contains("NVIDIA") { nvidia_number(&d.version) } else { None };
        all.push(finding(Mark::Note, format!("{}, driver {}.", d.card, number.as_deref().unwrap_or(&d.version))));
    }
    if !drivers.iter().any(|d| d.card.contains("NVIDIA")) {
        all.push(finding(Mark::Bad, "No NVIDIA card was found. The game is tested on NVIDIA RTX cards only."));
    } else if drivers.len() > 1 {
        all.push(finding(Mark::Note, "This PC has more than one graphics card, and Windows may start the game on the wrong one."));
    }
    if let Some(why) = driver_advice(&drivers) {
        all.push(Finding { fix: Some("driver"), ..finding(Mark::Bad, why) });
    }
    let weak = weak(HKEY_CURRENT_USER, &programs(i)).len();
    all.push(if weak == 0 {
        finding(Mark::Good, "Windows starts the game on the strong graphics card.")
    } else {
        Finding { fix: Some("card"), ..finding(Mark::Bad, "Windows is not told to start the game on the strong graphics card.") }
    });
    // An RTX 20 card and older has no Resizable BAR to turn on.
    let can = drivers.iter().any(|d| crate::warn::has_rebar(&d.card));
    match rebar_off() {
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
pub fn run(i: &Install) -> Vec<Finding> {
    let bin = i.root.join("bin");
    vec![
        finding(Mark::Note, "This is Linux: the launcher works, but the game itself starts on Windows only."),
        if bin.join("larp.exe").is_file() {
            finding(Mark::Good, "The program is in the package's bin folder.")
        } else {
            finding(Mark::Note, "larp.exe is not in the package's bin folder.")
        },
    ]
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, RegCloseKey, RegLoadAppKeyW};
    use windows::core::HSTRING;

    #[test]
    fn drivers_carry_nvidias_own_number() {
        assert_eq!(nvidia_number("32.0.16.1664").as_deref(), Some("616.64"));
        assert_eq!(nvidia_number("32.0.15.6603").as_deref(), Some("566.03"));
        assert_eq!(nvidia_number("32.0.15.303").as_deref(), Some("503.03"));
        assert_eq!(nvidia_number("x"), None);
    }

    #[test]
    fn a_driver_is_advised_against_when_it_crashes_or_is_old() {
        let d = |card: &str, version: &str, age| vec![Driver { card: card.into(), version: version.into(), age: Some(age) }];
        assert!(driver_advice(&d("NVIDIA GeForce RTX 5070", "32.0.16.1664", 3)).unwrap().contains("616.64"));
        assert_eq!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.16.1664", 3)), None);
        assert!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.15.6603", 91)).is_some());
        assert_eq!(driver_advice(&d("NVIDIA GeForce RTX 4070", "32.0.16.1742", 400)), None, "617.42 is kept on purpose");
        assert_eq!(driver_advice(&d("AMD Radeon", "1.2.3.4", 900)), None);
        assert_eq!(made("1-2-1970"), Some(1));
        assert_eq!(made("3-1-2024").unwrap() - made("2-28-2024").unwrap(), 2);
    }

    #[test]
    fn a_small_bar_is_seen() {
        let report = |bar| format!("    FB Memory Usage\n        Total : 16376 MiB\n        Used : 1 MiB\n    BAR1 Memory Usage\n        Total : {bar} MiB\n");
        assert_eq!(small_bar(&report(256)), Some(true));
        assert_eq!(small_bar(&report(16384)), Some(false));
        assert_eq!(small_bar(""), None);
    }

    #[test]
    fn the_mark_of_a_download_is_found_and_taken_away() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("in")).unwrap();
        let (a, b) = (dir.path().join("a.dll"), dir.path().join(r"in/b.dll"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        fs::write(mark_of(&b), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert_eq!(blocked(dir.path()), [b.clone()]);
        assert_eq!(unblock(dir.path()), Ok(1));
        assert!(blocked(dir.path()).is_empty());
        assert_eq!(fs::read(&b).unwrap(), b"b");
    }

    /// In a registry file of the test's own, not the account's.
    #[test]
    fn the_strong_card_is_asked_for_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = HKEY::default();
        // SAFETY: the file is the test's, and the key is closed below.
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.path().join("hive").as_os_str()), &mut root, KEY_ALL_ACCESS.0, 0, None).ok().unwrap() };
        let programs = [PathBuf::from(r"D:\a b\larp.exe"), PathBuf::from(r"D:\g\title.exe")];
        assert_eq!(prefer(root, &programs), Ok(2));
        assert_eq!(win::registry(root, PREFERENCES, r"D:\a b\larp.exe").as_deref(), Some("GpuPreference=2;"));
        assert_eq!(prefer(root, &programs), Ok(0));
        // SAFETY: opened above.
        unsafe { RegCloseKey(root).ok().unwrap() };
    }
}
