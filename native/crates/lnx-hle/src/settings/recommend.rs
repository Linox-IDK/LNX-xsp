//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The card's kind, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Rtx20,
    Rtx30,
    Rtx40,
    Rtx50,
    /// An NVIDIA card without ray tracing (GTX): the release builds do not start on it.
    NvidiaOld,
    /// Radeon RX 6000.
    Rdna2,
    /// Radeon RX 7000.
    Rdna3,
    /// Radeon RX 9000.
    Rdna4,
    /// A Radeon before the RX 6000 (no ray tracing) or one built into a processor.
    AmdOther,
    /// Arc B-series.
    ArcB,
    /// Arc A-series: lacks a D3D12 feature the layer needs.
    ArcA,
    IntelOther,
    Unknown,
}

/// The card's own memory, as the table groups it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Under 6 GB.
    Small,
    Gb6,
    Gb8,
    /// 10 to 12 GB.
    Gb12,
    /// 16 GB and more.
    Gb16,
}

impl Tier {
    /// Its name in the JSON.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Small => "under-6gb",
            Self::Gb6 => "6gb",
            Self::Gb8 => "8gb",
            Self::Gb12 => "10-12gb",
            Self::Gb16 => "16gb-plus",
        }
    }
}

/// The card's family, by its driver's name for it.
pub fn family(hw: &Hardware) -> Family {
    let name = hw.gpu.to_ascii_uppercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // The number after `tag` ("RX 6700 XT" -> 6700).
    let number_after = |tag: &str| -> Option<u32> {
        let rest = &name[name.find(tag)? + tag.len()..];
        rest.trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    };
    // An Arc model: its letter, then three or four digits (A770, B580).
    let arc_model = |letter: char| {
        words.iter().any(|w| {
            w.len() >= 4 && w.starts_with(letter) && w[1..4].chars().all(|c| c.is_ascii_digit())
        })
    };
    match hw.vendor {
        Vendor::Nvidia => {
            let workstation = name.contains("QUADRO");
            match number_after("RTX") {
                // "RTX 2000 Ada Generation": a workstation Ada card.
                _ if words.contains(&"ADA") => Family::Rtx40,
                Some(n) if (5000..6000).contains(&n) && !workstation => Family::Rtx50,
                Some(n) if (4000..5000).contains(&n) && !workstation => Family::Rtx40,
                Some(n) if (3000..4000).contains(&n) => Family::Rtx30,
                Some(n) if (2000..3000).contains(&n) => Family::Rtx20,
                // RTX A2000 and the like, Quadro RTX, Titan RTX.
                _ if name.contains("RTX") => Family::Rtx30,
                _ => Family::NvidiaOld,
            }
        }
        Vendor::Amd => match number_after("RX") {
            Some(n) if n >= 9000 => Family::Rdna4,
            Some(n) if n >= 7000 => Family::Rdna3,
            Some(n) if n >= 6000 => Family::Rdna2,
            _ => Family::AmdOther,
        },
        Vendor::Intel if words.contains(&"ARC") && arc_model('B') => Family::ArcB,
        Vendor::Intel if words.contains(&"ARC") && arc_model('A') => Family::ArcA,
        Vendor::Intel => Family::IntelOther,
        Vendor::Other => Family::Unknown,
    }
}

/// The tier of a card's memory in MiB. A driver reports a little under the
/// nominal size (an 8 GB card as 8031 MiB), so each bound sits well under it.
pub const fn tier(vram_mb: u64) -> Tier {
    match vram_mb {
        0..5500 => Tier::Small,
        5500..7000 => Tier::Gb6,
        7000..9000 => Tier::Gb8,
        9000..13500 => Tier::Gb12,
        _ => Tier::Gb16,
    }
}

/// The launcher's bound for Series X: from 11 GB of the card's own memory
/// (`launcher/src-tauri/src/pcsetup.rs`, `recommended_preset`: Series S under
/// 11 GB, Series X from it), so the game's table and the launcher agree. Under
/// it the table proposes Series S; from it the console is left alone.
pub const SERIES_X_FROM_MB: u64 = 11 * 1024;

/// Where a line's key is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// `settings.ini`: an option of `lnx_game::settings::SETTINGS`.
    Settings,
    /// The menu's own file (`menu_style.ini`): the console and the budgets,
    /// which the launcher gives on the command line instead.
    Menu,
}

impl Place {
    /// The file's name, for the JSON.
    pub const fn file(self) -> &'static str {
        match self {
            Self::Settings => "settings.ini",
            Self::Menu => "menu_style.ini",
        }
    }
}

/// When a line applies, by what is set now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// Whenever the value differs.
    Always,
    /// Only while a number of MiB above this is set.
    AboveMb(u64),
    /// Only while this value is set (a choice the player made is kept).
    Is(&'static str),
}

/// One recommended `key = value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub place: Place,
    pub key: &'static str,
    pub value: &'static str,
    pub guard: Guard,
    /// The message key of its reason.
    pub why: &'static str,
    /// What it rests on (player reports, measurements), for the JSON.
    pub source: &'static str,
}

/// What the layer does not set itself: said, never done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advice {
    /// NVIDIA's shader heap is at the driver's default: `lnx nv-profile --mb`.
    Heap(u32),
    /// Multi frame generation tools are the player's to install.
    ThirdPartyFrameGeneration,
    /// OptiScaler on Radeon: known crashes.
    OptiScalerOnAmd,
    /// Radeon: menus that close by themselves.
    AmdMenus,
    ArcA,
    ArcB,
    /// No ray tracing: the release builds do not start.
    NoRayTracing,
    /// A GTX 16: the game starts, with ray tracing off (DirectX ray tracing 1.0).
    Gtx16,
    /// A processor's own graphics picked instead of the card.
    Integrated,
    /// 16 GB of system memory or less.
    LowMemory,
    /// Eight logical processors or fewer.
    FewThreads,
    /// No reports from a Steam Deck.
    SteamDeck,
}

impl Advice {
    /// Its message key, also its id in the JSON.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Heap(_) => "recommend.advice.heap",
            Self::ThirdPartyFrameGeneration => "recommend.advice.fg_third_party",
            Self::OptiScalerOnAmd => "recommend.advice.optiscaler_amd",
            Self::AmdMenus => "recommend.advice.amd_menus",
            Self::ArcA => "recommend.advice.arc_a",
            Self::ArcB => "recommend.advice.arc_b",
            Self::NoRayTracing => "recommend.advice.no_rt",
            Self::Gtx16 => "recommend.advice.gtx16",
            Self::Integrated => "recommend.advice.igpu",
            Self::LowMemory => "recommend.advice.ram16",
            Self::FewThreads => "recommend.advice.cpu",
            Self::SteamDeck => "recommend.advice.deck",
        }
    }

    /// Its words. The rows and the page of the menu it sends to are named as the menu names them, wherever they are.
    pub fn text(self) -> String {
        use lnx_core::i18n::{format, text};
        let page = |row: &str| text(super::look::page_of(row).unwrap_or("look.tab.advanced"));
        match self {
            Self::Heap(mb) => format(self.key(), &[&mb, &page("*heap"), &text("look.heap.label")]),
            Self::AmdMenus => {
                let [card, stream] = ["look.start.card_budget.label", "look.start.stream_budget.label"].map(text);
                format(self.key(), &[&card, &stream, &page("+stream_budget")])
            }
            _ => text(self.key()).to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub family: Family,
    pub tier: Tier,
    pub lines: Vec<Line>,
    pub advice: Vec<Advice>,
}

/// Whether the card runs the game at 4K as it is, so that no smaller size is proposed for a 4K display: 61 frames a
/// second on an RTX 5090 (32 GB), DLSS Quality, Series X, at the wheel (25 December 2026). No other card was measured
/// there above 60.
const fn carries_4k(family: Family, vram_mb: u64) -> bool {
    matches!(family, Family::Rtx50) && vram_mb >= 30 * 1024
}

/// A GeForce GTX 16: no RTX, but recent enough for the game to start.
fn gtx_16(hw: &Hardware) -> bool {
    hw.vendor == Vendor::Nvidia && hw.gpu.to_ascii_uppercase().contains("GTX 16")
}

/// Up to how much memory of its own, in MiB, a card is offered the game without ray tracing: 4 GB, as a driver may round
/// it. What that gives back is most of what such a card lacks; from 6 GB on nobody asked for it.
const RT_OFF_TO_MB: u64 = 4300;

/// The shader heap `lnx nv-profile` sets for a card with `vram_mb`
/// (`lnx_gpu::nvprofile::size_for`): 1 GiB up to 8 GB cards, 2 GiB above.
const fn heap_for(vram_mb: u64) -> u32 {
    if vram_mb <= 8 * 1024 { 1024 } else { 2048 }
}

/// The table: this PC to its recommended settings. `heap` is NVIDIA's shader
/// heap as read (`None`: not read; `Some(None)`: the driver's default).
/// `optiscaler_generates`: OptiScaler next to `lnx.exe` makes frames by
/// itself (from its own inputs, `apps/lnx` `fgtools::Route::ItsOwn`), so
/// no frame generation of the layer's is proposed: two generators at once
/// give frames out of step. The caller says it, as this crate does not look
/// for OptiScaler ([`set_optiscaler_generates`] for the F1 review).
///
/// Pure: the same PC gives the same lines; nothing is read or changed.
pub fn propose(hw: &Hardware, heap: Option<Option<u32>>, optiscaler_generates: bool) -> Proposal {
    use Guard::{AboveMb, Always, Is};
    use Place::{Menu, Settings};
    let line = |place, key, value, guard, why, source| Line {
        place,
        key,
        value,
        guard,
        why,
        source,
    };
    let (family, tier) = (family(hw), tier(hw.vram_mb));
    let deck = hw.os == Os::SteamDeck;
    let mut lines = Vec::new();
    let mut advice = Vec::new();
    // Cards the release builds do not run on: advice, and no settings.
    let unsupported = match family {
        Family::NvidiaOld | Family::AmdOther if !deck => {
            advice.push(if hw.vram_mb < 3000 {
                Advice::Integrated
            } else if gtx_16(hw) {
                Advice::Gtx16
            } else {
                Advice::NoRayTracing
            });
            true
        }
        Family::ArcA => {
            advice.push(Advice::ArcA);
            true
        }
        Family::IntelOther | Family::Unknown => {
            advice.push(Advice::Integrated);
            true
        }
        _ => false,
    };
    if deck {
        advice.push(Advice::SteamDeck);
    }
    if !unsupported && !deck {
        if family == Family::ArcB {
            advice.push(Advice::ArcB);
        }
        // The console: Series S renders to 1080p with smaller pools; from 11 GB
        // Series X, as the launcher recommends.
        if hw.vram_mb >= SERIES_X_FROM_MB {
            lines.push(line(
                Menu,
                "console",
                "series-x",
                Always,
                "recommend.why.console_x",
                "the launcher's profile from 11 GB (Series X at 1440p on an RTX 4070, 12 GB)",
            ));
        } else {
            let source = match tier {
                Tier::Gb12 => {
                    "player reports: 5 on 10-12 GB cards (RTX 3060/3080/3080 Ti, RX 6700/6700 XT); 2 run Series X at 1440p on an RTX 4070"
                }
                Tier::Gb8 => "player reports: 10+ on 8 GB cards (Series X at 2 to 12 fps)",
                _ => "player reports: 3 on 6 GB cards",
            };
            lines.push(line(
                Menu,
                "console",
                "series-s",
                Always,
                "recommend.why.console_s",
                source,
            ));
        }
        // The output size: 4K down on small cards; 1440p where the card and a 16:9 display of 1440p or more carry it. A
        // card that runs a larger display at its own size keeps it.
        let carries = carries_4k(family, hw.vram_mb);
        let wide = hw
            .display
            .is_some_and(|d| d.width * 9 == d.height * 16 && (d.height == 1440 || d.height > 1440 && !carries));
        if tier <= Tier::Gb8 {
            lines.push(line(
                Settings,
                "resolution",
                "1920x1080",
                Is("3840x2160"),
                "recommend.why.resolution_1080",
                "player reports: Series X at 4K on 8-12 GB cards gives 2 to 12 fps (4 reports)",
            ));
        } else if wide {
            lines.push(line(
                Settings,
                "resolution",
                "2560x1440",
                Always,
                "recommend.why.resolution_1440",
                "player reports: 7 (RTX 3080, 4070 family, RX 6700, RX 9060 XT 16 GB)",
            ));
        }
        // The upscaler's mode barely moves the frame rate (the processor is
        // the limit): it follows the card's memory.
        if matches!(tier, Tier::Gb8 | Tier::Gb12 | Tier::Gb16) {
            lines.push(line(Settings, "upscaler_mode", "quality", Always, "recommend.why.mode_quality", "player reports: 8 (RTX 3080, 4070 family, 4090, RX 6700/6700 XT); 4 say the mode does not change the frame rate"));
        }
        // Texture detail: memory on the card. (On the Series S a card of 8 GB has room for the whole textures.)
        if matches!(tier, Tier::Small | Tier::Gb6) {
            lines.push(line(
                Settings,
                "texture_detail",
                "2 levels down",
                Always,
                "recommend.why.tex_2",
                "player reports: 2 (low confidence); the launcher's 6 GB preset",
            ));
        }
        // Frame generation where the base frame rate carries it, only while
        // the player left it at its default, and not where OptiScaler
        // already makes the frames.
        if !optiscaler_generates
            && tier >= Tier::Gb12
            && matches!(
                family,
                Family::Rtx40 | Family::Rtx50 | Family::Rdna2 | Family::Rdna3 | Family::Rdna4
            )
        {
            lines.push(line(Settings, "frame_generation", "2x", Is("default"), "recommend.why.fg_2x", "player reports: 6 (RTX 4070 family, 4090, RX 6700, RX 9070 XT); 2 of a lower base rate on 8 GB cards, so not there"));
        }
        // The budgets: never above what the card has.
        if tier <= Tier::Gb8 {
            lines.push(line(Menu, "stream_budget", "default", Always, "recommend.why.stream_default", "measured: a stream budget above the card's share ends in eviction and a frame-rate collapse, one under the title's pool starves streaming"));
        } else {
            lines.push(line(
                Menu,
                "stream_budget",
                "default",
                AboveMb(hw.vram_mb / 2),
                "recommend.why.stream_default",
                "measured: a stream budget near the card's memory ends in eviction",
            ));
        }
        if hw.vram_mb > 0 {
            lines.push(line(
                Menu,
                "card_budget",
                "default",
                AboveMb(hw.vram_mb),
                "recommend.why.card_default",
                "a VRAM limit above the card's memory limits nothing",
            ));
        }
        if family == Family::Rdna4 {
            lines.push(line(
                Settings,
                "global_illumination_quality",
                "high",
                Is("ultra"),
                "recommend.why.gi_high",
                "reports: triangle artifacts on cars at ultra on the RX 9070 XT",
            ));
        }
        // Advice: what the layer does not set.
        if hw.vendor == Vendor::Nvidia && heap.is_some_and(|h| h.is_none_or(|mb| mb < 1024)) {
            advice.push(Advice::Heap(heap_for(hw.vram_mb)));
        }
        if matches!(family, Family::Rtx20 | Family::Rtx30) {
            advice.push(Advice::ThirdPartyFrameGeneration);
        }
        if hw.vendor == Vendor::Amd {
            advice.push(Advice::OptiScalerOnAmd);
            if tier >= Tier::Gb12 {
                advice.push(Advice::AmdMenus);
            }
        }
    }
    // Shown to the player and written only if they take it, as every line here; one who turned it on or off keeps theirs.
    if (!unsupported || gtx_16(hw)) && !deck && (3000..=RT_OFF_TO_MB).contains(&hw.vram_mb) {
        lines.push(line(
            Menu,
            "ray_tracing",
            "0",
            Is("default"),
            "recommend.why.rt_off",
            "one player's RX 6400, 4 GB: about 15 fps at 720p with ray tracing off",
        ));
    }
    if (1..=16).contains(&hw.ram_gb) {
        advice.push(Advice::LowMemory);
    }
    if (1..=8).contains(&hw.threads) {
        advice.push(Advice::FewThreads);
    }
    Proposal {
        family,
        tier,
        lines,
        advice,
    }
}

/// A line beside what is set now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    pub line: Line,
    /// What is set now, as the file has it (`default` when nothing is).
    pub from: String,
    /// The line would change something: its guard holds and the value differs.
    pub change: bool,
    /// What fixes the option elsewhere (a variable, the command line), if
    /// anything: shown, never changed.
    pub fixed: Option<String>,
}

impl Compared {
    /// Applying it would write something.
    pub fn applies(&self) -> bool {
        self.change && self.fixed.is_none()
    }
}

/// Every line of `p` beside its key's value now (`current`; empty or
/// `default` when none is set).
pub fn compare(p: &Proposal, current: &dyn Fn(Place, &str) -> String) -> Vec<Compared> {
    p.lines
        .iter()
        .map(|&line| {
            let now = current(line.place, line.key);
            let from = if now.trim().is_empty() {
                "default".to_owned()
            } else {
                now.trim().to_owned()
            };
            let holds = match line.guard {
                Guard::Always => true,
                Guard::AboveMb(mb) => from.parse::<u64>().is_ok_and(|n| n > mb),
                Guard::Is(v) => same_value(line.place, line.key, &from, v),
            };
            let change = holds && !same_value(line.place, line.key, &from, line.value);
            Compared {
                line,
                from,
                change,
                fixed: None,
            }
        })
        .collect()
}

/// The lines of `p` that would change something.
pub fn changes(p: &Proposal, current: &dyn Fn(Place, &str) -> String) -> Vec<Compared> {
    compare(p, current)
        .into_iter()
        .filter(|c| c.change)
        .collect()
}

/// Whether two texts are the same value of a key: an option's choice by its
/// name or number, any case (`4k` is `3840x2160`).
fn same_value(place: Place, key: &str, a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    match (place, SETTINGS.iter().find(|s| s.key == key)) {
        (Place::Settings, Some(def)) => {
            matches!((super::parse(def, a), super::parse(def, b)), (Some(x), Some(y)) if x == y)
        }
        _ => false,
    }
}

/// This PC in one line: "NVIDIA GeForce RTX 4070, 12 GB · 32 GB RAM · 16 threads · Windows 11 · 2560x1440 144 Hz".
pub fn hardware_line(hw: &Hardware) -> String {
    let mut parts = Vec::new();
    let gpu = if hw.gpu.is_empty() {
        "?"
    } else {
        hw.gpu.as_str()
    };
    parts.push(if hw.vram_mb > 0 {
        format!("{gpu}, {} GB", (hw.vram_mb + 512) >> 10)
    } else {
        gpu.to_owned()
    });
    if hw.ram_gb > 0 {
        parts.push(format!("{} GB RAM", hw.ram_gb));
    }
    if hw.threads > 0 {
        parts.push(format!("{} threads", hw.threads));
    }
    parts.push(hw.os.name().to_owned());
    if let Some(d) = hw.display {
        let mut s = format!("{}x{}", d.width, d.height);
        if d.refresh_hz > 0 {
            s.push_str(&format!(" {} Hz", d.refresh_hz));
        }
        if d.hdr {
            s.push_str(" HDR");
        }
        parts.push(s);
    }
    parts.join(" \u{b7} ")
}
