//! One progress for both engines (docs/native-engine.md, "Your saves"). `LNX_SHARED_SAVES=0`: each engine keeps saves of its own, as before.
//!
//! Each engine still reads and writes a folder of its own, `<data>` and `<data>-native`. Before the game starts the two are made alike: where only
//! one side was played since they last were, the other gets a copy of it. Where both were, or where nobody knows yet, the player is asked (by the
//! launcher, which runs `lnx saves` before a start); until there is an answer both stay as they are. Nothing is ever merged.
//!
//! Before anything changes, both sides are copied to `save-backups` beside the data folder, and the copies are compared with what they are of. The
//! side that changes is changed by renames within its own folder, in an order from which [`put_right`] can always go back: whenever this program is
//! ended, the saves are the ones from before or the new ones, whole.
//!
//! Without a second engine's folder nothing here does anything.

use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::native::TITLE;

const SWITCH: &str = "LNX_SHARED_SAVES";
/// What goes across. (Settings do not: each engine has its own.)
const PARTS: [&str; 2] = ["saves", "storage"];
/// In a title's folder, while its saves change: `new` is being made, `old` is what was there and goes back unless the change is done.
const WORK: &str = "saves-sync";
/// Beside the data folder: what the saves of both sides were when they were last alike.
const STATE: &str = "saves-shared.txt";
/// Beside the data folder, held open while a game runs.
const IN_USE: &str = "saves-in-use";
const BACKUPS: &str = "save-backups";
const BEFORE: &str = "-before-sync-";
/// In a backup made where the player chose: it holds progress that is nowhere else, and is never taken away.
const CHOSEN: &str = "chosen";
/// So many of the other backups stay, of both sides together.
const KEPT: usize = 20;
/// How long another program (an antivirus) may hold a file.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Side {
    Legacy,
    Native,
}

impl Side {
    fn name(self) -> &'static str {
        ["legacy", "native"][self as usize]
    }

    /// The engine's name as players know it.
    fn engine(self) -> &'static str {
        ["LNX-legacy", "LNX-native"][self as usize]
    }

    fn other(self) -> Side {
        [Side::Native, Side::Legacy][self as usize]
    }
}

type Hash = String;

#[derive(Debug, PartialEq, Eq)]
enum Do {
    Nothing,
    /// They are alike: that is written down.
    Remember(Hash),
    /// This side's saves go to the other.
    Take(Side),
    Ask,
}

/// What each side's saves are now (none: it has none), and what both were when they were last alike.
fn decide(legacy: Option<&Hash>, native: Option<&Hash>, last: Option<&Hash>) -> Do {
    match (legacy, native) {
        // (The first copy for LNX-native is made as it first starts, by `native.rs`.)
        (_, None) => Do::Nothing,
        (None, Some(_)) => Do::Take(Side::Native),
        (Some(l), Some(n)) if l == n => Do::Remember(l.clone()),
        (Some(l), Some(_)) if last == Some(l) => Do::Take(Side::Native),
        (Some(_), Some(n)) if last == Some(n) => Do::Take(Side::Legacy),
        _ => Do::Ask,
    }
}

/// What became of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// There is nothing to share.
    None,
    Same,
    /// The other side has this one's saves now.
    Taken(Side),
    /// Both were played: when each last saved, in seconds since 1970 (0: not known).
    Ask([u64; 2]),
}

/// Why it was not done.
#[derive(Debug)]
pub enum Failed {
    /// Every save is where it was.
    AsBefore(String),
    /// A side's saves lie in this folder and could not be put back: no game may start, it would begin anew.
    Aside(String),
}

/// The two folders of the title's.
pub struct Sides {
    of: [PathBuf; 2],
    home: PathBuf,
}

impl Sides {
    /// From both engines' data folders.
    pub fn new(data: &Path, native: &Path) -> Sides {
        Sides { of: [data.join(TITLE), native.join(TITLE)], home: data.parent().unwrap_or(data).to_owned() }
    }

    fn at(&self, side: Side) -> &Path {
        &self.of[side as usize]
    }

    /// Makes them alike, with the saves of `chosen` if the player did choose.
    pub fn share(&self, chosen: Option<Side>) -> std::result::Result<Outcome, Failed> {
        self.put_right()?;
        self.shared(chosen).map_err(|e| Failed::AsBefore(e.to_string()))?.done(self)
    }

    /// A change of before that was ended in the middle of it is undone.
    fn put_right(&self) -> std::result::Result<(), Failed> {
        for title in &self.of {
            put_right(title).map_err(|e| Failed::Aside(format!("the saves of {} are in {} and could not be put back: {e}", title.display(), title.join(WORK).join("old").display())))?;
        }
        Ok(())
    }

    fn shared(&self, chosen: Option<Side>) -> Result<Step> {
        let [legacy, native] = [hash_of(self.at(Side::Legacy))?, hash_of(self.at(Side::Native))?];
        let last = std::fs::read_to_string(self.home.join(STATE)).ok().and_then(|text| Some(text.lines().find_map(|line| line.strip_prefix("saves="))?.trim().to_owned()));
        let from = match (decide(legacy.as_ref(), native.as_ref(), last.as_ref()), chosen) {
            (Do::Nothing, _) => return Ok(Step::Done(Outcome::None)),
            (Do::Remember(hash), _) => {
                if last.as_ref() != Some(&hash) {
                    self.remember(&hash)?;
                }
                return Ok(Step::Done(Outcome::Same));
            }
            (Do::Ask, None) => return Ok(Step::Done(Outcome::Ask([Side::Legacy, Side::Native].map(|side| last_saved(self.at(side)))))),
            // (The answer to a question that is none any more: a side without saves is never taken.)
            (Do::Ask, Some(side)) => side,
            (Do::Take(side), _) => side,
        };
        for side in [Side::Legacy, Side::Native] {
            if let Some(program) = plays(self.at(side)) {
                return Err(Error::other(format!("{program} is running")));
            }
        }
        self.keep(chosen.is_some())?;
        let hash = [legacy, native][from as usize].clone().ok_or_else(|| Error::other("that side has no saves"))?;
        Ok(Step::Swap(from, hash))
    }

    fn remember(&self, hash: &str) -> Result<()> {
        let (to, part) = (self.home.join(STATE), self.home.join(format!("{STATE}.new")));
        std::fs::write(&part, format!("# What the saves of LNX-legacy and LNX-native were when they were last alike.\nsaves={hash}\n"))?;
        std::fs::File::options().write(true).open(&part)?.sync_all()?;
        once_free(|| std::fs::rename(&part, &to))
    }

    /// Both sides as they are, to `save-backups`, compared with what is there.
    fn keep(&self, chosen: bool) -> Result<()> {
        let all = self.home.join(BACKUPS);
        std::fs::create_dir_all(&all)?;
        let stamp = loop {
            let stamp = now();
            if [Side::Legacy, Side::Native].iter().all(|side| !all.join(format!("{}{BEFORE}{stamp}", side.name())).exists()) {
                break stamp;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        for side in [Side::Legacy, Side::Native] {
            let from = self.at(side);
            let parts: Vec<&str> = PARTS.into_iter().filter(|part| from.join(part).is_dir()).collect();
            if parts.is_empty() {
                continue;
            }
            let to = all.join(format!("{}{BEFORE}{stamp}", side.name()));
            let made = to.with_extension("new");
            let _ = std::fs::remove_dir_all(&made);
            let copied = parts.iter().try_for_each(|part| copied(&from.join(part), &made.join(part), true)).and_then(|()| {
                if chosen {
                    std::fs::write(made.join(CHOSEN), "Kept for good: the player chose between the two.\n")?;
                }
                once_free(|| std::fs::rename(&made, &to))
            });
            if let Err(e) = copied {
                let _ = std::fs::remove_dir_all(&made);
                return Err(Error::other(format!("no backup could be made, so nothing was changed: {e}")));
            }
        }
        self.forget_old(&all);
        Ok(())
    }

    /// The oldest backups go, but for those of a choice.
    fn forget_old(&self, all: &Path) {
        let names = std::fs::read_dir(all).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
        let mut old: Vec<(String, String)> = names.filter_map(|name| Some((stamp_of(&name)?.to_owned(), name))).filter(|(_, name)| !all.join(name).join(CHOSEN).exists()).collect();
        old.sort_unstable();
        for (_, name) in old.iter().take(old.len().saturating_sub(KEPT)) {
            let going = all.join(format!("{name}.going"));
            if std::fs::rename(all.join(name), &going).is_ok() {
                let _ = std::fs::remove_dir_all(going);
            }
        }
    }
}

enum Step {
    Done(Outcome),
    /// Backups are made: the other side gets this one's saves, which are these.
    Swap(Side, Hash),
}

impl Step {
    fn done(self, sides: &Sides) -> std::result::Result<Outcome, Failed> {
        let (from, hash) = match self {
            Step::Done(outcome) => return Ok(outcome),
            Step::Swap(from, hash) => (from, hash),
        };
        let to = sides.at(from.other());
        if let Err(e) = swap(sides.at(from), to, &mut || Ok(())) {
            sides.put_right()?;
            return Err(Failed::AsBefore(e.to_string()));
        }
        // (Without that line the next start finds them alike, and writes it then.)
        let _ = sides.remember(&hash);
        Ok(Outcome::Taken(from))
    }
}

/// `<side>-before-sync-<date>-<time>`: the date and time.
fn stamp_of(name: &str) -> Option<&str> {
    let (side, stamp) = name.split_once(BEFORE)?;
    let is = stamp.len() == 15 && stamp.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() });
    (matches!(side, "legacy" | "native") && is).then_some(stamp)
}

/// `to` gets the saves of `from`. `step` is asked before each change on the disk; whatever ends this in between, [`put_right`] goes back.
fn swap(from: &Path, to: &Path, step: &mut dyn FnMut() -> Result<()>) -> Result<()> {
    let work = to.join(WORK);
    let (new, old) = (work.join("new"), work.join("old"));
    std::fs::create_dir_all(&new)?;
    let parts: Vec<&str> = PARTS.into_iter().filter(|part| from.join(part).is_dir()).collect();
    for part in &parts {
        step()?;
        copied(&from.join(part), &new.join(part), false)?;
    }
    // From the moment `old` is there, it is what goes back. It says beforehand which parts there are none of.
    let begun = work.join("begun");
    std::fs::create_dir_all(&begun)?;
    for part in parts.iter().filter(|part| !to.join(part).exists()) {
        std::fs::write(begun.join(format!("no-{part}")), "")?;
    }
    step()?;
    once_free(|| std::fs::rename(&begun, &old))?;
    for part in &parts {
        if to.join(part).exists() {
            step()?;
            once_free(|| std::fs::rename(to.join(part), old.join(part)))?;
        }
        step()?;
        once_free(|| std::fs::rename(new.join(part), to.join(part)))?;
    }
    // From here on the new ones stay.
    step()?;
    once_free(|| std::fs::rename(&old, work.join("done")))?;
    step()?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

/// If a [`swap`] of this title's folder was ended before it was done, its saves are those of before again. Can itself be ended anywhere.
fn put_right(title: &Path) -> Result<()> {
    let work = title.join(WORK);
    if !work.exists() {
        return Ok(());
    }
    let old = work.join("old");
    if old.exists() {
        // (What has come in the place of the old is a copy; kept all the same, for somebody may have put it there since.)
        let aside = |part: &str| {
            let to = title.join(format!("{WORK}-undone-{}", now()));
            std::fs::create_dir_all(&to)?;
            once_free(|| std::fs::rename(title.join(part), to.join(part)))
        };
        for part in PARTS {
            if old.join(part).exists() {
                if title.join(part).exists() {
                    aside(part)?;
                }
                once_free(|| std::fs::rename(old.join(part), title.join(part)))?;
            } else if old.join(format!("no-{part}")).exists() && title.join(part).exists() {
                aside(part)?;
            }
        }
        once_free(|| std::fs::rename(&old, work.join(format!("undone-{}", now()))))?;
        tracing::warn!("saves: a change that was stopped half way in {} was undone: the saves are as they were before it", title.display());
    }
    // (Nothing but copies is left in it.)
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

/// A version of a slot that the other engine has put aside while it wrote the next: its own business.
fn put_aside(name: &str) -> bool {
    name.rsplit_once(".old-").is_some_and(|(version, mark)| version.starts_with('v') && mark.len() == 16)
}

/// Every file under `dir` by its path from there; with `all` also what [`put_aside`] knows.
fn files_in(dir: &Path, all: bool) -> Result<Vec<PathBuf>> {
    let (mut found, mut left) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(at) = left.pop() {
        for entry in std::fs::read_dir(dir.join(&at))? {
            let entry = entry?;
            let path = at.join(entry.file_name());
            if !entry.file_type()?.is_dir() {
                found.push(path);
            } else if all || !put_aside(&entry.file_name().to_string_lossy()) {
                left.push(path);
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// Names and contents of the files, as one number. None: there are none.
fn hash_in(dir: &Path, all: bool) -> Result<Option<Hash>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let files = files_in(dir, all)?;
    let mut hash = blake3::Hasher::new();
    for file in &files {
        let name = file.to_string_lossy();
        let bytes = once_free(|| std::fs::read(dir.join(file)))?;
        hash.update(&(name.len() as u64).to_le_bytes()).update(name.as_bytes()).update(&(bytes.len() as u64).to_le_bytes()).update(&bytes);
    }
    Ok((!files.is_empty()).then(|| hash.finalize().to_hex().to_string()))
}

/// What a side's progress is: its saves. (What else goes across, `storage`, has a file of its own for each kind of card, and is no progress.)
fn hash_of(title: &Path) -> Result<Option<Hash>> {
    hash_in(&title.join(PARTS[0]), false)
}

fn last_saved(title: &Path) -> u64 {
    let dir = title.join(PARTS[0]);
    let when = |file: PathBuf| std::fs::metadata(dir.join(file)).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok();
    files_in(&dir, false).unwrap_or_default().into_iter().filter_map(when).max().map_or(0, |t| t.as_secs())
}

/// Copies a folder, to the disk, and compares.
fn copied(from: &Path, to: &Path, all: bool) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for file in files_in(from, all)? {
        let (from, to) = (from.join(&file), to.join(&file));
        std::fs::create_dir_all(to.parent().unwrap_or(&to))?;
        once_free(|| std::fs::copy(&from, &to))?;
        // (One that is read only cannot be opened to be flushed.)
        if let Ok(file) = std::fs::File::options().write(true).open(&to) {
            file.sync_all()?;
        }
    }
    if hash_in(from, all)? == hash_in(to, true)? { Ok(()) } else { Err(Error::other(format!("the copy of {} is not like it", from.display()))) }
}

/// Does it again for as long as [`PATIENCE`] while another program holds a file.
fn once_free<T>(mut what: impl FnMut() -> Result<T>) -> Result<T> {
    let began = Instant::now();
    loop {
        match what() {
            // Access denied, a sharing violation, a lock violation.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && began.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(50)),
            done => return done,
        }
    }
}

/// Opened for nobody else beside.
fn alone(file: &Path, make: bool) -> Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::File::options().write(true).create(make).truncate(false).share_mode(0).open(file)
}

/// A sharing violation.
fn is_held(e: &Error) -> bool {
    e.raw_os_error() == Some(32)
}

/// Who plays with this title's folder. (LNX-native holds the file `playing` in it.)
fn plays(title: &Path) -> Option<&'static str> {
    alone(&title.join("playing"), false).is_err_and(|e| is_held(&e)).then_some("the game")
}

/// The PC's date and time, as in the other names in `save-backups`.
fn now() -> String {
    // SAFETY: plain data the call fills.
    let now = unsafe {
        let mut now = std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        now
    };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond)
}

/// A game is about to start, with the second engine if `native`. The error: it must not, for its saves are not where they belong.
pub fn before_a_start(native: bool) -> std::result::Result<(), String> {
    let Ok(config) = larp_core::Config::load() else { return Ok(()) };
    let theirs = crate::native::data_folder(&config.data_dir);
    // (One in the other is no second folder; `native.rs` refuses it too.)
    if theirs.starts_with(&config.data_dir) || config.data_dir.starts_with(&theirs) {
        return Ok(());
    }
    let sides = Sides::new(&config.data_dir, &theirs);
    let result = start(&sides, native, is_on());
    match result {
        Ok(None) => {}
        Ok(Some(said)) => tracing::info!("saves: {said}"),
        Err(Failed::AsBefore(why)) => tracing::warn!("saves: LNX-legacy and LNX-native do not share them this time, and each has its own as before: {why}"),
        Err(Failed::Aside(why)) => return Err(why),
    }
    Ok(())
}

/// (A safe start does not know the player's switches, so it leaves both as they are. The launcher has shared them before it.)
fn is_on() -> bool {
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|v| v.trim().eq_ignore_ascii_case(value));
    !is(SWITCH, "0") && !is("LARP_DEFAULTS", "off")
}

fn start(sides: &Sides, native: bool, on: bool) -> std::result::Result<Option<String>, Failed> {
    sides.put_right()?;
    if !on || !sides.at(Side::Legacy).is_dir() && !sides.at(Side::Native).is_dir() {
        return Ok(None);
    }
    let there = |side: Side| hash_of(sides.at(side)).map_err(|e| Failed::AsBefore(e.to_string()));
    if there(Side::Native)?.is_none() {
        // (`native.rs` makes the first copy itself, right after this; nothing to share for who plays with one engine alone.)
        if native && !sides.at(Side::Native).join(PARTS[0]).exists() && let Some(hash) = there(Side::Legacy)? {
            let _ = sides.remember(&hash);
        }
        return Ok(None);
    }
    match alone(&sides.home.join(IN_USE), true) {
        // Held until this process ends.
        Ok(file) => std::mem::forget(file),
        Err(e) if is_held(&e) => return Err(Failed::AsBefore("a game is running with them".into())),
        Err(_) => {}
    }
    Ok(match sides.share(None)? {
        Outcome::None => None,
        Outcome::Same => Some(format!("LNX-legacy and LNX-native have the same ({SWITCH}=0: each its own)")),
        Outcome::Taken(from) => Some(format!("{} was played last, and {} goes on from there. Both sides' saves of before are in {} ({SWITCH}=0: each its own)", from.engine(), from.other().engine(), sides.home.join(BACKUPS).display())),
        Outcome::Ask(_) => Some("LNX-legacy and LNX-native were both played since they last had the same saves, so each keeps its own: start the game with the launcher to choose".into()),
    })
}

/// `lnx saves`, for the launcher: shares them if it is clear how, or as the player chose, and says in one line what came of it.
pub fn command(data: &Path, native: &Path, chosen: Option<Side>) -> i32 {
    let sides = Sides::new(data, native);
    // (Not while a game started by us runs. The launcher starts one only after this.)
    let held = alone(&sides.home.join(IN_USE), sides.at(Side::Native).is_dir());
    let running = held.as_ref().is_err_and(is_held);
    let said = if running {
        Err(Failed::AsBefore("the game is running".into()))
    } else {
        sides.share(chosen)
    };
    let (line, code) = match said {
        Ok(Outcome::None) => ("none".to_owned(), 0),
        Ok(Outcome::Same) => ("same".to_owned(), 0),
        Ok(Outcome::Taken(from)) => (format!("taken {}", from.name()), 0),
        Ok(Outcome::Ask([legacy, native])) => (format!("ask {legacy} {native}"), 0),
        Err(Failed::AsBefore(why)) => (format!("failed {why}"), 1),
        Err(Failed::Aside(why)) => (format!("aside {why}"), 2),
    };
    println!("saves: {line}");
    code
}

#[cfg(test)]
#[path = "shared_saves_tests.rs"]
mod tests;
