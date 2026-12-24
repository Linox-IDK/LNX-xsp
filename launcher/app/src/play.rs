//! Starting the game through the package's own script, so that a start from
//! here and one from play.cmd are the same.

use crate::install::Install;
use std::path::{Path, PathBuf};

/// What a start is asked for besides the files: kept as menu.ps1 keeps it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Launch {
    pub series_s: bool,
    pub size: String,
}

impl Default for Launch {
    fn default() -> Self {
        Launch { series_s: true, size: "1920x1080".into() }
    }
}

/// The sizes the game has, as menu.ps1 lists them.
pub const SIZES: &[&str] = &[
    "3840x2160", "7680x2160", "5120x2160", "5120x1440", "3440x1440", "2560x1080", "3840x2400", "2880x1800", "2560x1600",
    "2560x1440", "1920x1200", "1920x1080", "1664x936", "1280x720",
];

impl Launch {
    /// From last-choice.txt: `console;size;ultrawide mod`.
    pub fn parse(text: &str) -> Option<Launch> {
        let mut parts = text.trim_start_matches('\u{FEFF}').lines().next()?.trim().split(';');
        let (console, size) = (parts.next()?, parts.next()?);
        SIZES.contains(&size).then(|| Launch { series_s: console == "1", size: size.to_owned() })
    }

    /// The line for last-choice.txt; what it said of the ultrawide mod stays.
    pub fn line(&self, before: &str) -> String {
        let ultrawide = before.trim().split(';').nth(2).filter(|u| *u == "0").unwrap_or("1");
        format!("{};{};{ultrawide}", u8::from(self.series_s), self.size)
    }
}

/// The arguments for powershell.exe.
pub fn arguments(install: &Install, launch: &Launch, safe: bool) -> Result<Vec<String>, String> {
    if !SIZES.contains(&launch.size.as_str()) {
        return Err(format!("{} is not a size the game has", launch.size));
    }
    let script = install.root.join("bin").join("launch.ps1").display().to_string();
    let mut args: Vec<String> =
        ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &script, "-Resolution", &launch.size].map(String::from).into();
    if safe {
        if !install.script.safe {
            return Err("this package's start script has no safe start".into());
        }
        args.push("-Safe".into());
    }
    if launch.series_s {
        args.push("-SeriesS".into());
    }
    Ok(args)
}

/// Whether the next start compiles shaders.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shaders {
    /// No finished compile on record.
    Cold,
    /// The program is newer than the last finished compile.
    Maybe,
    Ready,
}

pub fn shaders(cache: &Path, exe: &Path) -> Shaders {
    let time = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    match (time(&cache.join("shaders-ready.txt")), time(exe)) {
        (None, _) => Shaders::Cold,
        (Some(ready), Some(built)) if built > ready => Shaders::Maybe,
        _ => Shaders::Ready,
    }
}

/// Pipelines still being made, from the log's newest lines.
pub fn pipelines_left(tail: &str) -> Option<u32> {
    tail.lines().rev().find_map(|l| l.split_once(" without a host pipeline (")?.1.split_once(" being made)")?.0.parse().ok())
}

pub fn exe(install: &Install) -> PathBuf {
    install.root.join("bin").join("larp.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::Script;
    use std::fs;

    #[test]
    fn the_last_choice_is_shared_with_the_menu_script() {
        let l = Launch::parse("0;2560x1440;0\r\n").unwrap();
        assert_eq!(l, Launch { series_s: false, size: "2560x1440".into() });
        assert_eq!(Launch { series_s: true, ..l }.line("0;2560x1440;0"), "1;2560x1440;0");
        assert_eq!(Launch::default().line(""), "1;1920x1080;1");
        assert_eq!(Launch::parse("1;'; calc;1"), None);
        assert_eq!(Launch::parse(""), None);
    }

    #[test]
    fn a_start_goes_through_the_packages_script() {
        let root = PathBuf::from(r"D:\a b");
        let script = Script { home: root.clone(), cache_pick: root.join("c"), rate_from_options: false, rates: vec![], options: vec![], safe: false };
        let i = Install { root, script };
        let a = arguments(&i, &Launch::default(), false).unwrap();
        assert_eq!(a.last().unwrap(), "-SeriesS");
        assert!(a.windows(2).any(|w| w == ["-File", r"D:\a b\bin\launch.ps1"]));
        assert!(a.windows(2).any(|w| w == ["-Resolution", "1920x1080"]));
        let x = arguments(&i, &Launch { series_s: false, size: "1280x720".into() }, false).unwrap();
        assert!(!x.contains(&"-SeriesS".to_owned()));
        assert!(arguments(&i, &Launch { series_s: false, size: "1;2".into() }, false).is_err());
        assert!(arguments(&i, &Launch::default(), true).is_err(), "the script has no -Safe");
    }

    #[test]
    fn the_shader_note_follows_the_finished_compile() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, mark) = (dir.path().join("larp.exe"), dir.path().join("shaders-ready.txt"));
        fs::write(&exe, "").unwrap();
        assert_eq!(shaders(dir.path(), &exe), Shaders::Cold);
        fs::write(&mark, "").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        fs::File::options().write(true).open(&mark).unwrap().set_modified(later).unwrap();
        assert_eq!(shaders(dir.path(), &exe), Shaders::Ready);
        fs::File::options().write(true).open(&exe).unwrap().set_modified(later + std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(shaders(dir.path(), &exe), Shaders::Maybe);
    }

    #[test]
    fn progress_is_the_newest_line_of_the_log() {
        let log = "0 without a host pipeline (93798 being made), 0\nx\n0 without a host pipeline (47273 being made), 0\ny";
        assert_eq!(pipelines_left(log), Some(47273));
        assert_eq!(pipelines_left("x"), None);
    }
}
