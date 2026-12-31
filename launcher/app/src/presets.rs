//! Graphics presets, chosen for the card: changes to the same options the
//! player sees, nothing hidden.

use crate::card::{Card, Family};
use crate::model::Change;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub kanji: &'static str,
    pub about: &'static str,
    /// The best one to start from on this card.
    pub suggested: bool,
    /// The console the game sees; `None` leaves the player's choice.
    pub series_s: Option<bool>,
    pub changes: Vec<Change>,
}

/// What a preset sets, in this order.
const KEYS: [&str; 10] = [
    "graphics", "upscaler", "upscaler_mode", "frame_generation", "frame_generator", "reflex", "ray_tracing", "texture_detail", "motion_blur",
    "fps_mode",
];

pub fn presets(card: &Card) -> Vec<Preset> {
    // Blood says what each sets (`blood/presets.blood`); the Rust table
    // without the DLL.
    let mut all = presets_in_rust(card);
    for (at, preset) in all.iter_mut().enumerate() {
        in_blood(at as u64, preset, card);
    }
    all
}

/// Puts what Blood says into `preset`: all of it, or nothing.
fn in_blood(at: u64, preset: &mut Preset, card: &Card) -> Option<()> {
    let vram = card.vram_mb;
    let values = (0..KEYS.len() as u64).map(|key| crate::blood::preset_value(at, key, card.family, vram)).collect::<Option<Vec<_>>>()?;
    let (best, series_s) = (crate::blood::suggested(vram)?, crate::blood::series_s(at, vram)?);
    let (name, about) = crate::blood::preset_words(at)?;
    preset.changes = KEYS.iter().zip(values).map(|(k, value)| Change { key: (*k).into(), value }).collect();
    preset.suggested = best == at;
    preset.series_s = series_s;
    (preset.name, preset.about) = (name, about);
    Some(())
}

pub(crate) fn presets_in_rust(card: &Card) -> Vec<Preset> {
    let f = card.family;
    // An unknown card's memory counts as middling.
    let vram = if card.vram_mb == 0 { 8192 } else { card.vram_mb };
    let (small, eight, big) = (vram <= 6656, vram <= 9216, vram >= 15000);
    let nvidia = matches!(f, Family::Rtx50 | Family::Rtx40 | Family::Rtx | Family::Nvidia);
    let up = if f.dlss() { "dlss" } else { "fsr" };
    let maker = if f.dlss_frames() { "dlss" } else { "fsr" };
    let reflex = if nvidia { "on" } else { "default" };
    let suggested = if small { "performance" } else if eight { "balanced" } else { "quality" };
    let make = |id, name, kanji, about, series_s, values: [&str; 10]| Preset {
        id,
        name,
        kanji,
        about,
        suggested: id == suggested,
        series_s,
        changes: KEYS.iter().zip(values).map(|(k, v)| Change { key: (*k).into(), value: v.into() }).collect(),
    };
    // Generated frames take memory of their own, which a small card does not have.
    let frames = if small { "off" } else { "2x" };
    let coarser = if vram <= 4608 { "2 levels down" } else if small { "1 level down" } else { "full" };
    vec![
        make(
            "low",
            "Low-end PC",
            "軽",
            "For weak or old cards. Lowest detail, blurrier textures, half the render size, a third of the people.",
            Some(true),
            ["low", up, "performance", "off", maker, reflex, "off", "2 levels down", "off", "max"],
        ),
        make(
            "performance",
            "Performance",
            "疾",
            "Most frames a second. Lower detail, a small render size, far fewer people and cars.",
            Some(true),
            ["performance", up, "performance", frames, maker, reflex, "reduced", coarser, "off", "max"],
        ),
        make(
            "balanced",
            "Balanced",
            "均",
            "Upscaled from two thirds of your resolution, with FPS mode on: fewer people and cars, shorter draw distance, plain reflections.",
            Some(true),
            ["default", up, "quality", "off", maker, reflex, if eight { "reduced" } else { "full" }, "full", "default", "default"],
        ),
        make(
            "quality",
            "Quality",
            "極",
            "Best picture this card can be expected to hold. FPS mode off.",
            Some(eight),
            ["default", up, if big { "native (DLAA)" } else { "quality" }, "off", maker, reflex, "full", "full", "default", "off"],
        ),
        make(
            "pro",
            "PS5 Pro",
            "豪",
            "In the spirit of the PS5 Pro: Series X, ultra detail and full ray tracing. For cards with 12 GB or more.",
            Some(false),
            ["ultra", if f.dlss() { "dlss-rr" } else { up }, "quality", "off", maker, reflex, "full", "full", "default", "off"],
        ),
        make("own", "Game's own", "素", "Puts these options back to the values the game and the layer choose.", None, ["default"; 10]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Family;
    use larp_game::settings::{SETTINGS, parse};

    fn card(family: Family, vram_mb: u64) -> Card {
        Card { name: "x".into(), family, vram_mb, device: None }
    }

    fn value(p: &Preset, key: &str) -> String {
        p.changes.iter().find(|c| c.key == key).unwrap().value.clone()
    }

    #[test]
    fn every_value_is_one_the_game_takes() {
        for family in [Family::Rtx50, Family::Rtx40, Family::Rtx, Family::Nvidia, Family::Amd, Family::Intel, Family::Unknown] {
            for vram in [0, 4096, 6144, 7891, 12000, 16000, 24000] {
                let all = presets(&card(family, vram));
                assert_eq!(all.iter().filter(|p| p.suggested).count(), 1);
                for c in all.iter().flat_map(|p| &p.changes) {
                    let s = SETTINGS.iter().find(|s| s.key == c.key).unwrap_or_else(|| panic!("no option {}", c.key));
                    assert!(parse(s, &c.value).is_some(), "{} = {}", c.key, c.value);
                }
            }
        }
    }

    #[test]
    fn every_preset_sets_the_same_options_so_one_leaves_nothing_of_another() {
        let all = presets(&card(Family::Rtx50, 7891));
        let keys = |p: &Preset| p.changes.iter().map(|c| c.key.clone()).collect::<Vec<_>>();
        for p in &all {
            assert_eq!(keys(p), keys(&all[0]), "{}", p.id);
        }
    }

    #[test]
    fn the_pro_preset_is_for_big_cards_and_turns_the_detail_up() {
        let big = presets(&card(Family::Rtx50, 16000));
        let pro = big.iter().find(|p| p.id == "pro").expect("a pro preset");
        assert_eq!(value(pro, "graphics"), "ultra");
        assert_eq!(value(pro, "ray_tracing"), "full");
        assert_eq!(value(pro, "upscaler"), "dlss-rr");
        assert_eq!(pro.series_s, Some(false));
        assert!(!pro.suggested, "never picked for the player");
        let amd = presets(&card(Family::Amd, 16000));
        assert_eq!(value(amd.iter().find(|p| p.id == "pro").unwrap(), "upscaler"), "fsr");
    }

    #[test]
    fn the_low_end_preset_is_the_lightest() {
        let all = presets(&card(Family::Rtx, 6144));
        let low = all.iter().find(|p| p.id == "low").expect("a low-end preset");
        assert_eq!(value(low, "graphics"), "low");
        assert_eq!(value(low, "texture_detail"), "2 levels down");
        assert_eq!(value(low, "ray_tracing"), "off");
        assert_eq!(value(low, "frame_generation"), "off");
        assert_eq!(all[0].id, "low", "listed first");
    }

    #[test]
    fn fps_mode_is_at_max_for_weak_pcs_and_off_where_the_picture_comes_first() {
        let all = presets(&card(Family::Rtx50, 16000));
        let fps = |id: &str| value(all.iter().find(|p| p.id == id).unwrap(), "fps_mode");
        for (id, want) in [("low", "max"), ("performance", "max"), ("balanced", "default"), ("quality", "off"), ("pro", "off"), ("own", "default")] {
            assert_eq!(fps(id), want, "{id}");
        }
    }

    #[test]
    fn a_preset_fits_the_card() {
        let by = |c: &Card, id: &str| presets(c).into_iter().find(|p| p.id == id).unwrap();
        let (rtx, amd) = (card(Family::Rtx50, 7891), card(Family::Amd, 16000));
        assert_eq!(value(&by(&rtx, "balanced"), "upscaler"), "dlss");
        assert_eq!(value(&by(&amd, "balanced"), "upscaler"), "fsr");
        assert_eq!(value(&by(&amd, "performance"), "reflex"), "default");
        assert_eq!(value(&by(&card(Family::Rtx, 10000), "performance"), "frame_generator"), "fsr");
        assert!(presets(&rtx).iter().any(|p| p.id == "balanced" && p.suggested));
        assert!(by(&rtx, "own").changes.iter().all(|c| c.value == "default"));
    }
}
