//! Reading and writing the launcher's files: Blood's (`blood/store.blood`),
//! the Rust without it or with `LNX_BLOOD_FILES=0`.

use crate::blood;
use std::io;
use std::path::Path;

/// A path as the text Blood takes; none while Rust is to do the work.
fn text(path: &Path) -> Option<&str> {
    blood::files_on().then(|| path.to_str()).flatten()
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    text(path).and_then(blood::read_file).unwrap_or_else(|| std::fs::read(path))
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}

fn put(path: &Path, bytes: &[u8], folders: bool) -> io::Result<()> {
    if let Some(done) = text(path).and_then(|p| blood::write_file(p, bytes, folders)) {
        return done.map_err(io::Error::other);
    }
    if folders && let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)
}

pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), bytes.as_ref(), false)
}

/// The same, the folder it goes in made first.
pub fn write_in(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), bytes.as_ref(), true)
}
