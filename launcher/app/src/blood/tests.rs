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
    let pieces = ["0", "1", "2", "9", "10", "4294967295", "4294967296", ".", ".", ".", "v", "+", "-", " ", "test"];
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
