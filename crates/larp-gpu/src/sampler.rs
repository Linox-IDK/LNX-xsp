//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    /// `one_tap_point`: an anisotropic point sampler of one tap reads one
    /// texel; as an anisotropic one the host would smooth it.
    /// (After larp-more-better and VODKA, GPL-3.0.)
    fn host(&self, one_tap_point: bool) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let one_texel = one_tap_point && self.mag == 2 && self.min == 2 && self.anisotropy <= 1;
        let aniso = (self.mag >= 2 || self.min >= 2) && !one_texel;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: self.bias,
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// The host's LOD bias for a console sampler's two: the title puts its upscaler's bias in the
/// second (-1.58 at 2/3 scale, -2 at half), which was dropped, so textures were soft under an
/// upscaler. The second is held to the console field's range and the sum to the host's; a second
/// that is not a number adds nothing. (As larp-frontier 6d88d32, after mythical.)
fn level_bias(first: f32, second: f32) -> f32 {
    let second = if second.is_nan() { 0.0 } else { second.clamp(-2.0, 1.9375) };
    if second == 0.0 {
        return first;
    }
    (first + second).clamp(-16.0, 15.99)
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    console_with(words, one_tap_point())
}

fn console_with(words: &[u32; 27], one_tap_point: bool) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: level_bias(f(11), f(12)),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host(one_tap_point)
}

/// `LNX_ONE_TAP_POINT` (on unless `0`): see [`Fields::host`].
fn one_tap_point() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LNX_ONE_TAP_POINT").is_ok_and(|v| v.trim() == "0"))
}

/// The anisotropy of a sampler with this filter, `own` the title's, with at least `least` asked
/// for (`LNX_ANISO`).
fn anisotropy(filter: D3D12_FILTER, own: u32, least: u32) -> u32 {
    if filter == D3D12_FILTER_ANISOTROPIC && own > 1 { own.max(least) } else { own }
}

/// `desc`, a sampler the title makes while it runs, at the anisotropy asked for (`LNX_ANISO`,
/// the title's own unset). Only samplers that take more than one tap already are raised. The
/// static samplers of the title's shaders (five of 25 are anisotropic) keep their level: they
/// are part of the pipelines, which would all be built again.
pub(crate) fn filtered(mut desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    static LEAST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // The title's levels seen (a bit each), for one line a level.
    static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let least = *LEAST.get_or_init(|| std::env::var("LNX_ANISO").map_or(0, |v| parse_aniso(&v)));
    let own = desc.MaxAnisotropy;
    desc.MaxAnisotropy = anisotropy(desc.Filter, own, least);
    if desc.Filter == D3D12_FILTER_ANISOTROPIC {
        let bit = 1 << own.min(31);
        if SEEN.fetch_or(bit, std::sync::atomic::Ordering::Relaxed) & bit == 0 {
            tracing::info!(own, made = desc.MaxAnisotropy, "sampler: anisotropic filtering, the title's level and ours (LNX_ANISO)");
        }
    }
    desc
}

/// The level `LNX_ANISO` names: 2 to 16; anything else none.
fn parse_aniso(v: &str) -> u32 {
    v.trim().parse().ok().filter(|n| (2..=16).contains(n)).unwrap_or(0)
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    /// A console sampler's words: magnification, minification, mip filter, anisotropy.
    fn words(mag: u32, min: u32, mip: u32, anisotropy: u32) -> [u32; 27] {
        let mut w = [0; 27];
        (w[1], w[2], w[3], w[13]) = (mag, min, mip, anisotropy);
        w[10] = 12.0f32.to_bits();
        w
    }

    #[test]
    fn an_anisotropic_point_sampler_of_one_tap_reads_one_texel() {
        let one = console_with(&words(2, 2, 1, 1), true);
        assert_eq!((one.Filter, one.MaxAnisotropy), (D3D12_FILTER_MIN_MAG_MIP_POINT, 1));
        let linear_mips = console_with(&words(2, 2, 2, 1), true);
        assert_eq!(linear_mips.Filter, D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR);
        assert_eq!(console_with(&words(2, 2, 2, 1), false).Filter, D3D12_FILTER_ANISOTROPIC, "switched off");
        assert_eq!(console_with(&words(2, 2, 2, 4), true).Filter, D3D12_FILTER_ANISOTROPIC, "more taps");
        assert_eq!(console_with(&words(3, 3, 2, 1), true).Filter, D3D12_FILTER_ANISOTROPIC, "bilinear");
    }

    #[test]
    fn only_samplers_that_filter_anisotropically_are_raised() {
        assert_eq!(anisotropy(D3D12_FILTER_ANISOTROPIC, 4, 16), 16);
        assert_eq!(anisotropy(D3D12_FILTER_ANISOTROPIC, 2, 8), 8);
        assert_eq!(anisotropy(D3D12_FILTER_ANISOTROPIC, 16, 8), 16, "never lowered");
        assert_eq!(anisotropy(D3D12_FILTER_ANISOTROPIC, 1, 16), 1, "one tap asked for");
        assert_eq!(anisotropy(D3D12_FILTER_ANISOTROPIC, 4, 0), 4, "switched off");
        assert_eq!(anisotropy(D3D12_FILTER_COMPARISON_ANISOTROPIC, 4, 16), 4);
        assert_eq!(anisotropy(D3D12_FILTER_MINIMUM_ANISOTROPIC, 4, 16), 4);
        assert_eq!(anisotropy(D3D12_FILTER_MIN_MAG_MIP_LINEAR, 1, 16), 1);
    }

    #[test]
    fn the_switch_names_a_level() {
        assert_eq!(["16", " 8 ", "0", "", "1", "32", "on"].map(parse_aniso), [16, 8, 0, 0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod bias_tests {
    use super::level_bias;

    #[test]
    fn the_second_bias_is_added_within_its_range() {
        assert_eq!(level_bias(0.0, 0.0), 0.0);
        assert_eq!(level_bias(-0.5, -1.58), -0.5 - 1.58);
        assert_eq!(level_bias(0.0, -9.0), -2.0);
        assert_eq!(level_bias(0.0, 9.0), 1.9375);
        assert_eq!(level_bias(1.0, f32::NAN), 1.0);
        assert_eq!(level_bias(-15.5, -2.0), -16.0);
    }
}
