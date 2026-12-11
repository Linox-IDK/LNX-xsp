//! `LARP_FILE_PATCH_DIR` (off unset): pieces of the title's archives
//! served modded. The archives' indexes are encrypted, but their payloads
//! are plain zlib pieces (64 KiB of a file each) that the title asks for
//! one request at a time, and this layer inflates them ([`super::execute`]).
//! So a piece can be replaced after it is inflated, at its exact size,
//! without touching the archive or its index.
//!
//! - The folder holds one file per piece, `<archive>@<hex offset>.bin`:
//!   the archive's file name as the title opens it (`common.rpf`,
//!   `story000_restofworld.rpf`) and the offset of the piece's compressed
//!   bytes in it, as the request gives it (`common.rpf@640000.bin` is the
//!   first 64 KiB of `visualsettings.dat`). The file is the whole inflated
//!   piece as it should be.
//! - A zlib request (not BCPack) from that archive at that offset is
//!   inflated as before, and when what it produced is as long as the patch,
//!   the destination gets the patch instead. A patch of another length is
//!   never served (the title's parse of the piece would run past or short
//!   of it): one warning says so, and the original is served.
//! - One INFO line names each patch when it is first served, and the count
//!   is said again at each 100th serve.
//!
//! - A patch with a `.key` file beside it (`common.rpf@640000.key`: the
//!   first 32 bytes of the piece's compressed bytes in hex, as
//!   `tools/gamefiles/vspatch.py --rpf` writes it) is also served to a zlib
//!   request from title memory whose source starts with them: the title read
//!   the archive's bytes itself and asks for them to be inflated.
//!
//! - A patch with a `.z` file beside it (`common.rpf@640000.z`: the piece
//!   compressed again, padded to the length of the archive's own compressed
//!   bytes there, as `vspatch.py --rpf` writes it) is put over the archive's
//!   bytes as the title reads them (`ReadFile`, `files.rs`): for a file the
//!   title reads and inflates itself (`visualsettings.dat` is one). Only the
//!   part of a read that overlaps it is written; nothing else is touched.
//!
//! `LARP_FILE_PATCH_LOG=<archive>` (`common.rpf`, or `*` for every archive):
//! an INFO line for each request from it, its offset, source and
//! destination sizes and options, the first 20,000: the map of which piece
//! sits where, for writing patches. With it, zlib requests from title memory
//! are said too (their sizes and first bytes), and the title's own reads of
//! that archive (`ReadFile`, its offset and length).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// A patch: its bytes, and how often it was served.
pub(super) struct Patch {
    archive: String,
    offset: u64,
    bytes: Vec<u8>,
    served: AtomicU32,
    refused: AtomicU32,
}

/// The bytes a `.key` file names a piece's compressed bytes by.
const HEAD: usize = 32;

/// The patches: by (archive in lower case, offset), and by the first
/// [`HEAD`] bytes of the compressed piece where a `.key` gives them.
#[derive(Default)]
struct Patches {
    by_place: HashMap<(String, u64), Patch>,
    by_head: HashMap<[u8; HEAD], (String, u64)>,
    /// Compressed patches (`.z`), for the title's own reads.
    raw: Vec<Raw>,
}

/// A compressed patch: bytes to put over the archive's own at `offset`.
struct Raw {
    archive: String,
    offset: u64,
    bytes: Vec<u8>,
    served: AtomicU32,
}

/// `.key` text: [`HEAD`] bytes in hex (whitespace ignored).
fn parse_key(text: &str) -> Option<[u8; HEAD]> {
    let hex: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if hex.len() != HEAD * 2 {
        return None;
    }
    let mut out = [0; HEAD];
    for (i, pair) in hex.chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

fn patches() -> &'static Patches {
    static PATCHES: OnceLock<Patches> = OnceLock::new();
    PATCHES.get_or_init(|| {
        let mut out = Patches::default();
        let Some(dir) = std::env::var_os("LARP_FILE_PATCH_DIR").filter(|v| !v.is_empty()) else {
            return out;
        };
        let dir = std::path::PathBuf::from(dir);
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!(dir = %dir.display(), error = %e, "file patches (LARP_FILE_PATCH_DIR): the folder cannot be read, none served");
                return out;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let Some((archive, offset)) = parse_name(name) else {
                if name.to_ascii_lowercase().ends_with(".bin") {
                    tracing::warn!(file = name, "file patches: not <archive>@<hex offset>.bin, left out");
                }
                continue;
            };
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let key_path = path.with_extension("key");
                    let head = std::fs::read_to_string(&key_path).ok().and_then(|t| {
                        let head = parse_key(&t);
                        if head.is_none() {
                            tracing::warn!(file = %key_path.display(), "file patches: a .key that is not {HEAD} bytes in hex, left out");
                        }
                        head
                    });
                    tracing::info!(
                        archive,
                        offset = format_args!("{offset:#x}"),
                        bytes = bytes.len(),
                        keyed = head.is_some(),
                        "file patches (LARP_FILE_PATCH_DIR): a piece to serve modded"
                    );
                    if let Some(head) = head {
                        out.by_head.insert(head, (archive.clone(), offset));
                    }
                    let z_path = path.with_extension("z");
                    match std::fs::read(&z_path) {
                        Ok(z) if !z.is_empty() => {
                            tracing::info!(
                                archive,
                                offset = format_args!("{offset:#x}"),
                                bytes = z.len(),
                                "file patches (LARP_FILE_PATCH_DIR): its compressed bytes, for the title's own reads"
                            );
                            out.raw.push(Raw { archive: archive.clone(), offset, bytes: z, served: AtomicU32::new(0) });
                        }
                        _ => {}
                    }
                    out.by_place.insert(
                        (archive.clone(), offset),
                        Patch { archive, offset, bytes, served: AtomicU32::new(0), refused: AtomicU32::new(0) },
                    );
                }
                Err(e) => tracing::warn!(file = name, error = %e, "file patches: cannot be read, left out"),
            }
        }
        tracing::info!(
            dir = %dir.display(),
            patches = out.by_place.len(),
            keyed = out.by_head.len(),
            compressed = out.raw.len(),
            "file patches (LARP_FILE_PATCH_DIR): loaded"
        );
        out
    })
}

/// `common.rpf@640000.bin` → (`common.rpf`, 0x640000).
fn parse_name(name: &str) -> Option<(String, u64)> {
    let stem = name.strip_suffix(".bin").or_else(|| name.strip_suffix(".BIN"))?;
    let (archive, offset) = stem.rsplit_once('@')?;
    let offset = offset.trim_start_matches("0x");
    let offset = u64::from_str_radix(offset, 16).ok()?;
    (!archive.is_empty()).then(|| (archive.to_ascii_lowercase(), offset))
}

/// The file name of the title's path (`G:\common.rpf` → `common.rpf`), lower case.
fn archive_of(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase()
}

/// Whether any patch is loaded (one check, then nothing per request when none).
pub(super) fn any() -> bool {
    static ANY: OnceLock<bool> = OnceLock::new();
    *ANY.get_or_init(|| !patches().by_place.is_empty())
}

/// Whether any compressed patch is loaded (for `ReadFile`: one check,
/// then nothing per read when none).
pub(crate) fn raw_any() -> bool {
    static ANY: OnceLock<bool> = OnceLock::new();
    *ANY.get_or_init(|| !patches().raw.is_empty())
}

/// Whether a read of `len` bytes at `offset` overlaps a compressed patch
/// (of any archive: the caller then finds the read's file).
pub(crate) fn raw_overlaps(offset: u64, len: usize) -> bool {
    let end = offset.saturating_add(len as u64);
    patches().raw.iter().any(|r| r.offset < end && offset < r.offset + r.bytes.len() as u64)
}

/// Puts the compressed patches of `path`'s archive over the part of `read`
/// (what the title read at `offset`) that overlaps them. Returns the bytes
/// written.
pub(crate) fn raw_apply(path: &str, offset: u64, read: &mut [u8]) -> usize {
    let archive = archive_of(path);
    let mut wrote = 0;
    for r in patches().raw.iter().filter(|r| r.archive == archive) {
        let n = overlay(r.offset, &r.bytes, offset, read);
        if n == 0 {
            continue;
        }
        wrote += n;
        let k = r.served.fetch_add(1, Relaxed) + 1;
        if k == 1 || k.is_multiple_of(100) {
            tracing::info!(
                archive,
                offset = format_args!("{:#x}", r.offset),
                read_at = format_args!("{offset:#x}"),
                read_len = read.len(),
                bytes = n,
                served = k,
                "file patches: compressed bytes put over the title's read"
            );
        }
    }
    wrote
}

/// Copies the part of `bytes` (that belong at `at` in the file) that
/// overlaps `read` (read at `offset`) into it. Returns the bytes copied.
fn overlay(at: u64, bytes: &[u8], offset: u64, read: &mut [u8]) -> usize {
    let lo = offset.max(at);
    let hi = offset.saturating_add(read.len() as u64).min(at.saturating_add(bytes.len() as u64));
    if lo >= hi {
        return 0;
    }
    let (into, from, n) = ((lo - offset) as usize, (lo - at) as usize, (hi - lo) as usize);
    read[into..into + n].copy_from_slice(&bytes[from..from + n]);
    n
}

/// The patch for a request from `path` at `offset`, if one is loaded.
pub(super) fn find(path: &str, offset: u64) -> Option<&'static Patch> {
    if !any() {
        return None;
    }
    patches().by_place.get(&(archive_of(path), offset))
}

/// The patch for a request from title memory whose compressed `source`
/// starts as a keyed patch's piece does, if one is loaded.
pub(super) fn find_by_source(source: &[u8]) -> Option<&'static Patch> {
    if !any() {
        return None;
    }
    let p = patches();
    let head: &[u8; HEAD] = source.get(..HEAD)?.try_into().ok()?;
    p.by_head.get(head).and_then(|place| p.by_place.get(place))
}

impl Patch {
    /// Writes the patch over `out` (what the request produced) when it has
    /// the same length; says what it did.
    pub(super) fn apply(&self, out: &mut [u8]) -> bool {
        if out.len() != self.bytes.len() {
            if self.refused.fetch_add(1, Relaxed) == 0 {
                tracing::warn!(
                    archive = self.archive,
                    offset = format_args!("{:#x}", self.offset),
                    patch = self.bytes.len(),
                    piece = out.len(),
                    "file patches: the piece and its patch differ in length, the original is served"
                );
            }
            return false;
        }
        out.copy_from_slice(&self.bytes);
        let n = self.served.fetch_add(1, Relaxed) + 1;
        if n == 1 || n.is_multiple_of(100) {
            tracing::info!(
                archive = self.archive,
                offset = format_args!("{:#x}", self.offset),
                bytes = self.bytes.len(),
                served = n,
                "file patches: a piece served modded"
            );
        }
        true
    }
}

/// `LARP_FILE_PATCH_LOG`'s archive (lower case, `*` for all), if set.
fn log_which() -> Option<&'static str> {
    static WHICH: OnceLock<Option<String>> = OnceLock::new();
    WHICH
        .get_or_init(|| std::env::var("LARP_FILE_PATCH_LOG").ok().map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty()))
        .as_deref()
}

/// One more line of `LARP_FILE_PATCH_LOG`, while under its 20,000.
fn log_budget() -> bool {
    static SAID: AtomicU64 = AtomicU64::new(0);
    SAID.fetch_add(1, Relaxed) < 20_000
}

/// Whether `LARP_FILE_PATCH_LOG` names the archive of `path`.
pub(crate) fn log_wants(path: &str) -> bool {
    log_which().is_some_and(|which| which == "*" || which == archive_of(path))
}

/// `LARP_FILE_PATCH_LOG`: says a zlib request from title memory, its sizes
/// and the first bytes of its source (a `.key`'s bytes, where it is a piece).
pub(super) fn log_memory_request(source: &[u8], destination_size: u32, options: u64) {
    if log_which().is_none() || !log_budget() {
        return;
    }
    let head: String = source.iter().take(HEAD).map(|b| format!("{b:02x}")).collect();
    tracing::info!(
        source_size = source.len(),
        destination_size,
        options = format_args!("{options:#x}"),
        head,
        "file patches (LARP_FILE_PATCH_LOG): a request from title memory"
    );
}

/// `LARP_FILE_PATCH_LOG`: says the title's own read of the archive it names.
pub(crate) fn log_read(path: &str, offset: Option<u64>, len: u32) {
    if !log_budget() {
        return;
    }
    tracing::info!(
        archive = archive_of(path),
        offset = format_args!("{:#x}", offset.unwrap_or(u64::MAX)),
        len,
        "file patches (LARP_FILE_PATCH_LOG): a read by the title"
    );
}

/// `LARP_FILE_PATCH_LOG`: says a request from the archive it names.
pub(super) fn log_request(path: &str, offset: u64, source_size: u32, destination_size: u32, options: u64) {
    if !log_wants(path) || !log_budget() {
        return;
    }
    let archive = archive_of(path);
    tracing::info!(
        archive,
        offset = format_args!("{offset:#x}"),
        source_size,
        destination_size,
        options = format_args!("{options:#x}"),
        "file patches (LARP_FILE_PATCH_LOG): a request"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse() {
        assert_eq!(parse_name("common.rpf@640000.bin"), Some(("common.rpf".into(), 0x64_0000)));
        assert_eq!(parse_name("Common.RPF@0x643650.bin"), Some(("common.rpf".into(), 0x64_3650)));
        assert_eq!(parse_name("common.rpf.bin"), None);
        assert_eq!(parse_name("@10.bin"), None);
        assert_eq!(parse_name("common.rpf@zz.bin"), None);
    }

    #[test]
    fn archive_is_the_file_name() {
        assert_eq!(archive_of("G:\\common.rpf"), "common.rpf");
        assert_eq!(archive_of("G:\\pack\\story000\\story000.rpf"), "story000.rpf");
        assert_eq!(archive_of("x/Y.RPF"), "y.rpf");
    }

    #[test]
    fn a_read_gets_only_its_overlap() {
        let patch: Vec<u8> = (1..=10).collect();
        let mut read = [0u8; 8];
        assert_eq!(overlay(100, &patch, 96, &mut read), 4);
        assert_eq!(read, [0, 0, 0, 0, 1, 2, 3, 4]);
        let mut read = [0u8; 4];
        assert_eq!(overlay(100, &patch, 108, &mut read), 2);
        assert_eq!(read, [9, 10, 0, 0]);
        let mut read = [0u8; 4];
        assert_eq!(overlay(100, &patch, 110, &mut read), 0);
        assert_eq!(read, [0; 4]);
        let mut read = [0u8; 16];
        assert_eq!(overlay(100, &patch, 98, &mut read), 10);
        assert_eq!(&read[2..12], &patch[..]);
    }

    #[test]
    fn keys_parse() {
        let hex: String = (0..32).map(|i| format!("{i:02x}")).collect();
        let k = parse_key(&format!("{}\n{}\n", &hex[..20], &hex[20..])).unwrap();
        assert_eq!(k[0], 0);
        assert_eq!(k[31], 31);
        assert!(parse_key("00ff").is_none());
        assert!(parse_key(&"zz".repeat(32)).is_none());
    }

    #[test]
    fn a_patch_of_another_length_is_refused() {
        let p = Patch { archive: "a".into(), offset: 0, bytes: vec![1, 2, 3], served: AtomicU32::new(0), refused: AtomicU32::new(0) };
        let mut short = [0_u8; 2];
        assert!(!p.apply(&mut short));
        assert_eq!(short, [0, 0]);
        let mut same = [0_u8; 3];
        assert!(p.apply(&mut same));
        assert_eq!(same, [1, 2, 3]);
    }
}
