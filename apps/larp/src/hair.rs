//! Hair behind which the sun stands: `LNX_HAIR_SHADOWS=0` leaves it as the title has it, a
//! glowing rim around the head.
//!
//! The title (game_scarlett_master.exe 1.0.2.1, image offsets) shades the sun's shadow of hair
//! with programs of its own (`CS_ShadowRenderTiledMiscHair*`), but only in the tiles of a box
//! that the submit of a character's hair strands (+0x3b0180) puts around them, and the box is
//! made only for draws with bit 28 of their flags. That bit follows three bytes set once at boot
//! (+0x5b28110), when `rt_local_shadows` (+0x58c of the settings) is above Low. Local lights have
//! nothing to do with the sun here, yet at Low, the title's own value, hair gets the shadow of
//! plain surfaces and the sun shines through it.
//!
//! Raising `rt_local_shadows` helps too, but turns on the local lights' traced shadows with it.
//! Here only the bit is set: the `and` that clears it before the bytes' answer goes in becomes
//! an `or` that sets it. What it takes is a few more tiles in the hair programs.
//!
//! That the hair box hangs on this bit was found by larp More Better (its `hair.rs`, GPL-3.0);
//! checked in the title's code, and patched in our own way.

/// `mov eax, [rbp-10h] ; xor ecx, ecx ; and eax, 0EFFFFFFFh ; vxorps xmm6, xmm6, xmm6`: where
/// both answers (the bytes' in `ecx`, or none) meet the draw's flags.
const FLAGS_AT: usize = 0x3b_10c8;
const FLAGS: [u8; 14] = [0x8b, 0x45, 0xf0, 0x31, 0xc9, 0x25, 0xff, 0xff, 0xff, 0xef, 0xc5, 0xc8, 0x57, 0xf6];
/// The `and`, 5 bytes from here.
const AND: usize = 5;
/// `or eax, 10000000h`, as long as the `and`.
const OR: [u8; 5] = [0x0d, 0x00, 0x00, 0x00, 0x10];

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

/// Patches the title image of `size` bytes at `base`, unless `LNX_HAIR_SHADOWS=0`. Call before
/// the title runs.
pub fn install(base: usize, size: usize) {
    if !wanted(std::env::var("LNX_HAIR_SHADOWS").ok().as_deref()) {
        tracing::info!("title patch: hair in the sun left as the title has it (LNX_HAIR_SHADOWS=0)");
        return;
    }
    tracing::info!("title patch: {}", hair_box(base, size));
}

fn hair_box(base: usize, size: usize) -> String {
    // SAFETY: read only when inside the mapped image.
    let known = FLAGS_AT + FLAGS.len() <= size
        && unsafe { std::slice::from_raw_parts((base + FLAGS_AT) as *const u8, FLAGS.len()) == FLAGS };
    if !known {
        return "hair in the sun left as it is: the title's bytes are not the ones expected (another build?)".into();
    }
    // SAFETY: one whole instruction of this image, compared above, gives way to one of the same
    // length that writes the same register and flags; no title code runs yet.
    match unsafe { larp_loader::patch(base + FLAGS_AT + AND, &FLAGS[AND..AND + OR.len()], &OR) } {
        Ok(()) => "hair has its own shadow in the sun (LNX_HAIR_SHADOWS=0 leaves it out)".into(),
        Err(e) => format!("hair in the sun left as it is: title+{:#x} not patched: {e}", FLAGS_AT + AND),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_instruction_gives_way_to_one_that_sets_what_it_cleared() {
        // `and eax, imm32` and `or eax, imm32`: the same length, opposite masks.
        let old = &FLAGS[AND..AND + OR.len()];
        assert_eq!((old[0], OR[0]), (0x25, 0x0d));
        let mask = |b: &[u8]| u32::from_le_bytes(b[1..5].try_into().unwrap());
        assert_eq!(mask(old), !mask(&OR));
        assert_eq!(mask(&OR), 1 << 28);
    }

    #[test]
    fn another_build_is_left_alone() {
        let image = vec![0xccu8; FLAGS_AT + 64];
        assert!(hair_box(image.as_ptr() as usize, image.len()).contains("left as it is"));
        assert!(hair_box(image.as_ptr() as usize, FLAGS_AT + 4).contains("left as it is"));
        assert!(image.iter().all(|&b| b == 0xcc));
    }

    #[test]
    fn it_is_on_unless_turned_off() {
        assert!(wanted(None) && wanted(Some("")) && wanted(Some("1")));
        assert!(!wanted(Some("0")) && !wanted(Some(" OFF ")));
    }
}
