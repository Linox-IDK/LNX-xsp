//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// A frame generation tool, as its version resource names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// MFG Unlocker (`MFGUnlocker.dll`, often installed as `winmm.dll`).
    MfgUnlocker,
    /// OptiScaler (`OptiScaler.dll`, installed under a proxy name).
    OptiScaler,
}

/// A file known as a [`Tool`], with the version its resource gives
/// (`ProductVersion`, else `FileVersion`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identified {
    pub tool: Tool,
    pub version: Option<String>,
}

/// At most this much of a `.rsrc` section is read (MFG Unlocker 1.7.x keeps
/// several MiB of data in its resources).
const RSRC_LIMIT: u64 = 48 << 20;

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// File offset and size of a PE image's `.rsrc` section, from its first
/// bytes (`headers`).
fn rsrc_range(headers: &[u8]) -> Option<(u64, u64)> {
    if le16(headers, 0)? != 0x5A4D {
        return None;
    }
    let nt = le32(headers, 0x3C)? as usize;
    if le32(headers, nt)? != 0x0000_4550 {
        return None;
    }
    let count = usize::from(le16(headers, nt.checked_add(6)?)?);
    let optional = usize::from(le16(headers, nt.checked_add(20)?)?);
    let table = nt.checked_add(24)?.checked_add(optional)?;
    (0..count).find_map(|n| {
        let at = table.checked_add(n.checked_mul(40)?)?;
        if headers.get(at..at.checked_add(8)?)? != b".rsrc\0\0\0" {
            return None;
        }
        let size = le32(headers, at + 16)?;
        let offset = le32(headers, at + 20)?;
        (size != 0 && offset != 0).then_some((u64::from(offset), u64::from(size)))
    })
}

/// The value of `key` in a version resource's string table, searched for in
/// the bytes of a `.rsrc` section: the key in UTF-16 with its NUL, at most
/// one NUL word of padding, then the value up to its NUL. The last match
/// wins. Only `.rsrc` is searched, because elsewhere in an image the same
/// words can be program data (MFG Unlocker names OptiScaler's product to
/// recognise it).
fn rsrc_string(rsrc: &[u8], key: &str) -> Option<String> {
    let needle: Vec<u8> = key
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut found = None;
    let mut from = 0;
    while let Some(at) = rsrc
        .get(from..)
        .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
    {
        let mut start = from + at + needle.len();
        from = start;
        if le16(rsrc, start) == Some(0) {
            start += 2;
        }
        let value: Vec<u16> = (0..128)
            .map_while(|n| le16(rsrc, start + n * 2).filter(|&c| c != 0))
            .collect();
        if !value.is_empty() {
            found = Some(String::from_utf16_lossy(&value));
        }
    }
    found
}

/// The tool named by `ProductName` (`product`) or `OriginalFilename`
/// (`original`), compared whole and without regard to case.
fn tool_named(product: Option<&str>, original: Option<&str>) -> Option<Tool> {
    let is = |value: Option<&str>, name: &str| {
        value.is_some_and(|v| v.trim().eq_ignore_ascii_case(name))
    };
    if is(product, "MFG Unlocker") || is(original, "MFGUnlocker.dll") {
        Some(Tool::MfgUnlocker)
    } else if is(product, "OptiScaler") || is(original, "OptiScaler.dll") {
        Some(Tool::OptiScaler)
    } else {
        None
    }
}

/// What the `.rsrc` section `rsrc` says the file is.
fn identify_rsrc(rsrc: &[u8]) -> Option<Identified> {
    let tool = tool_named(
        rsrc_string(rsrc, "ProductName").as_deref(),
        rsrc_string(rsrc, "OriginalFilename").as_deref(),
    )?;
    let version = rsrc_string(rsrc, "ProductVersion")
        .or_else(|| rsrc_string(rsrc, "FileVersion"))
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    Some(Identified { tool, version })
}

/// What the file at `path` is, by its version resource; `None` for any other
/// file and for one that cannot be read. Only the headers and the `.rsrc`
/// section are read; nothing is loaded or run.
pub fn identify(path: &Path) -> Option<Identified> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut headers = Vec::new();
    file.by_ref().take(8192).read_to_end(&mut headers).ok()?;
    let (offset, size) = rsrc_range(&headers)?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut rsrc = Vec::new();
    file.take(size.min(RSRC_LIMIT))
        .read_to_end(&mut rsrc)
        .ok()?;
    identify_rsrc(&rsrc)
}
