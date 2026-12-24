//! Blocks of BC1 and BC7 texture data as pixels, for a picture the layer draws itself.
//!
//! BC7 is written from its public description (the Khronos Data Format
//! Specification, "BPTC compressed texture image formats"), whose partition
//! and anchor tables are the constants below. They are packed two bits to a
//! pixel as bcpack-rs has them (Ahmet Dedeler, MIT or Apache-2.0).

/// The four by four pixels of a block, rows top to bottom, each red, green, blue, alpha.
pub type Pixels = [[u8; 4]; 16];

/// How a BC7 mode divides its 128 bits.
struct Mode {
    subsets: usize,
    partition: u32,
    rotation: u32,
    chooses: u32,
    colour: u32,
    alpha: u32,
    /// One low bit more for each endpoint, or for each subset.
    own_low: bool,
    shared_low: bool,
    index: [u32; 2],
}

const fn mode(n: [u32; 6], own_low: bool, shared_low: bool, index: [u32; 2]) -> Mode {
    Mode {
        subsets: n[0] as usize,
        partition: n[1],
        rotation: n[2],
        chooses: n[3],
        colour: n[4],
        alpha: n[5],
        own_low,
        shared_low,
        index,
    }
}

const MODES: [Mode; 8] = [
    mode([3, 4, 0, 0, 4, 0], true, false, [3, 0]),
    mode([2, 6, 0, 0, 6, 0], false, true, [3, 0]),
    mode([3, 6, 0, 0, 5, 0], false, false, [2, 0]),
    mode([2, 6, 0, 0, 7, 0], true, false, [2, 0]),
    mode([1, 0, 2, 1, 5, 6], false, false, [2, 3]),
    mode([1, 0, 2, 0, 7, 8], false, false, [2, 2]),
    mode([1, 0, 0, 0, 7, 7], true, false, [4, 0]),
    mode([2, 6, 0, 0, 5, 5], true, false, [2, 0]),
];

/// The pixel, besides the first, whose index has a bit less, by partition: the second of two subsets',
#[rustfmt::skip]
const ANCHOR_2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,
    15, 2, 8, 2, 2, 8, 8, 15, 2, 8, 2, 2, 8, 8, 2, 2,
    15, 15, 6, 8, 2, 8, 15, 15, 2, 8, 2, 2, 2, 15, 15, 6,
    6, 2, 6, 8, 15, 15, 2, 2, 15, 15, 15, 15, 15, 2, 2, 15,
];
/// the second of three's,
#[rustfmt::skip]
const ANCHOR_3A: [u8; 64] = [
    3, 3, 15, 15, 8, 3, 15, 15, 8, 8, 6, 6, 6, 5, 3, 3,
    3, 3, 8, 15, 3, 3, 6, 10, 5, 8, 8, 6, 8, 5, 15, 15,
    8, 15, 3, 5, 6, 10, 8, 15, 15, 3, 15, 5, 15, 15, 15, 15,
    3, 15, 5, 5, 5, 8, 5, 10, 5, 10, 8, 13, 15, 12, 3, 3,
];
/// and the third's.
#[rustfmt::skip]
const ANCHOR_3B: [u8; 64] = [
    15, 8, 8, 3, 15, 15, 3, 8, 15, 15, 15, 15, 15, 15, 15, 8,
    15, 8, 15, 3, 15, 8, 15, 8, 3, 15, 6, 10, 15, 15, 10, 8,
    15, 3, 15, 10, 10, 8, 9, 10, 6, 15, 8, 15, 3, 6, 6, 8,
    15, 3, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 3, 15, 15, 8,
];
/// Each pixel's subset, two bits a pixel from the lowest: two subsets,
#[rustfmt::skip]
const PARTITION_2: [u32; 64] = [
    0x5050_5050, 0x4040_4040, 0x5454_5454, 0x5450_5040, 0x5040_4000, 0x5554_5450, 0x5554_5040, 0x5450_4000,
    0x5040_0000, 0x5555_5450, 0x5554_4000, 0x5440_0000, 0x5555_5440, 0x5555_0000, 0x5555_5500, 0x5500_0000,
    0x5515_0100, 0x0000_4054, 0x1501_0000, 0x0040_5054, 0x0000_4050, 0x1505_0100, 0x0501_0000, 0x4050_5054,
    0x0040_4050, 0x0501_0100, 0x1414_1414, 0x0514_1450, 0x0115_5440, 0x0055_5500, 0x1501_4054, 0x0541_4150,
    0x4444_4444, 0x5500_5500, 0x1144_1144, 0x0505_5050, 0x0550_0550, 0x1111_4444, 0x4114_4114, 0x4411_1144,
    0x1505_5054, 0x0105_5040, 0x0504_1050, 0x0545_5150, 0x1441_4114, 0x5005_0550, 0x4141_1414, 0x0014_1400,
    0x0004_1504, 0x0010_5410, 0x1054_1000, 0x0415_0400, 0x5041_0514, 0x4105_1450, 0x0541_5014, 0x1405_4150,
    0x4105_0514, 0x4150_5014, 0x4001_1554, 0x5415_0140, 0x5050_5500, 0x0055_5050, 0x1515_1010, 0x5454_0404,
];
/// and three.
#[rustfmt::skip]
const PARTITION_3: [u32; 64] = [
    0xAA68_5050, 0x6A5A_5040, 0x5A5A_4200, 0x5450_A0A8, 0xA5A5_0000, 0xA0A0_5050, 0x5555_A0A0, 0x5A5A_5050,
    0xAA55_0000, 0xAA55_5500, 0xAAAA_5500, 0x9090_9090, 0x9494_9494, 0xA4A4_A4A4, 0xA9A5_9450, 0x2A0A_4250,
    0xA594_5040, 0x0A42_5054, 0xA5A5_A500, 0x55A0_A0A0, 0xA8A8_5454, 0x6A6A_4040, 0xA4A4_5000, 0x1A1A_0500,
    0x0050_A4A4, 0xAAA5_9090, 0x1469_6914, 0x6969_1400, 0xA085_85A0, 0xAA82_1414, 0x50A4_A450, 0x6A5A_0200,
    0xA9A5_8000, 0x5090_A0A8, 0xA8A0_9050, 0x2424_2424, 0x00AA_5500, 0x2492_4924, 0x2449_9224, 0x50A5_0A50,
    0x500A_A550, 0xAAAA_4444, 0x6666_0000, 0xA5A0_A5A0, 0x50A0_50A0, 0x6928_6928, 0x44AA_AA44, 0x6666_6600,
    0xAA44_4444, 0x54A8_54A8, 0x9580_9580, 0x9696_9600, 0xA854_54A8, 0x8095_9580, 0xAA14_1414, 0x9696_0000,
    0xAAAA_1414, 0xA050_50A0, 0xA0A5_A5A0, 0x9600_0000, 0x4080_4080, 0xA9A8_A9A8, 0xAAAA_AA44, 0x2A4A_5254,
];

/// How much of the second endpoint each index takes, of 64, for indices of 2, 3 and 4 bits.
const WEIGHTS: [&[u32]; 3] = [
    &[0, 21, 43, 64],
    &[0, 9, 18, 27, 37, 46, 55, 64],
    &[0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64],
];

/// A BC7 block's pixels. One of the reserved kind is all zero, as on the card.
pub fn bc7(block: &[u8; 16]) -> Pixels {
    let bits = u128::from_le_bytes(*block);
    let Some(m) = MODES.get(bits.trailing_zeros() as usize) else {
        return [[0; 4]; 16];
    };
    let mut at = bits.trailing_zeros() + 1;
    let mut take = |n: u32| {
        let v = (bits >> at) as u32 & ((1 << n) - 1);
        at += n;
        v
    };
    let partition = take(m.partition) as usize;
    let rotation = take(m.rotation) as usize;
    let swapped = take(m.chooses) == 1;

    // Endpoints: every channel of all of them in turn, then their low bits.
    let mut ends = [[0u32; 4]; 6];
    let count = m.subsets * 2;
    for channel in 0..4 {
        let n = if channel < 3 { m.colour } else { m.alpha };
        for end in &mut ends[..count] {
            end[channel] = take(n);
        }
    }
    let low = u32::from(m.own_low || m.shared_low);
    if low == 1 {
        let mut shared = 0;
        for (i, end) in ends[..count].iter_mut().enumerate() {
            if m.own_low || i % 2 == 0 {
                shared = take(1);
            }
            *end = end.map(|v| v << 1 | shared);
        }
    }
    for end in &mut ends[..count] {
        for (channel, v) in end.iter_mut().enumerate() {
            let n = if channel < 3 { m.colour } else { m.alpha };
            *v = if n == 0 {
                255
            } else {
                // The top bits again below.
                let wide = *v << (8 - n - low);
                wide | wide >> (n + low)
            };
        }
    }

    let subset = |pixel: usize| match m.subsets {
        2 => (PARTITION_2[partition] >> (2 * pixel) & 3) as usize,
        3 => (PARTITION_3[partition] >> (2 * pixel) & 3) as usize,
        _ => 0,
    };
    // The first pixel of each subset has a bit less: its top one is 0.
    let anchor = |pixel: usize| {
        pixel == 0
            || (m.subsets == 2 && pixel == ANCHOR_2[partition] as usize)
            || (m.subsets == 3 && [ANCHOR_3A[partition], ANCHOR_3B[partition]].contains(&(pixel as u8)))
    };
    let mut index = [[0usize; 16]; 2];
    for (set, n) in m.index.into_iter().enumerate().filter(|(_, n)| *n > 0) {
        for (pixel, i) in index[set].iter_mut().enumerate() {
            *i = take(n - u32::from(anchor(pixel))) as usize;
        }
    }
    // Which index is the colour's, and which the alpha's.
    let (colour, alpha) = match (m.index[1] > 0, swapped) {
        (false, _) => (0, 0),
        (true, false) => (0, 1),
        (true, true) => (1, 0),
    };
    std::array::from_fn(|pixel| {
        let pair = subset(pixel) * 2;
        let mut rgba: [u8; 4] = std::array::from_fn(|channel| {
            let set = if channel < 3 { colour } else { alpha };
            let w = WEIGHTS[m.index[set] as usize - 2][index[set][pixel]];
            ((ends[pair][channel] * (64 - w) + ends[pair + 1][channel] * w + 32) >> 6) as u8
        });
        if rotation > 0 {
            rgba.swap(3, rotation - 1);
        }
        rgba
    })
}

/// A BC1 block's pixels.
pub fn bc1(block: &[u8; 8]) -> Pixels {
    let ends = [0, 2].map(|i| u16::from_le_bytes([block[i], block[i + 1]]));
    let index = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    let [a, b] = ends.map(|c| {
        let (r, g, b) = (u32::from(c >> 11), u32::from(c >> 5 & 63), u32::from(c & 31));
        [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
    });
    let between = |x: u32, y: u32| -> [u8; 4] {
        let c: [u8; 3] = std::array::from_fn(|n| ((a[n] * x + b[n] * y + (x + y) / 2) / (x + y)) as u8);
        [c[0], c[1], c[2], 255]
    };
    let colours = if ends[0] > ends[1] {
        [between(1, 0), between(0, 1), between(2, 1), between(1, 2)]
    } else {
        [between(1, 0), between(0, 1), between(1, 1), [0; 4]]
    };
    std::array::from_fn(|pixel| colours[(index >> (2 * pixel) & 3) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lays fields down as BC7 has them, the lowest bits first.
    fn block(fields: &[(u32, u32)]) -> [u8; 16] {
        let (mut bits, mut at) = (0u128, 0);
        for &(value, n) in fields {
            bits |= u128::from(value) << at;
            at += n;
        }
        assert_eq!(at, 128);
        bits.to_le_bytes()
    }

    #[test]
    fn one_colour_with_alpha() {
        // Mode 6: 7 bits a channel and a low bit an endpoint, both ends the same.
        let ends = [100, 100, 50, 50, 25, 25, 64, 64].map(|v| (v, 7));
        let mut fields = vec![(1 << 6, 7)];
        fields.extend(ends);
        fields.extend([(1, 1), (0, 1), (0, 3)]);
        fields.extend([(15, 4); 15]);
        let p = bc7(&block(&fields));
        assert_eq!(p[0], [201, 101, 51, 129]);
        assert_eq!(p[15], [200, 100, 50, 128]);
    }

    #[test]
    fn a_turned_channel_and_two_indices() {
        // Mode 5, rotation 1: alpha and red change places.
        let mut fields = vec![(1 << 5, 6), (1, 2)];
        fields.extend([10, 10, 20, 20, 30, 30].map(|v| (v, 7)));
        fields.extend([(0, 8), (255, 8)]);
        fields.extend([(0, 1), (0, 30)]);
        fields.extend([(1, 1), (0, 28), (3, 2)]);
        let p = bc7(&block(&fields));
        assert_eq!(p[1], [0, 40, 60, 20], "the first alpha end is red now");
        assert_eq!(p[0][0], 84, "a third of the way");
        assert_eq!(p[15][0], 255);
    }

    #[test]
    fn a_reserved_block_is_nothing() {
        assert_eq!(bc7(&[0; 16]), [[0; 4]; 16]);
    }

    #[test]
    fn four_colours_or_three_and_none() {
        let red_then_blue = bc1(&[0x00, 0xF8, 0x1F, 0x00, 0b11_10_01_00, 0, 0, 0]);
        assert_eq!(red_then_blue[..4], [[255, 0, 0, 255], [0, 0, 255, 255], [170, 0, 85, 255], [85, 0, 170, 255]]);
        let blue_then_red = bc1(&[0x1F, 0x00, 0x00, 0xF8, 0b11_10_01_00, 0, 0, 0]);
        assert_eq!(blue_then_red[2], [128, 0, 128, 255]);
        assert_eq!(blue_then_red[3], [0; 4]);
    }
}
