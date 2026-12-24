//! `LNX_SHADER_PACK` (on unless `0`): the shaders' bytes kept compressed in
//! RAM once the pipelines of the start are made.
//!
//! What is held for the run: each shader container the title gave, and the
//! host code (DXIL) of its translations. Both are read while pipelines are
//! made and hardly ever after (a pipeline's first draw, a new variant), yet
//! were kept plain. Here a thread of its own, below every other in priority,
//! goes over them once the start's pipelines are made and no other waits:
//! what was not read for [`COLD_S`] seconds is compressed (zlib-rs, a zlib
//! stream), unpacked again and compared, and only then are the plain bytes
//! let go (`crate::memman`'s [`Slot::pack`]). No free-RAM line starts it and
//! nothing goes to disk; `LARP_MEM` leaves packed ones alone.
//!
//! Measured on one cache: 1,500 translations shrink to 0.67 of their size,
//! the title's own containers (dense console code) only to 0.92, so most of
//! those stay plain.
//!
//! A read unpacks them (libdeflate), checks them against their BLAKE3 and
//! keeps them plain until they are cold again; the compressed copy stays, so
//! letting them go a second time costs nothing. Reads that had to unpack are
//! counted with their time, in the RAM report (`crate::ramreport`).

use std::cell::RefCell;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::memman::Kind;

/// Seconds unread before the plain bytes go.
const COLD_S: u32 = 30;
/// Between two passes.
const EVERY: Duration = Duration::from_secs(10);
/// Bytes compressed between two pauses, and the pause.
const STRETCH: usize = 256 << 10;
const PAUSE: Duration = Duration::from_millis(3);
/// zlib's level: 4 of 9.
const LEVEL: i32 = 4;

/// The switch, read once.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch_on("LARP_SHADER_PACK"))
}

/// Bytes in the slots by kind: plain, and compressed.
static PLAIN: [AtomicI64; 2] = [const { AtomicI64::new(0) }; 2];
static PACKED: [AtomicI64; 2] = [const { AtomicI64::new(0) }; 2];

pub(crate) fn plain(kind: Kind, bytes: i64) {
    PLAIN[kind as usize].fetch_add(bytes, Relaxed);
}

pub(crate) fn packed(kind: Kind, bytes: i64) {
    PACKED[kind as usize].fetch_add(bytes, Relaxed);
}

/// Bytes held of `kind`: plain, compressed.
pub(crate) fn held(kind: Kind) -> [u64; 2] {
    [&PLAIN, &PACKED].map(|n| n[kind as usize].load(Relaxed).max(0) as u64)
}

/// Unpacked for a reader: how many, their bytes, their microseconds in all
/// and the longest, those on a frame thread; and (MUST BE ZERO) those that
/// did not give the bytes back, and copies that failed their check before
/// anything was let go.
static READS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const N: usize = 0;
const BYTES: usize = 1;
const US: usize = 2;
const LONGEST: usize = 3;
const ON_FRAME: usize = 4;
const FAILED: usize = 5;
const BAD_COPY: usize = 6;

/// The line's part for the RAM report.
pub(crate) fn text() -> String {
    if !on() {
        return "off".to_owned();
    }
    let n = |i: usize| READS[i].load(Relaxed);
    format!(
        "read again {} times ({} MB), {:.1} ms in all, longest {:.2} ms, {} on a frame thread; must be zero: not given \
         back {}, bad copies {}",
        n(N),
        n(BYTES) >> 20,
        n(US) as f64 / 1e3,
        n(LONGEST) as f64 / 1e3,
        n(ON_FRAME),
        n(FAILED),
        n(BAD_COPY),
    )
}

/// `packed`'s bytes, `len` of them with the BLAKE3 `key`.
pub(crate) fn unpack(_kind: Kind, packed: &[u8], len: usize, key: &[u8; 32]) -> Option<Arc<[u8]>> {
    let t0 = Instant::now();
    let out = inflate(packed, len).filter(|v| blake3::hash(v).as_bytes() == key);
    let Some(out) = out else {
        READS[FAILED].fetch_add(1, Relaxed);
        tracing::error!(len, "shader pack (LNX_SHADER_PACK): a shader's bytes did not come back, its reader got none");
        return None;
    };
    let out = Arc::from(out);
    let us = t0.elapsed().as_micros() as u64;
    READS[N].fetch_add(1, Relaxed);
    READS[BYTES].fetch_add(len as u64, Relaxed);
    READS[US].fetch_add(us, Relaxed);
    READS[LONGEST].fetch_max(us, Relaxed);
    if crate::hoststall::frame_thread() {
        READS[ON_FRAME].fetch_add(1, Relaxed);
    }
    Some(out)
}

/// The zlib stream `packed` unpacked, if it holds exactly `len` bytes.
fn inflate(packed: &[u8], len: usize) -> Option<Vec<u8>> {
    thread_local! {
        static UNPACKER: RefCell<Option<larp_deflate::Decompressor>> =
            RefCell::new(larp_deflate::Decompressor::new());
    }
    let mut out = vec![0u8; len];
    UNPACKER.with_borrow_mut(|d| d.as_mut()?.zlib(packed, &mut out).ok()).filter(|&n| n == len).map(|_| out)
}

/// The worker's compressor and its room.
#[derive(Default)]
pub(crate) struct Packer {
    room: Vec<u8>,
}

impl Packer {
    /// `bytes` compressed, checked by unpacking them; `None` when that saves
    /// less than an eighth, or the copy does not give them back.
    pub(crate) fn pack(&mut self, bytes: &[u8]) -> Option<Box<[u8]>> {
        self.room.resize(zlib_rs::compress_bound(bytes.len()).max(self.room.len()), 0);
        let (out, rc) = zlib_rs::compress_slice(&mut self.room, bytes, zlib_rs::DeflateConfig::new(LEVEL));
        if rc != zlib_rs::ReturnCode::Ok || out.len() > bytes.len() / 8 * 7 {
            return None;
        }
        if inflate(out, bytes.len()).is_none_or(|back| back != bytes) {
            READS[BAD_COPY].fetch_add(1, Relaxed);
            return None;
        }
        Some(Box::from(&*out))
    }
}

/// Starts the worker once, if the switch is on (`crate::ramacct::second`,
/// which runs once).
pub(crate) fn start() {
    if on() {
        let _ = std::thread::Builder::new().name("lnx-shader-pack".into()).spawn(run);
    }
}

fn run() {
    crate::ramacct::lowest();
    let mut packer = Packer::default();
    let mut shaders = Vec::new();
    let mut said = false;
    loop {
        std::thread::sleep(EVERY);
        // The table is copied, under its lock, only when it has grown.
        if !busy()
            && crate::pipeline::kept()[0] != shaders.len() as u64
            && let Some(all) = crate::pipeline::mem_shaders()
        {
            shaders = all;
        }
        let t0 = Instant::now();
        let (mut stretch, mut read) = (0, 0u64);
        'pass: for s in &shaders {
            for (_, slot) in s.mem_parts().into_iter().flatten() {
                if crate::memman::now_s().saturating_sub(slot.last_s()) < COLD_S {
                    continue;
                }
                stretch += slot.pack(&mut packer).unwrap_or(0);
                if stretch >= STRETCH {
                    read += stretch as u64;
                    stretch = 0;
                    std::thread::sleep(PAUSE);
                    if busy() {
                        break 'pass;
                    }
                }
            }
        }
        read += stretch as u64;
        if read >= 64 << 20 {
            crate::heaptidy::ask();
        }
        if read >= 64 << 20 || read > 0 && !said {
            said = true;
            let [[c, cp], [d, dp]] = [held(Kind::Container), held(Kind::Dxil)].map(|h| h.map(|b| b >> 20));
            tracing::info!(
                "shader pack (LNX_SHADER_PACK): {} MB gone through in {:.1} s in the background; now held, MB: title's \
                 shaders {c} plain and {cp} compressed, translated {d} plain and {dp} compressed",
                read >> 20,
                t0.elapsed().as_secs_f64(),
            );
        }
    }
}

/// Pipelines are being made (or the title is held for them): their shaders
/// are wanted plain, and the processor too.
fn busy() -> bool {
    crate::pipeline::making() > 0 || crate::pipeline::holding_input()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memman::{Slot, Spillable};

    fn code(seed: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|i| ((i / 7).wrapping_mul(seed) >> 3) as u8 & 0x1f).collect()
    }

    fn made(bytes: &[u8]) -> Spillable {
        Spillable::new(Kind::Dxil, bytes.to_vec())
    }

    fn slot(s: &Spillable) -> &Slot {
        s.slot().expect("a slot: the switch is on by default")
    }

    #[test]
    fn packed_bytes_come_back_the_same_and_are_let_go_again() {
        let bytes = code(31, 100_000);
        let s = made(&bytes);
        let mut packer = Packer::default();
        assert_eq!(slot(&s).pack(&mut packer), Some(bytes.len()));
        assert!(!slot(&s).resident());
        assert_eq!(s.len(), bytes.len());
        assert_eq!(&*s.get(Kind::Dxil), &bytes[..]);
        assert!(slot(&s).resident(), "plain until cold again");
        assert_eq!(slot(&s).pack(&mut packer), Some(0), "the copy is still there: nothing to compress");
        assert!(!slot(&s).resident());
        assert_eq!(&*s.get(Kind::Dxil), &bytes[..]);
    }

    #[test]
    fn bytes_a_reader_holds_stay_with_it() {
        let bytes = code(77, 50_000);
        let s = made(&bytes);
        let mut packer = Packer::default();
        let reader = s.get(Kind::Dxil);
        slot(&s).pack(&mut packer);
        assert!(slot(&s).resident());
        assert_eq!(&*reader, &bytes[..]);
        drop(reader);
        slot(&s).pack(&mut packer);
        assert!(!slot(&s).resident());
    }

    #[test]
    fn what_does_not_shrink_stays_plain() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let noise: Vec<u8> = (0..40_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 32) as u8
            })
            .collect();
        let s = made(&noise);
        let mut packer = Packer::default();
        assert_eq!(slot(&s).pack(&mut packer), Some(noise.len()), "tried, for the worker's pauses");
        assert_eq!(slot(&s).pack(&mut packer), None, "not tried again");
        assert!(slot(&s).resident());
        assert_eq!(&*s.get(Kind::Dxil), &noise[..]);
    }

    #[test]
    fn a_damaged_copy_gives_nothing_rather_than_wrong_bytes() {
        let bytes = code(5, 30_000);
        let key = *blake3::hash(&bytes).as_bytes();
        let mut copy = Packer::default().pack(&bytes).unwrap();
        assert_eq!(unpack(Kind::Dxil, &copy, bytes.len(), &key).as_deref(), Some(&bytes[..]));
        assert!(unpack(Kind::Dxil, &copy, bytes.len() - 1, &key).is_none());
        let middle = copy.len() / 2;
        copy[middle] ^= 0x10;
        assert!(unpack(Kind::Dxil, &copy, bytes.len(), &key).is_none());
    }

    #[test]
    fn readers_and_the_packer_at_once() {
        let bytes: Vec<Vec<u8>> = (0..32).map(|i| code(i * 2 + 3, 20_000 + i as usize * 100)).collect();
        let slots: Vec<Spillable> = bytes.iter().map(|b| made(b)).collect();
        std::thread::scope(|t| {
            for r in 0..4usize {
                let (bytes, slots) = (&bytes, &slots);
                t.spawn(move || {
                    for i in 0..2_000usize {
                        let k = (i * 7 + r * 5) % slots.len();
                        assert!(*slots[k].get(Kind::Dxil) == bytes[k][..]);
                    }
                });
            }
            let mut packer = Packer::default();
            for _ in 0..50 {
                for s in &slots {
                    slot(s).pack(&mut packer);
                }
            }
        });
    }

    /// `LNX_PACK_FILE=<created-shaders.bin>`: what real shaders shrink to,
    /// and the time each way (read only).
    #[test]
    #[ignore = "needs a shader file of a cache"]
    fn real_shaders() {
        let file = std::fs::read(std::env::var_os("LNX_PACK_FILE").expect("LNX_PACK_FILE")).unwrap();
        let (mut at, mut n, mut from, mut to) = (8usize, 0u32, 0usize, 0usize);
        let (mut packing, mut unpacking, mut longest) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        let mut packer = Packer::default();
        while let Some(len) = file.get(at..at + 4).map(|l| u32::from_le_bytes(l.try_into().unwrap()) as usize) {
            let Some(bytes) = file.get(at + 4..at + 4 + len) else { break };
            at += 4 + len;
            let key = *blake3::hash(bytes).as_bytes();
            let t = Instant::now();
            let copy = packer.pack(bytes);
            packing += t.elapsed();
            n += 1;
            from += len;
            to += copy.as_ref().map_or(len, |c| c.len());
            if let Some(copy) = copy {
                let t = Instant::now();
                assert_eq!(unpack(Kind::Container, &copy, len, &key).as_deref(), Some(bytes));
                unpacking += t.elapsed();
                longest = longest.max(t.elapsed());
            }
        }
        println!(
            "{n} shaders, {} MB to {} MB; packing {packing:?}, unpacking {unpacking:?}, longest {longest:?}",
            from >> 20,
            to >> 20
        );
    }
}
