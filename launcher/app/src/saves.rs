//! The copies of the saves the start script makes, and putting one back.

use std::fs;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// What a copy and the title's folder both hold of the game's progress. The
/// settings in a copy are not put back.
const PARTS: [&str; 2] = ["saves", "storage"];
/// How a copy made by a restore is named, before its day and time.
const BEFORE: &str = "before-restore-";
/// How many of those stay.
const KEPT: usize = 3;

/// One copy in `save-backups`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Backup {
    /// The folder's name, which picks it.
    pub name: String,
    /// Made by a restore, not by a start.
    pub before_restore: bool,
    pub files: u64,
    pub bytes: u64,
    /// The newest file in it, seconds since 1970.
    pub changed: Option<u64>,
}

/// The day and time in a copy's name: `20261227-090000`.
fn stamp_of(name: &str) -> Option<&str> {
    crate::blood::backup_stamp(name).unwrap_or_else(|| stamp_of_in_rust(name))
}

pub(crate) fn stamp_of_in_rust(name: &str) -> Option<&str> {
    let stamp = name.strip_prefix(BEFORE).unwrap_or(name);
    let digits = |t: &str, n| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
    stamp.split_once('-').filter(|(day, time)| digits(day, 8) && digits(time, 6)).map(|_| stamp)
}

/// Adds the files under `dir` to the count.
fn count(dir: &Path, of: &mut Backup) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            count(&e.path(), of);
        } else if let Ok(m) = e.metadata() {
            of.files += 1;
            of.bytes += m.len();
            let when = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
            of.changed = of.changed.max(when);
        }
    }
}

/// The copies there are, the newest first.
pub fn list(home: &Path) -> Vec<Backup> {
    // Blood's (`blood/saves.blood`), here and below; the Rust without it.
    let ours = home.to_str().filter(|_| crate::blood::files_on()).and_then(crate::blood::saves_list);
    ours.unwrap_or_else(|| list_in_rust(home))
}

fn list_in_rust(home: &Path) -> Vec<Backup> {
    let dir = home.join("save-backups");
    let mut all: Vec<Backup> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| stamp_of(name).is_some() && dir.join(name).join("saves").is_dir())
        .map(|name| {
            let mut b = Backup { before_restore: name.starts_with(BEFORE), name, files: 0, bytes: 0, changed: None };
            PARTS.iter().for_each(|part| count(&dir.join(&b.name).join(part), &mut b));
            b
        })
        .collect();
    all.sort_by(|a, b| stamp_of(&b.name).cmp(&stamp_of(&a.name)).then_with(|| b.name.cmp(&a.name)));
    all
}

/// Copies the folder `from`, with all in it, to `to`.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

/// Takes out what is in `dir`. The folder itself stays: a player may have
/// made it a junction to another place.
fn empty(dir: &Path) -> io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            fs::remove_dir_all(e.path())?;
        } else {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// Makes each of `parts` in `title` hold what it holds in `from`.
fn put(from: &Path, title: &Path, parts: &[&str]) -> io::Result<()> {
    for part in parts {
        let (from, to) = (from.join(part), title.join(part));
        empty(&to)?;
        if from.is_dir() {
            copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Puts the copy `name` back into `title`, after copying what is there now.
pub fn restore(home: &Path, title: &Path, name: &str, stamp: &str) -> Result<(), String> {
    match (home.to_str().filter(|_| crate::blood::files_on()), title.to_str()) {
        (Some(home), Some(title)) => crate::blood::saves_restore(home, title, name, stamp),
        _ => restore_in_rust(home, title, name, stamp),
    }
}

fn restore_in_rust(home: &Path, title: &Path, name: &str, stamp: &str) -> Result<(), String> {
    if !list_in_rust(home).iter().any(|b| b.name == name) {
        return Err("there is no such copy".into());
    }
    let all = home.join("save-backups");
    let (picked, now) = (all.join(name), all.join(format!("{BEFORE}{stamp}")));
    // Writing over an earlier one would lose what it holds.
    if now.exists() {
        return Err("a copy of this second is there already: try again".into());
    }
    let parts: Vec<&str> = PARTS.into_iter().filter(|part| picked.join(part).is_dir()).collect();
    for part in &parts {
        let from = title.join(part);
        if from.is_dir()
            && let Err(e) = copy(&from, &now.join(part))
        {
            let _ = fs::remove_dir_all(&now);
            return Err(format!("could not copy the saves of now, so nothing was changed: {e}"));
        }
    }
    if let Err(e) = put(&picked, title, &parts) {
        return Err(match put(&now, title, &parts) {
            Ok(()) => format!("could not restore, and your saves are as they were: {e}"),
            Err(_) => format!("could not restore ({e}). Your saves from before are in {}", now.display()),
        });
    }
    for old in list_in_rust(home).into_iter().filter(|b| b.before_restore).skip(KEPT) {
        if old.name != name {
            let _ = fs::remove_dir_all(all.join(old.name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A fresh folder with `home` and `title` in it.
    fn place(test: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("lnx-saves-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (home, title) = (root.join("home"), root.join("title"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&title).unwrap();
        (home, title)
    }

    fn put_file(file: PathBuf, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn got(file: PathBuf) -> Option<String> {
        fs::read_to_string(file).ok()
    }

    /// The names of what a folder holds.
    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(dir).into_iter().flatten().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    fn backup(home: &Path, name: &str, text: &str) {
        put_file(home.join("save-backups").join(name).join("saves").join("slot.bin"), text);
    }

    #[test]
    fn copies_are_listed_newest_first_and_nothing_else_is() {
        let (home, _) = place("list");
        backup(&home, "20261226-120000", "a");
        backup(&home, "20261227-090000", "bbb");
        backup(&home, "before-restore-20261226-180000", "cc");
        // Not a copy: another name, and one without saves.
        backup(&home, "my own copy", "x");
        backup(&home, "20261228-000000.copying", "x");
        fs::create_dir_all(home.join("save-backups").join("20261229-000000")).unwrap();
        let all = list(&home);
        let found: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(found, ["20261227-090000", "before-restore-20261226-180000", "20261226-120000"]);
        assert_eq!((all[0].files, all[0].bytes, all[0].before_restore), (1, 3, false));
        assert!(all[1].before_restore && all[0].changed.is_some());
    }

    #[test]
    fn the_picked_copy_is_put_back_and_the_saves_of_now_are_kept() {
        let (home, title) = place("restore");
        backup(&home, "20261226-120000", "old");
        put_file(home.join("save-backups").join("20261226-120000").join("storage").join("s"), "old store");
        put_file(home.join("save-backups").join("20261226-120000").join("settings.ini"), "old settings");
        put_file(title.join("saves").join("slot.bin"), "now");
        put_file(title.join("saves").join("made-later.bin"), "now");
        put_file(title.join("storage").join("s"), "now store");
        put_file(title.join("settings.ini"), "my settings");
        restore(&home, &title, "20261226-120000", "20261227-100000").unwrap();
        assert_eq!(got(title.join("saves").join("slot.bin")).as_deref(), Some("old"));
        assert_eq!(names(&title.join("saves")), ["slot.bin"]);
        assert_eq!(got(title.join("storage").join("s")).as_deref(), Some("old store"));
        // The settings are not a save.
        assert_eq!(got(title.join("settings.ini")).as_deref(), Some("my settings"));
        let kept = home.join("save-backups").join("before-restore-20261227-100000");
        assert_eq!(got(kept.join("saves").join("slot.bin")).as_deref(), Some("now"));
        assert_eq!(got(kept.join("saves").join("made-later.bin")).as_deref(), Some("now"));
        assert_eq!(got(kept.join("storage").join("s")).as_deref(), Some("now store"));
        // And the copy put back is still there.
        assert_eq!(got(home.join("save-backups").join("20261226-120000").join("saves").join("slot.bin")).as_deref(), Some("old"));
    }

    #[test]
    fn a_copy_without_storage_leaves_the_storage_alone() {
        let (home, title) = place("nostorage");
        backup(&home, "20261226-120000", "old");
        put_file(title.join("storage").join("s"), "now store");
        restore(&home, &title, "20261226-120000", "20261227-100000").unwrap();
        assert_eq!(got(title.join("storage").join("s")).as_deref(), Some("now store"));
        assert_eq!(got(title.join("saves").join("slot.bin")).as_deref(), Some("old"));
    }

    #[test]
    fn a_name_that_is_not_a_listed_copy_is_refused() {
        let (home, title) = place("refused");
        backup(&home, "20261226-120000", "old");
        put_file(title.join("saves").join("slot.bin"), "now");
        for name in ["..", "../title", "20261226-120001", ""] {
            let why = restore(&home, &title, name, "20261227-100000").unwrap_err();
            assert!(why.contains("no such copy"), "{name}: {why}");
        }
        assert_eq!(got(title.join("saves").join("slot.bin")).as_deref(), Some("now"));
    }

    #[test]
    fn only_three_copies_made_by_restores_stay() {
        let (home, title) = place("three");
        backup(&home, "20261226-120000", "old");
        for hour in 10..15 {
            put_file(title.join("saves").join("slot.bin"), "now");
            restore(&home, &title, "20261226-120000", &format!("20261227-{hour}0000")).unwrap();
        }
        assert_eq!(
            names(&home.join("save-backups")),
            ["20261226-120000", "before-restore-20261227-120000", "before-restore-20261227-130000", "before-restore-20261227-140000"]
        );
    }

    #[test]
    fn a_second_restore_in_the_same_second_does_not_write_over_the_first_copy() {
        let (home, title) = place("second");
        backup(&home, "20261226-120000", "old");
        put_file(title.join("saves").join("slot.bin"), "now");
        restore(&home, &title, "20261226-120000", "20261227-100000").unwrap();
        assert!(restore(&home, &title, "20261226-120000", "20261227-100000").is_err());
        let kept = home.join("save-backups").join("before-restore-20261227-100000");
        assert_eq!(got(kept.join("saves").join("slot.bin")).as_deref(), Some("now"));
    }

    #[cfg(unix)]
    #[test]
    fn a_restore_that_fails_leaves_the_saves_as_they_were() {
        let (home, title) = place("fails");
        backup(&home, "20261226-120000", "old");
        // A file of the copy that cannot be read.
        let store = home.join("save-backups").join("20261226-120000").join("storage");
        fs::create_dir_all(&store).unwrap();
        std::os::unix::fs::symlink("nothing-there", store.join("s")).unwrap();
        put_file(title.join("saves").join("slot.bin"), "now");
        put_file(title.join("storage").join("s"), "now store");
        let why = restore(&home, &title, "20261226-120000", "20261227-100000").unwrap_err();
        assert!(why.contains("as they were"), "{why}");
        assert_eq!(got(title.join("saves").join("slot.bin")).as_deref(), Some("now"));
        assert_eq!(got(title.join("storage").join("s")).as_deref(), Some("now store"));
    }

    #[cfg(unix)]
    #[test]
    fn a_saves_folder_that_is_a_link_stays_one() {
        let (home, title) = place("linked");
        backup(&home, "20261226-120000", "old");
        let elsewhere = title.with_file_name("elsewhere");
        put_file(elsewhere.join("slot.bin"), "now");
        std::os::unix::fs::symlink(&elsewhere, title.join("saves")).unwrap();
        restore(&home, &title, "20261226-120000", "20261227-100000").unwrap();
        assert!(fs::symlink_metadata(title.join("saves")).unwrap().is_symlink());
        assert_eq!(got(elsewhere.join("slot.bin")).as_deref(), Some("old"));
    }

    /// Every file and folder under `dir`, with a file's bytes and time.
    fn tree(dir: &Path, under: &str, out: &mut Vec<(String, Vec<u8>, Option<std::time::SystemTime>)>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = format!("{under}/{}", e.file_name().to_string_lossy());
            if e.path().is_dir() {
                out.push((name.clone(), Vec::new(), None));
                tree(&e.path(), &name, out);
            } else {
                out.push((name, fs::read(e.path()).unwrap(), e.metadata().unwrap().modified().ok()));
            }
        }
        out.sort();
    }

    fn all_of(dir: &Path) -> Vec<(String, Vec<u8>, Option<std::time::SystemTime>)> {
        let mut out = Vec::new();
        tree(dir, "", &mut out);
        out
    }

    /// Two made-up homes alike: copies of saves, some empty or oddly named.
    fn homes(at: &Path, seed: u64) -> Vec<std::path::PathBuf> {
        let past = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        ["blood", "rust"]
            .map(|who| {
                let home = at.join(format!("{who} {seed}"));
                let mut n = seed;
                let mut roll = |upto: u64| {
                    n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    (n >> 33) % upto
                };
                let names = ["20260101-000000", "20260301-101010", "before-restore-20260201-000000", "before-restore-20260401-000000",
                    "before-restore-20260501-000000", "before-restore-20260102-000000", "before-restore-20260103-000000", "not a copy", "20260701-000000"];
                let write = |path: std::path::PathBuf, what: String, secs: u64| {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, what).unwrap();
                    fs::File::options().write(true).open(&path).unwrap().set_modified(past + std::time::Duration::from_secs(secs)).unwrap();
                };
                for name in names {
                    if roll(3) == 0 {
                        continue;
                    }
                    let copy = home.join("save-backups").join(name);
                    fs::create_dir_all(&copy).unwrap();
                    for part in ["saves", "storage", "other"] {
                        for f in 0..roll(3) {
                            write(copy.join(part).join(if roll(2) == 0 { format!("é {f}") } else { format!("deep/{f}") }), format!("{name} {part} {f}"), roll(9999));
                        }
                    }
                }
                for part in ["saves", "storage"] {
                    for f in 0..roll(4) {
                        write(home.join("title").join(part).join(format!("now {f}/x")), format!("now {part} {f}"), roll(9999));
                    }
                }
                home
            })
            .into()
    }

    #[test]
    #[ignore = "needs LNX_BLOOD_DLL"]
    fn blood_restores_saves_as_rust_does() {
        assert!(crate::blood::files_on(), "no DLL");
        let dir = tempfile::tempdir().unwrap();
        let mut restored = 0;
        for seed in 0..60 {
            let both = homes(dir.path(), seed);
            let (ours, theirs) = (&both[0], &both[1]);
            assert_eq!(list(ours), list_in_rust(theirs), "seed {seed}");
            let pick = list(ours).get(seed as usize % 3).map_or("20260101-000000".to_owned(), |b| b.name.clone());
            let a = restore(ours, &ours.join("title"), &pick, "20261231-120000");
            let b = restore_in_rust(theirs, &theirs.join("title"), &pick, "20261231-120000");
            assert_eq!(a, b, "seed {seed}");
            restored += usize::from(a.is_ok());
            assert_eq!(all_of(ours), all_of(theirs), "seed {seed}");
        }
        assert!(restored > 20, "{restored}");
    }
}
