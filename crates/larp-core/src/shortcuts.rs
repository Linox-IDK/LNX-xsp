// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows' keyboard shortcuts that put a question over the game.
//!
//! Shift pressed five times makes Windows ask whether to turn on Sticky Keys, and the question takes the keyboard;
//! Shift is the sprint key. The right Shift held for eight seconds does the same for Filter Keys, Num Lock held for
//! five for Toggle Keys. While a window of the game's is in front, these three shortcuts are off; they come back when
//! it no longer is, when the game ends and when it crashes.
//!
//! A feature that is in use is left alone, shortcut and all. So are a shortcut already off and a change made
//! meanwhile. Nothing is saved: the change is for this Windows session, and the registry is only read. A game killed
//! from outside puts nothing back; the next run sees Windows' settings differ from the saved ones by the shortcuts
//! alone, and restores the saved ones.
//!
//! [`no_input_method`] is the same kind of thing for the input method's box.
//!
//! The idea of the shortcuts is Coroq's, by way of the Suspect project. `LNX_STICKY_KEYS=0` leaves the shortcuts to Windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;

/// The feature is on (`SKF_STICKYKEYSON` and the like).
const IN_USE: u32 = 1;
/// Its shortcut works, and asks before turning it on (`SKF_HOTKEYACTIVE`, `SKF_CONFIRMHOTKEY`).
const SHORTCUT: u32 = 4 | 8;
/// How often the window in front is looked at.
const LOOK: Duration = Duration::from_millis(250);

#[cfg_attr(not(windows), allow(dead_code))]
struct Feature {
    name: &'static str,
    /// The words of its structure: the size in bytes, the flags, then its own.
    words: usize,
    /// `SPI_GET...` and `SPI_SET...`.
    read: u32,
    write: u32,
    /// Its key under `HKCU\Control Panel\Accessibility`, whose `Flags` are the flags the user has saved.
    key: &'static str,
}

const FEATURES: [Feature; 3] = [
    Feature { name: "Sticky Keys", words: 2, read: 0x3a, write: 0x3b, key: "StickyKeys" },
    Feature { name: "Toggle Keys", words: 2, read: 0x34, write: 0x35, key: "ToggleKeys" },
    Feature { name: "Filter Keys", words: 6, read: 0x32, write: 0x33, key: "Keyboard Response" },
];

/// A structure of any of the three; the words past `Feature::words` are 0.
type Settings = [u32; 6];

/// Per feature, the settings to put back.
#[derive(Default)]
struct Held([Option<Settings>; 3]);

trait Keyboard {
    fn read(&self, feature: &Feature) -> Option<Settings>;
    fn saved_flags(&self, feature: &Feature) -> Option<u32>;
    fn write(&self, feature: &Feature, settings: Settings) -> bool;
}

fn without_shortcut(mut settings: Settings) -> Settings {
    settings[1] &= !SHORTCUT;
    settings
}

/// What to put back later if the shortcut is to go off now: the settings as they are, or, where only the shortcut
/// is missing from the saved ones (a killed run), with the saved flags.
fn worth_holding(keyboard: &impl Keyboard, feature: &Feature) -> Option<Settings> {
    let mut found = keyboard.read(feature)?;
    if found[1] & SHORTCUT == 0 {
        found[1] = keyboard.saved_flags(feature).filter(|saved| saved & !SHORTCUT == found[1])?;
    }
    (found[1] & IN_USE == 0 && found[1] & SHORTCUT != 0).then_some(found)
}

/// Turns the shortcuts off; the names of those newly held. Safe to repeat.
fn set_aside(keyboard: &impl Keyboard, held: &mut Held) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (feature, place) in FEATURES.iter().zip(&mut held.0) {
        if let Some(kept) = *place {
            // Another program has put back just what is held: off again.
            if keyboard.read(feature) == Some(kept) {
                keyboard.write(feature, without_shortcut(kept));
            }
        } else if let Some(found) = worth_holding(keyboard, feature)
            && keyboard.write(feature, without_shortcut(found))
        {
            *place = Some(found);
            names.push(feature.name);
        }
    }
    names
}

/// Puts back what is held, unless it was changed meanwhile.
fn put_back(keyboard: &impl Keyboard, held: &mut Held) {
    for (feature, place) in FEATURES.iter().zip(&mut held.0) {
        if let Some(kept) = place.take()
            && keyboard.read(feature) == Some(without_shortcut(kept))
        {
            keyboard.write(feature, kept);
        }
    }
}

static HELD: Mutex<Held> = Mutex::new(Held([None; 3]));
/// The game is ending: nothing is set aside any more.
static ENDED: AtomicBool = AtomicBool::new(false);

/// The held settings, waiting a moment at most: a crash can come with the lock taken.
fn held() -> Option<MutexGuard<'static, Held>> {
    for _ in 0..20 {
        match HELD.try_lock() {
            Ok(held) => return Some(held),
            Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    None
}

/// Watches which window is in front, from now until the process ends.
pub fn start() {
    if !std::env::var("LNX_STICKY_KEYS").is_ok_and(|v| v.trim() == "0") {
        blocks(true, "LNX_STICKY_KEYS");
    }
}

/// Whether the shortcuts are to be off while the game is in front.
static WANTED: AtomicBool = AtomicBool::new(false);

/// The same, and it can change meanwhile, as LNX-native's setting does: what is held comes back at the next look.
/// `switch` is what the log names.
pub fn blocks(wanted: bool, switch: &'static str) {
    static WATCHED: AtomicBool = AtomicBool::new(false);
    WANTED.store(wanted, Ordering::SeqCst);
    if !cfg!(windows) || !wanted || WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    let watch = std::thread::Builder::new().name("lnx: keyboard shortcuts".into()).spawn(move || {
        let mut said = false;
        while !ENDED.load(Ordering::SeqCst) {
            let front = WANTED.load(Ordering::SeqCst) && system::in_front();
            if let Some(mut held) = held() {
                if front && !ENDED.load(Ordering::SeqCst) {
                    let names = set_aside(&system::Windows, &mut held);
                    if !said && !names.is_empty() {
                        said = true;
                        tracing::info!(
                            "keyboard: the shortcuts of {} are off while the game is in front, such as Shift pressed five \
                             times ({switch}=0 leaves them on)",
                            names.join(", ")
                        );
                    }
                }
                if !front || ENDED.load(Ordering::SeqCst) {
                    put_back(&system::Windows, &mut held);
                }
            }
            std::thread::sleep(LOOK);
        }
    });
    if let Err(e) = watch {
        tracing::warn!("keyboard: the shortcuts are not watched: {e}");
    }
}

/// The game ends or has crashed: the shortcuts come back and stay. Call before any way out of the process.
pub fn restore() {
    ENDED.store(true, Ordering::SeqCst);
    if let Some(mut held) = held() {
        put_back(&system::Windows, &mut held);
    }
}

/// Keeps the input method of Chinese, Japanese and Korean keyboards off a window of the game's: its box of candidates
/// opened over the game and took the keys, Shift among them. The game reads keys, never typed text. Call on the
/// window's own thread. `LNX_IME_BLOCK=0` leaves it.
// A window handle, checked by Windows, not memory of ours.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn no_input_method(window: *mut std::ffi::c_void) {
    #[cfg(windows)]
    if !window.is_null() && !std::env::var("LNX_IME_BLOCK").is_ok_and(|v| v.trim() == "0") {
        // SAFETY: a window of this thread; no context and no flags take the input method off it.
        unsafe {
            windows_sys::Win32::UI::Input::Ime::ImmAssociateContextEx(window, std::ptr::null_mut(), 0);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod system {
    use super::{Feature, Keyboard, Settings};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SystemParametersInfoW,
    };

    /// Whether the window in front is one of this process's.
    pub(super) fn in_front() -> bool {
        let mut owner = 0;
        // SAFETY: any window handle, or none, is allowed; `owner` is live.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut owner);
            owner != 0 && owner == GetCurrentProcessId()
        }
    }

    pub(super) struct Windows;

    impl Keyboard for Windows {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            let mut settings = Settings::default();
            let bytes = (feature.words * 4) as u32;
            settings[0] = bytes;
            // SAFETY: a buffer at least as large as the size said.
            let done = unsafe { SystemParametersInfoW(feature.read, bytes, settings.as_mut_ptr().cast(), 0) };
            (done != 0).then_some(settings)
        }

        fn saved_flags(&self, feature: &Feature) -> Option<u32> {
            let wide = |s: String| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let path = wide(format!("Control Panel\\Accessibility\\{}", feature.key));
            let name = wide("Flags".to_owned());
            let mut text = [0u16; 16];
            let mut bytes = size_of_val(&text) as u32;
            // SAFETY: terminated names, and a buffer of the size said; it only reads.
            let failed = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    text.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            let end = text.iter().position(|&c| c == 0)?;
            (failed == 0).then(|| String::from_utf16_lossy(&text[..end]).trim().parse().ok())?
        }

        /// The last argument is 0: for this session, nothing written to the registry.
        fn write(&self, feature: &Feature, mut settings: Settings) -> bool {
            let bytes = (feature.words * 4) as u32;
            // SAFETY: as in `read`.
            unsafe { SystemParametersInfoW(feature.write, bytes, settings.as_mut_ptr().cast(), 0) != 0 }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Feature, Keyboard, Settings};

    pub(super) fn in_front() -> bool {
        false
    }

    pub(super) struct Windows;

    impl Keyboard for Windows {
        fn read(&self, _: &Feature) -> Option<Settings> {
            None
        }

        fn saved_flags(&self, _: &Feature) -> Option<u32> {
            None
        }

        fn write(&self, _: &Feature, _: Settings) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A keyboard of the tests': none of them touches this PC's settings.
    struct Fake {
        now: RefCell<[Settings; 3]>,
        saved: [u32; 3],
        writes: Cell<usize>,
        refuses: bool,
    }

    fn at(feature: &Feature) -> usize {
        FEATURES.iter().position(|f| f.key == feature.key).unwrap()
    }

    impl Keyboard for Fake {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            Some(self.now.borrow()[at(feature)])
        }

        fn saved_flags(&self, feature: &Feature) -> Option<u32> {
            Some(self.saved[at(feature)])
        }

        fn write(&self, feature: &Feature, settings: Settings) -> bool {
            if !self.refuses {
                self.now.borrow_mut()[at(feature)] = settings;
                self.writes.set(self.writes.get() + 1);
            }
            !self.refuses
        }
    }

    /// Windows' flags on a new PC, and the same without the shortcuts.
    const NEW_PC: [u32; 3] = [510, 62, 126];
    const QUIET: [u32; 3] = [498, 50, 114];

    fn fake(flags: [u32; 3]) -> Fake {
        let [sticky, toggle, filter] = flags;
        let now = [[8, sticky, 0, 0, 0, 0], [8, toggle, 0, 0, 0, 0], [24, filter, 1000, 1000, 500, 0]];
        Fake { now: RefCell::new(now), saved: flags, writes: Cell::new(0), refuses: false }
    }

    fn flags(k: &Fake) -> [u32; 3] {
        k.now.borrow().map(|s| s[1])
    }

    #[test]
    fn the_shortcuts_are_off_in_the_game_and_back_after_it() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        let before = *k.now.borrow();
        assert_eq!(set_aside(&k, &mut held), ["Sticky Keys", "Toggle Keys", "Filter Keys"]);
        assert_eq!(flags(&k), QUIET);
        assert_eq!(k.now.borrow()[2][2..], before[2][2..], "nothing but the flags changes");
        assert!(set_aside(&k, &mut held).is_empty(), "a second look changes nothing");
        assert_eq!(k.writes.get(), 3);
        put_back(&k, &mut held);
        assert_eq!(*k.now.borrow(), before);
        put_back(&k, &mut held);
        assert_eq!(k.writes.get(), 6);
    }

    #[test]
    fn a_feature_in_use_or_a_shortcut_already_off_is_left_alone() {
        let flags_then = [511, 50, 127];
        let (k, mut held) = (fake(flags_then), Held::default());
        assert!(set_aside(&k, &mut held).is_empty());
        put_back(&k, &mut held);
        assert_eq!((flags(&k), k.writes.get()), (flags_then, 0));
    }

    #[test]
    fn what_a_killed_game_left_off_comes_back_from_the_saved_settings() {
        let (mut k, mut held) = (fake(QUIET), Held::default());
        k.saved = NEW_PC;
        assert_eq!(set_aside(&k, &mut held).len(), 3);
        put_back(&k, &mut held);
        assert_eq!(flags(&k), NEW_PC);
    }

    #[test]
    fn saved_settings_that_differ_in_more_than_the_shortcut_are_not_used() {
        let (mut k, mut held) = (fake(QUIET), Held::default());
        k.saved = [NEW_PC[0] ^ 0x100, QUIET[1], NEW_PC[2] | 1];
        assert!(set_aside(&k, &mut held).is_empty());
        put_back(&k, &mut held);
        assert_eq!((flags(&k), k.writes.get()), (QUIET, 0));
    }

    #[test]
    fn a_change_the_player_makes_meanwhile_is_kept() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        set_aside(&k, &mut held);
        k.now.borrow_mut()[0][1] = 511;
        put_back(&k, &mut held);
        assert_eq!(flags(&k), [511, 62, 126]);
    }

    #[test]
    fn shortcuts_another_program_puts_back_during_the_game_are_set_aside_again() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        set_aside(&k, &mut held);
        k.now.borrow_mut()[0][1] = NEW_PC[0];
        set_aside(&k, &mut held);
        assert_eq!(flags(&k), QUIET);
        put_back(&k, &mut held);
        assert_eq!(flags(&k), NEW_PC);
    }

    #[test]
    fn a_refusal_of_windows_holds_nothing() {
        let (mut k, mut held) = (fake(NEW_PC), Held::default());
        k.refuses = true;
        assert!(set_aside(&k, &mut held).is_empty());
        k.refuses = false;
        put_back(&k, &mut held);
        assert_eq!(k.writes.get(), 0);
    }

    /// On Windows (or Wine): the three calls take the sizes said. Reads only.
    #[cfg(windows)]
    #[test]
    fn windows_answers_for_the_three() {
        for feature in &FEATURES {
            if let Some(settings) = system::Windows.read(feature) {
                assert_eq!(settings[0], feature.words as u32 * 4, "{}", feature.name);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_window_of_the_game_takes_no_input_method() {
        use windows_sys::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext};
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPED};
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let null = std::ptr::null_mut();
        // SAFETY: a window of a system class, made, asked about and destroyed on this thread.
        unsafe {
            let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 8, 8, null, null, null, std::ptr::null());
            let before = if hwnd.is_null() { null } else { ImmGetContext(hwnd) };
            if before.is_null() {
                // A machine with no screen or no input method has nothing to take off.
                eprintln!("skipped: no window with an input method can be made here");
                return;
            }
            ImmReleaseContext(hwnd, before);
            no_input_method(hwnd.cast());
            assert!(ImmGetContext(hwnd).is_null());
            DestroyWindow(hwnd);
        }
    }
}


