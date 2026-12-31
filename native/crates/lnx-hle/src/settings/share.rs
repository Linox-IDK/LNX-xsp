//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The file the export writes, beside `settings.ini`.
pub(super) const FILE_NAME: &str = "lnx-settings-export.ini";

/// The format's name and version, in `[lnx-settings]`.
const FORMAT: &str = "lnx-settings";

const VERSION: u32 = 1;

/// A file larger than this is not a settings file.
const MAX_BYTES: u64 = 1 << 20;

const HEADER: &str = "lnx-settings";

const SETTINGS_SECTION: &str = "settings";

const MENU_SECTION: &str = "menu";

const CONTROLS_SECTION: &str = "controls";

/// Keys that are never exported and never imported besides the layer's own
/// (`LAYER_KEYS`: folders): the memory budgets, which depend on the machine's
/// card and memory.
const EXCLUDED: &[&str] = &["stream_budget", "card_budget"];

/// Whether `key` is machine-specific: by name, or by looking like a folder,
/// a path, a library or a device.
pub(super) fn excluded(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    LAYER_KEYS.contains(&k.as_str())
        || EXCLUDED.contains(&k.as_str())
        || k.ends_with("_dir")
        || k.ends_with("_id")
        || ["path", "folder", "dll", "device", "guid", "serial"].iter().any(|w| k.contains(w))
}

/// Whether `value` is a path (a drive, a UNC path or a slash).
fn looks_like_path(value: &str) -> bool {
    value.contains(":\\") || value.contains(":/") || value.starts_with("\\\\") || value.starts_with('/') || value.contains('\\')
}

/// One `key = value` of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) section: &'static str,
    pub(super) key: String,
    pub(super) value: String,
}

fn entry(section: &'static str, key: &str, value: impl Into<String>) -> Entry {
    Entry { section, key: key.to_owned(), value: value.into() }
}

/// Start options of the menu that are an action or what shows right now, not
/// a value the file keeps (the preset's two options are exported themselves).
fn not_kept(key: &str) -> bool {
    matches!(key, "graphics_preset")
}

/// The export's text.
pub(super) fn render(entries: &[Entry]) -> String {
    let mut out = String::from(
        "; Mandy settings export (F1 menu). Share this file and import it with\n\
         ; F1 > Import settings (Display tab).\n\
         ; Never in it: folders (pipeline cache), paths, DLLs, device names,\n\
         ; memory budgets. Unknown keys are ignored and invalid values skipped.\n\n",
    );
    out.push_str(&format!("[{HEADER}]\nformat = {FORMAT}\nversion = {VERSION}\n"));
    for section in [SETTINGS_SECTION, MENU_SECTION, CONTROLS_SECTION] {
        let mut any = false;
        for e in entries.iter().filter(|e| e.section == section) {
            if !any {
                out.push_str(&format!("\n[{section}]\n"));
                any = true;
            }
            out.push_str(&format!("{} = {}\n", e.key, e.value));
        }
    }
    out
}

/// A line of an import file: its number, section, key and value.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) number: usize,
    pub(super) section: String,
    pub(super) key: String,
    pub(super) value: String,
}

/// The lines of an import file, or why it is not a settings file.
pub(super) fn parse(text: &str) -> Result<Vec<Line>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut section = String::new();
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let t = raw.split([';', '#']).next().unwrap_or("").trim();
        if t.is_empty() {
            continue;
        }
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            lines.push(Line { number: i + 1, section: section.clone(), key: k.trim().to_ascii_lowercase(), value: v.trim().to_owned() });
        }
    }
    let header = |key: &str| lines.iter().rev().find(|l| l.section == HEADER && l.key == key).map(|l| l.value.as_str());
    let version = header("version")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|_| header("format").is_none_or(|f| f.eq_ignore_ascii_case(FORMAT)))
        .ok_or_else(|| "not a settings file made by the export (no [lnx-settings] version)".to_owned())?;
    if version == 0 || version > VERSION {
        return Err(format!("version {version} is not one this build reads (it reads up to {VERSION})"));
    }
    Ok(lines)
}

fn flag(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// The lines with a key that comes again later left out: of a key written
/// twice (a hand-edited file) the last line counts, whatever the section's
/// kind, so a value is applied and counted once.
fn last_line_wins(lines: &[Line]) -> Vec<&Line> {
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<&Line> = lines.iter().rev().filter(|l| seen.insert((l.section.as_str(), l.key.as_str()))).collect();
    kept.reverse();
    kept
}

/// `path` as an absolute path Explorer and the Shell take: made absolute
/// against the working folder (an empty one is the working folder itself),
/// slashes and `..` as the OS normalises them, and without the `\\?\` prefix.
pub(super) fn absolute_clean(path: &Path) -> PathBuf {
    let path = if path.as_os_str().is_empty() { Path::new(".") } else { path };
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    PathBuf::from(strip_verbatim(&abs.to_string_lossy()))
}

/// `text` without a verbatim prefix: `\\?\C:\x` is `C:\x`, `\\?\UNC\h\s` is `\\h\s`.
fn strip_verbatim(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.to_owned()
    }
}

/// `text` in at most `width` columns, its end kept (`...` before it).
fn shorten_tail(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n <= width {
        return text.to_owned();
    }
    let keep = width.saturating_sub(3);
    let tail: String = text.chars().skip(n - keep).collect();
    format!("...{tail}")
}

/// Selects `file` in Explorer, from a thread of its own (nothing waits).
#[cfg(windows)]
fn show_in_explorer(file: &Path) {
    use std::os::windows::process::CommandExt;
    let arg = format!("/select,\"{}\"", file.display());
    let _ = std::thread::Builder::new().name("lnx-show-export".into()).spawn(move || {
        // Explorer's exit code is 1 on success: only a failure to start counts.
        if let Err(e) = std::process::Command::new("explorer.exe").raw_arg(arg).spawn() {
            tracing::warn!("settings: explorer.exe did not open the export ({e})");
        }
    });
}

/// The open-file dialog's state: it runs on a thread of its own, so that the
/// title's and the renderer's threads never wait for it.
#[derive(Default)]
enum Dialog {
    #[default]
    Idle,
    Running,
    /// The file chosen, none if cancelled, or why not.
    Done(Result<Option<PathBuf>, String>),
}

static DIALOG: Mutex<Dialog> = Mutex::new(Dialog::Idle);

fn dialog() -> std::sync::MutexGuard<'static, Dialog> {
    DIALOG.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the dialog is open. The menu takes all input meanwhile.
pub(super) fn picking() -> bool {
    matches!(*dialog(), Dialog::Running)
}

/// The dialog's result, once, if it has ended.
pub(super) fn take_picked() -> Option<Result<Option<PathBuf>, String>> {
    let mut state = dialog();
    if matches!(*state, Dialog::Done(_)) {
        match std::mem::take(&mut *state) {
            Dialog::Done(result) => Some(result),
            _ => None,
        }
    } else {
        None
    }
}

/// Opens the dialog (in `start`'s folder) on its own thread. False if a
/// dialog is open already or the thread cannot start.
pub(super) fn start_picker(start: Option<PathBuf>) -> bool {
    {
        let mut state = dialog();
        if !matches!(*state, Dialog::Idle) {
            return false;
        }
        *state = Dialog::Running;
    }
    let owner = game_window();
    let spawned = std::thread::Builder::new().name("lnx-import-dialog".into()).spawn(move || {
        let result = std::panic::catch_unwind(|| pick_file(owner, start.as_deref()))
            .unwrap_or_else(|_| Err("the file dialog failed".to_owned()));
        *dialog() = Dialog::Done(result);
    });
    if spawned.is_err() {
        *dialog() = Dialog::Idle;
        return false;
    }
    true
}

/// The window a dialog of Windows' belongs to: the foreground window if it is ours (the
/// menu was just used in it), else none.
#[cfg(windows)]
pub(super) fn game_window() -> isize {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries; the handle is only passed on.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return 0;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() { hwnd as isize } else { 0 }
    }
}

/// The native open-file dialog (`IFileOpenDialog`): the `.ini` chosen, none
/// if cancelled.
#[cfg(windows)]
fn pick_file(owner: isize, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, PCWSTR, w};

    const ERROR_CANCELLED: u32 = 1223;
    // SAFETY: COM on a thread of its own, initialised and uninitialised here;
    // every interface is released before `CoUninitialize`.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if init.is_err() {
            return Err(format!("COM did not start ({init:?})"));
        }
        let result = (|| -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR)?;
            dialog.SetTitle(w!("Import F1 settings (.ini)"))?;
            let types = [
                COMDLG_FILTERSPEC { pszName: w!("Settings (*.ini)"), pszSpec: w!("*.ini") },
                COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
            ];
            dialog.SetFileTypes(&types)?;
            if let Some(start) = start {
                let wide: Vec<u16> = start.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None) {
                    let _ = dialog.SetFolder(&item);
                }
            }
            let parent = (owner != 0).then(|| HWND(owner as *mut core::ffi::c_void));
            if let Err(e) = dialog.Show(parent) {
                if e.code() == HRESULT::from_win32(ERROR_CANCELLED) {
                    return Ok(None);
                }
                return Err(e);
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
            Ok(Some(path))
        })();
        CoUninitialize();
        result.map_err(|e| e.to_string())
    }
}
