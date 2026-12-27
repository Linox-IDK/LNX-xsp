//! Which DLSS model upscales (NGX's "render preset"), by the card and the mode.
//!
//! The models L and M are made for cards that compute in FP8. An RTX 20 or 30 has none and pays more for them than
//! they give back: it gets K in every mode. An RTX 40 or newer gets NVIDIA's own choice for each mode: K up to
//! Balanced, M for Performance, L for Ultra Performance. (The rule as Vodka Continued has it, GPL-3.0-or-later,
//! written again here. It tells the cards apart by name; here the PCI device id does it.)
//!
//! A model picked in the F10 menu or in `LARP_DLSS_PRESET` is used in every mode. `LNX_DLSS_AUTO=0`: M where
//! nothing is picked, as before.

/// `NVSDK_NGX_DLSS_Hint_Render_Preset_K`, `_L`, `_M`.
const K: u32 = 11;
const L: u32 = 12;
const M: u32 = 13;

/// The first device id of Ada (RTX 40). Turing and Ampere (RTX 20 and 30) lie below it, whatever the card is
/// called; checked against every RTX card of the PCI id list (27 Dec 2026).
const FIRST_WITH_FP8: u32 = 0x2600;

/// One model for each of NGX's six hints, in the order DLAA, Quality, Balanced, Performance, Ultra Performance,
/// Ultra Quality.
pub(crate) type Hints = [u32; 6];

/// A model by its letter or number; `None` for `auto`, nothing and what names none.
fn picked(value: &str) -> Option<u32> {
    let value = value.trim();
    value.parse().ok().or_else(|| match value.to_ascii_uppercase().as_bytes() {
        [c @ b'A'..=b'O'] => Some(u32::from(c - b'A') + 1),
        _ => None,
    })
}

/// The models to ask for. `asked` is `LARP_DLSS_PRESET`, `by_card` is off with `LNX_DLSS_AUTO=0`, `device` is the
/// card's PCI device id (0: not known, taken as a card without FP8).
pub(crate) fn hints(asked: Option<&str>, by_card: bool, device: u32) -> Hints {
    match asked.and_then(picked) {
        Some(model) => [model; 6],
        None if !by_card => [M; 6],
        None if device < FIRST_WITH_FP8 => [K; 6],
        None => [K, K, K, M, L, K],
    }
}

/// Which hint NGX reads for a perf-quality value.
pub(crate) fn slot(quality: i32) -> usize {
    match quality {
        5 => 0, // DLAA
        2 => 1, // Quality
        1 => 2, // Balanced
        0 => 3, // Performance
        3 => 4, // Ultra Performance
        _ => 5, // Ultra Quality
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RTX_3060_TI: u32 = 0x2414;
    const RTX_2050_MOBILE: u32 = 0x25a9;
    /// Turing, whose name would read as a 40 series card's.
    const QUADRO_RTX_4000: u32 = 0x1eb1;
    const RTX_4090: u32 = 0x2684;
    const RTX_5060: u32 = 0x2d05;

    #[test]
    fn a_20_or_30_series_card_gets_k_in_every_mode() {
        for card in [RTX_3060_TI, RTX_2050_MOBILE, QUADRO_RTX_4000] {
            assert_eq!(hints(None, true, card), [K; 6], "{card:#x}");
        }
    }

    #[test]
    fn a_40_or_50_series_card_gets_the_model_made_for_the_mode() {
        for card in [RTX_4090, RTX_5060] {
            assert_eq!(hints(None, true, card), [K, K, K, M, L, K], "{card:#x}");
        }
    }

    #[test]
    fn a_card_that_is_not_known_gets_the_lighter_model() {
        assert_eq!(hints(None, true, 0), [K; 6]);
    }

    #[test]
    fn a_model_the_player_picked_is_used_in_every_mode_on_any_card() {
        for (asked, model) in [("M", M), ("k", K), (" L ", L), ("J", 10), ("11", K)] {
            for card in [RTX_3060_TI, RTX_4090] {
                assert_eq!(hints(Some(asked), true, card), [model; 6], "{asked} on {card:#x}");
            }
        }
    }

    #[test]
    fn auto_nothing_and_nonsense_all_choose_by_the_card() {
        for asked in [Some("auto"), Some("AUTO"), Some(""), Some("zz"), None] {
            assert_eq!(hints(asked, true, RTX_3060_TI), [K; 6], "{asked:?}");
        }
    }

    #[test]
    fn switched_off_it_is_m_as_before() {
        assert_eq!(hints(None, false, RTX_3060_TI), [M; 6]);
        assert_eq!(hints(Some("auto"), false, RTX_4090), [M; 6]);
        assert_eq!(hints(Some("K"), false, RTX_4090), [K; 6]);
    }

    #[test]
    fn each_perf_quality_value_reads_its_own_hint() {
        // NGX's values: DLAA 5, quality 2, balanced 1, performance 0, ultra performance 3, ultra quality 4.
        assert_eq!([5, 2, 1, 0, 3, 4].map(slot), [0, 1, 2, 3, 4, 5]);
    }
}
