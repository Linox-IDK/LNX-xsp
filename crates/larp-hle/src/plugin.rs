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
        kinds: api::LENS,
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

    /// Held by a test that says where the title's drive is: there is one for all.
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
            unsafe { std::slice::from_raw_parts(image.base() as *const u8, image.info().size_of_image as usize) }
        });
        if let Some(f) = larp_game::hooks::hooks(&hash).and_then(|h| h.script_interpreter) {
            assert_eq!(&image[f.rva..][..f.entry.len()], f.entry);
        }
        // SAFETY: the tester's own plugin, and an image that stays.
        let plugin = unsafe { start(&file, &hash, image.as_ptr() as usize, image.len(), true) }
            .expect("it starts");
        eprintln!("MEASURED {} pictures replaced", crate::modules::dstorage::stand_in::count());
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
                let (w, h) = size.map_or((1920, 1080), |(w, h)| (w.parse().unwrap(), h.parse().unwrap()));
                overlay::save_output(w, h, &folder.join(format!("{name}.bmp")));
            }
        }
        assert_eq!(poll(api::BACK, api::ANYTHING), 1);
        assert!(!showing());
        assert_eq!(poll(0, 0), 0);
    }
}
