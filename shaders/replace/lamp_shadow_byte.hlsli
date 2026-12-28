// lamp_shadow_byte.hlsli: the two bytes of a pixel in the local lights' ray-traced shadow atlases, shared by
// every replacement that writes or reads them: the tracers 07c93bfb77fecebb, 96ccb14ef981fd85, 0e64f14fae060d04,
// 002e93a6cc2aa355 and dbdbf36298727135, the filters b1eb5db361c10621 and c07823591d4c66c0. Change them together.
//
// A pixel has a visibility v (0 to 1) and an age: the frames v was gathered over, 0 to 3. The tracers give age 0
// to a tile whose shadow is cast by something that moves, so that the next frame starts it anew.
//
// The filters' atlas (tracers: table 1 +0x240; filters: +0x80) holds round(63 sqrt(v)) << 2 | age. The console
// has the age on top (<< 6). Two writers of the atlas are translated programs, e6ac855a4cddb16d and
// eb9a057a81d18c42, whose code has the first form (crates/larp-shader/src/emit/by_hash/code.rs), so everything
// here has it: decoded the console's way, their half lit pixels were black.
//
// The lighting's atlas (tracers: +0x260; filters: +0x120) is read by the light draws as byte / 255 and, the next
// frame, by the tracers as their history (+0xe0). The console's byte there reads wrong as a plain visibility: a
// pixel in full shadow is its age. So the byte is v to within 2 / 255 (white of age 1: 251), and its low bits are the age:
//   ages 2 and 3: the even bytes, and 255 (the tracers go on with min(3, 1 + age): one and the same);
//   age 0: the bytes 1 mod 4, so black is 1;
//   age 1: the bytes 3 mod 4; below 2 / 255, the byte of age 3, so that black is no brighter than 1.
// Without an age every history was a settled one, and what moved left dark patches behind.
//
// Tiles 4 wide (bit 0 of the pass's flags) hold two pixels a byte, 4 bits each, which the light draws take by the
// pixel's parity: no room for an age there, and the history is a settled one.
//
// That the lighting's byte can carry the age: DexterZoo (JaxeMaster/Jaxe#364). This encoding is our own.

uint lamp_pack(float v, uint age)
{
    return (uint(mad(63.0f, sqrt(v), 0.5f)) << 2u) | min(age, 3u);
}

uint lamp_lit(float v, uint age)
{
    float x = 255.0f * saturate(v);
    if (age == 0u)
        return 4u * min(uint(0.25f * x + 0.25f), 63u) + 1u;
    if (age == 1u && x >= 2.0f)
        return 4u * min(uint(0.25f * x - 0.25f), 62u) + 3u;
    return x >= 254.0f ? 255u : 2u * uint(0.5f * x + 0.5f);
}

// The history's visibility: the black of age 0 is black.
float lamp_history(uint b)
{
    return b == 1u ? 0.0f : float(b) / 255.0f;
}

float lamp_history_age(uint b)
{
    return (b & 1u) == 0u || b == 255u ? 3.0f : (b & 3u) == 1u ? 0.0f : 1.0f;
}
