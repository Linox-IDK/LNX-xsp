//! VI-Ultrawide by outcome (https://github.com/outcome/VI-Ultrawide),
//! someone else's mod: not in the package, fetched from its author's release
//! when the player asks, and used only if it is the file known here.

use crate::blood;
use crate::win;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub const PAGE: &str = "https://github.com/outcome/VI-Ultrawide";
const URL: &str = "https://github.com/outcome/VI-Ultrawide/releases/download/v0.1.6/dxgi.dll";
const SHA: &str = "668a2831c01467d7d9375156e5836aefaf5fcb9a94f9c850ecac63c3ba7e41da";

fn kept(bin: &Path) -> PathBuf {
    bin.join("ultrawide").join("dxgi.dll")
}

/// Where it works: beside the program, only while it is chosen.
fn active(bin: &Path) -> PathBuf {
    bin.join("dxgi.dll")
}

/// A path as the text Blood takes; none while Rust is to do the work.
fn text(path: &Path) -> Option<&str> {
    blood::files_on().then(|| path.to_str()).flatten()
}

pub fn sha(path: &Path) -> Option<String> {
    // Blood's (`blood/update.blood`), here and below; the Rust without it.
    text(path).and_then(blood::file_sha).unwrap_or_else(|| sha_in_rust(path))
}

pub(crate) fn sha_in_rust(path: &Path) -> Option<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).ok()?, &mut hash).ok()?;
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn is_it(path: &Path, sum: &str) -> bool {
    sha(path).is_some_and(|s| s == sum)
}

pub fn there(bin: &Path) -> bool {
    is_it(&kept(bin), SHA)
}

/// Another program's dxgi.dll is beside ours: it is left alone.
pub fn other(bin: &Path) -> bool {
    active(bin).is_file() && !is_it(&active(bin), SHA)
}

pub fn download(bin: &Path) -> Result<(), String> {
    fetch(bin, URL, "=https", SHA)
}

fn fetch(bin: &Path, url: &str, protocol: &str, sum: &str) -> Result<(), String> {
    let curl = win::system("curl.exe");
    match (text(&curl), text(bin)) {
        (Some(curl), Some(bin)) => blood::mod_fetch(curl, bin, url, protocol, sum),
        _ => fetch_in_rust(bin, url, protocol, sum),
    }
}

fn fetch_in_rust(bin: &Path, url: &str, protocol: &str, sum: &str) -> Result<(), String> {
    let to = kept(bin);
    let part = to.with_extension("part");
    fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    let args = ["-q", "-sSfL", "--proto", protocol, "--max-time", "120", "--max-filesize", "50000000", "-o", &part.display().to_string(), url];
    let result = match win::quiet(&win::system("curl.exe"), &args, None) {
        Err(e) => Err(format!("could not start the download: {e}")),
        Ok(o) if !o.status.success() => Err(format!("the download failed: {}", String::from_utf8_lossy(&o.stderr).trim())),
        Ok(_) if !is_it(&part, sum) => Err("the downloaded file is not the known one, so it was thrown away".into()),
        Ok(_) => fs::rename(&part, &to).map_err(|e| e.to_string()),
    };
    let _ = fs::remove_file(&part);
    result
}

/// Puts the mod in its place for the next start, or takes our copy away.
pub fn apply(bin: &Path, on: bool) -> Result<(), String> {
    swap(bin, on, SHA)
}

fn swap(bin: &Path, on: bool, sum: &str) -> Result<(), String> {
    match text(bin) {
        Some(bin) => blood::mod_swap(bin, on, sum),
        None => swap_in_rust(bin, on, sum),
    }
}

fn swap_in_rust(bin: &Path, on: bool, sum: &str) -> Result<(), String> {
    let (from, to) = (kept(bin), active(bin));
    let ours = is_it(&to, sum);
    let said = |e: std::io::Error| format!("the ultrawide mod: {e}");
    match (on, ours) {
        (true, true) => Ok(()),
        (true, false) if to.exists() => Err("another mod's dxgi.dll is in the bin folder: take it out, or turn the ultrawide mod off".into()),
        (true, false) if !is_it(&from, sum) => Err("the ultrawide mod is not downloaded: get it under Help & tools, or turn it off there".into()),
        (true, false) => fs::copy(from, to).map(drop).map_err(said),
        (false, true) => fs::remove_file(to).map_err(said),
        (false, false) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mod_is_in_place_only_while_chosen_and_others_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path();
        assert!(swap(bin, true, "00").is_err(), "not downloaded");
        fs::create_dir(bin.join("ultrawide")).unwrap();
        fs::write(kept(bin), "mod").unwrap();
        let sum = sha(&kept(bin)).unwrap();
        assert!(swap(bin, true, "00").is_err(), "not the known file");
        swap(bin, true, &sum).unwrap();
        assert!(active(bin).is_file());
        swap(bin, false, &sum).unwrap();
        assert!(!active(bin).exists() && kept(bin).exists());
        fs::write(active(bin), "another").unwrap();
        assert!(other(bin));
        assert!(swap(bin, true, &sum).is_err());
        swap(bin, false, &sum).unwrap();
        assert_eq!(fs::read(active(bin)).unwrap(), b"another");
    }

    #[test]
    fn a_download_that_is_not_the_known_file_is_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("x.dll");
        fs::write(&from, "abc").unwrap();
        let url = format!("file:///{}", from.display().to_string().replace('\\', "/"));
        assert!(fetch(dir.path(), &url, "=file", "00").unwrap_err().contains("not the known one"));
        assert!(!kept(dir.path()).exists() && fs::read_dir(dir.path().join("ultrawide")).unwrap().next().is_none());
        fetch(dir.path(), &url, "=file", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").unwrap();
        assert!(kept(dir.path()).is_file());
        assert!(fetch(dir.path(), &url, "=https", "00").is_err(), "only https for the real one");
    }
}
