//! A picture of the user's in place of one of the title's own textures: made
//! into what the title reads out of its store, as it lies in memory.

use std::path::Path;

use larp_formats::texture::Layout;

use super::picture::Art;
use super::store::{Place, Store};

/// What the title gets in place of `packed` bytes at `at` in the store's file.
pub struct StandIn {
    pub at: u64,
    pub packed: u64,
    pub texture: Vec<u8>,
}

impl StandIn {
    /// `art` in place of the texture called `key` in the store at `store`:
    /// it fills the texture, its shape kept, and what does not fit is cut.
    /// Only for a texture of BC7 blocks with one size that has a zlib chunk to
    /// itself. Call on a thread that may wait.
    pub fn new(store: &Path, key: u64, art: &Art) -> std::io::Result<StandIn> {
        let Place { desc, at, packed } = Store::open(store)?.place(key)?;
        let blocks = blocks(&art.sized(desc.width, desc.height), desc.width as usize);
        let layout = Layout::new(&desc).expect("the store looked");
        let row = desc.width.div_ceil(4) as usize * 16;
        let mut texture = vec![0; layout.size as usize];
        layout
            .tile(&mut texture, 0, 0, &blocks, row, blocks.len())
            .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
        Ok(StandIn {
            at,
            packed,
            texture,
        })
    }
}

/// BC7 blocks, row by row, of a picture `width` wide; both sides are of whole blocks.
fn blocks(pixels: &[[u8; 4]], width: usize) -> Vec<u8> {
    let down = pixels.len() / width / 4;
    let mut out = Vec::with_capacity(pixels.len());
    for n in 0..down * (width / 4) {
        let (x, y) = (n % (width / 4) * 4, n / (width / 4) * 4);
        out.extend(block(&std::array::from_fn(|i| {
            pixels[(y + i / 4) * width + x + i % 4]
        })));
    }
    out
}

/// How much of the second end each index takes, of 64.
const WEIGHTS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// Sixteen pixels as a block of BC7's mode 6: two ends of 7 bits a channel
/// with a low bit each for all four, and 16 steps between them.
fn block(pixels: &[[u8; 4]; 16]) -> [u8; 16] {
    let p = pixels.map(|p| p.map(f32::from));
    let mean: [f32; 4] = std::array::from_fn(|c| p.iter().map(|p| p[c]).sum::<f32>() / 16.0);
    let dot = |a: &[f32; 4], b: &[f32; 4]| (0..4).map(|c| a[c] * b[c]).sum::<f32>();
    let away = p.map(|p| std::array::from_fn::<f32, 4, _>(|c| p[c] - mean[c]));
    // The way the colours spread the most: from the pixel furthest out.
    let mut axis = away
        .into_iter()
        .max_by(|a, b| dot(a, a).total_cmp(&dot(b, b)))
        .expect("sixteen");
    for _ in 0..8 {
        let mut next = [0.0; 4];
        for a in &away {
            let far = dot(a, &axis);
            (0..4).for_each(|c| next[c] += a[c] * far);
        }
        let long = dot(&next, &next).sqrt();
        if long < 1e-3 {
            break;
        }
        axis = next.map(|v| v / long);
    }
    let long = dot(&axis, &axis).max(1e-6);
    let far = away.map(|a| dot(&a, &axis) / long);
    let ends = [
        far.iter().copied().fold(0.0, f32::min),
        far.iter().copied().fold(0.0, f32::max),
    ];
    let mut ends = ends.map(|t| std::array::from_fn::<f32, 4, _>(|c| mean[c] + axis[c] * t));
    let mut best = fitted(pixels, &ends);
    for _ in 0..2 {
        // The ends that suit these indices best, by least squares.
        let (mut aa, mut ab, mut bb, mut pa, mut pb) = (0.0, 0.0, 0.0, [0.0; 4], [0.0; 4]);
        for (pixel, &index) in p.iter().zip(&best.indices) {
            let b = WEIGHTS[index as usize] as f32 / 64.0;
            let a = 1.0 - b;
            (aa, ab, bb) = (aa + a * a, ab + a * b, bb + b * b);
            for c in 0..4 {
                pa[c] += a * pixel[c];
                pb[c] += b * pixel[c];
            }
        }
        let whole: f32 = aa * bb - ab * ab;
        if whole.abs() < 1e-3 {
            break;
        }
        ends = [
            std::array::from_fn(|c| (pa[c] * bb - pb[c] * ab) / whole),
            std::array::from_fn(|c| (pb[c] * aa - pa[c] * ab) / whole),
        ];
        let next = fitted(pixels, &ends);
        if next.wrong >= best.wrong {
            break;
        }
        best = next;
    }
    best.packed()
}

struct Fit {
    wrong: i32,
    /// Seven bits a channel, and the low bit.
    ends: [([i32; 4], i32); 2],
    indices: [u8; 16],
}

/// The best of the four choices of low bits for these two ends.
fn fitted(pixels: &[[u8; 4]; 16], ends: &[[f32; 4]; 2]) -> Fit {
    let fit = |low: [i32; 2]| {
        let ends: [_; 2] = std::array::from_fn(|e| {
            (
                ends[e].map(|v| (((v - low[e] as f32) / 2.0).round() as i32).clamp(0, 127)),
                low[e],
            )
        });
        let whole = ends.map(|(v, low)| v.map(|v| v << 1 | low));
        let steps = WEIGHTS.map(|w| {
            std::array::from_fn::<i32, 4, _>(|c| {
                ((64 - w) * whole[0][c] + w * whole[1][c] + 32) >> 6
            })
        });
        let mut wrong = 0;
        let indices = pixels.map(|p| {
            let off = |s: &[i32; 4]| (0..4).map(|c| (s[c] - i32::from(p[c])).pow(2)).sum::<i32>();
            let (index, off) = steps
                .iter()
                .map(off)
                .enumerate()
                .min_by_key(|s| s.1)
                .expect("sixteen");
            wrong += off;
            index as u8
        });
        Fit {
            wrong,
            ends,
            indices,
        }
    };
    [[0, 0], [0, 1], [1, 0], [1, 1]]
        .map(fit)
        .into_iter()
        .min_by_key(|f| f.wrong)
        .expect("four")
}

impl Fit {
    fn packed(mut self) -> [u8; 16] {
        // The first index has no top bit: it is a low one, or the ends change places.
        if self.indices[0] >= 8 {
            self.ends.swap(0, 1);
            self.indices = self.indices.map(|i| 15 - i);
        }
        let (mut bits, mut at) = (1u128 << 6, 7);
        let mut put = |v: i32, n: u32| {
            bits |= (v as u128) << at;
            at += n;
        };
        for c in 0..4 {
            self.ends.iter().for_each(|e| put(e.0[c], 7));
        }
        self.ends.iter().for_each(|e| put(e.1, 1));
        for (n, &index) in self.indices.iter().enumerate() {
            put(index.into(), if n == 0 { 3 } else { 4 });
        }
        bits.to_le_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_formats::bcn;

    /// How far off a picture's pixels are, in the mean of their squares.
    fn off(pixels: &[[u8; 4]; 16]) -> f32 {
        let back = bcn::bc7(&block(pixels));
        let sum: i32 = pixels
            .iter()
            .zip(&back)
            .flat_map(|(a, b)| (0..4).map(move |c| (i32::from(a[c]) - i32::from(b[c])).pow(2)))
            .sum();
        sum as f32 / 64.0
    }

    #[test]
    fn blocks_come_back_as_they_were() {
        for one in [[0; 4], [255; 4], [200, 10, 30, 255], [13, 77, 201, 128]] {
            assert!(off(&[one; 16]) <= 1.0, "{one:?}");
        }
        // Along a line, whichever way round.
        for up in [false, true] {
            let ramp = std::array::from_fn(|i| {
                let v = (if up { i } else { 15 - i } * 16) as u8;
                [v, 255 - v, v / 2, 255]
            });
            assert!(off(&ramp) < 6.0, "{}", off(&ramp));
        }
        // Two colours only: exact but for the low bits.
        assert!(
            off(&std::array::from_fn(|i| if i % 3 == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })) < 2.0
        );
    }

    #[test]
    fn a_picture_is_cut_to_fit_and_made_smaller() {
        // Red left, blue right, twice as wide as high: the middle of it.
        let pixels: Vec<[u8; 3]> = (0..64 * 32)
            .map(|i| {
                if i % 64 < 32 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            })
            .collect();
        let sized = Art::of(pixels, 64).sized(8, 8);
        assert_eq!(sized.len(), 64);
        assert_eq!(
            (sized[0], sized[3], sized[4], sized[63]),
            (
                [255, 0, 0, 255],
                [255, 0, 0, 255],
                [0, 0, 255, 255],
                [0, 0, 255, 255]
            )
        );
        // Larger than it is: the same colour everywhere.
        assert!(
            Art::of(vec![[9; 3]; 4], 2)
                .sized(16, 8)
                .iter()
                .all(|p| *p == [9, 9, 9, 255])
        );
        assert_eq!(blocks(&sized, 8).len(), 4 * 16);
    }

    /// `LNX_TITLE_STORE=<a store>`, `LNX_STORE_KEYS=<hex>`, `LNX_STAND_IN=<a
    /// picture>`: what the title would get in place of that texture. With
    /// `LNX_PANEL_SHOTS=<folder>` a bitmap of it, read back as the title does.
    #[test]
    fn a_real_texture_has_a_stand_in() {
        let given = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from);
        let (Some(store), Some(picture)) = (given("LNX_TITLE_STORE"), given("LNX_STAND_IN")) else {
            return;
        };
        let key = u64::from_str_radix(&std::env::var("LNX_STORE_KEYS").unwrap(), 16).unwrap();
        let art = Art::read(&picture).unwrap();
        let began = std::time::Instant::now();
        let made = StandIn::new(&store, key, &art).unwrap();
        println!(
            "MEASURED {} bytes at {:#x}, {} packed, in {:?}",
            made.texture.len(),
            made.at,
            made.packed,
            began.elapsed()
        );
        let place = Store::open(&store).unwrap().place(key).unwrap();
        let layout = Layout::new(&place.desc).unwrap();
        let (width, height) = (place.desc.width, place.desc.height);
        let mut blocks = vec![0; (width * height) as usize];
        layout
            .detile(
                &made.texture,
                0,
                0,
                &mut blocks,
                width as usize * 4,
                (width * height) as usize,
            )
            .unwrap();
        let mut pixels = vec![[0; 3]; (width * height) as usize];
        for (n, block) in blocks.chunks_exact(16).enumerate() {
            for (i, [r, g, b, _]) in bcn::bc7(block.try_into().unwrap()).into_iter().enumerate() {
                let across = width as usize / 4;
                pixels[(n / across * 4 + i / 4) * width as usize + n % across * 4 + i % 4] =
                    [r, g, b];
            }
        }
        let wanted = art.sized(width, height);
        let wrong: f64 = pixels
            .iter()
            .zip(&wanted)
            .flat_map(|(a, b)| {
                (0..3).map(move |c| f64::from(i32::from(a[c]) - i32::from(b[c])).powi(2))
            })
            .sum();
        let wrong = wrong / f64::from(width * height * 3);
        println!("MEASURED {:.1} dB", 10.0 * (255.0 * 255.0 / wrong).log10());
        if let Some(folder) = given("LNX_PANEL_SHOTS") {
            super::super::write_bitmap(
                &super::super::Picture {
                    width,
                    height,
                    pixels,
                },
                &folder.join("stand-in.bmp"),
            );
        }
    }
}
