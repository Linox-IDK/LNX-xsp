//! Whether a PlayStation controller with a light bar is connected, by USB or Bluetooth.

/// Sony's DualShock 4 (both models and the USB adapter), DualSense and DualSense Edge.
pub fn name(vendor: u32, product: u32) -> Option<&'static str> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::pad_name(vendor, product).unwrap_or_else(|| name_in_rust(vendor, product))
}

pub(crate) fn name_in_rust(vendor: u32, product: u32) -> Option<&'static str> {
    match (vendor, product) {
        (0x054c, 0x05c4 | 0x09cc | 0x0ba0) => Some("DualShock 4"),
        (0x054c, 0x0ce6) => Some("DualSense"),
        (0x054c, 0x0df2) => Some("DualSense Edge"),
        _ => None,
    }
}

#[cfg(windows)]
pub fn connected() -> Option<&'static str> {
    use windows::Win32::UI::Input::{
        GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RID_DEVICE_INFO, RIDI_DEVICEINFO,
        RIM_TYPEHID,
    };
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0;
    // SAFETY: with no list, the call gives the number of devices.
    if unsafe { GetRawInputDeviceList(None, &mut count, size) } != 0 {
        return None;
    }
    let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize + 8];
    let mut room = list.len() as u32;
    // SAFETY: the list has room for `room` devices.
    let got = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut room, size) };
    if got == u32::MAX {
        return None;
    }
    list.iter().take(got as usize).filter(|d| d.dwType == RIM_TYPEHID).find_map(|d| {
        let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
        let mut size = info.cbSize;
        // SAFETY: a structure of the size given.
        let read = unsafe {
            GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some((&raw mut info).cast()), &mut size)
        };
        if read == u32::MAX {
            return None;
        }
        // SAFETY: the device is a HID one, so this is the member Windows filled.
        let hid = unsafe { info.Anonymous.hid };
        name(hid.dwVendorId, hid.dwProductId)
    })
}

#[cfg(not(windows))]
pub fn connected() -> Option<&'static str> {
    None
}

/// Shows a colour on the connected pads' light bars, through the game's own `SDL3.dll`, on one
/// thread that keeps the pads open. `None` lets them go, for the game.
#[cfg(windows)]
pub fn light(sdl: std::path::PathBuf, colour: Option<[u8; 3]>) {
    use std::sync::{Mutex, mpsc};
    type Order = (std::path::PathBuf, Option<[u8; 3]>);
    static ORDERS: Mutex<Option<mpsc::Sender<Order>>> = Mutex::new(None);
    let mut orders = ORDERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let sender = orders.get_or_insert_with(|| {
        let (sender, orders) = mpsc::channel::<Order>();
        std::thread::spawn(move || live::run(&orders));
        sender
    });
    let _ = sender.send((sdl, colour));
}

#[cfg(not(windows))]
pub fn light(_: std::path::PathBuf, _: Option<[u8; 3]>) {}

#[cfg(windows)]
mod live {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::Receiver;

    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, PCWSTR};

    /// `SDL_INIT_GAMEPAD`.
    const GAMEPAD: u32 = 0x2000;

    #[derive(Clone, Copy)]
    struct Sdl {
        init: unsafe extern "C" fn(u32) -> bool,
        quit: unsafe extern "C" fn(),
        update: unsafe extern "C" fn(),
        ids: unsafe extern "C" fn(*mut i32) -> *mut u32,
        free: unsafe extern "C" fn(*mut c_void),
        open: unsafe extern "C" fn(u32) -> *mut c_void,
        close: unsafe extern "C" fn(*mut c_void),
        vendor: unsafe extern "C" fn(*mut c_void) -> u16,
        led: unsafe extern "C" fn(*mut c_void, u8, u8, u8) -> bool,
    }

    fn load(path: &Path) -> Option<Sdl> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a path ending in zero.
        let dll: HMODULE = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.ok()?;
        macro_rules! get {
            ($name:literal) => {
                // SAFETY: SDL3's function of this name has the type of the field it fills.
                unsafe { std::mem::transmute(GetProcAddress(dll, PCSTR(concat!($name, "\0").as_ptr()))?) }
            };
        }
        Some(Sdl {
            init: get!("SDL_Init"),
            quit: get!("SDL_Quit"),
            update: get!("SDL_UpdateGamepads"),
            ids: get!("SDL_GetGamepads"),
            free: get!("SDL_free"),
            open: get!("SDL_OpenGamepad"),
            close: get!("SDL_CloseGamepad"),
            vendor: get!("SDL_GetGamepadVendor"),
            led: get!("SDL_SetGamepadLED"),
        })
    }

    pub(super) fn run(orders: &Receiver<(PathBuf, Option<[u8; 3]>)>) {
        let mut sdl = None;
        let mut started = false;
        let mut pads: Vec<(u32, *mut c_void)> = Vec::new();
        while let Ok(mut order) = orders.recv() {
            // While the colour is dragged, only the newest counts.
            while let Ok(newer) = orders.try_recv() {
                order = newer;
            }
            let (path, colour) = order;
            sdl = sdl.or_else(|| load(&path));
            let Some(api) = sdl else { continue };
            // SAFETY: SDL's calls, all on this thread; `pads` holds only open gamepads.
            unsafe {
                let Some([r, g, b]) = colour else {
                    pads.drain(..).for_each(|(_, pad)| (api.close)(pad));
                    if std::mem::take(&mut started) {
                        (api.quit)();
                    }
                    continue;
                };
                started = started || (api.init)(GAMEPAD);
                if !started {
                    continue;
                }
                (api.update)();
                let mut count = 0;
                let list = (api.ids)(&mut count);
                if list.is_null() {
                    continue;
                }
                let ids = std::slice::from_raw_parts(list, count.max(0) as usize);
                for &id in ids {
                    if !pads.iter().any(|p| p.0 == id) {
                        let pad = (api.open)(id);
                        if pad.is_null() {
                            continue;
                        }
                        if (api.vendor)(pad) == 0x054c {
                            pads.push((id, pad));
                        } else {
                            (api.close)(pad);
                        }
                    }
                }
                (api.free)(list.cast());
                for &(_, pad) in &pads {
                    (api.led)(pad, r, g, b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_pads_with_a_light_bar() {
        assert_eq!(super::name(0x054c, 0x09cc), Some("DualShock 4"));
        assert_eq!(super::name(0x054c, 0x0ce6), Some("DualSense"));
        assert_eq!(super::name(0x045e, 0x0b13), None);
        assert_eq!(super::name(0x054c, 0x0268), None);
    }
}
