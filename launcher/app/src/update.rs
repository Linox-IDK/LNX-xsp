//! Brings the package up to the newest release, when the player says so. The
//! zip is checked against the sum GitHub gives for it before a file of it is
//! used, the files it replaces are kept, and what is the player's own stays.

use crate::blood;
use crate::play;
use crate::ultrawide;
use crate::win;
use std::fs;
use std::path::{Path, PathBuf};

/// This launcher's release, which is the program's.
pub const VERSION: &str = env!("LNX_VERSION");
/// Where releases are asked for, and where their zips must come from.
const LATEST: &str = "https://api.github.com/repos/Linox-IDK/LNX-xsp/releases/latest";
const DOWNLOADS: &str = "https://github.com/Linox-IDK/LNX-xsp/releases/download/";

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    /// SHA-256 of the zip, in hex.
    pub sum: String,
    pub size: u64,
}

/// The files a player edits, as this release ships them.
const EDITED: [(&str, &str); 3] = [
    ("options.ini", include_str!("../../options.ini")),
    ("bin/extra-env.txt", include_str!("../../bin/extra-env.txt")),
    ("bin/bindings.ini", include_str!("../../bin/bindings.ini")),
];

fn numbers(version: &str) -> Option<Vec<u32>> {
    let mut list = version.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>()?;
    while list.last() == Some(&0) {
        list.pop();
    }
    Some(list)
}

/// Whether `other` is a later release than `than`. A test version never is.
pub fn is_newer(other: &str, than: &str) -> bool {
    // Blood says (`blood/version.blood`); the Rust below without the DLL.
    crate::blood::is_newer(other, than).unwrap_or_else(|| is_newer_in_rust(other, than))
}

pub(crate) fn is_newer_in_rust(other: &str, than: &str) -> bool {
    matches!((numbers(other), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// The release GitHub's answer describes.
pub fn release(json: &str) -> Result<Release, String> {
    // Blood's (`blood/update.blood`), here and below; the Rust without it.
    blood::release_of(json).unwrap_or_else(|| release_in_rust(json))
}

pub(crate) fn release_in_rust(json: &str) -> Result<Release, String> {
    let answer: serde_json::Value = serde_json::from_str(json).map_err(|_| "GitHub's answer could not be read")?;
    let version = answer["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    if numbers(&version).is_none() {
        return Err("the newest release has no version number".into());
    }
    let name = format!("LNX-xsp-{version}-windows-x64.zip");
    let asset = answer["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == name.as_str())).ok_or("the newest release has no Windows package")?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS)).ok_or("the package is not at this project's releases")?;
    let sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("the package has no checksum")?;
    Ok(Release { version, url: url.into(), sum: sum.to_ascii_lowercase(), size: asset["size"].as_u64().unwrap_or(0) })
}

/// Asks GitHub for the newest release.
/// A path as the text Blood takes; none while Rust is to do the work.
fn text(path: &Path) -> Option<&str> {
    blood::files_on().then(|| path.to_str()).flatten()
}

pub fn latest() -> Result<Release, String> {
    if let Some(curl) = text(&win::system("curl.exe"))
        && let Some(answer) = blood::latest_release(curl, LATEST)
    {
        return answer;
    }
    let args = ["-q", "-sSfL", "--proto", "=https", "--max-time", "10", "-A", "LNX-xsp-launcher", LATEST];
    match win::quiet(&win::system("curl.exe"), &args, None) {
        Ok(o) if o.status.success() => release(&String::from_utf8_lossy(&o.stdout)),
        _ => Err("GitHub could not be asked for the newest release".into()),
    }
}

/// A `NAME=value` line's name, a commented-out one's too, and whether it is in effect.
fn setting(line: &str) -> Option<(&str, bool)> {
    let line = line.trim_start_matches('\u{feff}').trim();
    let bare = line.trim_start_matches(['#', ';']).trim_start();
    let name = bare.split_once('=')?.0.trim_end();
    let word = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    word.then_some((name, bare.len() == line.len()))
}

/// The player's file, with the settings `new` adds since `shipped`, each with
/// its note. A line the player changed or deleted stays as they left it.
pub fn merge(theirs: &[u8], shipped: &str, new: &[u8]) -> Vec<u8> {
    let (mine, latest) = (String::from_utf8_lossy(theirs), String::from_utf8_lossy(new));
    // Blood says what is added (`blood/share.blood`); the Rust below without the DLL.
    match crate::blood::added_settings(&mine, shipped, &latest) {
        Some(add) => with_added(theirs, &mine, &add),
        None => merge_in_rust(theirs, shipped, new),
    }
}

/// The player's bytes as they are, with `add` after them on a line of its own.
fn with_added(theirs: &[u8], mine: &str, add: &str) -> Vec<u8> {
    let mut out = theirs.to_vec();
    if !add.is_empty() {
        if !out.ends_with(b"\n") {
            out.extend_from_slice(if mine.contains("\r\n") { b"\r\n" } else { b"\n" });
        }
        out.extend_from_slice(add.as_bytes());
    }
    out
}

pub(crate) fn merge_in_rust(theirs: &[u8], shipped: &str, new: &[u8]) -> Vec<u8> {
    let (mine, new) = (String::from_utf8_lossy(theirs), String::from_utf8_lossy(new));
    let known: std::collections::HashSet<&str> = mine.lines().chain(shipped.lines()).filter_map(setting).map(|s| s.0).collect();
    let end = if mine.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut add, mut note) = (String::new(), Vec::new());
    for line in new.lines() {
        match setting(line) {
            Some((name, true)) => {
                if !known.contains(name) {
                    add.push_str(end);
                    for l in note.iter().chain([&line]) {
                        add.push_str(l);
                        add.push_str(end);
                    }
                }
                note.clear();
            }
            _ if line.trim_start().starts_with(['#', ';']) => note.push(line),
            _ => note.clear(),
        }
    }
    let mut out = theirs.to_vec();
    if !add.is_empty() {
        if !out.ends_with(b"\n") {
            out.extend_from_slice(end.as_bytes());
        }
        out.extend_from_slice(add.as_bytes());
    }
    out
}

/// The files under `dir`, as paths from it, in one order every time.
fn files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut found, mut left) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(under) = left.pop() {
        for entry in fs::read_dir(dir.join(&under))? {
            let entry = entry?;
            let path = under.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                left.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn same(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    size(a) == size(b) && ultrawide::sha(a) == ultrawide::sha(b)
}

/// Whether the package at `root` has the program, by its name of now or the
/// one in older packages.
fn has_program(root: &Path) -> bool {
    play::PROGRAMS.iter().any(|n| root.join("bin").join(n).is_file())
}

/// Puts the unpacked package `fresh` over the package `root`. What it replaces
/// goes to `backup`. On a failure `root` is as it was.
pub fn apply(fresh: &Path, root: &Path, backup: &Path) -> Result<(), String> {
    let (Some(from), Some(to), Some(old)) = (text(fresh), text(root), text(backup)) else { return apply_in_rust(fresh, root, backup) };
    blood::update_apply(from, to, old, &EDITED).unwrap_or_else(|| {
        // Stopped partway: what was moved aside goes back over what is there.
        for file in files(backup).unwrap_or_default() {
            let _ = fs::rename(backup.join(&file), root.join(&file));
        }
        Err(blood::STOPPED.into())
    })
}

fn apply_in_rust(fresh: &Path, root: &Path, backup: &Path) -> Result<(), String> {
    if !fresh.join("LNX-xsp.exe").is_file() || !has_program(fresh) {
        return Err("the download is not a whole package".into());
    }
    // Each file that was touched, and where its old self went.
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    // Moves a file of the package out of the way. A move works on the running
    // launcher too, which Windows does not let anyone write over.
    let keep = |rel: &Path, done: &mut Vec<(PathBuf, Option<PathBuf>)>| -> Result<(), String> {
        let (to, old) = (root.join(rel), backup.join(rel));
        let said = |e: std::io::Error| format!("could not replace {}: {e}", rel.display());
        if to.exists() {
            fs::create_dir_all(old.parent().unwrap()).map_err(said)?;
            fs::rename(&to, &old).map_err(said)?;
            done.push((to, Some(old)));
        } else {
            done.push((to, None));
        }
        Ok(())
    };
    let result = (|| -> Result<(), String> {
        let new = files(fresh).map_err(|e| e.to_string())?;
        for rel in &new {
            let (from, to) = (fresh.join(rel), root.join(rel));
            let said = |e: std::io::Error| format!("could not replace {}: {e}", rel.display());
            let name = rel.to_string_lossy().replace('\\', "/");
            match EDITED.iter().find(|e| e.0 == name) {
                Some((_, shipped)) if to.is_file() => {
                    let theirs = fs::read(&to).map_err(said)?;
                    let merged = merge(&theirs, shipped, &fs::read(&from).map_err(said)?);
                    if merged == theirs {
                        continue;
                    }
                    fs::write(&from, merged).map_err(said)?;
                }
                _ if to.is_file() && same(&from, &to) => continue,
                _ => {}
            }
            keep(rel, &mut done)?;
            fs::create_dir_all(to.parent().unwrap()).map_err(said)?;
            fs::rename(&from, &to).map_err(said)?;
        }
        // The replacement shaders are the package's alone: one that the new
        // release no longer has must not stay in use.
        let shaders = Path::new("bin").join("shader-replace");
        for file in files(&root.join(&shaders)).unwrap_or_default() {
            let rel = shaders.join(file);
            if new.binary_search(&rel).is_err() {
                keep(&rel, &mut done)?;
            }
        }
        // Nor the program under its older name, beside the new one.
        for name in play::PROGRAMS {
            let rel = Path::new("bin").join(name);
            if root.join(&rel).is_file() && new.binary_search(&rel).is_err() {
                keep(&rel, &mut done)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for (to, old) in done.into_iter().rev() {
            let _ = fs::remove_file(&to);
            if let Some(old) = old {
                let _ = fs::rename(old, to);
            }
        }
    }
    result
}

/// Downloads `release`'s zip, checks it, unpacks it and puts it in `root`.
pub fn install(root: &Path, release: &Release, protocol: &str) -> Result<(), String> {
    let (curl, tar) = (win::system("curl.exe"), win::system("tar.exe"));
    let (Some(curl), Some(tar), Some(of)) = (text(&curl), text(&tar), text(root)) else { return install_in_rust(root, release, protocol) };
    let dir = root.join("update-download");
    let result = blood::update_fetch(curl, tar, of, &release.url, &release.sum, protocol).and_then(|()| {
        // Only the last update's old files are kept, and only these go back if this one stops.
        let backup = root.join("update-backup");
        let _ = fs::remove_dir_all(&backup);
        apply(&dir.join(format!("LNX-xsp-{}-windows-x64", release.version)), root, &backup)
    });
    let _ = fs::remove_dir_all(&dir);
    result
}

fn install_in_rust(root: &Path, release: &Release, protocol: &str) -> Result<(), String> {
    if !has_program(root) {
        return Err("this folder is not a package".into());
    }
    let zip = part(root);
    let dir = zip.parent().unwrap().to_path_buf();
    let _ = fs::remove_dir_all(&dir);
    let result = (|| {
        fs::create_dir_all(&dir).map_err(|e| format!("could not write in the package's folder: {e}"))?;
        let (to, inside) = (zip.display().to_string(), dir.display().to_string());
        let args = ["-q", "-sSfL", "--proto", protocol, "--proto-redir", protocol, "--max-time", "1800", "--max-filesize", "1000000000", "-A", "LNX-xsp-launcher", "-o", &to, &release.url];
        match win::quiet(&win::system("curl.exe"), &args, None) {
            Ok(o) if o.status.success() => {}
            Ok(o) => return Err(format!("the download failed: {}", String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => return Err(format!("could not start the download: {e}")),
        }
        if ultrawide::sha(&zip).as_deref() != Some(release.sum.as_str()) {
            return Err("the download does not match its checksum, so it was thrown away".into());
        }
        if !win::quiet(&win::system("tar.exe"), &["-xf", &to, "-C", &inside], None).is_ok_and(|o| o.status.success()) {
            return Err("the download could not be unpacked".into());
        }
        let backup = root.join("update-backup");
        let _ = fs::remove_dir_all(&backup);
        apply(&dir.join(format!("LNX-xsp-{}-windows-x64", release.version)), root, &backup)
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// The zip's file while it comes in, for the window's progress.
pub fn part(root: &Path) -> PathBuf {
    root.join("update-download").join("package.zip")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_release_is_told_by_its_numbers() {
        for (other, than, newer) in [
            ("2.1.2", "2.1.1", true),
            ("v2.2", "2.1.1", true),
            ("2.10.0", "2.9.0", true),
            ("2.1.1", "2.1.1", false),
            ("2.1", "2.1.0", false),
            ("2.1.0", "2.1.1", false),
            ("", "2.1.1", false),
            ("2.2-test", "2.1.1", false),
        ] {
            assert_eq!(is_newer(other, than), newer, "{other} against {than}");
        }
        assert!(VERSION.split('.').all(|n| n.parse::<u32>().is_ok()), "{VERSION}");
    }

    fn answer(tag: &str, name: &str, url: &str, digest: &str) -> String {
        serde_json::json!({ "tag_name": tag, "assets": [
            { "name": "notes.txt", "browser_download_url": "x", "digest": null, "size": 1 },
            { "name": name, "browser_download_url": url, "digest": digest, "size": 5 }
        ] })
        .to_string()
    }

    #[test]
    fn only_a_checkable_zip_from_this_project_is_taken() {
        let sum = "ab".repeat(32);
        let name = "LNX-xsp-2.2.0-windows-x64.zip";
        let url = format!("{DOWNLOADS}v2.2.0/{name}");
        let good = release(&answer("v2.2.0", name, &url, &format!("sha256:{sum}"))).unwrap();
        assert_eq!(good, Release { version: "2.2.0".into(), url: url.clone(), sum: sum.clone(), size: 5 });
        for bad in [
            answer("v2.2.0", name, "https://example.com/LNX-xsp-2.2.0-windows-x64.zip", &format!("sha256:{sum}")),
            answer("v2.2.0", name, &url, ""),
            answer("v2.2.0", name, &url, "sha256:abc"),
            answer("v2.2.0", "other.zip", &url, &format!("sha256:{sum}")),
            answer("../x", name, &url, &format!("sha256:{sum}")),
            "not json".into(),
            r#"{"message":"Not Found"}"#.into(),
        ] {
            assert!(release(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_players_values_stay_and_new_settings_arrive_with_their_note() {
        let theirs = b"# mine\r\nLNX_VRAM=0\r\n#LARP_MIP_BIAS=auto\r\nframe_rate = 30\r\n";
        let shipped = "LNX_VRAM=1\nframe_rate = 60\n";
        let new = b"# memory\nLNX_VRAM=1\n\n# sharper\nLARP_MIP_BIAS=auto-soft\nframe_rate = 60\n\n; a new one\n; on two lines\nshader_wait = full\n";
        let merged = String::from_utf8(merge(theirs, shipped, new)).unwrap();
        assert_eq!(merged, "# mine\r\nLNX_VRAM=0\r\n#LARP_MIP_BIAS=auto\r\nframe_rate = 30\r\n\r\n; a new one\r\n; on two lines\r\nshader_wait = full\r\n");
        // Nothing new: the file is left as it is.
        assert_eq!(merge(theirs, shipped, b"LNX_VRAM=1\n"), theirs);
    }

    #[test]
    fn a_fix_the_player_turned_off_by_deleting_its_line_stays_off() {
        let shipped = "\u{feff}# x\nA=1\n#B=1\n";
        assert_eq!(merge(b"# x\n", shipped, b"A=1\nB=1\nC=1\n"), b"# x\n\nC=1\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_downloaded_zip_is_checked_unpacked_and_put_in() {
        let (dir, fresh, root, _backup) = packages();
        let top = dir.path().join("LNX-xsp-9.9.9-windows-x64");
        fs::rename(&fresh, &top).unwrap();
        let zip = dir.path().join("release.zip");
        let made = std::process::Command::new("bsdtar").args(["-a", "-cf"]).arg(&zip).arg("-C").arg(dir.path()).arg("LNX-xsp-9.9.9-windows-x64").status().unwrap();
        assert!(made.success());
        let mut release = Release { version: "9.9.9".into(), url: format!("file://{}", zip.display()), sum: "00".repeat(32), size: 0 };
        assert!(install(&root, &release, "=file").unwrap_err().contains("checksum"));
        assert_eq!(read(&root, "bin/lnx.exe"), "old program");
        release.sum = ultrawide::sha(&zip).unwrap();
        assert!(install(&root, &release, "=https").is_err(), "only https for the real one");
        install(&root, &release, "=file").unwrap();
        assert_eq!(read(&root, "bin/lnx.exe"), "new program");
        assert_eq!(read(&root, "update-backup/bin/larp.exe"), "old program");
        assert!(!root.join("update-download").exists());
    }

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(root: &Path, file: &str) -> String {
        fs::read_to_string(root.join(file)).unwrap_or_else(|_| "<none>".into())
    }

    fn packages() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (fresh, root, backup) = (dir.path().join("fresh"), dir.path().join("pkg"), dir.path().join("backup"));
        for (file, old, new) in [
            ("LNX-xsp.exe", "old launcher", "new launcher"),
            ("options.ini", "frame_rate = 30\n", "frame_rate = 60\n"),
            ("bin/lnx.exe", "old program", "new program"),
            ("bin/extra-env.txt", "A=0\n", "A=1\nB=1\n"),
        ] {
            write(&root, file, old);
            write(&fresh, file, new);
        }
        write(&fresh, "bin/shader-replace/new.dxil", "new shader");
        write(&root, "game-dir.txt", "D:\\Game");
        write(&root, "cache/pipelines/one", "built");
        write(&root, "bin/dxgi.dll", "a mod");
        write(&root, "bin/shader-replace/gone.dxil", "a replacement the new release no longer has");
        (dir, fresh, root, backup)
    }

    #[test]
    fn an_update_replaces_the_program_and_keeps_what_is_the_players() {
        let (_dir, fresh, root, backup) = packages();
        apply(&fresh, &root, &backup).unwrap();
        assert_eq!(read(&root, "LNX-xsp.exe"), "new launcher");
        assert_eq!(read(&root, "bin/lnx.exe"), "new program");
        assert_eq!(read(&root, "bin/shader-replace/new.dxil"), "new shader");
        assert_eq!(read(&root, "bin/shader-replace/gone.dxil"), "<none>");
        assert_eq!(read(&root, "options.ini"), "frame_rate = 30\n");
        assert_eq!(read(&root, "bin/extra-env.txt"), "A=0\n\nB=1\n");
        for (file, text) in [("game-dir.txt", "D:\\Game"), ("cache/pipelines/one", "built"), ("bin/dxgi.dll", "a mod")] {
            assert_eq!(read(&root, file), text);
        }
        assert_eq!(read(&backup, "bin/lnx.exe"), "old program");
        assert_eq!(read(&backup, "LNX-xsp.exe"), "old launcher");
        assert_eq!(read(&backup, "bin/extra-env.txt"), "A=0\n");
    }

    #[test]
    fn the_program_of_an_older_package_makes_room_for_the_new_name() {
        let (_dir, fresh, root, backup) = packages();
        fs::rename(root.join("bin/lnx.exe"), root.join("bin/larp.exe")).unwrap();
        apply(&fresh, &root, &backup).unwrap();
        assert_eq!(read(&root, "bin/lnx.exe"), "new program");
        assert_eq!(read(&root, "bin/larp.exe"), "<none>");
        assert_eq!(read(&backup, "bin/larp.exe"), "old program");
    }

    #[test]
    fn a_failed_update_leaves_the_package_as_it_was() {
        let (_dir, fresh, root, backup) = packages();
        // A file where the backup needs a folder: the update fails part way.
        write(&backup, "bin/shader-replace", "in the way");
        write(&root, "bin/shader-replace/new.dxil", "old shader");
        assert!(apply(&fresh, &root, &backup).is_err());
        assert_eq!(read(&root, "LNX-xsp.exe"), "old launcher");
        assert_eq!(read(&root, "bin/lnx.exe"), "old program");
        assert_eq!(read(&root, "bin/extra-env.txt"), "A=0\n");
        assert_eq!(read(&root, "bin/shader-replace/new.dxil"), "old shader");
    }

    #[test]
    fn a_folder_that_is_not_a_whole_package_is_not_put_in() {
        let (_dir, fresh, root, backup) = packages();
        fs::remove_file(fresh.join("bin/lnx.exe")).unwrap();
        assert!(apply(&fresh, &root, &backup).is_err());
        assert_eq!(read(&root, "LNX-xsp.exe"), "old launcher");
    }

    /// Every file under `dir` and what is in it.
    fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        files(dir).unwrap_or_default().into_iter().map(|f| (f.clone(), fs::read(dir.join(f)).unwrap_or_default())).collect()
    }

    /// Two packages alike with more in them: a shader no longer shipped, the older program's name.
    #[cfg(windows)]
    fn fuller() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let (dir, fresh, root, backup) = packages();
        for (file, old) in [("bin/larp.exe", "older program"), (r"bin/shader-replace/gone.hlsl", "gone"), ("bin/same.dll", "same"), (r"deep/é file", "mine alone")] {
            write(&root, file, old);
        }
        write(&fresh, "bin/same.dll", "same");
        write(&fresh, "options.ini", "frame_rate = 60\nnew_one = 1\n");
        write(&fresh, r"bin/added/new one.txt", "new");
        (dir, fresh, root, backup)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs LNX_BLOOD_DLL"]
    fn blood_updates_as_rust_does() {
        use std::os::windows::fs::OpenOptionsExt;
        assert!(blood::files_on(), "no DLL");
        // A file another program holds cannot be moved: each in turn.
        for held in [None, Some("LNX-xsp.exe"), Some("bin/lnx.exe"), Some("options.ini"), Some("bin/larp.exe"), Some("bin/shader-replace/gone.hlsl")] {
            let (ours, theirs) = (fuller(), fuller());
            let before = contents(&ours.2);
            let hold = |root: &Path| held.map(|f| fs::OpenOptions::new().read(true).share_mode(1).open(root.join(f)).unwrap());
            let locks = (hold(&ours.2), hold(&theirs.2));
            let a = apply(&ours.1, &ours.2, &ours.3);
            let b = apply_in_rust(&theirs.1, &theirs.2, &theirs.3);
            drop(locks);
            assert_eq!(a.is_ok(), b.is_ok(), "{held:?}: {a:?} {b:?}");
            assert_eq!(a.is_ok(), held.is_none(), "{held:?}: {a:?}");
            assert_eq!(contents(&ours.2), contents(&theirs.2), "{held:?}");
            assert_eq!(contents(&ours.3), contents(&theirs.3), "{held:?}");
            if held.is_some() {
                assert_eq!(contents(&ours.2), before, "{held:?}: all as it was");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs LNX_BLOOD_DLL"]
    fn blood_downloads_checks_unpacks_and_puts_in() {
        assert!(blood::files_on(), "no DLL");
        let (dir, fresh, root, _backup) = packages();
        let top = dir.path().join("LNX-xsp-9.9.9-windows-x64");
        fs::rename(&fresh, &top).unwrap();
        let zip = dir.path().join("release.zip");
        let made = std::process::Command::new(win::system("tar.exe")).args(["-a", "-cf"]).arg(&zip).arg("-C").arg(dir.path()).arg("LNX-xsp-9.9.9-windows-x64").status().unwrap();
        assert!(made.success());
        let url = format!("file:///{}", zip.display().to_string().replace('\\', "/"));
        let mut release = Release { version: "9.9.9".into(), url, sum: "00".repeat(32), size: 0 };
        let before = contents(&root);
        assert!(install(&root, &release, "=file").unwrap_err().contains("checksum"));
        assert_eq!(contents(&root), before);
        release.sum = ultrawide::sha_in_rust(&zip).unwrap();
        install(&root, &release, "=file").unwrap();
        assert_eq!(read(&root, "LNX-xsp.exe"), "new launcher");
        assert_eq!(read(&root, "bin/lnx.exe"), "new program");
        assert!(read(&root, "options.ini").starts_with("frame_rate = 30"), "the player's value stays");
        assert_eq!(read(&root, "update-backup/LNX-xsp.exe"), "old launcher");
        assert!(!root.join("update-download").exists());
        release.url.push_str(".none");
        assert!(install(&root, &release, "=file").unwrap_err().contains("download failed"));
    }
}
