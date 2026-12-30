// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_ANTILAG=1` (off unless set): AMD's Anti-Lag 2, what
//! [`crate::reflex`] is on NVIDIA's cards. The driver holds the title's
//! update thread just before a game tick reads the pads, until the card can
//! soon take the frame that tick makes.
//!
//! The driver on the PC has it or has not; nothing of AMD's is shipped or
//! loaded by us. A D3D12 device on an AMD card has `amdxc64.dll` in the
//! process, which gives the object that is asked here. The interface (its id,
//! its one call, the 32 bytes that call takes) is as in AMD's public header of
//! the Anti-Lag 2 SDK, `ffx_antilag2_dx12.h` (MIT, AMD 2024); the code is ours.
//!
//! It stays off, whatever is asked for:
//! - on a card that is not AMD's, and under Wine: nothing is looked for;
//! - where the driver has no such object, or refuses it: said once;
//! - while Reflex runs ([`crate::reflex::tick_begin`] comes here only without);
//! - while frame generation is on or asked for: the driver would have to be
//!   told of each present whether it shows a made picture, which nothing here
//!   does;
//! - for the rest of the run once a call failed.
//!
//! **Not tried on an AMD card.** The one place it is called is the title's
//! update thread, where Reflex sleeps.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{GUID, HRESULT, Interface};

/// `IAmdExtAntiLagApi`, an `IUnknown` with one call more.
const ANTI_LAG_API: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// The object's functions.
#[repr(C)]
struct Functions {
    _query_interface: *const c_void,
    _add_ref: *const c_void,
    _release: *const c_void,
    /// `UpdateAntiLagState`: with a [`State`], what is wanted; with null, the
    /// driver's wait before a frame's input is read.
    update: unsafe extern "system" fn(this: *mut c_void, state: *const State) -> HRESULT,
}

/// `APIData_v1`.
#[repr(C)]
struct State {
    size: u32,
    version: u32,
    /// 1 on, 2 off.
    mode: u32,
    control: *const u8,
    control_len: u32,
    /// 0: no limit.
    max_fps: u32,
}

const _: () = assert!(size_of::<State>() == 32);

impl State {
    fn of(on: bool) -> State {
        State {
            size: size_of::<State>() as u32,
            version: 1,
            mode: if on { 1 } else { 2 },
            control: std::ptr::null(),
            control_len: 0,
            max_fps: 0,
        }
    }
}

/// The driver's object: asked for once and kept for the process, as the host
/// device is.
struct Driver(*mut *const Functions);

// SAFETY: a driver object the title's update thread alone calls; other threads
// only hand the reference on.
unsafe impl Send for Driver {}
// SAFETY: as above.
unsafe impl Sync for Driver {}

impl Driver {
    fn call(&self, state: *const State) -> HRESULT {
        // SAFETY: a live object of the interface its id names, whose fourth
        // function takes null or a structure of the size and version it says.
        unsafe { ((**self.0).update)(self.0.cast(), state) }
    }

    fn set(&self, on: bool) -> HRESULT {
        self.call(&State::of(on))
    }

    fn find() -> Result<Driver, String> {
        type Create = unsafe extern "C" fn(device: *mut c_void, id: *const GUID, object: *mut *mut c_void) -> HRESULT;
        let host = crate::host::host().ok_or("no host device")?;
        // SAFETY: a module already in the process, or none.
        let module = unsafe { GetModuleHandleW(windows::core::w!("amdxc64.dll")) }
            .map_err(|_| "amdxc64.dll of AMD's driver is not in the process")?;
        // SAFETY: a loaded module and a terminated name.
        let create = unsafe { GetProcAddress(module, windows::core::s!("AmdExtD3DCreateInterface")) }
            .ok_or("the driver has no AmdExtD3DCreateInterface")?;
        // SAFETY: the export is of that signature.
        let create: Create = unsafe { std::mem::transmute(create) };
        let mut object = std::ptr::null_mut();
        // SAFETY: the live host device, an id, and a pointer of ours.
        let made = unsafe { create(host.device.as_raw(), &ANTI_LAG_API, &mut object) };
        if made.is_err() || object.is_null() {
            return Err(format!("the driver does not offer it ({:#010x})", made.0));
        }
        let driver = Driver(object.cast());
        // Off first, as AMD's own start does: a driver that refuses says so now.
        let off = driver.set(false);
        if off.is_err() { Err(format!("the driver refused it ({:#010x})", off.0)) } else { Ok(driver) }
    }
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let text = std::env::var("LNX_ANTILAG").or_else(|_| std::env::var("LARP_ANTILAG"));
        text.is_ok_and(|v| v.trim() == "1")
    })
}

/// Why a card is not asked, by its maker.
fn card(vendor: u32, wine: bool) -> Result<(), String> {
    if wine {
        Err("not under Wine".to_owned())
    } else if vendor == crate::vendor::AMD {
        Ok(())
    } else {
        Err(format!("the card is not AMD's ({})", crate::vendor::name(vendor)))
    }
}

static DRIVER: OnceLock<Result<Driver, String>> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
/// Ticks held, their nanoseconds and the longest.
static WAITS: AtomicU64 = AtomicU64::new(0);
static WAITED_NS: AtomicU64 = AtomicU64::new(0);
static LONGEST_NS: AtomicU64 = AtomicU64::new(0);

/// For the settings menu or a row of the panel: how it stands; empty when it
/// was not asked for.
pub fn status() -> String {
    if !asked() {
        return String::new();
    }
    match DRIVER.get() {
        None => "Asked for; the title has not come to a frame yet.".to_owned(),
        Some(Err(why)) => format!("Off: {why}."),
        Some(Ok(_)) if FAILED.load(Relaxed) => "Off: the driver failed a call.".to_owned(),
        Some(Ok(_)) if ON.load(Relaxed) => "On.".to_owned(),
        Some(Ok(_)) => "Off while frame generation is on.".to_owned(),
    }
}

fn failed(what: &str, answer: HRESULT) {
    FAILED.store(true, Relaxed);
    ON.store(false, Relaxed);
    tracing::warn!("Anti-Lag 2 (LNX_ANTILAG): the driver failed {what} ({:#010x}): off for this run", answer.0);
}

/// The title's update thread is about to run a game tick and Reflex is not on:
/// the driver may hold it here. One load where nothing was asked for.
pub(crate) fn tick() {
    if !asked() || FAILED.load(Relaxed) {
        return;
    }
    let driver = DRIVER.get_or_init(|| {
        let found = card(crate::vendor::vendor(), crate::host::on_wine()).and_then(|()| Driver::find());
        match &found {
            Ok(_) => crate::stall::on_exit(at_exit),
            Err(why) => tracing::info!("Anti-Lag 2 (LNX_ANTILAG=1): off: {why}"),
        }
        found
    });
    let Ok(driver) = driver else { return };
    let want = crate::dlssfg::asked() == 0 && crate::dlssfg::generated_each() == 0;
    if want != ON.load(Relaxed) {
        let answer = driver.set(want);
        if answer.is_err() {
            return failed(if want { "to go on" } else { "to go off" }, answer);
        }
        ON.store(want, Relaxed);
        tracing::info!("Anti-Lag 2 (LNX_ANTILAG=1): {}", if want { "on" } else { "off while frame generation is on" });
    }
    if !want {
        return;
    }
    let before = Instant::now();
    let answer = {
        let _held = crate::stutters::reflex_sleep(); // `LNX_STUTTERS`: the same wait
        driver.call(std::ptr::null())
    };
    if answer.is_err() {
        // (Told off as well, should it still listen.)
        let _ = driver.set(false);
        return failed("the wait before a frame", answer);
    }
    let ns = before.elapsed().as_nanos() as u64;
    WAITS.fetch_add(1, Relaxed);
    WAITED_NS.fetch_add(ns, Relaxed);
    LONGEST_NS.fetch_max(ns, Relaxed);
}

fn at_exit() {
    let waits = WAITS.load(Relaxed);
    tracing::info!(
        "Anti-Lag 2 (LNX_ANTILAG=1), summary at exit: {waits} game ticks held, {:.2} ms on average, the longest {:.1} ms",
        WAITED_NS.load(Relaxed) as f64 / 1e6 / waits.max(1) as f64,
        LONGEST_NS.load(Relaxed) as f64 / 1e6,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_amds_cards_are_asked() {
        assert!(card(crate::vendor::AMD, false).is_ok());
        for (vendor, wine) in [(crate::vendor::NVIDIA, false), (crate::vendor::INTEL, false), (0, false), (crate::vendor::AMD, true)] {
            assert!(card(vendor, wine).is_err(), "{vendor:#x} {wine}");
        }
    }

    #[test]
    fn the_state_is_amds_first_version() {
        let (on, off) = (State::of(true), State::of(false));
        assert_eq!((on.size, on.version, on.mode, off.mode), (32, 1, 1, 2));
        assert_eq!(std::mem::offset_of!(State, control), 16);
        assert_eq!(std::mem::offset_of!(State, max_fps), 28);
        assert!(on.control.is_null() && on.control_len == 0 && on.max_fps == 0);
        assert_eq!(std::mem::offset_of!(Functions, update), 3 * size_of::<usize>());
    }

    /// An object of ours in the driver's place: what is called, in what order.
    #[test]
    fn the_object_is_called_by_its_fourth_function() {
        use std::sync::Mutex;
        static SEEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        unsafe extern "system" fn update(_: *mut c_void, state: *const State) -> HRESULT {
            // SAFETY: null or the caller's structure.
            SEEN.lock().unwrap().push(unsafe { state.as_ref() }.map_or(0, |s| s.mode));
            HRESULT(0)
        }
        let functions =
            Functions { _query_interface: std::ptr::null(), _add_ref: std::ptr::null(), _release: std::ptr::null(), update };
        let mut object: *const Functions = &functions;
        let driver = Driver(&mut object);
        assert!(driver.set(false).is_ok() && driver.set(true).is_ok() && driver.call(std::ptr::null()).is_ok());
        assert_eq!(*SEEN.lock().unwrap(), [2, 1, 0]);
    }

    #[test]
    fn nothing_is_said_where_nothing_was_asked() {
        if !asked() {
            tick();
            assert!(DRIVER.get().is_none() && status().is_empty());
        }
    }
}
