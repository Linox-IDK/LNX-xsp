//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// Whether the title's photos are saved (`LNX_USUAL_PHOTOS`, on unless an off word).
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| lnx_core::switch::on_by_default("LNX_USUAL_PHOTOS"))
}

/// Where photos go.
fn folder() -> PathBuf {
    if let Some(asked) = std::env::var_os("LNX_USUAL_PHOTO_DIR").filter(|d| !d.is_empty()) {
        return asked.into();
    }
    pictures()
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Pictures")))
        .unwrap_or_else(|| ".".into())
        .join("Mandy")
}

/// The player's Pictures folder as Windows has it, wherever it was moved to.
fn pictures() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders");
    let value = wide("My Pictures");
    let mut text = vec![0u16; 1024];
    let mut bytes = (text.len() * 2) as u32;
    // SAFETY: names that end in 0, and a buffer of `bytes` bytes. (The value names other variables: read this way they come
    // back in their place.)
    let failed = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut bytes)
    };
    let len = text.iter().position(|&c| c == 0)?;
    (failed == 0 && len > 0).then(|| String::from_utf16_lossy(&text[..len]).into())
}
