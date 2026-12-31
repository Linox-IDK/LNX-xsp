//! LNX-xsp: AMD's Anti-Lag 2, what [`super::reflex`] is on NVIDIA's cards. The driver holds the engine's update thread just before a tick reads the pads,
//! until the card can soon take the frame that tick makes. Off by itself: the setting, or `LNX_NATIVE_ANTILAG=1`.
//!
//! The driver of the PC has it or has not; nothing of AMD's comes with us. A device on an AMD card has `amdxc64.dll` in the process, which gives the object
//! asked for here. The interface (its id, its one call, the 32 bytes that call takes) is as in AMD's public header of the Anti-Lag 2 SDK,
//! `ffx_antilag2_dx12.h` (MIT, AMD 2024); the code is that of LNX-legacy's (`crates/larp-gpu/src/antilag.rs`).
//!
//! It stays off, whatever is asked for: on a card that is not AMD's and under Wine, where the driver has no such object or refuses it, while Reflex runs,
//! while pictures are made between the engine's (the driver would have to be told of each present whether it shows one), and once a call failed.
//!
//! **Not tried on an AMD card.**
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{GUID, HRESULT, Interface};

const AMD: u32 = 0x1002;
/// `IAmdExtAntiLagApi`, an `IUnknown` with one call more.
const ANTI_LAG_API: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// The object's functions.
#[repr(C)]
struct Functions {
    _of_every_object: [*const c_void; 3],
    /// `UpdateAntiLagState`: with a [`State`], what is wanted; with null, the driver's wait before a frame's input is read.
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
    most_fps: u32,
}

const _: () = assert!(size_of::<State>() == 32);

/// The driver's object: asked for once and kept as long as the device, which is as long as the process.
struct Driver(*mut *const Functions);

// SAFETY: a driver object the engine's update thread alone calls; others only hand the reference on.
unsafe impl Send for Driver {}
// SAFETY: as above.
unsafe impl Sync for Driver {}

impl Driver {
    fn call(&self, state: *const State) -> HRESULT {
        // SAFETY: a live object of the interface its id names, whose fourth function takes null or a structure of the size and version it says.
        unsafe { ((**self.0).update)(self.0.cast(), state) }
    }

    fn set(&self, on: bool) -> HRESULT {
        self.call(&State { size: size_of::<State>() as u32, version: 1, mode: if on { 1 } else { 2 }, control: std::ptr::null(), control_len: 0, most_fps: 0 })
    }

    fn find() -> Result<Driver, String> {
        type Create = unsafe extern "C" fn(device: *mut c_void, id: *const GUID, object: *mut *mut c_void) -> HRESULT;
        let device = &super::card::get().ok_or("there is no device")?.device;
        // SAFETY: a module already in the process, or none.
        let module = unsafe { GetModuleHandleW(windows::core::w!("amdxc64.dll")) }.map_err(|_| "amdxc64.dll of AMD's driver is not in the process")?;
        // SAFETY: a loaded module and a terminated name.
        let create = unsafe { GetProcAddress(module, windows::core::s!("AmdExtD3DCreateInterface")) }.ok_or("the driver has no AmdExtD3DCreateInterface")?;
        // SAFETY: the export is of that signature.
        let create: Create = unsafe { std::mem::transmute(create) };
        let mut object = std::ptr::null_mut();
        // SAFETY: the live device, an id, and a pointer of ours.
        let made = unsafe { create(device.as_raw(), &ANTI_LAG_API, &mut object) };
        if made.is_err() || object.is_null() {
            return Err(format!("the driver does not offer it ({:#010x})", made.0));
        }
        let driver = Driver(object.cast());
        // (Off first, as AMD's own start does: a driver that refuses says so now.)
        let off = driver.set(false);
        if off.is_err() { Err(format!("the driver refused it ({:#010x})", off.0)) } else { Ok(driver) }
    }
}

/// Whether the player's card is AMD's, on Windows: the row is of no use elsewhere.
pub(crate) fn may_be() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    let Some((vendor, ..)) = super::figures::card_ids() else { return false };
    *IS.get_or_init(|| asked_of(vendor, crate::panels::on_wine()).is_ok())
}

/// Why a card is not asked, by its maker.
fn asked_of(vendor: u32, wine: bool) -> Result<(), &'static str> {
    match (vendor, wine) {
        (_, true) => Err("not under Wine"),
        (AMD, false) => Ok(()),
        _ => Err("the card is not AMD's"),
    }
}

static WANTED: AtomicBool = AtomicBool::new(false);
static DRIVER: OnceLock<Result<Driver, String>> = OnceLock::new();
/// The driver was told to hold ticks.
static ON: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
/// Ticks held, their microseconds and the longest, since the last line in the log.
static WAITS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// What the setting says, from the next tick on.
pub(crate) fn set(on: bool) {
    WANTED.store(on, Relaxed);
}

/// How it stands, for the menu's row.
pub(crate) fn status() -> Option<String> {
    WANTED.load(Relaxed).then(|| match DRIVER.get() {
        None => "waits for the first frame, and for Reflex to be off".to_owned(),
        Some(Err(why)) => format!("off: {why}"),
        Some(Ok(_)) if FAILED.load(Relaxed) => "off: the driver failed a call".to_owned(),
        Some(Ok(_)) if ON.load(Relaxed) => "on".to_owned(),
        Some(Ok(_)) => "off while frame generation is on".to_owned(),
    })
}

fn failed(what: &str, answer: HRESULT) {
    FAILED.store(true, Relaxed);
    ON.store(false, Relaxed);
    tracing::warn!("Anti-Lag 2 (LNX_NATIVE_ANTILAG): the driver failed {what} ({:#010x}): off for this run", answer.0);
}

/// The engine's update thread begins a tick, and whether nobody else holds it there (`alone`).
pub(super) fn tick(alone: bool) {
    let wanted = WANTED.load(Relaxed);
    if (!wanted && !ON.load(Relaxed)) || FAILED.load(Relaxed) {
        return;
    }
    let driver = DRIVER.get_or_init(|| {
        let vendor = super::figures::card_ids().map_or(0, |ids| ids.0);
        let found = asked_of(vendor, crate::panels::on_wine()).map_err(str::to_owned).and_then(|()| Driver::find());
        if let Err(why) = &found {
            tracing::info!("Anti-Lag 2 (LNX_NATIVE_ANTILAG=1): off: {why}");
        }
        found
    });
    let Ok(driver) = driver else { return };
    let on = wanted && alone && !super::generate::makes();
    if on != ON.load(Relaxed) {
        let answer = driver.set(on);
        if answer.is_err() {
            return failed(if on { "to go on" } else { "to go off" }, answer);
        }
        ON.store(on, Relaxed);
        tracing::info!("Anti-Lag 2 (LNX_NATIVE_ANTILAG): {}", if on { "on" } else if wanted { "off while Reflex or frame generation is on" } else { "off" });
    }
    if !on {
        return;
    }
    let before = Instant::now();
    let answer = driver.call(std::ptr::null());
    if answer.is_err() {
        // (Told off as well, should it still listen.)
        let _ = driver.set(false);
        return failed("the wait before a frame", answer);
    }
    let waited = before.elapsed().as_micros() as u64;
    WAITS[1].fetch_add(waited, Relaxed);
    WAITS[2].fetch_max(waited, Relaxed);
    if WAITS[0].fetch_add(1, Relaxed) + 1 >= 3600 {
        let [count, all, longest] = WAITS.each_ref().map(|of| of.swap(0, Relaxed));
        tracing::info!("Anti-Lag 2 (LNX_NATIVE_ANTILAG): {count} ticks held, {:.2} ms on average, the longest {:.1} ms", all as f64 / 1e3 / count as f64, longest as f64 / 1e3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_amds_cards_are_asked() {
        assert!(asked_of(AMD, false).is_ok());
        for (vendor, wine) in [(0x10de, false), (0x8086, false), (0, false), (AMD, true)] {
            assert!(asked_of(vendor, wine).is_err(), "{vendor:#x} {wine}");
        }
    }

    /// An object of ours in the driver's place: what is called, in what order, and the structure as AMD's first version has it.
    #[test]
    fn the_object_is_called_by_its_fourth_function() {
        use std::sync::Mutex;
        static SEEN: Mutex<Vec<[u32; 3]>> = Mutex::new(Vec::new());
        unsafe extern "system" fn update(_: *mut c_void, state: *const State) -> HRESULT {
            // SAFETY: null or the caller's structure.
            SEEN.lock().unwrap().push(unsafe { state.as_ref() }.map_or([0; 3], |s| [s.size, s.version, s.mode]));
            HRESULT(0)
        }
        assert_eq!([std::mem::offset_of!(State, control), std::mem::offset_of!(State, most_fps), std::mem::offset_of!(Functions, update)], [16, 28, 24]);
        let functions = Functions { _of_every_object: [std::ptr::null(); 3], update };
        let mut object: *const Functions = &functions;
        let driver = Driver(&mut object);
        assert!(driver.set(false).is_ok() && driver.set(true).is_ok() && driver.call(std::ptr::null()).is_ok());
        assert_eq!(*SEEN.lock().unwrap(), [[32, 1, 2], [32, 1, 1], [0; 3]]);
    }

    #[test]
    fn nothing_is_looked_for_where_nothing_is_wanted() {
        tick(true);
        assert!(DRIVER.get().is_none() && status().is_none());
    }
}
