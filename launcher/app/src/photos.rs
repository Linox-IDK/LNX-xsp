//! The photos taken with the phone in the game. The game keeps each in files of
//! its own (`GA411_1239870215`): a header, the JPEG, then room left over and a few
//! facts as JSON. They are only read here; what is exported is the JPEG as it is.

use crate::disk;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use sha2::{Digest, Sha256};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// The game's are a third of a megabyte. What is far bigger is not one.
const LARGEST: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Photo {
    /// The name of its file.
    pub id: String,
    /// The start of its JPEG's hash: the same picture has the same one.
    pub mark: String,
    /// When it was taken, in milliseconds since 1970.
    pub taken: u64,
    pub width: usize,
    pub height: usize,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Photos {
    /// Newest first.
    pub photos: Vec<Photo>,
    /// Photos with no file that can be read.
    pub broken: usize,
}

/// Where the game keeps them, beside its settings file.
pub fn folder(settings: &Path) -> PathBuf {
    settings.with_file_name("storage")
}

/// What a file is of: its kind, and the shot's name without the kind.
/// `GA4` is the wide picture and `GA8` the square one of the same shot.
fn name_of(file: &str) -> Option<(u8, &str)> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::photo_name(file).unwrap_or_else(|| name_of_in_rust(file))
}

pub(crate) fn name_of_in_rust(file: &str) -> Option<(u8, &str)> {
    let rest = file.strip_prefix("GA")?;
    let (kind, number) = rest.split_once('_')?;
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    (kind.len() == 3 && digits(kind) && digits(number)).then(|| (kind.as_bytes()[0], &rest[1..]))
}

/// The length of the JPEG `b` begins with, if it is whole: each segment follows
/// the one before, there is a frame and a scan, and the end mark comes.
fn jpeg_length(b: &[u8]) -> Option<usize> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::jpeg_length(b).unwrap_or_else(|| jpeg_length_in_rust(b))
}

pub(crate) fn jpeg_length_in_rust(b: &[u8]) -> Option<usize> {
    if b.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let (mut at, mut frame, mut scan) = (2, false, false);
    loop {
        if *b.get(at)? != 0xFF {
            return None;
        }
        let mark = *b.get(at + 1)?;
        match mark {
            0xFF => {
                at += 1; // filling before a mark
                continue;
            }
            0xD9 => return (frame && scan).then_some(at + 2),
            // Marks that have no place here: none, a restart outside a scan, another start.
            0..=0x01 | 0xD0..=0xD8 => return None,
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]));
        if len < 2 || at + 2 + len > b.len() {
            return None;
        }
        at += 2 + len;
        frame |= matches!(mark, 0xC0..=0xCF) && !matches!(mark, 0xC4 | 0xC8 | 0xCC);
        if mark == 0xDA {
            scan = true;
            // The picture's data: up to a mark that is neither a plain FF nor a restart.
            at += b[at..].windows(2).position(|w| w[0] == 0xFF && !matches!(w[1], 0 | 0xD0..=0xD7))?;
        }
    }
}

/// The JPEG in a file of the game, wherever it begins, and what follows it.
pub fn extract(file: &[u8]) -> Option<(&[u8], &[u8])> {
    let starts = file.windows(3).enumerate().filter(|(_, w)| *w == [0xFF, 0xD8, 0xFF]);
    starts.filter_map(|(at, _)| Some(file[at..].split_at(jpeg_length(&file[at..])?))).next()
}

/// When it was taken, as the facts after the JPEG say: `"creat":1796740121`.
fn created(tail: &[u8]) -> Option<u64> {
    const KEY: &[u8] = b"\"creat\":";
    let at = tail.windows(KEY.len()).position(|w| w == KEY)? + KEY.len();
    let number = tail[at..].iter().take_while(|b| b.is_ascii_digit()).take(11);
    let seconds = number.fold(0, |n: u64, b| n * 10 + u64::from(b - b'0'));
    (seconds > 1_000_000_000).then_some(seconds * 1000)
}

/// A picture's brightness, point by point.
struct Grey {
    width: usize,
    height: usize,
    points: Vec<u8>,
}

fn decode(jpeg: &[u8]) -> Option<Grey> {
    let mut d = JpegDecoder::new_with_options(ZCursor::new(jpeg), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma));
    let points = d.decode().ok()?;
    let (width, height) = d.dimensions()?;
    (width > 0 && points.len() == width * height).then_some(Grey { width, height, points })
}

impl Grey {
    /// The part of neighbouring points between two columns that differ visibly.
    fn detail(&self, from: usize, to: usize) -> f32 {
        let rows = self.points.chunks_exact(self.width).map(|r| r[from..to].windows(2).filter(|w| w[0].abs_diff(w[1]) > 4).count());
        rows.sum::<usize>() as f32 / (self.height * (to - from).saturating_sub(1)).max(1) as f32
    }
}

/// Whether the wide picture is only the square one with blurred bars beside it.
/// The square one is then the better: the same picture, less compressed, no bars.
fn only_bars(wide: &Grey, square: &Grey) -> bool {
    if wide.height != square.height || wide.width < square.width + 64 {
        return false;
    }
    let side = (wide.width - square.width) / 2;
    let (left, right) = (side, side + square.width);
    let pairs = wide.points.chunks_exact(wide.width).zip(square.points.chunks_exact(square.width));
    let apart: u64 = pairs.flat_map(|(w, s)| w[left..right].iter().zip(s)).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    if apart > 8 * square.points.len() as u64 {
        return false; // another picture, or another part of it
    }
    // Not up to the seam: the compression smears it.
    let bars = wide.detail(0, left - 8).max(wide.detail(right + 8, wide.width));
    // Where the photo is as flat as its sides nobody can tell: then nothing is left out.
    bars < 0.01 && wide.detail(left, right) > 10.0 * bars
}

struct Found {
    photo: Photo,
    grey: Grey,
}

/// A file's bytes; none for one that cannot be the game's.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.len() > LARGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    disk::read(path)
}

fn look_at(dir: &Path, id: &str) -> Option<Found> {
    let path = dir.join(id);
    let file = read(&path).ok()?;
    let (jpeg, tail) = extract(&file)?;
    let grey = decode(jpeg)?;
    let written = || fs::metadata(&path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
    let mark = Sha256::digest(jpeg).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let taken = created(tail).or_else(written).unwrap_or_default();
    Some(Found { photo: Photo { id: id.to_owned(), mark, taken, width: grey.width, height: grey.height }, grey })
}

/// The best picture of one shot, out of its files. More than one only if the
/// files do not show the same.
fn best(dir: &Path, files: &[String]) -> Vec<Photo> {
    let mut all: Vec<Found> = files.iter().filter_map(|f| look_at(dir, f)).collect();
    let of = |all: &[Found], kind| all.iter().position(|f| name_of(&f.photo.id).is_some_and(|n| n.0 == kind));
    if let (Some(wide), Some(square)) = (of(&all, b'4'), of(&all, b'8')) {
        let worse = if only_bars(&all[wide].grey, &all[square].grey) { wide } else { square };
        all.remove(worse);
    }
    all.into_iter().map(|f| f.photo).collect()
}

/// The photos in the game's folder. One that is not there has none.
pub fn list(dir: &Path) -> Result<Photos, String> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Photos::default()),
        Err(e) => return Err(format!("the game's photos cannot be read: {e}")),
    };
    let mut shots: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
        if let Ok(name) = entry.file_name().into_string()
            && let Some((_, shot)) = name_of(&name)
        {
            shots.entry(shot.to_owned()).or_default().push(name.clone());
        }
    }
    let mut shots: Vec<Vec<String>> = shots.into_values().collect();
    shots.iter_mut().for_each(|s| s.sort());
    let share = shots.len().div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get())).max(1);
    let found: Vec<Vec<Photo>> = std::thread::scope(|s| {
        let work: Vec<_> = shots.chunks(share).map(|part| s.spawn(|| part.iter().map(|files| best(dir, files)).collect::<Vec<_>>())).collect();
        work.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    let broken = found.iter().filter(|f| f.is_empty()).count();
    let mut photos: Vec<Photo> = found.into_iter().flatten().collect();
    photos.sort_by(|a, b| b.taken.cmp(&a.taken).then_with(|| a.id.cmp(&b.id)));
    let mut seen = HashSet::new();
    photos.retain(|p| seen.insert(p.mark.clone()));
    Ok(Photos { photos, broken })
}

/// The JPEG of a photo [`list`] gave.
pub fn jpeg(dir: &Path, id: &str) -> Result<Vec<u8>, String> {
    if name_of(id).is_none() {
        return Err("there is no such photo".into());
    }
    let file = read(&dir.join(id)).map_err(|_| "this photo is not there any more: look again")?;
    extract(&file).map(|(jpeg, _)| jpeg.to_owned()).ok_or_else(|| "this photo is damaged".into())
}

/// Refuses a folder that is the game's data, or in it.
pub fn outside(data: &Path, to: &Path) -> Result<(), String> {
    match (fs::canonicalize(data), fs::canonicalize(to)) {
        (Ok(data), Ok(to)) if to.starts_with(&data) => Err("that is the game's own folder: choose another one".into()),
        _ => Ok(()),
    }
}

/// Writes photos to a folder, each with the name given. A file that is there
/// already stays: the new one gets a number.
pub fn export(dir: &Path, photos: &[(String, String)], to: &Path) -> Result<Vec<PathBuf>, String> {
    let mut made = Vec::new();
    for (id, name) in photos {
        let bytes = jpeg(dir, id)?;
        let (path, mut file) = fresh(to, name).map_err(|e| format!("could not write to {}: {e}", to.display()))?;
        if let Err(e) = file.write_all(&bytes) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(format!("could not write {}: {e}", path.display()));
        }
        made.push(path);
    }
    Ok(made)
}

fn fresh(to: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    let mut n = 1;
    loop {
        let path = to.join(if n == 1 { format!("{name}.jpg") } else { format!("{name} ({n}).jpg") });
        match File::create_new(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            made => return made.map(|f| (path, f)),
        }
    }
}

/// A file name from the page: letters, digits, spaces, dots and dashes only.
pub fn plain_name(name: &str) -> String {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::plain_name(name).unwrap_or_else(|| plain_name_in_rust(name))
}

pub(crate) fn plain_name_in_rust(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '.')).take(80).collect();
    let kept = kept.trim_matches([' ', '.']);
    if kept.is_empty() { "Photo".into() } else { kept.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ColorType, Encoder};

    const SIDE: usize = 96;
    const WIDE: usize = 224;

    /// A pattern with detail everywhere, another for each seed.
    fn point(seed: usize, x: usize, y: usize) -> u8 {
        (((x / 4) * 37 + (y / 4) * 91 + seed * 53) % 200 + 20) as u8
    }
    fn encode(width: usize, height: usize, progressive: bool, f: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let points: Vec<u8> = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| [f(x, y); 3]).collect();
        let mut out = Vec::new();
        let mut e = Encoder::new(&mut out, 95);
        e.set_progressive(progressive);
        e.encode(&points, width as u16, height as u16, ColorType::Rgb).unwrap();
        out
    }
    fn square(seed: usize) -> Vec<u8> {
        encode(SIDE, SIDE, false, |x, y| point(seed, x, y))
    }
    /// The square picture in the middle, with flat bars or with more of the scene.
    fn wide(seed: usize, bars: bool) -> Vec<u8> {
        let side = (WIDE - SIDE) / 2;
        encode(WIDE, SIDE, false, |x, y| match x.checked_sub(side) {
            Some(x) if x < SIDE => point(seed, x, y),
            _ if bars => 90,
            _ => point(seed, x + 1000, y),
        })
    }
    /// As the game writes it: a header, the JPEG, room, and the facts.
    fn game_file(header: usize, jpeg: &[u8], created: u64) -> Vec<u8> {
        let mut f = vec![0x11; header];
        f.extend(jpeg);
        f.extend([0; 500]);
        f.extend(format!("JSON\u{0}{{\"uid\":1,\"creat\":{created},\"width\":960}}\u{0}JEND").bytes());
        f
    }
    fn game(files: &[(&str, Vec<u8>)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("cloudcache")).unwrap();
        for (name, bytes) in files {
            fs::write(dir.path().join(name), bytes).unwrap();
        }
        dir
    }
    fn ids(p: &Photos) -> Vec<&str> {
        p.photos.iter().map(|p| p.id.as_str()).collect()
    }
    const T: u64 = 1_796_740_121;

    #[test]
    fn the_jpeg_is_found_wherever_it_begins() {
        for (header, jpeg) in [(396, square(1)), (0, square(2)), (1021, encode(40, 24, true, |x, y| point(3, x, y)))] {
            let file = game_file(header, &jpeg, T);
            let (found, tail) = extract(&file).unwrap();
            assert_eq!(found, jpeg);
            assert_eq!(created(tail), Some(T * 1000));
        }
        assert_eq!(created(b"{\"creat\":}"), None);
    }

    #[test]
    fn a_start_mark_in_the_header_does_not_lead_astray() {
        let jpeg = square(1);
        let mut file = vec![0, 0xFF, 0xD8, 0xFF, 0xE0, 0, 9, 1, 2, 0xFF, 0xD8, 0xFF, 0xD9];
        file.extend(game_file(10, &jpeg, T));
        assert_eq!(extract(&file).unwrap().0, jpeg);
    }

    #[test]
    fn a_picture_inside_the_picture_is_not_taken_for_it() {
        // A small one in a segment of its own, as a camera's thumbnail.
        let (small, whole) = (encode(16, 16, false, |_, _| 9), square(1));
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend((small.len() as u16 + 2).to_be_bytes());
        jpeg.extend(&small);
        jpeg.extend(&whole[2..]);
        assert_eq!(extract(&game_file(396, &jpeg, T)).unwrap().0, jpeg);
    }

    #[test]
    fn what_is_cut_off_or_is_none_gives_nothing() {
        let jpeg = square(1);
        for cut in [1, 3, 20, 200, jpeg.len() / 2, jpeg.len() - 1] {
            assert!(extract(&jpeg[..cut]).is_none(), "cut at {cut}");
        }
        let mut lost = game_file(396, &jpeg[..jpeg.len() - 2], T);
        assert!(extract(&lost).is_none(), "no end mark");
        lost.clear();
        assert!(extract(&lost).is_none());
        assert!(extract(&[0xFF, 0xD8, 0xFF, 0xD9]).is_none(), "marks alone are no picture");
    }

    #[test]
    fn of_one_shot_the_best_is_shown() {
        let dir = game(&[
            ("GA411_1", game_file(396, &wide(1, true), T)), // only bars: the square one
            ("GA811_1", game_file(396, &square(1), T)),
            ("GA412_2", game_file(396, &wide(2, false), T + 1)), // more of the scene: the wide one
            ("GA812_2", game_file(396, &square(2), T + 1)),
            ("GA411_3", game_file(396, &wide(3, true), T + 2)), // alone
            ("GA811_4", game_file(396, &square(4), T + 3)),
        ]);
        let p = list(dir.path()).unwrap();
        assert_eq!(ids(&p), ["GA811_4", "GA411_3", "GA412_2", "GA811_1"], "newest first");
        assert_eq!((p.photos[2].width, p.photos[2].height, p.broken), (WIDE, SIDE, 0));
    }

    #[test]
    fn the_same_picture_is_shown_once() {
        let one = square(1);
        let dir = game(&[
            ("GA811_1", game_file(396, &one, T)),
            ("GA812_1", game_file(396, &one, T)),
            ("GA811_77", game_file(12, &one, T + 9)),
            ("GA811_2", game_file(396, &square(2), T)),
        ]);
        assert_eq!(ids(&list(dir.path()).unwrap()), ["GA811_77", "GA811_2"]);
    }

    #[test]
    fn two_files_of_a_name_that_show_different_things_are_not_one_with_bars() {
        let decoded = |j: Vec<u8>| decode(&j).unwrap();
        assert!(only_bars(&decoded(wide(1, true)), &decoded(square(1))));
        assert!(!only_bars(&decoded(wide(1, true)), &decoded(square(2))));
        assert!(!only_bars(&decoded(square(1)), &decoded(square(1))));
    }

    #[test]
    fn broken_files_are_counted_and_others_left_out() {
        let dir = game(&[
            ("GA411_1", vec![7; 5000]), // its square one is whole
            ("GA811_1", game_file(396, &square(1), T)),
            ("GA411_2", game_file(396, &square(2)[..300], T)),
            ("GA811_2", Vec::new()),
            ("SGTA0001", game_file(396, &square(3), T)),
            ("GA411_3.bak", game_file(396, &square(4), T)),
        ]);
        fs::create_dir(dir.path().join("GA411_9")).unwrap();
        let p = list(dir.path()).unwrap();
        assert_eq!((ids(&p), p.broken), (vec!["GA811_1"], 1));
    }

    #[test]
    fn no_folder_is_no_photos() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(list(&folder(&dir.path().join("settings.ini"))).unwrap(), Photos::default());
    }

    #[test]
    fn the_export_is_the_jpeg_and_replaces_nothing() {
        let (one, two) = (square(1), square(2));
        let dir = game(&[("GA811_1", game_file(396, &one, T)), ("GA811_2", game_file(396, &two, T))]);
        let before = fs::read(dir.path().join("GA811_1")).unwrap();
        let to = tempfile::tempdir().unwrap();
        fs::write(to.path().join("Photo.jpg"), "mine").unwrap();
        let made = export(dir.path(), &[("GA811_1".into(), "Photo".into()), ("GA811_2".into(), "Photo".into())], to.path()).unwrap();
        assert_eq!(made, [to.path().join("Photo (2).jpg"), to.path().join("Photo (3).jpg")]);
        assert_eq!((fs::read(&made[0]).unwrap(), fs::read(&made[1]).unwrap()), (one, two));
        assert_eq!(fs::read(to.path().join("Photo.jpg")).unwrap(), b"mine");
        assert_eq!(fs::read(dir.path().join("GA811_1")).unwrap(), before);
        for id in ["..\\settings.ini", "GA811_1/../x", "GA811_9", ""] {
            assert!(jpeg(dir.path(), id).is_err());
        }
    }

    #[test]
    fn nothing_goes_into_the_games_folder() {
        let data = tempfile::tempdir().unwrap();
        let storage = data.path().join("storage");
        fs::create_dir(&storage).unwrap();
        assert!(outside(data.path(), &storage).is_err() && outside(data.path(), data.path()).is_err());
        assert!(outside(&storage, data.path()).is_ok());
    }

    #[test]
    fn names_from_the_page_stay_plain() {
        assert_eq!(plain_name("Photo 2026-12-08 15.28.41"), "Photo 2026-12-08 15.28.41");
        assert_eq!(plain_name("..\\a:b/c."), "abc");
        assert_eq!(plain_name("///"), "Photo");
    }
}
