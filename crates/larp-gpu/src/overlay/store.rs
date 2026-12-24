//! Pictures out of a title's own texture store (`RDS5`, its index `ETPF`),
//! read from the user's copy of the title when one is to be shown.
//!
//! A store is a run of compressed chunks that together make one long range
//! of bytes, and a list of textures, each by the hash of its name, lying in
//! that range as the GPU reads them. What is known of the format, and the
//! place of each field, comes from bcpack-rs (Ahmet Dedeler, MIT or
//! Apache-2.0) and ttpf-viewer (paryzius); unpacking is the layer's own.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::OnceLock;

use larp_formats::bcn;
use larp_formats::bcpack::{self, Tables};
use larp_formats::texture::{Desc, Dimension, Layout, Swizzle};

use super::picture::{Image, next_number};

pub(super) struct Store {
    file: File,
    /// Where each chunk begins in the file and in the range, how it is packed, and the bytes after it.
    chunks: Vec<Chunk>,
    /// By key, sorted.
    textures: Vec<(u64, [u32; 3])>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Chunk {
    file: u64,
    range: u64,
    packing: u32,
    padding: u64,
}

/// Where a texture lies in the store's file, all by itself.
pub(super) struct Place {
    pub(super) desc: Desc,
    pub(super) at: u64,
    pub(super) packed: u64,
}

/// More than any store has, and larger than any chunk or picture to be shown.
const MOST: usize = 1 << 22;
const LARGEST: u64 = 64 << 20;
const WIDEST: u32 = 2048;

fn wrong(what: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, what)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

impl Store {
    pub(super) fn open(path: &Path) -> Result<Store> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let read = |at: u64, len: usize| {
            if at + len as u64 > size {
                return Err(wrong("the texture store is too short"));
            }
            read_at(&file, at, len)
        };
        let head = read(0, 0x18)?;
        let count = word(&head, 4) as usize;
        if !head.starts_with(b"RDS5") || !(2..MOST).contains(&count) {
            return Err(wrong("not a texture store"));
        }
        let chunks = read(0x18, count * 8)?.chunks_exact(8).map(chunk).collect();
        let index = u64::from(word(&head, 16)) << 8;
        let head = read(index, 16)?;
        let count = word(&head, 8) as usize;
        if !head.starts_with(b"ETPF") || count > MOST {
            return Err(wrong("the texture store has no index"));
        }
        let list = read(index + 16, count * 24)?;
        let (about, keys) = list.split_at(count * 16);
        let mut textures: Vec<_> = keys
            .chunks_exact(8)
            .zip(about.chunks_exact(16))
            .map(|(key, d)| (u64::from_le_bytes(key.try_into().expect("eight bytes")), [word(d, 0), word(d, 4), word(d, 8)]))
            .collect();
        textures.sort_unstable();
        Ok(Store { file, chunks, textures })
    }

    /// The texture called `key`, its largest size.
    pub(super) fn picture(&self, key: u64) -> Result<Image> {
        let at = self.textures.binary_search_by_key(&key, |t| t.0).map_err(|_| Error::new(ErrorKind::NotFound, "no such texture"))?;
        let (desc, begins) = described(self.textures[at].1).ok_or_else(|| wrong("a texture of a kind that is not shown"))?;
        let layout = Layout::new(&desc).map_err(|_| wrong("a texture with no layout"))?;
        if layout.size > LARGEST {
            return Err(wrong("a texture too large"));
        }
        let tiled = self.range(begins, layout.size, desc.element_bytes)?;
        let (across, down) = (desc.width.div_ceil(4) as usize, desc.height.div_ceil(4) as usize);
        let bytes = desc.element_bytes as usize;
        let mut blocks = vec![0; across * down * bytes];
        layout.detile(&tiled, 0, 0, &mut blocks, across * bytes, blocks_len(across, down, bytes)).map_err(|_| wrong("a texture with no layout"))?;
        let (width, height) = (desc.width as usize, desc.height as usize);
        let (mut pixels, mut cover) = (vec![[0; 3]; width * height], vec![0; width * height]);
        for (n, block) in blocks.chunks_exact(bytes).enumerate() {
            let block = match bytes {
                8 => bcn::bc1(block.try_into().expect("a block")),
                _ => bcn::bc7(block.try_into().expect("a block")),
            };
            for (i, [r, g, b, a]) in block.into_iter().enumerate() {
                let (x, y) = (n % across * 4 + i % 4, n / across * 4 + i / 4);
                if x < width && y < height {
                    (pixels[y * width + x], cover[y * width + x]) = ([r, g, b], a);
                }
            }
        }
        Ok(Image { width: desc.width, height: desc.height, pixels, // BC1's one clear colour is their black.
            cover: (bytes == 16).then_some(cover), credit: None, number: next_number() })
    }

    /// Where the texture called `key` is, if it is one size of BC7 blocks in
    /// a zlib chunk with nothing else in it.
    pub(super) fn place(&self, key: u64) -> Result<Place> {
        let other = || wrong("not a texture that can have a stand-in");
        let at = self.textures.binary_search_by_key(&key, |t| t.0).map_err(|_| Error::new(ErrorKind::NotFound, "no such texture"))?;
        let (desc, begins) = described(self.textures[at].1).ok_or_else(other)?;
        let size = Layout::new(&desc).map_err(|_| other())?.size;
        let whole = desc.element_bytes == 16 && desc.mips == 1 && desc.width % 4 == 0 && desc.height % 4 == 0;
        let chunk = self.chunks.binary_search_by_key(&begins, |c| c.range).map_err(|_| other())?;
        let Some(&[c, next]) = self.chunks.get(chunk..chunk + 2) else {
            return Err(other());
        };
        let packed = next.file.checked_sub(c.file + c.padding).ok_or_else(other)?;
        if !whole || c.packing != 0x20 || next.range - c.range != size {
            return Err(other());
        }
        Ok(Place { desc, at: c.file, packed })
    }

    /// `len` bytes of the unpacked range from `from`.
    fn range(&self, from: u64, len: u64, element: u32) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len as usize);
        let mut at = self.chunks.partition_point(|c| c.range <= from).checked_sub(1).ok_or_else(|| wrong("a texture outside the store"))?;
        while (out.len() as u64) < len {
            let Some(&[c, next]) = self.chunks.get(at..at + 2) else {
                return Err(wrong("a texture outside the store"));
            };
            let bytes = self.unpack(c, next, element)?;
            let skip = (from + out.len() as u64 - c.range) as usize;
            let want = (len as usize - out.len()).min(bytes.len().saturating_sub(skip));
            if want > 0 {
                out.extend_from_slice(&bytes[skip..skip + want]);
            }
            at += 1;
        }
        Ok(out)
    }

    fn unpack(&self, c: Chunk, next: Chunk, element: u32) -> Result<Vec<u8>> {
        let bad = || wrong("a chunk that does not unpack");
        let packed = next.file.checked_sub(c.file + c.padding).filter(|&n| n <= LARGEST).ok_or_else(bad)?;
        let len = next.range.checked_sub(c.range).filter(|&n| n <= LARGEST).ok_or_else(bad)? as usize;
        let packed = read_at(&self.file, c.file, packed as usize)?;
        let mut out = vec![0; len];
        match c.packing {
            0 if packed.len() >= len => out.copy_from_slice(&packed[..len]),
            0x20 => {
                let n = larp_deflate::Decompressor::new().ok_or_else(bad)?.zlib(&packed, &mut out).map_err(|_| bad())?;
                if n != len {
                    return Err(bad());
                }
            }
            kind @ (0x04 | 0x1C) => {
                let kind = (kind / 4) as u8;
                // The blocks are of the texture's kind, or the two do not belong together.
                if (kind == 1) != (element == 8) {
                    return Err(bad());
                }
                // The console's reading of the dictionary, whatever `LARP_BCPACK_FIX` says: the other
                // leaves specks in these pictures.
                static TABLES: OnceLock<Option<Tables>> = OnceLock::new();
                let tables = TABLES.get_or_init(|| Tables::parse_with(bcpack::IDENTITY[2], true).ok()).as_ref().ok_or_else(bad)?;
                bcpack::decode(kind, &packed, &mut out, tables).map_err(|_| bad())?;
            }
            _ => return Err(bad()),
        }
        Ok(out)
    }
}

fn blocks_len(across: usize, down: usize, bytes: usize) -> usize {
    across * down * bytes
}

fn read_at(file: &File, mut at: u64, len: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; len];
    let mut rest = &mut out[..];
    while !rest.is_empty() {
        match file.seek_read(rest, at)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => {
                at += n as u64;
                rest = &mut rest[n..];
            }
        }
    }
    Ok(out)
}

fn chunk(entry: &[u8]) -> Chunk {
    let (a, b) = (word(entry, 0), word(entry, 4));
    Chunk {
        file: u64::from(a & 0x03FF_FFFF) << 8,
        range: (u64::from(a >> 30) | u64::from(b & 0xF_FFFF) << 2) << 12,
        packing: a >> 24 & 0x3C,
        padding: u64::from(b >> 20),
    }
}

/// A texture's layout and where it begins, if it is one of the kinds shown:
/// one flat picture of BC1 or BC7 blocks.
fn described([size, kind, at]: [u32; 3]) -> Option<(Desc, u64)> {
    let element_bytes = match (kind & 0x3FF) >> 3 {
        70..=72 => 8,
        97..=99 => 16,
        _ => return None,
    };
    let one_flat = kind >> 21 & 3 == 1 && kind >> 10 & 0x7FF == 0;
    let swizzle = match kind >> 24 & 0xF {
        0 => Swizzle::SW_64KB_D,
        1 => Swizzle::SW_4KB_S,
        _ => return None,
    };
    let (width, height) = ((size & 0x3FFF) + 1, (size >> 14 & 0x3FFF) + 1);
    let mips = ((size >> 28) + (kind & 7)).max(1);
    (one_flat && width <= WIDEST && height <= WIDEST).then_some((
        Desc { dimension: Dimension::Tex2d, width, height, depth: 1, mips, element_bytes, block: 4, samples: 1, swizzle },
        u64::from(at & 0x1F_FFFF) << 12,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_is_read_field_by_field() {
        assert_eq!(
            chunk(&[0x02, 0x00, 0x00, 0xE0, 0x01, 0x00, 0x30, 0x00]),
            Chunk { file: 0x200, range: 7 << 12, packing: 0x20, padding: 3 }
        );
        let flat = 1 << 21;
        let (d, at) = described([511 | 255 << 14 | 1 << 28, 98 << 3 | flat, 5]).unwrap();
        assert_eq!((d.width, d.height, d.mips, d.element_bytes, at), (512, 256, 1, 16, 5 << 12));
        assert!(described([0, 28 << 3 | flat, 0]).is_none(), "not of blocks");
        assert!(described([0, 98 << 3 | flat | 2 << 10, 0]).is_none(), "more than one");
    }

    #[test]
    fn a_file_that_is_no_store_is_refused() {
        let path = std::env::temp_dir().join(format!("lnx-no-store-{}", std::process::id()));
        for bytes in [&b"short"[..], &[0; 64], b"RDS5\xFF\xFF\xFF\x00aaaaaaaa\xFF\xFF\xFF\xFFbbbbbbbbbbbbbbbbbbbbbbbbb"] {
            std::fs::write(&path, bytes).unwrap();
            assert!(Store::open(&path).is_err());
        }
        std::fs::remove_file(path).unwrap();
    }

    /// The two block layouts, as known from the stores' readers: which of a
    /// block's place bits go across and which down, the lowest first.
    #[test]
    fn the_layouts_are_the_stores() {
        for (tile, bytes, order) in [(0, 16, "xyxyyxyxyxyx"), (1, 16, "yyxxyxyx"), (0, 8, "xyxxyyxyxyxyx"), (1, 8, "xyyxxyxyx")] {
            let dxgi = if bytes == 8 { 71 } else { 98 };
            let (d, _) = described([2047 | 2047 << 14, dxgi << 3 | 1 << 21 | tile << 24, 0]).unwrap();
            let layout = Layout::new(&d).unwrap();
            for place in 0..1u32 << order.len() {
                let (mut x, mut y, mut across, mut down) = (0, 0, 0, 0);
                for (bit, way) in order.chars().enumerate() {
                    let bit = place >> bit & 1;
                    if way == 'x' {
                        x |= bit << across;
                        across += 1;
                    } else {
                        y |= bit << down;
                        down += 1;
                    }
                }
                assert_eq!(layout.offset(0, x, y, 0), Ok(u64::from(place * bytes)), "{tile} {bytes}: ({x}, {y})");
            }
        }
    }

    /// `LNX_TITLE_STORE=<a title's texture store>`: every flat picture of a
    /// size to be shown is read; `LNX_STORE_KEYS=<hex>,<hex>` with
    /// `LNX_PANEL_SHOTS=<folder>`: those as bitmaps.
    #[test]
    fn a_real_store_is_read() {
        let Some(path) = std::env::var_os("LNX_TITLE_STORE") else {
            return;
        };
        let began = std::time::Instant::now();
        let store = Store::open(Path::new(&path)).unwrap();
        println!("MEASURED {} textures listed in {:?}", store.textures.len(), began.elapsed());
        let keys = std::env::var("LNX_STORE_KEYS").unwrap_or_default();
        for key in keys.split(',').filter_map(|k| u64::from_str_radix(k, 16).ok()) {
            let began = std::time::Instant::now();
            let image = store.picture(key).unwrap();
            println!("MEASURED {key:016x} {} x {} in {:?}", image.width, image.height, began.elapsed());
            if let Some(folder) = std::env::var_os("LNX_PANEL_SHOTS") {
                let (width, height, pixels) = (image.width, image.height, image.pixels);
                super::super::write_bitmap(&super::super::Picture { width, height, pixels }, &Path::new(&folder).join(format!("{key:016x}.bmp")));
            }
        }
    }
}
