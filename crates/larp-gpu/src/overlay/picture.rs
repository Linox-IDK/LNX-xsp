//! GIMZZY: the user's own picture behind every panel: `background.png` or
//! `.jpg` next to `lnx.exe` or one folder up, decoded by Windows (WIC).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::store::Store;

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// RGB pixels, rows top to bottom.
pub(crate) struct Image {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
    /// How much of each pixel covers what is under it, where not all is whole.
    pub(crate) cover: Option<Vec<u8>>,
    /// The artist's line (`credit.txt` beside the picture), shown wherever the picture is.
    pub(crate) credit: Option<String>,
    /// One more at each picture read.
    pub(crate) number: u64,
}

impl Image {
    /// The pixel for `(x, y)` of a panel `w` x `h`: the picture sized to
    /// fill the panel, its shape kept, and its middle; or, for one that
    /// names its artist, the bottom right corner, where the signature is.
    pub(crate) fn fit(&self, x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
        let k = (w as f32 / self.width as f32).max(h as f32 / self.height as f32);
        let hold = if self.credit.is_some() { 1.0 } else { 0.5 };
        let at = |p: u32, panel: u32, image: u32| {
            let v = (p as f32 + 0.5 - panel as f32 * hold) / k + image as f32 * hold;
            (v.max(0.0) as u32).min(image - 1)
        };
        self.pixels[(at(y, h, self.height) * self.width + at(x, w, self.width)) as usize]
    }
}

/// Of each of `to` pixels in a row: the first of the picture's `of` it is made
/// from, and how much of that and of the ones after it. `k` of the picture's
/// are one of the row's, which begins at `from`.
fn shares(of: usize, to: usize, from: f32, k: f32) -> Vec<(usize, Vec<f32>)> {
    // Catmull and Rom's curve: smooth, and sharper than a mean.
    let curve = |x: f32| match x.abs() {
        x if x < 1.0 => 1.5 * x * x * x - 2.5 * x * x + 1.0,
        x if x < 2.0 => -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0,
        _ => 0.0,
    };
    let wide = k.max(1.0);
    let row = |n: usize| {
        let middle = from + (n as f32 + 0.5) * k;
        let first = ((middle - 2.0 * wide).floor().max(0.0) as usize).min(of - 1);
        let last = ((middle + 2.0 * wide).ceil().max(0.0) as usize).clamp(first + 1, of);
        let mut parts: Vec<f32> = (first..last).map(|i| curve((i as f32 + 0.5 - middle) / wide)).collect();
        let all: f32 = parts.iter().sum();
        parts.iter_mut().for_each(|p| *p /= all);
        (first, parts)
    };
    (0..to).map(row).collect()
}

impl Image {
    /// See [`Art::finely`]: colours (0 to 255) and how much they cover (0 to 1).
    fn finely(&self, size: [usize; 2], look: f32) -> Vec<[f32; 4]> {
        let own = [self.width as f32, self.height as f32];
        let k = (own[0] / size[0] as f32).min(own[1] / size[1] as f32);
        let top = (own[1] * look - size[1] as f32 * k / 2.0).clamp(0.0, (own[1] - size[1] as f32 * k).max(0.0));
        let across = shares(self.width as usize, size[0], (own[0] - size[0] as f32 * k) / 2.0, k);
        let down = shares(self.height as usize, size[1], top, k);
        let sum = |of: &mut dyn Iterator<Item = (f32, [f32; 4])>| of.fold([0.0; 4], |s: [f32; 4], (by, c)| std::array::from_fn(|n| s[n] + c[n] * by));
        // Colours times cover: what covers nothing must not colour its neighbours.
        let (first, last) = (down[0].0, down.last().map_or(0, |(from, parts)| from + parts.len()));
        let mut rows = Vec::with_capacity((last - first) * size[0]);
        for y in first..last {
            let start = y * self.width as usize;
            for (from, parts) in &across {
                rows.push(sum(&mut parts.iter().enumerate().map(|(i, by)| {
                    let at = start + from + i;
                    let cover = self.cover.as_ref().map_or(1.0, |c| f32::from(c[at]) / 255.0);
                    let [r, g, b] = self.pixels[at].map(|v| f32::from(v) * cover);
                    (*by, [r, g, b, cover])
                })));
            }
        }
        let mut made = Vec::with_capacity(size[0] * size[1]);
        for (from, parts) in &down {
            for x in 0..size[0] {
                let [r, g, b, cover] = sum(&mut parts.iter().enumerate().map(|(i, by)| (*by, rows[(from - first + i) * size[0] + x])));
                let whole = |v: f32| (v / cover.max(1e-3)).clamp(0.0, 255.0);
                made.push([whole(r), whole(g), whole(b), cover.clamp(0.0, 1.0)]);
            }
        }
        made
    }
}

/// The last picture [`Art::finely`] made: which one, its size and its place, and its pixels.
type Fine = ((u64, [usize; 2], u32), Arc<Vec<[f32; 4]>>);
static FINE: Mutex<Option<Fine>> = Mutex::new(None);

/// A number no other picture has.
pub(super) fn next_number() -> u64 {
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// So many of a picture's pixels, each way, are looked at for one of a panel's.
const MOST_UNDER_ONE: u32 = 6;

/// A picture a panel has a place for ([`super::Item::Art`]). Copies are of the one picture.
#[derive(Clone)]
pub struct Art(std::sync::Arc<Image>);

impl PartialEq for Art {
    fn eq(&self, other: &Art) -> bool {
        self.0.number == other.0.number
    }
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Art({} x {})", self.0.width, self.0.height)
    }
}

impl Art {
    /// The launcher's picture: `launcher-art/wallpaper.*` beside the program
    /// or one folder up. None is no fault. Call on a thread that may wait.
    pub fn of_the_launcher() -> Option<Art> {
        let exe = std::env::current_exe().ok()?;
        let path = exe.ancestors().skip(1).take(2).flat_map(launcher_art).find(|path| path.is_file())?;
        Art::read(&path)
    }

    /// The texture called `key` in the title's texture store at `store`, which
    /// stays open. Call on a thread that may wait.
    pub fn of_the_title(store: &Path, key: u64) -> std::io::Result<Art> {
        static OPEN: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        if open.as_ref().is_none_or(|(path, _)| path != store) {
            *open = Some((store.to_owned(), Store::open(store)?));
        }
        let (_, store) = open.as_ref().expect("opened above");
        store.picture(key).map(|image| Art(std::sync::Arc::new(image)))
    }

    /// One colour, its cover by the column.
    #[cfg(test)]
    pub fn made(width: u32, height: u32, colour: [u8; 3], cover: impl Fn(u32) -> u8) -> Art {
        let all = (width * height) as usize;
        Art(std::sync::Arc::new(Image {
            width,
            height,
            pixels: vec![colour; all],
            cover: Some((0..all as u32).map(|i| cover(i % width)).collect()),
            credit: None,
            number: next_number(),
        }))
    }

    /// The picture at `path`.
    pub fn read(path: &Path) -> Option<Art> {
        let path = path.to_owned();
        // On a thread of its own, as in `load`.
        std::thread::spawn(move || decode(&path).inspect_err(|e| tracing::warn!("picture: {} not read: {e}", path.display())).ok())
            .join()
            .ok()
            .flatten()
            .map(|image| Art(std::sync::Arc::new(image)))
    }

    /// The picture made to fill `width` x `height`, its shape kept and its
    /// middle in the middle, with how much each pixel covers.
    pub(super) fn sized(&self, width: u32, height: u32) -> Vec<[u8; 4]> {
        let image = &*self.0;
        let own = [image.width as f32, image.height as f32];
        let k = (own[0] / width as f32).min(own[1] / height as f32);
        let from = [(own[0] - width as f32 * k) / 2.0, (own[1] - height as f32 * k) / 2.0];
        // The picture's pixels under one of the new ones: at least one.
        let span = |side: usize, n: u32| {
            let begin = (from[side] + n as f32 * k).round().min(own[side] - 1.0) as usize;
            let end = (from[side] + (n + 1) as f32 * k).round().min(own[side]) as usize;
            begin..end.max(begin + 1)
        };
        let mut out = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                let (mut sum, mut all) = ([0u32; 4], 0);
                for row in span(1, y) {
                    for at in span(0, x).map(|x| row * image.width as usize + x) {
                        let [r, g, b] = image.pixels[at].map(u32::from);
                        let cover = image.cover.as_ref().map_or(255, |c| u32::from(c[at]));
                        sum = [sum[0] + r, sum[1] + g, sum[2] + b, sum[3] + cover];
                        all += 1;
                    }
                }
                out.push(sum.map(|v| ((v + all / 2) / all) as u8));
            }
        }
        out
    }

    /// The artist's line.
    pub fn credit(&self) -> Option<&str> {
        self.0.credit.as_deref()
    }

    /// The largest box of its shape within one of `size`, and how far in that is.
    pub(super) fn within(&self, size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let own = [self.0.width as f32, self.0.height as f32];
        let k = (size[0] / own[0]).min(size[1] / own[1]);
        let fits = own.map(|v| v * k);
        (fits, [(size[0] - fits[0]) / 2.0, (size[1] - fits[1]) / 2.0])
    }

    /// The colour at `(x, y)` of a box `size` the picture fills, and how much it covers.
    pub(super) fn at(&self, (x, y): (i32, i32), size: (i32, i32), look: f32) -> ([u8; 3], f32) {
        let image = &*self.0;
        let (iw, ih) = (image.width as f32, image.height as f32);
        // Picture pixels for one of the box's; what does not fit is cut.
        let k = (iw / size.0 as f32).min(ih / size.1 as f32);
        let left = (iw - size.0 as f32 * k) / 2.0;
        let top = (ih * look - size.1 as f32 * k / 2.0).clamp(0.0, (ih - size.1 as f32 * k).max(0.0));
        let pixel = |v: f32, of: u32| (v.max(0.0) as u32).min(of - 1);
        // Made smaller, a pixel is of all those under it, or of some all over them.
        let each = (k as u32).clamp(1, MOST_UNDER_ONE);
        let place = |n: i32, i: u32| (n as f32 + (i as f32 + 0.5) / each as f32) * k;
        let (mut sum, mut cover) = ([0u32; 3], 0u32);
        for j in 0..each {
            let row = pixel(top + place(y, j), image.height) * image.width;
            for i in 0..each {
                let at = (row + pixel(left + place(x, i), image.width)) as usize;
                sum = std::array::from_fn(|n| sum[n] + u32::from(image.pixels[at][n]));
                cover += image.cover.as_ref().map_or(255, |c| u32::from(c[at]));
            }
        }
        let all = each * each;
        // Low bits dropped: fewer colours for the HDR encoder to work out.
        (sum.map(|c| (c / all) as u8 & 0xFC), cover as f32 / (255 * all) as f32)
    }

    /// Lets go of what [`Art::finely`] keeps.
    pub(super) fn let_go_fine() {
        *FINE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The picture as [`Art::at`] gives it, for the whole of a box `size`, but
    /// finely: each pixel is of all that lies under it, by how near it is. It
    /// takes longer, so the last one made is kept.
    pub(super) fn finely(&self, size: [usize; 2], look: f32) -> Arc<Vec<[f32; 4]>> {
        let key = (self.0.number, size, look.to_bits());
        let mut last = FINE.lock().unwrap_or_else(|e| e.into_inner());
        match &*last {
            Some((of, made)) if *of == key => made.clone(),
            _ => {
                let made = Arc::new(self.0.finely(size, look));
                *last = Some((key, made.clone()));
                made
            }
        }
    }

    #[cfg(test)]
    pub(super) fn of(pixels: Vec<[u8; 3]>, width: u32) -> Art {
        let height = pixels.len() as u32 / width;
        Art(std::sync::Arc::new(Image { width, height, pixels, cover: None, credit: None, number: u64::MAX }))
    }
}

/// The names the launcher's picture can have in `folder`.
fn launcher_art(folder: &Path) -> [PathBuf; 3] {
    ["jpg", "png", "webp"].map(|end| folder.join("launcher-art").join(format!("wallpaper.{end}")))
}

const NAMES: [&str; 6] =
    ["background.png", "background.jpg", "background.jpeg", "background.bmp", "background.webp", "background.gif"];

/// Where the picked file's path is kept: beside the layer's other data.
fn picked_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LARP_DATA_DIR")?).join("background.txt"))
}

/// Windows' own Open window, over the game; `None` if it was closed. The
/// path picked is kept for the next starts. Blocks until then.
pub(crate) fn browse() -> Option<PathBuf> {
    let filter: Vec<u16> = "Pictures\0*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp\0All files\0*.*\0\0".encode_utf16().collect();
    let title = HSTRING::from(format!("LNX-xsp {}: pick a menu background", super::LNX_VERSION));
    let mut name = [0u16; 1024];
    let mut open = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        // SAFETY: a plain query; the game's window while its menu is used.
        hwndOwner: unsafe { GetForegroundWindow() },
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        // The title's current folder stays as it is.
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    // SAFETY: the buffers named outlive the call.
    if !unsafe { GetOpenFileNameW(&mut open) }.as_bool() {
        return None;
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(0);
    let path = PathBuf::from(String::from_utf16_lossy(&name[..end]));
    if let Some(keep) = picked_file()
        && let Err(e) = std::fs::write(&keep, path.to_string_lossy().as_bytes())
    {
        tracing::warn!("menu background: the pick was not kept: {e}");
    }
    Some(path)
}

/// The picked file, else a `background.*` in the build's folder.
fn find() -> Option<PathBuf> {
    let kept = picked_file().and_then(|file| std::fs::read_to_string(file).ok()).map(|text| PathBuf::from(text.trim()));
    if let Some(path) = kept.filter(|path| path.is_file()) {
        return Some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    let own = [Some(bin), bin.parent()].into_iter().flatten().flat_map(|folder| NAMES.map(|name| folder.join(name)));
    // Else the launcher's, where its folder has one.
    let launchers = bin.parent().into_iter().flat_map(launcher_art);
    own.chain(launchers).find(|path| path.is_file())
}

/// The artist's line kept beside the picture at `path`.
fn credit(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path.parent()?.join("credit.txt")).ok()?;
    text.lines().next().map(|l| l.trim_start_matches('\u{feff}').trim().to_owned()).filter(|l| !l.is_empty())
}

/// Reads the picture, on a thread of its own (COM's apartment is the thread's).
pub(crate) fn load() -> Option<Image> {
    let Some(path) = find() else {
        tracing::warn!("menu background: no background.png or background.jpg in the build's folder");
        return None;
    };
    std::thread::spawn(move || match decode(&path) {
        Ok(image) => Some(image),
        Err(e) => {
            tracing::warn!("menu background: {} not read: {e}", path.display());
            None
        }
    })
    .join()
    .ok()
    .flatten()
}

/// Widest and highest kept: a larger picture is made smaller first.
const LIMIT: u32 = 2048;

pub(crate) fn decode(path: &Path) -> windows::core::Result<Image> {
    // SAFETY: COM calls on this thread with live arguments; the buffer is
    // `stride * height` bytes, which CopyPixels is told.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let shrink = (LIMIT as f32 / width.max(height).max(1) as f32).min(1.0);
        let (width, height) = (((width as f32 * shrink) as u32).max(1), ((height as f32 * shrink) as u32).max(1));
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
        // Converted after the scaler, which may hand on another channel order.
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bytes = vec![0u8; (width * height * 4) as usize];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
        let pixels = bytes.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
        let cover: Vec<u8> = bytes.chunks_exact(4).map(|p| p[3]).collect();
        let cover = cover.iter().any(|&c| c < 255).then_some(cover);
        Ok(Image { width, height, pixels, cover, credit: credit(path), number: next_number() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_made_smaller_and_larger_finely() {
        // Lines too fine for the smaller picture are their mean, and not a pattern of their own.
        let lines = |side: u32, step: u32| Art::of((0..side * side).map(|i| if i % side % (2 * step) < step { [200; 3] } else { [0; 3] }).collect(), side);
        for made in lines(400, 1).finely([59, 59], 0.5).iter() {
            assert!((made[0] - 100.0).abs() < 6.0 && made[3] > 0.99, "{made:?}");
        }
        // Eight pixels made many: from one to the next without a step.
        let large = lines(8, 4).finely([80, 80], 0.5);
        let row = &large[80 * 40..80 * 41];
        assert!(row[5][0] > 199.0 && row[75][0] < 1.0);
        assert!(row.windows(2).all(|p| (p[0][0] - p[1][0]).abs() < 40.0), "{row:?}");
        // What covers nothing gives none of its colour.
        let half = Art::made(100, 100, [200, 100, 0], |x| if x < 50 { 255 } else { 0 });
        let made = half.finely([10, 10], 0.5);
        assert!(made[0][3] > 0.99 && made[9][3] == 0.0 && (made[4][0] - 200.0).abs() < 1.0, "{made:?}");
    }

    #[test]
    fn a_picture_with_an_artist_keeps_its_signed_corner() {
        // A row of four pixels in a square panel: its middle, or its right end.
        let pixels = vec![[0; 3], [1; 3], [2; 3], [3; 3]];
        let mut image = Image { width: 4, height: 1, pixels, cover: None, credit: None, number: 0 };
        assert_eq!(image.fit(9, 5, 10, 10), [2; 3]);
        image.credit = Some("Art: someone".into());
        assert_eq!(image.fit(9, 9, 10, 10), [3; 3]);
    }
}
