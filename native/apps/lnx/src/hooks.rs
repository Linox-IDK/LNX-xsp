//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The stub for [`lnx_loader::call_stub`] that goes on into `code`: a jump by the address behind it.
pub(crate) fn jump_to(code: usize) -> [u8; 14] {
    let mut stub = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    stub[6..].copy_from_slice(&code.to_le_bytes());
    stub
}

/// `LNX_USUAL_HAIR_SUN_SHADOWS=1`: characters' hair gets the sun's shadow from
/// the title's own hair programs with `rt_local_shadows` at Low
/// (`lnx_game::hooks::Hooks::hair_sun_shadows`). The title gives those
/// programs the screen areas its CPU side marks as hair, and marks them only
/// when that setting is above Low, which the console never has and which is
/// held at Low here (`lnx_hle::settings`): at Low, hair the sun lights
/// from behind or beside glows through its whole volume. The three flags the
/// setting sets are left as they are, so the lamps' shadows do not change.
/// Off by default: the console's picture is the one without it. Call before
/// the title runs.
///
/// Adapted from a GPL-3.0-or-later port (docs/credits.md).
pub fn hair_sun_shadows(blake3_hex: &str, base: usize) {
    if !lnx_core::switch::on("LNX_USUAL_HAIR_SUN_SHADOWS") {
        return;
    }
    let Some(l) = lnx_game::hooks::hooks(blake3_hex).and_then(|h| h.hair_sun_shadows) else {
        tracing::warn!("hook: none for this build (the sun's shadow on hair)");
        return;
    };
    // SAFETY: the table is for this exact image (its hash), mapped at `base`, no title code runs yet and the patch
    // compares the whole block first; whole instructions give way to whole instructions, entered only at the first.
    match unsafe { lnx_loader::patch_part(base + l.rva, &l.old, l.at, l.to) } {
        Ok(()) => tracing::info!("hook: characters' hair gets the sun's hair shadows at Low too (LNX_USUAL_HAIR_SUN_SHADOWS)"),
        Err(e) => tracing::warn!("hook: the sun's shadow on hair left as the title has it: {e}"),
    }
}
