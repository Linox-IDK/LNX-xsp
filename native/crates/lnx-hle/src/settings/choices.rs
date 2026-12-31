//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The options whose values go from the finest to the coarsest: shown from the lowest level up, as every other scale.
const FINEST_FIRST: [&str; 2] = ["upscaler_mode", "texture_detail"];

/// A size of the picture, with the word a player looks for beside one wider than 16:9: there is no other sign of it in the menu.
pub(super) fn size_name(text: &str, value: f64) -> String {
    let (width, height) = lnx_game::settings::size_of(value);
    let size = text.replacen('x', " \u{d7} ", 1);
    if u64::from(width) * 9 > u64::from(height) * 16 { format!("{size} \u{b7} {}", lnx_core::i18n::text("menu.choice.ultrawide")) } else { size }
}

/// Whether a start option's values are things to pick from, of which none is more than another: a button of the pad, where
/// a sound comes out.
fn names_things(key: &str) -> bool {
    key == "ds_speaker" || ["pad_", "ds_swipe_", "ds_edge_"].iter().any(|start| key.starts_with(start))
}
