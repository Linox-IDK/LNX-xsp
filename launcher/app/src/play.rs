//! Starting the game through the package's own script, so that a start from
//! here and one from the script itself are the same.

use crate::docs;
use crate::install::Install;
use crate::log;
use std::fs;
use std::path::{Path, PathBuf};

/// What a start is asked for besides the files: kept in last-choice.txt.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Launch {
    pub series_s: bool,
    pub size: String,
    /// The ultrawide mod.
    #[serde(default)]
    pub wide: bool,
    /// Keep the game's intro video.
    #[serde(default)]
    pub intro: bool,
}

impl Default for Launch {
    fn default() -> Self {
        Launch { series_s: true, size: "1920x1080".into(), wide: false, intro: false }
    }
}

/// The sizes the game has.
pub const SIZES: &[&str] = &[
    "3840x2160", "7680x2160", "5120x2160", "5120x1440", "3440x1440", "2560x1080", "3840x2400", "2880x1800", "2560x1600",
    "2560x1440", "1920x1200", "1920x1080", "1664x936", "1280x720",
];

impl Launch {
    /// From last-choice.txt: `console;size;ultrawide mod`, and `;1` more to
    /// keep the intro video. 0 is Series X, and the mod on.
    pub fn parse(text: &str) -> Option<Launch> {
        // Blood says (`blood/play.blood`), here and below; the Rust without the DLL.
        crate::blood::parse_launch(text).unwrap_or_else(|| Launch::parse_in_rust(text))
    }

    pub(crate) fn parse_in_rust(text: &str) -> Option<Launch> {
        let mut parts = text.trim_start_matches('\u{FEFF}').lines().next()?.trim().split(';');
        let (console, size) = (parts.next()?, parts.next()?);
        let (wide, intro) = (parts.next() == Some("0"), parts.next() == Some("1"));
        SIZES.contains(&size).then(|| Launch { series_s: console == "1", size: size.to_owned(), wide, intro })
    }

    /// The line for last-choice.txt.
    pub fn line(&self) -> String {
        crate::blood::launch_line(self).unwrap_or_else(|| self.line_in_rust())
    }

    pub(crate) fn line_in_rust(&self) -> String {
        format!("{};{};{}{}", u8::from(self.series_s), self.size, u8::from(!self.wide), if self.intro { ";1" } else { "" })
    }

    /// The mod and the game's own ultrawide sizes clash: with it on, only a 16:9 size is passed.
    fn size_to_pass(&self) -> bool {
        let (w, h) = self.size.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))).unwrap_or((16.0, 9.0));
        !self.wide || (w / h - 16.0 / 9.0).abs() <= 0.02
    }
}

/// How this one start differs from the usual.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Usual,
    /// Without the extra switches and the ultrawide mod.
    Safe,
    /// With everything in the log.
    Detailed,
}

/// The arguments for powershell.exe.
pub fn arguments(install: &Install, launch: &Launch, how: How) -> Result<Vec<String>, String> {
    let script = install.root.join("bin").join("launch.ps1").display().to_string();
    crate::blood::arguments(&script, launch, how, install.script.safe).unwrap_or_else(|| arguments_in_rust(install, launch, how))
}

pub(crate) fn arguments_in_rust(install: &Install, launch: &Launch, how: How) -> Result<Vec<String>, String> {
    if !SIZES.contains(&launch.size.as_str()) {
        return Err(format!("{} is not a size the game has", launch.size));
    }
    let script = install.root.join("bin").join("launch.ps1").display().to_string();
    let mut args: Vec<String> =
        ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &script].map(String::from).into();
    if how == How::Safe || launch.size_to_pass() {
        args.extend(["-Resolution".into(), launch.size.clone()]);
    }
    if how == How::Detailed {
        args.push("-Diag".into());
    }
    if launch.intro {
        args.push("-Intro".into());
    }
    if how == How::Safe {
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
    crate::blood::pipelines_left(tail).unwrap_or_else(|| pipelines_left_in_rust(tail))
}

pub(crate) fn pipelines_left_in_rust(tail: &str) -> Option<u32> {
    tail.lines().rev().find_map(|l| l.split_once(" without a host pipeline (")?.1.split_once(" being made)")?.0.parse().ok())
}

/// The switches that change the translated shaders: another value of one
/// builds them all again.
fn shader_switches(env: &str) -> Vec<String> {
    crate::blood::shader_switches(env).unwrap_or_else(|| shader_switches_in_rust(env))
}

pub(crate) fn shader_switches_in_rust(env: &str) -> Vec<String> {
    const WHOLE: [&str; 6] = ["LEGACY_MUL", "DEPTH_OF_FIELD", "DARK_EDGES", "HEAT_HAZE", "SAMPLER_ORDER", "VODKA_SHADERS"];
    const START: [&str; 4] = ["SHADER_", "F16_", "WAVE", "NO_"];
    let mut all: Vec<String> = docs::switches(env)
        .into_iter()
        .filter(|s| s.on)
        .filter(|s| {
            let name = s.name.split_once('_').map_or("", |(_, n)| n);
            WHOLE.contains(&name) || START.iter().any(|p| name.starts_with(p))
        })
        .map(|s| format!("{}={}", s.name, s.value))
        .collect();
    all.sort();
    all
}

/// What the next start will do about shaders, and why.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Outlook {
    pub shaders: Shaders,
    pub why: String,
    pub switches: Vec<String>,
}

/// `env` is extra-env.txt; `kept` remembers its shader switches as of the
/// last finished build.
pub fn outlook(cache: &Path, exe: &Path, env: &Path, kept: &Path) -> Outlook {
    let time = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    let switches = shader_switches(&fs::read_to_string(env).unwrap_or_default());
    let line = switches.join("\n");
    let before = fs::read_to_string(kept).ok().map(|k| k.trim().replace("\r\n", "\n"));
    let state = shaders(cache, exe);
    let env_old = time(env) <= time(&cache.join("shaders-ready.txt"));
    let (shaders, why, keep) = crate::blood::outlook(state, env_old, before.as_deref(), &line)
        .unwrap_or_else(|| verdict_in_rust(state, env_old, before.as_deref(), &line));
    if keep {
        let _ = fs::write(kept, &line);
    }
    Outlook { shaders, why, switches }
}

/// What the start will do, from what is on record: the state, the words, and
/// whether to keep what the switches are now.
pub(crate) fn verdict_in_rust(state: Shaders, env_old: bool, before: Option<&str>, line: &str) -> (Shaders, String, bool) {
    let same = before == Some(line);
    let built = "Every shader is built. No long wait.";
    let (shaders, why, keep) = match state {
        Shaders::Cold => (Shaders::Cold, "No finished build is on record in this folder. Plan about 30 minutes for the first start.", false),
        Shaders::Maybe => (Shaders::Maybe, "The program is newer than the last finished build. It builds again only if the shaders changed.", false),
        // Unchanged since the build ended: these are the ones it was made with.
        Shaders::Ready if env_old => (Shaders::Ready, built, !same),
        Shaders::Ready if same => (Shaders::Ready, built, false),
        Shaders::Ready if before.is_some() => (Shaders::Cold, "A switch that changes the shaders was changed, so they are all built again.", false),
        Shaders::Ready => (Shaders::Maybe, "The switches changed after the last build. If one of them changes the shaders, they are built again.", false),
    };
    (shaders, why.into(), keep)
}

/// Minutes until the shaders are built, from how fast they went in the last minute or more.
pub fn minutes_left(tail: &str) -> Option<u32> {
    crate::blood::minutes_left(tail).unwrap_or_else(|| minutes_left_in_rust(tail))
}

pub(crate) fn minutes_left_in_rust(tail: &str) -> Option<u32> {
    let mut points = tail.lines().rev().filter_map(|l| Some((log::seconds(l)?, i64::from(pipelines_left(l)?))));
    let (now, left) = points.next()?;
    let (then, more) = points.find(|(t, _)| now - t >= 60)?;
    (more > left).then(|| ((left * (now - then)) as f64 / ((more - left) * 60) as f64).ceil() as u32)
}

/// The program's file name, and the one it had in older packages.
pub const PROGRAMS: [&str; 2] = ["lnx.exe", "larp.exe"];

/// The program that a start runs: the older name's only where the new one is
/// not there (as in `bin\launch.ps1`).
pub fn exe(install: &Install) -> PathBuf {
    let bin = install.root.join("bin");
    let there = PROGRAMS.iter().map(|n| bin.join(n)).find(|p| p.is_file());
    there.unwrap_or_else(|| bin.join(PROGRAMS[0]))
}

/// Its file name.
pub fn exe_name(install: &Install) -> String {
    exe(install).file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::install::Script;

    #[test]
    fn the_last_choice_is_kept_in_one_line() {
        let l = Launch::parse("0;2560x1440;0\r\n").unwrap();
        assert_eq!(l, Launch { series_s: false, size: "2560x1440".into(), wide: true, intro: false });
        assert_eq!(l.line(), "0;2560x1440;0");
        let l = Launch { intro: true, ..Launch::default() };
        assert_eq!(l.line(), "1;1920x1080;1;1");
        assert_eq!(Launch::parse(&l.line()), Some(l));
        assert_eq!(Launch::parse("1;'; calc;1"), None);
        assert_eq!(Launch::parse(""), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_start_goes_through_the_packages_script() {
        let root = PathBuf::from(r"D:\a b");
        let script = Script { home: root.clone(), cache_pick: root.join("c"), rate_from_options: false, rates: vec![], options: vec![], safe: false };
        let i = Install { root, script };
        let a = arguments(&i, &Launch::default(), How::Usual).unwrap();
        assert_eq!(a.last().unwrap(), "-SeriesS");
        assert!(a.windows(2).any(|w| w == ["-File", r"D:\a b\bin\launch.ps1"]));
        assert!(a.windows(2).any(|w| w == ["-Resolution", "1920x1080"]));
        let x = arguments(&i, &Launch { series_s: false, size: "1280x720".into(), wide: true, intro: true }, How::Detailed).unwrap();
        assert!(!x.contains(&"-SeriesS".to_owned()));
        assert_eq!(x[x.len() - 4..], ["-Resolution", "1280x720", "-Diag", "-Intro"]);
        let y = arguments(&i, &Launch { size: "3440x1440".into(), wide: true, ..Launch::default() }, How::Usual).unwrap();
        assert!(!y.contains(&"-Resolution".to_owned()), "the mod sets the size");
        assert!(arguments(&i, &Launch { size: "1;2".into(), ..Launch::default() }, How::Usual).is_err());
        assert!(arguments(&i, &Launch::default(), How::Safe).is_err(), "the script has no -Safe");
    }

    #[test]
    fn an_older_packages_program_is_found_and_the_new_one_goes_first() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        fs::write(bin.join("launch.ps1"), "").unwrap();
        let i = Install::open(dir.path(), dir.path()).unwrap();
        assert_eq!(exe_name(&i), "lnx.exe", "none there");
        fs::write(bin.join("larp.exe"), "").unwrap();
        assert_eq!(exe(&i), bin.join("larp.exe"));
        fs::write(bin.join("lnx.exe"), "").unwrap();
        assert_eq!(exe(&i), bin.join("lnx.exe"));
    }

    #[test]
    fn the_shader_note_follows_the_finished_compile() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, mark) = (dir.path().join("lnx.exe"), dir.path().join("shaders-ready.txt"));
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

    #[test]
    fn a_changed_shader_switch_means_a_new_build() {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n);
        let at = |f: &str, s: u64| {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + s);
            fs::File::options().write(true).open(p(f)).unwrap().set_modified(time).unwrap();
        };
        for (f, text) in [("lnx.exe", ""), ("env", "LARP_LEGACY_MUL=near\nLNX_VRAM=1\n#LARP_NO_X=1\n")] {
            fs::write(p(f), text).unwrap();
            at(f, 0);
        }
        let look = || outlook(dir.path(), &p("lnx.exe"), &p("env"), &p("kept"));
        assert_eq!(look().shaders, Shaders::Cold);
        fs::write(p("shaders-ready.txt"), "").unwrap();
        at("shaders-ready.txt", 10);
        assert_eq!((look().shaders, look().switches), (Shaders::Ready, vec!["LARP_LEGACY_MUL=near".into()]));
        fs::write(p("env"), "LARP_LEGACY_MUL=near\nLNX_VRAM=report\n").unwrap();
        at("env", 20);
        assert_eq!(look().shaders, Shaders::Ready, "not a shader switch");
        fs::write(p("env"), "LARP_LEGACY_MUL=exact\n").unwrap();
        at("env", 30);
        assert_eq!(look().shaders, Shaders::Cold);
        at("shaders-ready.txt", 40);
        assert_eq!(look().shaders, Shaders::Ready, "built since");
        assert_eq!(fs::read_to_string(p("kept")).unwrap(), "LARP_LEGACY_MUL=exact");
    }

    #[test]
    fn the_time_left_follows_the_pace() {
        let line = |m: u32, s: u32, left: u32| format!("2026-01-01T10:{m:02}:{s:02}.5Z INFO 0 without a host pipeline ({left} being made), 0\n");
        let log = line(0, 0, 9000) + &line(0, 30, 8000) + "x\n" + &line(1, 30, 6000);
        assert_eq!(minutes_left(&log), Some(3));
        assert_eq!(minutes_left(&line(0, 0, 10)), None);
        assert_eq!(minutes_left(&(line(0, 0, 10) + &line(2, 0, 10))), None, "it stands still");
    }
}
