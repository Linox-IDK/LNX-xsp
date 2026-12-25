// The entry of `by_hash::STEADY_GLASS`.
//
// CS_TemporalResolve1_Alpha (34992f2b65a789a5) evens the few rays of a glass pixel out over time.
// It weighs the past by how far its brightness lies from the mean m of the rays around the pixel,
// against their spread s (0x1878-0x18ac: exp2(-10 * max(0, (|past - m| - s) / s))), and below one
// half (0x18e8) looks for another or starts afresh: a past further off than 1.1 s is dropped.
// s is the square root of E[x2] - m2 (v13, 0x1458). Where the rays around happen to agree, as in
// dark glass, s is next to nothing, so the past is dropped though nothing changed.
//
// Here s is the square root of E[x2] - (15/16) m2, which is at least a quarter of m: a past within
// about a quarter of the mean is always kept. The sum is not below 0, so the `abs` goes, which
// with `v_fmac` for `v_fma` makes the room for the factor. The rest is the title's, in an order
// that reads each register before it is written.
//
// The finding is DarlingLucia's (GPL-3.0); the code is ours.
&[Code {
    len: 9728,
    fnv: 0x4a91_3b36_d8c4_f41d,
    from: 0x140c,
    to: 0x1460,
    every_host: true,
    words: &[
        0x0E28_1309, // v_mul_legacy_f32 v20, v9, v9: m2
        0x0E28_28FF, // v_mul_legacy_f32 v20, -0.9375, v20
        0xBF70_0000,
        0x0E2C_0F07, // v_mul_legacy_f32 v22, v7, v7
        0x0E2E_1108, // v_mul_legacy_f32 v23, v8, v8
        0xD54B_001B, // v_fma_f32 v27, s68, v17, -0.5
        0x03C6_2244,
        0xD54B_001C, // v_fma_f32 v28, s69, v16, -0.5
        0x03C6_2045,
        0x5628_270E, // v_fmac_f32 v20, v14, v19: E[x2] - (15/16) m2
        0xD54B_0012, // v_fma_f32 v18, v14, v18, -v22
        0x845A_250E,
        0xD54B_0016, // v_fma_f32 v22, v14, v13, -v23
        0x845E_1B0E,
        0x7E1A_6714, // v_sqrt_f32 v13, v20: s
        0x2028_3680, // v_max_f32 v20, 0, v27
        0x2026_3880, // v_max_f32 v19, 0, v28
        0xD404_0106, // v_cmp_gt_f32 s[6:7], abs(v15), 1.0
        0x0001_E50F,
        0xD404_0108, // v_cmp_gt_f32 s[8:9], abs(v21), 1.0
        0x0001_E515,
    ],
}]
