//! The store: one file a result, named by the BLAKE3 of what made it.
//!
//! `<root>/<first 2 hex>/<other 62 hex>`, the key over the converter's id, a 0, its version and the input. Players'
//! caches are written this way: change it and all of theirs is made again.
//!
//! A file under an entry's name is always whole. It is written under a name of its own, put on disk and only then
//! renamed. What an ended run left half written is never an answer, and never stands in a later run's way.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

use crate::Converter;

/// Identifies one conversion result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheKey(blake3::Hash);

impl CacheKey {
    pub fn new(converter: &dyn Converter, input: &[u8]) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(converter.id().as_bytes());
        h.update(&[0]);
        h.update(&converter.version().to_le_bytes());
        h.update(input);
        CacheKey(h.finalize())
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex().to_string()
    }
}

/// Content-addressed store under the user's cache directory.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// Opens (creating) a cache at `root`. Refuses locations inside the repo.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        larp_core::ensure_outside_repo(&root)?;
        std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
        Ok(Cache { root })
    }

    pub fn path_for(&self, key: &CacheKey) -> PathBuf {
        let hex = key.to_hex();
        self.root.join(&hex[..2]).join(&hex[2..])
    }

    /// The file holding `converter`'s result for `input`, converting first if there is none.
    pub fn get_or_convert(&self, converter: &dyn Converter, input: &[u8]) -> Result<PathBuf> {
        let looking = larp_tracy::zone!("cache: look up");
        let key = CacheKey::new(converter, input);
        let path = self.path_for(&key);
        let found = holds_a_result(&path);
        drop(looking);
        if found {
            tracing::trace!(converter = converter.id(), key = %key.to_hex(), "cache: hit");
            return Ok(path);
        }
        let output = converter
            .convert(input)
            .with_context(|| format!("converter {} v{}", converter.id(), converter.version()))?;
        let _zone = larp_tracy::zone!("cache: write");
        keep(&path, &output)
            .with_context(|| format!("writing {} (is the disk full, or the folder not writable?)", path.display()))?;
        Ok(path)
    }
}

/// An empty file is what a crash can leave of a write: not an answer (larpcity/larp #4355).
fn holds_a_result(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Puts `bytes` at `path`, whole or not at all. Where that fails and a result is there all the same, another maker
/// of the same entry got there first (and something, an antivirus program say, holds its file): theirs serves.
fn keep(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().expect("an entry lies in a folder");
    let written = std::fs::create_dir_all(dir).and_then(|()| {
        let (part, mut file) = new_part(dir)?;
        // On disk before the name is given.
        let done = file.write_all(bytes).and_then(|()| file.sync_data());
        drop(file);
        done.and_then(|()| std::fs::rename(&part, path)).inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
    });
    match written {
        Err(_) if holds_a_result(path) => Ok(()),
        other => other,
    }
}

/// A new file in `dir` to write into. A run that was ended while writing leaves its file behind, and Windows gives
/// its process number out again: a name already taken is passed over.
fn new_part(dir: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut taken = 0;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let part = dir.join(format!(".tmp-{}-{n}", std::process::id()));
        match File::options().write(true).create_new(true).open(&part) {
            Ok(file) => return Ok((part, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && taken < 10_000 => taken += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Puts `!` after its input, counting how often it was asked to.
    #[derive(Default)]
    struct Shout {
        runs: AtomicU32,
        version: u32,
        fails: bool,
    }

    impl Converter for Shout {
        fn id(&self) -> &'static str {
            "test.shout"
        }
        fn version(&self) -> u32 {
            self.version
        }
        fn convert(&self, input: &[u8]) -> Result<Vec<u8>> {
            self.runs.fetch_add(1, Ordering::Relaxed);
            anyhow::ensure!(!self.fails, "cannot shout");
            Ok([input, b"!"].concat())
        }
    }

    fn folder_of(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("larp-pipeline-{}-{name}", std::process::id()))
    }

    /// A folder of one test's own, empty.
    fn folder(name: &str) -> PathBuf {
        let dir = folder_of(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn ask(cache: &Cache, shout: &Shout, input: &[u8]) -> Result<Vec<u8>> {
        Ok(std::fs::read(cache.get_or_convert(shout, input)?)?)
    }

    fn place(cache: &Cache, shout: &Shout, input: &[u8]) -> PathBuf {
        cache.path_for(&CacheKey::new(shout, input))
    }

    #[test]
    fn a_result_is_converted_once_and_then_read() {
        let cache = Cache::open(folder("once")).unwrap();
        let shout = Shout::default();
        assert_eq!(ask(&cache, &shout, b"hey").unwrap(), b"hey!");
        assert_eq!(ask(&cache, &shout, b"hey").unwrap(), b"hey!");
        assert_eq!(shout.runs.load(Ordering::Relaxed), 1);
        let newer = Shout { version: 1, ..Shout::default() };
        ask(&cache, &newer, b"hey").unwrap();
        assert_eq!(newer.runs.load(Ordering::Relaxed), 1, "another version is another entry");
    }

    #[test]
    fn an_empty_file_is_not_an_answer() {
        let cache = Cache::open(folder("empty")).unwrap();
        let shout = Shout::default();
        let at = place(&cache, &shout, b"hey");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, b"").unwrap();
        assert_eq!(ask(&cache, &shout, b"hey").unwrap(), b"hey!");
    }

    #[test]
    fn what_a_killed_run_left_behind_does_not_stop_the_next() {
        let cache = Cache::open(folder("left")).unwrap();
        let shout = Shout::default();
        let dir = place(&cache, &shout, b"hey").parent().unwrap().to_owned();
        std::fs::create_dir_all(&dir).unwrap();
        // Half-written files of an earlier run that had this run's process number.
        for n in 0..1000 {
            std::fs::write(dir.join(format!(".tmp-{}-{n}", std::process::id())), b"half").unwrap();
        }
        assert_eq!(ask(&cache, &shout, b"hey").unwrap(), b"hey!");
    }

    #[test]
    fn a_cache_that_cannot_be_written_says_where_and_what_to_look_at() {
        let cache = Cache::open(folder("unwritable")).unwrap();
        let shout = Shout::default();
        // A file where the entry's folder would go: nothing can be written there.
        let at = place(&cache, &shout, b"hey");
        std::fs::write(at.parent().unwrap(), b"in the way").unwrap();
        let error = format!("{:#}", ask(&cache, &shout, b"hey").unwrap_err());
        assert!(error.contains(&at.display().to_string()) && error.contains("disk full"), "{error}");
    }

    /// The keys and the layout are what every player's cache was written with: changed, all of it is made again.
    #[test]
    fn entries_stay_where_earlier_builds_wrote_them() {
        let cache = Cache::open(folder("layout")).unwrap();
        let hex = blake3::hash(b"test.shout\0\0\0\0\0hey").to_hex().to_string();
        let at = cache.path_for(&CacheKey::new(&Shout::default(), b"hey"));
        assert_eq!(at, folder_of("layout").join(&hex[..2]).join(&hex[2..]));
    }

    /// An antivirus program holding a file does this: another maker's answer is in place and cannot be replaced.
    #[cfg(windows)]
    #[test]
    fn an_answer_that_arrived_meanwhile_and_is_held_is_used() {
        use std::os::windows::fs::OpenOptionsExt;

        struct Beaten {
            at: PathBuf,
            held: std::sync::Mutex<Option<std::fs::File>>,
        }
        impl Converter for Beaten {
            fn id(&self) -> &'static str {
                "test.beaten"
            }
            fn version(&self) -> u32 {
                0
            }
            fn convert(&self, _: &[u8]) -> Result<Vec<u8>> {
                std::fs::create_dir_all(self.at.parent().unwrap())?;
                std::fs::write(&self.at, b"theirs")?;
                // Shared for reading only: nothing can be renamed over it.
                *self.held.lock().unwrap() = Some(std::fs::OpenOptions::new().read(true).share_mode(1).open(&self.at)?);
                Ok(b"ours".to_vec())
            }
        }
        let cache = Cache::open(folder("beaten")).unwrap();
        let mut beaten = Beaten { at: PathBuf::new(), held: Default::default() };
        beaten.at = cache.path_for(&CacheKey::new(&beaten, b"hey"));
        let at = cache.get_or_convert(&beaten, b"hey").unwrap();
        assert_eq!(std::fs::read(at).unwrap(), b"theirs");
    }

    #[test]
    fn a_conversion_that_fails_says_so_and_keeps_nothing() {
        let cache = Cache::open(folder("fails")).unwrap();
        let shout = Shout { fails: true, ..Shout::default() };
        let error = ask(&cache, &shout, b"hey").unwrap_err();
        assert!(format!("{error:#}").contains("cannot shout"), "{error:#}");
        assert!(!place(&cache, &shout, b"hey").exists());
    }
}
