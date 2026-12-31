//! The Blood code against the Rust it replaces, on made-up input:
//! `LNX_BLOOD_DLL=<...>\lnx_blood.dll cargo test -- --include-ignored`.

use super::*;

/// Always the same numbers, so that a difference can be found again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }

    /// Up to `most` pieces put end to end.
    fn text(&mut self, pieces: &[&str], most: u64) -> String {
        (0..self.roll(most + 1)).map(|_| pieces[self.roll(pieces.len() as u64) as usize]).collect()
    }
}

#[test]
fn the_switch() {
    assert!([None, Some(""), Some("1")].iter().all(|v| !off(*v)));
    assert!(["0", " off", "No"].iter().all(|v| off(Some(v))));
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn versions_as_rust_says() {
    assert!(on(), "no DLL");
    let pieces = ["0", "1", "2", "9", "10", "4294967295", "4294967296", ".", ".", ".", "v", "+", "-", " ", "\u{a0}", "\t", "test"];
    let mut dice = Dice(1);
    for _ in 0..200_000 {
        let (a, b) = (dice.text(&pieces, 7), dice.text(&pieces, 7));
        assert_eq!(is_newer(&a, &b), Some(crate::update::is_newer_in_rust(&a, &b)), "{a:?} against {b:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn cards_as_rust_says() {
    assert!(on(), "no DLL");
    let pieces = ["NVIDIA ", "GeForce ", "RTX", " ", "RTX ", "GTX ", "Quadro ", "TITAN ", "Ada", "20", "30", "40", "50", "4", "0", "70", "A4000", " Ti", "é"];
    let mut dice = Dice(2);
    for _ in 0..200_000 {
        let name = dice.text(&pieces, 8);
        let vendor = [0x10de, 0x10de, 0x10de, 0x1002, 0x8086, 0x1414][dice.roll(6) as usize];
        assert_eq!(family(vendor, &name), Some(Family::of_in_rust(vendor, &name)), "{vendor:#x} {name:?}");
        assert_eq!(has_rebar(&name), Some(crate::warn::has_rebar_in_rust(&name)), "{name:?}");
        let bytes = dice.roll(1 << 45);
        assert_eq!(sold_gb(bytes), Some(crate::warn::sold_gb_in_rust(bytes)), "{bytes}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn presets_as_rust_says() {
    use crate::card::Card;
    assert!(on(), "no DLL");
    // Every family, and every memory size around each of the limits.
    let sizes = [0, 1, 4096, 4608, 4609, 6144, 6656, 6657, 7891, 8192, 9216, 9217, 12288, 14999, 15000, 16376, 24576, u64::MAX];
    for family in [Family::Rtx50, Family::Rtx40, Family::Rtx, Family::Nvidia, Family::Amd, Family::Intel, Family::Unknown] {
        for vram_mb in sizes {
            let card = Card { name: "x".into(), family, vram_mb, device: None };
            let rust = crate::presets::presets_in_rust(&card);
            for (at, want) in rust.iter().enumerate() {
                let at = at as u64;
                for (key, change) in want.changes.iter().enumerate() {
                    assert_eq!(preset_value(at, key as u64, family, vram_mb), Some(change.value.clone()), "{} {} on {family:?} {vram_mb}", want.id, change.key);
                }
                assert_eq!(series_s(at, vram_mb), Some(want.series_s), "{} on {vram_mb}", want.id);
                assert_eq!(suggested(vram_mb) == Some(at), want.suggested, "{} on {vram_mb}", want.id);
            }
        }
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn crash_logs_as_rust_says() {
    use crate::crash::*;
    assert!(on(), "no DLL");
    let pieces = [
        "; ending the process", "larp: unimplemented import", "paging file is too small", "LLVM ERROR: out of memory",
        "memory allocation of ", "refused to commit pages", "Windows commit limit reached", "waits for streaming with its pool full",
        "the streaming pause is over", "device removed", "DEVICE_REMOVED", "0x887A0005", "0x887A0020", "unhandled exception 0x",
        "c0000005", "80000003", "1ffffffff", "A", " ", "\n", "é", "x", "0",
    ];
    let mut dice = Dice(3);
    for _ in 0..100_000 {
        let log = dice.text(&pieces, 8);
        assert_eq!(stopped_itself(&log), Some(stopped_itself_in_rust(&log)), "{log:?}");
        assert_eq!(out_of_memory(&log), Some(out_of_memory_in_rust(&log)), "{log:?}");
        assert_eq!(was_removed(&log), Some(was_removed_in_rust(&log)), "{log:?}");
        assert_eq!(pool_was_full(&log), Some(pool_was_full_in_rust(&log)), "{log:?}");
        assert_eq!(exception(&log), Some(exception_in_rust(&log)), "{log:?}");
    }
    let pieces = ["crashes/", "crash-", "crashes/crash-", ".log", "20261227-004230-", "-", "+", "0", "3", "2147483647", "2147483648", "2147483649", "é", "x"];
    for _ in 0..100_000 {
        let name = dice.text(&pieces, 6);
        assert_eq!(super::code_of_log(&name), Some(code_of_log_in_rust(&name)), "{name:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn explanations_as_rust_says() {
    use crate::crash::explain_in_rust;
    assert!(on(), "no DLL");
    let pieces = [
        "; ending the process", "larp: unimplemented import", "panicked at", "LLVM ERROR: out of memory", "Your PC ran out of memory",
        "NOT STARTED: ", "Your game files look MODIFIED", "waits for streaming with its pool full", "the streaming pause is over",
        "+0x8f67e7", "+0x8f67e7a", "host GPU failure: ", "device removed", "DEVICE_REMOVED", "0x8007000E", "unhandled exception 0x",
        "c0000005", "80000003", "887a0005", " ", "\n", "é",
    ];
    let codes: [u32; 12] = [0, 3, 0x8000_0003, 0x887A_0005, 0x887A_0006, 0xC000_0005, 0xC000_0135, 0xC000_001D, 0xC000_013A, 0xC000_0409, 1, u32::MAX];
    let mut dice = Dice(4);
    for _ in 0..100_000 {
        let (log, said) = (dice.text(&pieces, 6), dice.text(&pieces, 3));
        let code = (dice.roll(3) > 0).then(|| codes[dice.roll(codes.len() as u64) as usize] as i32);
        assert_eq!(super::explain(code, &log, &said), Some(explain_in_rust(code, &log, &said)), "{code:?} {log:?} {said:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn warnings_as_rust_says() {
    use crate::card::Card;
    use crate::check::Driver;
    use crate::warn::{Pc, warnings_in_rust};
    assert!(on(), "no DLL");
    let names = ["NVIDIA GeForce RTX 5060 Ti", "NVIDIA GeForce RTX 4070", "NVIDIA GeForce RTX 3060", "NVIDIA GeForce RTX 2060", "NVIDIA GeForce GTX 1660", "AMD Radeon RX 7600", "Intel Arc", ""];
    let versions = ["32.0.16.1664", "32.0.16.2105", "32.0.16.1782", "32.0.15.6355", "32.0.16.3505", "31.0.1.1", "1.2", "x", "", "32.0.16.99999", "30.0.a.1"];
    let lacks: [&[&str]; 3] = [&[], &["AVX2"], &["AVX", "FMA"]];
    let mut dice = Dice(5);
    for _ in 0..100_000 {
        let name = names[dice.roll(names.len() as u64) as usize];
        let vendor = if name.starts_with("NVIDIA") { 0x10de } else if name.starts_with("AMD") { 0x1002 } else { 0x8086 };
        let card = Card { name: name.into(), family: Family::of_in_rust(vendor, name), vram_mb: [0, 4096, 6144, 8192, 16000][dice.roll(5) as usize], device: None };
        let driver = Driver {
            card: name.into(),
            version: versions[dice.roll(versions.len() as u64) as usize].into(),
            age: [None, Some(-5), Some(0), Some(180), Some(181), Some(365), Some(366), Some(2000)][dice.roll(8) as usize],
            device: None,
        };
        let ram = [0, 8 << 30, 12 << 30, 16 << 30, 31 << 30, 64 << 30, 8_500_000_000u64][dice.roll(7) as usize];
        let pc = Pc {
            card: &card,
            ram,
            commit: [0, ram, ram + (1 << 30) - 1, ram + (1 << 30), 2 * ram, ram / 2][dice.roll(6) as usize],
            rebar_off: dice.roll(2) == 1,
            cpu_lacks: lacks[dice.roll(3) as usize],
            nvidia_missing: dice.roll(2) == 1,
            one_stick: dice.roll(2) == 1,
            driver: (dice.roll(4) > 0).then_some(&driver),
            frame_gen: dice.roll(7) as u32,
            refresh: [0, 1, 59, 60, 61, 62, 144][dice.roll(7) as usize],
            dlss_fg: dice.roll(2) == 1,
        };
        assert_eq!(super::warnings(&pc), Some(warnings_in_rust(&pc)), "{name} {} {:?} {ram}", driver.version, driver.age);
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn pc_info_as_rust_says() {
    use crate::pcinfo::{Facts, Gpu, text_in_rust};
    assert!(on(), "no DLL");
    let words = ["Windows 10", " Pro", "Windows 11", "26100", "19045", "NVIDIA ", "AMD ", "32.0.16.1664", " ", "x", "é", "1920x1080"];
    let mut dice = Dice(6);
    let bytes = |d: &mut Dice| match d.roll(4) {
        0 => 0,
        1 => d.roll(200) << 30,
        // Right on and beside half a tenth and half a GB.
        2 => (d.roll(100) << 29) + d.roll(3),
        _ => d.roll(1 << 40),
    };
    for _ in 0..50_000 {
        let gpus = (0..dice.roll(3)).map(|_| Gpu { name: dice.text(&words, 3), driver: dice.text(&words, 2), vram_mb: [0, 511, 512, 7891, 8192][dice.roll(5) as usize] }).collect();
        let f = Facts {
            version: dice.text(&words, 2),
            product: dice.text(&words, 3),
            build: dice.text(&words, 2),
            cpu: dice.text(&words, 3),
            ram: bytes(&mut dice),
            commit: bytes(&mut dice),
            gpus,
            series_s: dice.roll(2) == 1,
            size: dice.text(&words, 2),
            free_shaders: (dice.roll(2) == 1).then(|| bytes(&mut dice)),
            free_game: (dice.roll(2) == 1).then(|| bytes(&mut dice)),
            last_run: (dice.roll(2) == 1).then(|| dice.text(&words, 3)),
        };
        assert_eq!(super::pc_text(&f), Some(text_in_rust(&f)));
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn option_files_as_rust_says() {
    use crate::docs::*;
    assert!(on(), "no DLL");
    let pieces = ["a", "B", "key", "Key", "=", "=", " ", "\t", ";", "#", "\n", "\n", "\r", "é", "\u{a0}", "1", "LNX_", "LARP_", "_", "-"];
    let keys = ["a", "key", "B", "", "é"];
    let mut dice = Dice(7);
    for _ in 0..100_000 {
        let (text, key, value) = (dice.text(&pieces, 14), keys[dice.roll(keys.len() as u64) as usize], dice.text(&pieces, 2));
        assert_eq!(super::option(&text, key), Some(option_in_rust(&text, key)), "{text:?} {key:?}");
        assert_eq!(super::set_option(&text, key, &value), Some(set_option_in_rust(&text, key, &value)), "{text:?} {key:?} {value:?}");
        let name = dice.text(&pieces, 4);
        assert_eq!(super::is_switch(&name), Some(is_switch_in_rust(&name)), "{name:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn switch_files_as_rust_says() {
    use crate::docs::*;
    assert!(on(), "no DLL");
    let pieces = ["LNX_", "LARP_", "A", "B", "=", "=", "#", "#", " ", "\t", "\n", "\n", "\n", "\r", "1", "0", "é", "\u{a0}", "word", "-"];
    let names = ["LNX_A", "LARP_B", "LNX_1", "LNX_", "x"];
    let mut dice = Dice(8);
    for _ in 0..100_000 {
        let text = dice.text(&pieces, 16);
        let name = names[dice.roll(names.len() as u64) as usize];
        let value = (dice.roll(3) > 0).then(|| dice.text(&["1", " ", "x", "#"], 2));
        assert_eq!(super::switches(&text), Some(switches_in_rust(&text)), "{text:?}");
        assert_eq!(super::switch(&text, name), Some(switch_in_rust(&text, name)), "{text:?} {name}");
        assert_eq!(super::set_switch(&text, name, value.as_deref()), Some(set_switch_in_rust(&text, name, value.as_deref())), "{text:?} {name} {value:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn key_bindings_as_rust_says() {
    use crate::keys::*;
    use crate::model::Change;
    assert!(on(), "no DLL");
    let words = ["A", "a", "MoveUp", "handbrake", "Sprint", "LS", "Sensitivity", "InvertY", "MenuMouse", "Space", "shift", "0x", "0X", "1", "0", "0d", "FF", "+", ".", "e", "-", "on", "Off", " ", ",", "=", "=", "#", "\n", "\n", "é", "Banana", "5", "Mouse1"];
    let names = ["A", "a", "MoveUp", "Handbrake", "sprint", "Sensitivity", "sensitivity", "InvertY", "NativeAim", "nope", ""];
    let mut dice = Dice(9);
    for _ in 0..60_000 {
        let text = dice.text(&words, 16);
        let one = dice.text(&words, 4);
        assert_eq!(super::key(&one), Some(key_in_rust(&one)), "{one:?}");
        let change = |d: &mut Dice| Change { key: names[d.roll(names.len() as u64) as usize].into(), value: d.text(&words, 3) };
        let c = change(&mut dice);
        assert_eq!(super::check_binding(&c), Some(check_in_rust(&c)), "{c:?}");
        let changes: Vec<Change> = (0..dice.roll(4)).map(|_| change(&mut dice)).collect();
        assert_eq!(super::set_bindings(&text, &changes), Some(set_in_rust(&text, &changes)), "{text:?} {changes:?}");
        assert_eq!(super::actions(&text), Some(actions_in_rust(&text)), "{text:?}");
        assert_eq!(super::tunes(&text), Some(tunes_in_rust(&text)), "{text:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn sharing_and_updates_as_rust_says() {
    assert!(on(), "no DLL");
    let pieces = ["A", "B", "resolution", "default", "dlss_mfg_unlock", "=", "=", " ", "\t", "#", ";", "[", "]", "\n", "\n", "\n", "\r\n", "\u{feff}", "é", "\u{a0}", "1", "_", "-"];
    let mut dice = Dice(10);
    for _ in 0..100_000 {
        let (a, b, c) = (dice.text(&pieces, 14), dice.text(&pieces, 10), dice.text(&pieces, 14));
        assert_eq!(export_settings(&a, &b), Some(crate::share::export_in_rust(&a, &b)), "{a:?} {b:?}");
        let rust = crate::update::merge_in_rust(a.as_bytes(), &b, c.as_bytes());
        assert_eq!(crate::update::merge(a.as_bytes(), &b, c.as_bytes()), rust, "{a:?} {b:?} {c:?}");
        assert!(added_settings(&a, &b, &c).is_some());
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn starting_as_rust_says() {
    use crate::play::*;
    assert!(on(), "no DLL");
    let mut dice = Dice(11);
    let sizes: Vec<&str> = SIZES.iter().copied().chain(["1x1", "", "1920X1080"]).collect();
    let script = crate::install::Script::read("[switch]$Safe", std::path::Path::new("x"));
    let installs = [script.safe, false].map(|safe| {
        let mut script = script.clone();
        script.safe = safe;
        crate::install::Install { root: "C:\\a b".into(), script }
    });
    let pieces = ["1", "0", ";", ";", ";", "1920x1080", "3440x1440", "\u{feff}", " ", "\t", "\n", "\r", "é", "x"];
    for _ in 0..60_000 {
        let text = dice.text(&pieces, 10);
        assert_eq!(super::parse_launch(&text), Some(Launch::parse_in_rust(&text)), "{text:?}");
        let l = Launch { series_s: dice.roll(2) == 1, size: sizes[dice.roll(sizes.len() as u64) as usize].into(), wide: dice.roll(2) == 1, intro: dice.roll(2) == 1 };
        assert_eq!(super::launch_line(&l), Some(l.line_in_rust()), "{l:?}");
        let how = [How::Usual, How::Safe, How::Detailed][dice.roll(3) as usize];
        let install = &installs[dice.roll(2) as usize];
        let path = install.root.join("bin").join("launch.ps1").display().to_string();
        assert_eq!(super::arguments(&path, &l, how, install.script.safe), Some(arguments_in_rust(install, &l, how)), "{l:?} {how:?}");
    }
    for state in [Shaders::Cold, Shaders::Maybe, Shaders::Ready] {
        for env_old in [false, true] {
            for before in [None, Some(""), Some("A=1"), Some("B=2\nC=3")] {
                for now in ["", "A=1", "B=2\nC=3"] {
                    assert_eq!(super::outlook(state, env_old, before, now), Some(verdict_in_rust(state, env_old, before, now)), "{state:?} {env_old} {before:?} {now:?}");
                }
            }
        }
    }
    let switches = ["LNX_", "LARP_", "SHADER_", "F16_", "WAVE", "NO_", "LEGACY_MUL", "HEAT_HAZE", "X", "=", "=", "1", "#", "\n", "\n", " "];
    for _ in 0..60_000 {
        let env = dice.text(&switches, 16);
        assert_eq!(super::shader_switches(&env), Some(shader_switches_in_rust(&env)), "{env:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn logs_as_rust_says() {
    use crate::log::{runtime_lines_in_rust, summary_in_rust};
    use crate::play::{minutes_left_in_rust, pipelines_left_in_rust};
    assert!(on(), "no DLL");
    let pieces = [
        "2026-01-02T03:04:05.678Z ", "2026-01-02T03:09:00.000Z ", "2026-03-01T00:00:00.000Z ", "1969-12-31T23:59:59.000Z ", "larp_gpu::host: ",
        "600", "499", "501.5", " draws/frame", "060.50", "30", "0", ".", " fps, ", "16.7", " ms/frame", " without a host pipeline (", "5000", "1200", "7", " being made)",
        " being made", "lnx-vram (LNX_VRAM=", "at exit", "card in use ", " of a budget of ", "(over by ", "LARP_DYNAMIC_VRAM): streamed textures ",
        " ERROR ", "stock ran dry", "device removed", "stall stacks (short): summary at exit: ", "host GPU: ", "; ", "dlss ", " lnx::run", " larp::run", " larp_gpu", ": dlss: ",
        " ", "é", "\n", "\n", "\n", "+",
    ];
    let mut dice = Dice(12);
    for _ in 0..60_000 {
        let log = dice.text(&pieces, 30);
        assert_eq!(super::summary(&log), Some(summary_in_rust(&log)), "{log:?}");
        assert_eq!(super::runtime_lines(&log), Some(runtime_lines_in_rust(&log)), "{log:?}");
        assert_eq!(super::pipelines_left(&log), Some(pipelines_left_in_rust(&log)), "{log:?}");
        assert_eq!(super::minutes_left(&log), Some(minutes_left_in_rust(&log)), "{log:?}");
    }
    // Whole runs, long enough for the first minute to be left out.
    for _ in 0..300 {
        let mut log = String::new();
        for minute in 0..dice.roll(60) {
            let (draws, fps, left) = (dice.roll(3) * 400, dice.roll(5) * 10 + 30, 6000u64.saturating_sub(minute * dice.roll(150)));
            log += &format!("2026-01-02T03:{:02}:00.000Z larp_gpu::host: {draws} draws/frame, {fps} fps, {}.5 ms/frame\n", minute, dice.roll(40));
            log += &format!("2026-01-02T03:{:02}:30.000Z x without a host pipeline ({left} being made)\n", minute);
        }
        assert_eq!(super::summary(&log), Some(summary_in_rust(&log)), "{log}");
        assert_eq!(super::minutes_left(&log), Some(minutes_left_in_rust(&log)), "{log}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn words_and_checks_as_rust_says() {
    use crate::check::{Driver, driver_advice_in_rust, made_in_rust};
    assert!(on(), "no DLL");
    let mut dice = Dice(13);
    let words = [
        "idk", "help", "it", "crashes", "crash", "game", "not", "working", "Does", "DOESN'T", "work", "the", "car", "é", "É", "ß", "字", "1", "42", "!!", "'", "-",
        "aaaaaaaa", "xxxx", " ", " ", " ", " ", "\n", "\t", "\u{a0}", "\u{3000}", "İ", "Σ",
    ];
    for _ in 0..60_000 {
        let text = dice.text(&words, 20);
        let (w, l) = (dice.roll(9) as usize, dice.roll(30) as usize);
        assert_eq!(super::lacking(&text, w, l, "It"), Some(crate::report::lacking_in_rust(&text, w, l, "It")), "{text:?} {w} {l}");
    }
    let dates = ["1", "2", "12", "13", "0", "28", "29", "30", "31", "32", "1969", "1970", "2000", "2024", "2026", "2100", "-", "-", "-", " ", "x", "+"];
    for _ in 0..60_000 {
        let date = dice.text(&dates, 7);
        assert_eq!(super::made_day(&date), Some(made_in_rust(&date)), "{date:?}");
    }
    let cards = ["NVIDIA GeForce RTX 5070", "NVIDIA GeForce RTX 4060", "NVIDIA GeForce GTX 1660", "AMD Radeon", "NVIDIA"];
    let versions = ["32.0.16.1656", "32.0.15.6170", "32.0.16.1742", "1.2", "x.y", ""];
    for _ in 0..30_000 {
        let all: Vec<Driver> = (0..dice.roll(3))
            .map(|_| Driver {
                card: cards[dice.roll(cards.len() as u64) as usize].into(),
                version: versions[dice.roll(versions.len() as u64) as usize].into(),
                age: (dice.roll(4) > 0).then(|| dice.roll(400) as i64 - 50),
                device: None,
            })
            .collect();
        assert_eq!(super::driver_advice(&all), Some(driver_advice_in_rust(&all)), "{all:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn files_as_rust_says() {
    use crate::card::{Family, unused_in_rust};
    use crate::model::Change;
    assert!(on(), "no DLL");
    for family in [Family::Rtx50, Family::Rtx40, Family::Rtx, Family::Nvidia, Family::Amd, Family::Intel, Family::Unknown] {
        for kind in ["DLSS", "FSR", "XeSS"] {
            for file in ["nvngx_dlss.dll", "nvngx_dlssg.dll", "nvngx_dlssnr.dll", "libxess.dll"] {
                for there in [false, true] {
                    assert_eq!(super::unused_reason(kind, file, family, there), Some(unused_in_rust(kind, file, family, there)), "{kind} {file} {family:?} {there}");
                }
            }
        }
    }
    let mut dice = Dice(14);
    let names = ["before-restore-", "2026", "1201", "20261201", "235959", "-", "-", "x", "é", " "];
    for _ in 0..60_000 {
        let name = dice.text(&names, 6);
        assert_eq!(super::backup_stamp(&name), Some(crate::saves::stamp_of_in_rust(&name)), "{name:?}");
    }
    let ini = ["god", "money", "=", "=", "on", "1", "#", " ", "\n", "\n", "\r\n", "\t", "é", "\u{a0}"];
    for _ in 0..60_000 {
        let text = dice.text(&ini, 20);
        let changes: Vec<Change> = (0..dice.roll(4))
            .map(|_| Change { key: ["god", "money", "é"][dice.roll(3) as usize].into(), value: ["", "on", "1"][dice.roll(3) as usize].into() })
            .collect();
        assert_eq!(super::set_mod_lines(&text, &changes), Some(crate::mods::lines_in_rust(&text, &changes)), "{text:?} {changes:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn pc_checks_as_rust_says() {
    use crate::check::{PcFacts, findings_in_rust, small_bar_in_rust};
    assert!(on(), "no DLL");
    let mut dice = Dice(15);
    let cards = ["NVIDIA GeForce RTX 5070", "NVIDIA GeForce RTX 2060", "AMD Radeon RX 6600", "Intel Arc"];
    let versions = ["32.0.16.1656", "31.0.21001.1", "1", ""];
    for _ in 0..30_000 {
        let facts = PcFacts {
            build: [0, 19044, 19045, 26100][dice.roll(4) as usize],
            missing: ["lnx.exe", "SDL3.dll"].into_iter().take(dice.roll(3) as usize).map(str::to_owned).collect(),
            marked: (dice.roll(3) as u8, dice.roll(2) == 1, "Marked.".into()),
            drivers: (0..dice.roll(4)).map(|_| (cards[dice.roll(4) as usize].into(), versions[dice.roll(4) as usize].into())).collect(),
            unclear: dice.roll(2) == 1,
            card: cards[dice.roll(4) as usize].into(),
            advice: (dice.roll(2) == 1).then(|| "Old driver.".into()),
            weak: dice.roll(3) as usize,
            rebar_off: [None, Some(true), Some(false)][dice.roll(3) as usize],
        };
        assert_eq!(super::findings(&facts), Some(findings_in_rust(&facts)), "{facts:?}");
    }
    let report = ["FB Memory Usage", "BAR1 Memory Usage", "\n", "\n", "Total", "  ", ":", "256", "8188", "12288", " MiB", "MiB", "Used", "x", "\r\n"];
    for _ in 0..60_000 {
        let text = dice.text(&report, 18);
        assert_eq!(super::small_bar(&text), Some(small_bar_in_rust(&text)), "{text:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn pads_and_photos_as_rust_says() {
    use crate::photos::{jpeg_length_in_rust, name_of_in_rust, plain_name_in_rust};
    assert!(on(), "no DLL");
    for vendor in [0, 0x054c, 0x045e] {
        for product in 0..0x1000 {
            assert_eq!(super::pad_name(vendor, product), Some(crate::pads::name_in_rust(vendor, product)));
        }
    }
    let mut dice = Dice(16);
    let names = ["GA", "GA", "400", "8", "12", "_", "_", "x", "é", ".", " ", "-", "/", "\\", "a"];
    for _ in 0..60_000 {
        let name = dice.text(&names, 8);
        assert_eq!(super::photo_name(&name), Some(name_of_in_rust(&name)), "{name:?}");
        assert_eq!(super::plain_name(&name), Some(plain_name_in_rust(&name)), "{name:?}");
    }
    let long = "ab. ".repeat(60);
    assert_eq!(super::plain_name(&long), Some(plain_name_in_rust(&long)));
    let marks = [0xFF, 0xFF, 0xFF, 0x00, 0x01, 0x02, 0x03, 0x05, 0xC0, 0xC4, 0xD0, 0xD8, 0xD9, 0xDA, 0xE0, 0x41];
    let mut whole = 0;
    for _ in 0..200_000 {
        let mut bytes = vec![0xFF, 0xD8];
        bytes.extend((0..dice.roll(30)).map(|_| marks[dice.roll(marks.len() as u64) as usize]));
        whole += usize::from(jpeg_length_in_rust(&bytes).is_some());
        assert_eq!(super::jpeg_length(&bytes), Some(jpeg_length_in_rust(&bytes)), "{bytes:02x?}");
    }
    // Some with a frame, a scan and an end.
    for _ in 0..2_000 {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x03, 0x07, 0xFF, 0xDA, 0x00, 0x02];
        bytes.extend((0..dice.roll(20)).map(|_| marks[dice.roll(marks.len() as u64) as usize]));
        bytes.extend([0xFF, 0xD9]);
        whole += usize::from(jpeg_length_in_rust(&bytes).is_some());
        assert_eq!(super::jpeg_length(&bytes), Some(jpeg_length_in_rust(&bytes)), "{bytes:02x?}");
    }
    assert!(whole > 100, "{whole}");
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn package_files_as_rust_says() {
    use crate::install::{Script, game_config_in_rust};
    assert!(on(), "no DLL");
    let appdata = std::path::Path::new("C:\\A");
    let pieces = [
        "$home_", "$pick", "$opt", "=", "=", "'", "'", "'", "D:\\x", "a\\b", "Join-Path", "$env:APPDATA", "$opt['frame_rate']", "-notin", "(", ")", "@{", "}",
        "frame_rate", "keyboard", "full", "60", ";", "$env:LARP_FRAME_RATE = $opt[", "[switch]$Safe", " ", " ", " ", "\n", "\r\n", "\t", "é", "\u{a0}", "x",
    ];
    let mut dice = Dice(17);
    let check = |text: &str| {
        let real = super::read_script(text).is_some();
        assert!(real);
        assert_eq!(Script::read(text, appdata), Script::read_in_rust(text, appdata), "{text:?}");
    };
    for _ in 0..60_000 {
        check(&dice.text(&pieces, 24));
    }
    // The shapes the real script has, with pieces around them.
    let lines = [
        "$home_ = 'D:\\home'\n", "  $home_ = Join-Path $env:APPDATA 'Gimzzy\\x'\n", "$pick = 'D:\\p'\n", "$opt = @{ frame_rate = '60'; keyboard='on' ; wide = 0 }\n",
        "if ($opt['frame_rate'] -notin @('30', '60', '120')) { }\n", "if ($opt['frame_rate'] -notin '30','60') {}\n", "# $home_ = 'no'\n",
    ];
    for _ in 0..30_000 {
        let mut text = dice.text(&lines, 4);
        text += &dice.text(&pieces, 6);
        text += &dice.text(&lines, 3);
        check(&text);
    }
    let config = [
        "<Executable", "<Executables>", " Name", "Name", "=", "\"", "\"", "g.exe", "a/b", "a:b", ">", "/>", "<TitleId>", "</TitleId>", "0a1B2c3D", "1234567", "Alias",
        " ", " ", "\n", "é", "x_",
    ];
    for _ in 0..150_000 {
        let xml = dice.text(&config, 16);
        assert_eq!(super::game_config(&xml), Some(game_config_in_rust(&xml)), "{xml:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn releases_and_checksums_as_rust_says() {
    use crate::update::release_in_rust;
    assert!(on(), "no DLL");
    let good = |v: &str, n: &str, u: &str, d: &str| {
        format!(r#"{{"tag_name":"{v}","x":[1,{{"y":null}}],"assets":[{{"name":"other"}},{{"name":"{n}","browser_download_url":"{u}","digest":"{d}","size":123}}]}}"#)
    };
    let mut dice = Dice(18);
    let pick = |dice: &mut Dice, of: &[&str]| of[dice.roll(of.len() as u64) as usize].to_owned();
    let sum = "A0".repeat(32);
    for _ in 0..20_000 {
        let version = pick(&mut dice, &["v2.3.0", "2.3.0", "vv1", "1.x", "", "+4.1", " 3 "]);
        let name = format!("LNX-xsp-{}-windows-x64.zip", pick(&mut dice, &[version.trim_start_matches('v'), "9.9.9"]));
        let url = pick(&mut dice, &["https://github.com/Linox-IDK/LNX-xsp/releases/download/v1/a.zip", "https://evil.example/a.zip", ""]);
        let digest = pick(&mut dice, &[&format!("sha256:{sum}"), "sha256:12", &sum, "md5:00", ""]);
        let mut json = good(&version, &name, &url, &digest);
        if dice.roll(4) == 0 {
            json.truncate(dice.roll(json.len() as u64 + 1) as usize);
        }
        if dice.roll(8) == 0 {
            json.push_str(&pick(&mut dice, &["x", "}", " ", "[]"]));
        }
        assert_eq!(super::release_of(&json), Some(release_in_rust(&json)), "{json}");
    }
    for json in ["", "null", "[]", "3", r#"{"tag_name":4}"#, r#"{"tag_name":"1.0","assets":{}}"#] {
        assert_eq!(super::release_of(json), Some(release_in_rust(json)), "{json}");
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("é file");
    for size in [0, 1, 55, 64, 1000, (1 << 20) - 1, 1 << 20, (3 << 20) + 7] {
        std::fs::write(&file, (0..size).map(|i| (i * 7 % 251) as u8).collect::<Vec<u8>>()).unwrap();
        assert_eq!(super::file_sha(file.to_str().unwrap()), Some(crate::ultrawide::sha_in_rust(&file)), "{size}");
    }
    assert_eq!(super::file_sha(dir.path().join("none").to_str().unwrap()), Some(None));
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn log_cleanup_as_rust_says() {
    use crate::log::Scrubber;
    use crate::report::owned_in_rust;
    assert!(on(), "no DLL");
    let users = ["marie", "Jo", "", "a.b", "José", "x y", "admin", "$1"];
    let pcs = ["PC-Lefevre", "DESKTOP-A1B2C3D", "", "pc", "Marie_Home Tower", "ÉLODIE-PC", "rig(1)"];
    let profiles = [r"C:\Users\marie", r"D:\U s\José", "", r"C:\Users\a.b\", "/home/marie", r"\\srv\u\x", "C:\\Users\\x y"];
    let pieces = [
        "marie", "MARIE", "mariette", "Jo", "José", "JOSÉ", "a.b", "x y", "admin", "$1", "Lefevre", "lefevre", "PC-Lefevre", "DESKTOP-A1B2C3D", "Marie_Home Tower",
        "Home", "ÉLODIE-PC", "élodie", "rig(1)", "C:", "D:", "U s", "Users", "users", "home", "srv", "u", "x", "\\", "\\", "\\", "/", "~1", "~", "1", "_", "-", " ", " ", ".", "@",
        "example.org", "a", "b.co", ".c", "4", "+", "%", "é", "字", "'", "\"", "<", ">", "|", "\r", "\n", "(", ")", "[", "]", "=", "LARP_OWNED", ") owned=[", "owned=",
        "durable licence asked",
    ];
    let mut dice = Dice(19);
    for round in 0..80_000 {
        let (user, pc, profile) = (users[dice.roll(users.len() as u64) as usize], pcs[dice.roll(pcs.len() as u64) as usize], profiles[dice.roll(profiles.len() as u64) as usize]);
        let mut text = dice.text(&pieces, 14);
        if round % 4 == 0 && !profile.is_empty() {
            text += profile;
            text += &dice.text(&pieces, 4);
        }
        let s = Scrubber::new(user, pc, profile);
        assert_eq!(super::scrub(&text, user, pc, profile), Some(s.clean_in_rust(&text)), "{text:?} user {user:?} pc {pc:?} profile {profile:?}");
        assert_eq!(super::scrub_owned(&text), Some(owned_in_rust(&text)), "{text:?}");
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn log_reading_as_rust_says() {
    use crate::log::{head_in_rust, newest_in_rust, tail_in_rust};
    assert!(files_on(), "no DLL");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("é play.log");
    let path = file.to_str().unwrap();
    let pieces: [&[u8]; 8] = [b"one", b"\n", b"\n", b"\r\n", b" ", b"\xc3\xa9", b"\xff", b"two  "];
    let mut dice = Dice(20);
    for _ in 0..3_000 {
        let bytes: Vec<u8> = (0..dice.roll(24)).flat_map(|_| pieces[dice.roll(8) as usize].to_vec()).collect();
        std::fs::write(&file, &bytes).unwrap();
        let (lines, most) = (dice.roll(8) as usize, dice.roll(60));
        assert_eq!(super::log_tail(path, lines, most).unwrap().unwrap(), tail_in_rust(&file, lines, most).unwrap(), "{bytes:?} {lines} {most}");
        assert_eq!(super::log_head(path, lines).unwrap().unwrap(), head_in_rust(&file, lines).unwrap(), "{bytes:?} {lines}");
    }
    let long = "a line of the log\r\n".repeat(20_000);
    std::fs::write(&file, &long).unwrap();
    for (lines, most) in [(5, 1 << 20), (usize::MAX, 100_000), (100_000, 1 << 40)] {
        assert_eq!(super::log_tail(path, lines, most).unwrap().unwrap(), tail_in_rust(&file, lines, most).unwrap(), "{lines} {most}");
    }
    assert_eq!(super::log_head(path, 9_000).unwrap().unwrap(), head_in_rust(&file, 9_000).unwrap());
    let none = dir.path().join("none");
    assert_eq!(super::log_tail(none.to_str().unwrap(), 1, 1).unwrap().unwrap_err().kind(), std::io::ErrorKind::NotFound);
    for name in ["play-2.log", "play-10.log", "play-1.log", "x.txt", "a.LOG"] {
        std::fs::write(dir.path().join(name), "").unwrap();
    }
    for most in 0..6 {
        assert_eq!(super::newest_logs(dir.path().to_str().unwrap(), most), Some(newest_in_rust(dir.path(), most)));
    }
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn the_settings_page_as_rust_says() {
    use crate::install::Script;
    use crate::model::{self, Change, Files, SwitchChange};
    assert!(on(), "no DLL");
    let table = model::table();
    let mut keys: Vec<&str> = table.iter().map(|s| s.key).collect();
    keys.extend(["shader_wait", "keyboard", "stream_budget", "texture_disk_cache", "recording_threads", "detailed_log", "nonsense"]);
    let mut values: Vec<&str> = table.iter().flat_map(|s| s.choices.iter().map(|c| c.text)).collect();
    values.extend(["default", "Default", "off", "ON", "1.0", "+1", "1e0", "nan", "inf", ".5", "1.", "0x1", "07", "6236", "12345678", "", " ", "two words", "é", "60", "30", "full", "skip"]);
    let mut vars: Vec<&str> = table.iter().filter_map(|s| s.env).collect();
    vars.extend(table.iter().filter_map(|s| match s.target { larp_game::settings::Target::Switch(v, ..) => Some(v), _ => None }));
    vars.extend(["LNX_A", "LARP_", "PATH", "LNX_é"]);
    let mut switch_values: Vec<&str> = table.iter().flat_map(|s| match s.target { larp_game::settings::Target::Switch(_, v, _) => v.to_vec(), _ => Vec::new() }).collect();
    switch_values.extend(["1", "0", "", " x ", "a\tb", "\u{85}", "\u{a0}"]);
    let mut dice = Dice(21);
    let pick = |d: &mut Dice, of: &[&str]| of[d.roll(of.len() as u64) as usize].to_owned();
    let line = |d: &mut Dice, key: String, value: String| {
        let shapes = [format!("{key} = {value}"), format!("{key}={value} ; why"), format!("  {key}  =  {value}  # x"), format!("#{key}={value}"), format!("; {key} = {value}"), "[picture]".into(), "[upscaling]".into(), " [misc] ".into(), String::new(), "a stray".into()];
        shapes[d.roll(shapes.len() as u64) as usize].clone() + if d.roll(3) == 0 { "\r\n" } else { "\n" }
    };
    for round in 0..6_000 {
        let text = |d: &mut Dice, names: &[&str], values: &[&str]| {
            let mut t: String = (0..d.roll(10)).map(|_| { let (k, v) = (pick(d, names), pick(d, values)); line(d, k, v) }).collect();
            if d.roll(6) == 0 {
                t.insert(0, '\u{feff}');
            }
            if d.roll(6) == 0 {
                t.pop();
            }
            t
        };
        // Few keys at a time, so that they meet.
        let some: Vec<&str> = (0..5).map(|_| keys[dice.roll(keys.len() as u64) as usize]).chain(["frame_rate", "ray_tracing", "graphics", "key_icons", "frame_generation", "frame_generator"]).collect();
        let few: Vec<&str> = (0..4).map(|_| vars[dice.roll(vars.len() as u64) as usize]).collect();
        let files = Files {
            settings: if round % 9 == 0 { "  \n".into() } else { text(&mut dice, &some, &values) },
            options: text(&mut dice, &some, &values),
            env: text(&mut dice, &few, &switch_values),
        };
        let script = Script {
            rate_from_options: dice.roll(2) == 0,
            rates: (0..dice.roll(4)).map(|_| pick(&mut dice, &["30", "60", "120", "default"])).collect(),
            options: Vec::new(),
            ..blank_script()
        };
        let mut script = script;
        for _ in 0..dice.roll(8) {
            script.options.push(pick(&mut dice, &some));
        }
        for _ in 0..dice.roll(4) {
            script.options.push(pick(&mut dice, &keys));
        }
        assert!(model::shown_by_blood(&files, &script).is_some(), "Blood answers: {files:?} {script:?}");
        assert_eq!(rows_of(model::view(&files, &script)), rows_of(model::view_in_rust(&files, &script)), "{files:?} {script:?}");
        assert_eq!(super::frame_gen(&files.settings), Some(model::frame_gen_in_rust(&files.settings)), "{files:?}");
        assert_eq!(super::dlss_frame_gen(&files.settings), Some(model::dlss_frame_gen_in_rust(&files.settings)), "{files:?}");
        let changes: Vec<Change> = (0..dice.roll(4))
            .map(|_| {
                let key = if dice.roll(4) == 0 { pick(&mut dice, &keys) } else { pick(&mut dice, &some) };
                let of = table.iter().find(|s| s.key == key).filter(|_| dice.roll(4) != 0);
                let value = match of {
                    Some(s) => s.choices[dice.roll(s.choices.len() as u64) as usize].text.to_owned(),
                    None => pick(&mut dice, &values),
                };
                Change { key, value }
            })
            .collect();
        let switches: Vec<SwitchChange> = (0..dice.roll(3))
            .map(|_| SwitchChange { name: pick(&mut dice, &few), value: (dice.roll(3) != 0).then(|| pick(&mut dice, &switch_values)) })
            .collect();
        let ours = model::apply_by_blood(&files, &changes, &switches, &script).expect("Blood answers");
        assert_eq!(ours, model::apply_in_rust(&files, &changes, &switches, &script), "{files:?} {changes:?} {switches:?} {script:?}");
    }
    // Every option, every choice, into an empty file and back.
    let script = Script { rate_from_options: false, ..blank_script() };
    let mut files = Files::default();
    for s in table {
        for c in s.choices {
            let change = [Change { key: s.key.into(), value: c.text.into() }];
            let ours = model::apply_by_blood(&files, &change, &[], &script).expect("Blood answers").unwrap();
            assert_eq!(ours, model::apply_in_rust(&files, &change, &[], &script).unwrap(), "{} {}", s.key, c.text);
            files = ours;
        }
    }
    assert_eq!(rows_of(model::view(&files, &script)), rows_of(model::view_in_rust(&files, &script)));
}

fn rows_of(all: Vec<crate::model::Category>) -> Vec<(String, Vec<crate::model::Row>)> {
    all.into_iter().map(|c| (c.name, c.rows)).collect()
}

fn blank_script() -> crate::install::Script {
    crate::install::Script { home: Default::default(), cache_pick: Default::default(), rate_from_options: false, rates: Vec::new(), options: Vec::new(), safe: false }
}

/// Every file under `dir`, by its name from there, with what is in it.
fn tree(dir: &std::path::Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let mut left = vec![dir.to_owned()];
    while let Some(d) = left.pop() {
        for e in std::fs::read_dir(d).unwrap().map(Result::unwrap) {
            let name = e.path().strip_prefix(dir).unwrap().display().to_string();
            if e.path().is_dir() {
                left.push(e.path());
                out.push((name, None));
            } else {
                out.push((name, Some(std::fs::read(e.path()).unwrap())));
            }
        }
    }
    out.sort();
    out
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn saving_files_as_rust_does() {
    use crate::store::{commit_by_blood, commit_in_rust};
    assert!(files_on(), "no DLL");
    let pieces: [&[u8]; 9] = [b"a = 1", b"\n", b"\r\n", b"\xef\xbb\xbf", b"\xc3\xa9", b"\xe9", b"\xff", b" ", b"x"];
    let names = ["a.ini", r"bin\b.txt", "é c.ini", r"deep\new\d.ini", "e"];
    let (ours, theirs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for dir in [ours.path(), theirs.path()] {
        std::fs::create_dir_all(dir.join("copies").join("mine")).unwrap();
        std::fs::create_dir(dir.join("bin")).unwrap();
    }
    let mut dice = Dice(22);
    let mut blood_saves = 0;
    for round in 0..600 {
        let files: Vec<(&str, Vec<u8>)> = (0..dice.roll(4))
            .map(|_| {
                let name = names[dice.roll(names.len() as u64) as usize];
                let bytes = (0..dice.roll(4)).flat_map(|_| pieces[dice.roll(9) as usize].to_vec()).collect();
                (name, bytes)
            })
            .collect();
        let at = |dir: &std::path::Path| files.iter().map(|(n, b)| (dir.join(n), b.clone())).collect::<Vec<_>>();
        // Few stamps, so that they meet; enough copies that old ones go.
        let stamp = format!("20260101-0000{:02}", dice.roll(30));
        let by_blood = commit_by_blood(&ours.path().join("copies"), &stamp, &at(ours.path()));
        // Bytes no text gives back (a lone CR before CR LF) are Rust's to write.
        blood_saves += u32::from(by_blood.is_some());
        let a = by_blood.unwrap_or_else(|| commit_in_rust(&ours.path().join("copies"), &stamp, &at(ours.path())));
        let b = commit_in_rust(&theirs.path().join("copies"), &stamp, &at(theirs.path()));
        let named = |r: Result<Option<std::path::PathBuf>, String>, dir: &std::path::Path| r.map(|d| d.map(|d| d.strip_prefix(dir).unwrap().to_owned())).map_err(|_| ());
        assert_eq!(named(a, ours.path()), named(b, theirs.path()), "{round}: {files:?}");
        assert_eq!(tree(ours.path()), tree(theirs.path()), "{round}: {files:?}");
    }
    assert!(blood_saves > 400, "Blood did the saving: {blood_saves}");
}

#[test]
#[ignore = "needs LNX_BLOOD_DLL"]
fn reads_and_writes_as_rust_does() {
    use crate::disk;
    assert!(files_on(), "no DLL");
    let dir = tempfile::tempdir().unwrap();
    for (n, size) in [0, 1, 4095, 4096, 65535, 65536, 65537, 3 << 20].into_iter().enumerate() {
        let file = dir.path().join(format!("é {n}"));
        let bytes: Vec<u8> = (0..size).map(|i| (i * 31 % 256) as u8).collect();
        assert_eq!(super::write_file(file.to_str().unwrap(), &bytes, false), Some(Ok(())));
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "{size}");
        assert_eq!(super::read_file(file.to_str().unwrap()).unwrap().unwrap(), bytes, "{size}");
    }
    let none = dir.path().join("none");
    assert_eq!(disk::read(&none).unwrap_err().kind(), std::io::ErrorKind::NotFound);
    assert!(disk::read(dir.path()).is_err(), "a folder is not a file");
    let deep = dir.path().join(r"one\two\file");
    assert!(disk::write(&deep, "x").is_err(), "no folder is made unasked");
    disk::write_in(&deep, "x").unwrap();
    assert_eq!(disk::read_to_string(&deep).unwrap(), "x");
    disk::write(&deep, b"\xff").unwrap();
    assert_eq!(disk::read_to_string(&deep).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
}
