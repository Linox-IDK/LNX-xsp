#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The launcher's window: its page's commands, over the logic in the library.

use larp_game::settings::groups::{MOST_USED, Place};
use lnx_launcher::cache::{self, Kind, Plan, Progress};
use lnx_launcher::card::{self, Card, Runtime};
use lnx_launcher::check::{self, Finding};
use lnx_launcher::crash::{self, Reason};
use lnx_launcher::docs::{self, Switch, Text};
use lnx_launcher::install::Install;
#[cfg(windows)]
mod single;
use lnx_launcher::keys::{self, Action, Tune};
use lnx_launcher::log::{self, Fact, Scrubber};
use lnx_launcher::model::{self, Category, Change, Files, SwitchChange};
use lnx_launcher::mods::{self, Mods};
use lnx_launcher::photos::{self, Photos};
use lnx_launcher::play::{self, How, Launch, Outlook, SIZES, Shaders};
use lnx_launcher::presets::{self, Preset};
use lnx_launcher::pcinfo;
use lnx_launcher::report::{self, Report};
use lnx_launcher::saves;
use lnx_launcher::warn::{self, Warning};
use lnx_launcher::win;
use lnx_launcher::{nvidia, share, store, ultrawide, update};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, LazyLock, Mutex};

/// A start made from here.
#[derive(Clone, Default, Serialize)]
struct Run {
    going: bool,
    /// The last one's exit code, and what the start script said.
    code: Option<i32>,
    said: String,
    /// Why it stopped, in words, where it ended badly.
    reason: Option<Reason>,
}

/// A move of the shader cache.
#[derive(Clone, Default)]
struct Job {
    progress: Arc<Progress>,
    going: bool,
    /// How it ended.
    ended: Option<Result<String, String>>,
}

/// A newer release that was found, and whether it is being put in.
#[derive(Default)]
struct Newer {
    release: Option<update::Release>,
    going: bool,
}

struct App {
    newer: Mutex<Newer>,
    root: Mutex<Option<PathBuf>>,
    run: Mutex<Run>,
    job: Mutex<Job>,
    /// The report made last, not sent yet.
    report: Mutex<Option<Report>>,
    /// Held while files are written, so that two saves do not mix.
    writing: Mutex<()>,
}

static APP: LazyLock<App> = LazyLock::new(|| App { newer: Mutex::default(), root: Mutex::new(find_root()), run: Mutex::default(), job: Mutex::default(), report: Mutex::default(), writing: Mutex::new(()) });

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

/// The player's own folder.
fn home() -> PathBuf {
    env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// `%APPDATA%`; on Linux, the folder its programs keep their settings in.
fn appdata() -> PathBuf {
    if cfg!(windows) {
        return env_dir("APPDATA");
    }
    Some(env_dir("XDG_CONFIG_HOME")).filter(|d| d.is_absolute()).unwrap_or_else(|| home().join(".config"))
}

/// The launcher's own few files.
fn own_dir() -> PathBuf {
    let local = if cfg!(windows) {
        env_dir("LOCALAPPDATA")
    } else {
        Some(env_dir("XDG_DATA_HOME")).filter(|d| d.is_absolute()).unwrap_or_else(|| home().join(".local").join("share"))
    };
    local.join("xsp.lnx.launcher")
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

/// Whether this package's game runs: it cannot on Linux.
#[cfg(not(windows))]
fn running(_: &Install) -> bool {
    false
}

/// Whether this package's game runs.
#[cfg(windows)]
fn running(install: &Install) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows::core::PWSTR;
    // Either name: an older package's program, or one put beside it.
    let ours = play::PROGRAMS.map(|n| install.root.join("bin").join(n).display().to_string());
    let mut found = false;
    // SAFETY: the snapshot and process handles are closed here; the buffers outlive the calls.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        while more && !found {
            let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..end]);
            if play::PROGRAMS.iter().any(|n| name.eq_ignore_ascii_case(n))
                && let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID)
            {
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok() {
                    let path = String::from_utf16_lossy(&path[..len as usize]);
                    found = ours.iter().any(|o| path.eq_ignore_ascii_case(o));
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

/// Why files the game uses cannot be changed now.
fn in_use(install: &Install) -> Result<(), String> {
    if busy(install) {
        return Err("the game is running: close it first".into());
    }
    if APP.newer.lock().unwrap().going {
        return Err("an update is being put in: wait for it".into());
    }
    if APP.job.lock().unwrap().going { Err("the shader cache is being moved: wait for it".into()) } else { Ok(()) }
}

fn stamp() -> String {
    let [y, mo, d, h, mi, s] = win::now();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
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
    keys: PathBuf,
    log: PathBuf,
}

fn paths(i: &Install) -> Paths {
    Paths {
        settings: i.settings_file(),
        options: i.root.join("options.ini"),
        env: i.root.join("bin").join("extra-env.txt"),
        keys: i.root.join("bin").join("bindings.ini"),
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
    /// The places of the settings, each a name and its accent, and the options most players change.
    places: Vec<(&'static str, &'static str)>,
    most_used: &'static [&'static str],
    categories: Vec<Category>,
    switches: Vec<Switch>,
    presets: Vec<Preset>,
    /// Whether `lnx_blood.dll` is in use (the header says so).
    blood: bool,
    keys: Vec<Action>,
    tunes: Vec<Tune>,
    /// The same as shipped, to go back to.
    first_keys: (Vec<Action>, Vec<Tune>),
    key_names: &'static [(&'static str, u8)],
    wide: Wide,
    mods: Mods,
    /// This package has an address for reports.
    can_send: bool,
    driver: Option<String>,
    /// Started from inside a zip that is not unpacked.
    zipped: bool,
    /// Whether the game can be started from here: on Windows only.
    can_play: bool,
}

/// The ultrawide mod.
#[derive(Default, Serialize)]
struct Wide {
    there: bool,
    other: bool,
}

/// Windows unpacks only the program that is clicked, into its temporary folder.
fn zipped() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.starts_with(std::env::temp_dir()))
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
        places: Place::ALL.iter().map(|p| (p.name(), p.kanji())).collect(),
        most_used: MOST_USED,
        categories: Vec::new(),
        switches: Vec::new(),
        presets: presets::presets(&card),
        blood: lnx_launcher::blood::on(),
        card,
        keys: Vec::new(),
        tunes: Vec::new(),
        first_keys: (keys::actions(keys::SHIPPED), keys::tunes(keys::SHIPPED)),
        key_names: keys::NAMES,
        wide: Wide::default(),
        mods: Mods::default(),
        can_send: false,
        driver: check::driver_advice(&check::drivers()),
        zipped: zipped(),
        can_play: cfg!(windows),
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
    s.last_start = log::head(&log::live(&p.log), 400).map(|h| log::runtime_lines(&scrub.clean(&h))).unwrap_or_default();
    s.launch = read(&p.choice).ok().and_then(|t| Launch::parse(&t.text)).unwrap_or_default();
    s.shaders = outlook(&i).shaders;
    let bin = i.root.join("bin");
    s.wide = Wide { there: ultrawide::there(&bin), other: ultrawide::other(&bin) };
    s.can_send = report::address(&bin).is_some();
    s.mods = mods::look(&bin, &read(&mods::settings(&bin)).unwrap_or_default().text);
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
    let bound = file(&p.keys, &mut s.problem);
    (s.keys, s.tunes) = (keys::actions(&bound), keys::tunes(&bound));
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
fn save(changes: Vec<Change>, switches: Vec<SwitchChange>, bound: Vec<Change>, mods: Vec<Change>) -> Result<Option<String>, String> {
    let _one = APP.writing.lock().unwrap();
    write(&install()?, &changes, &switches, &bound, &mods)
}

fn write(i: &Install, changes: &[Change], switches: &[SwitchChange], bound: &[Change], mods: &[Change]) -> Result<Option<String>, String> {
    if busy(i) {
        return Err("the game is running and keeps its own copy of the settings: close it, then save".into());
    }
    let p = paths(i);
    let settings = p.settings.as_deref().map(read).transpose()?;
    let (options, env) = (read(&p.options)?, read(&p.env)?);
    let old = Files { settings: settings.clone().unwrap_or_default().text, options: options.text.clone(), env: env.text.clone() };
    let new = model::apply(&old, changes, switches, &i.script)?;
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
    if !bound.is_empty() {
        let mut file = read(&p.keys)?;
        if file == Text::default() {
            file = Text { text: keys::SHIPPED.replace("\r\n", "\n"), crlf: true, ..file };
        }
        file.text = keys::set(&file.text, bound)?;
        write.push((p.keys, file.encode()));
    }
    if !mods.is_empty() {
        let bin = i.root.join("bin");
        let path = mods::settings(&bin);
        let file = read(&path)?;
        let text = mods::set(&file.text, mods, &mods::look(&bin, &file.text))?;
        write.push((path, Text { text, ..file }.encode()));
    }
    let made = store::commit(&i.script.home.join("launcher-backups"), &stamp(), &write)?;
    Ok(made.map(|d| d.display().to_string()))
}

/// The PlayStation controller that is connected now, by name.
#[tauri::command(async)]
fn playstation_pad() -> Option<&'static str> {
    lnx_launcher::pads::connected()
}

/// Shows a colour on the pad now (`RRGGBB`); anything else lets the pad go.
#[tauri::command(async)]
fn pad_light(colour: String) {
    let Ok(i) = install() else { return };
    let rgb = u32::from_str_radix(&colour, 16).ok().filter(|_| colour.len() == 6);
    let rgb = rgb.map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    lnx_launcher::pads::light(i.root.join("bin").join("SDL3.dll"), rgb);
}

#[tauri::command(async)]
fn set_launch(launch: Launch) -> Result<(), String> {
    if !SIZES.contains(&launch.size.as_str()) {
        return Err(format!("{} is not a size the game has", launch.size));
    }
    let _one = APP.writing.lock().unwrap();
    let file = paths(&install()?).choice;
    fs::create_dir_all(file.parent().unwrap()).and_then(|()| fs::write(&file, launch.line() + "\r\n")).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn play_game(launch: Launch, how: How) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("the game starts on Windows only".into());
    }
    if APP.newer.lock().unwrap().going {
        return Err("an update is being put in: wait for it".into());
    }
    // The game takes the pad from here.
    pad_light(String::new());
    let i = install()?;
    i.game()?;
    if i.cache().is_none() {
        return Err("choose where the shader cache goes first".into());
    }
    let args = play::arguments(&i, &launch, how)?;
    let mut run = APP.run.lock().unwrap();
    if run.going || running(&i) {
        return Err("the game is running already".into());
    }
    if APP.job.lock().unwrap().going {
        return Err("the shader cache is being moved: wait for it".into());
    }
    ultrawide::apply(&i.root.join("bin"), launch.wide && how != How::Safe)?;
    // To a file, not a pipe: the game goes on when the launcher is closed.
    let said = own_dir().join("last-start.txt");
    let out = fs::create_dir_all(own_dir()).and_then(|()| fs::File::create(&said)).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut start = Command::new(win::powershell());
    win::no_window(&mut start);
    let play_log = paths(&i).log;
    let mut child = start
        .args(args)
        .current_dir(&i.root)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("could not start PowerShell: {e}"))?;
    *run = Run { going: true, code: None, said: String::new(), reason: None };
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let said = log::tail(&said, 14, 16 * 1024).unwrap_or_default();
        let end = log::tail(&play_log, 400, 256 * 1024).unwrap_or_default();
        let reason = code.and_then(|c| crash::explain(Some(c), &end, &said));
        *APP.run.lock().unwrap() = Run { going: false, code, said: Scrubber::here().clean(&said), reason };
    });
    Ok(())
}

#[derive(Serialize)]
struct Status {
    running: bool,
    /// Shaders still being built, while it runs.
    left: Option<u32>,
    minutes: Option<u32>,
    run: Run,
    job: Option<JobStatus>,
}

#[derive(Serialize)]
struct JobStatus {
    going: bool,
    /// 1 copying and checking, 2 removing the old files.
    step: u8,
    done: u64,
    total: u64,
    good: bool,
    said: String,
}

fn job_status() -> Option<JobStatus> {
    let job = APP.job.lock().unwrap().clone();
    let p = &job.progress;
    (job.going || job.ended.is_some()).then(|| JobStatus {
        going: job.going,
        step: p.step.load(Relaxed),
        done: p.done.load(Relaxed),
        total: p.total.load(Relaxed),
        good: matches!(job.ended, Some(Ok(_))),
        said: job.ended.map(|e| e.unwrap_or_else(|e| e)).unwrap_or_default(),
    })
}

#[tauri::command(async)]
fn status() -> Option<Status> {
    let i = install().ok()?;
    let up = running(&i);
    let tail = up.then(|| log::tail(&log::live(&paths(&i).log), 4000, 512 * 1024).ok()).flatten().unwrap_or_default();
    let run = APP.run.lock().unwrap().clone();
    Some(Status { running: up || run.going, left: play::pipelines_left(&tail), minutes: play::minutes_left(&tail), run, job: job_status() })
}

fn outlook(i: &Install) -> Outlook {
    let none = || Outlook { shaders: Shaders::Cold, why: "Choose where the shader cache goes first.".into(), switches: Vec::new() };
    i.cache().map_or_else(none, |c| play::outlook(&c, &play::exe(i), &paths(i).env, &i.script.home.join("shader-switches.last")))
}

#[tauri::command(async)]
fn shader_outlook() -> Result<Outlook, String> {
    Ok(outlook(&install()?))
}

// ---- Logs ----

#[derive(Serialize)]
struct Log {
    text: String,
    size: u64,
}

/// The logs there are: this run's, those before it, and the crashes'.
#[tauri::command(async)]
fn logs() -> Result<Vec<String>, String> {
    let dir = install()?.script.home.join("logs");
    let mut all = vec!["play.log".to_owned()];
    for kind in ["previous", "crashes"] {
        all.extend(log::newest(&dir.join(kind), 10).into_iter().map(|n| format!("{kind}/{n}")));
    }
    Ok(all)
}

/// The file of a name [`logs`] gives.
fn log_file(i: &Install, which: &str) -> Result<PathBuf, String> {
    let name = which.rsplit('/').next().unwrap_or(which);
    let plain = name.ends_with(".log") && !name.contains(['\\', ':']);
    let dir = i.script.home.join("logs");
    match which.split_once('/') {
        None if plain => Ok(log::live(&dir.join(name))),
        Some((kind @ ("previous" | "crashes"), _)) if plain => Ok(dir.join(kind).join(name)),
        _ => Err("there is no such log".into()),
    }
}

/// The log's end, or for `whole` its first lines too: what a report needs.
#[tauri::command(async)]
fn read_log(which: String, whole: bool) -> Result<Log, String> {
    let file = log_file(&install()?, &which)?;
    let size = fs::metadata(&file).map_err(|_| "no log yet: the first start writes it")?.len();
    let said = |e: std::io::Error| e.to_string();
    let mut text = log::tail(&file, if whole { 3000 } else { 600 }, 2 * 1024 * 1024).map_err(said)?;
    if whole && size > text.len() as u64 {
        text = format!("{}\n[...]\n{text}", log::head(&file, 120).map_err(said)?);
    }
    Ok(Log { text: Scrubber::here().clean(&text), size })
}

/// The whole log without names, in a file beside play.log.
#[tauri::command(async)]
fn clean_log(which: String) -> Result<String, String> {
    let i = install()?;
    let bytes = fs::read(log_file(&i, &which)?).map_err(|_| "no log yet: the first start writes it")?;
    let to = paths(&i).log.with_file_name("play-clean.log");
    fs::write(&to, Scrubber::here().clean(&String::from_utf8_lossy(&bytes))).map_err(|e| e.to_string())?;
    show(&to);
    Ok("play-clean.log".into())
}

/// The run of a log in a few lines.
#[tauri::command(async)]
fn last_run(which: String) -> Result<Vec<Fact>, String> {
    // As much as a long run writes, and no more of a detailed one.
    let text = log::tail(&log_file(&install()?, &which)?, usize::MAX, 64 << 20).map_err(|_| "no log yet: the first start writes it")?;
    let mut facts = log::summary(&text);
    // The number is in a crash log's name, or known from the start just made.
    let run = APP.run.lock().unwrap().clone();
    let code = crash::code_of_log(&which).or(if which == "play.log" && !run.going { run.code } else { None });
    let lines: Vec<&str> = text.lines().collect();
    let end = lines[lines.len().saturating_sub(400)..].join("\n");
    let said = if which == "play.log" { run.said.as_str() } else { "" };
    if let Some(r) = crash::explain(code, &end, said) {
        facts.insert(0, ("What happened", format!("{} {}", r.title, r.todo), true));
    }
    Ok(facts)
}

/// A folder's window with the file picked out.
fn show(file: &Path) {
    win::show_file(file);
}

#[tauri::command(async)]
fn open(what: String) -> Result<(), String> {
    let i = install()?;
    let p = paths(&i);
    let home = &i.script.home;
    let folder = match what.as_str() {
        "package" => Some(i.root.clone()),
        "game" => i.game_dir(),
        "cache" => i.cache(),
        "saves" => p.settings.as_deref().and_then(Path::parent).map(Path::to_owned),
        "backups" => Some(home.join("save-backups")),
        "logs" => p.log.parent().map(Path::to_owned),
        "copies" => Some(home.join("launcher-backups")),
        "options" => Some(p.options),
        "keys" => Some(p.keys),
        "wide" => Some(i.root.join("bin").join("uw-options.ini")),
        "mods" => Some(mods::folder(&i.root.join("bin"))).filter(|f| f.exists()).or(Some(i.root.join("bin"))),
        "report" => APP.report.lock().unwrap().as_ref().map(|r| r.dir.clone()),
        _ => None,
    };
    let path = folder.filter(|f| f.exists()).ok_or("it is not there yet")?;
    win::open_path(&path).map_err(|e| e.to_string())
}

const WEBVIEW: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// A page in the player's own browser: only these.
#[tauri::command(async)]
fn open_page(what: String) -> Result<(), String> {
    let url = match what.as_str() {
        "driver" => "https://www.nvidia.com/en-us/drivers/",
        "wide" => ultrawide::PAGE,
        "releases" => "https://github.com/Linox-IDK/LNX-xsp/releases",
        "issues" => "https://github.com/Linox-IDK/LNX-xsp/issues",
        "kofi" => "https://ko-fi.com/lnxidk",
        "site" => "https://linox-idk.github.io/LNX-xsp/",
        _ => return Err("there is no such page".into()),
    };
    browse(url)
}

fn browse(url: &str) -> Result<(), String> {
    win::browse(url).map_err(|e| e.to_string())
}

// ---- Updates ----

/// `LARP_NO_UPDATE_CHECK=1`, set outside or among the package's switches.
fn update_check_off(i: &Install) -> bool {
    std::env::var("LARP_NO_UPDATE_CHECK").is_ok_and(|v| v == "1")
        || fs::read_to_string(i.root.join("bin").join("extra-env.txt")).is_ok_and(|t| t.lines().any(|l| l.trim().trim_start_matches('\u{feff}') == "LARP_NO_UPDATE_CHECK=1"))
}

/// The newer release there is, if any. Updates are for Windows packages.
#[tauri::command(async)]
fn update_check() -> Option<update::Release> {
    let i = install().ok()?;
    if !cfg!(windows) || update_check_off(&i) {
        return None;
    }
    let found = update::latest().ok().filter(|r| update::is_newer(&r.version, update::VERSION))?;
    APP.newer.lock().unwrap().release = Some(found.clone());
    Some(found)
}

/// Downloads and puts in the release `update_check` found.
#[tauri::command(async)]
fn update_install() -> Result<(), String> {
    let i = install()?;
    in_use(&i)?;
    let release = {
        let mut newer = APP.newer.lock().unwrap();
        let release = newer.release.clone().ok_or("no newer version was found")?;
        if newer.going {
            return Err("an update is being put in: wait for it".into());
        }
        newer.going = true;
        release
    };
    let result = update::install(&i.root, &release, "=https");
    APP.newer.lock().unwrap().going = false;
    result
}

/// How many bytes of the new package have come in.
#[tauri::command]
fn update_progress() -> u64 {
    install().ok().and_then(|i| fs::metadata(update::part(&i.root)).ok()).map_or(0, |m| m.len())
}

/// Starts the launcher that is in the package now, and closes this one.
#[tauri::command]
fn update_restart(app: tauri::AppHandle) -> Result<(), String> {
    let mut new = Command::new(install()?.root.join("LNX-xsp.exe"));
    #[cfg(windows)]
    new.env(single::AFTER_UPDATE, "1");
    new.spawn().map_err(|e| format!("could not start the new launcher: {e}. Start LNX-xsp.exe yourself"))?;
    app.exit(0);
    Ok(())
}

// ---- Folders ----

#[tauri::command(async)]
fn choose_package() -> Result<bool, String> {
    let Some(dir) = rfd::FileDialog::new().set_title("The package's folder (the one with the bin folder in it)").pick_folder() else { return Ok(false) };
    Install::open(&dir, &appdata())?;
    let _ = fs::create_dir_all(own_dir()).and_then(|()| fs::write(own_dir().join("root.txt"), dir.display().to_string()));
    *APP.root.lock().unwrap() = Some(dir);
    Ok(true)
}

/// The game's folder, picked itself or (`program`) by the program in it.
#[tauri::command(async)]
fn choose_game(program: bool) -> Result<bool, String> {
    let i = install()?;
    in_use(&i)?;
    let mut ask = rfd::FileDialog::new();
    if let Some(dir) = i.game_dir().filter(|d| d.is_dir()) {
        ask = ask.set_directory(dir);
    }
    let picked = if program {
        let file = ask.set_title("The game's program").add_filter("Programs", &["exe"]).pick_file();
        file.and_then(|f| f.parent().map(Path::to_owned))
    } else {
        ask.set_title("The game's folder (the one with MicrosoftGame.config)").pick_folder()
    };
    let Some(dir) = picked else { return Ok(false) };
    Install::check_game_dir(&dir)?;
    let _one = APP.writing.lock().unwrap();
    // With a byte order mark: PowerShell reads a file without one as ANSI.
    let line = format!("\u{FEFF}{}\r\n", dir.display()).into_bytes();
    store::commit(&i.script.home.join("launcher-backups"), &stamp(), &[(i.root.join("game-dir.txt"), line)])?;
    Ok(true)
}

#[derive(Serialize)]
struct Offer {
    #[serde(flatten)]
    plan: Plan,
    free: Option<u64>,
}

/// What another folder for the shader cache would mean. Changes nothing.
#[tauri::command(async)]
fn cache_pick(here: bool) -> Result<Option<Offer>, String> {
    let i = install()?;
    in_use(&i)?;
    let picked = if here {
        i.root.clone()
    } else {
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the shader cache (it grows to several GB)").pick_folder() else { return Ok(None) };
        dir
    };
    let plan = cache::plan(&i, &picked)?;
    Ok(Some(Offer { free: win::free(&plan.to), plan }))
}

/// Does what [`cache_pick`] offered, in the background.
#[tauri::command(async)]
fn cache_go(to: PathBuf, kind: Kind, remove: bool) -> Result<(), String> {
    let i = install()?;
    in_use(&i)?;
    let plan = cache::plan(&i, &to)?;
    if plan.to != to || plan.kind != kind {
        return Err("the folder has changed since: pick it again".into());
    }
    let mut job = APP.job.lock().unwrap();
    if job.going {
        return Err("the shader cache is being moved: wait for it".into());
    }
    *job = Job { going: true, ..Job::default() };
    let progress = job.progress.clone();
    std::thread::spawn(move || {
        let ended = cache::run(&i, &plan, remove, win::free(&plan.to), &progress);
        let mut job = APP.job.lock().unwrap();
        (job.going, job.ended) = (false, Some(ended));
    });
    Ok(())
}

#[tauri::command]
fn cache_stop() {
    APP.job.lock().unwrap().progress.stop.store(true, Relaxed);
}

/// The end of a move was read.
#[tauri::command]
fn cache_seen() {
    let mut job = APP.job.lock().unwrap();
    if !job.going {
        *job = Job::default();
    }
}

// ---- Settings as a file ----

#[tauri::command(async)]
fn settings_export() -> Result<Option<String>, String> {
    let p = paths(&install()?);
    let settings = read(p.settings.as_deref().ok_or("no settings yet: start the game once first")?)?;
    if settings.text.trim().is_empty() {
        return Err("no settings yet: start the game once first".into());
    }
    let text = share::export(&settings.text, &read(&p.keys)?.text);
    let ask = rfd::FileDialog::new().set_title("Save the settings to share").set_file_name("larp-settings-export.ini").add_filter("Settings", &["ini"]);
    let Some(file) = ask.save_file() else { return Ok(None) };
    fs::write(&file, text.replace('\n', "\r\n")).map_err(|e| format!("could not write {}: {e}", file.display()))?;
    show(&file);
    Ok(file.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// What a file would change.
#[derive(Serialize)]
struct Import {
    file: PathBuf,
    /// Label, value now, value in the file.
    settings: Vec<(String, String, String)>,
    keys: Vec<(String, String, String)>,
    skipped: Vec<String>,
}

fn read_import(file: &Path) -> Result<share::Import, String> {
    if fs::metadata(file).map_err(|e| e.to_string())?.len() > 1 << 20 {
        return Err("that is not a settings file (too big)".into());
    }
    share::read(&read(file)?.text)
}

#[tauri::command(async)]
fn import_pick() -> Result<Option<Import>, String> {
    let i = install()?;
    let Some(file) = rfd::FileDialog::new().set_title("Settings file to use").add_filter("Settings", &["ini"]).pick_file() else { return Ok(None) };
    let new = read_import(&file)?;
    let p = paths(&i);
    let files = Files {
        settings: p.settings.as_deref().map(read).transpose()?.unwrap_or_default().text,
        options: read(&p.options)?.text,
        env: read(&p.env)?.text,
    };
    let rows: Vec<_> = model::view(&files, &i.script).into_iter().flat_map(|c| c.rows).collect();
    let settings = new.settings.into_iter().filter_map(|c| {
        let row = rows.iter().find(|r| r.key == c.key)?;
        (row.value != c.value).then(|| (row.label.clone(), row.value.clone(), c.value))
    });
    let bound = read(&p.keys)?.text;
    let (actions, tunes) = (keys::actions(&bound), keys::tunes(&bound));
    let keys = new.keys.into_iter().filter_map(|c| {
        let (name, value) = keys::check(&c).ok()?;
        let action = actions.iter().find(|a| a.name == name).map(|a| (a.label, a.keys.join(", ")));
        let (label, old) = action.or_else(|| tunes.iter().find(|t| t.name == name).map(|t| (t.label, t.value.clone())))?;
        (old != value).then(|| (label.to_owned(), old, value))
    });
    Ok(Some(Import { settings: settings.collect(), keys: keys.collect(), skipped: new.skipped, file }))
}

#[tauri::command(async)]
fn import_go(file: PathBuf) -> Result<Option<String>, String> {
    let new = read_import(&file)?;
    let _one = APP.writing.lock().unwrap();
    write(&install()?, &new.settings, &[], &new.keys, &[])
}

// ---- Photos ----

/// The game's folder of photos.
fn photo_dir(i: &Install) -> Result<PathBuf, String> {
    Ok(photos::folder(&i.settings_file().ok_or("choose the game's folder first: its photos are kept by the game's ID")?))
}

#[tauri::command(async)]
fn photo_list() -> Result<Photos, String> {
    photos::list(&photo_dir(&install()?)?)
}

#[tauri::command(async)]
fn photo(id: String) -> Result<tauri::ipc::Response, String> {
    photos::jpeg(&photo_dir(&install()?)?, &id).map(tauri::ipc::Response::new)
}

/// Saves photos, each given with a name for its file: one under the name the
/// player picks, more of them to a folder. Gives what was made, or `None`.
#[tauri::command(async)]
fn photo_export(photos: Vec<(String, String)>) -> Result<Option<String>, String> {
    let i = install()?;
    let dir = photo_dir(&i)?;
    let photos: Vec<_> = photos.into_iter().map(|(id, name)| (id, photos::plain_name(&name))).collect();
    let mut ask = rfd::FileDialog::new();
    if let Some(pictures) = Some(home().join("Pictures")).filter(|d| d.is_dir()) {
        ask = ask.set_directory(pictures);
    }
    let made = match &photos[..] {
        [] => return Ok(None),
        [(id, name)] => {
            // Read first: a photo that is gone says so before a name is asked for.
            let bytes = photos::jpeg(&dir, id)?;
            let Some(to) = ask.set_title("Save the photo").set_file_name(format!("{name}.jpg")).add_filter("JPEG picture", &["jpg"]).save_file() else { return Ok(None) };
            photos::outside(&i.data(), to.parent().unwrap_or(&to))?;
            fs::write(&to, bytes).map_err(|e| format!("could not write {}: {e}", to.display()))?;
            vec![to]
        }
        _ => {
            let Some(to) = ask.set_title(format!("Folder for {} photos", photos.len())).pick_folder() else { return Ok(None) };
            photos::outside(&i.data(), &to)?;
            photos::export(&dir, &photos, &to)?
        }
    };
    show(&made[0]);
    Ok(Some(match &made[..] {
        [one] => format!("Saved as {}.", one.file_name().unwrap_or_default().to_string_lossy()),
        _ => format!("{} photos saved.", made.len()),
    }))
}

// ---- Checks and fixes ----

#[tauri::command(async)]
fn check_pc() -> Result<Vec<Finding>, String> {
    Ok(check::run(&install()?, card()))
}

#[tauri::command(async)]
fn fix(what: String) -> Result<String, String> {
    let i = install()?;
    match what.as_str() {
        "unblock" => check::unblock(&i.root.join("bin")),
        "card" => check::prefer_strong_card(&i).map(|_| "Windows starts the game on the strong card now.".into()),
        "memory" => win::memory_settings().map(|()| "In the window that opened: Performance Settings, Advanced, Virtual memory.".into()),
        _ => Err("there is no such fix".into()),
    }
}

/// What to say before the game is started on this PC.
#[tauri::command(async)]
fn warnings() -> Vec<Warning> {
    let installed = install().ok();
    let missing = installed.as_ref().is_some_and(|i| nvidia::status(i).state == nvidia::State::Missing);
    // Before the first start there is no settings.ini: the game then writes and uses the defaults.
    let settings = installed.and_then(|i| i.settings_file()).and_then(|f| fs::read_to_string(f).ok());
    warn::here(card(), missing, &settings.unwrap_or_else(larp_game::settings::file::default_text))
}

#[tauri::command(async)]
fn nvidia_status() -> Result<nvidia::Status, String> {
    Ok(nvidia::status(&install()?))
}

#[tauri::command(async)]
fn nvidia_write(remove: bool) -> Result<nvidia::Status, String> {
    nvidia::write(&install()?, remove)
}

#[tauri::command(async)]
fn wide_get() -> Result<(), String> {
    ultrawide::download(&install()?.root.join("bin"))
}

// ---- Saves and the PC ----

#[tauri::command(async)]
fn save_copies() -> Result<Vec<saves::Backup>, String> {
    Ok(saves::list(&install()?.script.home))
}

#[tauri::command(async)]
fn save_restore(name: String) -> Result<(), String> {
    let i = install()?;
    let _one = APP.writing.lock().unwrap();
    in_use(&i)?;
    let title = paths(&i).settings.as_deref().and_then(Path::parent).map(Path::to_owned).ok_or("choose the game's folder first")?;
    saves::restore(&i.script.home, &title, &name, &stamp())
}

/// The lines a player pastes when asking for help.
#[tauri::command(async)]
fn pc_info(launch: Launch) -> String {
    let i = install().ok();
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let get = |key: &str, name: &str| win::machine(key, name).unwrap_or_default();
    let (ram, commit) = win::memory();
    let main = card();
    let gpus = check::drivers()
        .into_iter()
        .map(|d| pcinfo::Gpu { vram_mb: if d.card == main.name { main.vram_mb } else { 0 }, driver: d.version, name: d.card })
        .collect();
    let last_run = APP.run.lock().unwrap().reason.clone().or_else(|| {
        let text = log::tail(&paths(i.as_ref()?).log, usize::MAX, 1 << 20).ok()?;
        crash::explain(None, &text, "")
    });
    pcinfo::text(&pcinfo::Facts {
        version: env!("LNX_VERSION").into(),
        product: get(nt, "ProductName"),
        build: get(nt, "CurrentBuildNumber"),
        cpu: get(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        ram,
        commit,
        gpus,
        series_s: launch.series_s,
        size: launch.size,
        free_shaders: i.as_ref().and_then(Install::cache).and_then(|d| win::free(&d)),
        free_game: i.as_ref().and_then(Install::game_dir).and_then(|d| win::free(&d)),
        last_run: last_run.map(|r| r.title.to_owned()),
    })
}

// ---- A report ----

/// Makes a report, or with no words only the logs in a zip. Sends nothing.
#[tauri::command(async)]
fn report_make(words: Option<[String; 3]>) -> Result<Report, String> {
    let i = install()?;
    if let Some([what, doing, _]) = &words
        && let Some(why) = report::lacking(what, 15, 80, "\"What happened\"").or_else(|| report::lacking(doing, 8, 40, "\"Before it\""))
    {
        return Err(why.trim_end_matches('.').to_owned());
    }
    let made = report::make(&i, &own_dir(), &stamp(), words.unwrap_or_default(), &Scrubber::here())?;
    *APP.report.lock().unwrap() = Some(made.clone());
    Ok(made)
}

/// The report the window shows, if it is still that one.
fn shown(id: &str) -> Result<Report, String> {
    APP.report.lock().unwrap().clone().filter(|r| r.id == id).ok_or_else(|| "make the report again".into())
}

#[tauri::command(async)]
fn report_save(id: String) -> Result<bool, String> {
    let r = shown(&id)?;
    let mut ask = rfd::FileDialog::new().set_title("Save the zip").set_file_name(r.zip_name()).add_filter("Zip", &["zip"]);
    if let Some(desktop) = Some(home().join("Desktop")).filter(|d| d.is_dir()) {
        ask = ask.set_directory(desktop);
    }
    let Some(to) = ask.save_file() else { return Ok(false) };
    fs::copy(r.zip(), &to).map_err(|e| format!("could not write {}: {e}", to.display()))?;
    show(&to);
    Ok(true)
}

/// Sends the report shown: called by the last of two clicks, and by nothing else.
#[tauri::command(async)]
fn report_send(id: String) -> Result<(), String> {
    let (i, r) = (install()?, shown(&id)?);
    let address = report::address(&i.root.join("bin")).ok_or("this package has no address for reports: save the zip and hand it on yourself")?;
    if let Some(minutes) = report::wait(&i) {
        return Err(format!("a report was sent just now: wait {minutes} more minutes"));
    }
    report::send(&r, &address)?;
    report::sent(&i, &stamp());
    *APP.report.lock().unwrap() = None;
    Ok(())
}

fn main() {
    if tauri::webview_version().is_err() {
        let ask = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Warning).set_title("LNX-xsp").set_buttons(rfd::MessageButtons::OkCancel);
        let text = "The launcher's window needs Microsoft Edge WebView2 Runtime, which is not on this PC.\n\nOK opens Microsoft's download page. Take the Evergreen one, then start the launcher again.";
        if ask.set_description(text).show() == rfd::MessageDialogResult::Ok {
            let _ = browse(WEBVIEW);
        }
        return;
    }
    tauri::Builder::default()
        .setup(|_app| {
            #[cfg(windows)]
            {
                use tauri::Manager;
                let app = _app.handle().clone();
                single::hold(move || {
                    if let Some(window) = app.webview_windows().values().next() {
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state, art, save, set_launch, play_game, status, shader_outlook, logs, read_log, clean_log, last_run, open, open_page,
            choose_package, choose_game, cache_pick, cache_go, cache_stop, cache_seen, settings_export, import_pick, import_go,
            photo_list, photo, photo_export, playstation_pad, pad_light,
            check_pc, fix, warnings, nvidia_status, nvidia_write, wide_get, report_make, report_save, report_send,
            update_check, update_install, update_progress, update_restart, save_copies, save_restore, pc_info
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be made");
}
