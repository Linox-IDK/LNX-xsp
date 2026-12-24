#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The launcher's window: its page's commands, over the logic in the library.

use lnx_launcher::card::{self, Card, Runtime};
use lnx_launcher::docs::{self, Switch, Text};
use lnx_launcher::install::Install;
use lnx_launcher::log::{self, Scrubber};
use lnx_launcher::model::{self, Category, Change, Files, SwitchChange};
use lnx_launcher::play::{self, Launch, SIZES, Shaders};
use lnx_launcher::presets::{self, Preset};
use lnx_launcher::store;
use serde::Serialize;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A start made from here.
#[derive(Clone, Default, Serialize)]
struct Run {
    going: bool,
    /// The last one's exit code, and what the start script said.
    code: Option<i32>,
    said: String,
}

struct App {
    root: Mutex<Option<PathBuf>>,
    run: Mutex<Run>,
    /// Held while files are written, so that two saves do not mix.
    writing: Mutex<()>,
}

static APP: LazyLock<App> = LazyLock::new(|| App { root: Mutex::new(find_root()), run: Mutex::default(), writing: Mutex::new(()) });

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

fn appdata() -> PathBuf {
    env_dir("APPDATA")
}

/// The launcher's own few files.
fn own_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("xsp.lnx.launcher")
}

fn argument(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.next().and_then(|_| args.next())
}

/// The package this program is in, else the one chosen last.
fn find_root() -> Option<PathBuf> {
    let is = |p: &Path| p.join("bin").join("launch.ps1").is_file();
    if let Some(root) = argument("--root").map(PathBuf::from) {
        return is(&root).then_some(root);
    }
    let exe = std::env::current_exe().ok()?;
    if let Some(root) = exe.ancestors().skip(1).take(3).find(|p| is(p)) {
        return Some(root.to_owned());
    }
    let last = fs::read_to_string(own_dir().join("root.txt")).ok().map(|t| PathBuf::from(t.trim()))?;
    is(&last).then_some(last)
}

fn install() -> Result<Install, String> {
    let root = APP.root.lock().unwrap().clone().ok_or("choose the package's folder first")?;
    Install::open(&root, &appdata())
}

/// Whether this package's game runs.
fn running(install: &Install) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows::core::PWSTR;
    let exe = play::exe(install).display().to_string();
    let mut found = false;
    // SAFETY: the snapshot and process handles are closed here; the buffers outlive the calls.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        while more && !found {
            let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..end]).eq_ignore_ascii_case("larp.exe")
                && let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID)
            {
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok() {
                    found = String::from_utf16_lossy(&path[..len as usize]).eq_ignore_ascii_case(&exe);
                }
                let _ = CloseHandle(p);
            }
            more = Process32NextW(all, &mut e).is_ok();
        }
        let _ = CloseHandle(all);
    }
    found
}

fn busy(install: &Install) -> bool {
    APP.run.lock().unwrap().going || running(install)
}

fn stamp() -> String {
    // SAFETY: no arguments.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// A file as text; one that is not there is empty.
fn read(path: &Path) -> Result<Text, String> {
    match fs::read(path) {
        Ok(bytes) => Text::decode(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Text::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

struct Paths {
    settings: Option<PathBuf>,
    options: PathBuf,
    env: PathBuf,
    choice: PathBuf,
    log: PathBuf,
}

fn paths(i: &Install) -> Paths {
    Paths {
        settings: i.settings_file(),
        options: i.root.join("options.ini"),
        env: i.root.join("bin").join("extra-env.txt"),
        choice: i.script.home.join("last-choice.txt"),
        log: i.script.home.join("logs").join("play.log"),
    }
}

fn card() -> &'static Card {
    static CARD: LazyLock<Card> = LazyLock::new(card::detect);
    &CARD
}

#[derive(Serialize)]
struct State {
    /// `None`: no package chosen yet, and nothing below means anything.
    root: Option<String>,
    page: Option<String>,
    credit: String,
    game: Option<String>,
    /// Why the game cannot start.
    game_problem: Option<String>,
    cache: Option<String>,
    settings_blocked: Option<String>,
    problem: Option<String>,
    safe: bool,
    card: Card,
    runtimes: Vec<Runtime>,
    last_start: Vec<String>,
    launch: Launch,
    sizes: &'static [&'static str],
    shaders: Shaders,
    categories: Vec<Category>,
    switches: Vec<Switch>,
    presets: Vec<Preset>,
}

#[tauri::command(async)]
fn state() -> State {
    let card = card().clone();
    let mut s = State {
        root: None,
        page: argument("--page"),
        credit: art_file("credit.txt").and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default().trim().into(),
        game: None,
        game_problem: None,
        cache: None,
        settings_blocked: None,
        problem: None,
        safe: false,
        runtimes: Vec::new(),
        last_start: Vec::new(),
        launch: Launch::default(),
        sizes: SIZES,
        shaders: Shaders::Cold,
        categories: Vec::new(),
        switches: Vec::new(),
        presets: presets::presets(&card),
        card,
    };
    let Ok(i) = install() else { return s };
    let p = paths(&i);
    let scrub = Scrubber::here();
    s.root = Some(i.root.display().to_string());
    s.game = i.game_dir().map(|d| d.display().to_string());
    s.game_problem = i.game().err();
    s.cache = i.cache().map(|c| c.display().to_string());
    s.settings_blocked = i.settings_blocked();
    s.safe = i.script.safe;
    s.runtimes = card::runtimes(&i.root.join("bin"), s.card.family);
    s.last_start = log::head(&p.log, 400).map(|h| log::runtime_lines(&scrub.clean(&h))).unwrap_or_default();
    s.launch = read(&p.choice).ok().and_then(|t| Launch::parse(&t.text)).unwrap_or_default();
    s.shaders = i.cache().map_or(Shaders::Cold, |c| play::shaders(&c, &play::exe(&i)));
    let file = |path: &Path, problem: &mut Option<String>| {
        read(path).map(|t| t.text).unwrap_or_else(|e| {
            *problem = Some(e);
            String::new()
        })
    };
    let files = Files {
        settings: p.settings.as_deref().map(|f| file(f, &mut s.problem)).unwrap_or_default(),
        options: file(&p.options, &mut s.problem),
        env: file(&p.env, &mut s.problem),
    };
    s.categories = model::view(&files, &i.script);
    s.switches = docs::switches(&files.env);
    s
}

/// A file of the picture folder beside the program: `wallpaper.jpg` (or
/// `.png`, `.webp`), and `credit.txt`, the line that says who made it. The
/// program has no picture of its own: without one it draws its background.
fn art_file(name: &str) -> Option<PathBuf> {
    let file = std::env::current_exe().ok()?.parent()?.join("launcher-art").join(name);
    file.is_file().then_some(file)
}

/// The picture; empty with none.
#[tauri::command(async)]
fn art() -> tauri::ipc::Response {
    let own = ["wallpaper.jpg", "wallpaper.png", "wallpaper.webp"].iter().find_map(|n| fs::read(art_file(n)?).ok());
    tauri::ipc::Response::new(own.unwrap_or_default())
}

#[tauri::command(async)]
fn save(changes: Vec<Change>, switches: Vec<SwitchChange>) -> Result<Option<String>, String> {
    let _one = APP.writing.lock().unwrap();
    let i = install()?;
    if busy(&i) {
        return Err("the game is running and keeps its own copy of the settings: close it, then save".into());
    }
    let p = paths(&i);
    let settings = p.settings.as_deref().map(read).transpose()?;
    let (options, env) = (read(&p.options)?, read(&p.env)?);
    let old = Files { settings: settings.clone().unwrap_or_default().text, options: options.text.clone(), env: env.text.clone() };
    let new = model::apply(&old, &changes, &switches, &i.script)?;
    let mut write = Vec::new();
    if new.settings != old.settings {
        if let Some(why) = i.settings_blocked() {
            return Err(why);
        }
        let path = p.settings.ok_or("choose the game's folder first: its settings are kept by the game's ID")?;
        write.push((path, Text { text: new.settings, ..settings.unwrap_or_default() }.encode()));
    }
    if new.options != old.options {
        write.push((p.options, Text { text: new.options, ..options }.encode()));
    }
    if new.env != old.env {
        write.push((p.env, Text { text: new.env, ..env }.encode()));
    }
    let made = store::commit(&i.script.home.join("launcher-backups"), &stamp(), &write)?;
    Ok(made.map(|d| d.display().to_string()))
}

#[tauri::command(async)]
fn set_launch(launch: Launch) -> Result<(), String> {
    if !SIZES.contains(&launch.size.as_str()) {
        return Err(format!("{} is not a size the game has", launch.size));
    }
    let _one = APP.writing.lock().unwrap();
    let file = paths(&install()?).choice;
    let before = read(&file)?;
    fs::create_dir_all(file.parent().unwrap()).and_then(|()| fs::write(&file, launch.line(&before.text) + "\r\n")).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn play_game(launch: Launch, safe: bool) -> Result<(), String> {
    let i = install()?;
    i.game()?;
    if i.cache().is_none() {
        return Err("choose where the shader cache goes first".into());
    }
    let args = play::arguments(&i, &launch, safe)?;
    let mut run = APP.run.lock().unwrap();
    if run.going || running(&i) {
        return Err("the game is running already".into());
    }
    // To a file, not a pipe: the game goes on when the launcher is closed.
    let said = own_dir().join("last-start.txt");
    let out = fs::create_dir_all(own_dir()).and_then(|()| fs::File::create(&said)).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(env_dir("SystemRoot").join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(args)
        .current_dir(&i.root)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("could not start PowerShell: {e}"))?;
    *run = Run { going: true, code: None, said: String::new() };
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let said = log::tail(&said, 14, 16 * 1024).unwrap_or_default();
        *APP.run.lock().unwrap() = Run { going: false, code, said: Scrubber::here().clean(&said) };
    });
    Ok(())
}

#[derive(Serialize)]
struct Status {
    running: bool,
    /// Shaders still being built, while it runs.
    left: Option<u32>,
    run: Run,
}

#[tauri::command(async)]
fn status() -> Option<Status> {
    let i = install().ok()?;
    let up = running(&i);
    let left = up.then(|| log::tail(&paths(&i).log, 4000, 512 * 1024).ok()).flatten().and_then(|t| play::pipelines_left(&t));
    let run = APP.run.lock().unwrap().clone();
    Some(Status { running: up || run.going, left, run })
}

#[derive(Serialize)]
struct Log {
    text: String,
    size: u64,
}

/// The log's end, or for `whole` its first lines too: what a report needs.
#[tauri::command(async)]
fn read_log(whole: bool) -> Result<Log, String> {
    let file = paths(&install()?).log;
    let size = fs::metadata(&file).map_err(|_| "no log yet: the first start writes it")?.len();
    let said = |e: std::io::Error| e.to_string();
    let mut text = log::tail(&file, if whole { 3000 } else { 600 }, 2 * 1024 * 1024).map_err(said)?;
    if whole && size > text.len() as u64 {
        text = format!("{}\n[...]\n{text}", log::head(&file, 120).map_err(said)?);
    }
    Ok(Log { text: Scrubber::here().clean(&text), size })
}

/// The whole log without names, in a file beside it.
#[tauri::command(async)]
fn clean_log() -> Result<String, String> {
    let file = paths(&install()?).log;
    let bytes = fs::read(&file).map_err(|_| "no log yet: the first start writes it")?;
    let to = file.with_file_name("play-clean.log");
    fs::write(&to, Scrubber::here().clean(&String::from_utf8_lossy(&bytes))).map_err(|e| e.to_string())?;
    let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", to.display())).spawn();
    Ok("play-clean.log".into())
}

#[tauri::command(async)]
fn open(what: String) -> Result<(), String> {
    let i = install()?;
    let p = paths(&i);
    let folder = match what.as_str() {
        "package" => Some(i.root.clone()),
        "game" => i.game_dir(),
        "cache" => i.cache(),
        "saves" => p.settings.as_deref().and_then(Path::parent).map(Path::to_owned),
        "logs" => p.log.parent().map(Path::to_owned),
        "copies" => Some(i.script.home.join("launcher-backups")),
        "options" => Some(p.options),
        "keys" => Some(i.root.join("bin").join("bindings.ini")),
        _ => None,
    };
    let path = folder.filter(|f| f.exists()).ok_or("it is not there yet")?;
    let mut open = Command::new(if path.is_dir() { "explorer.exe" } else { "notepad.exe" });
    open.arg(path).spawn().map(drop).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn choose_package() -> Result<bool, String> {
    let Some(dir) = rfd::FileDialog::new().set_title("The package's folder (the one with play.cmd)").pick_folder() else { return Ok(false) };
    Install::open(&dir, &appdata())?;
    let _ = fs::create_dir_all(own_dir()).and_then(|()| fs::write(own_dir().join("root.txt"), dir.display().to_string()));
    *APP.root.lock().unwrap() = Some(dir);
    Ok(true)
}

#[tauri::command(async)]
fn choose_game() -> Result<bool, String> {
    let i = install()?;
    let mut ask = rfd::FileDialog::new().set_title("The game's folder (the one with MicrosoftGame.config)");
    if let Some(dir) = i.game_dir().filter(|d| d.is_dir()) {
        ask = ask.set_directory(dir);
    }
    let Some(dir) = ask.pick_folder() else { return Ok(false) };
    Install::check_game_dir(&dir)?;
    let _one = APP.writing.lock().unwrap();
    // With a byte order mark: PowerShell reads a file without one as ANSI.
    let line = format!("\u{FEFF}{}\r\n", dir.display()).into_bytes();
    store::commit(&i.script.home.join("launcher-backups"), &stamp(), &[(i.root.join("game-dir.txt"), line)])?;
    Ok(true)
}

/// The first choice of the shader cache's folder, as launch.ps1 would ask
/// for it. One already chosen is not changed here: change-cache.cmd moves it.
#[tauri::command(async)]
fn choose_cache(here: bool) -> Result<bool, String> {
    let i = install()?;
    if i.cache().is_some() {
        return Err("the shader cache has its folder already: change-cache.cmd moves it".into());
    }
    let line = if here {
        "default".to_owned()
    } else {
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the shader cache (several GB)").pick_folder() else { return Ok(false) };
        // As launch.ps1 does, so that the cache is not spread over a folder with other things.
        dir.join("GimzzyLarpCache").display().to_string()
    };
    let _one = APP.writing.lock().unwrap();
    let file = i.script.cache_pick;
    fs::create_dir_all(file.parent().unwrap()).and_then(|()| fs::write(file, format!("\u{FEFF}{line}\r\n"))).map_err(|e| e.to_string())?;
    Ok(true)
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            state, art, save, set_launch, play_game, status, read_log, clean_log, open, choose_package, choose_game, choose_cache
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be made (is the WebView2 runtime installed?)");
}
