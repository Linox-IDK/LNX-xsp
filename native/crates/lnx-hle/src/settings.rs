//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The most the option `key` is let to have, above which the title's picture
/// is reported to break, why, and the variable that lets it run; `None`:
/// nothing holds it. `title` is the title's own value (unused today). The
/// menu and the launcher do not show what is above; only the log says it.
///
/// - `rt_local_shadows`: above Low, lamps cast blocky tiles and dark spots
///   indoors, whatever value the title starts with.
/// - `global_illumination_quality`: at Ultra, white fog outdoors.
///
/// `tree_quality` is free: above Medium trees at some distance were gone, until
/// `apps/lnx/src/trees.rs` kept them. So is `imposter_quality`: its two
/// numbers (tables at +0x615a110 and +0x5fc6ef0) are read where one of four
/// levels is picked for the stand-in's picture (+0xc7034a, +0xea1c30 and
/// +0xea1c38), at no distance of a tree's.
fn held(key: &str, _title: Option<f64>, free: Free) -> Option<(f64, &'static str, &'static str)> {
    match key {
        // Low, the console's own: the title's value read at its first apply
        // can be one an earlier run saved in the title's own settings, so it
        // is not taken as the most.
        "rt_local_shadows" if !free.local => {
            Some((0.0, "local lights cast blocky tiles and dark spots above Low", "LNX_USUAL_RT_LOCAL_SHADOWS_ABOVE_RETAIL"))
        }
        "global_illumination_quality" if !free.gi_ultra => {
            Some((2.0, "above it outdoor white fog appears", "LNX_USUAL_RT_GI_ULTRA"))
        }
        _ => None,
    }
}

fn display_choice(target: Target, text: &str) -> String {
    if target == Target::Language {
        return lnx_core::i18n::language_name(text).unwrap_or(text).to_owned();
    }
    let key = match text {
        "off" => Some("menu.choice.off"),
        "on" => Some("menu.choice.on"),
        "low" => Some("menu.choice.low"),
        "medium" => Some("menu.choice.medium"),
        "high" => Some("menu.choice.high"),
        "ultra" => Some("menu.choice.ultra"),
        "native" => Some("menu.choice.native"),
        "ultra quality" => Some("menu.choice.ultra_quality"),
        "quality" => Some("menu.choice.quality"),
        "balanced" => Some("menu.choice.balanced"),
        "performance" => Some("menu.choice.performance"),
        "ultra performance" => Some("menu.choice.ultra_performance"),
        "boost" => Some("menu.choice.boost"),
        "soft" => Some("menu.choice.soft"),
        "full" => Some("menu.choice.full"),
        "1 level down" => Some("menu.choice.1_level_down"),
        "2 levels down" => Some("menu.choice.2_levels_down"),
        "auto" => Some("menu.choice.auto"),
        "always" => Some("menu.choice.always"),
        "unlimited" => Some("menu.choice.unlimited"),
        "red" => Some("menu.choice.red"),
        "orange" => Some("menu.choice.orange"),
        "gold" => Some("menu.choice.gold"),
        "green" => Some("menu.choice.green"),
        "teal" => Some("menu.choice.teal"),
        "blue" => Some("menu.choice.blue"),
        "violet" => Some("menu.choice.violet"),
        "rose" => Some("menu.choice.rose"),
        "centered" => Some("menu.choice.centered"),
        "screen edges" => Some("menu.choice.screen_edges"),
        "style 1" | "style 2" | "style 3" => {
            return lnx_core::i18n::format("menu.choice.style", &[&text.trim_start_matches("style ")]);
        }
        // Names, written as their makers do.
        "ps5-pro" => return "PS5 Pro".to_owned(),
        "dlss" => return "DLSS".to_owned(),
        "fsr" => return "FSR".to_owned(),
        "dittosr" | "ditto" => return "DittoSR".to_owned(),
        "mvfg" => return "MVFG".to_owned(),
        "xess" => return "XeSS".to_owned(),
        "xefg" => return "XeFG".to_owned(),
        _ => None,
    };
    key.map_or_else(|| text.to_owned(), |k| lnx_core::i18n::text(k).to_owned())
}

/// The settings file's keys that are the layer's own and no option of the
/// menu: `lnx run` reads them before the title starts ([`layer_value`]).
pub const LAYER_KEYS: &[&str] = &["pipeline_cache_dir", "keep_graphics_pipelines"];
