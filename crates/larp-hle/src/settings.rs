// GIMZZY - modified build, 2026-12-05
//! The layer's settings for the title (`larp_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F10, [`input`]).
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`larp_game::settings::When::Reset`).
//!
//! An option the title takes only at its start (the output size) is given
//! at the launch by its environment variable and is in neither the file nor
//! the menu (`larp_game::settings::Setting::at_launch`).

mod menu;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use larp_game::hooks::SettingsManager;
use larp_game::settings::file::{self, save};
use larp_game::settings::{BLOCK_SIZE, Kind, Pick, SETTINGS, Setting, Target, When, parse, setting_with_hdr_steps, size, size_of};

pub use menu::{BACK, CONFIRM, DOWN, FIRST_PERSON, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, TOGGLE, UP, capture, click, input, is_open, typed};

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        // LNX-xsp: a switch of the layer's own variables is read at the start, whatever the page.
        if matches!(self.def.target, Target::Switch(var, ..) if var != "LNX_FRAME_PACING") {
            return When::Start("the switch is read at the next start");
        }
        if matches!(self.def.key, "hdr_peak" | "hdr_full_frame" | "hdr_black_floor") {
            return When::Start("the HDR display parameters are read once at startup");
        }
        match self.def.when {
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !larp_gpu::dlss::live() => {
                When::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        if pick.is_none() && self.running.is_none()
            && let Some(value) = hdr_readout(self.def.target)
        {
            return format!("default ({value})");
        }
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            // LNX-xsp: a switch left at default shows what is on now (from extra-env.txt or the
            // launcher), as one of its own choices, not where it comes from.
            None if let Target::Switch(var, values, from) = self.def.target => {
                match std::env::var(var).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
                    Some(v) => match values.iter().position(|x| x.eq_ignore_ascii_case(&v)) {
                        Some(i) => format!("default ({})", self.def.choices.get(i).map_or(v.as_str(), |c| c.text)),
                        None => format!("default ({v})"),
                    },
                    None if from.contains("extra-env") || from.is_empty() => {
                        format!("default ({})", self.def.choices.first().map_or("off", |c| c.text))
                    }
                    None => format!("default ({from})"),
                }
            }
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = std::env::var(var).ok()?;
    let value = match s.target {
        Target::UpscalerScale => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (0.33..=1.0).contains(v)),
        Target::Field { .. } => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|r| (1..=1000).contains(r))
            .map(f64::from)
            // `LARP_FRAME_RATE=no cap`.
            .or_else(|| s.choices.iter().find(|c| s.key == "frame_rate" && c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value)),
        // One of the option's own values, by its text, or its number; off
        // also leaves the title's upscaler unhooked
        // (`larp_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" if s.target == Target::FrameGenerator => Some(3.0),
            "4" if s.target == Target::FrameGenerator => Some(4.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A percent, with or without the sign.
        Target::Fov => text.trim().trim_end_matches('%').trim().parse::<u32>().ok().filter(|n| (10..=300).contains(n)).map(|n| f64::from(n) / 100.0),
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        Target::HdrPaperWhite => text.trim().parse::<f64>().ok().filter(|v| (80.0..=2000.0).contains(v)),
        Target::Exposure => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (-2.0..=2.0).contains(v)),
        },
        // GIMZZY: 3.0 wrote "on" for keyboard icons.
        Target::KeyIcons if text.trim().eq_ignore_ascii_case("on") => Some(1.0),
        // One of the option's own values, by its text.
        Target::Reflex | Target::RayTracing | Target::Graphics | Target::Fullscreen | Target::MfgUnlock | Target::MfgUnlocker | Target::MemorySaver | Target::Speckle | Target::Theme(_) | Target::TextureCache | Target::KeyIcons | Target::VehicleCamera | Target::FirstPerson | Target::Switch(..) => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            "5" => Some(4.0),
            "6" => Some(5.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`).
        Target::OutputSize { .. } => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The levels down, 0 to 2, or one of the option's own values.
        Target::TextureDetail => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

/// GIMZZY: set once the file was read: the menu's later changes wait for the next start.
static SWITCHES_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use larp_gpu::reflex::{self, Mode};
    match target {
        Target::RayTracing => RT_MODE.store(value.map_or(2, |v| v as u8), std::sync::atomic::Ordering::Relaxed),
        Target::Graphics => {
            GFX_ULTRA.store(value == Some(1.0), std::sync::atomic::Ordering::Relaxed);
            GFX_LOWER.store(match value {
                Some(v) if v == 2.0 => 1,
                Some(v) if v == 3.0 => 2,
                _ => 0,
            }, std::sync::atomic::Ordering::Relaxed);
        }
        Target::Fullscreen => larp_gpu::ask_fullscreen(value == Some(1.0)),
        Target::MfgUnlock => larp_gpu::mfg_unlock::set(value == Some(1.0)),
        Target::MfgUnlocker => larp_gpu::mfg_unlocker::start(value.map(|v| v == 1.0)),
        Target::KeyIcons => larp_game::prompts::hook::set_icons(value.map_or(1, |v| v as u8)),
        // A switch of the layer's own variables: read by its parsers after this, at the start. A
        // default choice sets nothing, so what the launcher or `defaults` set stays.
        // LNX-xsp: taken at once.
        Target::Switch("LNX_FRAME_PACING", ..) => larp_gpu::frame::set_pacing(value.map(|v| v == 1.0)),
        Target::Switch(var, values, _) => {
            if let Some(v) = value.and_then(|v| values.get(v as usize)) {
                // SAFETY: the settings are read at the start before the title or the GPU runs, and a
                // later change from the menu is kept for the next start.
                if !SWITCHES_SET.load(std::sync::atomic::Ordering::Relaxed) {
                    unsafe { std::env::set_var(var, v) };
                    if var == "LARP_MEMORY_PRESET" {
                        memory_preset(v);
                    }
                }
            }
        }
        Target::VehicleCamera => crate::vehicle::set_auto_center_mode(crate::vehicle::AutoCenterMode::from_u8(value.map_or(1, |v| v as u8))),
        Target::FirstPerson => crate::firstperson::set(value.map_or(crate::firstperson::OFF, |v| v as u8)),
        Target::Fov => crate::fov::set(value.unwrap_or(1.0) as f32),
        Target::Speckle => larp_gpu::planes::ask_speckle(value.unwrap_or(1.0) >= 0.5),
        Target::Theme(which) => {
            larp_gpu::overlay::set_theme(usize::from(which), value.map_or(0, |v| v as usize));
        }
        Target::TextureCache => larp_gpu::mips::set_kept_mips_cap(value.unwrap_or(0.0) as u64),
        Target::MemorySaver => larp_gpu::memory_saver::set(match value {
            Some(1.0) => Some(false),
            Some(2.0) => Some(true),
            _ => None,
        }),
        Target::Reflex => reflex::set(match value {
            Some(0.0) => Mode::Off,
            Some(1.0) => Mode::On,
            Some(2.0) => Mode::Boost,
            // Default: off, as on the driver held the update thread so long the
            // card stood idle 1.3 ms more a frame (PERF-GF-*); but on with frame
            // generation, which adds latency Reflex wins back (applied after it).
            _ if larp_gpu::dlssfg::asked() > 0 => Mode::On,
            _ => Mode::Off,
        }),
        Target::FrameGeneration => {
            larp_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => larp_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => larp_gpu::dlss::ask_scale(value.unwrap_or(0.5)),
        Target::Sharpening => larp_gpu::sharpen::ask(value.unwrap_or(0.0)),
        Target::HdrPaperWhite => larp_gpu::hdr::set_paper_white(value.map(|nits| nits as f32)),
        Target::Exposure => larp_gpu::planes::ask_exposure(value.unwrap_or(0.0)),
        Target::FrameGenerator => larp_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::TextureDetail => larp_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn hdr_readout(target: Target) -> Option<String> {
    use larp_gpu::hdr;
    if !hdr::hdr_active() { return None; }
    match target {
        Target::HdrPaperWhite => Some(format!("{:.0} nits", hdr::paper_white())),
        Target::Switch("LARP_HDR_MAX_NITS", ..) => Some(format!("{:.0} nits", hdr::display_info()?[1])),
        Target::Switch("LARP_HDR_FULL_FRAME_NITS", ..) => Some(format!("{:.0} nits", hdr::display_info()?[2])),
        Target::Switch("LARP_HDR_MIN_NITS", ..) => Some(format!("{:.4} nits", hdr::display_info()?[0])),
        _ => None,
    }
}

fn ours_status(target: Target) -> String {
    if let Some(value) = hdr_readout(target) {
        return format!("HDR in this session: {value}");
    }
    match target {
        Target::MfgUnlock => larp_gpu::mfg_unlock::status(),
        Target::MfgUnlocker => larp_gpu::mfg_unlocker::status(),
        Target::Fov | Target::Fullscreen | Target::MemorySaver | Target::Speckle | Target::Theme(_) | Target::TextureCache | Target::KeyIcons | Target::VehicleCamera | Target::FirstPerson | Target::Switch(..) => String::new(),
        Target::Reflex => larp_gpu::reflex::status(),
        Target::FrameGeneration => larp_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => larp_gpu::dlss::status(),
        Target::Sharpening => larp_gpu::sharpen::status(),
        Target::HdrPaperWhite => String::new(),
        Target::Exposure => larp_gpu::planes::exposure_status(),
        Target::FrameGenerator => larp_gpu::dlssfg::status(),
        Target::TextureDetail => larp_gpu::cardmem::texture_drop_status(),
        Target::Field { .. } | Target::OutputSize { .. } | Target::RayTracing | Target::Graphics => String::new(),
    }
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
pub fn load(path: PathBuf) {
    let text = match std::fs::read(&path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            // Not UTF-8 (saved as ANSI): read with those characters replaced. Left unread, the menu's
            // next change would write a file of that one value over all the others.
            Err(e) => {
                tracing::warn!(
                    "settings: {} is not UTF-8; read with its other characters replaced",
                    path.display()
                );
                String::from_utf8_lossy(e.as_bytes()).into_owned()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => tracing::info!(
                    "settings: {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(setting_with_hdr_steps)
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        if file::RETIRED.contains(&e.key) {
            continue;
        }
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        if o.def.at_launch() {
            // Not read from the file; `default` there asks for nothing.
            if !e.value.eq_ignore_ascii_case("default") {
                tracing::warn!(
                    "settings: {} line {}: {} is given at the launch ({}), not in this file; ignored",
                    path.display(),
                    e.line,
                    e.key,
                    o.def.env.unwrap_or_default()
                );
            }
            continue;
        }
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    for o in &mut opts {
        o.running = o.wanted;
    }
    // Reflex last: its default follows frame generation (see `ours`).
    for reflex in [false, true] {
        for o in opts.iter().filter(|o| matches!(o.def.target, Target::Reflex) == reflex) {
            ours(o.def.target, o.written());
        }
    }
    SWITCHES_SET.store(true, std::sync::atomic::Ordering::Relaxed);
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    let mut said = if set.is_empty() {
        format!("settings: {}: every option at default (the title's own values)", path.display())
    } else {
        larp_core::logging::listed(
            &format!("settings: {}: {} of {} options set:", path.display(), set.len(), opts.iter().filter(|o| !o.def.at_launch()).count()),
            &set,
        )
    };
    if !fixed.is_empty() {
        said.push('\n');
        said.push_str(&larp_core::logging::listed("  fixed by the environment:", &fixed));
    }
    tracing::info!("{said}");
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        let given = match &o.env {
            Some((_, v)) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            None => "the title's own, its saved setting".to_owned(),
        };
        tracing::info!("resolution: the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
    });
}

/// The output size this run asks for (the environment's); `None` where the
/// title keeps its own saved one. Known from [`load`] on.
pub fn output_size() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    let o = s.opts.iter().find(|o| matches!(o.def.target, Target::OutputSize { .. }))?;
    o.env.as_ref().map(|(_, v)| size_of(*v))
}

/// `LARP_UI_PLANE=on`: the title's interface in its own plane at a 4K output
/// too (off unset: at 4K it is drawn into the picture, as the stock budget
/// expects). With it the picture frame generation is handed as HUD-less is
/// truly without the HUD, so the HUD and the minimap are not moved with the
/// world in generated frames; the back-buffer block grows by the plane's two
/// 4K buffers (`apps/larp` hooks' `backbuffer_budget`).
pub fn ui_plane_at_4k() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("LARP_UI_PLANE").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "1" | "4k"))
    })
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        larp_gpu::on_report(count::report);
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use larp_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::Exposure
            | Target::HdrPaperWhite
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::RayTracing
            | Target::Graphics
            | Target::Fullscreen
            | Target::MfgUnlock
            | Target::MfgUnlocker
            | Target::MemorySaver
            | Target::Speckle
            | Target::Theme(_)
            | Target::TextureCache
            | Target::FirstPerson
            | Target::Fov
            | Target::KeyIcons
            | Target::VehicleCamera
            | Target::Switch(..)
            | Target::TextureDetail => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
                // Local change: an output other than 3840x2160 keeps the UI laid out at 4K (the
                // title's legacy UI flag and size) and scaled onto the output.
                if (w, h) != (3840, 2160) {
                    write(block, 0x638, Kind::Bool, 1.0);
                    write(block, 0x63c, Kind::U32, 3840.0);
                    write(block, 0x640, Kind::U32, 2160.0);
                }
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::Exposure
            | Target::HdrPaperWhite
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::RayTracing
            | Target::Graphics
            | Target::Fullscreen
            | Target::MfgUnlock
            | Target::MfgUnlocker
            | Target::MemorySaver
            | Target::Speckle
            | Target::Theme(_)
            | Target::TextureCache
            | Target::FirstPerson
            | Target::Fov
            | Target::KeyIcons
            | Target::VehicleCamera
            | Target::Switch(..)
            | Target::TextureDetail => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let mut ours = Vec::new();
    // The title's own value of every field the layer knows, once: what its console preset holds,
    // so a change can be told from no change (`settings       the title's own values: ...`).
    let mut own = Vec::new();
    for o in &mut s.opts {
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        if first {
            own.push(format!("{}={}", o.def.key, o.number(was)));
        }
        // `graphics = performance` or `low` counts from the title's own value, so the
        // value kept at the first look is the base (a later look reads what was written here).
        let own_value = if first { was } else { o.title.unwrap_or(was) };
        // `LNX_FPS_MODE`'s options, under the player's own.
        let fps_mode = std::env::var("LNX_FPS_MODE").ok();
        let custom = larp_game::settings::fps_custom(|name| std::env::var(name).ok());
        let fps = || larp_game::settings::fps_option(fps_mode.as_deref(), o.def.key);
        let mut written = ultra(o.def).or_else(|| o.written()).or_else(fps).or_else(|| {
            o.def.page.is_title_quality()
                .then(|| lower(o.def.key, GFX_LOWER.load(std::sync::atomic::Ordering::Relaxed), own_value))
                .flatten()
        });
        if o.def.key == "taa" {
            written = taa(written, own_value);
        }
        // FPS mode's draw distances are a share of what would be there, taken from the choice or
        // the title's own value, never from `was`: that may be what was written last time.
        if let Some(v) = larp_game::settings::fps_distance(fps_mode.as_deref(), o.def.key, written.unwrap_or(own_value), custom) {
            written = Some(v);
        }
        match floor(o.def.key, written, was) {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("LARP_FRAME_RATE") && o.env.is_some() && was != v {
                    tracing::info!(
                        "frame rate: the title's settings held a cap of {was} frames a second: made {v} (LARP_FRAME_RATE)"
                    );
                }
            }
        }
    }
    // SAFETY: the caller's block, writable.
    // The frame-rate cap as it stands, for Reflex's frame limiter (`LARP_REFLEX_LIMIT`).
    if let Some((at, kind)) = SETTINGS.iter().find(|d| d.key == "frame_rate").and_then(|d| match d.target {
        Target::Field { at, kind } => Some((at, kind)),
        _ => None,
    }) {
        // SAFETY: inside the block (the table), by the caller.
        larp_gpu::reflex::set_frame_cap(unsafe { read(block, at, kind) });
    }
    unsafe { ui_layout(block, first) };
    if first {
        tracing::info!("{}", larp_core::logging::listed("settings: the title's own values:", &own));
        let head = if ours.is_empty() { "nothing of ours in it" } else { "ours put in:" };
        tracing::info!("{}", larp_core::logging::listed(&format!("settings: the title's first settings apply: {head}"), &ours));
    }
}

/// The output size this run's first settings apply made current: the size
/// the title makes its targets at, once (`(0, 0)` before it).
static RUN_OUTPUT: std::sync::Mutex<(u32, u32)> = std::sync::Mutex::new((0, 0));

/// Called once with the run's output size at the first settings apply,
/// before the title makes its back buffers ([`on_output`]).
static ON_OUTPUT: std::sync::OnceLock<Box<dyn Fn(u32, u32) + Send + Sync>> = std::sync::OnceLock::new();

/// `f` is called once with the run's output size, at the title's first
/// settings apply: the size whichever way it was chosen (the environment,
/// or the title's own saved one), for what must be sized from it
/// before the title makes its back buffers (`apps/larp` hooks'
/// `backbuffer_budget`).
pub fn on_output(f: impl Fn(u32, u32) + Send + Sync + 'static) {
    let _ = ON_OUTPUT.set(Box::new(f));
}

/// Retail b99f876b: the UI plane (the video settings' `uiOverlay` +0x638 and
/// `uiResolution` +0x63C, +0x640). With it on, the title makes a second set
/// of back buffers at that size, draws its interface into it and hands both
/// planes over (`larp_gpu` planes stretches each over the window). With an
/// output other than 4K it is on at 4K, as the back-buffer budget sized for
/// that output expects (`apps/larp` hooks' `backbuffer_budget`); at 4K it is
/// off, as the stock budget expects (a flag the title saved from a run at
/// another size would otherwise stay on). The size is the run's, from its
/// first apply: the title makes its back buffers once.
///
/// # Safety
/// `block` must be the title's settings block, writable.
unsafe fn ui_layout(block: *mut u8, first: bool) {
    let Some((width_at, height_at)) = SETTINGS.iter().find_map(|d| match d.target {
        Target::OutputSize { width_at, height_at } => Some((width_at, height_at)),
        _ => None,
    }) else {
        return;
    };
    let mut run = RUN_OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: inside the block (the table), by the caller.
    unsafe {
        if first {
            *run = (read(block, width_at, Kind::U32) as u32, read(block, height_at, Kind::U32) as u32);
            tracing::info!(
                "ui layout: output {}x{}; the title's UI plane as it came: on {}, {}x{}",
                run.0,
                run.1,
                read(block, 0x638, Kind::Bool),
                read(block, 0x63C, Kind::U32),
                read(block, 0x640, Kind::U32)
            );
            if ui_plane_at_4k() && *run == (3840, 2160) {
                tracing::info!("ui layout: the UI plane kept on at a 4K output (LARP_UI_PLANE): the HUD stays out of generated frames");
            }
            if let Some(f) = ON_OUTPUT.get() {
                f(run.0, run.1);
            }
        }
        match *run {
            (0, _) | (_, 0) => {}
            (3840, 2160) if !ui_plane_at_4k() => write(block, 0x638, Kind::Bool, 0.0),
            _ => {
                write(block, 0x638, Kind::Bool, 1.0);
                write(block, 0x63C, Kind::U32, 3840.0);
                write(block, 0x640, Kind::U32, 2160.0);
            }
        }
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`larp_game::settings::When::Reset`).
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    if !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = pick.map(|i| o.def.choices[i].value).or(o.title)
        {
            let v = if o.def.key == "taa" { taa(Some(v), o.title.unwrap_or(v)).unwrap_or(v) } else { v };
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    tracing::info!(
        "settings: given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

/// Ray tracing mode (0 off, 1 reduced, 2 full) and whether graphics are held at ultra: the F10 options.
static RT_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
static GFX_ULTRA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// GIMZZY `graphics = ultra` (options.ini, `LARP_GRAPHICS=ultra`): every one of the title's quality
/// settings that has an ultra level, and its ray-traced switches, is held at its highest, whatever the
/// file or the menu says. Costs frame rate; upscaler, frame rate and resolution are left alone.
fn ultra(def: &Setting) -> Option<f64> {
    if !GFX_ULTRA.load(std::sync::atomic::Ordering::Relaxed) || !def.page.is_title_quality() {
        return None;
    }
    let top = def.choices.last()?;
    (top.text == "ultra" || (def.key.starts_with("rt_") && top.text == "on")).then_some(top.value)
}

/// LNX-xsp: the title's TAA setting stays on while DLSS, FSR or XeSS upscales
/// (`LNX_TAA_GUARD=0`: not). At 0 the title stops its camera jitter and holds
/// the frame phase its shadow noise turns by, so the upscaler gets the same
/// noise every frame and has nothing to average: ragged, grainy sun shadows.
/// Its own TAA pass does not run then, the upscaler answers in its place.
fn taa_guard() -> bool {
    std::env::var("LNX_TAA_GUARD").map_or(true, |v| v.trim() != "0")
}

/// What `taa` is written as in this run, from the player's `written` and the title's `title`.
fn taa(written: Option<f64>, title: f64) -> Option<f64> {
    let guard = taa_guard();
    let bypass = std::env::var("LARP_BYPASS_GAME_TAA").is_ok_and(|v| v.trim() == "1");
    let upscaling = if guard { larp_gpu::dlss::asked() } else { larp_gpu::dlss::on() };
    let v = taa_of(written, title, upscaling, guard, bypass);
    if guard && upscaling && (bypass || written == Some(0.0)) {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                "settings: taa = 0 and \"Skip the game's TAA\" are ignored while an upscaler runs: it needs the title's camera jitter (LNX_TAA_GUARD=0 obeys them)"
            );
        });
    }
    v
}

fn taa_of(written: Option<f64>, title: f64, upscaling: bool, guard: bool, bypass: bool) -> Option<f64> {
    match (guard, upscaling) {
        // The title's own value, or the console's 2 where that is off too.
        (true, true) if written.unwrap_or(title) <= 0.0 => Some(if title > 0.0 { title } else { 2.0 }),
        // GIMZZY (DelusionFix's switch): off while an upscaler runs, unless the player set it.
        (false, true) if bypass => written.or(Some(0.0)),
        _ => written,
    }
}

/// The upscaler was changed in the menu: a `taa` of 0 is given to the title
/// again, as whether it is obeyed goes by the upscaler ([`taa`]).
fn taa_again(opts: &mut [Opt]) {
    if let Some(o) = opts.iter_mut().find(|o| o.def.key == "taa" && o.written() == Some(0.0))
        && taa_guard()
    {
        o.queued.get_or_insert(o.running);
        QUEUED.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod taa_tests {
    use super::{Opt, SETTINGS, taa_again, taa_of};

    #[test]
    fn an_upscaler_keeps_it_on() {
        // A 0 of the player's, of the title's own, and the skip switch.
        assert_eq!(taa_of(Some(0.0), 2.0, true, true, false), Some(2.0));
        assert_eq!(taa_of(Some(0.0), 1.0, true, true, true), Some(1.0));
        assert_eq!(taa_of(None, 0.0, true, true, false), Some(2.0));
        assert_eq!(taa_of(None, 2.0, true, true, true), None);
        // On stays as chosen.
        assert_eq!(taa_of(Some(1.0), 2.0, true, true, false), Some(1.0));
    }

    #[test]
    fn without_an_upscaler_the_player_decides() {
        assert_eq!(taa_of(Some(0.0), 2.0, false, true, false), Some(0.0));
        assert_eq!(taa_of(None, 2.0, false, true, true), None);
    }

    #[test]
    fn the_guard_off_is_the_old_way() {
        assert_eq!(taa_of(Some(0.0), 2.0, true, false, false), Some(0.0));
        assert_eq!(taa_of(None, 2.0, true, false, true), Some(0.0));
        assert_eq!(taa_of(Some(2.0), 2.0, true, false, true), Some(2.0));
        assert_eq!(taa_of(None, 2.0, true, false, false), None);
    }

    #[test]
    fn a_new_upscaler_gives_a_zero_again() {
        let def = SETTINGS.iter().find(|s| s.key == "taa").unwrap();
        let opt = |running, queued| [Opt { def, wanted: running, running, queued, title: Some(2.0), env: None }];
        let zero = def.choices.iter().position(|c| c.value == 0.0);
        let mut on = opt(None, None);
        taa_again(&mut on);
        assert_eq!(on[0].queued, None);
        let mut off = opt(zero, None);
        taa_again(&mut off);
        assert_eq!(off[0].queued, Some(zero));
        // A change that already waits is kept.
        let mut waiting = opt(zero, Some(None));
        taa_again(&mut waiting);
        assert_eq!(waiting[0].queued, Some(None));
    }
}

/// `graphics = performance` (1) or `low` (2), for slower cards: the title's quality
/// settings that cost the card most, lowered from the title's own value `title`.
/// Performance: one level under the title's (counted from ultra at most, never under low), and
/// the detail distances at 0.75. Low: the lowest level, distances at 0.5. Ray tracing has its own
/// setting and textures cost memory, not frame rate: both are left alone. `None`: not lowered.
static GFX_LOWER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const LOWERED_LEVELS: &[&str] = &[
    "lighting_quality",
    "global_illumination_quality",
    "volumetrics_quality",
    "water_quality",
    "particle_quality",
    "reflection_quality",
    "mirror_quality",
    "local_shadow_quality",
    "directional_shadow_quality",
    "subsurface_scatter_quality",
    "alpha_transmission",
    "tessellation",
    "decal_quality",
    "deepsurface_quality",
    "fur_display_quality",
    "hair_simulation_quality",
];
const LOWERED_DISTANCES: &[&str] = &["lod_scale", "grass_lod"];

fn lower(key: &str, level: u8, title: f64) -> Option<f64> {
    if level == 0 || !title.is_finite() {
        return None;
    }
    let to = if LOWERED_LEVELS.contains(&key) {
        if level == 1 { (title.min(3.0) - 1.0).max(0.0) } else { 0.0 }
    } else if LOWERED_DISTANCES.contains(&key) {
        if level == 1 { 0.75 } else { 0.5 }
    } else {
        return None;
    };
    // Never raise: a title value already at or under the aim stays.
    (to < title).then_some(to)
}

#[cfg(test)]
mod lower_tests {
    use super::lower;

    #[test]
    fn performance_is_one_level_down_and_low_is_the_lowest() {
        assert_eq!(lower("lighting_quality", 0, 1.0), None);
        assert_eq!(lower("lighting_quality", 1, 1.0), Some(0.0));
        assert_eq!(lower("local_shadow_quality", 1, 2.0), Some(1.0));
        assert_eq!(lower("local_shadow_quality", 2, 2.0), Some(0.0));
        // The console's 4 (over ultra) counts as ultra.
        assert_eq!(lower("volumetrics_quality", 1, 4.0), Some(2.0));
        assert_eq!(lower("volumetrics_quality", 2, 4.0), Some(0.0));
        // Already at low: nothing to write.
        assert_eq!(lower("reflection_quality", 1, 0.0), None);
        assert_eq!(lower("reflection_quality", 2, 0.0), None);
    }

    #[test]
    fn distances_go_down_only() {
        assert_eq!(lower("lod_scale", 1, 1.0), Some(0.75));
        assert_eq!(lower("grass_lod", 2, 1.0), Some(0.5));
        assert_eq!(lower("lod_scale", 1, 0.5), None);
        assert_eq!(lower("lod_scale", 2, 0.5), None);
    }

    #[test]
    fn ray_tracing_textures_and_the_rest_are_left_alone() {
        for key in ["rt_directional_shadows", "rt_dynamic_shadows", "texture_quality", "tex_lod_scale_global", "taa", "motion_blur", "bvh_quality"] {
            assert_eq!(lower(key, 1, 3.0), None, "{key}");
            assert_eq!(lower(key, 2, 3.0), None, "{key}");
        }
        assert_eq!(lower("lighting_quality", 1, f64::NAN), None);
    }

    /// Every key named here is a setting the layer knows, with the levels or distances expected.
    #[test]
    fn every_lowered_key_is_a_known_setting_that_holds_the_value() {
        for key in super::LOWERED_LEVELS.iter().chain(super::LOWERED_DISTANCES) {
            let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == *key).unwrap_or_else(|| panic!("{key} is no setting"));
            for level in [1, 2] {
                for title in [1.0, 2.0, 3.0, 4.0] {
                    if let Some(v) = lower(key, level, title) {
                        assert!(def.choices.iter().any(|c| c.value == v), "{key}: {v} is no choice");
                    }
                }
            }
        }
    }
}

/// What `key` is written as: `written` (ours, or `None` to leave the title's `title`), raised
/// to a floor for the settings that have one. Ray-traced sun shadows run at Medium (1) at
/// least: at Low they left 16 x 16 tile staircases on people and surfaces that grew over a
/// run (players' report; LA2..SB2, 2026-12-05); Medium (SB4) and High (SB3) did not.
fn floor(key: &str, written: Option<f64>, title: f64) -> Option<f64> {
    const RT_SUN_SHADOWS_MIN: f64 = 1.0;
    // GIMZZY ray tracing (F10, `ray_tracing`, LARP_RAY_TRACING): reduced turns the title's ray-traced
    // shadows off, off turns every one of its ray-traced switches off.
    match RT_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        0 if key.starts_with("rt_") => return Some(0.0),
        1 if key.starts_with("rt_") && key.ends_with("_shadows") => return Some(0.0),
        _ => {}
    }
    if key == "rt_directional_shadows" && written.unwrap_or(title) < RT_SUN_SHADOWS_MIN {
        return Some(RT_SUN_SHADOWS_MIN);
    }
    written
}

#[cfg(test)]
mod floor_tests {
    use super::floor;

    #[test]
    fn rt_sun_shadows_never_below_medium() {
        assert_eq!(floor("rt_directional_shadows", None, 0.0), Some(1.0));
        assert_eq!(floor("rt_directional_shadows", None, 1.0), None);
        assert_eq!(floor("rt_directional_shadows", None, 2.0), None);
        assert_eq!(floor("rt_directional_shadows", Some(0.0), 3.0), Some(1.0));
        assert_eq!(floor("rt_directional_shadows", Some(3.0), 0.0), Some(3.0));
        assert_eq!(floor("rt_local_shadows", None, 0.0), None);
        assert_eq!(floor("rt_dynamic_shadows", None, 1.0), None);
        assert_eq!(floor("rt_dynamic_shadows", Some(1.0), 0.0), Some(1.0));
    }
}

/// LNX-xsp: F10 > LNX fixes > Memory preset. Sets the memory switches for a card's size, each
/// only where nothing set it yet (extra-env.txt, the launcher or an F10 choice keep theirs).
/// Starting points, not measured per card.
fn memory_preset(which: &str) {
    for &(var, value) in preset_values(which) {
        if std::env::var_os(var).is_none() {
            // SAFETY: as for the switches: at the start, before the title or the GPU runs.
            unsafe { std::env::set_var(var, value) };
        }
    }
    tracing::info!(preset = which, "memory preset applied where the switches were not set");
}

fn preset_values(which: &str) -> &'static [(&'static str, &'static str)] {
    match which {
        "8gb" => &[("LARP_STREAM_FOLLOW", "1"), ("LARP_TEX_PACK", "tighter"), ("LARP_KEPT_MIPS_MB", "0")],
        "12gb" => &[("LARP_TEX_PACK", "blocks"), ("LARP_KEPT_MIPS_MB", "1024")],
        "16gb" => &[("LARP_TEX_PACK", "off"), ("LARP_KEPT_MIPS_MB", "2048")],
        _ => &[],
    }
}

#[cfg(test)]
mod preset_tests {
    #[test]
    fn presets_name_only_known_switches() {
        for p in ["8gb", "12gb", "16gb"] {
            assert!(!super::preset_values(p).is_empty());
            for (var, _) in super::preset_values(p) {
                assert!(larp_game::settings::SETTINGS.iter().any(|s| matches!(s.target, larp_game::settings::Target::Switch(v, ..) if v == *var)), "{var}");
            }
        }
        assert!(super::preset_values("off").is_empty());
    }
}

#[cfg(test)]
mod upscaler_tests {
    use larp_gpu::dlss;

    /// The menu's numbers are the layer's upscalers.
    #[test]
    fn the_menu_and_the_layer_number_the_upscalers_alike() {
        let menu = larp_game::settings::SETTINGS.iter().find(|s| s.key == "upscaler").expect("the upscaler's entry");
        let asks: Vec<(&str, u32)> = menu.choices.iter().map(|c| (c.text, c.value as u32)).collect();
        assert_eq!(
            asks,
            [
                ("off", dlss::OWN),
                ("dlss", dlss::DLSS),
                ("fsr", dlss::FSR),
                ("dlss-rr", dlss::DLSS_RR),
                ("xess", dlss::XESS)
            ]
        );
    }
}

#[cfg(test)]
mod fps_apply_tests {
    use larp_game::settings::BLOCK_SIZE;

    /// `LNX_FPS_MODE`'s distances are a share of what is chosen (a new
    /// settings.ini says `lod_scale = 1`), taken once however often the title applies.
    #[test]
    fn the_share_is_of_the_chosen_distance_and_taken_once() {
        let dir = std::env::temp_dir().join(format!("lnx-fps-apply-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.ini");
        std::fs::write(&file, "lod_scale = 1\ngrass_lod = default\n").unwrap();
        // SAFETY: no other test reads or writes this variable, or the loaded settings.
        unsafe { std::env::set_var("LNX_FPS_MODE", "1") };
        super::load(file);
        let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = copy.as_mut_ptr().cast::<u8>();
        // SAFETY: two floats inside the block (the table's offsets).
        unsafe {
            block.add(0x524).cast::<f32>().write(1.0);
            block.add(0x518).cast::<f32>().write(2.0);
        }
        for _ in 0..3 {
            // SAFETY: our block, BLOCK_SIZE bytes, ours alone.
            unsafe { super::applying(block) };
        }
        // SAFETY: as above.
        let (objects, grass) = unsafe { (block.add(0x524).cast::<f32>().read(), block.add(0x518).cast::<f32>().read()) };
        std::fs::remove_dir_all(dir).ok();
        assert_eq!((objects, grass), (0.8, 1.6));
    }
}
