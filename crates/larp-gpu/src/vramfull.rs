// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM_FULL=1` (off): the card's memory over a whole run, in `vram.jsonl`
//! beside the log, for reading afterwards. Report only: nothing is changed.
//!
//! Every 2 s: what Windows gives and counts, every pool of [`crate::hostmem`]
//! on the card and in the PC's memory, the heaps' free space, what is in no
//! pool (the driver's, DLSS's and the runtime's), and what each pool's objects
//! grew and lost since the line before. Every 30 s: the largest objects alive,
//! with their age. Every 10 s: each of the layer's heaps on the card, what is
//! taken in it and by what, and why a streamed texture heap cannot be emptied
//! ([`empty`]). Turns `LNX_VRAM_WHO` on, so pipelines, upscaler and swap
//! chain growth are in the file too.
//!
//! Not here: when an object was last read. Shaders reach textures through
//! descriptor tables the layer does not follow.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::hostmem::{Place, Pool, POOLS};

const EVERY: Duration = Duration::from_secs(2);
/// Samples between two lists of the largest objects.
const OBJECTS_EACH: u64 = 15;
const LARGEST: usize = 60;
/// Samples between two lists of the heaps.
const HEAPS_EACH: u64 = 5;

struct Object {
    pool: Pool,
    place: Place,
    bytes: u64,
    born: Instant,
    shape: Option<crate::vramwho::Kind>,
}

#[derive(Default)]
struct State {
    live: HashMap<u64, Object>,
    /// Bytes made and gone by pool since the last sample.
    churn: [[u64; 2]; POOLS.len()],
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_VRAM_FULL").is_ok_and(|v| v.trim() == "1"))
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// An object was counted; the number [`gone`] is to be told (0: switch off).
pub(crate) fn made(pool: Pool, place: Place, bytes: u64, shape: Option<crate::vramwho::Kind>) -> u64 {
    if !on() {
        return 0;
    }
    start();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut s = state();
    let s = s.get_or_insert_default();
    s.churn[pool as usize][0] += bytes;
    s.live.insert(id, Object { pool, place, bytes, born: Instant::now(), shape });
    id
}

pub(crate) fn gone(id: u64) {
    if id == 0 {
        return;
    }
    if let Some(s) = state().as_mut() {
        if let Some(o) = s.live.remove(&id) {
            s.churn[o.pool as usize][1] += o.bytes;
        }
    }
}

fn place_name(place: Place) -> &'static str {
    match place {
        Place::Card => "card",
        Place::Pc => "pc",
    }
}

/// One sample's line, taking the churn counted so far. Bytes throughout.
fn sample(at_s: u64) -> String {
    let account = crate::hostmem::now();
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let [[budget, used, ..], [shared_budget, shared, ..]] = groups.unwrap_or_default();
    let mut objects = [0u64; POOLS.len()];
    let churn = state().as_mut().map_or_else(Default::default, |s| {
        for o in s.live.values() {
            objects[o.pool as usize] += 1;
        }
        std::mem::take(&mut s.churn)
    });
    let pools: Vec<String> = POOLS
        .iter()
        .map(|&p| {
            let i = p as usize;
            let [card, pc] = account.pools[i];
            let [new, lost] = churn[i];
            format!("\"{}\":{{\"card\":{card},\"pc\":{pc},\"objects\":{},\"made\":{new},\"gone\":{lost}}}", p.name(), objects[i])
        })
        .collect();
    format!(
        "{{\"type\":\"sample\",\"at_s\":{at_s},\"budget\":{budget},\"used\":{used},\"shared_budget\":{shared_budget},\
         \"shared\":{shared},\"ram_private\":{},\"no_pool\":{},\"free_card\":{},\"free_streamed\":{},\"free_pc\":{},\
         \"pools\":{{{}}}{},\"grew\":\"{}\"}}",
        crate::host::private_bytes(),
        used as i64 - account.total(Place::Card) as i64,
        account.free[0],
        account.streamed_free,
        account.free[1],
        pools.join(","),
        crate::lnxvram::near::json(),
        crate::vramwho::line().replace('\\', "/").replace('"', "'"),
    )
}

fn largest(at_s: u64) -> String {
    let s = state();
    let mut all: Vec<&Object> = s.as_ref().map_or_else(Vec::new, |s| s.live.values().collect());
    let count = all.len();
    all.sort_by_key(|o| std::cmp::Reverse(o.bytes));
    let rows: Vec<String> = all
        .iter()
        .take(LARGEST)
        .map(|o| {
            let shape = o.shape.map_or_else(String::new, |k| {
                format!("{}x{}x{} mips {} format {} flags {:x}", k.width, k.height, k.depth, k.mips, k.format, k.flags)
            });
            format!(
                "{{\"pool\":\"{}\",\"place\":\"{}\",\"bytes\":{},\"age_s\":{},\"shape\":\"{shape}\"}}",
                o.pool.name(),
                place_name(o.place),
                o.bytes,
                o.born.elapsed().as_secs()
            )
        })
        .collect();
    format!("{{\"type\":\"largest\",\"at_s\":{at_s},\"objects\":{count},\"list\":[{}]}}", rows.join(","))
}

/// The layer's heaps on the card, one list each, in KiB. `buffer_heaps`:
/// length, free, the longest free run, then taken by geometry, ray tracing and
/// all else. `texture_heaps`: pool, taken, of it movable now, in an open
/// change, shown by two handles, never movable, and shown by no handle.
fn empty(at_s: u64) -> String {
    let k = |b: u64| b >> 10;
    let buffers: Vec<String> = crate::heaps::card_heaps()
        .iter()
        .map(|h| {
            let [geometry, rays] = [Pool::Geometry, Pool::RayTracing].map(|p| h.taken[p as usize]);
            let other = h.taken.iter().sum::<u64>() - geometry - rays;
            format!("[{},{},{},{},{},{}]", k(h.len), k(h.free), k(h.longest), k(geometry), k(rays), k(other))
        })
        .collect();
    let held = crate::mips::held_by_heap();
    let textures: Vec<String> = crate::texheap::pool_fills()
        .unwrap_or_default()
        .iter()
        .map(|(id, taken, pool)| {
            let h = held.get(id).copied().unwrap_or_default();
            let none = taken.saturating_sub(h.movable + h.busy + h.shared + h.fixed);
            format!("[{pool},{},{},{},{},{},{}]", k(*taken), k(h.movable), k(h.busy), k(h.shared), k(h.fixed), k(none))
        })
        .collect();
    format!(
        "{{\"type\":\"empty\",\"at_s\":{at_s},\"texture_heap\":{},\"buffer_heaps\":[{}],\"texture_heaps\":[{}]}}",
        k(crate::texheap::block()),
        buffers.join(","),
        textures.join(",")
    )
}

fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let Some(path) = crate::stutters::log_file().map(|p| p.with_file_name("vram.jsonl")) else { return };
        let spawned = std::thread::Builder::new().name("lnx-vram-full".into()).spawn(move || {
            let mut file = match std::fs::File::create(&path) {
                Ok(file) => file,
                Err(e) => return tracing::warn!(error = %e, "LNX_VRAM_FULL: vram.jsonl was not made"),
            };
            tracing::info!(file = %path.display(), "LNX_VRAM_FULL: the card's memory is written every 2 s");
            let began = Instant::now();
            for n in 1u64.. {
                std::thread::sleep(EVERY);
                let at = began.elapsed().as_secs();
                let mut lines = sample(at) + "\n";
                if n % OBJECTS_EACH == 0 {
                    lines += &(largest(at) + "\n");
                }
                if n % HEAPS_EACH == 0 {
                    lines += &(empty(at) + "\n");
                }
                if file.write_all(lines.as_bytes()).is_err() {
                    return;
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "LNX_VRAM_FULL: its thread was not started");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switched_off_nothing_is_counted() {
        if !on() {
            assert_eq!(made(Pool::Textures, Place::Card, 1, None), 0);
            gone(0);
        }
    }
}
