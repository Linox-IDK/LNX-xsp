//! `LNX_NATIVE=1`: the second engine (`native/`, docs/native-engine.md) plays, and this one goes on if anything is missing for it.
//!
//! That engine is a set of programs of its own, in `native\` beside `lnx.exe`: all this module knows of it is one program to run, what
//! that prints, and what it ends with. Off by default, and nothing of it is looked at then.
//!
//! It never gets this engine's folders. Its cache is `<cache>-native`, its data `<data>-native`, and the saves there are a copy, made
//! the first time; from then on `shared_saves.rs` keeps the two alike. From Mandy's `apps/lnx/src/native.rs` (GPL-3.0-or-later), where both engines share one data folder.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use larp_core::Config;

const SWITCH: &str = "LNX_NATIVE";
/// Another folder with that engine, for whoever builds it.
const FOLDER: &str = "LNX_NATIVE_FOLDER";
/// Its own folders, for whoever wants them elsewhere.
const CACHE: &str = "LNX_NATIVE_CACHE_DIR";
const DATA: &str = "LNX_NATIVE_DATA_DIR";
/// Another folder with the game's files, for a player whose usual one has changed archives in it: this engine leaves the game's own check
/// of them as it is.
const GAME_DIR: &str = "LNX_NATIVE_GAME_DIR";
/// `1`: the mods folder is looked at (`.asi` and `.dll` mods; what is there was made for this engine, so not by itself).
const MODS: &str = "LNX_NATIVE_MODS";
/// `0`: the launcher has one set of pages for both engines, and what is chosen there for this one is handed over. Without it each engine has its own
/// settings, in its own files, and nothing of them goes across.
const PAGES: &str = "LNX_LAUNCHER_ENGINE_PAGES";
/// Which console the other engine is on, asked at every start.
const CONSOLE: &str = "LNX_NATIVE_CONSOLE";
const PROGRAM: &str = "lnx-native.exe";
/// The game itself, which [`PROGRAM`] makes and runs (`native/engine/apps/game/src/play.rs`).
const GAME: &str = "lnx-native-game.exe";
/// In front of its one line that says why the game did not begin with it, and the code it ends with then.
const WHY: &str = "native: not here: ";
const CANNOT: i32 = 77;
/// The folder of the title's saves, under a data folder.
pub(crate) const TITLE: &str = "7952987A";

/// What the other engine is told by names of its own, from what this one was told: files, and what goes by the PC.
const TOLD: [(&str, &str); 6] = [
    ("LARP_DLSS_PATH", "LNX_NATIVE_DLSS_PATH"),
    ("LARP_FSR_PATH", "LNX_NATIVE_FSR_PATH"),
    ("LARP_STREAMLINE_DIR", "LNX_NATIVE_STREAMLINE_DIR"),
    ("LARP_SUBRENDER_WORKERS", "LNX_NATIVE_SUBRENDER_WORKERS"),
    ("LARP_DSTORAGE_CACHE_GB", "LNX_NATIVE_DSTORAGE_CACHE_GB"),
    ("LARP_MFG_UNLOCKER_DLL", "LNX_NATIVE_MFG_UNLOCKER_FOUND"),
];
/// Settings, handed over with [`PAGES`] at 0 alone: a variable counts more than that engine's own files and its F10.
const TOLD_SETTINGS: [(&str, &str); 6] = [
    ("LARP_RESOLUTION", "LNX_NATIVE_RESOLUTION"),
    ("LARP_FRAME_RATE", "LNX_NATIVE_FRAME_RATE"),
    ("LARP_UPSCALER", "LNX_NATIVE_UPSCALER"),
    ("LARP_UPSCALER_SCALE", "LNX_NATIVE_UPSCALER_SCALE"),
    ("LARP_FRAME_GENERATION", "LNX_NATIVE_FRAME_GENERATION"),
    ("LARP_FRAME_GENERATOR", "LNX_NATIVE_FRAME_GENERATOR"),
];

/// How the game is to start, as this program was told on its command line.
pub struct Asked<'a> {
    pub series_s: bool,
    /// MB of the card's memory, for what is streamed and in all.
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    /// What the title itself is told.
    pub title_args: &'a [String],
}

/// Whether the player asked for the other engine.
pub fn asked_for() -> bool {
    std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1")
}

/// Plays the game with the other engine if the player asked for it: what the process is to end with then. `None`: this engine goes on, and
/// where the other one was asked for, one line says why.
pub fn play(exe: &Path, asked: &Asked) -> Option<i32> {
    if !asked_for() {
        return None;
    }
    run(exe, asked).inspect_err(|why| tracing::warn!("LNX-native: not used: {why}. LNX-legacy, our own engine, starts instead ({SWITCH}=1)")).ok()
}

/// `D:\x\cache` is `D:\x\cache-native` for the other engine; a drive's root gets a folder `native`.
fn beside(folder: &Path) -> PathBuf {
    match folder.file_name() {
        Some(name) => {
            let mut name = name.to_owned();
            name.push("-native");
            folder.with_file_name(name)
        }
        None => folder.join("native"),
    }
}

/// Where the other engine's data is, or would be.
pub(crate) fn data_folder(ours: &Path) -> PathBuf {
    let theirs = std::env::var_os(DATA).filter(|v| !v.is_empty()).map_or_else(|| beside(ours), PathBuf::from);
    std::path::absolute(&theirs).unwrap_or(theirs)
}

fn of(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Where the other engine keeps its things: `theirs` (or what the player named), made if it is not there. Never this engine's folder, nor one
/// in the other, by whatever name.
fn own_folder(named: Option<PathBuf>, ours: &Path) -> Result<PathBuf, String> {
    let theirs = std::path::absolute(named.unwrap_or_else(|| beside(ours))).map_err(|e| of(ours, e))?;
    let is = |path: &Path| std::fs::canonicalize(path);
    if let Ok(ours) = is(ours) {
        // (Before it is made: nothing new in our folder either.)
        let there = theirs.ancestors().find(|p| p.exists()).ok_or_else(|| of(&theirs, "no such drive"))?;
        if is(there).map_err(|e| of(there, e))?.starts_with(&ours) {
            return Err(format!("{} is in this engine's own folder {}, which it must not touch", theirs.display(), ours.display()));
        }
    }
    std::fs::create_dir_all(&theirs).map_err(|e| of(&theirs, e))?;
    if let (Ok(ours), Ok(theirs)) = (is(ours), is(&theirs))
        && ours.starts_with(&theirs)
    {
        return Err(format!("this engine's own folder {} is in {}, which it must not touch", ours.display(), theirs.display()));
    }
    Ok(theirs)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The first time: the player's saves as they are now (and with `settings` their settings), copied. `ours` is only read. What was copied before stays as the other
/// engine has it since; the saves come last, so that a copy that was stopped is made again.
fn copy_saves(ours: &Path, theirs: &Path, settings: bool) -> Result<bool, String> {
    let (ours, theirs) = (ours.join(TITLE), theirs.join(TITLE));
    if theirs.join("saves").exists() || !ours.join("saves").is_dir() {
        return Ok(false);
    }
    std::fs::create_dir_all(&theirs).map_err(|e| of(&theirs, e))?;
    if settings && ours.join("settings.ini").is_file() && !theirs.join("settings.ini").exists() {
        std::fs::copy(ours.join("settings.ini"), theirs.join("settings.ini")).map_err(|e| of(&theirs, e))?;
    }
    for name in ["storage", "saves"] {
        let (from, to, part) = (ours.join(name), theirs.join(name), theirs.join(format!("{name}.copying")));
        if !from.is_dir() || to.exists() {
            continue;
        }
        let _ = std::fs::remove_dir_all(&part);
        copy_tree(&from, &part).and_then(|()| std::fs::rename(&part, &to)).map_err(|e| of(&to, e))?;
    }
    Ok(true)
}

fn run(exe: &Path, asked: &Asked) -> Result<i32, String> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let bin = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_owned())).ok_or("this program does not know where it is")?;
    let program = set(FOLDER).unwrap_or_else(|| bin.join("native")).join(PROGRAM);
    if !program.is_file() {
        return Err(format!("{} is not there", program.display()));
    }
    let exe = &match set(GAME_DIR) {
        Some(folder) => folder.join(exe.file_name().ok_or("the game's program has no name")?),
        None => exe.to_owned(),
    };
    if !exe.is_file() {
        return Err(format!("{} is not there", exe.display()));
    }
    let config = Config::load().map_err(|e| format!("{e:#}"))?;
    let cache = own_folder(set(CACHE), &config.cache_dir)?;
    let data = own_folder(set(DATA), &config.data_dir)?;
    let apart = !std::env::var(PAGES).is_ok_and(|v| v.trim() == "0");
    if copy_saves(&config.data_dir, &data, !apart)? {
        tracing::info!("LNX-native: a copy of the saves is in {}; it does not open those in {}", data.display(), config.data_dir.display());
    }
    let mut other = Command::new(&program);
    other
        .arg("play")
        .arg(exe)
        .env(CACHE, &cache)
        .env(DATA, &data)
        // (Its library for screenshots and the like: else a folder in %LOCALAPPDATA%.)
        .env("LNX_NATIVE_HOME", &data)
        .env("LNX_NATIVE_BESIDE", &bin)
        .env("LNX_USUAL_PROGRAM_DIR", &bin)
        // (Its lines on how far it is; [`progress`].)
        .env("LNX_NATIVE_PROGRESS", "1")
        .envs(told(|name| std::env::var(name).ok(), apart));
    if apart {
        let menu = std::fs::read_to_string(data.join(TITLE).join("menu_style.ini")).unwrap_or_default();
        other.env(CONSOLE, console(&menu, asked.series_s));
    } else {
        other.envs(as_asked(asked));
    }
    if !std::env::var(MODS).is_ok_and(|v| v.trim() == "1") {
        other.env("LNX_USUAL_NO_MODS", "1");
    }
    // (Microsoft's C++ runtime may lie beside this program alone. Last of all places: whatever Windows itself has comes first.)
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(path) = std::env::join_paths(std::env::split_paths(&path).chain([bin.clone()])) {
        other.env("PATH", path);
    }
    tracing::info!("LNX-native: asked for ({SWITCH}=1), starting; its cache: {}, its saves: {}", cache.display(), data.display());
    // Everything it starts ends with this process, however this one ends: the game never goes on by itself.
    let job = job::Job::new();
    let mut child = other.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| of(&program, e))?;
    if !job.as_ref().is_some_and(|job| job.take(&child)) {
        tracing::warn!("LNX-native: it is not tied to this process, and may outlive it");
    }
    let mut why = None;
    if let Some(says) = child.stdout.take() {
        let mut told = None;
        for line in BufReader::new(says).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end();
            if let Some(text) = line.strip_prefix(WHY) {
                why = Some(text.trim().to_owned());
            } else if line.starts_with("@progress ") {
                if let Some(text) = progress(line, &mut told, std::time::Instant::now()) {
                    tracing::info!("LNX-native: {text}");
                }
            } else if !line.is_empty() {
                // (Its own word for itself.)
                match line.strip_prefix("native: ") {
                    Some(text) => tracing::info!("LNX-native: {text}"),
                    None => tracing::info!("{line}"),
                }
            }
        }
    }
    let ended = child.wait().map_err(|e| of(&program, e))?;
    // (A game that begins anew starts the next one before it ends, and that one belongs to nobody any more.)
    while job.as_ref().is_some_and(|job| job.runs(GAME)) {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    outcome(ended.code(), why)
}

/// So long after a line on how far it is comes the next one of the same percent.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// The last line on how far it is.
struct Told {
    what: String,
    part: u64,
    done: f64,
    at: std::time::Instant,
}

/// `@progress <what> <done> <of so many> <seconds left>` in words: at every whole percent, and in between every ten seconds
/// while more gets done. The launcher shows these lines (`native_progress` in launcher/app/blood/play.blood).
fn progress(line: &str, told: &mut Option<Told>, now: std::time::Instant) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let &[_, what, done, all, left] = &words[..] else { return None };
    let (done, all, left) = (done.parse::<f64>().ok()?, all.parse::<f64>().ok()?, left.parse::<f64>().ok()?);
    let part = ((done / all.max(1.0)).clamp(0.0, 1.0) * 100.0) as u64;
    if told.as_ref().is_some_and(|was| was.what == what && was.part == part && (was.done == done || now.duration_since(was.at) < AGAIN)) {
        return None;
    }
    *told = Some(Told { what: what.to_owned(), part, done, at: now });
    let left = if left > 0.0 { format!(", about {} min left", (left / 60.0).ceil()) } else { String::new() };
    Some(format!("preparing {what}: {done:.0} of {all:.0} ({part} %){left}"))
}

/// The console the other engine's own menu file says (its F10 and the launcher write it); as this program was told while it says none.
fn console(menu: &str, series_s: bool) -> &'static str {
    let said = menu.lines().filter_map(|line| line.trim_start_matches('\u{FEFF}').split_once('=')).filter(|(key, value)| key.trim() == "console" && !value.trim().is_empty()).last();
    let small = said.map_or(series_s, |(_, value)| value.trim() == "series-s");
    if small { "series-s" } else { "series-x" }
}

/// What the command line says, in the other engine's words.
fn as_asked(asked: &Asked) -> Vec<(&'static str, String)> {
    let mut told = vec![(CONSOLE, if asked.series_s { "series-s" } else { "series-x" }.to_owned())];
    for (name, mb) in [("LNX_NATIVE_STREAM_BUDGET_MB", asked.stream_budget), ("LNX_NATIVE_CARD_BUDGET_MB", asked.card_budget)] {
        told.extend(mb.map(|mb| (name, mb.to_string())));
    }
    if asked.title_args.iter().any(|a| a == "-skipToIIS") {
        told.push(("LNX_NATIVE_SKIP_INTRO", "on".to_owned()));
    }
    told
}

/// The variables of [`TOLD`] that are set (and of [`TOLD_SETTINGS`], where the settings are not `apart`); none over one the player set for the other
/// engine by its own name.
fn told(of: impl Fn(&str) -> Option<String>, apart: bool) -> Vec<(&'static str, String)> {
    let of = |name: &str| of(name).filter(|v| !v.trim().is_empty());
    // (Not the rays: off is for our engine alone. There they are on until its own F10 turns them off, which a variable would keep it from.)
    TOLD.iter().chain(TOLD_SETTINGS.iter().filter(|_| !apart)).filter(|(_, theirs)| of(theirs).is_none()).filter_map(|&(ours, theirs)| Some((theirs, of(ours)?))).collect()
}

/// 0 and 1 are the ends of a game that was played. Anything else came before it: a driver may end that program where it is only asked something.
fn outcome(code: Option<i32>, why: Option<String>) -> Result<i32, String> {
    match code {
        Some(code @ (0 | 1)) if why.is_none() => Ok(code),
        Some(CANNOT) | Some(0 | 1) => Err(why.unwrap_or_else(|| "it did not say why".into())),
        Some(code) => Err(why.unwrap_or_else(|| format!("its program ended with {code:#x}"))),
        None => Err(why.unwrap_or_else(|| "its program was ended".into())),
    }
}

/// Mandy's job of processes (`apps/lnx/src/warm.rs`): Windows ends them when its last handle is closed, and this process has the only one.
mod job {
    use std::path::Path;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

    pub struct Job(HANDLE);

    impl Job {
        pub fn new() -> Option<Job> {
            // SAFETY: no attributes (a handle not inherited) and no name.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return None;
            }
            let job = Job(handle);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            // SAFETY: the job's handle, and the information of the class given, of its size.
            let set = unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size) };
            (set != 0).then_some(job)
        }

        pub fn take(&self, process: &std::process::Child) -> bool {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: the job's handle and that of a process of ours.
            unsafe { AssignProcessToJobObject(self.0, process.as_raw_handle().cast()) != 0 }
        }

        fn processes(&self) -> Vec<u32> {
            const MOST: usize = 256;
            #[repr(C)]
            struct List {
                head: [u32; 2],
                ids: [usize; MOST],
            }
            let mut list = List { head: [0; 2], ids: [0; MOST] };
            // SAFETY: the class's form (two counts, then the numbers), of the size given. With more there it fills what there is room for.
            unsafe { QueryInformationJobObject(self.0, JobObjectBasicProcessIdList, (&raw mut list).cast(), size_of::<List>() as u32, std::ptr::null_mut()) };
            list.ids.iter().take((list.head[1] as usize).min(MOST)).map(|&id| id as u32).collect()
        }

        /// Whether one of its processes runs the program with this file name.
        pub fn runs(&self, program: &str) -> bool {
            self.processes().into_iter().any(|id| {
                let mut path = [0u16; 1024];
                let mut length = path.len() as u32;
                // SAFETY: a process by its number, which may be gone by now, and a place for its path of the length said.
                let told = unsafe {
                    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
                    if process.is_null() {
                        return false;
                    }
                    let told = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) != 0;
                    CloseHandle(process);
                    told
                };
                let path = String::from_utf16_lossy(&path[..length as usize]);
                told && Path::new(&path).file_name().is_some_and(|name| name.eq_ignore_ascii_case(program))
            })
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the job's own handle, closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let at = std::env::temp_dir().join(format!("lnx-native-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Temp(at)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_is_off_by_itself() {
        let asked = Asked { series_s: false, stream_budget: None, card_budget: None, title_args: &[] };
        assert!(std::env::var_os(SWITCH).is_some() || play(Path::new("no game here"), &asked).is_none());
    }

    #[test]
    fn only_a_game_that_was_played_counts() {
        assert_eq!((outcome(Some(0), None), outcome(Some(1), None)), (Ok(0), Ok(1)));
        assert_eq!(outcome(Some(CANNOT), Some("no mesh shaders".into())), Err("no mesh shaders".into()));
        assert!(outcome(Some(CANNOT), None).is_err() && outcome(None, None).is_err());
        assert!(outcome(Some(-1_073_741_819), None).is_err_and(|why| why.contains("0xc0000005")), "a driver that ended it");
    }

    #[test]
    fn it_is_told_by_its_own_names_and_the_players_word_for_it_counts() {
        let of = |name: &str| match name {
            "LARP_DLSS_PATH" => Some(r"D:\dlss".to_owned()),
            "LARP_FSR_PATH" => Some(" ".into()),
            "LARP_RESOLUTION" => Some("1920x1080".into()),
            "LNX_NATIVE_RESOLUTION" => Some("1280x720".into()),
            "LARP_UPSCALER" => Some("fsr".into()),
            "LARP_RAY_TRACING" => Some("off".into()),
            _ => None,
        };
        let dlss = ("LNX_NATIVE_DLSS_PATH", r"D:\dlss".to_owned());
        assert_eq!(told(of, true), [dlss.clone()], "a setting of ours stays ours");
        assert_eq!(told(of, false), [dlss, ("LNX_NATIVE_UPSCALER", "fsr".to_owned())]);
        let args = ["-skipToIIS".to_owned()];
        let told = as_asked(&Asked { series_s: true, stream_budget: Some(4000), card_budget: None, title_args: &args });
        let told: Vec<(&str, &str)> = told.iter().map(|(name, value)| (*name, value.as_str())).collect();
        assert_eq!(told, [("LNX_NATIVE_CONSOLE", "series-s"), ("LNX_NATIVE_STREAM_BUDGET_MB", "4000"), ("LNX_NATIVE_SKIP_INTRO", "on")]);
    }

    #[test]
    fn the_console_is_the_one_its_own_menu_file_says() {
        assert_eq!((console("", true), console("", false)), ("series-s", "series-x"));
        assert_eq!(console("see = 20\nconsole = series-x\n", true), "series-x");
        assert_eq!(console("\u{FEFF}console = series-s\r\n", false), "series-s");
    }

    #[test]
    fn how_far_it_is_is_said_now_and_then() {
        let (mut told, at) = (None, std::time::Instant::now());
        let mut progress = |line: &str, after: u64| progress(line, &mut told, at + std::time::Duration::from_secs(after));
        assert_eq!(progress("@progress shaders 100 1000 125", 0).unwrap(), "preparing shaders: 100 of 1000 (10 %), about 3 min left");
        assert!(progress("@progress shaders 105 1000 120", 9).is_none());
        assert_eq!(progress("@progress shaders 105 1000 120", 10).unwrap(), "preparing shaders: 105 of 1000 (10 %), about 2 min left");
        assert!(progress("@progress shaders 105 1000 120", 60).is_none(), "nothing new");
        assert!(progress("@progress shaders 110 1000 120", 11).is_some());
        assert_eq!(progress("@progress pipelines 110 1000 0", 11).unwrap(), "preparing pipelines: 110 of 1000 (11 %)");
        assert!(progress("@progress nonsense", 90).is_none());
    }

    #[test]
    fn its_folders_are_never_ours() {
        let at = Temp::new("folders");
        let ours = at.0.join("data");
        std::fs::create_dir_all(&ours).unwrap();
        assert_eq!(own_folder(None, &ours).unwrap(), at.0.join("data-native"));
        for wrong in [ours.clone(), ours.join("deep").join("in"), at.0.clone(), ours.join("..").join("DATA")] {
            assert!(own_folder(Some(wrong.clone()), &ours).is_err(), "{}", wrong.display());
        }
        assert_eq!(std::fs::read_dir(&ours).unwrap().count(), 0, "nothing new in ours");
        assert_eq!(beside(Path::new(r"D:\")), Path::new(r"D:\native"));
    }

    #[test]
    fn the_saves_are_copied_once_and_ours_stay_as_they_are() {
        let at = Temp::new("saves");
        let (ours, theirs) = (at.0.join("data"), at.0.join("data-native"));
        let slot = Path::new(TITLE).join("saves").join("player").join("v1");
        std::fs::create_dir_all(ours.join(&slot)).unwrap();
        std::fs::write(ours.join(&slot).join("0"), b"first").unwrap();
        std::fs::write(ours.join(TITLE).join("settings.ini"), b"[picture]").unwrap();
        // (A copy that was stopped half way.)
        std::fs::create_dir_all(theirs.join(TITLE).join("saves.copying").join("half")).unwrap();
        let bare = at.0.join("bare");
        assert_eq!(copy_saves(&ours, &bare, false), Ok(true));
        assert!(bare.join(&slot).join("0").is_file() && !bare.join(TITLE).join("settings.ini").exists(), "the saves alone");
        assert_eq!(copy_saves(&ours, &theirs, true), Ok(true));
        assert_eq!(std::fs::read(theirs.join(&slot).join("0")).unwrap(), b"first");
        assert!(theirs.join(TITLE).join("settings.ini").is_file() && !theirs.join(TITLE).join("saves").join("half").exists());
        std::fs::write(theirs.join(&slot).join("0"), b"played").unwrap();
        assert_eq!(copy_saves(&ours, &theirs, true), Ok(false));
        assert_eq!(std::fs::read(theirs.join(&slot).join("0")).unwrap(), b"played", "its own from then on");
        assert_eq!(std::fs::read(ours.join(&slot).join("0")).unwrap(), b"first");
    }

    #[test]
    fn what_it_starts_ends_with_the_job() {
        let job = job::Job::new().unwrap();
        let mut child = Command::new("cmd").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        assert!(job.take(&child) && job.runs("cmd.exe") && !job.runs(GAME));
        drop(job);
        child.wait().unwrap();
    }
}
