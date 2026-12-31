//! What is said before a start when the PC is short of something: each with
//! how much it is likely to matter. The player starts anyway, or does not.

use crate::card::{Card, Family};
use crate::check::{self, Driver, Found};
use crate::model;
use crate::win;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    Medium,
    High,
    /// Worse than anything else listed: the game is far slower with it.
    Extreme,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Warning {
    pub level: Level,
    pub text: String,
    /// What the window can offer to put it right.
    pub fix: Option<&'static str>,
}

/// What the warnings are told from.
pub struct Pc<'a> {
    pub card: &'a Card,
    /// RAM in bytes, and what may be committed (RAM and page file). 0: not known.
    pub ram: u64,
    pub commit: u64,
    pub rebar_off: bool,
    /// What the program is built for and the processor lacks ([`cpu_lacks`]).
    pub cpu_lacks: &'a [&'static str],
    /// The NVIDIA driver setting the game needs is not applied.
    pub nvidia_missing: bool,
    /// The RAM is one module that can be taken out: one channel.
    pub one_stick: bool,
    /// The driver of the card the game takes.
    pub driver: Option<&'a Driver>,
    /// Frame generation's multiplier as chosen (0: off, or left to the game),
    /// and the main screen's refresh rate (0: not known).
    pub frame_gen: u32,
    pub refresh: u32,
    /// DLSS is what generates frames (where the card can).
    pub dlss_fg: bool,
}

/// Whether the card can have Resizable BAR: GeForce 30 and newer, and the
/// workstation cards of those generations.
pub fn has_rebar(name: &str) -> bool {
    // Blood says (`blood/card.blood`); the Rust below without the DLL.
    crate::blood::has_rebar(name).unwrap_or_else(|| has_rebar_in_rust(name))
}

pub(crate) fn has_rebar_in_rust(name: &str) -> bool {
    let older = ["RTX 20", "Quadro", "TITAN"].iter().any(|old| name.contains(old)) && !name.contains("Ada");
    name.contains("RTX") && !older
}

/// The card's memory and the RAM as they are sold: Windows counts a little less.
fn sold_gb(bytes: u64) -> u64 {
    crate::blood::sold_gb(bytes).unwrap_or_else(|| sold_gb_in_rust(bytes))
}

pub(crate) fn sold_gb_in_rust(bytes: u64) -> u64 {
    (bytes + (1 << 29)) >> 30
}

/// NVIDIA cards without "RTX" in their name (GTX, GT, MX) have no ray tracing.
fn card_warnings(card: &Card, said: &mut impl FnMut(Level, String)) {
    let nvidia = matches!(card.family, Family::Nvidia | Family::Rtx | Family::Rtx40 | Family::Rtx50);
    if nvidia && !card.name.is_empty() && !card.name.contains("RTX") {
        let text = format!("{} has no ray tracing hardware. GTX cards are not supported: expect crashes, a black screen or very low FPS.", card.name);
        said(Level::High, text);
    }
    let vram = sold_gb(card.vram_mb << 20);
    if card.vram_mb > 0 && vram <= 6 {
        let level = if vram <= 4 { Level::High } else { Level::Medium };
        said(level, format!("The card has {vram} GB of video memory, and the game is made for about 10. Use the Low-end PC or Performance preset."));
    }
}

fn memory_warnings(ram: u64, commit: u64, said: &mut impl FnMut(Level, String)) {
    if ram == 0 {
        return;
    }
    let gb = sold_gb(ram);
    if gb <= 12 {
        let level = if gb <= 8 { Level::High } else { Level::Medium };
        said(level, format!("This PC has {gb} GB of RAM. Expect stutter or a crash from running out of memory. Close other programs."));
    }
    // With a page file the commit limit is well above the RAM.
    if gb < 31 && commit > 0 && commit.saturating_sub(ram) < 1 << 30 {
        let text = "Windows' page file is off or very small. The game has been measured using 23 GB of memory: let Windows manage the page file.";
        said(Level::Medium, text.into());
    }
}

fn driver_warnings(card: &str, driver: &Driver, said: &mut impl FnMut(Level, String)) {
    let number = card.contains("NVIDIA").then(|| check::nvidia_number(&driver.version)).flatten();
    let name = match &number {
        Some(n) => format!("NVIDIA driver {n}"),
        None => "The graphics driver".into(),
    };
    let number = number.unwrap_or_default();
    let months = driver.age.unwrap_or(0) / 30;
    if number == "635.05" {
        said(Level::High, format!("{name}, the developer driver, cannot build the game's ray tracing shaders. Install a normal GeForce driver."));
    } else if number.starts_with("616.") && card.contains("RTX 50") {
        said(Level::Medium, format!("{name} can crash RTX 50 cards while shaders are built. Another version is safer."));
    } else if let Some(age) = driver.age.filter(|&a| a > check::OLD && !check::kept_on_purpose(card, &number)) {
        let level = if age > 365 { Level::Medium } else { Level::Low };
        said(level, format!("{name} is about {months} months old. Update it, above all before you report a problem."));
    }
}

/// What this processor lacks of what the program is built for: all that x86-64-v3 adds to the
/// processors 64-bit Windows runs on (see the repository's `.cargo/config.toml`).
pub fn cpu_lacks() -> Vec<&'static str> {
    #[cfg(target_arch = "x86_64")]
    {
        let has = [
            ("AVX", std::is_x86_feature_detected!("avx")),
            ("AVX2", std::is_x86_feature_detected!("avx2")),
            ("BMI1", std::is_x86_feature_detected!("bmi1")),
            ("BMI2", std::is_x86_feature_detected!("bmi2")),
            ("F16C", std::is_x86_feature_detected!("f16c")),
            ("FMA", std::is_x86_feature_detected!("fma")),
            ("LZCNT", std::is_x86_feature_detected!("lzcnt")),
            ("MOVBE", std::is_x86_feature_detected!("movbe")),
        ];
        has.into_iter().filter(|&(_, has)| !has).map(|(name, _)| name).collect()
    }
    #[cfg(not(target_arch = "x86_64"))]
    Vec::new()
}

/// The least serious first.
pub fn warnings(pc: &Pc) -> Vec<Warning> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::warnings(pc).unwrap_or_else(|| warnings_in_rust(pc))
}

pub(crate) fn warnings_in_rust(pc: &Pc) -> Vec<Warning> {
    let mut all = Vec::new();
    let mut said = |level, text| all.push(Warning { level, text, fix: None });
    if !pc.cpu_lacks.is_empty() {
        said(Level::High, format!("This processor has no {}, which the program is built for: it will close at the start.", pc.cpu_lacks.join(", ")));
    }
    card_warnings(pc.card, &mut said);
    memory_warnings(pc.ram, pc.commit, &mut said);
    if pc.rebar_off && has_rebar(&pc.card.name) {
        let text = "Resizable BAR is off, so textures load much slower. Turn on \"Re-Size BAR Support\" and \"Above 4G Decoding\" in the BIOS (CSM must be off).";
        said(Level::Medium, text.into());
    }
    if pc.one_stick {
        // Extreme on purpose: the project's own choice, whatever else is listed.
        let text = "This PC has one stick of RAM, so its memory most likely runs on one channel, with about half the bandwidth of two. This game can lose a lot of FPS and stutter from that. A second stick like it helps.";
        said(Level::Extreme, text.into());
    }
    if let Some(driver) = pc.driver {
        driver_warnings(&pc.card.name, driver, &mut said);
    }
    // Vodka Continued's crash reports: 340 of 954 PCs on a 621 driver had crashed inside it
    // with DLSS frame generation on, against 5 of 75 on 617. A count of what people sent in: it
    // shows no cause, and nothing about the drivers after 621.
    if pc.dlss_fg
        && matches!(pc.card.family, Family::Rtx50 | Family::Rtx40)
        && let Some(number) = pc.driver.and_then(|d| check::nvidia_number(&d.version))
        && number.split('.').next().and_then(|major| major.parse::<u32>().ok())== Some(621)
    {
        let text = format!("NVIDIA driver {number} comes up in many crash reports of ports like this one with DLSS frame generation on. If the game crashes, set Frame generator to fsr, or try another driver.");
        all.push(Warning { level: Level::Medium, text, fix: None });
    }
    if pc.nvidia_missing {
        let text = "The NVIDIA driver setting the game needs is not applied, so the game will not start.";
        all.push(Warning { level: Level::High, text: text.into(), fix: Some("nvidia") });
    }
    // Screens say 59 for 59.94.
    if pc.frame_gen >= 3 && (1..=61).contains(&pc.refresh) {
        let (times, hz) = (pc.frame_gen, pc.refresh);
        let own = hz.div_ceil(times);
        let text = format!("Frame generation is set to {times}x and the main screen runs at {hz} Hz: only about {own} of the frames it shows each second can be the game's own, so controls can feel slower. Set frame generation to 2x or off.");
        all.push(Warning { level: Level::Medium, text, fix: None });
    }
    all.sort_by_key(|w| w.level);
    all
}

/// What there is to say about this PC, with `card` the one the game takes.
pub fn here(card: &Card, nvidia_missing: bool, settings: &str) -> Vec<Warning> {
    let (ram, commit) = win::memory();
    let drivers = check::drivers();
    let driver = match check::driver_of(&drivers, card) {
        Found::One(driver) => Some(driver),
        Found::Nothing | Found::Unclear => None,
    };
    warnings(&Pc { card, ram, commit, rebar_off: check::rebar_off() == Some(true), cpu_lacks: &cpu_lacks(), nvidia_missing, one_stick: win::sticks().is_some_and(crate::sticks::Sticks::alone), driver, frame_gen: model::frame_gen(settings), refresh: win::refresh_rate(), dlss_fg: model::dlss_frame_gen(settings) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn card(name: &str, vram_mb: u64) -> Card {
        Card { family: Family::of(0x10de, name), name: name.into(), vram_mb, device: None }
    }

    fn driver(card: &str, version: &str, age: i64) -> Driver {
        Driver { card: card.into(), version: version.into(), age: Some(age), device: None }
    }

    /// The levels of what is said of a PC, and all of it in one text.
    fn said(card: &Card, ram: u64, commit: u64, rebar_off: bool, driver: Option<&Driver>) -> (Vec<Level>, String) {
        let all = warnings(&Pc { card, ram, commit, rebar_off, cpu_lacks: &[], nvidia_missing: false, one_stick: false, driver, frame_gen: 0, refresh: 0, dlss_fg: false });
        (all.iter().map(|w| w.level).collect(), all.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join("\n"))
    }

    fn fine() -> Card {
        card("NVIDIA GeForce RTX 5060 Ti", 8188)
    }

    #[test]
    fn a_pc_that_is_fine_is_told_nothing() {
        let d = driver("x", "32.0.15.7242", 30);
        assert_eq!(said(&fine(), 16 * GB, 40 * GB, false, Some(&d)).0, []);
        assert_eq!(said(&card("", 0), 0, 0, false, None).0, [], "nothing known");
    }

    #[test]
    fn a_card_without_ray_tracing_is_high() {
        for name in ["NVIDIA GeForce GTX 1660 SUPER", "NVIDIA GeForce GTX 1080 Ti", "NVIDIA GeForce GT 1030", "NVIDIA GeForce MX450"] {
            let (levels, text) = said(&card(name, 11264), 32 * GB, 64 * GB, false, None);
            assert_eq!(levels, [Level::High], "{name}");
            assert!(text.contains("ray tracing"), "{text}");
        }
        for name in ["NVIDIA TITAN RTX", "Quadro RTX 4000", "NVIDIA RTX A4000"] {
            assert_eq!(said(&card(name, 16000), 32 * GB, 64 * GB, false, None).0, [], "{name}");
        }
        let amd = Card { family: Family::Amd, name: "AMD Radeon RX 7800 XT".into(), vram_mb: 16000, device: None };
        assert_eq!(said(&amd, 32 * GB, 64 * GB, false, None).0, []);
    }

    #[test]
    fn little_video_memory_and_little_ram_weigh_by_how_little() {
        let small = |mb| said(&card("NVIDIA GeForce RTX 3050", mb), 32 * GB, 64 * GB, false, None).0;
        assert_eq!(small(4096), [Level::High]);
        assert_eq!(small(6144), [Level::Medium]);
        assert_eq!(small(8188), []);
        let ram = |bytes| said(&fine(), bytes, bytes + 30 * GB, false, None).0;
        assert_eq!(ram(8 * GB - GB / 5), [Level::High], "8 GB as Windows counts it");
        assert_eq!(ram(12 * GB - GB / 5), [Level::Medium]);
        assert_eq!(ram(16 * GB - GB / 2), []);
    }

    #[test]
    fn a_single_stick_of_ram_is_extreme_and_listed_last() {
        let weak = card("NVIDIA GeForce GTX 1660", 6144);
        let pc = |one_stick| warnings(&Pc { card: &weak, ram: 16 * GB, commit: 40 * GB, rebar_off: false, cpu_lacks: &[], nvidia_missing: true, one_stick, driver: None, frame_gen: 0, refresh: 0, dlss_fg: false });
        let all = pc(true);
        assert_eq!(all.len(), pc(false).len() + 1);
        assert_eq!(all.last().map(|w| w.level), Some(Level::Extreme));
        assert!(all.last().is_some_and(|w| w.text.contains("one stick")), "{all:?}");
        assert!(Level::Extreme > Level::High);
    }

    #[test]
    fn no_page_file_is_said_unless_ram_is_plenty() {
        assert_eq!(said(&fine(), 16 * GB, 16 * GB, false, None).0, [Level::Medium]);
        assert!(said(&fine(), 16 * GB, 16 * GB, false, None).1.contains("page file"));
        assert_eq!(said(&fine(), 16 * GB, 19 * GB, false, None).0, []);
        assert_eq!(said(&fine(), 32 * GB, 32 * GB, false, None).0, []);
    }

    #[test]
    fn rebar_off_is_said_only_where_the_card_can_have_it() {
        for name in ["NVIDIA GeForce RTX 3060 Ti", "NVIDIA GeForce RTX 4070 Laptop GPU", "NVIDIA GeForce RTX 5060", "NVIDIA RTX 2000 Ada Generation"] {
            assert!(has_rebar(name), "{name}");
        }
        for name in ["NVIDIA GeForce RTX 2070", "NVIDIA GeForce GTX 1660", "Quadro RTX 4000", "NVIDIA TITAN RTX", "AMD Radeon RX 7800 XT", ""] {
            assert!(!has_rebar(name), "{name}");
        }
        assert_eq!(said(&fine(), 32 * GB, 64 * GB, true, None).0, [Level::Medium]);
        assert_eq!(said(&card("NVIDIA GeForce RTX 2070", 8188), 32 * GB, 64 * GB, true, None).0, []);
    }

    #[test]
    fn a_driver_is_weighed_by_its_age_and_by_what_is_known_of_it() {
        let of = |card_name: &str, version: &str, age| {
            let d = driver(card_name, version, age);
            said(&card(card_name, 12000), 32 * GB, 64 * GB, false, Some(&d))
        };
        let rtx = "NVIDIA GeForce RTX 4070";
        for age in [90, 91, 180] {
            assert_eq!(of(rtx, "32.0.15.7242", age).0, [], "{age}: said in Check this PC at most");
        }
        assert_eq!(of(rtx, "32.0.15.7242", 181).0, [Level::Low]);
        assert_eq!(of(rtx, "32.0.15.7242", 366).0, [Level::Medium]);
        assert!(of(rtx, "32.0.15.7242", 366).1.contains("572.42"));
        assert_eq!(of("NVIDIA GeForce RTX 5070", "32.0.16.1664", 3).0, [Level::Medium], "616.x on RTX 50");
        assert_eq!(of(rtx, "32.0.16.1664", 3).0, []);
        assert_eq!(of(rtx, "32.0.16.3505", 3).0, [Level::High], "the developer driver");
        let old = driver("AMD Radeon RX 7800 XT", "31.0.1.1", 400);
        let amd = Card { family: Family::Amd, name: old.card.clone(), vram_mb: 16000, device: None };
        assert_eq!(said(&amd, 32 * GB, 64 * GB, false, Some(&old)).0, [Level::Medium]);
    }

    #[test]
    fn a_processor_the_program_cannot_run_on_is_high() {
        let card = fine();
        let all = warnings(&Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &["AVX2", "BMI2"], nvidia_missing: false, one_stick: false, driver: None, frame_gen: 0, refresh: 0, dlss_fg: false });
        assert_eq!(all.iter().map(|w| w.level).collect::<Vec<_>>(), [Level::High]);
        assert!(all[0].text.contains("AVX2, BMI2"), "{}", all[0].text);
        // AVX2 is there and is not blamed.
        let all = warnings(&Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &["BMI2"], nvidia_missing: false, one_stick: false, driver: None, frame_gen: 0, refresh: 0, dlss_fg: false });
        assert!(all[0].text.contains("BMI2") && !all[0].text.contains("AVX"), "{}", all[0].text);
    }

    #[test]
    fn a_missing_nvidia_setting_is_high_and_can_be_fixed() {
        let card = fine();
        let all = warnings(&Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &[], nvidia_missing: true, one_stick: false, driver: None, frame_gen: 0, refresh: 0, dlss_fg: false });
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].level, all[0].fix), (Level::High, Some("nvidia")));
        assert!(all[0].text.contains("will not start"), "{}", all[0].text);
    }

    #[test]
    fn several_are_listed_from_the_least_serious_up() {
        let d = driver("NVIDIA GeForce GTX 1650", "32.0.15.7242", 200);
        let (levels, _) = said(&card("NVIDIA GeForce GTX 1650", 4096), 12 * GB, 30 * GB, false, Some(&d));
        assert_eq!(levels, [Level::Low, Level::Medium, Level::High, Level::High]);
    }

    #[test]
    fn a_621_driver_is_said_where_dlss_generates_frames() {
        let rtx = "NVIDIA GeForce RTX 5070";
        let of = |card_name: &str, version: &str, dlss_fg| {
            let (card, d) = (card(card_name, 12288), driver(card_name, version, 3));
            warnings(&Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &[], nvidia_missing: false, one_stick: false, driver: Some(&d), frame_gen: 2, refresh: 0, dlss_fg })
        };
        let said = of(rtx, "32.0.16.2147", true);
        assert_eq!(said.iter().map(|w| w.level).collect::<Vec<_>>(), [Level::Medium]);
        assert!(said[0].text.contains("621.47") && said[0].text.contains("reports"), "{}", said[0].text);
        assert!(!said[0].text.contains("617"), "a count of reports is no reason to send people to one version: {}", said[0].text);
        assert!(of(rtx, "32.0.16.2147", false).is_empty(), "no DLSS frame generation");
        assert!(of("NVIDIA GeForce RTX 3070", "32.0.16.2147", true).is_empty(), "no DLSS frame generation on this card");
        for version in ["32.0.16.1742", "32.0.16.2099", "32.0.16.2200", "32.0.16.4099"] {
            assert!(of(rtx, version, true).is_empty(), "{version}: not of the series that was counted");
        }
        // 617 did better in the same count: nobody is hurried off it for its age.
        for (name, expected) in [(rtx, vec![]), ("NVIDIA GeForce RTX 3070", vec![Level::Medium])] {
            let (card, d) = (card(name, 12288), driver(name, "32.0.16.1742", 400));
            let pc = Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &[], nvidia_missing: false, one_stick: false, driver: Some(&d), frame_gen: 2, refresh: 0, dlss_fg: true };
            assert_eq!(warnings(&pc).iter().map(|w| w.level).collect::<Vec<_>>(), expected, "{name}");
        }
    }

    #[test]
    fn three_times_or_more_frame_generation_on_a_60_hz_screen_is_said() {
        let card = fine();
        let of = |frame_gen, refresh| warnings(&Pc { card: &card, ram: 0, commit: 0, rebar_off: false, cpu_lacks: &[], nvidia_missing: false, one_stick: false, driver: None, frame_gen, refresh, dlss_fg: false });
        for (times, hz) in [(3, 60), (4, 59), (6, 60)] {
            assert_eq!(of(times, hz).iter().map(|w| w.level).collect::<Vec<_>>(), [Level::Medium], "{times}x at {hz}");
        }
        assert!(of(3, 60)[0].text.contains("20"), "{}", of(3, 60)[0].text);
        for (times, hz) in [(2, 60), (3, 144), (3, 0), (0, 60)] {
            assert!(of(times, hz).is_empty(), "{times}x at {hz}");
        }
    }
}
