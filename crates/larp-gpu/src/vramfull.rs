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
//! Each pool of a sample has its bytes on the card that were not used for over
//! 5, 30 and 120 s (`idle_*`), and those it cannot say that of (`unknown`: they
//! may be idle or in use). `unseen_*` is the part of the unknown that was seen
//! in use before, but not for that long: a guess, not a fact. [`ledger`] has
//! what a use is. By pool:
//!
//! - streamed textures: idle are those the layer keeps though nothing of the
//!   title's names them any more. One the title still names is in use when a
//!   list bound it, else unknown: shaders also pick textures by a number;
//! - texture objects: seen when bound, drawn into, copied or in a barrier, else
//!   unknown for the same reason;
//! - title memory copies: every ask of a list is seen. Unknown are those the
//!   pass over the heap's buffer views names (any may be picked);
//! - fed graphics heap, alias pool: each heap as a whole, by its last use
//!   anywhere. Nothing says which part of it is idle;
//! - geometry pieces: by chunk (`crate::sparse`), seen when bound as vertices,
//!   indices or a view, else unknown;
//! - ray tracing: unknown. The structures a trace meets are found on the card;
//! - all else: unknown, nothing follows it.
//!
//! What is in no pool, and the free space of the layer's heaps, is in none of
//! these figures.

pub(crate) mod ledger;

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use crate::hostmem::{Place, Pool, POOLS};
use ledger::{Judged, Mark, Reach};

const EVERY: Duration = Duration::from_secs(2);
/// Samples between two lists of the largest objects.
const OBJECTS_EACH: u64 = 15;
const LARGEST: usize = 60;
/// Samples between two lists of the heaps.
const HEAPS_EACH: u64 = 5;

#[derive(Default)]
struct State {
    live: HashMap<u64, Arc<Mark>>,
    /// The number in `live` by the address of the host object.
    by_object: HashMap<usize, u64>,
    /// Bytes made and gone by pool since the last sample.
    churn: [[u64; 2]; POOLS.len()],
}

impl State {
    fn made(&mut self, id: u64, mark: Mark) {
        self.churn[mark.pool as usize][0] += mark.bytes;
        if mark.object != 0 {
            self.by_object.insert(mark.object, id);
        }
        self.live.insert(id, Arc::new(mark));
    }

    fn gone(&mut self, id: u64) {
        let Some(m) = self.live.remove(&id) else { return };
        self.churn[m.pool as usize][1] += m.bytes;
        // (A new object may have the address by now.)
        if self.by_object.get(&m.object) == Some(&id) {
            self.by_object.remove(&m.object);
        }
    }

    fn mark(&self, object: usize) -> Option<&Arc<Mark>> {
        self.live.get(self.by_object.get(&object)?)
    }
}

/// The memory of the layer's pools on the card by when it was last used, as
/// [`idle_summary`] gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct IdleSummary {
    /// All the pools hold: used, idle and unknown.
    pub total_bytes: u64,
    /// Certainly not used for over 30 s, and over 120 s.
    pub idle_30s_bytes: u64,
    pub idle_120s_bytes: u64,
    /// Not known to be used or idle.
    pub unknown_bytes: u64,
    /// Of the unknown: seen in use before, but not for over 30 s.
    pub unseen_30s_bytes: u64,
}

impl IdleSummary {
    fn json(&self) -> String {
        format!(
            "{{\"total\":{},\"idle_30s\":{},\"idle_120s\":{},\"unknown\":{},\"unseen_30s\":{}}}",
            self.total_bytes, self.idle_30s_bytes, self.idle_120s_bytes, self.unknown_bytes, self.unseen_30s_bytes
        )
    }
}

static SUMMARY: Mutex<Option<IdleSummary>> = Mutex::new(None);

/// How much of the card's memory sits idle, as of the last sample (every 2 s).
/// Cheap: it copies what the sample left. None with `LNX_VRAM_FULL` off, and
/// until the first sample.
pub(crate) fn idle_summary() -> Option<IdleSummary> {
    if !on() {
        return None;
    }
    *SUMMARY.lock().unwrap_or_else(|e| e.into_inner())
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
/// `object`: the address of the host object, 0 for memory that has none.
pub(crate) fn made(pool: Pool, place: Place, bytes: u64, shape: Option<crate::vramwho::Kind>, object: usize) -> u64 {
    if !on() {
        return 0;
    }
    enter(Mark::new(pool, place, bytes, shape, object))
}

/// Chunk `index` of a reserved buffer has memory on the card, as [`made`].
pub(crate) fn chunk_made(pool: Pool, bytes: u64, chunks: Option<(&Arc<ledger::Chunks>, u32)>) -> u64 {
    if !on() {
        return 0;
    }
    let mark = Mark::new(pool, Place::Card, bytes, None, 0);
    enter(match chunks {
        Some((chunks, index)) => mark.by_chunk(chunks.clone(), index),
        None => mark,
    })
}

fn enter(mark: Mark) -> u64 {
    start();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    state().get_or_insert_default().made(id, mark);
    id
}

/// The mark of the host object at `object`, for who uses it to note each use
/// ([`Mark::used`]); none with the switch off or for an object not counted.
pub(crate) fn follow(object: usize, reach: Reach) -> Option<Arc<Mark>> {
    if !on() {
        return None;
    }
    let mark = state().as_ref()?.mark(object)?.clone();
    mark.reach(reach);
    Some(mark)
}

/// [`follow`] for a resource: one placed in the alias pool's heap has that heap's mark.
pub(crate) fn follow_resource(resource: &ID3D12Resource, reach: Reach) -> Option<Arc<Mark>> {
    if !on() {
        return None;
    }
    follow(resource.as_raw() as usize, reach).or_else(|| follow(crate::poolheap::heap_of(resource)?, reach))
}

/// A texture view was made of `texture`, for lists to name until this is dropped.
pub(crate) fn viewed(texture: &ID3D12Resource) -> Option<ledger::Viewed> {
    follow_resource(texture, Reach::Picked).map(ledger::Viewed::new)
}

pub(crate) fn gone(id: u64) {
    if id == 0 {
        return;
    }
    if let Some(s) = state().as_mut() {
        s.gone(id);
    }
}

fn place_name(place: Place) -> &'static str {
    match place {
        Place::Card => "card",
        Place::Pc => "pc",
    }
}

/// One look at every object.
struct Look {
    /// By pool: what is on the card, how many objects there are anywhere, and
    /// the churn since the last look.
    idle: [ledger::Bytes; POOLS.len()],
    objects: [u64; POOLS.len()],
    churn: [[u64; 2]; POOLS.len()],
    /// The largest objects, if asked for, largest first.
    largest: Vec<(Arc<Mark>, Judged)>,
}

/// `kept`: the textures no handle names, by address, each since when.
fn look(s: &mut State, kept: &HashMap<usize, u64>, now: u64, largest: usize) -> Look {
    let mut look = Look {
        idle: Default::default(),
        objects: [0; POOLS.len()],
        churn: std::mem::take(&mut s.churn),
        largest: Vec::new(),
    };
    let judge = |m: &Mark| m.judge(kept.get(&m.object).copied().unwrap_or(0), now);
    for m in s.live.values() {
        let pool = m.pool as usize;
        look.objects[pool] += 1;
        if m.place == Place::Card {
            look.idle[pool].add(m.bytes, judge(m));
        }
    }
    if largest > 0 {
        let mut all: Vec<&Arc<Mark>> = s.live.values().collect();
        if all.len() > largest {
            all.select_nth_unstable_by_key(largest, |m| std::cmp::Reverse(m.bytes));
            all.truncate(largest);
        }
        all.sort_by_key(|m| std::cmp::Reverse(m.bytes));
        look.largest = all.into_iter().map(|m| (m.clone(), judge(m))).collect();
    }
    look
}

fn summary(look: &Look, account: &crate::hostmem::Account) -> IdleSummary {
    let mut all = IdleSummary::default();
    for (idle, held) in look.idle.iter().zip(&account.pools) {
        let card = held[Place::Card as usize];
        all.total_bytes += card;
        all.idle_30s_bytes += idle.idle[1];
        all.idle_120s_bytes += idle.idle[2];
        all.unknown_bytes += idle.unknown(card);
        all.unseen_30s_bytes += idle.unseen[1];
    }
    all
}

/// One sample's line. Bytes throughout.
fn sample(at_s: u64, look: &Look, account: &crate::hostmem::Account) -> String {
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let [[budget, used, ..], [shared_budget, shared, ..]] = groups.unwrap_or_default();
    let pools: Vec<String> = POOLS
        .iter()
        .map(|&p| {
            let i = p as usize;
            let [card, pc] = account.pools[i];
            let [new, lost] = look.churn[i];
            format!(
                "\"{}\":{{\"card\":{card},\"pc\":{pc},\"objects\":{},\"made\":{new},\"gone\":{lost},{}}}",
                p.name(),
                look.objects[i],
                look.idle[i].json(card)
            )
        })
        .collect();
    format!(
        "{{\"type\":\"sample\",\"at_s\":{at_s},\"budget\":{budget},\"used\":{used},\"shared_budget\":{shared_budget},\
         \"shared\":{shared},\"ram_private\":{},\"no_pool\":{},\"free_card\":{},\"free_streamed\":{},\"free_pc\":{},\
         \"idle\":{},\"pools\":{{{}}}{}{}{},\"grew\":\"{}\"}}",
        crate::host::private_bytes(),
        used as i64 - account.total(Place::Card) as i64,
        account.free[0],
        account.streamed_free,
        account.free[1],
        idle_summary().map_or_else(|| "null".into(), |s| s.json()),
        pools.join(","),
        crate::lnxvram::near::json(),
        crate::lnxvram::early::json(),
        crate::rt::thin::json(),
        crate::vramwho::line().replace('\\', "/").replace('"', "'"),
    )
}

/// `idle_s`: certain, null where it is not known; `unseen_s`: since a use was last seen.
fn largest(at_s: u64, look: &Look, now: u64) -> String {
    let rows: Vec<String> = look
        .largest
        .iter()
        .map(|(m, judged)| {
            let shape = m.shape.map_or_else(String::new, |k| {
                format!("{}x{}x{} mips {} format {} flags {:x}", k.width, k.height, k.depth, k.mips, k.format, k.flags)
            });
            format!(
                "{{\"pool\":\"{}\",\"place\":\"{}\",\"bytes\":{},\"age_s\":{},{},\"shape\":\"{shape}\"}}",
                m.pool.name(),
                place_name(m.place),
                m.bytes,
                now.saturating_sub(m.born) / 10,
                judged.json()
            )
        })
        .collect();
    let count: u64 = look.objects.iter().sum();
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
                let kept = crate::mips::kept_since();
                let objects = n % OBJECTS_EACH == 0;
                let now = ledger::stamp();
                let look = look(state().get_or_insert_default(), &kept, now, if objects { LARGEST } else { 0 });
                let account = crate::hostmem::now();
                *SUMMARY.lock().unwrap_or_else(|e| e.into_inner()) = Some(summary(&look, &account));
                let mut lines = sample(at, &look, &account) + "\n";
                if objects {
                    lines += &(largest(at, &look, now) + "\n");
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

    const MB: u64 = 1 << 20;

    #[test]
    fn switched_off_nothing_is_counted() {
        if !on() {
            assert_eq!(made(Pool::Textures, Place::Card, 1, None, 8), 0);
            assert_eq!(chunk_made(Pool::Geometry, 1, None), 0);
            assert!(follow(8, Reach::All).is_none());
            assert_eq!(idle_summary(), None);
            gone(0);
        }
    }

    #[test]
    fn an_address_given_out_again_names_the_new_object() {
        let mut s = State::default();
        let mark = |bytes| Mark::new(Pool::Copies, Place::Card, bytes, None, 64);
        s.made(1, mark(1));
        s.made(2, mark(2));
        s.gone(1);
        assert_eq!(s.mark(64).map(|m| m.bytes), Some(2));
        s.gone(2);
        assert!(s.mark(64).is_none() && s.by_object.is_empty() && s.live.is_empty());
        assert_eq!(s.churn[Pool::Copies as usize], [3, 3]);
    }

    /// The marks are found by address: the host must give the same one everywhere.
    #[test]
    #[ignore = "wants LNX_VRAM_FULL=1; makes a WARP device"]
    fn objects_of_a_device_are_found_and_leave_when_destroyed() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
        assert!(on());
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 64,
            Height: 64,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let card = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let heap_desc = D3D12_HEAP_DESC {
            SizeInBytes: MB,
            Properties: card,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
            ..Default::default()
        };
        let (mut device, mut texture, mut heap, mut placed) =
            (None::<ID3D12Device>, None::<ID3D12Resource>, None::<ID3D12Heap>, None::<ID3D12Resource>);
        // SAFETY: plain creation of objects of the test's own.
        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            let state = D3D12_RESOURCE_STATE_COMMON;
            device.CreateCommittedResource(&card, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut texture).unwrap();
            device.CreateHeap(&heap_desc, &mut heap).unwrap();
            device.CreatePlacedResource(heap.as_ref().unwrap(), 0, &desc, state, None, &mut placed).unwrap();
            device
        };
        let (texture, heap, placed) = (texture.unwrap(), heap.unwrap(), placed.unwrap());
        assert!(follow_resource(&texture, Reach::Picked).is_none(), "not counted yet");
        crate::hostmem::streamed_followed(&texture, &desc, Place::Card, 65536);
        crate::hostmem::heap(Pool::AliasPool, &heap);
        assert!(crate::poolheap::hold(&placed, &heap));

        let mark = follow_resource(&texture, Reach::Picked).expect("the texture's");
        assert_eq!((mark.pool as usize, mark.bytes), (Pool::Streamed as usize, 65536));
        let view = viewed(&texture).expect("a view of it");
        assert_eq!(mark.judge(0, ledger::stamp() + 9000), Judged::Idle(0));
        let pool = follow_resource(&placed, Reach::Picked).expect("its heap's");
        assert_eq!((pool.pool as usize, pool.bytes), (Pool::AliasPool as usize, MB));

        let address = texture.as_raw() as usize;
        drop((view, texture));
        assert!(follow(address, Reach::Picked).is_none(), "gone with the texture");
        let address = heap.as_raw() as usize;
        drop(heap);
        assert!(follow(address, Reach::Picked).is_some(), "the placed one holds it");
        drop(placed);
        assert!(follow(address, Reach::Picked).is_none(), "gone with the last placed in it");
        drop(device);
    }

    #[test]
    fn a_look_sums_the_card_by_pool_and_leaves_the_rest_unknown() {
        let mut s = State::default();
        let mut id = 0;
        let mut add = |pool, place, bytes, object, reach| {
            id += 1;
            let mark = Mark::new(pool, place, bytes, None, object);
            mark.reach(reach);
            s.made(id, mark);
        };
        add(Pool::Copies, Place::Card, 8 * MB, 1, Reach::All);
        add(Pool::Copies, Place::Pc, 16 * MB, 2, Reach::All);
        add(Pool::Streamed, Place::Card, 4 * MB, 3, Reach::Picked);
        add(Pool::Streamed, Place::Card, 2 * MB, 4, Reach::Picked);
        add(Pool::RayTracing, Place::Card, 32 * MB, 5, Reach::Nothing);
        let made = ledger::stamp();
        let now = made + 400;
        let look = look(&mut s, &HashMap::from([(3, made + 50)]), now, 3);
        assert_eq!(s.churn, <[[u64; 2]; POOLS.len()]>::default(), "taken");

        let mut account = crate::hostmem::Account { pools: Default::default(), free: [0; 2], streamed_free: 0 };
        account.pools[Pool::Copies as usize] = [8 * MB, 16 * MB];
        account.pools[Pool::Streamed as usize] = [7 * MB, 0];
        account.pools[Pool::RayTracing as usize] = [32 * MB, 0];
        assert_eq!(
            summary(&look, &account),
            IdleSummary {
                total_bytes: 47 * MB,
                idle_30s_bytes: 12 * MB,
                idle_120s_bytes: 0,
                // The one still named, 1 MB the ledger never heard of, and ray tracing.
                unknown_bytes: 35 * MB,
                unseen_30s_bytes: 0,
            }
        );
        let bytes: Vec<u64> = look.largest.iter().map(|(m, _)| m.bytes / MB).collect();
        assert_eq!(bytes, [32, 16, 8]);
        let text = largest(7, &look, now);
        assert!(text.contains("\"objects\":5") && text.contains("\"pool\":\"ray tracing\"") && text.contains("\"idle_s\":null"), "{text}");
    }
}
