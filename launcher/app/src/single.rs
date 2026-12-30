//! One launcher window: starting it again shows the one already open.
//! `LNX_LAUNCHER_MANY=1`: as many as are started.

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::w;

/// Set for the copy an update starts, while the old one is still closing.
pub const AFTER_UPDATE: &str = "LNX_LAUNCHER_AFTER_UPDATE";

/// Calls `show` each time another launcher is started. Ends this process,
/// after asking the first one to show itself, if there is one already.
pub fn hold(show: impl Fn() + Send + 'static) {
    if std::env::var_os("LNX_LAUNCHER_MANY").is_some_and(|v| v == "1") {
        return;
    }
    // SAFETY: a fixed name; the handle is kept for as long as the process runs.
    let Ok(event) = (unsafe { CreateEventW(None, false, false, w!("Local\\LNX-xsp.launcher.show")) }) else { return };
    // SAFETY: read at once after the call above.
    let there = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if there && std::env::var_os(AFTER_UPDATE).is_none() {
        // SAFETY: the event just opened; this process may give the focus away.
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
        }
        std::process::exit(0);
    }
    let event = event.0 as usize;
    std::thread::spawn(move || {
        let event = windows::Win32::Foundation::HANDLE(event as *mut _);
        // SAFETY: the handle is never closed.
        while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
            show();
        }
    });
}
