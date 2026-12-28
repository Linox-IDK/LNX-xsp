//! The window: made, full screen or not, its messages and the cursor.

use super::*;

/// A visible top-level window of this process: the one the title made, if
/// it made one.
/// Whether `hwnd` still names a window (`IsWindow`).
pub(super) fn window_alive(hwnd: HWND) -> bool {
    // SAFETY: `IsWindow` takes any handle and only asks whether it is a window.
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

pub(super) fn title_window() -> Option<HWND> {
    extern "system" fn visit(hwnd: HWND, found: LPARAM) -> windows::core::BOOL {
        let mut process = 0;
        // SAFETY: a window handle from the enumeration; `found` is ours.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == windows::Win32::System::Threading::GetCurrentProcessId()
                && IsWindowVisible(hwnd).as_bool()
            {
                *(found.0 as *mut Option<HWND>) = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut found: Option<HWND> = None;
    // SAFETY: the callback only writes `found`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) };
    found
}

/// The client size of `hwnd` and the size of the monitor it is on, in that
/// monitor's pixels (asked as a per-monitor DPI-aware thread, as
/// [`shown_dpi`]).
pub(super) fn window_and_monitor(hwnd: HWND) -> (Option<(u32, u32)>, Option<(u32, u32)>) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    }
    /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
    const PER_MONITOR: isize = -4;
    // SAFETY: plain queries of a window of this process; the thread's
    // context is put back as it was.
    unsafe {
        let was = SetThreadDpiAwarenessContext(PER_MONITOR);
        let mut rect = RECT::default();
        let client = (GetClientRect(hwnd, &mut rect).is_ok() && rect.right > rect.left && rect.bottom > rect.top)
            .then(|| ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32));
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
            .as_bool()
            .then(|| {
                let r = info.rcMonitor;
                ((r.right - r.left) as u32, (r.bottom - r.top) as u32)
            });
        if was != 0 {
            SetThreadDpiAwarenessContext(was);
        }
        (client, monitor)
    }
}

/// The window the swap chain shows the picture in; 0 before there is one.
pub(super) static SHOWN_IN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The DPI of the monitor the picture's window is on, and the height of the
/// window's client area in that monitor's pixels: for the size of what the
/// layer draws over the picture (`crate::overlay`). Asked as a thread that
/// knows each monitor's DPI, whatever the process declared of itself (one
/// that declared nothing is told 96 and a client area scaled to match).
pub(crate) fn shown_dpi() -> Option<(u32, u32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: *mut std::ffi::c_void, kind: u32, x: *mut u32, y: *mut u32) -> i32;
    }
    /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
    const PER_MONITOR: isize = -4;
    /// `MDT_EFFECTIVE_DPI`.
    const EFFECTIVE: u32 = 0;
    let hwnd = HWND(SHOWN_IN.load(Ordering::Acquire) as *mut _);
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: plain queries of a window of this process; the thread's
    // context is put back as it was.
    unsafe {
        let was = SetThreadDpiAwarenessContext(PER_MONITOR);
        let (mut x, mut y) = (0u32, 0u32);
        let asked = GetDpiForMonitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0, EFFECTIVE, &mut x, &mut y);
        let mut client = RECT::default();
        let sized = GetClientRect(hwnd, &mut client);
        if was != 0 {
            SetThreadDpiAwarenessContext(was);
        }
        (asked >= 0 && y > 0 && sized.is_ok() && client.bottom > client.top).then(|| (y, (client.bottom - client.top) as u32))
    }
}

/// What the input side (`larp-hle` gameinput's mouse and keyboard) does
/// with a window message: `Some(result)` when it handled it (the procedure
/// returns that), `None` to go on.
pub type WindowInput = fn(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> Option<isize>;

pub(super) static WINDOW_INPUT: std::sync::OnceLock<WindowInput> = std::sync::OnceLock::new();

/// Sets the input side's handler of window messages, once.
pub fn on_window_input(f: WindowInput) {
    let _ = WINDOW_INPUT.set(f);
}

/// For the procedure of a window (the title's, through `larp-hle`, or
/// ours), after [`alt_enter`]: what the input side made of `message`.
pub fn window_input(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    WINDOW_INPUT.get().and_then(|f| f(hwnd, message, wparam, lparam))
}

/// A window of the given client size, owned by its own message thread.
pub(super) fn window(width: u32, height: u32) -> windows::core::Result<HWND> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("larp-window".into())
        .spawn(move || {
            let made = make_window(width, height);
            if let Ok(hwnd) = &made {
                larp_core::shortcuts::no_input_method(hwnd.0);
            }
            let ok = made.is_ok();
            let _ = sender.send(made.map(|h| h.0 as usize));
            if ok {
                pump();
            }
        })
        .map_err(|_| windows::core::Error::empty())?;
    let hwnd = receiver
        .recv()
        .map_err(|_| windows::core::Error::empty())??;
    Ok(HWND(hwnd as *mut _))
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if alt_enter(hwnd.0, message, wparam.0, lparam.0) {
        return LRESULT(0);
    }
    if let Some(handled) = window_input(hwnd.0, message, wparam.0, lparam.0) {
        return LRESULT(handled);
    }
    // SAFETY: the default handling for our window.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// For the procedure of a window (the title's, through `larp-hle`, or
/// ours), before anything else sees `message`: true if it is Alt+Enter in
/// the window the picture is shown in, which then goes no further. The key
/// switches that window between how it was and a borderless window over
/// its monitor ([`switch_borderless`]). The swap chain is not touched: its
/// buffers keep the title's size and stretch to the window, as they do to
/// a window of any size, so neither the copy into them nor frame
/// generation (made for the picture's size) is told anything.
pub fn alt_enter(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> bool {
    // GIMZZY: F2 frees the mouse pointer and shows it over the picture; F2 again leaves it to the window.
    if hwnd as usize == SHOWN_IN.load(Ordering::Acquire) {
        const VK_F2: usize = 0x71;
        if message == WM_KEYDOWN && wparam == VK_F2 {
            if lparam & (1 << 30) == 0 {
                toggle_free_cursor();
            }
            return true;
        }
        if message == WM_SETCURSOR && FREE_CURSOR.load(Ordering::Acquire) {
            show_arrow();
            return true;
        }
    }
    // GIMZZY: the menu's fullscreen setting, handed to the window's own thread.
    if message == fullscreen_message() && hwnd as usize == SHOWN_IN.load(Ordering::Acquire) {
        let is = WINDOWED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.hwnd == hwnd as usize);
        if is != (wparam != 0) {
            switch_borderless(HWND(hwnd));
        }
        return true;
    }
    if message == WM_ACTIVATE && hwnd as usize == SHOWN_IN.load(Ordering::Acquire) {
        let topmost = WINDOWED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|w| w.hwnd == hwnd as usize && w.topmost);
        if topmost {
            let active = (wparam & 0xFFFF) != WA_INACTIVE as usize;
            let z_after = if active { HWND_TOPMOST } else { HWND_NOTOPMOST };
            // SAFETY: the shown window on its own thread; Z-order update only.
            unsafe {
                let _ = SetWindowPos(
                    HWND(hwnd),
                    Some(z_after),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
        return false;
    }
    // Alt held: bit 29 of the key's flags.
    const ALT: isize = 1 << 29;
    // The key was already down: a repeat.
    const REPEAT: isize = 1 << 30;
    const VK_RETURN: usize = 0x0D;
    let enter = match message {
        WM_SYSKEYDOWN => wparam == VK_RETURN,
        // The character the key makes, which the default procedure would
        // turn into the window menu's key.
        WM_SYSCHAR => wparam == usize::from(b'\r'),
        _ => false,
    };
    if !enter || lparam & ALT == 0 || hwnd as usize != SHOWN_IN.load(Ordering::Acquire) {
        return false;
    }
    if message == WM_SYSKEYDOWN && lparam & REPEAT == 0 {
        switch_borderless(HWND(hwnd));
    }
    true
}

// GIMZZY: the mouse pointer, freed with F2.
pub(super) static FREE_CURSOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// GIMZZY: F2 has freed the mouse pointer: the title is to get nothing from the mouse.
pub fn cursor_free() -> bool {
    FREE_CURSOR.load(Ordering::Acquire)
}

pub(super) fn show_arrow() {
    // SAFETY: the system's own arrow, set for the pointer.
    unsafe {
        if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(arrow));
        }
    }
}

pub(super) fn toggle_free_cursor() {
    let free = !FREE_CURSOR.fetch_xor(true, Ordering::AcqRel);
    // SAFETY: plain calls on the window's own thread.
    unsafe {
        if free {
            let _ = ClipCursor(None);
            for _ in 0..16 {
                if ShowCursor(true) >= 0 {
                    break;
                }
            }
            show_arrow();
        } else {
            SetCursor(None);
        }
    }
    tracing::info!(free, "mouse pointer: F2");
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const std::ffi::c_void, size: u32) -> i32;
}

/// GIMZZY: the window's title bar black with white text (Windows 11; older systems ignore it).
pub(super) fn caption_colours(hwnd: isize) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    let (dark, black, white) = (1u32, 0x0000_0000u32, 0x00FF_FFFFu32);
    // SAFETY: plain attribute sets on our own window, values live through the calls.
    unsafe {
        let set = |attribute: u32, value: &u32| {
            DwmSetWindowAttribute(hwnd, attribute, (value as *const u32).cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
        set(DWMWA_CAPTION_COLOR, &black);
        set(DWMWA_BORDER_COLOR, &black);
        set(DWMWA_TEXT_COLOR, &white);
    }
}

// GIMZZY: fullscreen from the settings menu.
pub(super) static FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn fullscreen_message() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: registers a message name; the same number for the whole session.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("larp.gimzzy.fullscreen")) })
}

/// Asks for the picture's window to cover its monitor, or not. Before there
/// is a window the wish is kept and sent once there is one.
pub fn ask_fullscreen(on: bool) {
    FULLSCREEN.store(on, Ordering::Release);
    send_fullscreen();
}

pub(super) fn send_fullscreen() {
    let hwnd = SHOWN_IN.load(Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    let on = FULLSCREEN.load(Ordering::Acquire);
    tracing::info!(on, "fullscreen: asked of the window");
    // SAFETY: posts a number to the picture's window; no pointers.
    if let Err(e) = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), fullscreen_message(), WPARAM(usize::from(on)), LPARAM(0)) } {
        tracing::warn!("fullscreen: the window was not told: {e}");
    }
}

/// How a window was before [`switch_borderless`] made it cover its monitor.
pub(super) struct Windowed {
    pub(super) hwnd: usize,
    pub(super) style: isize,
    pub(super) ex_style: isize,
    pub(super) placement: WINDOWPLACEMENT,
    pub(super) topmost: bool,
}

// SAFETY: a window's handle as a number and plain values.
unsafe impl Send for Windowed {}

pub(super) static WINDOWED: Mutex<Option<Windowed>> = Mutex::new(None);

/// Makes `hwnd` a borderless window over the monitor it is on, or, if it
/// is one, puts back its frame, place and size. On the window's thread.
pub(super) fn switch_borderless(hwnd: HWND) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    // Not held while the window is moved: that sends it messages.
    let was = WINDOWED.lock().unwrap_or_else(|e| e.into_inner()).take();
    // SAFETY: our caller's window, on its own thread; plain calls on it.
    unsafe {
        if let Some(was) = was.filter(|w| w.hwnd == hwnd.0 as usize) {
            SetWindowLongPtrW(hwnd, GWL_STYLE, was.style);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, was.ex_style);
            let _ = SetWindowPlacement(hwnd, &was.placement);
            // The frame put back is drawn; also drop HWND_TOPMOST if composed borderless set it.
            let (after, flags) = if was.topmost {
                (Some(HWND_NOTOPMOST), SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED)
            } else {
                (None, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED)
            };
            let _ = SetWindowPos(hwnd, after, 0, 0, 0, 0, flags);
            tracing::debug!("Alt+Enter: the window is back as it was");
            return;
        }
        // GIMZZY: a maximized or minimized window is put to its normal place first, or the monitor-sized
        // window it becomes is the wrong size and the frame comes back wrong.
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowPlacement(hwnd, &mut placement).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool()
        {
            tracing::warn!("Alt+Enter: the window's place or its monitor is not known; the window stays as it is");
            return;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let frame = WS_OVERLAPPEDWINDOW.0 as isize;
        let edges = (WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE).0 as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !edges);
        let m = monitor.rcMonitor;
        // Only trim 1px off borderless height when the swap chain exceeds the monitor's
        // dimensions (or opted in via LARP_NO_TEARING=1 / LARP_BORDERLESS_COMPOSED=1),
        // keeping full monitor height for normal native-resolution / G-SYNC setups
        // (avoids Windows 11 taskbar auto-hide regressions). Opt out with LARP_BORDERLESS_EXACT=1.
        let env_on = |name: &str| {
            std::env::var(name)
                .ok()
                .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
        };
        let exact = env_on("LARP_BORDERLESS_EXACT");
        let avoid_direct_flip =
            !exact && (OVERSIZED_SWAPCHAIN.load(Ordering::Relaxed) || env_on("LARP_NO_TEARING") || env_on("LARP_BORDERLESS_COMPOSED"));
        let borderless_h = if avoid_direct_flip { (m.bottom - m.top).saturating_sub(1) } else { m.bottom - m.top };
        // When `borderless_h` is 1 px shorter than the monitor to stay in DWM Composed Flip,
        // Windows Shell does not treat the window as fullscreen and leaves the taskbar on top.
        // Promote to HWND_TOPMOST while active (cleared on WM_ACTIVATE WA_INACTIVE for Alt+Tab).
        let z_after = if avoid_direct_flip { HWND_TOPMOST } else { HWND_TOP };
        let _ = SetWindowPos(
            hwnd,
            Some(z_after),
            m.left,
            m.top,
            m.right - m.left,
            borderless_h,
            SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
        );
        *WINDOWED.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Windowed { hwnd: hwnd.0 as usize, style, ex_style, placement, topmost: avoid_direct_flip });
        tracing::debug!(
            left = m.left,
            top = m.top,
            width = m.right - m.left,
            height = m.bottom - m.top,
            "Alt+Enter: the window covers its monitor, without a frame"
        );
    }
}

pub(super) fn make_window(width: u32, height: u32) -> windows::core::Result<HWND> {
    const CLASS: PCWSTR = w!("larp");
    // SAFETY: registers our class once and creates a window of it.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        AdjustWindowRect(&mut rect, WS_OVERLAPPEDWINDOW, false)?;
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("LNX-xsp"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

pub(super) fn pump() {
    let mut message = MSG::default();
    // SAFETY: the standard message loop of this thread's window.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
