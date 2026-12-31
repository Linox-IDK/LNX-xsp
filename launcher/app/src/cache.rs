//! Where the shader cache is, and moving it. A move copies every file,
//! reads each copy back against its original, takes the new folder into
//! use, and only then removes the old files.

use crate::blood;
use crate::install::Install;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The folder made for it where another is picked, so that it is not spread over other things.
/// A path as the text Blood takes; none while Rust is to do the work.
fn text(path: &Path) -> Option<&str> {
    blood::files_on().then(|| path.to_str()).flatten()
}

const NAME: &str = "GimzzyLarpCache";
/// Written when every shader is built.
pub const READY: &str = "shaders-ready.txt";
/// In a copy that is not finished: all beside it is ours, and no use to anyone.
const UNFINISHED: &str = "copying.txt";
/// Left free beside the copy.
const SPARE: u64 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Nothing is built yet, or not where it can be read.
    New,
    /// The picked folder holds a cache: it is used as it is, the old one stays.
    Reuse,
    Move,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Plan {
    pub kind: Kind,
    pub from: Option<PathBuf>,
    pub to: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// Whether the old folder may be removed after a move.
    pub removable: bool,
    /// Every shader is built in the cache that will be used.
    pub built: bool,
}

pub fn is_cache(dir: &Path) -> bool {
    // Blood's (`blood/cache.blood`), here and below; the Rust without it.
    text(dir).and_then(blood::is_cache).unwrap_or_else(|| is_cache_in_rust(dir))
}

fn is_cache_in_rust(dir: &Path) -> bool {
    !unfinished(dir) && (dir.join(READY).is_file() || dir.join("pipelines").is_dir() || dir.join("shaders").is_dir())
}

fn unfinished(dir: &Path) -> bool {
    dir.join(UNFINISHED).is_file()
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).map_or_else(|e| e.kind() == ErrorKind::NotFound, |mut d| d.next().is_none())
}

/// The path as it is compared: one spelling, as far as it exists.
fn plain(path: &Path) -> String {
    text(path).and_then(blood::plain_path).unwrap_or_else(|| plain_in_rust(path))
}

fn plain_in_rust(path: &Path) -> String {
    let there = path.ancestors().find_map(|a| Some((a, fs::canonicalize(a).ok()?)));
    let whole = there.map_or_else(|| path.to_owned(), |(a, real)| real.join(path.strip_prefix(a).unwrap_or(Path::new(""))));
    let text = whole.display().to_string().to_lowercase().replace('/', "\\");
    text.trim_start_matches(r"\\?\").trim_end_matches('\\').to_owned()
}

/// Whether `inner` is `outer` or in it.
fn within(inner: &Path, outer: &Path) -> bool {
    let (inner, outer) = (plain(inner), plain(outer));
    inner.strip_prefix(&outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// Whether `from` holds nothing but a cache, so that it may go after a move.
fn removable(i: &Install, from: &Path) -> bool {
    let others = [Some(i.root.clone()), Some(i.script.home.clone()), Some(i.data()), i.game_dir()];
    let holds = others.into_iter().flatten().any(|o| within(&o, from));
    let link = fs::symlink_metadata(from).is_ok_and(|m| m.file_type().is_symlink());
    let foreign = ["saves", "storage", "settings.ini", "bin", "lnx.exe", "larp.exe", "MicrosoftGame.config"].iter().any(|n| from.join(n).exists());
    is_cache(from) && !holds && !link && !foreign && !within(from, &i.data())
}

/// What picking `picked` would do; `Err` says why it cannot be used.
pub fn plan(i: &Install, picked: &Path) -> Result<Plan, String> {
    match plan_in_blood(i, picked) {
        Some(answer) => answer,
        None => plan_in_rust(i, picked),
    }
}

fn plan_in_blood(i: &Install, picked: &Path) -> Option<Result<Plan, String>> {
    let (from, game) = (i.cache(), i.game_dir());
    let data = i.data();
    let (root, home, data) = (text(&i.root)?, text(&i.script.home)?, text(&data)?);
    let game = game.as_deref().map_or(Some(""), text)?;
    let from = from.as_deref().map_or(Some(""), text)?;
    let fields = match blood::cache_plan(root, home, data, game, from, text(picked)?)? {
        Ok(f) => f,
        Err(why) => return Some(Err(why)),
    };
    let [kind, old, to, removable, built] = &fields[..] else { return None };
    let kind = match kind.as_str() {
        "0" => Kind::New,
        "1" => Kind::Reuse,
        "2" => Kind::Move,
        _ => return None,
    };
    let old = (!old.is_empty()).then(|| PathBuf::from(old));
    let (files, bytes) = match (&old, kind) {
        (Some(from), Kind::Move) => match list(from) {
            Ok(l) => (l.files.len(), l.bytes()),
            Err(why) => return Some(Err(why)),
        },
        _ => (0, 0),
    };
    Some(Ok(Plan { kind, files, bytes, removable: removable == "1", built: built == "1", from: old, to: to.into() }))
}

fn plan_in_rust(i: &Install, picked: &Path) -> Result<Plan, String> {
    if !picked.is_absolute() || !picked.ancestors().last().is_some_and(Path::is_dir) {
        return Err("pick a folder on a drive that is there".into());
    }
    let own = i.root.join("cache");
    let to = if plain(picked) == plain(&i.root) {
        own
    } else if is_cache(picked) || picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case(NAME)) {
        picked.to_owned()
    } else if plain(picked) == plain(&own) {
        own
    } else {
        picked.join(NAME)
    };
    if within(&to, &i.data()) {
        return Err("that folder is for your saves: pick another".into());
    }
    let from = i.cache();
    if let Some(from) = &from {
        if plain(from) == plain(&to) {
            return Err("the shader cache is there already".into());
        }
        if within(&to, from) || within(from, &to) {
            return Err("that folder and the present one are inside each other: pick another".into());
        }
    }
    if !is_empty(&to) && !is_cache(&to) && !unfinished(&to) {
        return Err(format!("{} holds other files: pick an empty folder", to.display()));
    }
    let old = from.filter(|f| !is_empty(f));
    let kind = if is_cache(&to) {
        Kind::Reuse
    } else if old.is_some() {
        Kind::Move
    } else {
        Kind::New
    };
    let (files, bytes) = match (&old, kind) {
        (Some(from), Kind::Move) => list(from).map(|l| (l.files.len(), l.bytes()))?,
        _ => (0, 0),
    };
    Ok(Plan {
        kind,
        files,
        bytes,
        removable: old.as_deref().is_some_and(|f| removable(i, f)),
        built: if kind == Kind::Move { old.as_deref() } else { Some(&*to) }.is_some_and(|d| d.join(READY).is_file()),
        from: old,
        to,
    })
}

/// The line of cache-dir.txt for `to`.
pub fn line(i: &Install, to: &Path) -> String {
    if plain(to) == plain(&i.root.join("cache")) { "default".into() } else { to.display().to_string() }
}

/// Names the folder in cache-dir.txt.
pub fn choose(i: &Install, to: &Path) -> Result<(), String> {
    match (text(&i.root), text(to), text(&i.script.cache_pick)) {
        (Some(root), Some(to), Some(pick)) => blood::cache_choose(root, to, pick),
        _ => choose_in_rust(i, to),
    }
}

fn choose_in_rust(i: &Install, to: &Path) -> Result<(), String> {
    let file = &i.script.cache_pick;
    let said = |e: std::io::Error| format!("could not write {}: {e}", file.display());
    fs::create_dir_all(to).map_err(|e| format!("could not make {}: {e}", to.display()))?;
    fs::create_dir_all(file.parent().unwrap()).map_err(said)?;
    let part = file.with_extension("new");
    // With a byte order mark: PowerShell reads a file without one as ANSI.
    fs::write(&part, format!("\u{FEFF}{}\r\n", line(i, to))).and_then(|()| fs::rename(&part, file)).map_err(said)
}

struct Entry {
    path: PathBuf,
    size: u64,
    time: Option<SystemTime>,
}

#[derive(Default)]
struct List {
    files: Vec<Entry>,
    /// Outer ones first.
    dirs: Vec<PathBuf>,
}

impl List {
    fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Every file and folder in `root`, by its path from there.
fn list(root: &Path) -> Result<List, String> {
    let Some(of) = text(root) else { return list_in_rust(root) };
    let (files, dirs) = blood::cache_list(of)?;
    let files = files.into_iter().map(|(path, size, time)| Entry { path: path.into(), size, time: Some(UNIX_EPOCH + Duration::from_nanos(time)) });
    Ok(List { files: files.collect(), dirs: dirs.into_iter().map(PathBuf::from).collect() })
}

fn list_in_rust(root: &Path) -> Result<List, String> {
    let mut all = List::default();
    let mut next = vec![PathBuf::new()];
    while let Some(dir) = next.pop() {
        let said = |e: std::io::Error| format!("could not read {}: {e}", root.join(&dir).display());
        for e in fs::read_dir(root.join(&dir)).map_err(said)? {
            let e = e.map_err(said)?;
            let (path, meta) = (dir.join(e.file_name()), e.metadata().map_err(said)?);
            if meta.file_type().is_symlink() {
                return Err(format!("{} is a link to another place: move the cache by hand", e.path().display()));
            } else if meta.is_dir() {
                all.dirs.push(path.clone());
                next.push(path);
            } else {
                all.files.push(Entry { path, size: meta.len(), time: meta.modified().ok() });
            }
        }
    }
    all.dirs.sort();
    Ok(all)
}

/// How far a move is, for the window; and its stop.
#[derive(Default)]
pub struct Progress {
    /// 1 copying and checking, 2 removing the old files.
    pub step: AtomicU8,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

/// Whether two files have the same bytes.
fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Copies all of `list` into `to` and reads each copy back. On any failure
/// or a stop, what was made in `to` is taken away and the original is whole.
/// The folders of a list as Blood takes them.
fn dir_names(list: &List) -> Vec<String> {
    list.dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect()
}

fn copy(from: &Path, to: &Path, list: &List, p: &Progress) -> Result<(), String> {
    let (Some(a), Some(b)) = (text(from), text(to)) else { return copy_in_rust(from, to, list, p) };
    let dirs = dir_names(list);
    let mut made = Vec::new();
    let result = (|| {
        blood::copy_begin(b, &dirs)?;
        for f in &list.files {
            if p.stop.load(Relaxed) {
                return Err("stopped: the cache is where it was".into());
            }
            let under = f.path.to_string_lossy().into_owned();
            if let Err((was_made, why)) = blood::copy_one(a, b, &under) {
                if was_made {
                    made.push(under);
                }
                return Err(why);
            }
            made.push(under);
            p.done.fetch_add(f.size, Relaxed);
        }
        blood::copy_end(b)
    })();
    if result.is_err() {
        blood::copy_undo(b, &made, &dirs);
    }
    result
}

fn copy_in_rust(from: &Path, to: &Path, list: &List, p: &Progress) -> Result<(), String> {
    let mut made = Vec::new();
    let result = (|| {
        fs::create_dir_all(to).and_then(|()| fs::write(to.join(UNFINISHED), "")).map_err(|e| format!("could not write to {}: {e}", to.display()))?;
        for d in &list.dirs {
            fs::create_dir_all(to.join(d)).map_err(|e| format!("could not make {}: {e}", to.join(d).display()))?;
        }
        for f in &list.files {
            if p.stop.load(Relaxed) {
                return Err("stopped: the cache is where it was".into());
            }
            let (a, b) = (from.join(&f.path), to.join(&f.path));
            if b.exists() {
                return Err(format!("{} is there already", b.display()));
            }
            made.push(b.clone());
            let said = |e: std::io::Error| format!("could not copy {}: {e}", f.path.display());
            fs::copy(&a, &b).map_err(said)?;
            // The copy keeps the original's date, which says whether the shaders are built:
            // Windows' copy does that by itself, Linux's does not.
            let written = fs::metadata(&a).and_then(|m| m.modified()).map_err(said)?;
            File::options().write(true).open(&b).and_then(|f| f.set_modified(written).and_then(|()| f.sync_all())).map_err(said)?;
            if !same(&a, &b).map_err(said)? {
                return Err(format!("the copy of {} is not the same as the original", f.path.display()));
            }
            p.done.fetch_add(f.size, Relaxed);
        }
        fs::remove_file(to.join(UNFINISHED)).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(to.join(UNFINISHED));
        for f in &made {
            let _ = fs::remove_file(f);
        }
        for d in list.dirs.iter().rev() {
            let _ = fs::remove_dir(to.join(d));
        }
        let _ = fs::remove_dir(to);
    }
    result
}

/// Removes the listed files, those that are still as they were copied, and
/// the folders this empties. Gives how many files stayed.
fn clear(from: &Path, list: &List) -> usize {
    let Some(of) = text(from) else { return clear_in_rust(from, list) };
    let mut left = 0;
    for f in &list.files {
        let time = f.time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
        if !blood::clear_one(of, &f.path.to_string_lossy(), f.size, time) {
            left += 1;
        }
    }
    blood::clear_dirs(of, &dir_names(list));
    left
}

fn clear_in_rust(from: &Path, list: &List) -> usize {
    let mut left = 0;
    for f in &list.files {
        let path = from.join(&f.path);
        let as_copied = fs::symlink_metadata(&path).is_ok_and(|m| m.len() == f.size && m.modified().ok() == f.time);
        if !as_copied || fs::remove_file(&path).is_err() {
            left += 1;
        }
    }
    for d in list.dirs.iter().rev() {
        let _ = fs::remove_dir(from.join(d));
    }
    let _ = fs::remove_dir(from);
    left
}

/// Takes `plan` into effect; what it says is for the player. `remove`: the
/// old folder goes after a move.
pub fn run(i: &Install, plan: &Plan, remove: bool, free: Option<u64>, p: &Progress) -> Result<String, String> {
    if unfinished(&plan.to) {
        fs::remove_dir_all(&plan.to).map_err(|e| format!("could not clear the unfinished copy in {}: {e}", plan.to.display()))?;
    }
    let (Kind::Move, Some(from)) = (plan.kind, &plan.from) else {
        choose(i, &plan.to)?;
        return Ok(match plan.kind {
            Kind::Reuse => "The cache in that folder is in use now. The old one was left where it is.".into(),
            _ => "The shader cache goes there.".to_owned(),
        });
    };
    let list = list(from)?;
    let bytes = list.bytes();
    if let Some(free) = free
        && free < bytes + SPARE
    {
        return Err(format!("not enough room: the cache is {:.1} GB, and the drive has {:.1} GB free", gb(bytes), gb(free)));
    }
    p.total.store(bytes, Relaxed);
    p.step.store(1, Relaxed);
    copy(from, &plan.to, &list, p)?;
    // The old one is untouched until here, and stays if the new one cannot be named.
    choose(i, &plan.to)?;
    if !remove || !plan.removable {
        return Ok("Copied and checked. The old folder was left where it is.".into());
    }
    p.step.store(2, Relaxed);
    Ok(match clear(from, &list) {
        0 => "Moved: every file was copied and checked, then the old ones were removed.".into(),
        n => format!("Copied and checked. {n} of the old files could not be removed, or had changed: they are still in {}", from.display()),
    })
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package with a cache of three files, and an empty folder beside it.
    fn setup() -> (tempfile::TempDir, Install, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("pkg");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join(r"bin/launch.ps1"), "").unwrap();
        let i = Install::open(&root, &dir.path().join("roaming")).unwrap();
        fs::create_dir_all(root.join(r"cache/shaders/a")).unwrap();
        fs::create_dir_all(root.join(r"cache/pipelines")).unwrap();
        fs::write(root.join(r"cache/shaders/a/one"), vec![7; 3 << 20]).unwrap();
        fs::write(root.join(r"cache/pipelines/two"), "two").unwrap();
        fs::write(root.join("cache").join(READY), "").unwrap();
        choose(&i, &root.join("cache")).unwrap();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        (dir, i, other)
    }

    #[test]
    fn a_move_keeps_every_file_and_then_clears_the_old_folder() {
        let (_dir, i, other) = setup();
        let plan = plan(&i, &other).unwrap();
        assert_eq!((plan.kind, plan.files, plan.removable, plan.built), (Kind::Move, 3, true, true));
        // A day in the past, so that a copy made now cannot carry the same time by chance.
        let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        File::options().write(true).open(i.root.join("cache").join(READY)).unwrap().set_modified(old_time).unwrap();
        let old_time = fs::metadata(i.root.join("cache").join(READY)).unwrap().modified().unwrap();
        let p = Progress::default();
        run(&i, &plan, true, None, &p).unwrap();
        let to = other.join(NAME);
        assert_eq!(i.cache().unwrap(), to);
        assert_eq!(fs::read(to.join(r"shaders/a/one")).unwrap(), vec![7; 3 << 20]);
        assert_eq!(fs::metadata(to.join(READY)).unwrap().modified().unwrap(), old_time, "or the game would build again");
        assert!(!i.root.join("cache").exists());
        assert_eq!(p.done.load(Relaxed), p.total.load(Relaxed));
    }

    #[test]
    fn a_move_may_leave_the_old_folder() {
        let (_dir, i, other) = setup();
        run(&i, &plan(&i, &other).unwrap(), false, None, &Progress::default()).unwrap();
        assert!(i.root.join(r"cache/pipelines/two").exists() && other.join(NAME).join(r"pipelines/two").exists());
    }

    #[test]
    fn a_stop_or_too_little_room_leaves_all_as_it_was() {
        let (_dir, i, other) = setup();
        let plan = plan(&i, &other).unwrap();
        let p = Progress::default();
        p.stop.store(true, Relaxed);
        assert!(run(&i, &plan, true, None, &p).is_err());
        assert!(run(&i, &plan, true, Some(1000), &Progress::default()).unwrap_err().contains("not enough room"));
        assert_eq!(i.cache().unwrap(), i.root.join("cache"));
        assert_eq!(list(&i.root.join("cache")).unwrap().files.len(), 3);
        assert!(!other.join(NAME).exists());
    }

    #[test]
    fn a_failed_copy_leaves_the_original_and_what_was_there() {
        let (_dir, i, other) = setup();
        let from = i.root.join("cache");
        let all = list(&from).unwrap();
        fs::create_dir_all(other.join("pipelines")).unwrap();
        fs::write(other.join(r"pipelines/two"), "not ours").unwrap();
        assert!(copy(&from, &other, &all, &Progress::default()).is_err());
        assert_eq!(fs::read(other.join(r"pipelines/two")).unwrap(), b"not ours");
        assert!(!other.join(READY).exists());
        assert_eq!(list(&from).unwrap().files.len(), 3);
    }

    /// The launcher was closed, or the PC went off, in the middle.
    #[test]
    fn an_unfinished_copy_is_not_taken_for_a_cache() {
        let (_dir, i, other) = setup();
        let to = other.join(NAME);
        fs::create_dir_all(to.join("shaders")).unwrap();
        fs::write(to.join(READY), "").unwrap();
        fs::write(to.join(UNFINISHED), "").unwrap();
        let plan = plan(&i, &other).unwrap();
        assert_eq!(plan.kind, Kind::Move);
        run(&i, &plan, true, None, &Progress::default()).unwrap();
        assert!(is_cache(&to) && to.join(r"pipelines/two").exists());
    }

    #[test]
    fn a_file_that_changed_after_the_copy_is_not_removed() {
        let (_dir, i, _) = setup();
        let from = i.root.join("cache");
        let all = list(&from).unwrap();
        fs::write(from.join(r"pipelines/two"), "newer").unwrap();
        fs::write(from.join("new"), "x").unwrap();
        assert_eq!(clear(&from, &all), 1);
        assert!(from.join(r"pipelines/two").exists() && from.join("new").exists());
    }

    #[test]
    fn differing_copies_are_told() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let mut bytes = vec![1u8; (1 << 20) + 5];
        fs::write(&a, &bytes).unwrap();
        fs::write(&b, &bytes).unwrap();
        assert!(same(&a, &b).unwrap());
        *bytes.last_mut().unwrap() = 2;
        fs::write(&b, &bytes).unwrap();
        assert!(!same(&a, &b).unwrap());
    }

    #[test]
    fn a_folder_with_a_cache_is_used_as_it_is() {
        let (_dir, i, other) = setup();
        fs::create_dir_all(other.join("mine").join("shaders")).unwrap();
        let plan = plan(&i, &other.join("mine")).unwrap();
        assert_eq!((plan.kind, plan.to.clone(), plan.built), (Kind::Reuse, other.join("mine"), false));
        run(&i, &plan, true, None, &Progress::default()).unwrap();
        assert_eq!(i.cache().unwrap(), other.join("mine"));
        assert!(i.root.join("cache").join(READY).exists(), "the old one stays");
    }

    #[test]
    fn back_to_the_package_is_the_default() {
        let (_dir, i, other) = setup();
        run(&i, &plan(&i, &other).unwrap(), true, None, &Progress::default()).unwrap();
        let back = plan(&i, &i.root.clone()).unwrap();
        assert_eq!(back.to, i.root.join("cache"));
        run(&i, &back, true, None, &Progress::default()).unwrap();
        assert!(fs::read_to_string(&i.script.cache_pick).unwrap().contains("default"));
        assert!(!other.join(NAME).exists() && i.cache().unwrap().join(READY).exists());
    }

    #[test]
    fn folders_that_would_mix_with_other_things_are_refused() {
        let (_dir, i, other) = setup();
        assert!(plan(&i, &i.root.join("cache").join("shaders").join("a")).is_err(), "inside itself");
        assert!(plan(&i, &i.root).is_err(), "there already");
        assert!(plan(&i, Path::new("x")).is_err());
        assert!(plan(&i, &i.data()).is_err(), "the saves");
        fs::create_dir(other.join(NAME)).unwrap();
        fs::write(other.join(NAME).join("letter.txt"), "").unwrap();
        assert!(plan(&i, &other).unwrap_err().contains("other files"));
    }

    /// cache-dir.txt can name any folder: one with more than a cache in it is copied, never removed.
    #[test]
    fn a_folder_with_saves_is_never_removed() {
        let (dir, i, other) = setup();
        let odd = dir.path().join("odd");
        fs::create_dir_all(odd.join("shaders")).unwrap();
        fs::create_dir_all(odd.join("saves")).unwrap();
        fs::write(odd.join(r"saves/1"), "mine").unwrap();
        choose(&i, &odd).unwrap();
        let p = plan(&i, &other).unwrap();
        assert!(!p.removable);
        run(&i, &p, true, None, &Progress::default()).unwrap();
        assert!(odd.join(r"saves/1").exists());
        choose(&i, dir.path()).unwrap();
        assert!(!removable(&i, dir.path()), "it holds the package");
    }

    #[test]
    fn the_first_choice_has_nothing_to_move() {
        let (_dir, i, other) = setup();
        fs::remove_file(&i.script.cache_pick).unwrap();
        let p = plan(&i, &other).unwrap();
        assert_eq!((p.kind, p.from.clone()), (Kind::New, None));
        run(&i, &p, true, None, &Progress::default()).unwrap();
        assert_eq!(i.cache().unwrap(), other.join(NAME));
    }

    /// Every file and folder under `root`, with a file's bytes and time.
    fn tree(root: &Path) -> Vec<(String, Vec<u8>, Option<SystemTime>)> {
        let Ok(all) = list_in_rust(root) else { return Vec::new() };
        let dirs = all.dirs.iter().map(|d| (d.display().to_string(), Vec::new(), None));
        let files = all.files.iter().map(|f| (f.path.display().to_string(), fs::read(root.join(&f.path)).unwrap(), f.time));
        let mut all: Vec<_> = dirs.chain(files).collect();
        all.sort();
        all
    }

    #[test]
    #[ignore = "needs LNX_BLOOD_DLL"]
    fn blood_moves_a_cache_as_rust_does() {
        assert!(blood::files_on(), "no DLL");
        let (dir, i, other) = setup();
        let from = i.root.join("cache");
        for name in [r"shaders\a b\é à.bin", r"shaders\Z\deep\deeper\x", r"pipelines\empty", r"notes"] {
            fs::create_dir_all(from.join(name).parent().unwrap()).unwrap();
            fs::write(from.join(name), name.repeat(if name.ends_with("x") { 200_000 } else { usize::from(!name.ends_with("empty")) })).unwrap();
        }
        fs::create_dir_all(from.join(r"shaders\nothing here")).unwrap();
        let before = tree(&from);
        let ours = list(&from).unwrap();
        let theirs = list_in_rust(&from).unwrap();
        assert_eq!(ours.bytes(), theirs.bytes());
        assert_eq!(ours.files.len(), theirs.files.len());

        for picked in [other.clone(), i.root.clone(), from.clone(), i.data(), dir.path().join("x/GimzzyLarpCache"), dir.path().join("OTHER"), dir.path().to_path_buf(), from.join("inside"), "relative".into(), "Q:\\".into(), r"C:\".into()] {
            assert_eq!(plan_in_blood(&i, &picked), Some(plan_in_rust(&i, &picked)), "{}", picked.display());
            assert_eq!(plain(&picked), plain_in_rust(&picked), "{}", picked.display());
        }

        let (a, b) = (dir.path().join("by blood"), dir.path().join("by rust"));
        copy(&from, &a, &ours, &Progress::default()).unwrap();
        copy_in_rust(&from, &b, &theirs, &Progress::default()).unwrap();
        assert_eq!(tree(&a), before);
        assert_eq!(tree(&b), before);

        // A file in the way: what was made is taken back, what was there stays.
        let c = dir.path().join("in the way");
        fs::create_dir_all(c.join("shaders")).unwrap();
        fs::write(c.join(r"shaders\a b"), "mine").unwrap();
        assert!(copy(&from, &c, &ours, &Progress::default()).is_err());
        assert_eq!(fs::read_to_string(c.join(r"shaders\a b")).unwrap(), "mine");
        assert!(!c.join("notes").exists() && !unfinished(&c));
        fs::remove_dir_all(c.join("shaders")).unwrap();
        fs::create_dir_all(c.join("pipelines")).unwrap();
        fs::write(c.join(r"pipelines\two"), "mine too").unwrap();
        assert!(copy(&from, &c, &ours, &Progress::default()).unwrap_err().contains("is there already"));
        assert_eq!(fs::read_to_string(c.join(r"pipelines\two")).unwrap(), "mine too");
        assert_eq!(tree(&from), before, "the original is never touched by a copy");

        // Clearing leaves a file that changed since it was listed.
        fs::write(from.join("notes"), "changed since").unwrap();
        assert_eq!(clear(&from, &ours), 1);
        assert_eq!(tree(&from).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["notes"]);
    }
}
