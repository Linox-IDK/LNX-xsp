//! The see-through panel, low on the right ([`super::show_low_right`]): only
//! what is on it is drawn, each pixel by as much as it covers, and the title's
//! picture is as it was between and under it. `LNX_CORNER_PANEL=0` (or
//! `LARP_CORNER_PANEL=0`) keeps it away.
//!
//! It goes the way of the glass panel ([`super::glass`]): for each present, its
//! piece of the back buffer is copied into a texture of ours, and one draw
//! lays the panel over the piece. The mixing is done in the shader and not by
//! the card's blending, because an HDR back buffer does not hold display values:
//! blended as they are, a light shade would be nearly black there.
//!
//! What is on it may change many times a second, so its pixels are made on a
//! thread of their own ([`Work`]); a present only copies them into an upload
//! buffer, and shows the panel before until they are there. The thread ends
//! soon after the last change. What the panel needs is made when it comes up
//! and let go when it goes, also while a menu is in the middle.
//!
//! If anything cannot be made it is not drawn at all: a plain, opaque panel
//! would hide too much of the picture.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::glass::{Look, Pass, Textures, draw_card, off, video_memory};
use super::{Panel, Place, SLOTS, Texel, draw};

/// Whether the user leaves the panel on.
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let set = std::env::var("LNX_CORNER_PANEL").or_else(|_| std::env::var("LARP_CORNER_PANEL"));
        !off(set.ok().as_deref())
    })
}

/// Something could not be made: no such panel from here on.
static FAILED: AtomicBool = AtomicBool::new(false);

fn failed(what: &str, error: Option<windows::core::Error>) {
    if !FAILED.swap(true, Ordering::AcqRel) {
        let error = error.map_or_else(String::new, |e| e.to_string());
        tracing::warn!(what, error, "overlay: a plugin's panel low on the right could not be made: it is not shown");
    }
}

/// The pass for `format`, once it is there: it is made on a thread of its own,
/// so that no frame waits for the shaders.
fn pass(device: &ID3D12Device, format: DXGI_FORMAT) -> Option<Arc<Pass>> {
    /// The format asked for last, and its pass once made.
    static PASS: Mutex<(i32, Option<Arc<Pass>>)> = Mutex::new((-1, None));
    let mut kept = PASS.lock().unwrap_or_else(|e| e.into_inner());
    if kept.0 != format.0 {
        *kept = (format.0, None);
        let device = device.clone();
        let make = move || match Pass::new(&device, format, windows::core::s!("see_through")) {
            Ok(pass) => {
                let mut kept = PASS.lock().unwrap_or_else(|e| e.into_inner());
                if kept.0 == format.0 {
                    kept.1 = Some(Arc::new(pass));
                }
            }
            Err(e) => failed("its shaders", Some(e)),
        };
        if std::thread::Builder::new().name("clear panel shaders".into()).spawn(make).is_err() {
            failed("a thread for its shaders", None);
        }
    }
    kept.1.clone()
}

/// Which pixels: the panel's number, and the bits of the scale they are drawn at.
type Key = (u64, u32);

/// The drawing of the pixels, on a thread of its own.
struct Work {
    /// The pixels asked for last: any others are not wanted any more.
    asked: Option<Key>,
    /// What the thread is to draw next.
    next: Option<(Key, Panel)>,
    made: Option<(Key, [u32; 2], Vec<[u8; 4]>)>,
    runs: bool,
}

static WORK: Mutex<Work> = Mutex::new(Work { asked: None, next: None, made: None, runs: false });
static MORE: Condvar = Condvar::new();
/// The thread waits so long for another panel, and then ends.
const RESTS: Duration = Duration::from_secs(2);

impl Work {
    fn lock() -> std::sync::MutexGuard<'static, Work> {
        WORK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The newest pixels made at `key`'s scale, and which panel they are of:
    /// `key`'s, or one asked for before it. A panel that changes every frame
    /// is then shown a little late, not never. If `key`'s are not made yet
    /// they are asked for, of the panel `panel` gives.
    fn take(key: Key, panel: impl FnOnce() -> Option<Panel>) -> Option<(Key, [u32; 2], Vec<[u8; 4]>)> {
        let mut work = Work::lock();
        let made = work.made.take_if(|m| m.0.1 == key.1);
        if made.as_ref().is_none_or(|m| m.0 != key) && work.asked != Some(key) {
            work.asked = Some(key);
            work.next = panel().map(|p| (key, p));
            if work.runs {
                MORE.notify_one();
            } else {
                work.runs = std::thread::Builder::new().name("clear panel".into()).spawn(Work::run).is_ok();
                if !work.runs {
                    failed("a thread for its pixels", None);
                }
            }
        }
        made
    }

    fn run() {
        // SAFETY: a plain call on our own thread. Nobody waits for it, so the title's threads go first.
        unsafe {
            use windows::Win32::System::Threading::*;
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let mut work = Work::lock();
        loop {
            let Some((key, panel)) = work.next.take() else {
                let (after, waited) = MORE.wait_timeout(work, RESTS).unwrap_or_else(|e| e.into_inner());
                work = after;
                if waited.timed_out() && work.next.is_none() {
                    work.runs = false;
                    return;
                }
                continue;
            };
            drop(work);
            let scale = f32::from_bits(key.1);
            // A fault in the drawing takes this one panel, not the thread.
            let pixels = std::panic::catch_unwind(|| draw::raster_see_through(&panel, scale)).ok();
            work = Work::lock();
            // (Another may have been asked for meanwhile: this one still shows until that is made.)
            if work.asked.is_some_and(|a| a.1 == key.1) {
                work.made = pixels.map(|p| (key, draw::size(&panel, scale), p));
            }
        }
    }

    /// Nothing is wanted now.
    fn forget() {
        let mut work = Work::lock();
        (work.asked, work.next, work.made) = (None, None, None);
    }
}

/// What the panel has while it shows.
struct Shown {
    /// The pixels in `content`.
    key: Key,
    /// In the PC's memory, read by the shader from there.
    content: ID3D12Resource,
    textures: Textures,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Lets go of all of it, once the panel is gone. What a frame still on its way
/// reads, [`record`]'s caller keeps.
pub(super) fn let_go() {
    let had = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).take();
    if had.is_some() || Work::lock().asked.is_some() {
        Work::forget();
    }
}

/// Records the draw of the panel into `back` (`width` x `height` of `texel`s),
/// a copy destination before and after. Returns what the caller keeps until
/// the list has run, or `None` with nothing recorded.
pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    texel: Texel,
    width: u32,
    height: u32,
) -> Option<Vec<ID3D12Pageable>> {
    let shows = |place: Place| SLOTS[place as usize].shown.load(Ordering::Acquire);
    if shows(Place::Middle) {
        let_go();
        return None;
    }
    if FAILED.load(Ordering::Acquire) {
        return None;
    }
    let pass = pass(&host.device, format)?;
    let mut kept = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    // (Gone since the caller looked: nothing is made again for it.)
    if !shows(Place::LowRight) {
        return None;
    }
    let scale = super::low_scale(height);
    let slot = || SLOTS[Place::LowRight as usize].panel.lock().unwrap_or_else(|e| e.into_inner());
    let key = (slot().as_ref()?.0, scale.to_bits());
    // Another output: what was made for the last one is of no use.
    if kept.as_ref().is_some_and(|k| k.textures.format != format || k.key.1 != key.1) {
        *kept = None;
    }
    if kept.as_ref().is_none_or(|k| k.key != key)
        && let Some((made, size, pixels)) = Work::take(key, || slot().as_ref().filter(|(n, _)| *n == key.0).map(|(_, p)| p.clone()))
    {
        let bytes = pixels.as_flattened();
        let Some((content, data)) = host.upload_buffer(crate::hostmem::Pool::Upload, bytes.len() as u64) else {
            failed("memory for its pixels", None);
            return None;
        };
        // SAFETY: the new buffer, mapped, is as large as the bytes, and nothing reads it yet.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        match kept.as_mut().filter(|k| k.textures.size == size) {
            Some(k) => (k.key, k.content) = (made, content),
            None => match Textures::new(&host.device, size, format) {
                Ok(textures) => {
                    static SAID: AtomicBool = AtomicBool::new(false);
                    if !SAID.swap(true, Ordering::Relaxed) {
                        let kb = video_memory(&host.device, size, format) >> 10;
                        tracing::info!(width = size[0], height = size[1], kb, "overlay: a plugin's panel low on the right: video memory while it shows (said once)");
                    }
                    *kept = Some(Shown { key: made, content, textures });
                }
                Err(e) => {
                    *kept = None;
                    failed("its texture", Some(e));
                    return None;
                }
            },
        }
    }
    let k = kept.as_ref()?;
    // (While its next pixels are made, a panel of another size stays as it was.)
    let [w, h] = k.textures.size;
    let (x, y) = super::low_right_at((w, h), width, height)?;
    let hdr = (texel == Texel::Rgb10a2 && crate::hdr::hdr_active()).then(crate::hdr::paper_white);
    let look = Look::see_through([w, h], [x, y], texel, hdr);
    draw_card(&host.device, list, &pass, &k.textures, &k.content, back, &look);
    Some(k.textures.kept().chain(k.content.cast().ok()).collect())
}

#[cfg(test)]
mod tests;
