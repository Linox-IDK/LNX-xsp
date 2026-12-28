//! Which values may be infinite or no number, and the console's rounding of 1/x,
//! with their tests.

use super::*;

/// The values of `p` that may be infinite or NaN where every source is finite, for
/// [`crate::emit::LegacyMul::Near`]: what the console's reciprocals, square roots, logarithms,
/// exponentials, divide steps and `ldexp` write, followed through copies, lane selects,
/// width conversions and phis; with `follow`, through float arithmetic and bit operations too
/// (an infinity times a constant is one still), up to a result held within finite bounds
/// ([`Held::finite`]), and not from a maker whose source is held where it makes none
/// ([`Held::tame`]).
// shortcut: not infinities the program reads (a texture's, a buffer's: `by_hash` has a list),
// nor a finite sum or product past the largest float.
pub(super) fn non_finite_makers(p: &Program, follow: bool) -> HashSet<Value> {
    const MAKERS: &[&str] = &[
        "v_rcp_f32", "v_rcp_iflag_f32", "v_rsq_f32", "v_sqrt_f32", "v_log_f32", "v_exp_f32",
        "v_rcp_f16", "v_rsq_f16", "v_sqrt_f16", "v_log_f16", "v_exp_f16",
        "v_rcp_f64", "v_rsq_f64", "v_sqrt_f64",
        "v_div_fixup_f32", "v_div_fmas_f32", "v_div_scale_f32",
        "v_div_fixup_f16", "v_div_fixup_f64", "v_div_fmas_f64", "v_div_scale_f64",
        "v_ldexp_f32", "v_ldexp_f16", "v_ldexp_f64",
        "v_log_legacy_f32", "v_exp_legacy_f32",
    ];
    const COPIES: &[&str] = &[
        "v_mov_b32", "s_mov_b32", "v_cndmask_b32", "s_cselect_b32", "v_readfirstlane_b32",
        "v_readlane_b32", "v_writelane_b32", "v_movrels_b32", "v_movrelsd_b32",
        "v_movreld_b32", "s_movk_i32", "v_cvt_f32_f16", "v_cvt_f16_f32", "v_cvt_f32_f64",
        "v_cvt_f64_f32",
    ];
    // signs, and halves put together
    const BITS: &[&str] = &[
        "v_and_b32", "v_or_b32", "v_xor_b32", "v_bfi_b32", "v_and_or_b32", "v_lshl_or_b32",
        "v_lshlrev_b32", "v_lshrrev_b32", "v_pack_b32_f16", "v_cvt_pkrtz_f16_f32", "s_and_b32",
        "s_or_b32", "s_xor_b32", "s_bitset0_b32", "s_bitset1_b32",
    ];
    let float = |name: &str| {
        name.starts_with("v_")
            && ["_f32", "_f16", "_f64"].iter().any(|t| name.ends_with(t))
            && !["v_cmp", "v_cvt_", "v_interp_", "v_frexp_exp_"].iter().any(|t| name.starts_with(t))
    };
    let held = Held::of(p);
    let carries = |i: &Inst| {
        COPIES.contains(&i.name())
            || follow && (BITS.contains(&i.name()) || float(i.name()) && !held.finite(i))
    };
    let mut set: HashSet<Value> = p
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| MAKERS.contains(&i.name()) && !(follow && (held.tame(i) || held.finite(i))))
        .flat_map(|i| i.writes.iter().map(|w| w.1))
        .collect();
    loop {
        let before = set.len();
        for b in &p.blocks {
            for phi in &b.phis {
                if phi.args.iter().any(|a| set.contains(a)) {
                    set.insert(phi.value);
                }
            }
            for i in &b.insts {
                if i.reads.iter().any(|r| set.contains(&r.1)) && carries(i) {
                    set.extend(i.writes.iter().map(|w| w.1));
                }
            }
        }
        if set.len() == before {
            return set;
        }
    }
}

/// What a `v_max_f32` or `v_min_f32` with a finite constant holds its result above or below: the
/// constant also where the other source is a NaN.
pub(super) struct Held(pub(super) HashMap<Value, (Option<f32>, Option<f32>)>);

impl Held {
    pub(super) fn of(p: &Program) -> Self {
        let mut held = HashMap::new();
        for i in p.blocks.iter().flat_map(|b| &b.insts) {
            let above = match i.name() {
                "v_max_f32" => true,
                "v_min_f32" => false,
                _ => continue,
            };
            let Some(v) = Self::plain(i) else { continue };
            let k = v.src.iter().find_map(Self::constant);
            if let (Some(k), [w]) = (k, &i.writes[..]) {
                held.insert(w.1, if above { (Some(k), None) } else { (None, Some(k)) });
            }
        }
        Self(held)
    }

    /// The fields of `i` where nothing changes its sources or its result on the way.
    pub(super) fn plain(i: &Inst) -> Option<&crate::gfx10::Valu> {
        let Fields::Valu(v) = &i.fields else { return None };
        (v.neg == 0 && v.abs == 0 && v.omod == 0 && v.sdwa.is_none() && v.dpp.is_none()).then_some(v)
    }

    pub(super) fn constant(o: &Operand) -> Option<f32> {
        let bits = match *o {
            Operand::Const(code) => crate::resource::inline(code)?,
            Operand::Literal(bits) => bits,
            _ => return None,
        };
        Some(f32::from_bits(bits)).filter(|k| k.is_finite())
    }

    /// The bounds of the VGPR source `o` of `i`.
    pub(super) fn bounds(&self, i: &Inst, o: &Operand) -> (Option<f32>, Option<f32>) {
        let Operand::Vector { reg, .. } = *o else { return (None, None) };
        i.read(Reg::V(reg)).and_then(|v| self.0.get(&v)).copied().unwrap_or_default()
    }

    /// Whether what `i` writes is finite whatever it reads: clamped to 0..=1, or held between two
    /// constants.
    pub(super) fn finite(&self, i: &Inst) -> bool {
        if let Fields::Valu(v) = &i.fields
            && v.clamp
        {
            return true;
        }
        let Some(v) = Self::plain(i) else { return false };
        match i.name() {
            "v_med3_f32" => v.src.iter().filter_map(Self::constant).count() >= 2,
            name @ ("v_max_f32" | "v_min_f32") => {
                v.src.iter().any(|o| Self::constant(o).is_some())
                    && v.src.iter().any(|o| {
                        let (low, high) = self.bounds(i, o);
                        if name == "v_max_f32" { high.is_some() } else { low.is_some() }
                    })
            }
            _ => false,
        }
    }

    /// Whether the maker `i` makes no infinity and no NaN, its source being held: `1 / x` and
    /// `1 / sqrt(x)` above a normal number, a power below the largest exponent (these are finite
    /// whatever is held); a root above zero and a logarithm above a normal number (these follow
    /// their source).
    pub(super) fn tame(&self, i: &Inst) -> bool {
        let Some([o]) = Self::plain(i).map(|v| &v.src[..]) else { return false };
        let (low, high) = self.bounds(i, o);
        match i.name() {
            "v_rcp_f32" | "v_rsq_f32" | "v_log_f32" => low.is_some_and(|k| k >= f32::MIN_POSITIVE),
            "v_sqrt_f32" => low.is_some_and(|k| k >= 0.0),
            "v_exp_f32" => high.is_some_and(|k| k <= 127.0),
            _ => false,
        }
    }
}

/// `LARP_NEAR_FOLLOWS` (default on; `0` as before): `LARP_LEGACY_MUL=near` follows an infinity
/// through arithmetic. Read once.
pub(super) fn near_follows() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_NEAR_FOLLOWS").ok().is_none_or(|v| v.trim() != "0"))
}

/// Which of sources 0 and 1 of the multiply `inst` may be infinite or NaN with finite inputs: in
/// `non_finite`, a literal that is not finite, or read in a way the lowering does not follow (a
/// sub-dword or LDS-direct source).
pub(super) fn wild_sources(inst: &Inst, non_finite: &HashSet<Value>) -> [bool; 2] {
    let Fields::Valu(v) = &inst.fields else { return [true; 2] };
    let read = |r: Reg| inst.read(r).is_none_or(|val| non_finite.contains(&val));
    [0, 1].map(|k| {
        if v.sdwa.is_some_and(|s| s.src_sel.get(k).is_some_and(|&sel| sel < 6)) {
            return true;
        }
        match v.src.get(k) {
            Some(Operand::Vector { reg, .. }) => read(Reg::V(*reg)),
            Some(Operand::Scalar { code: NULL, .. }) => false,
            Some(Operand::Scalar { code, .. }) => read(Reg::S(*code)),
            // lds_direct reads memory; the rest are finite constants
            Some(Operand::Const(code)) => *code == 254,
            Some(Operand::Literal(bits)) => bits >> 23 & 0xFF == 0xFF,
            _ => true,
        }
    })
}

/// The largest exponent field [`Lower::rcp_rounded`] corrects: above it the reciprocal is
/// near or below the smallest normal, where a host that flushes denormals may return zero.
pub(super) const RCP_EXP_MAX: u32 = 251;

/// Roundings to a whole number: a reciprocal they read soon after is corrected
/// ([`Lower::rcp_quantized`]).
pub(super) const RCP_QUANTIZERS: &[&str] = &[
    "v_ceil_f32",
    "v_floor_f32",
    "v_trunc_f32",
    "v_rndne_f32",
    "v_fract_f32",
    "v_cvt_u32_f32",
    "v_cvt_i32_f32",
    "v_cvt_flr_i32_f32",
    "v_cvt_rpi_i32_f32",
];

/// The most [`RCP_CARRIERS`] a reciprocal may pass through to a rounding and be corrected.
pub(super) const RCP_QUANT_DEPTH: u32 = 1;

/// Float operations a reciprocal's error carries through on its way to a rounding.
pub(super) const RCP_CARRIERS: &[&str] = &[
    "v_mul_f32",
    "v_mul_legacy_f32",
    "v_mac_f32",
    "v_mac_legacy_f32",
    "v_fmac_f32",
    "v_fmac_legacy_f32",
    "v_mad_f32",
    "v_madak_f32",
    "v_madmk_f32",
    "v_mad_legacy_f32",
    "v_fma_f32",
    "v_fmaak_f32",
    "v_fmamk_f32",
    "v_fma_legacy_f32",
    "v_add_f32",
    "v_sub_f32",
    "v_subrev_f32",
    "v_min_f32",
    "v_max_f32",
];

/// Whether the console's immediate sampler with words 0 and 2 (`SQ_IMG_SAMP_WORD0-3`) takes a
/// point sample by rounding its scaled coordinate, from one level: its truncation bit (word 0,
/// bit 27) clear, point magnification and minification (word 2, bits 20-23), and a point mip
/// filter or none (word 2, bits 26-27): a linear one blends two levels, and the move is sized
/// for one.
pub(super) fn point_rounds(word0: u32, word2: u32) -> bool {
    word0 & (1 << 27) == 0 && word2 >> 20 & 0xF == 0 && word2 >> 26 & 3 <= 1
}

/// [`Lower::rcp_rounded`] on bits: `r` (near `1 / a`) moved to the rounded reciprocal.
#[cfg(test)]
pub(super) fn rcp_rounded_bits(a: u32, r: u32) -> u32 {
    let e = a >> 23 & 0xFF;
    if !(1..=RCP_EXP_MAX).contains(&e) {
        return r;
    }
    let ma = a & 0x7F_FFFF | 0x80_0000;
    let d = ma.wrapping_mul(r & 0x7F_FFFF | 0x80_0000) as i32;
    let inv = f32::from_bits(r & 0x7FFF_FFFF)
        * f32::from_bits(a & 0x7F80_0000)
        * f32::from_bits(0x3400_0000);
    let off = (d as f32 * inv).round_ties_even() as i32;
    let rb = r.wrapping_sub(off as u32);
    let d2 = (ma.wrapping_mul(rb & 0x7F_FFFF | 0x80_0000) << 1) as i32;
    let t = ma as i32;
    rb.wrapping_sub(u32::from(d2 > t)).wrapping_add(u32::from(d2 < -t))
}

#[cfg(test)]
mod rcp_tests {
    use super::rcp_rounded_bits;

    /// The rounded reciprocal, through f64: rounding twice is exact here (53 bits are more
    /// than twice 24 and two).
    fn rounded(a: f32) -> u32 {
        ((1.0 / f64::from(a)) as f32).to_bits()
    }

    #[test]
    fn a_quotient_a_few_ulps_off_is_moved_to_the_rounded_reciprocal() {
        // The widths that went wrong (984: a 1968 wide render) and their neighbours, powers
        // of two and their neighbours (where the reciprocal's ULP changes), the ends of the
        // range, and a spread of others.
        let mut values = vec![984.0f32, 992.0, 1000.0, 1.0, 2.0, 0.5, 3.0, 0.1, -7.3];
        values.extend([1.0f32.next_up(), 2.0f32.next_down(), 2.0f32.next_up()]);
        values.extend([f32::MIN_POSITIVE, f32::MIN_POSITIVE * 1.5, 2.0f32.powi(124) * 1.7]);
        let mut x = 0x1234_5678u32;
        for _ in 0..20_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let e = 1 + x % 251;
            values.push(f32::from_bits(x & 0x807F_FFFF | e << 23));
        }
        for a in values {
            let want = rounded(a);
            // Every normal quotient within 2.5 ULP of `1 / a`, the ULP taken at `1 / a`
            // (below a power of two that is half the one above, so up to 5 bit steps).
            let exact = 1.0 / f64::from(a);
            let ulp = f64::from_bits(exact.abs().to_bits() >> 52 << 52) / f64::from(1 << 23);
            for off in -6i32..=6 {
                let r = want.wrapping_add_signed(off);
                let err = (f64::from(f32::from_bits(r)) - exact).abs();
                if r & 0x7F80_0000 != 0 && err <= 2.5 * ulp {
                    assert_eq!(rcp_rounded_bits(a.to_bits(), r), want, "1/{a:e}, {off} off");
                }
            }
        }
        assert_eq!(rcp_rounded_bits(984.0f32.to_bits(), 0x3A85_3409), 0x3A85_3408);
        assert_eq!(rcp_rounded_bits(2.0f32.to_bits(), 0x3EFF_FFFB), 0x3F00_0000);
    }

    #[test]
    fn zero_denormals_infinities_and_nans_keep_the_quotient() {
        for a in [0.0f32, -0.0, 1e-40, f32::INFINITY, f32::NAN, 2.0f32.powi(125), f32::MAX] {
            let r = (1.0 / a).to_bits();
            assert_eq!(rcp_rounded_bits(a.to_bits(), r), r, "1/{a:e}");
        }
        // Just past the gate a quotient a step off stays off (its reciprocal is inexact).
        let a = 1.5 * 2.0f32.powi(125);
        let r = rounded(a) + 1;
        assert_eq!(rcp_rounded_bits(a.to_bits(), r), r, "1/{a:e}, one off");
    }
}

#[cfg(test)]
mod near_tests {
    use super::*;

    /// VOP1 `op` from and to VGPRs, VOP2 `op` with an inline constant, a literal or a VGPR first.
    fn one(op: u32, dst: u32, src: u32) -> Vec<u32> {
        vec![0x7E00_0000 | dst << 17 | op << 9 | 256 + src]
    }
    fn two(op: u32, dst: u32, a: u32, b: u32) -> Vec<u32> {
        vec![op << 25 | dst << 17 | b << 9 | 256 + a]
    }
    fn by(op: u32, dst: u32, k: f32, b: u32) -> Vec<u32> {
        vec![op << 25 | dst << 17 | b << 9 | 255, k.to_bits()]
    }
    const ADD: u32 = 3;
    const MUL: u32 = 7;
    const MIN: u32 = 15;
    const MAX: u32 = 16;
    const EXP: u32 = 0x25;
    const LOG: u32 = 0x27;
    const RCP: u32 = 0x2A;
    const SQRT: u32 = 0x33;

    /// Which sources of the last instruction of `code` may not be finite.
    fn wild(code: &[Vec<u32>], follow: bool) -> [bool; 2] {
        let end = vec![0xBF81_0000];
        let bytes: Vec<u8> = code.iter().chain([&end]).flatten().flat_map(|w| w.to_le_bytes()).collect();
        let p = crate::ir::build(&bytes, false, 16).unwrap();
        let last = &p.blocks[0].insts[code.len() - 1];
        assert_eq!(last.name(), "v_mul_legacy_f32");
        wild_sources(last, &non_finite_makers(&p, follow))
    }

    /// `1 / x`, by a constant or with a term added, times something: the infinity comes through.
    #[test]
    fn near_follows_an_infinity_through_arithmetic() {
        let scaled = [one(RCP, 1, 0), by(MUL, 2, 0.25, 1), two(MUL, 3, 2, 0)];
        let shifted = [one(LOG, 1, 0), two(ADD, 2, 0, 1), two(MUL, 3, 2, 0)];
        for code in [&scaled, &shifted] {
            assert_eq!(wild(code, true), [true, false]);
            assert_eq!(wild(code, false), [false, false], "as before");
        }
        // straight from the reciprocal, as before
        assert_eq!(wild(&[one(RCP, 1, 0), two(MUL, 3, 0, 1)], true), [false, true]);
        assert_eq!(wild(&[by(MUL, 2, 0.25, 1), two(MUL, 3, 2, 0)], true), [false, false]);
    }

    /// A clamped result is in 0..=1 whatever went in.
    #[test]
    fn near_stops_at_a_clamp() {
        let clamped = vec![0xD507_8002, 0x0002_0300 | 0x100]; // v_mul_legacy_f32 v2, v0, v1 clamp
        let code = [one(RCP, 1, 0), clamped, by(MUL, 4, 3.0, 2), two(MUL, 3, 4, 0)];
        assert_eq!(wild(&code, true), [false, false]);
    }

    /// The reciprocal of something held above a constant, a root of something held above zero and
    /// a power of something held below a constant stay finite.
    #[test]
    fn near_drops_makers_whose_source_is_held() {
        let of = |hold: Vec<u32>, op| wild(&[hold, one(op, 2, 1), two(MUL, 3, 2, 0)], true);
        assert_eq!(of(by(MAX, 1, 0.001, 0), RCP), [false, false]);
        assert_eq!(of(by(MAX, 1, 1.0e-42, 0), RCP), [true, false], "a denormal's is infinite");
        assert_eq!(of(by(MAX, 1, 0.0, 0), RCP), [true, false]);
        assert_eq!(of(by(MAX, 1, 0.0, 0), SQRT), [false, false]);
        assert_eq!(of(by(MIN, 1, 0.0, 0), SQRT), [true, false]);
        assert_eq!(of(by(MIN, 1, 10.0, 0), EXP), [false, false]);
        assert_eq!(of(by(MIN, 1, 200.0, 0), EXP), [true, false]);
        assert_eq!(of(by(MAX, 1, 10.0, 0), EXP), [true, false]);
    }
}
