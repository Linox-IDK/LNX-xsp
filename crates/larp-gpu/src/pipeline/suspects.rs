//! After a graphics crash, the compiled pipelines written just before it are
//! made again (`LNX_CRASH_CLEAN=0`: kept).
//!
//! The driver's compiled code for a pipeline is kept on disk (`super::blobs`)
//! and handed back at every start. If the card was lost over a pipeline made
//! a moment earlier, or the driver was already failing when it gave its
//! code, the same file would be used again and could end every run the same
//! way. Which file it was is not known, so the recent ones go:
//!
//! - the first time the host device is found removed, the time is written to
//!   [`NOTE`] in the pipelines' folder ([`device_removed`]);
//! - the next start, before it reads any entry, deletes those written from
//!   [`BEFORE`] before that time to [`AFTER`] after it, and the note
//!   ([`clean`]). They are compiled again when the start wants them.
//!
//! Only entries of ours are deleted: whole files under `blobs*/<2 hex>/` of
//! that folder whose names are an entry's (30 hex digits). Folders that are
//! links are not followed. The lists beside them, the translated shaders,
//! and everything else stay.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Beside `blobs/`: when the device was lost, in ms since 1970.
const NOTE: &str = "device-lost.txt";
/// Entries written up to this long before the loss go. The card can take
/// seconds to give up, and the writer is behind by its queue.
const BEFORE: Duration = Duration::from_secs(180);
/// And those the writer still wrote after it.
const AFTER: Duration = Duration::from_secs(120);

fn on() -> bool {
    crate::switch_on("LNX_CRASH_CLEAN")
}

/// The host device is gone: leaves the note, once a run.
pub(crate) fn device_removed() {
    static SAID: AtomicBool = AtomicBool::new(false);
    let Some(dir) = super::blobs::dir() else { return };
    if SAID.swap(true, Relaxed) || !on() {
        return;
    }
    match leave(dir, SystemTime::now()) {
        Ok(()) => tracing::error!(
            "device removal: the next start makes the pipelines written in the last {} s again (LNX_CRASH_CLEAN=0: not)",
            BEFORE.as_secs()
        ),
        Err(e) => tracing::warn!(error = %e, "device removal: no note for the next start, its pipelines are kept"),
    }
}

fn leave(dir: &Path, at: SystemTime) -> std::io::Result<()> {
    let ms = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    std::fs::write(dir.join(NOTE), format!("{ms}\n"))
}

/// Before the first entry is read: what the last run's note asks for.
pub(super) fn clean(dir: &Path) {
    if !on() || !dir.join(NOTE).is_file() {
        return;
    }
    let (gone, kept, failed) = clean_noted(dir);
    tracing::warn!(
        deleted = gone,
        kept,
        failed,
        "pipeline blobs: the last run lost the graphics device; those written around then are made again (LNX_CRASH_CLEAN=0 keeps them)"
    );
}

/// Entries deleted, kept, and not deleted for an error. The note goes
/// whatever it held.
fn clean_noted(dir: &Path) -> (u64, u64, u64) {
    let note = dir.join(NOTE);
    let lost = std::fs::read_to_string(&note).ok().and_then(|text| text.trim().parse::<u64>().ok());
    let mut counts = (0, 0, 0);
    if let Some(lost) = lost.and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms))) {
        for folder in folders(dir, |name| name == "blobs" || name.starts_with("blobs-")) {
            for shard in folders(&folder, |name| hex(name, 2)) {
                clean_shard(&shard, lost, &mut counts);
            }
        }
    }
    let _ = std::fs::remove_file(note);
    counts
}

fn clean_shard(shard: &Path, lost: SystemTime, (gone, kept, failed): &mut (u64, u64, u64)) {
    for entry in std::fs::read_dir(shard).into_iter().flatten().flatten() {
        let named = entry.file_name().to_str().is_some_and(|name| hex(name, 30));
        // (Of the entry itself: a link is neither followed nor a file.)
        let Some(meta) = entry.metadata().ok().filter(|m| named && m.is_file()) else { continue };
        if !meta.modified().is_ok_and(|at| suspect(at, lost)) {
            *kept += 1;
        } else if std::fs::remove_file(entry.path()).is_ok() {
            *gone += 1;
        } else {
            *failed += 1;
        }
    }
}

/// The folders in `dir` whose name `takes`; not links to folders.
fn folders(dir: &Path, takes: impl Fn(&str) -> bool) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name().to_str().is_some_and(&takes))
        .map(|e| e.path())
        .collect()
}

fn hex(name: &str, digits: usize) -> bool {
    name.len() == digits && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Written at `at`, around a device lost at `lost`.
fn suspect(at: SystemTime, lost: SystemTime) -> bool {
    match lost.duration_since(at) {
        Ok(before) => before <= BEFORE,
        Err(after) => after.duration() <= AFTER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "0123456789abcdef0123456789abcd";

    fn file(path: &Path, at: SystemTime) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn only_entries_written_around_the_loss_go() {
        let dir = std::env::temp_dir().join(format!("lnx-suspects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lost = SystemTime::now() - Duration::from_secs(3600);
        let near = lost - Duration::from_secs(30);
        let gone = [dir.join("blobs/ab").join(ENTRY), dir.join("blobs-pix/cd").join(ENTRY)];
        let stay = [
            dir.join("blobs/00").join(ENTRY),                 // long before (set below)
            dir.join("blobs/01").join(ENTRY),                 // a later run's
            dir.join("blobs/ab/notes.txt"),                   // not an entry's name
            dir.join("blobs/other").join(ENTRY),              // not an entry's folder
            dir.join("created-pipelines.bin"),
            dir.join("saves/ab").join(ENTRY),
        ];
        for path in gone.iter().chain(&stay) {
            file(path, near);
        }
        file(&stay[0], lost - BEFORE - Duration::from_secs(5));
        file(&stay[1], lost + AFTER + Duration::from_secs(5));
        file(&gone[1], lost + Duration::from_secs(10));

        assert_eq!(clean_noted(&dir), (0, 0, 0), "no note: nothing is looked at");
        leave(&dir, lost).unwrap();
        assert_eq!(clean_noted(&dir), (2, 2, 0));
        assert!(gone.iter().all(|p| !p.exists()));
        assert!(stay.iter().all(|p| p.exists()));
        assert!(!dir.join(NOTE).exists(), "once");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_note_that_does_not_read_deletes_nothing() {
        let dir = std::env::temp_dir().join(format!("lnx-suspects-bad-{}", std::process::id()));
        let entry = dir.join("blobs/ab").join(ENTRY);
        file(&entry, SystemTime::now());
        std::fs::write(dir.join(NOTE), "yesterday").unwrap();
        assert_eq!(clean_noted(&dir), (0, 0, 0));
        assert!(entry.exists() && !dir.join(NOTE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
