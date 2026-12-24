//! Far trees as sharp as the rest under an upscaler (`LNX_FAR_TREES=0`: as
//! they were).
//!
//! The title draws its far trees as flat pictures, all of them with
//! `PS_ImposterDeferredLodNC` (and its burning twin, `...FireNC`). Those two
//! programs read the pictures through a sampler of their own, written into
//! their code: it never goes through `CreateSampler`, so the bias of
//! `crate::mip_bias` did not reach it, and the pictures were read at the
//! detail of the size the scene is drawn at.
//!
//! Here that sampler gets the same bias. It is one of the host root
//! signature's static samplers ([`samplers`]), so no shader is translated
//! again; the root signature is part of a pipeline's name on disk
//! (`crate::pipeline::blobs`), so only the pipelines with one of the two
//! programs are built again, and again when the upscaler's quality, and with
//! it the bias, is another.
//!
//! The bias is worked out once a run, from the settings' render scale: the
//! pipelines are made before the upscaler says its own, and all must agree.
//!
//! The title picks the level of the pictures it loads apart from the shader,
//! with an offset of its own; `apps/larp/src/fartrees.rs` lowers it by
//! [`bias`] too, or there would be nothing finer to read.

use std::borrow::Cow;
use std::sync::OnceLock;

use larp_shader::emit::StaticSampler;

/// Steps in one level: scales a hair apart share their pipelines.
const STEPS: f32 = 8.0;

/// A `stage` shader named `name` draws the far trees' pictures.
pub(crate) fn of_name(stage: &str, name: Option<&str>) -> bool {
    stage == "pixel" && name.is_some_and(|n| crate::cullfirst::bare(n).starts_with("PS_ImposterDeferredLod"))
}

/// The bias of this run: `LARP_MIP_BIAS`'s for the settings' render scale, 0
/// with `LNX_FAR_TREES=0`.
pub fn bias() -> f32 {
    static BIAS: OnceLock<f32> = OnceLock::new();
    *BIAS.get_or_init(|| {
        let bias = if crate::switch_on("LNX_FAR_TREES") { stepped(crate::mip_bias::settled()) } else { 0.0 };
        tracing::info!(bias, "far trees: the bias of their pictures' sampler (LNX_FAR_TREES=0 turns it off)");
        bias
    })
}

fn stepped(bias: f32) -> f32 {
    // (`+ 0.0`: never a negative zero, whose bits would name other pipelines.)
    (bias * STEPS).round() / STEPS + 0.0
}

/// The static samplers of a program: `own`, or for the far trees' with this
/// run's bias.
pub(crate) fn samplers(far_trees: bool, own: &[StaticSampler]) -> Cow<'_, [StaticSampler]> {
    if far_trees { with_bias(own, bias()) } else { Cow::Borrowed(own) }
}

fn with_bias(own: &[StaticSampler], bias: f32) -> Cow<'_, [StaticSampler]> {
    if bias == 0.0 || !own.iter().any(takes) {
        return Cow::Borrowed(own);
    }
    Cow::Owned(own.iter().map(|s| StaticSampler { mip_lod_bias: if takes(s) { bias } else { s.mip_lod_bias }, ..*s }).collect())
}

/// Smooth in the picture and between its levels, with levels to choose from
/// and no bias of its own.
fn takes(s: &StaticSampler) -> bool {
    s.filter == 0x15 && s.mip_lod_bias == 0.0 && s.min_lod < s.max_lod
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The far trees' sampler as their code has it, and one without levels.
    fn own() -> [StaticSampler; 2] {
        [[0x92, 0x00c0_0000, 0x1850_0000, 0], [0x92, 0x00c0_0000, 0x1050_0000, 0]].map(StaticSampler::from_words)
    }

    #[test]
    fn the_programs_are_known_by_name() {
        assert!(of_name("pixel", Some("PS_ImposterDeferredLodNC_74592540")));
        assert!(of_name("pixel", Some("PS_ImposterDeferredLodFireNC_74592540")));
        assert!(!of_name("mesh", Some("PS_ImposterDeferredLodNC_74592540")));
        assert!(!of_name("pixel", Some("PS_Imposter_827db145")), "these take the title's samplers");
        assert!(!of_name("pixel", None));
    }

    #[test]
    fn only_the_pictures_sampler_is_biased() {
        let own = own();
        let out = with_bias(&own, -1.0);
        assert_eq!(out[0], StaticSampler { mip_lod_bias: -1.0, ..own[0] });
        assert_eq!(out[1], own[1]);
        assert!(matches!(with_bias(&own, 0.0), Cow::Borrowed(_)), "off: the same root signature, the same pipelines");
        assert!(matches!(with_bias(&own[1..], -1.0), Cow::Borrowed(_)));
    }

    #[test]
    fn the_bias_goes_in_steps() {
        assert_eq!(stepped(-1.0), -1.0);
        assert_eq!(stepped((2.0f32 / 3.0).log2()), -0.625);
        assert_eq!(stepped(-0.01).to_bits(), 0);
    }
}
