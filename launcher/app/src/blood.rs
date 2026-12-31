//! Decisions written in Blood (`blood/`), from `lnx_blood.dll` beside the
//! launcher or in its `bin\`. Every function gives `None` without the DLL, or
//! if the call trapped, and the Rust beside each use answers instead.
//! `LNX_BLOOD=0`: the DLL is not loaded.

use crate::card::Family;
use crate::docs::Switch;
use crate::keys::{Action, Tune};
use crate::check::{Driver, Finding, Mark, PcFacts};
use crate::model::Change;
use crate::log::Fact;
use crate::play::{How, Launch, Shaders};
use crate::saves::Backup;
use crate::update::Release;
use crate::crash::Reason;
use crate::pcinfo::Facts;
use crate::warn::{Level, Pc, Warning};
use std::sync::OnceLock;

/// The DLL's functions, as in the header Blood writes for its exports.
macro_rules! exports {
    ($($name:ident: fn($($arg:ty),*) -> $out:ty;)*) => {
        #[derive(Clone, Copy)]
        struct Blood {
            enter: unsafe extern "C" fn() -> i32,
            leave: unsafe extern "C" fn(),
            trap: unsafe extern "C" fn() -> i32,
            $($name: unsafe extern "C" fn($($arg),*) -> $out,)*
        }

        /// Every address, or nothing: a DLL of another build is not used.
        #[cfg(windows)]
        fn bind(find: impl Fn(&str) -> Option<*const c_void>) -> Option<Blood> {
            // SAFETY: each address is used as what Blood's header says it is.
            unsafe {
                Some(Blood {
                    enter: std::mem::transmute::<*const c_void, unsafe extern "C" fn() -> i32>(find("blood_thread_enter")?),
                    leave: std::mem::transmute::<*const c_void, unsafe extern "C" fn()>(find("blood_thread_leave")?),
                    trap: std::mem::transmute::<*const c_void, unsafe extern "C" fn() -> i32>(find("blood_last_trap_code")?),
                    $($name: std::mem::transmute::<*const c_void, unsafe extern "C" fn($($arg),*) -> $out>(find(concat!("lnx_", stringify!($name)))?),)*
                })
            }
        }
    };
}

exports! {
    is_newer: fn(*const u8, usize, *const u8, usize) -> u64;
    family: fn(u64, *const u8, usize) -> u64;
    has_rebar: fn(*const u8, usize) -> u64;
    sold_gb: fn(u64) -> u64;
    suggested: fn(u64) -> u64;
    series_s: fn(u64, u64) -> u64;
    preset_value: fn(u64, u64, u64, u64, *mut u8, usize) -> u64;
    stopped_itself: fn(*const u8, usize) -> u64;
    out_of_memory: fn(*const u8, usize) -> u64;
    was_removed: fn(*const u8, usize) -> u64;
    pool_was_full: fn(*const u8, usize) -> u64;
    exception: fn(*const u8, usize) -> u64;
    code_of_log: fn(*const u8, usize) -> u64;
    explain: fn(u64, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    warnings: fn(*const u8, usize, *mut u8, usize) -> u64;
    pc_text: fn(*const u8, usize, *mut u8, usize) -> u64;
    option: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    set_option: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    is_switch: fn(*const u8, usize) -> u64;
    switches: fn(*const u8, usize, *mut u8, usize) -> u64;
    switch_value: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    set_switch: fn(*const u8, usize, *const u8, usize, u64, *const u8, usize, *mut u8, usize) -> u64;
    key_name: fn(*const u8, usize, *mut u8, usize) -> u64;
    actions: fn(*const u8, usize, *mut u8, usize) -> u64;
    tunes: fn(*const u8, usize, *mut u8, usize) -> u64;
    check_binding: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    set_bindings: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    export_settings: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    added_settings: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    parse_launch: fn(*const u8, usize, *mut u8, usize) -> u64;
    launch_line: fn(u64, *const u8, usize, u64, u64, *mut u8, usize) -> u64;
    arguments: fn(*const u8, usize, u64, *const u8, usize, u64, u64, u64, u64, *mut u8, usize) -> u64;
    pipelines_left: fn(*const u8, usize, *mut u8, usize) -> u64;
    minutes_left: fn(*const u8, usize, *mut u8, usize) -> u64;
    shader_switches: fn(*const u8, usize, *mut u8, usize) -> u64;
    outlook: fn(u64, u64, u64, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    summary: fn(*const u8, usize, *mut u8, usize) -> u64;
    runtime_lines: fn(*const u8, usize, *mut u8, usize) -> u64;
    lacking: fn(*const u8, usize, u64, u64, *const u8, usize, *mut u8, usize) -> u64;
    made_day: fn(*const u8, usize, *mut u8, usize) -> u64;
    driver_advice: fn(*const u8, usize, *mut u8, usize) -> u64;
    marked_files: fn(u64, u64, *mut u8, usize) -> u64;
    unused_reason: fn(*const u8, usize, *const u8, usize, u64, u64, *mut u8, usize) -> u64;
    preset_words: fn(u64, *mut u8, usize) -> u64;
    backup_stamp: fn(*const u8, usize, *mut u8, usize) -> u64;
    set_mod_lines: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    findings: fn(*const u8, usize, *mut u8, usize) -> u64;
    small_bar: fn(*const u8, usize, *mut u8, usize) -> u64;
    pad_name: fn(u64, u64, *mut u8, usize) -> u64;
    photo_name: fn(*const u8, usize, *mut u8, usize) -> u64;
    jpeg_length: fn(*const u8, usize) -> u64;
    plain_name: fn(*const u8, usize, *mut u8, usize) -> u64;
    read_script: fn(*const u8, usize, *mut u8, usize) -> u64;
    game_config: fn(*const u8, usize, *mut u8, usize) -> u64;
    release_of: fn(*const u8, usize, *mut u8, usize) -> u64;
    latest_release: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    update_fetch: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    update_apply: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    file_sha: fn(*const u8, usize, *mut u8, usize) -> u64;
    mod_fetch: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    mod_swap: fn(*const u8, usize, u64, *const u8, usize, *mut u8, usize) -> u64;
    scrub: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    scrub_owned: fn(*const u8, usize, *mut u8, usize) -> u64;
    log_tail: fn(*const u8, usize, u64, u64, *mut u8, usize) -> u64;
    log_head: fn(*const u8, usize, u64, *mut u8, usize) -> u64;
    newest_logs: fn(*const u8, usize, u64, *mut u8, usize) -> u64;
    rows: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    apply: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    start_rows: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    frame_gen: fn(*const u8, usize, *mut u8, usize) -> u64;
    dlss_frame_gen: fn(*const u8, usize, *mut u8, usize) -> u64;
    read_file: fn(*const u8, usize, *mut u8, usize) -> u64;
    write_file: fn(*const u8, usize, *const u8, usize, u64, *mut u8, usize) -> u64;
    commit: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    saves_list: fn(*const u8, usize, *mut u8, usize) -> u64;
    saves_restore: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    plain_path: fn(*const u8, usize, *mut u8, usize) -> u64;
    is_cache: fn(*const u8, usize) -> u64;
    cache_plan: fn(*const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    cache_choose: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    cache_list: fn(*const u8, usize, *mut u8, usize) -> u64;
    copy_begin: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    copy_one: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    copy_end: fn(*const u8, usize, *mut u8, usize) -> u64;
    copy_undo: fn(*const u8, usize, *const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
    clear_one: fn(*const u8, usize, *const u8, usize, u64, *const u8, usize) -> u64;
    clear_dirs: fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> u64;
}

#[cfg(windows)]
use std::ffi::c_void;

static BLOOD: OnceLock<Option<Blood>> = OnceLock::new();

fn blood() -> Option<&'static Blood> {
    BLOOD.get_or_init(load).as_ref()
}

/// Whether the Blood code is in use.
pub fn on() -> bool {
    blood().is_some()
}

fn off(value: Option<&str>) -> bool {
    value.is_some_and(|v| ["0", "off", "false", "no"].contains(&v.trim().to_ascii_lowercase().as_str()))
}

#[cfg(windows)]
fn load() -> Option<Blood> {
    if off(std::env::var("LNX_BLOOD").ok().as_deref()) {
        return None;
    }
    // A test names the DLL; the launcher looks only in its own folders.
    #[cfg(test)]
    let places: Vec<std::path::PathBuf> = std::env::var_os("LNX_BLOOD_DLL").map(Into::into).into_iter().collect();
    #[cfg(not(test))]
    let places = {
        let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
        vec![folder.join("lnx_blood.dll"), folder.join("bin").join("lnx_blood.dll")]
    };
    places.iter().find(|p| p.is_file()).and_then(|p| open(p))
}

#[cfg(not(windows))]
fn load() -> Option<Blood> {
    None
}

#[cfg(windows)]
fn open(file: &std::path::Path) -> Option<Blood> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const u8) -> *const c_void;
    }
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a text that ends with a zero; the library is kept for good.
    let library = unsafe { LoadLibraryW(name.as_ptr()) };
    if library.is_null() {
        return None;
    }
    bind(|name| {
        let name = format!("{name}\0");
        // SAFETY: the library is loaded and the name ends with a zero.
        let at = unsafe { GetProcAddress(library, name.as_ptr()) };
        (!at.is_null()).then_some(at)
    })
}

/// Runs `f` with Blood's runtime entered on this thread.
fn call<R>(f: impl FnOnce(&Blood) -> R) -> Option<R> {
    let blood = blood()?;
    // SAFETY: enter and leave around one call on the same thread.
    unsafe {
        (blood.enter)();
        let out = f(blood);
        // A call that trapped gave 0, which would read as an answer.
        let fine = (blood.trap)() == 0;
        (blood.leave)();
        fine.then_some(out)
    }
}

pub fn is_newer(other: &str, than: &str) -> Option<bool> {
    // SAFETY: two texts with their lengths, only read.
    call(|b| unsafe { (b.is_newer)(other.as_ptr(), other.len(), than.as_ptr(), than.len()) != 0 })
}

pub fn family(vendor: u32, name: &str) -> Option<Family> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.family)(vendor.into(), name.as_ptr(), name.len()) }).map(|code| match code {
        0 => Family::Rtx50,
        1 => Family::Rtx40,
        2 => Family::Rtx,
        3 => Family::Nvidia,
        4 => Family::Amd,
        5 => Family::Intel,
        _ => Family::Unknown,
    })
}

pub fn has_rebar(name: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.has_rebar)(name.as_ptr(), name.len()) != 0 })
}

pub fn sold_gb(bytes: u64) -> Option<u64> {
    // SAFETY: a plain number.
    call(|b| unsafe { (b.sold_gb)(bytes) })
}

/// Blood's number for a family (`blood/card.blood`).
fn code(family: Family) -> u64 {
    match family {
        Family::Rtx50 => 0,
        Family::Rtx40 => 1,
        Family::Rtx => 2,
        Family::Nvidia => 3,
        Family::Amd => 4,
        Family::Intel => 5,
        Family::Unknown => 6,
    }
}

pub fn suggested(vram_mb: u64) -> Option<u64> {
    // SAFETY: a plain number.
    call(|b| unsafe { (b.suggested)(vram_mb) })
}

/// The console a preset has the game see; `Some(None)` is the player's choice.
pub fn series_s(preset: u64, vram_mb: u64) -> Option<Option<bool>> {
    // SAFETY: plain numbers.
    call(|b| unsafe { (b.series_s)(preset, vram_mb) }).map(|v| match v {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    })
}

pub fn preset_value(preset: u64, key: u64, family: Family, vram_mb: u64) -> Option<String> {
    let mut out = [0u8; 48];
    // SAFETY: `out` is writable for its length, which Blood is given.
    let n = call(|b| unsafe { (b.preset_value)(preset, key, code(family), vram_mb, out.as_mut_ptr(), out.len()) })? as usize;
    let text = std::str::from_utf8(out.get(..n)?).ok()?;
    (!text.is_empty()).then(|| text.to_string())
}

pub fn stopped_itself(log: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.stopped_itself)(log.as_ptr(), log.len()) != 0 })
}

pub fn out_of_memory(log: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.out_of_memory)(log.as_ptr(), log.len()) != 0 })
}

pub fn was_removed(log: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.was_removed)(log.as_ptr(), log.len()) != 0 })
}

pub fn pool_was_full(log: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.pool_was_full)(log.as_ptr(), log.len()) != 0 })
}

/// Blood gives an exit code as its 32 bits, and one more than the largest for none.
fn number(value: u64) -> Option<i32> {
    u32::try_from(value).ok().map(|n| n as i32)
}

pub fn exception(text: &str) -> Option<Option<i32>> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.exception)(text.as_ptr(), text.len()) }).map(number)
}

pub fn code_of_log(text: &str) -> Option<Option<i32>> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.code_of_log)(text.as_ptr(), text.len()) }).map(number)
}

// ---- Answers that are texts. ----

/// Between the fields of a record, and between records (`blood/shared.blood`).
const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

/// The text `f` writes. `f` gives the length it needs and writes only what
/// fits, so a second try has room for it.
fn answer(f: impl Fn(&Blood, *mut u8, usize) -> u64) -> Option<String> {
    answer_of(4096, f)
}

/// The same, with room for `likely` bytes: a longer answer is worked out twice.
fn answer_of(likely: usize, f: impl Fn(&Blood, *mut u8, usize) -> u64) -> Option<String> {
    String::from_utf8(bytes_of(likely, f)?).ok()
}

/// An answer's bytes as they are.
fn bytes_of(likely: usize, f: impl Fn(&Blood, *mut u8, usize) -> u64) -> Option<Vec<u8>> {
    let mut out = vec![0u8; likely];
    let mut length = call(|b| f(b, out.as_mut_ptr(), out.len()))? as usize;
    if length > out.len() {
        out = vec![0u8; length];
        length = call(|b| f(b, out.as_mut_ptr(), out.len()))? as usize;
    }
    out.truncate(length.min(out.len()));
    Some(out)
}

/// Values as one text of fields.
fn pack(values: &[String]) -> String {
    values.iter().map(|v| v.replace(FIELD, " ")).collect::<Vec<_>>().join("\u{1f}")
}

/// The same text for good: the window's records name their fixed words so.
/// Blood says only texts written in it or a few made of them.
fn keep(text: &str) -> &'static str {
    static KEPT: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    match kept.iter().find(|t| **t == text) {
        Some(t) => t,
        None => {
            let new: &'static str = Box::leak(text.to_owned().into_boxed_str());
            kept.push(new);
            new
        }
    }
}

fn some(text: &str) -> Option<&'static str> {
    (!text.is_empty()).then(|| keep(text))
}

pub fn explain(code: Option<i32>, log: &str, said: &str) -> Option<Option<Reason>> {
    let code = code.map_or(1 << 32, |c| u64::from(c as u32));
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.explain)(code, log.as_ptr(), log.len(), said.as_ptr(), said.len(), p, n) })?;
    let mut parts = out.split(FIELD);
    Some(match (parts.next(), parts.next(), parts.next()) {
        (Some(title), Some(todo), Some(fix)) => Some(Reason { title: keep(title), todo: keep(todo), fix: some(fix) }),
        _ => None,
    })
}

pub fn warnings(pc: &Pc) -> Option<Vec<Warning>> {
    let flag = |on: bool| u8::from(on).to_string();
    let age = pc.driver.and_then(|d| d.age).and_then(|a| u64::try_from(a).ok());
    let facts = pack(&[
        pc.card.name.clone(),
        code(pc.card.family).to_string(),
        pc.card.vram_mb.to_string(),
        pc.ram.to_string(),
        pc.commit.to_string(),
        flag(pc.rebar_off),
        pc.cpu_lacks.join(", "),
        flag(pc.nvidia_missing),
        flag(pc.one_stick),
        flag(pc.driver.is_some()),
        pc.driver.map(|d| d.version.clone()).unwrap_or_default(),
        flag(age.is_some()),
        age.unwrap_or(0).to_string(),
        pc.frame_gen.to_string(),
        pc.refresh.to_string(),
        flag(pc.dlss_fg),
    ]);
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.warnings)(facts.as_ptr(), facts.len(), p, n) })?;
    out.split(RECORD)
        .filter(|r| !r.is_empty())
        .map(|record| {
            let mut parts = record.splitn(3, FIELD);
            let level = match parts.next()? {
                "0" => Level::Low,
                "1" => Level::Medium,
                "2" => Level::High,
                _ => Level::Extreme,
            };
            let fix = some(parts.next()?);
            Some(Warning { level, fix, text: parts.next()?.to_owned() })
        })
        .collect()
}

pub fn pc_text(f: &Facts) -> Option<String> {
    let flag = |on: bool| u8::from(on).to_string();
    let mut facts = vec![
        f.version.clone(),
        f.product.clone(),
        f.build.clone(),
        f.cpu.clone(),
        f.ram.to_string(),
        f.commit.to_string(),
        flag(f.series_s),
        f.size.clone(),
        flag(f.free_shaders.is_some()),
        f.free_shaders.unwrap_or(0).to_string(),
        flag(f.free_game.is_some()),
        f.free_game.unwrap_or(0).to_string(),
        flag(f.last_run.is_some()),
        f.last_run.clone().unwrap_or_default(),
    ];
    for g in &f.gpus {
        facts.extend([g.name.clone(), g.driver.clone(), g.vram_mb.to_string()]);
    }
    let facts = pack(&facts);
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.pc_text)(facts.as_ptr(), facts.len(), p, n) }).filter(|t| !t.is_empty())
}

pub fn option(text: &str, key: &str) -> Option<Option<String>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.option)(text.as_ptr(), text.len(), key.as_ptr(), key.len(), p, n) })?;
    Some(out.strip_prefix('=').map(str::to_owned))
}

pub fn set_option(text: &str, key: &str, value: &str) -> Option<String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.set_option)(text.as_ptr(), text.len(), key.as_ptr(), key.len(), value.as_ptr(), value.len(), p, n) })?;
    // A file is never emptied: it has at least the line just set.
    (!out.is_empty()).then_some(out)
}

pub fn is_switch(name: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.is_switch)(name.as_ptr(), name.len()) != 0 })
}

/// The records of an answer, each with its fields.
fn records(out: &str) -> impl Iterator<Item = Vec<&str>> {
    out.split(RECORD).filter(|r| !r.is_empty()).map(|r| r.split(FIELD).collect())
}

pub fn switches(text: &str) -> Option<Vec<Switch>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.switches)(text.as_ptr(), text.len(), p, n) })?;
    records(&out)
        .map(|f| match f[..] {
            [name, value, on, note] => Some(Switch { name: name.into(), value: value.into(), on: on == "1", note: note.into() }),
            _ => None,
        })
        .collect()
}

pub fn switch(text: &str, name: &str) -> Option<Option<String>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.switch_value)(text.as_ptr(), text.len(), name.as_ptr(), name.len(), p, n) })?;
    Some((!out.is_empty()).then_some(out))
}

pub fn set_switch(text: &str, name: &str, value: Option<&str>) -> Option<String> {
    let (on, value) = (u64::from(value.is_some()), value.unwrap_or_default());
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.set_switch)(text.as_ptr(), text.len(), name.as_ptr(), name.len(), on, value.as_ptr(), value.len(), p, n) })?;
    (!out.is_empty()).then_some(out)
}

pub fn key(name: &str) -> Option<Option<String>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.key_name)(name.as_ptr(), name.len(), p, n) })?;
    Some((!out.is_empty()).then_some(out))
}

pub fn actions(text: &str) -> Option<Vec<Action>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.actions)(text.as_ptr(), text.len(), p, n) })?;
    let all = records(&out)
        .map(|f| match f[..] {
            [name, label, group, keys] => Some(Action {
                name: keep(name),
                label: keep(label),
                group: keep(group),
                keys: keys.split(',').filter(|k| !k.is_empty()).map(str::to_owned).collect(),
            }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!all.is_empty()).then_some(all)
}

pub fn tunes(text: &str) -> Option<Vec<Tune>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.tunes)(text.as_ptr(), text.len(), p, n) })?;
    let all = records(&out)
        .map(|f| match f[..] {
            [name, label, about, value, flag] => Some(Tune { name: keep(name), label: keep(label), about: keep(about), value: value.into(), flag: flag == "1" }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!all.is_empty()).then_some(all)
}

pub fn check_binding(change: &Change) -> Option<Result<(String, String), String>> {
    let (k, v) = (&change.key, &change.value);
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.check_binding)(k.as_ptr(), k.len(), v.as_ptr(), v.len(), p, n) })?;
    let mut parts = out.splitn(3, FIELD);
    match (parts.next()?, parts.next()?, parts.next()?) {
        ("ok", name, value) => Some(Ok((name.into(), value.into()))),
        ("no", why, _) => Some(Err(why.into())),
        _ => None,
    }
}

pub fn set_bindings(text: &str, changes: &[Change]) -> Option<Result<String, String>> {
    let list = pack(&changes.iter().flat_map(|c| [c.key.clone(), c.value.clone()]).collect::<Vec<_>>());
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.set_bindings)(text.as_ptr(), text.len(), list.as_ptr(), list.len(), p, n) })?;
    let (mark, rest) = out.split_once(FIELD)?;
    match mark {
        // The new text is everything up to the last field, which is empty.
        "ok" => Some(Ok(rest.rsplit_once(FIELD)?.0.to_owned())),
        "no" => Some(Err(rest.split(FIELD).next()?.to_owned())),
        _ => None,
    }
}

pub fn export_settings(settings: &str, bindings: &str) -> Option<String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.export_settings)(settings.as_ptr(), settings.len(), bindings.as_ptr(), bindings.len(), p, n) })?;
    (!out.is_empty()).then_some(out)
}

pub fn added_settings(mine: &str, shipped: &str, new: &str) -> Option<String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.added_settings)(mine.as_ptr(), mine.len(), shipped.as_ptr(), shipped.len(), new.as_ptr(), new.len(), p, n) })
}

pub fn parse_launch(text: &str) -> Option<Option<Launch>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.parse_launch)(text.as_ptr(), text.len(), p, n) })?;
    Some(match out.split(FIELD).collect::<Vec<_>>()[..] {
        [series_s, size, wide, intro] => Some(Launch { series_s: series_s == "1", size: size.into(), wide: wide == "1", intro: intro == "1" }),
        _ => None,
    })
}

pub fn launch_line(l: &Launch) -> Option<String> {
    let (s, w, i) = (u64::from(l.series_s), u64::from(l.wide), u64::from(l.intro));
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.launch_line)(s, l.size.as_ptr(), l.size.len(), w, i, p, n) })?;
    (!out.is_empty()).then_some(out)
}

pub fn arguments(script: &str, l: &Launch, how: How, has_safe: bool) -> Option<Result<Vec<String>, String>> {
    let how = match how {
        How::Usual => 0,
        How::Safe => 1,
        How::Detailed => 2,
    };
    let (s, w, i, safe) = (u64::from(l.series_s), u64::from(l.wide), u64::from(l.intro), u64::from(has_safe));
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.arguments)(script.as_ptr(), script.len(), s, l.size.as_ptr(), l.size.len(), w, i, how, safe, p, n) })?;
    let mut parts = out.split(FIELD);
    match parts.next()? {
        "ok" => Some(Ok(parts.map(str::to_owned).collect())),
        "no" => Some(Err(parts.next()?.into())),
        _ => None,
    }
}

pub fn pipelines_left(tail: &str) -> Option<Option<u32>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.pipelines_left)(tail.as_ptr(), tail.len(), p, n) })?;
    Some(out.parse().ok())
}

pub fn minutes_left(tail: &str) -> Option<Option<u32>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.minutes_left)(tail.as_ptr(), tail.len(), p, n) })?;
    Some((!out.is_empty()).then(|| out.parse().unwrap_or(u32::MAX)))
}

pub fn shader_switches(env: &str) -> Option<Vec<String>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.shader_switches)(env.as_ptr(), env.len(), p, n) })?;
    Some(out.lines().map(str::to_owned).collect())
}

/// The state (as `play::Shaders`), the words, and whether to keep what the switches are now.
pub fn outlook(state: Shaders, env_old: bool, before: Option<&str>, now: &str) -> Option<(Shaders, String, bool)> {
    let state = match state {
        Shaders::Cold => 0,
        Shaders::Maybe => 1,
        Shaders::Ready => 2,
    };
    let (old, known, before) = (u64::from(env_old), u64::from(before.is_some()), before.unwrap_or_default());
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.outlook)(state, old, known, before.as_ptr(), before.len(), now.as_ptr(), now.len(), p, n) })?;
    let mut parts = out.split(FIELD);
    let state = match parts.next()? {
        "0" => Shaders::Cold,
        "1" => Shaders::Maybe,
        "2" => Shaders::Ready,
        _ => return None,
    };
    Some((state, parts.next()?.into(), parts.next()? == "1"))
}

pub fn summary(log: &str) -> Option<Vec<Fact>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.summary)(log.as_ptr(), log.len(), p, n) })?;
    let all = records(&out)
        .map(|f| match f[..] {
            [what, how, problem] => Some((keep(what), how.to_owned(), problem == "1")),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!all.is_empty()).then_some(all)
}

pub fn runtime_lines(head: &str) -> Option<Vec<String>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.runtime_lines)(head.as_ptr(), head.len(), p, n) })?;
    Some(out.split_terminator(RECORD).map(str::to_owned).collect())
}

pub fn lacking(text: &str, words: usize, letters: usize, what: &str) -> Option<Option<String>> {
    let (w, l) = (words as u64, letters as u64);
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.lacking)(text.as_ptr(), text.len(), w, l, what.as_ptr(), what.len(), p, n) })?;
    Some((!out.is_empty()).then_some(out))
}

pub fn made_day(date: &str) -> Option<Option<i64>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.made_day)(date.as_ptr(), date.len(), p, n) })?;
    Some(out.parse().ok())
}

pub fn driver_advice(all: &[Driver]) -> Option<Option<String>> {
    let mut fields = Vec::new();
    for d in all.iter().filter(|d| d.card.contains("NVIDIA")) {
        let age = d.age.and_then(|a| u64::try_from(a).ok());
        fields.extend([d.card.clone(), d.version.clone(), u64::from(age.is_some()).to_string(), age.unwrap_or(0).to_string()]);
    }
    let fields = pack(&fields);
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.driver_advice)(fields.as_ptr(), fields.len(), p, n) })?;
    Some((!out.is_empty()).then_some(out))
}

/// How sure (0 good, 1 note, 2 bad), whether there is a button, and the words.
pub fn marked_files(marked: usize, unread: usize) -> Option<(u8, bool, String)> {
    let (m, u) = (marked as u64, unread as u64);
    // SAFETY: `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.marked_files)(m, u, p, n) })?;
    let mut parts = out.split(FIELD);
    Some((parts.next()?.parse().ok()?, parts.next()? == "1", parts.next()?.into()))
}

pub fn unused_reason(kind: &str, file: &str, family: Family, there: bool) -> Option<Option<&'static str>> {
    let (family, there) = (code(family), u64::from(there));
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.unused_reason)(kind.as_ptr(), kind.len(), file.as_ptr(), file.len(), family, there, p, n) })?;
    Some(some(&out))
}

/// A preset's name and description.
pub fn preset_words(preset: u64) -> Option<(&'static str, &'static str)> {
    // SAFETY: `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.preset_words)(preset, p, n) })?;
    let (name, about) = out.split_once(FIELD)?;
    Some((keep(name), keep(about)))
}

pub fn backup_stamp(name: &str) -> Option<Option<&str>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.backup_stamp)(name.as_ptr(), name.len(), p, n) })?;
    if out.is_empty() {
        return Some(None);
    }
    name.ends_with(&out).then(|| Some(&name[name.len() - out.len()..]))
}

pub fn set_mod_lines(ini: &str, changes: &[Change]) -> Option<String> {
    let changes = pack(&changes.iter().flat_map(|c| [c.key.clone(), c.value.clone()]).collect::<Vec<_>>());
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.set_mod_lines)(ini.as_ptr(), ini.len(), changes.as_ptr(), changes.len(), p, n) })?;
    (!out.is_empty()).then_some(out)
}

/// What was found out on the PC, for the lines "Check this PC" shows.
pub fn findings(facts: &PcFacts) -> Option<Vec<Finding>> {
    let (mark, button, words) = &facts.marked;
    // In the order `blood/findings.blood` reads them.
    let mut fields = vec![
        facts.build.to_string(),
        facts.missing.join(", "),
        mark.to_string(),
        u64::from(*button).to_string(),
        words.clone(),
        u64::from(facts.unclear).to_string(),
        facts.card.clone(),
        facts.advice.clone().unwrap_or_default(),
        facts.weak.to_string(),
        facts.rebar_off.map_or(0, |off| if off { 1 } else { 2 }).to_string(),
    ];
    for (card, version) in &facts.drivers {
        fields.extend([card.clone(), version.clone()]);
    }
    let fields = pack(&fields);
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.findings)(fields.as_ptr(), fields.len(), p, n) })?;
    let all = records(&out)
        .map(|f| match f[..] {
            [mark, fix, words] => Some(Finding {
                mark: [Mark::Good, Mark::Note, Mark::Bad][mark.parse::<usize>().ok()?.min(2)],
                fix: some(fix),
                text: words.to_owned(),
            }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!all.is_empty()).then_some(all)
}

pub fn small_bar(report: &str) -> Option<Option<bool>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.small_bar)(report.as_ptr(), report.len(), p, n) })?;
    Some(match out.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    })
}

pub fn pad_name(vendor: u32, product: u32) -> Option<Option<&'static str>> {
    // SAFETY: plain numbers; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.pad_name)(u64::from(vendor), u64::from(product), p, n) })?;
    Some(some(&out))
}

pub fn photo_name(file: &str) -> Option<Option<(u8, &str)>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.photo_name)(file.as_ptr(), file.len(), p, n) })?;
    let Some((kind, name)) = out.split_once(FIELD) else { return Some(None) };
    file.ends_with(name).then(|| Some((kind.as_bytes()[0], &file[file.len() - name.len()..])))
}

pub fn jpeg_length(bytes: &[u8]) -> Option<Option<usize>> {
    // SAFETY: bytes with their length, only read.
    let length = call(|b| unsafe { (b.jpeg_length)(bytes.as_ptr(), bytes.len()) })? as usize;
    Some((length > 0 && length <= bytes.len()).then_some(length))
}

pub fn plain_name(name: &str) -> Option<String> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.plain_name)(name.as_ptr(), name.len(), p, n) })?;
    (!out.is_empty()).then_some(out)
}

/// What `bin\launch.ps1` says, as written.
#[derive(Debug, PartialEq)]
pub struct ScriptText {
    /// `$home_` and `$pick`: the folder as written, or the one under APPDATA.
    pub home: (Option<String>, Option<String>),
    pub pick: (Option<String>, Option<String>),
    pub rate_from_options: bool,
    pub safe: bool,
    pub rates: Vec<String>,
    pub options: Vec<String>,
}

pub fn read_script(text: &str) -> Option<ScriptText> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.read_script)(text.as_ptr(), text.len(), p, n) })?;
    let parts: Vec<&str> = out.split(FIELD).collect();
    let [home, home_under, pick, pick_under, rate, safe, rates, options] = parts[..] else { return None };
    let said = |t: &str| (!t.is_empty()).then(|| t.to_owned());
    // An empty list and a list of one empty text look alike: the script has no such rate.
    let list = |t: &str| t.split(RECORD).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    Some(ScriptText {
        home: (said(home), said(home_under)),
        pick: (said(pick), said(pick_under)),
        rate_from_options: rate == "1",
        safe: safe == "1",
        rates: list(rates),
        options: list(options),
    })
}

pub fn game_config(xml: &str) -> Option<Option<(String, String)>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.game_config)(xml.as_ptr(), xml.len(), p, n) })?;
    Some(out.split_once(FIELD).map(|(exe, id)| (exe.into(), id.into())))
}

/// Blood also reads and changes files (`LNX_BLOOD_FILES=0`: Rust does).
pub fn files_on() -> bool {
    on() && std::env::var_os("LNX_BLOOD_FILES").is_none_or(|v| v != "0")
}

/// What Blood says when it stops in the middle of changing files: nothing is
/// then done again by the Rust.
pub const STOPPED: &str = "that stopped partway (Blood). Start the launcher with LNX_BLOOD_FILES=0 and try again";

pub fn plain_path(path: &str) -> Option<String> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.plain_path)(path.as_ptr(), path.len(), p, n) })
}

pub fn is_cache(dir: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read.
    call(|b| unsafe { (b.is_cache)(dir.as_ptr(), dir.len()) != 0 })
}

/// The answer's fields, after `ok` or `no`.
fn verdict(out: &str) -> Result<Vec<String>, String> {
    let mut parts = out.split(FIELD);
    match parts.next() {
        Some("ok") => Ok(parts.map(str::to_owned).collect()),
        _ => Err(parts.next().unwrap_or(STOPPED).into()),
    }
}

/// The kind (0 new, 1 reuse, 2 move), from, to, removable and built.
pub fn cache_plan(root: &str, home: &str, data: &str, game: &str, from: &str, picked: &str) -> Option<Result<Vec<String>, String>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe {
        (b.cache_plan)(root.as_ptr(), root.len(), home.as_ptr(), home.len(), data.as_ptr(), data.len(), game.as_ptr(), game.len(), from.as_ptr(), from.len(), picked.as_ptr(), picked.len(), p, n)
    })?;
    Some(verdict(&out))
}

fn done(out: Option<String>) -> Result<(), String> {
    match out {
        Some(why) if why.is_empty() => Ok(()),
        Some(why) => Err(why),
        None => Err(STOPPED.into()),
    }
}

pub fn cache_choose(root: &str, to: &str, pick: &str) -> Result<(), String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe { (b.cache_choose)(root.as_ptr(), root.len(), to.as_ptr(), to.len(), pick.as_ptr(), pick.len(), p, n) }))
}

/// The files (name under `root`, size, time) and the folders.
#[allow(clippy::type_complexity)]
pub fn cache_list(root: &str) -> Result<(Vec<(String, u64, u64)>, Vec<String>), String> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.cache_list)(root.as_ptr(), root.len(), p, n) }).ok_or(STOPPED)?;
    let mut all = records(&out);
    let first = all.next().unwrap_or_default();
    if first.first() != Some(&"ok") {
        return Err(first.get(1).copied().unwrap_or(STOPPED).into());
    }
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for r in all {
        match r[..] {
            ["f", name, size, time] => files.push((name.to_owned(), size.parse().map_err(|_| STOPPED)?, time.parse().map_err(|_| STOPPED)?)),
            ["d", name] => dirs.push(name.to_owned()),
            _ => return Err(STOPPED.into()),
        }
    }
    Ok((files, dirs))
}

fn lines(list: &[String]) -> String {
    list.join("\u{1e}")
}

pub fn copy_begin(to: &str, dirs: &[String]) -> Result<(), String> {
    let dirs = lines(dirs);
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe { (b.copy_begin)(to.as_ptr(), to.len(), dirs.as_ptr(), dirs.len(), p, n) }))
}

/// One file, copied and checked. `Err` says why, and whether a file was made.
pub fn copy_one(from: &str, to: &str, under: &str) -> Result<(), (bool, String)> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = once(|b, p, n| unsafe { (b.copy_one)(from.as_ptr(), from.len(), to.as_ptr(), to.len(), under.as_ptr(), under.len(), p, n) });
    let Some(out) = out else { return Err((true, STOPPED.into())) };
    match out.split(FIELD).collect::<Vec<_>>()[..] {
        ["ok"] => Ok(()),
        ["no", made, why] => Err((made == "1", why.into())),
        _ => Err((true, STOPPED.into())),
    }
}

pub fn copy_end(to: &str) -> Result<(), String> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe { (b.copy_end)(to.as_ptr(), to.len(), p, n) }))
}

pub fn copy_undo(to: &str, made: &[String], dirs: &[String]) {
    let (made, dirs) = (lines(made), lines(dirs));
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let _ = once(|b, p, n| unsafe { (b.copy_undo)(to.as_ptr(), to.len(), made.as_ptr(), made.len(), dirs.as_ptr(), dirs.len(), p, n) });
}

pub fn clear_one(from: &str, under: &str, size: u64, time: u64) -> bool {
    let time = time.to_string();
    // SAFETY: texts with their lengths, only read.
    call(|b| unsafe { (b.clear_one)(from.as_ptr(), from.len(), under.as_ptr(), under.len(), size, time.as_ptr(), time.len()) != 0 }).unwrap_or(false)
}

pub fn clear_dirs(from: &str, dirs: &[String]) {
    let dirs = lines(dirs);
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let _ = once(|b, p, n| unsafe { (b.clear_dirs)(from.as_ptr(), from.len(), dirs.as_ptr(), dirs.len(), p, n) });
}

pub fn saves_list(home: &str) -> Option<Vec<Backup>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.saves_list)(home.as_ptr(), home.len(), p, n) })?;
    records(&out)
        .map(|f| match f[..] {
            [name, before, files, bytes, changed] => Some(Backup {
                name: name.into(),
                before_restore: before == "1",
                files: files.parse().ok()?,
                bytes: bytes.parse().ok()?,
                changed: changed.parse().ok(),
            }),
            _ => None,
        })
        .collect()
}

pub fn saves_restore(home: &str, title: &str, name: &str, stamp: &str) -> Result<(), String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = once(|b, p, n| unsafe {
        (b.saves_restore)(home.as_ptr(), home.len(), title.as_ptr(), title.len(), name.as_ptr(), name.len(), stamp.as_ptr(), stamp.len(), p, n)
    });
    match out {
        Some(why) if why.is_empty() => Ok(()),
        Some(why) => Err(why),
        None => Err(format!("restoring stopped partway (Blood). Your saves from before are in save-backups\\before-restore-{stamp}")),
    }
}

fn release_in(out: &str) -> Option<Result<Release, String>> {
    Some(verdict(out).and_then(|f| match &f[..] {
        [version, url, sum, size] => Ok(Release { version: version.clone(), url: url.clone(), sum: sum.clone(), size: size.parse().unwrap_or(0) }),
        _ => Err(STOPPED.into()),
    }))
}

pub fn release_of(json: &str) -> Option<Result<Release, String>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.release_of)(json.as_ptr(), json.len(), p, n) })?;
    release_in(&out)
}

pub fn latest_release(curl: &str, address: &str) -> Option<Result<Release, String>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.latest_release)(curl.as_ptr(), curl.len(), address.as_ptr(), address.len(), p, n) })?;
    release_in(&out)
}

/// An answer that does the work is asked for once, with room for any message:
/// `answer` would ask again for a longer one.
fn once(f: impl Fn(&Blood, *mut u8, usize) -> u64) -> Option<String> {
    let mut out = vec![0u8; 1 << 16];
    let length = call(|b| f(b, out.as_mut_ptr(), out.len()))? as usize;
    out.truncate(length.min(out.len()));
    Some(String::from_utf8_lossy(&out).into_owned())
}

pub fn update_fetch(curl: &str, tar: &str, root: &str, url: &str, sum: &str, protocol: &str) -> Result<(), String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe {
        (b.update_fetch)(curl.as_ptr(), curl.len(), tar.as_ptr(), tar.len(), root.as_ptr(), root.len(), url.as_ptr(), url.len(), sum.as_ptr(), sum.len(), protocol.as_ptr(), protocol.len(), p, n)
    }))
}

/// `None`: Blood stopped partway, and what it moved aside is in `backup`.
pub fn update_apply(fresh: &str, root: &str, backup: &str, edited: &[(&str, &str)]) -> Option<Result<(), String>> {
    let edited = pack(&edited.iter().flat_map(|(n, t)| [(*n).to_owned(), (*t).to_owned()]).collect::<Vec<_>>());
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let why = once(|b, p, n| unsafe {
        (b.update_apply)(fresh.as_ptr(), fresh.len(), root.as_ptr(), root.len(), backup.as_ptr(), backup.len(), edited.as_ptr(), edited.len(), p, n)
    })?;
    Some(if why.is_empty() { Ok(()) } else { Err(why) })
}

pub fn file_sha(path: &str) -> Option<Option<String>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.file_sha)(path.as_ptr(), path.len(), p, n) })?;
    Some((!out.is_empty()).then_some(out))
}

pub fn mod_fetch(curl: &str, bin: &str, url: &str, protocol: &str, sum: &str) -> Result<(), String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe {
        (b.mod_fetch)(curl.as_ptr(), curl.len(), bin.as_ptr(), bin.len(), url.as_ptr(), url.len(), protocol.as_ptr(), protocol.len(), sum.as_ptr(), sum.len(), p, n)
    }))
}

pub fn mod_swap(bin: &str, on: bool, sum: &str) -> Result<(), String> {
    let on = u64::from(on);
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    done(once(|b, p, n| unsafe { (b.mod_swap)(bin.as_ptr(), bin.len(), on, sum.as_ptr(), sum.len(), p, n) }))
}

pub fn scrub(text: &str, user: &str, pc: &str, profile: &str) -> Option<String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    // About as long as what it is given.
    answer_of(text.len() + 4096, |b, p, n| unsafe { (b.scrub)(text.as_ptr(), text.len(), user.as_ptr(), user.len(), pc.as_ptr(), pc.len(), profile.as_ptr(), profile.len(), p, n) })
}

pub fn scrub_owned(text: &str) -> Option<String> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer_of(text.len() + 4096, |b, p, n| unsafe { (b.scrub_owned)(text.as_ptr(), text.len(), p, n) })
}

/// `1` and a file's text, or `0` and why not.
fn read_answer(out: String) -> std::io::Result<String> {
    match out.split_at_checked(1) {
        Some(("1", text)) => Ok(text.to_owned()),
        Some(("0", "NotFound")) => Err(std::io::ErrorKind::NotFound.into()),
        Some((_, why)) => Err(std::io::Error::other(why.to_owned())),
        None => Err(std::io::Error::other(STOPPED)),
    }
}

pub fn log_tail(path: &str, lines: usize, most: u64) -> Option<std::io::Result<String>> {
    let lines = lines as u64;
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.log_tail)(path.as_ptr(), path.len(), lines, most, p, n) }).map(read_answer)
}

pub fn log_head(path: &str, lines: usize) -> Option<std::io::Result<String>> {
    let lines = lines as u64;
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.log_head)(path.as_ptr(), path.len(), lines, p, n) }).map(read_answer)
}

pub fn newest_logs(dir: &str, most: usize) -> Option<Vec<String>> {
    let most = most as u64;
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.newest_logs)(dir.as_ptr(), dir.len(), most, p, n) })?;
    Some(out.split_terminator(RECORD).map(str::to_owned).collect())
}

/// One option's row as Blood says it (`blood/model.blood`).
pub struct Shown {
    pub value: String,
    pub unknown: Option<String>,
    pub default: Option<String>,
    pub locked: Option<String>,
    pub choices: Vec<String>,
}

/// Whether the texts hold none of the marks an answer is divided by.
pub fn unmarked(texts: &[&str]) -> bool {
    texts.iter().all(|t| !t.bytes().any(|b| (0x1d..=0x1f).contains(&b)))
}

pub fn rows(settings: &str, options: &str, env: &str, script: &str, table: &str) -> Option<Vec<Shown>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer_of(1 << 16, |b, p, n| unsafe {
        (b.rows)(settings.as_ptr(), settings.len(), options.as_ptr(), options.len(), env.as_ptr(), env.len(), script.as_ptr(), script.len(), table.as_ptr(), table.len(), p, n)
    })?;
    // Not the records of `records`: a value may be empty.
    out.split_terminator(RECORD)
        .map(|r| {
            let f: Vec<&str> = r.split(FIELD).collect();
            let [value, has_unknown, unknown, has_default, default, has_lock, locked, choices @ ..] = &f[..] else { return None };
            let some = |has: &str, text: &str| (has == "1").then(|| text.to_owned());
            Some(Shown {
                value: (*value).to_owned(),
                unknown: some(has_unknown, unknown),
                default: some(has_default, default),
                locked: some(has_lock, locked),
                choices: choices.iter().map(|c| (*c).to_owned()).collect(),
            })
        })
        .collect()
}

/// An option of options.ini alone: its key, value, and what the file says that is not taken.
pub fn start_rows(options: &str, keys: &str, start: &str) -> Option<Vec<(String, String, Option<String>)>> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer(|b, p, n| unsafe { (b.start_rows)(options.as_ptr(), options.len(), keys.as_ptr(), keys.len(), start.as_ptr(), start.len(), p, n) })?;
    out.split_terminator(RECORD)
        .map(|r| match r.split(FIELD).collect::<Vec<_>>()[..] {
            [key, value, bad, unknown] => Some((key.to_owned(), value.to_owned(), (bad == "1").then(|| unknown.to_owned()))),
            _ => None,
        })
        .collect()
}

/// The three files' new texts, or why nothing is changed.
pub fn apply(texts: [&str; 9]) -> Option<Result<[String; 3], String>> {
    let [a, b_, c, d, e, f, g, h, i] = texts;
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = answer_of(a.len() + b_.len() + c.len() + d.len() + 8192, |b, p, n| unsafe {
        (b.apply)(a.as_ptr(), a.len(), b_.as_ptr(), b_.len(), c.as_ptr(), c.len(), d.as_ptr(), d.len(), e.as_ptr(), e.len(), f.as_ptr(), f.len(), g.as_ptr(), g.len(), h.as_ptr(), h.len(), i.as_ptr(), i.len(), p, n)
    })?;
    match &out.split(FIELD).collect::<Vec<_>>()[..] {
        ["ok", settings, options, env] => Some(Ok([settings, options, env].map(|t| (*t).to_owned()))),
        ["no", why @ ..] => Some(Err(why.join(&FIELD.to_string()))),
        _ => None,
    }
}

pub fn frame_gen(settings: &str) -> Option<u32> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    answer(|b, p, n| unsafe { (b.frame_gen)(settings.as_ptr(), settings.len(), p, n) })?.parse().ok()
}

pub fn dlss_frame_gen(settings: &str) -> Option<bool> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    Some(answer(|b, p, n| unsafe { (b.dlss_frame_gen)(settings.as_ptr(), settings.len(), p, n) })? == "1")
}

/// A file's bytes (`blood/store.blood`), or why not.
pub fn read_file(path: &str) -> Option<std::io::Result<Vec<u8>>> {
    // SAFETY: a text with its length, only read; `p` is writable for `n`.
    let mut out = bytes_of(1 << 16, |b, p, n| unsafe { (b.read_file)(path.as_ptr(), path.len(), p, n) })?;
    if out.first() == Some(&b'1') {
        out.remove(0);
        return Some(Ok(out));
    }
    let why = String::from_utf8_lossy(out.get(1..)?).into_owned();
    Some(Err(if why == "NotFound" { std::io::ErrorKind::NotFound.into() } else { std::io::Error::other(why) }))
}

/// `None`: Rust is to do it. A write Blood stopped in is not done again.
pub fn write_file(path: &str, bytes: &[u8], folders: bool) -> Option<Result<(), String>> {
    let folders = u64::from(folders);
    // SAFETY: a text and bytes with their lengths, only read; `p` is writable for `n`.
    Some(done(once(|b, p, n| unsafe { (b.write_file)(path.as_ptr(), path.len(), bytes.as_ptr(), bytes.len(), folders, p, n) })))
}

/// The folder of the copies of what was there, if any was made.
pub fn commit(backups: &str, stamp: &str, files: &str) -> Result<Option<String>, String> {
    // SAFETY: texts with their lengths, only read; `p` is writable for `n`.
    let out = once(|b, p, n| unsafe { (b.commit)(backups.as_ptr(), backups.len(), stamp.as_ptr(), stamp.len(), files.as_ptr(), files.len(), p, n) });
    match out.as_deref().map(|o| o.split_once(FIELD)) {
        Some(Some(("ok", folder))) => Ok((!folder.is_empty()).then(|| folder.to_owned())),
        Some(Some(("no", why))) => Err(why.to_owned()),
        _ => Err(STOPPED.into()),
    }
}

#[cfg(test)]
mod tests;
