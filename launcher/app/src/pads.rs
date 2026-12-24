//! Whether a PlayStation controller with a light bar is connected, by USB or Bluetooth.

/// Sony's DualShock 4 (both models and the USB adapter), DualSense and DualSense Edge.
pub fn name(vendor: u32, product: u32) -> Option<&'static str> {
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
