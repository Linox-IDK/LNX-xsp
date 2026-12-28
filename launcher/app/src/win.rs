//! The few things asked of the system itself. The game runs on Windows only;
//! on Linux the launcher's window and pages work, and what only Windows has
//! answers with nothing.

use std::io;
use std::path::Path;
use std::process::{Command, Output};

#[cfg(windows)]
pub use windows_side::*;
#[cfg(not(windows))]
pub use linux_side::*;

#[cfg(windows)]
mod windows_side {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WIN32_ERROR};
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW};
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemFirmwareTable, GlobalMemoryStatusEx, MEMORYSTATUSEX, RSMB};
    use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::{HSTRING, PCWSTR, w};

    /// The main screen's refresh rate in Hz, 0 where it is not known.
    pub fn refresh_rate() -> u32 {
        use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
        let mut mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        // SAFETY: the main screen, and a mode of ours with its size set.
        let found = unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool();
        // 0 and 1 stand for the hardware's own rate.
        if found && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 0 }
    }

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A program of Windows' own, by its whole path: no other of that name is run.
    pub fn system(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(name)
    }

    pub fn powershell() -> PathBuf {
        system(r"WindowsPowerShell\v1.0\powershell.exe")
    }

    /// Keeps a program started from here from opening a window of its own.
    pub fn no_window(c: &mut Command) {
        c.creation_flags(CREATE_NO_WINDOW);
    }

    /// A folder in its file window, a text file in the editor.
    pub fn open_path(path: &Path) -> io::Result<()> {
        Command::new(if path.is_dir() { "explorer.exe" } else { "notepad.exe" }).arg(path).spawn().map(drop)
    }

    /// A folder's window with the file picked out.
    pub fn show_file(file: &Path) {
        let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn();
    }

    /// A web page in the player's own browser.
    pub fn browse(url: &str) -> io::Result<()> {
        Command::new(system("rundll32.exe")).args(["url.dll,FileProtocolHandler", url]).spawn().map(drop)
    }

    /// Windows' own window of the page file's settings (System Properties,
    /// Advanced).
    pub fn memory_settings() -> Result<(), String> {
        Command::new(system("control.exe")).arg("sysdm.cpl,,3").spawn().map(drop).map_err(|e| e.to_string())
    }

    /// Runs a program as administrator, once the player says yes to Windows'
    /// question, and waits. `None`: they said no.
    pub fn elevated(program: &Path, args: &str) -> Result<Option<u32>, String> {
        let (file, args) = (HSTRING::from(program.as_os_str()), HSTRING::from(args));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            ..Default::default() // nShow 0: no window
        };
        // SAFETY: the strings outlive the call, and the process handle is closed here.
        unsafe {
            if let Err(e) = ShellExecuteExW(&mut info) {
                return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e.message()) };
            }
            if info.hProcess.is_invalid() {
                return Err("Windows did not say how it went".into());
            }
            WaitForSingleObject(info.hProcess, INFINITE);
            let mut code = 0;
            let got = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
            got.map(|()| Some(code)).map_err(|e| e.message())
        }
    }

    /// A text value of the registry.
    pub fn registry(root: HKEY, key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut text = [0u16; 1024];
        let mut size = size_of_val(&text) as u32;
        // SAFETY: the buffer is as large as said.
        let done = unsafe { RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
        done.is_ok().then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
    }

    pub fn machine(key: &str, name: &str) -> Option<String> {
        registry(HKEY_LOCAL_MACHINE, key, name)
    }

    /// Sets a text value, making the key if it is not there.
    pub fn set_registry(root: HKEY, key: &str, name: &str, value: &str) -> Result<(), String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: the value's size is given in bytes, its end mark included.
        let done: WIN32_ERROR = unsafe { RegSetKeyValueW(root, &key, &name, REG_SZ.0, Some(text.as_ptr().cast()), size_of_val(&text[..]) as u32) };
        done.ok().map_err(|e| e.message())
    }

    /// Free bytes on the drive of `path`, whose folder may not be there yet.
    pub fn free(path: &Path) -> Option<u64> {
        let dir = HSTRING::from(path.ancestors().find(|a| a.is_dir())?.as_os_str());
        let mut free = 0;
        // SAFETY: plain out pointer.
        unsafe { GetDiskFreeSpaceExW(&dir, Some(&mut free), None, None) }.ok().map(|()| free)
    }

    /// Memory of the PC and what may be used with the page file, in bytes.
    pub fn memory() -> (u64, u64) {
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: the size is set.
        let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
        (m.ullTotalPhys, m.ullTotalPageFile)
    }

    /// The RAM modules, as the firmware lists them.
    pub fn sticks() -> Option<crate::sticks::Sticks> {
        // SAFETY: without a buffer the call only says how long the table is.
        let long = unsafe { GetSystemFirmwareTable(RSMB, 0, None) } as usize;
        let mut all = vec![0u8; long];
        // SAFETY: the buffer's own length is passed with it.
        let got = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut all)) } as usize;
        // Windows puts 8 bytes of its own before the table.
        crate::sticks::sticks(all.get(8..got.min(long))?)
    }

    /// Year, month, day, hour, minute, second here.
    pub fn now() -> [u16; 6] {
        // SAFETY: no arguments.
        let t = unsafe { GetLocalTime() };
        [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
    }
}

#[cfg(not(windows))]
mod linux_side {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn refresh_rate() -> u32 {
        0
    }

    /// The system's program of this name, found on the PATH. Its `tar` cannot
    /// write a zip, so libarchive's does.
    pub fn system(name: &str) -> PathBuf {
        let name = name.strip_suffix(".exe").unwrap_or(name);
        PathBuf::from(if name == "tar" { "bsdtar" } else { name })
    }

    pub fn powershell() -> PathBuf {
        PathBuf::from("powershell.exe")
    }

    pub fn no_window(_: &mut Command) {}

    fn open(what: &std::ffi::OsStr) -> io::Result<()> {
        let mut child = Command::new("xdg-open").arg(what).spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    pub fn open_path(path: &Path) -> io::Result<()> {
        open(path.as_os_str())
    }

    pub fn show_file(file: &Path) {
        let _ = open(file.parent().unwrap_or(file).as_os_str());
    }

    pub fn browse(url: &str) -> io::Result<()> {
        open(url.as_ref())
    }

    pub fn memory_settings() -> Result<(), String> {
        Err("this only works on Windows".into())
    }

    pub fn elevated(_: &Path, _: &str) -> Result<Option<u32>, String> {
        Err("this only works on Windows".into())
    }

    /// There is no registry.
    pub fn machine(_: &str, _: &str) -> Option<String> {
        None
    }

    /// Free bytes on the drive of `path`, whose folder may not be there yet.
    pub fn free(path: &Path) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::ffi::CString::new(path.ancestors().find(|a| a.is_dir())?.as_os_str().as_bytes()).ok()?;
        // SAFETY: the name ends with a zero, and the record is filled before it is read.
        unsafe {
            let mut all: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(dir.as_ptr(), &mut all) == 0).then(|| all.f_bavail as u64 * all.f_frsize as u64)
        }
    }

    /// Memory of the PC and what may be used with the swap, in bytes.
    pub fn memory() -> (u64, u64) {
        let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let kb = |name: &str| {
            let line = text.lines().find_map(|l| l.strip_prefix(name));
            line.and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
        };
        (kb("MemTotal:"), kb("MemTotal:") + kb("SwapTotal:"))
    }

    /// The firmware's table is for administrators only here.
    pub fn sticks() -> Option<crate::sticks::Sticks> {
        None
    }

    /// Year, month, day, hour, minute, second here.
    pub fn now() -> [u16; 6] {
        // SAFETY: both records are the caller's own.
        let t = unsafe {
            let secs = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = std::mem::zeroed();
            libc::localtime_r(&secs, &mut t);
            t
        };
        [t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec].map(|n| n as u16)
    }
}

/// Runs a program with no window and waits for it.
pub fn quiet(program: &Path, args: &[&str], dir: Option<&Path>) -> io::Result<Output> {
    let mut c = Command::new(program);
    c.args(args).stdin(std::process::Stdio::null());
    no_window(&mut c);
    if let Some(dir) = dir {
        c.current_dir(dir);
    }
    c.output()
}

/// Days since 1970 of a date.
pub fn day(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub fn today() -> i64 {
    let [y, m, d, ..] = now();
    day(y.into(), m.into(), d.into())
}
