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
