//! One plugin, a DLL the user puts in `mods\` beside the program: loading it,
//! and the three things it gets of the layer. They are a step on the title's
//! script thread, a share of the input, and a panel on the picture
//! ([`api`] is the whole interface; `docs/plugins.md` explains it).
//!
//! Without the file nothing here is done: no hook is placed, no thread is
//! started, and the input is as it was. A DLL that is made for another version
//! of the interface, or does not start, is named in the log and left alone.
//!
//! `LNX_MOD_MENU=0`: the file is not even loaded.

pub mod api;

use std::ffi::CStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use larp_game::hooks::Function;
use larp_gpu::overlay::{self, Align, Art, Face, Form, Ink};

/// The plugin's file, in the `mods` folder beside the program.
const FILE: &str = "Acheron.dll";

/// The plugin that started.
static PLUGIN: OnceLock<api::Plugin> = OnceLock::new();
/// It has something to do on the script thread: all [`interpret`] reads without.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static HOLDS_WEATHER: AtomicBool = AtomicBool::new(false);
/// Its panel is the one in the middle.
static SHOWS: AtomicBool = AtomicBool::new(false);
/// The pictures it had read, by number.
static PICTURES: Mutex<Vec<(u32, Art)>> = Mutex::new(Vec::new());
/// The launcher's picture's.
const LAUNCHERS: u32 = 1;

fn off(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

/// Loads and starts the plugin, if there is one.
///
/// # Safety
/// The title's image is mapped at `base`, `size` bytes, for good, and none of
/// its code runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize, size: usize) {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("mods")));
    let Some(file) = folder.map(|f| f.join(FILE)).filter(|f| f.is_file()) else {
        return;
    };
    if off(std::env::var("LNX_MOD_MENU").ok().as_deref()) {
        tracing::info!("plugin: {FILE} not loaded (LNX_MOD_MENU=0)");
        return;
    }
    // The one hook a plugin needs: known for this title, and its code as known.
    let site = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.script_interpreter);
    let site = site.filter(|f| {
        // SAFETY: the table is for this very image, mapped at `base`.
        let there =
            unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) }
                == f.entry;
        if !there {
            tracing::warn!("plugin: the script interpreter is not as known: no steps");
        }
        there
    });
    // SAFETY: a file the user put there to be run.
    let plugin = match unsafe { start(&file, blake3_hex, base, size, site.is_some()) } {
        Ok(plugin) => plugin,
        Err(why) => return tracing::warn!("plugin: {} left alone: {why}", file.display()),
    };
    let _ = PLUGIN.set(plugin);
    if let Some(site) = site.filter(|_| plugin.step.is_some())
        // SAFETY: forwarded; the hook has the interpreter's signature.
        && let Err(e) = unsafe { hook(base, &site) }
    {
        tracing::warn!("plugin: the script interpreter is not hooked: {e}");
    }
    tracing::info!("plugin: {} started", file.display());
}

/// # Safety
/// As [`install`], and `site` is of the title's script interpreter.
unsafe fn hook(base: usize, site: &Function) -> Result<(), String> {
    // SAFETY: forwarded; `detour` compares the bytes first.
    unsafe {
        larp_loader::detour(
            base + site.rva,
            site.entry,
            site.rip_relative,
            interpret as *const () as usize,
            &ORIGINAL,
        )
    }
    .map_err(|e| e.to_string())
}

/// Loads `file`, asks its version, and starts it.
///
/// # Safety
/// `file` is trusted to run in this process.
unsafe fn start(
    file: &Path,
    hash: &str,
    base: usize,
    size: usize,
    steps: bool,
) -> Result<api::Plugin, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a terminated path.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    type Export = unsafe extern "system" fn() -> isize;
    // SAFETY: a loaded module and a terminated name.
    let export = |name: &CStr| {
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .ok_or_else(|| format!("it has no {}", name.to_string_lossy()))
    };
    // SAFETY: the export of that name has this signature in every version.
    let version =
        unsafe { std::mem::transmute::<Export, api::Version>(export(api::VERSION_EXPORT)?)() };
    if version != api::VERSION {
        return Err(format!(
            "it is made for version {version} of the plugin interface, and this layer has {}",
            api::VERSION
        ));
    }
    let keep = |text: String| api::Text::new(String::leak(text));
    let folder = file.parent().map(PathBuf::from).unwrap_or_default();
    // Kept for good: the plugin holds on to it.
    let host = Box::leak(Box::new(api::Host {
        size: size_of::<api::Host>() as u32,
        steps: steps.into(),
        image: base,
        image_size: size,
        image_hash: keep(hash.to_ascii_lowercase()),
        folder: keep(folder.to_string_lossy().into_owned()),
        log,
        set_active,
        hold_weather,
        show,
        hide,
        measure,
        picture,
        picture_credit,
        title_picture,
        file_picture,
        drop_picture,
        show_beside,
        hide_beside,
        replace_picture,
        show_low,
        hide_low,
        kinds: api::SHADOW,
        reserved: 0,
        show_low_right,
        hide_low_right,
    }));
    let mut plugin = api::Plugin::default();
    // SAFETY: the version is this one, so this is its signature.
    let said = unsafe {
        std::mem::transmute::<Export, api::Start>(export(api::START_EXPORT)?)(host, &mut plugin)
    };
    if said != api::STARTED {
        return Err(format!("it did not start ({said})"));
    }
    // Function keys only: no letter is taken from the title.
    if plugin.key != 0 && !(0x70..=0x87).contains(&plugin.key) {
        return Err(format!("its key {:#x} is no function key", plugin.key));
    }
    Ok(plugin)
}

/// Before each run of a script of the title's.
extern "system" fn interpret(script: usize) -> usize {
    if ACTIVE.load(Ordering::Relaxed)
        && let Some(step) = PLUGIN.get().and_then(|p| p.step)
    {
        step();
    }
    // SAFETY: the interpreter as it was, set before the title could come here.
    let original: extern "system" fn(usize) -> usize =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    original(script)
}

/// Whether a plugin holds the weather: the layer's weather fix, which ends
/// forced weather in free roam, does not then.
pub fn holds_weather() -> bool {
    HOLDS_WEATHER.load(Ordering::Relaxed)
}

/// The key of the plugin's menu, if one takes input.
pub(crate) fn key() -> Option<u8> {
    PLUGIN
        .get()
        .filter(|p| p.input.is_some())
        .map(|p| p.key as u8)
}

/// The plugin's share of a poll of the input, before the settings menu's:
/// `held` the actions held (`crate::settings`), `key` its key; `clicked` tells
/// what was clicked on. True if it takes the input.
pub(crate) fn input(
    held: u32,
    key: bool,
    anything: bool,
    clicked: impl FnOnce() -> Option<u32>,
) -> bool {
    use crate::settings as menu;
    let Some(input) = PLUGIN.get().and_then(|p| p.input) else {
        return false;
    };
    let shows = SHOWS.load(Ordering::Relaxed);
    let give_way = shows && held & menu::TOGGLE != 0;
    let flags = [
        (key, api::KEY),
        (anything, api::ANYTHING),
        (menu::is_open(), api::OTHER_MENU),
        (give_way, api::GIVE_WAY),
    ];
    let poll = api::Input {
        held: held & 0xFF,
        flags: flags.iter().filter(|f| f.0).fold(0, |all, f| all | f.1),
        clicked: if shows { clicked().unwrap_or(0) } else { 0 },
    };
    let taken = input(&poll) != 0;
    if give_way {
        hide();
        return false;
    }
    taken
}

const _: () = {
    use crate::settings as menu;
    assert!(
        menu::UP == api::UP
            && menu::DOWN == api::DOWN
            && menu::LEFT == api::LEFT
            && menu::RIGHT == api::RIGHT
    );
    assert!(menu::CONFIRM == api::CONFIRM && menu::BACK == api::BACK);
    assert!(menu::PREV_PAGE == api::PREV_PAGE && menu::NEXT_PAGE == api::NEXT_PAGE);
};

// ---- What the plugin calls ----

extern "C" fn log(level: u32, line: api::Text) {
    // SAFETY: the interface's: readable during the call.
    let line = unsafe { line.get() };
    #[cfg(test)]
    eprintln!("plugin: {line}");
    match level {
        0 => tracing::debug!("plugin: {line}"),
        1 => tracing::info!("plugin: {line}"),
        2 => tracing::warn!("plugin: {line}"),
        _ => tracing::error!("plugin: {line}"),
    }
}

extern "C" fn set_active(on: u32) {
    ACTIVE.store(on != 0, Ordering::Release);
}

extern "C" fn hold_weather(on: u32) {
    HOLDS_WEATHER.store(on != 0, Ordering::Release);
}

extern "C" fn hide() {
    if SHOWS.swap(false, Ordering::AcqRel) {
        overlay::hide_beside();
        overlay::hide();
    }
}

extern "C" fn hide_beside() {
    overlay::hide_beside();
}

extern "C" fn show(panel: *const api::Panel) {
    // SAFETY: the interface's: null, or readable with its lists during the call.
    let Some(panel) = (unsafe { panel.as_ref() }) else {
        return;
    };
    // SAFETY: as above.
    let panel = unsafe { of_plugin(panel, &pictures()) };
    SHOWS.store(true, Ordering::Release);
    overlay::show(panel);
}

extern "C" fn show_beside(panel: *const api::Panel) {
    // SAFETY: as in `show`.
    let Some(panel) = (unsafe { panel.as_ref() }) else {
        return;
    };
    // SAFETY: as above.
    let panel = unsafe { of_plugin(panel, &pictures()) };
    // The layer's own menu has nothing beside it.
    if SHOWS.load(Ordering::Acquire) {
        overlay::show_beside(panel);
    }
}

extern "C" fn show_low(panel: *const api::Panel, left: f32, bottom: f32) {
    // SAFETY: as in `show`.
    let Some(panel) = (unsafe { panel.as_ref() }) else {
        return;
    };
    // SAFETY: as above.
    let panel = unsafe { of_plugin(panel, &pictures()) };
    // Not a number is 0: `max` takes the other.
    let away = |v: f32| v.max(0.0).min(LARGEST);
    overlay::show_low(panel, away(left), away(bottom));
}

extern "C" fn hide_low() {
    overlay::hide_low();
}

extern "C" fn show_low_right(panel: *const api::Panel, right: f32, bottom: f32) {
    // SAFETY: as in `show`.
    let Some(panel) = (unsafe { panel.as_ref() }) else {
        return;
    };
    // SAFETY: as above.
    let panel = unsafe { of_plugin(panel, &pictures()) };
    let away = |v: f32| v.max(0.0).min(LARGEST);
    overlay::show_low_right(panel, away(right), away(bottom));
}

extern "C" fn hide_low_right() {
    overlay::hide_low_right();
}

fn pictures() -> MutexGuard<'static, Vec<(u32, Art)>> {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps `art`, and gives its number.
fn kept(art: Option<Art>) -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(LAUNCHERS + 1);
    let mut all = pictures();
    match art {
        Some(art) if all.len() < api::MOST_PICTURES => {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            all.push((number, art));
            number
        }
        _ => 0,
    }
}

extern "C" fn title_picture(store: api::Text, key: u64) -> u32 {
    // SAFETY: the interface's: readable during the call.
    let store = unsafe { store.get() };
    let Some(path) = of_the_titles(&store) else {
        return 0;
    };
    match Art::of_the_title(&path, key) {
        Ok(art) => kept(Some(art)),
        Err(e) => {
            tracing::debug!("plugin: picture {key:016x} not read: {e}");
            0
        }
    }
}

/// The file `name`, which cannot be outside of it, in the title's folder.
fn of_the_titles(name: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut title = PathBuf::from("G:\\");
    for part in Path::new(name).components() {
        let std::path::Component::Normal(part) = part else {
            return None;
        };
        title.push(part);
    }
    let title: Vec<u16> = title.as_os_str().encode_wide().collect();
    let mut path = crate::modules::files::translate(&title)?;
    path.pop();
    Some(std::ffi::OsString::from_wide(&path).into())
}

extern "C" fn file_picture(path: api::Text) -> u32 {
    // SAFETY: the interface's: readable during the call.
    let path = unsafe { path.get() };
    kept(Art::read(Path::new(&*path)))
}

extern "C" fn replace_picture(store: api::Text, key: u64, path: api::Text) -> u32 {
    // SAFETY: the interface's: readable during the call.
    let (store, path) = unsafe { (store.get(), path.get()) };
    let Some(file) = of_the_titles(&store) else {
        return 0;
    };
    let Some(art) = Art::read(Path::new(&*path)) else {
        return 0;
    };
    match overlay::StandIn::new(&file, key, &art) {
        Ok(picture) => {
            crate::modules::dstorage::stand_in::put(&store, picture);
            1
        }
        Err(e) => {
            tracing::warn!("plugin: texture {key:016x} is not replaced: {e}");
            0
        }
    }
}

extern "C" fn drop_picture(number: u32) {
    pictures().retain(|(n, _)| *n != number || *n == LAUNCHERS);
}

fn face(face: u32) -> Face {
    match face {
        api::NAME => Face::Name,
        api::STRONG => Face::Strong,
        api::KANJI => Face::Kanji,
        api::DIAL => Face::Dial,
        _ => Face::Body,
    }
}

fn ink(ink: u32) -> Ink {
    match ink {
        0..=0xFF => Ink::Shade(ink as u8),
        api::ACCENT => Ink::Accent,
        api::ON_ACCENT => Ink::OnAccent,
        api::SILVER => Ink::Silver,
        api::DIM => Ink::Dim,
        api::MUTED => Ink::Muted,
        api::GOOD => Ink::Good,
        api::WAIT => Ink::Wait,
        api::BAD => Ink::Bad,
        _ if ink & 0xFF00_0000 == api::RGB => {
            Ink::Rgb([(ink >> 16) as u8, (ink >> 8) as u8, ink as u8])
        }
        _ => Ink::White,
    }
}

/// The most a panel's side can be, and the most things on it.
const LARGEST: f32 = 4000.0;
const MOST_ITEMS: usize = 4000;

/// A plugin's panel as one of the layer's. Numbers that make no sense are brought into bounds.
///
/// # Safety
/// The panel's lists, and the texts in them, are readable.
unsafe fn of_plugin(panel: &api::Panel, pictures: &[(u32, Art)]) -> overlay::Panel {
    unsafe fn list<'a, T>(at: *const T, len: usize) -> &'a [T] {
        // SAFETY: the caller's.
        if at.is_null() || len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(at, len.min(MOST_ITEMS)) }
        }
    }
    let bound = |v: f32, least: f32, most: f32| {
        if v.is_finite() {
            v.clamp(least, most)
        } else {
            least
        }
    };
    let place = |v: f32| bound(v, -LARGEST, LARGEST);
    let mut p = overlay::Panel::new(
        bound(panel.width, 1.0, LARGEST),
        bound(panel.height, 1.0, LARGEST),
    );
    // SAFETY: the caller's.
    let items = unsafe { list(panel.items, panel.items_len) };
    for (i, item) in items.iter().enumerate() {
        if i == panel.ground {
            p.ground = p.items.len();
        }
        let at = item.at.map(place);
        let size = bound(item.size, 0.0, 400.0);
        p.items.push(match item.kind {
            api::SLAB if at[2] > at[0] && at[3] > at[1] => overlay::Item::Slab {
                at,
                lean: item.lean.map(place),
                paint: [0, 1].map(|n| (ink(item.ink[n]), bound(item.much[n], 0.0, 1.0))),
            },
            api::CUT => overlay::Item::Cut {
                from: [at[0], at[1]],
                to: [at[2], at[3]],
                thick: size,
                ink: ink(item.ink[0]),
            },
            api::PICTURE => match pictures.iter().find(|(n, _)| *n == item.picture) {
                Some((_, art)) if item.fit == api::WHOLE => overlay::Item::Whole {
                    at,
                    art: art.clone(),
                },
                Some((_, art)) => overlay::Item::Art {
                    at,
                    art: art.clone(),
                    look: bound(item.size, 0.0, 1.0),
                    round: bound(item.track, 0.0, LARGEST),
                },
                None => continue,
            },
            api::TEXT if size >= 1.0 => overlay::Item::Text {
                x: at[0],
                y: at[1],
                // SAFETY: the caller's.
                text: unsafe { item.text.get() }.into_owned(),
                face: face(item.face),
                size,
                track: bound(item.track, 0.0, 100.0),
                ink: ink(item.ink[0]),
                align: [Align::Left, Align::Right, Align::Middle][item.align.min(2) as usize],
            },
            api::ROUND if at[2] > at[0] && at[3] > at[1] => overlay::Item::Round {
                at,
                radius: size,
                form: [Form::Box, Form::Right, Form::Left][item.align.min(2) as usize],
                paint: (ink(item.ink[0]), bound(item.much[0], 0.0, 1.0)),
            },
            api::LENS if at[2] > at[0] && at[3] > at[1] => overlay::Item::Lens {
                at,
                paint: (ink(item.ink[0]), bound(item.much[0], 0.0, 1.0)),
            },
            api::SHAPE => overlay::Item::Shape {
                // SAFETY: the caller's.
                corners: unsafe { corners(item.text) }
                    .into_iter()
                    .map(|c| c.map(place))
                    .collect(),
                paint: (ink(item.ink[0]), bound(item.much[0], 0.0, 1.0)),
            },
            api::SOFT if at[2] > at[0] && at[3] > at[1] => overlay::Item::Soft {
                at,
                soft: size,
                paint: (ink(item.ink[0]), bound(item.much[0], 0.0, 1.0)),
            },
            api::SHADOW => overlay::Item::Shadow {
                by: [at[0], at[1]],
                // (No more than makes sense: the wider, the longer it takes.)
                soft: size.min(40.0),
                much: bound(item.much[0], 0.0, 1.0),
            },
            api::GLASS => {
                p.glass = true;
                continue;
            }
            _ => continue,
        });
    }
    // SAFETY: as above.
    p.hot = unsafe { list(panel.hot, panel.hot_len) }
        .iter()
        .map(|h| (h.at, h.number))
        .collect();
    p
}

/// The corners of a [`api::SHAPE`], which need not lie on even addresses.
///
/// # Safety
/// `of` is readable.
unsafe fn corners(of: api::Text) -> Vec<[f32; 2]> {
    let len = (of.len / 8).min(api::MOST_CORNERS);
    if of.at.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's, and `len` corners of eight bytes are in it.
    let at = |n: usize| unsafe { of.at.cast::<[f32; 2]>().add(n).read_unaligned() };
    (0..len).map(at).collect()
}

extern "C" fn measure(text: api::Text, of: u32, size: f32, track: f32) -> f32 {
    // SAFETY: the interface's: readable during the call.
    let text = unsafe { text.get() };
    overlay::measure(
        &text,
        face(of),
        size.clamp(1.0, 400.0),
        track.clamp(0.0, 100.0),
    )
}

extern "C" fn picture() -> u32 {
    let art = Art::of_the_launcher();
    let mut all = pictures();
    all.retain(|(n, _)| *n != LAUNCHERS);
    let Some(art) = art else { return 0 };
    all.push((LAUNCHERS, art));
    LAUNCHERS
}

extern "C" fn picture_credit(to: *mut u8, room: usize) -> usize {
    let all = pictures();
    let picture = all.iter().find(|(n, _)| *n == LAUNCHERS);
    let credit = picture.and_then(|p| p.1.credit()).unwrap_or_default();
    if !to.is_null() {
        // SAFETY: the interface's: `to` is writable for `room` bytes.
        unsafe { std::ptr::copy_nonoverlapping(credit.as_ptr(), to, credit.len().min(room)) };
    }
    credit.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: u32) -> api::Item {
        api::Item {
            kind,
            at: [10.0, 10.0, 50.0, 30.0],
            lean: [0.0; 2],
            ink: [api::ACCENT; 2],
            much: [1.0; 2],
            size: 12.0,
            track: 0.0,
            text: api::Text::new("text"),
            face: api::BODY,
            align: 1,
            picture: 1,
            fit: api::FILL,
        }
    }

    fn panel(items: &[api::Item], ground: usize) -> overlay::Panel {
        let hot = [api::Hot {
            at: [0.0, 0.0, 5.0, 5.0],
            number: 7,
        }];
        let panel = api::Panel {
            width: 100.0,
            height: 50.0,
            items: items.as_ptr(),
            items_len: items.len(),
            ground,
            hot: hot.as_ptr(),
            hot_len: 1,
        };
        // SAFETY: the lists above.
        unsafe { of_plugin(&panel, &[]) }
    }

    #[test]
    fn a_plugins_panel_is_drawn_as_the_layers_own() {
        let p = panel(
            &[
                item(api::SLAB),
                item(api::CUT),
                item(api::PICTURE),
                item(99),
                item(api::TEXT),
            ],
            4,
        );
        assert_eq!(p.items.len(), 3, "no picture, and nothing unknown");
        assert_eq!(p.ground, 2);
        assert_eq!(p.hot, [([0.0, 0.0, 5.0, 5.0], 7)]);
        let overlay::Item::Text { text, align, .. } = &p.items[2] else {
            panic!("{:?}", p.items)
        };
        assert_eq!((text.as_str(), *align), ("text", Align::Right));
        assert!(!p.glass, "not asked for");
    }

    #[test]
    fn a_plugin_asks_for_glass() {
        let p = panel(&[item(api::GLASS), item(api::SLAB), item(api::TEXT)], 1);
        assert_eq!((p.glass, p.items.len(), p.ground), (true, 2, 0));
    }

    #[test]
    fn shapes_and_soft_things() {
        let corners = [[1.0f32, 2.0], [30.0, 4.0], [5.0, 20.0]];
        let mut shape = item(api::SHAPE);
        shape.much[0] = 0.5;
        // Not at an even address, and four bytes too many.
        let mut bytes = vec![0u8];
        bytes.extend(corners.as_flattened().iter().flat_map(|v| v.to_ne_bytes()));
        bytes.extend([1; 4]);
        shape.text = api::Text {
            at: bytes[1..].as_ptr(),
            len: bytes.len() - 1,
        };
        let p = panel(&[item(api::SOFT), item(api::SHADOW), shape], 9);
        let paint = |much| (Ink::Accent, much);
        assert_eq!(
            p.items[0],
            overlay::Item::Soft {
                at: [10.0, 10.0, 50.0, 30.0],
                soft: 12.0,
                paint: paint(1.0)
            }
        );
        assert_eq!(
            p.items[1],
            overlay::Item::Shadow {
                by: [10.0; 2],
                soft: 12.0,
                much: 1.0
            }
        );
        assert_eq!(
            p.items[2],
            overlay::Item::Shape {
                corners: corners.to_vec(),
                paint: paint(0.5)
            }
        );
        // No corners, far too many, and no numbers: no harm.
        let many = vec![[f32::NAN, 1e30]; 9 * api::MOST_CORNERS];
        let mut odd = [
            item(api::SHAPE),
            item(api::SHAPE),
            item(api::SOFT),
            item(api::SHADOW),
        ];
        odd[0].text = api::Text {
            at: std::ptr::null(),
            len: 80,
        };
        odd[1].text = api::Text {
            at: many.as_ptr().cast(),
            len: size_of_val(&many[..]),
        };
        (odd[2].size, odd[3].size, odd[3].at[0]) = (f32::NAN, 1e30, f32::NEG_INFINITY);
        let p = panel(&odd, 9);
        let overlay::Item::Shape { corners, .. } = &p.items[1] else {
            panic!()
        };
        assert_eq!((p.items.len(), corners.len()), (4, api::MOST_CORNERS));
        assert_eq!(overlay::see_through(&p, 1.0).0, [100, 50]);
    }

    /// The two small panels do not take each other's place, and neither is
    /// seen while a panel is in the middle.
    #[test]
    fn both_low_panels_show_at_once_and_not_under_a_menu() {
        let _one = DRIVE.lock().unwrap_or_else(|e| e.into_inner());
        let mut square = item(api::ROUND);
        (square.at, square.size, square.align) = ([20.0, 20.0, 80.0, 40.0], 0.0, 0);
        let panel = api::Panel {
            width: 100.0,
            height: 50.0,
            items: &square,
            items_len: 1,
            ground: 0,
            hot: std::ptr::null(),
            hot_len: 0,
        };
        let file = std::env::temp_dir().join(format!("lnx-low-{}.bmp", std::process::id()));
        let seen = || {
            overlay::save_output(400, 1080, &file);
            let bytes = std::fs::read(&file).unwrap();
            // The middle of the square of each, and a corner of each.
            [(60, 1000), (340, 1000), (12, 978), (292, 978)].map(|(x, y): (usize, usize)| {
                <[u8; 3]>::try_from(&bytes[54 + y * 1200 + x * 3..][..3]).unwrap()
            })
        };
        let (title, square) = ([80, 70, 60], [62, 38, 198]);
        show_low(&panel, 10.0, 60.0);
        show_low_right(&panel, 10.0, 60.0);
        let [left, right, left_ground, right_ground] = seen();
        assert_eq!([left, right], [square; 2]);
        assert_eq!(right_ground, title, "see-through where nothing is on it");
        assert_ne!(left_ground, title, "the other one has a ground");
        hide_low();
        assert_eq!(seen()[..2], [title, square], "each goes on its own");
        show(&panel);
        assert_eq!(seen()[1], title, "a menu shows");
        hide();
        assert_eq!(seen()[1], square, "and it is back");
        hide_low_right();
        std::fs::remove_file(file).unwrap();
    }

    /// An older layer's `Host` is shorter, and a plugin sees what it lacks.
    #[test]
    fn a_plugin_sees_which_functions_are_there() {
        use std::mem::offset_of;
        let mut host = [0u64; size_of::<api::Host>() / 8];
        let at = host.as_mut_ptr().cast::<api::Host>();
        let mut of = |size: usize, kinds: u32| {
            // SAFETY: a whole one, of which only the numbers are looked at.
            unsafe {
                (&raw mut (*at).size).write(size as u32);
                (&raw mut (*at).kinds).write(kinds);
                (
                    api::Host::has_low(at),
                    [api::ROUND, api::LENS, api::SHADOW].map(|k| api::Host::draws(at, k)),
                    api::Host::has_low_right(at),
                )
            }
        };
        let first = offset_of!(api::Host, title_picture);
        assert_eq!(of(first, 99), (false, [false; 3], false));
        assert_eq!(
            of(offset_of!(api::Host, kinds), 99),
            (true, [false; 3], false)
        );
        // The one from before the panel low on the right, 192 bytes.
        assert_eq!(of(192, api::LENS), (true, [true, true, false], false));
        assert_eq!(
            of(size_of::<api::Host>(), api::SHADOW),
            (true, [true; 3], true)
        );
    }

    /// `LNX_PANEL_FILES=<folder>` makes pictures of the panels a plugin's own
    /// test has written there (`*.panel`: the width, the height, how many
    /// items; then for each its numbers in their order, the length of its text
    /// or its corners, and those). For each at 1080 and 1440 rows a file
    /// `<name>-<width>x<height>.rgba` of its pixels, their colour times their
    /// cover and their cover; and a bitmap of a whole picture with it.
    #[test]
    fn a_kept_panel_is_drawn() {
        let Some(folder) = std::env::var_os("LNX_PANEL_FILES").map(PathBuf::from) else {
            return;
        };
        let _one = DRIVE.lock().unwrap_or_else(|e| e.into_inner());
        let files = std::fs::read_dir(&folder)
            .unwrap()
            .map(|f| f.unwrap().path());
        let mut made = 0;
        for file in files.filter(|f| f.extension().is_some_and(|e| e == "panel")) {
            let bytes = std::fs::read(&file).unwrap();
            let mut rest = &bytes[..];
            let mut word = |rest: &mut &[u8]| {
                let (word, after) = rest.split_first_chunk::<4>().unwrap();
                *rest = after;
                u32::from_le_bytes(*word)
            };
            let [width, height] = [0; 2].map(|_| f32::from_bits(word(&mut rest)));
            let mut items = Vec::new();
            for _ in 0..word(&mut rest) {
                let kind = word(&mut rest);
                let mut number = |rest: &mut &[u8]| f32::from_bits(word(rest));
                let at = [0; 4].map(|_| number(&mut rest));
                let lean = [0; 2].map(|_| number(&mut rest));
                let ink = [0; 2].map(|_| word(&mut rest));
                let [m0, m1, size, track] = [0; 4].map(|_| f32::from_bits(word(&mut rest)));
                let [face, align, len] = [0; 3].map(|_| word(&mut rest));
                let (text, after) = rest.split_at(len as usize);
                rest = after;
                let text = api::Text {
                    at: text.as_ptr(),
                    len: text.len(),
                };
                items.push(api::Item {
                    kind,
                    at,
                    lean,
                    ink,
                    much: [m0, m1],
                    size,
                    track,
                    text,
                    face,
                    align,
                    picture: 0,
                    fit: api::FILL,
                });
            }
            assert!(rest.is_empty());
            let panel = api::Panel {
                width,
                height,
                items: items.as_ptr(),
                items_len: items.len(),
                ground: 0,
                hot: std::ptr::null(),
                hot_len: 0,
            };
            let name = file.file_stem().unwrap().to_string_lossy().into_owned();
            // SAFETY: the lists above.
            let drawn = unsafe { of_plugin(&panel, &[]) };
            for (w, h) in [(1920, 1080), (2560, 1440)] {
                let ([pw, ph], pixels) = overlay::see_through(&drawn, h as f32 / 1080.0);
                std::fs::write(
                    folder.join(format!("{name}-{pw}x{ph}.rgba")),
                    pixels.as_flattened(),
                )
                .unwrap();
                show_low_right(&panel, 0.0, 0.0);
                overlay::save_output(w, h, &folder.join(format!("{name}-{h}.bmp")));
                hide_low_right();
            }
            made += 1;
        }
        eprintln!("{made} panels drawn");
        assert!(made > 0);
    }

    #[test]
    fn round_things_and_lenses() {
        let mut square = item(api::ROUND);
        square.align = 0;
        let mut left = item(api::ROUND);
        (left.align, left.much[0]) = (2, 0.5);
        let p = panel(&[square, left, item(api::LENS)], 9);
        let (at, whole) = ([10.0, 10.0, 50.0, 30.0], (Ink::Accent, 1.0));
        let round = |form, paint| overlay::Item::Round {
            at,
            radius: 12.0,
            form,
            paint,
        };
        assert_eq!(p.items[0], round(Form::Box, whole));
        assert_eq!(p.items[1], round(Form::Left, (Ink::Accent, 0.5)));
        assert_eq!(p.items[2], overlay::Item::Lens { at, paint: whole });
        assert_eq!(p.items.len(), 3);
    }

    #[test]
    fn numbers_that_make_no_sense_do_no_harm() {
        let mut bad = item(api::SLAB);
        bad.at = [f32::NAN, f32::INFINITY, 1e30, -1e30];
        let mut huge = item(api::TEXT);
        (huge.size, huge.track, huge.face, huge.align, huge.ink[0]) =
            (1e30, f32::NAN, 77, 77, u32::MAX);
        let mut round = item(api::ROUND);
        (round.at[2], round.size, round.much[0], round.align) = (1e30, 1e30, f32::NAN, 77);
        let mut lens = item(api::LENS);
        lens.at[3] = f32::NAN;
        let p = panel(&[bad, huge, round, lens], 9);
        assert_eq!(p.items.len(), 2);
        overlay::time_to_draw(&p, 1.0);
    }

    #[test]
    fn colours() {
        assert_eq!(ink(api::SHADE + 20), Ink::Shade(20));
        assert_eq!(ink(api::RGB | 0x01_02_03), Ink::Rgb([1, 2, 3]));
        assert_eq!(ink(api::BAD), Ink::Bad);
    }

    #[test]
    fn the_switch() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(!off(on), "{on:?}");
        }
        for v in ["0", " off", "False", "no"] {
            assert!(off(Some(v)), "{v}");
        }
    }

    #[test]
    fn without_the_file_nothing_is_done() {
        // SAFETY: nothing is read of the image: there is no plugin.
        unsafe { install("00", 0x1000, 0) };
        assert!(key().is_none() && !holds_weather());
        assert!(!input(0, true, true, || panic!("nothing is asked")));
    }

    #[test]
    fn a_file_that_is_no_plugin_is_refused() {
        let start = |file: &Path| {
            // SAFETY: a system DLL, and a file that is none.
            unsafe { start(file, "00", 0, 0, false) }
                .err()
                .expect("refused")
        };
        assert!(
            start(Path::new(r"C:\Windows\System32\version.dll")).contains("lnx_plugin_version")
        );
        let text = std::env::temp_dir().join(format!("lnx-no-plugin-{}.dll", std::process::id()));
        std::fs::write(&text, "not a program").unwrap();
        start(&text);
        std::fs::remove_file(text).unwrap();
    }

    /// Held by a test that says where the title's drive is, or shows panels: there is one for all.
    static DRIVE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_file_of_the_titles_is_one_in_its_folder() {
        let _drive = DRIVE.lock().unwrap_or_else(|e| e.into_inner());
        crate::modules::files::mount_at('G', Path::new(r"C:\title"));
        assert_eq!(
            of_the_titles("data/ui/a.bin").as_deref(),
            Some(Path::new(r"C:\title\data\ui\a.bin"))
        );
        for out in ["../a", r"data\..\..\a", r"C:\a", r"\a", "G:a"] {
            assert_eq!(of_the_titles(out), None, "{out}");
        }
    }

    /// `LNX_PLUGIN_DLL=<a plugin>`: it starts, takes its key, and shows and
    /// hides its menu. `LNX_TITLE_EXE=<the title's program>` is what it finds
    /// in memory, mapped from a copy in
    /// `LNX_IMAGES`, and nothing if not given. None of the title's code runs:
    /// there are no steps. `LNX_PLUGIN_PRESSES=<what to press>`, words of
    /// `up down left right confirm next previous back key wait` with a comma
    /// between, and `shot:<name>` for a bitmap of the picture in
    /// `LNX_PANEL_SHOTS`, `LNX_PANEL_SIZE=<width>x<height>` or 1920x1080.
    /// What it replaces of the title's textures is said.
    #[test]
    fn a_real_plugin_starts_and_opens() {
        let given = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let Some(file) = given("LNX_PLUGIN_DLL") else {
            return;
        };
        let _drive = DRIVE.lock().unwrap_or_else(|e| e.into_inner());
        let title = given("LNX_TITLE_EXE").map(|exe| {
            crate::modules::files::mount_at('G', exe.parent().unwrap());
            std::fs::read(exe).unwrap()
        });
        let hash = title
            .as_ref()
            .map_or("00".into(), |t| blake3::hash(t).to_hex().to_string());
        // As a run has it: by the same loader, which changes some of the code.
        let image = title.map_or(&[][..], |t| {
            let title = larp_loader::prepare(&t).unwrap();
            let folder = given("LNX_IMAGES").expect("LNX_IMAGES: a folder for the loader's copy");
            let image = larp_loader::load(&title, &folder).unwrap();
            assert!(larp_loader::title_tls_index().is_some_and(|i| i != 0));
            // SAFETY: just mapped, and it stays for good.
            unsafe {
                std::slice::from_raw_parts(
                    image.base() as *const u8,
                    image.info().size_of_image as usize,
                )
            }
        });
        if let Some(f) = larp_game::hooks::hooks(&hash).and_then(|h| h.script_interpreter) {
            assert_eq!(&image[f.rva..][..f.entry.len()], f.entry);
        }
        // SAFETY: the tester's own plugin, and an image that stays.
        let plugin = unsafe { start(&file, &hash, image.as_ptr() as usize, image.len(), true) }
            .expect("it starts");
        eprintln!(
            "MEASURED {} pictures replaced",
            crate::modules::dstorage::stand_in::count()
        );
        assert_eq!(plugin.key, 0x73);
        let input = plugin.input.expect("a menu");
        let poll = |held: u32, flags: u32| {
            input(&api::Input {
                held,
                flags,
                clicked: 0,
            })
        };
        let showing = || SHOWS.load(Ordering::Relaxed);
        assert_eq!(poll(0, 0), 0);
        assert!(!showing());
        assert_eq!(poll(0, api::KEY | api::ANYTHING), 1);
        assert!(showing());
        let presses = std::env::var("LNX_PLUGIN_PRESSES").unwrap_or_default();
        for word in presses.split(',') {
            let press = match word {
                "up" => api::UP,
                "down" => api::DOWN,
                "left" => api::LEFT,
                "right" => api::RIGHT,
                "confirm" => api::CONFIRM,
                "next" => api::NEXT_PAGE,
                "previous" => api::PREV_PAGE,
                "back" => api::BACK,
                _ => 0,
            };
            if word == "wait" {
                // For what is read on another thread: pictures.
                std::thread::sleep(std::time::Duration::from_millis(700));
            }
            if press != 0 {
                poll(press, api::ANYTHING);
            }
            if word == "key" {
                poll(0, api::KEY | api::ANYTHING);
            }
            poll(0, 0);
            if let (Some(name), Some(folder)) =
                (word.strip_prefix("shot:"), given("LNX_PANEL_SHOTS"))
            {
                let size = std::env::var("LNX_PANEL_SIZE").ok();
                let size = size.as_deref().and_then(|s| s.split_once('x'));
                let (w, h) = size.map_or((1920, 1080), |(w, h)| {
                    (w.parse().unwrap(), h.parse().unwrap())
                });
                overlay::save_output(w, h, &folder.join(format!("{name}.bmp")));
            }
        }
        assert_eq!(poll(api::BACK, api::ANYTHING), 1);
        assert!(!showing());
        assert_eq!(poll(0, 0), 0);
    }
}
