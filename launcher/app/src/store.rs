//! Writing the files: a copy of what was there first, then the new text put
//! in its place in one step.

use crate::blood;
use crate::docs::Text;
use std::fs;
use std::path::{Path, PathBuf};

/// Copies kept from the launcher's saves.
pub const KEPT: usize = 20;

/// Writes `files` (path, new bytes), after copying the ones there into
/// `backups\<stamp>`. Files whose bytes do not change are left alone. Gives
/// the folder of the copies, if any was made.
pub fn commit(backups: &Path, stamp: &str, files: &[(PathBuf, Vec<u8>)]) -> Result<Option<PathBuf>, String> {
    commit_by_blood(backups, stamp, files).unwrap_or_else(|| commit_in_rust(backups, stamp, files))
}

/// Blood's (`blood/store.blood`); `None` while Rust is to do the work.
pub(crate) fn commit_by_blood(backups: &Path, stamp: &str, files: &[(PathBuf, Vec<u8>)]) -> Option<Result<Option<PathBuf>, String>> {
    let backups = blood::files_on().then(|| backups.to_str()).flatten()?;
    let mut records = String::new();
    for (path, new) in files {
        let path = path.to_str()?;
        let text = Text::decode(new).ok().filter(|t| &t.encode() == new)?;
        if !blood::unmarked(&[path, &text.text]) {
            return None;
        }
        let flag = |on: bool| if on { "1" } else { "0" };
        records += &[path, flag(text.bom), flag(text.crlf), flag(text.bytes), &text.text].join("\u{1f}");
        records.push('\u{1e}');
    }
    Some(blood::commit(backups, stamp, &records).map(|d| d.map(PathBuf::from)))
}

pub(crate) fn commit_in_rust(backups: &Path, stamp: &str, files: &[(PathBuf, Vec<u8>)]) -> Result<Option<PathBuf>, String> {
    let said = |what: &str, path: &Path, e: std::io::Error| format!("{what} {}: {e}", path.display());
    let mut changed = Vec::new();
    for (path, new) in files {
        let old = match fs::read(path) {
            Ok(old) => Some(old),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(said("could not read", path, e)),
        };
        if old.as_ref() != Some(new) {
            changed.push((path, new, old));
        }
    }
    let mut folder = None;
    if changed.iter().any(|(.., old)| old.is_some()) {
        let dir = (0..).map(|n| backups.join(if n == 0 { stamp.to_owned() } else { format!("{stamp}-{n}") })).find(|d| !d.exists()).unwrap();
        fs::create_dir_all(&dir).map_err(|e| said("could not make", &dir, e))?;
        for (path, _, old) in &changed {
            if let (Some(old), Some(name)) = (old, path.file_name()) {
                let copy = dir.join(name);
                fs::write(&copy, old).map_err(|e| said("nothing saved: no copy at", &copy, e))?;
            }
        }
        folder = Some(dir);
    }
    for (path, new, _) in &changed {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| said("could not make", dir, e))?;
        }
        let mut part = path.as_os_str().to_owned();
        part.push(".new");
        let part = PathBuf::from(part);
        fs::write(&part, new).and_then(|()| fs::rename(&part, path)).map_err(|e| said("could not write", path, e))?;
    }
    if folder.is_some() {
        drop_old(backups);
    }
    Ok(folder)
}

/// Whether a folder's name is one of our stamps: `20260101-000000`, or with `-1` after it.
fn is_stamp(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() >= 15 && b[8] == b'-' && b.iter().enumerate().all(|(i, c)| c.is_ascii_digit() || (*c == b'-' && (i == 8 || i == 15)))
}

fn drop_old(backups: &Path) {
    let Ok(dir) = fs::read_dir(backups) else { return };
    let mut ours: Vec<PathBuf> =
        dir.flatten().filter(|e| e.path().is_dir() && e.file_name().to_str().is_some_and(is_stamp)).map(|e| e.path()).collect();
    ours.sort();
    let extra = ours.len().saturating_sub(KEPT);
    for old in &ours[..extra] {
        let _ = fs::remove_dir_all(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn what_was_there_is_copied_first() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.ini"), dir.path().join("b.ini"));
        fs::write(&a, "old").unwrap();
        fs::write(&b, "same").unwrap();
        let backups = dir.path().join("copies");
        let made = commit(&backups, "20260101-000000", &[(a.clone(), b"new".into()), (b.clone(), b"same".into())]).unwrap().unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"new");
        assert_eq!(fs::read(made.join("a.ini")).unwrap(), b"old");
        assert!(!made.join("b.ini").exists());
        // Two saves in one second do not overwrite the first copy.
        let again = commit(&backups, "20260101-000000", &[(a.clone(), b"newer".into())]).unwrap().unwrap();
        assert_ne!(made, again);
        assert_eq!(fs::read(made.join("a.ini")).unwrap(), b"old");
        assert_eq!(commit(&backups, "x", &[(b, b"same".into())]).unwrap(), None);
    }

    #[test]
    fn only_the_launchers_own_old_copies_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("copies");
        fs::create_dir_all(backups.join("mine")).unwrap();
        let a = dir.path().join("a.ini");
        fs::write(&a, "0").unwrap();
        for n in 0..KEPT + 3 {
            commit(&backups, &format!("20260101-0000{n:02}"), &[(a.clone(), format!("v{n}").into_bytes())]).unwrap();
        }
        let names: Vec<_> = fs::read_dir(&backups).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names.len(), KEPT + 1);
        assert!(names.contains(&"mine".to_owned()));
        assert!(!names.contains(&"20260101-000000".to_owned()));
    }
}
