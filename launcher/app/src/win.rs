//! The few things asked of Windows itself.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::core::{HSTRING, PCWSTR, w};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A program of Windows' own, by its whole path: no other of that name is run.
pub fn system(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(name)
}

pub fn powershell() -> PathBuf {
    system(r"WindowsPowerShell\v1.0\powershell.exe")
}

/// Runs a program with no window and waits for it.
pub fn quiet(program: &Path, args: &[&str], dir: Option<&Path>) -> io::Result<Output> {
    let mut c = Command::new(program);
    c.args(args).creation_flags(CREATE_NO_WINDOW).stdin(std::process::Stdio::null());
    if let Some(dir) = dir {
        c.current_dir(dir);
    }
    c.output()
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

/// Year, month, day, hour, minute, second here.
pub fn now() -> [u16; 6] {
    // SAFETY: no arguments.
    let t = unsafe { GetLocalTime() };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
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
