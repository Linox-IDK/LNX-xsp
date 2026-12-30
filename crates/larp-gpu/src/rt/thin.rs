// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_RT_THIN=1` (or `LARP_RT_THIN=1`; off unless set): ray tracing memory
//! that is hardly used is given back.
//!
//! Prebuilt structures lie in buffers of 4 MB ([`Slab`]), and those in the
//! card's heaps of 64 MB. A slab goes back only when the last structure in it
//! is gone, a heap only when its last slab is. After a drive a few structures
//! here and there hold many nearly empty slabs, and those hold heaps: in one
//! run a heap of 64 MB stayed for 4 MB of ray tracing.
//!
//! Here, once every [`LOOK`], slabs are picked to be emptied ([`pick`]):
//! - all slabs of a heap that holds nothing else and little of that; or
//! - the thinnest slabs, while much of all slabs is empty.
//!
//! They take no new structure. After [`SETTLE`] frames, when every list that
//! built into them has long been submitted, their structures are copied into
//! the other slabs, a little a frame. A copy takes its source's place only
//! once the card has run it. The old range is held by the lists and top levels
//! that may read it, as with every other change of a structure ([`Lease`]);
//! with the last of them the slab goes back. What is not empty after
//! [`GIVE_UP`] takes structures again.
//!
//! The idea (close the thinnest pool, move its rest out) is WingVIn's; this is
//! written for our slabs and heaps.

use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use super::*;

const LOOK: Duration = Duration::from_secs(2);
const SAY: Duration = Duration::from_secs(30);
const GIVE_UP: Duration = Duration::from_secs(10);
/// No look for this long after slabs that did not empty.
const REST: Duration = Duration::from_secs(20);
/// Frames between a slab's closing and the first copy out of it: a list that
/// was being recorded with a build into it is on the queue by then.
const SETTLE: u64 = 8;
/// The most copied in one frame.
const STEP_BYTES: u64 = 4 << 20;
const STEP_COPIES: usize = 32;
/// The most slabs emptied at once when they are picked one by one.
const AT_ONCE: usize = 4;
/// The most moved out of one heap.
const HEAP_MOST: u64 = 16 << 20;
/// Less empty space than this in all slabs is left alone.
const EMPTY_LEAST: u64 = 8 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("LNX_RT_THIN").or_else(|_| std::env::var("LARP_RT_THIN"));
        let on = asked.is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("ray tracing: nearly empty structure memory is emptied and given back (LNX_RT_THIN=1); a line every 30 s and at exit");
            crate::stall::on_exit(|| line(true));
        }
        on
    })
}

/// What [`pick`] goes by.
#[derive(Clone, Copy, Debug)]
struct View {
    id: u64,
    len: u64,
    used: u64,
    /// Of `used`, what may be moved.
    movable: u64,
    /// The card heap it lies in.
    heap: Option<usize>,
}

/// A card heap: its number, what is taken in it, and the slabs that still fit.
#[derive(Clone, Copy, Debug)]
struct HeapView {
    number: usize,
    taken: u64,
    slabs_fit: u64,
}

/// The slabs to empty now. A whole heap first: one with nothing but slabs in
/// it, at most [`HEAP_MOST`] to move, and twice the room for that elsewhere
/// (empty space is not always in one piece). Else up to [`AT_ONCE`] slabs at
/// most five eighths full, the thinnest first, with the same room left. And
/// the heap, when it is a whole one.
fn pick(slabs: &[View], heaps: &[HeapView]) -> (Vec<u64>, Option<usize>) {
    let gaps = |s: &View| if s.len == SLAB { s.len - s.used } else { 0 };
    let moves = |s: &View| s.used > 0 && s.movable >= s.used;
    let mut whole: Vec<(u64, &HeapView)> = heaps
        .iter()
        .filter_map(|h| {
            let mine = || slabs.iter().filter(|s| s.heap == Some(h.number));
            let used: u64 = mine().map(|s| s.used).sum();
            let only = mine().map(|s| s.len).sum::<u64>() == h.taken;
            // (A structure over a slab's length may find no room in one piece.)
            if h.taken == 0 || !only || used > HEAP_MOST || !mine().all(|s| moves(s) && s.len <= SLAB) {
                return None;
            }
            let in_slabs: u64 = slabs.iter().filter(|s| s.heap != Some(h.number)).map(gaps).sum();
            let in_heaps: u64 = heaps.iter().filter(|o| o.number != h.number && o.taken > 0).map(|o| o.slabs_fit * SLAB).sum();
            (in_slabs + in_heaps >= 2 * used).then_some((used, h))
        })
        .collect();
    whole.sort_unstable_by_key(|(used, h)| (*used, h.number));
    if let Some((_, h)) = whole.first() {
        return (slabs.iter().filter(|s| s.heap == Some(h.number)).map(|s| s.id).collect(), Some(h.number));
    }
    let (empty, used) = slabs.iter().fold((0, 0), |(e, u), s| (e + gaps(s), u + s.used));
    if empty < EMPTY_LEAST.max(used / 8) {
        return (Vec::new(), None);
    }
    let mut thin: Vec<&View> = slabs.iter().filter(|s| s.len == SLAB && moves(s) && s.used <= SLAB / 8 * 5).collect();
    thin.sort_unstable_by_key(|s| (s.used, s.id));
    let (mut left, mut out, mut picked) = (empty, 0, Vec::new());
    for s in thin.into_iter().take(AT_ONCE) {
        left -= gaps(s);
        out += s.used;
        if left < 2 * out {
            break;
        }
        picked.push(s.id);
    }
    (picked, None)
}

/// A copy recorded and not yet known to have run.
struct Copy {
    at: u64,
    from: Arc<Lease>,
    new: Arc<Lease>,
    /// The card writes the copy's size here once the copy has run.
    ran: (Arc<PostBuild>, u32),
}

/// The slabs being emptied.
struct Work {
    /// Their number and length.
    slabs: Vec<(u64, u64)>,
    /// The heap that is emptied: a copy that would land there again gives nothing back.
    heap: Option<usize>,
    /// Such a copy was met: there is no room elsewhere.
    full: bool,
    since: Instant,
    frame: u64,
    /// Structures still to copy, by name.
    queue: Vec<u64>,
    flying: Vec<Copy>,
}

#[derive(Default)]
struct State {
    work: Option<Work>,
    looked: Option<Instant>,
    rest_until: Option<Instant>,
    said: Option<Instant>,
    frame: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Since the start: bytes of slabs given back, slabs, structures moved, their
/// bytes, slabs that did not empty in time, copies whose structure was built
/// again or freed meanwhile, copies with no room.
static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const GIVEN: usize = 0;
const SLABS_GIVEN: usize = 1;
const MOVED: usize = 2;
const MOVED_BYTES: usize = 3;
const IN_VAIN: usize = 4;
const CHANGED: usize = 5;
const NO_ROOM: usize = 6;

fn count(what: usize, n: u64) {
    COUNTS[what].fetch_add(n, Relaxed);
}

/// What `LNX_RT_THIN` has done, for a line or a menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ThinSummary {
    /// Emptied memory given back since the start, in bytes.
    pub given_back_bytes: u64,
    /// Structures moved for it, and the bytes copied.
    pub moved: u64,
    pub moved_bytes: u64,
    /// Now: what the prebuilt structures' buffers take, and what is used in them.
    pub held_bytes: u64,
    pub used_bytes: u64,
}

/// [`ThinSummary`] now; none with the switch off. Cheap: a few counters and a
/// walk over some hundred slabs.
pub(crate) fn summary() -> Option<ThinSummary> {
    if !on() {
        return None;
    }
    let (held_bytes, used_bytes) = slabs().by_id.values().fold((0, 0), |(l, u), b| (l + b.len, u + b.used));
    let c = |i: usize| COUNTS[i].load(Relaxed);
    Some(ThinSummary { given_back_bytes: c(GIVEN), moved: c(MOVED), moved_bytes: c(MOVED_BYTES), held_bytes, used_bytes })
}

/// For `LNX_VRAM_FULL`'s sample, with the comma before it; empty when off.
pub(crate) fn json() -> String {
    summary().map_or_else(String::new, |s| {
        format!(
            ",\"rt_thin\":{{\"given_back\":{},\"moved\":{},\"moved_bytes\":{},\"held\":{},\"used\":{}}}",
            s.given_back_bytes, s.moved, s.moved_bytes, s.held_bytes, s.used_bytes
        )
    })
}

fn line(exit: bool) {
    let Some(s) = summary() else { return };
    let c = |i: usize| COUNTS[i].load(Relaxed);
    tracing::info!(
        "ray tracing thinning (LNX_RT_THIN=1){}: structure buffers {} MB, used {} MB; since the start: given back {} MB in {} \
         buffers, {} structures moved ({} MB copied), buffers not emptied in time {}, structures changed on the way {}, copies \
         with no room {}",
        if exit { " at exit" } else { "" },
        s.held_bytes >> 20,
        s.used_bytes >> 20,
        s.given_back_bytes >> 20,
        c(SLABS_GIVEN),
        s.moved,
        s.moved_bytes >> 20,
        c(IN_VAIN),
        c(CHANGED),
        c(NO_ROOM)
    );
}

/// Whether a structure may be copied elsewhere: a prebuilt bottom level that
/// is never updated and whose range no other name maps.
fn may_move(s: &Structure) -> Option<&Arc<Lease>> {
    s.lease.as_ref().filter(|l| !s.top && !s.updatable && !l.cached.load(Relaxed))
}

/// Once a frame, from the title's structure calls on `list`: publishes what
/// the card has copied, records the next copies, looks for slabs to empty.
pub(super) fn run(list: usize) {
    if !on() {
        return;
    }
    // (Another thread's call is at it: this frame has had its turn.)
    let Ok(mut state) = STATE.try_lock() else { return };
    let state = state.get_or_insert_with(State::default);
    let frame = crate::frame::current();
    if std::mem::replace(&mut state.frame, frame) == frame {
        return;
    }
    if state.said.get_or_insert_with(Instant::now).elapsed() >= SAY {
        state.said = Some(Instant::now());
        line(false);
    }
    match state.work.as_mut() {
        Some(work) => {
            work.publish();
            if work.ended() {
                state.work = None;
            } else if work.full || work.since.elapsed() >= GIVE_UP {
                work.reopen();
                state.work = None;
                state.rest_until = Some(Instant::now() + REST);
            } else if frame >= work.frame + SETTLE {
                work.step(list);
            }
        }
        None => {
            if state.rest_until.is_some_and(|t| Instant::now() < t) || state.looked.is_some_and(|t| t.elapsed() < LOOK) {
                return;
            }
            state.looked = Some(Instant::now());
            state.work = begin(frame);
        }
    }
}

/// Picks slabs and closes them.
fn begin(frame: u64) -> Option<Work> {
    let mut movable: HashMap<u64, u64> = HashMap::new();
    for l in map().as_ref()?.values().filter_map(may_move) {
        *movable.entry(l.slab).or_default() += l.len;
    }
    let views: Vec<View> = slabs()
        .by_id
        .iter()
        .map(|(&id, b)| View { id, len: b.len, used: b.used, movable: movable.get(&id).copied().unwrap_or(0), heap: b.heap })
        .collect();
    let heaps: Vec<HeapView> = crate::heaps::card_heaps()
        .iter()
        .map(|h| HeapView { number: h.number, taken: h.len - h.free, slabs_fit: h.longest / SLAB })
        .collect();
    let (ids, heap) = pick(&views, &heaps);
    if ids.is_empty() {
        return None;
    }
    let closed: Vec<(u64, u64)> = {
        let mut s = slabs();
        ids.iter()
            .filter_map(|&id| {
                let b = s.by_id.get_mut(&id)?;
                b.closed = true;
                Some((id, b.len))
            })
            .collect()
    };
    // From here on a build at one of their names takes a new range, not the old one again.
    let mut queue = Vec::new();
    for (&at, s) in map().as_ref()? {
        if let Some(l) = may_move(s).filter(|l| ids.contains(&l.slab)) {
            l.moving.store(true, Ordering::Release);
            queue.push(at);
        }
    }
    Some(Work { slabs: closed, heap, full: false, since: Instant::now(), frame, queue, flying: Vec::new() })
}

impl Work {
    fn holds(&self, slab: u64) -> bool {
        self.slabs.iter().any(|s| s.0 == slab)
    }

    /// Counts the slabs that are gone; true once all are.
    fn ended(&mut self) -> bool {
        let s = slabs();
        self.slabs.retain(|&(id, len)| {
            let there = s.by_id.contains_key(&id);
            if !there {
                count(GIVEN, len);
                count(SLABS_GIVEN, 1);
            }
            there
        });
        self.slabs.is_empty()
    }

    /// The slabs that did not empty take structures again.
    fn reopen(&mut self) {
        count(IN_VAIN, self.slabs.len() as u64);
        {
            let mut s = slabs();
            for (id, _) in &self.slabs {
                if let Some(b) = s.by_id.get_mut(id) {
                    b.closed = false;
                }
            }
        }
        if let Some(m) = map().as_ref() {
            for l in m.values().filter_map(|s| s.lease.as_ref()).filter(|l| self.holds(l.slab)) {
                l.moving.store(false, Ordering::Release);
            }
        }
    }

    /// Maps the copies the card has run in place of their sources.
    fn publish(&mut self) {
        let ran: Vec<Copy> = self.flying.extract_if(.., |c| Structure::qword(&c.ran) != 0).collect();
        if ran.is_empty() {
            return;
        }
        // (What a structure leaves behind is let go with the map unlocked.)
        let mut left = Vec::new();
        let mut map = map();
        let Some(m) = map.as_mut() else { return };
        for c in ran {
            // Built again, compacted or freed since the copy was recorded: left alone.
            let same = m.get(&c.at).is_some_and(|s| may_move(s).is_some_and(|l| Arc::ptr_eq(l, &c.from)));
            let Some(old) = same.then(|| gone(m, c.at)).flatten() else {
                count(CHANGED, 1);
                left.push((None, c));
                continue;
            };
            count(MOVED, 1);
            count(MOVED_BYTES, c.from.len);
            let new = Structure {
                resource: c.new.resource.clone(),
                gpu: c.new.gpu,
                size: old.size,
                lease: Some(c.new.clone()),
                span: None,
                top: false,
                updatable: false,
                holds: old.holds.clone(),
                range: old.range.clone(),
                ranges: old.ranges.clone(),
                compactable: old.compactable,
                compacted: old.compacted.clone(),
                updated: None,
            };
            put(m, c.at, new);
            left.push((Some(old), c));
        }
        drop(map);
        drop(left);
    }

    /// Records the next copies on `list`.
    fn step(&mut self, list: usize) {
        if self.queue.is_empty() {
            return;
        }
        let pending = compact::pending();
        let mut next: Vec<(u64, Arc<Lease>)> = Vec::new();
        {
            let map = map();
            let Some(m) = map.as_ref() else { return };
            let mut bytes = 0;
            let mut later = Vec::new();
            while next.len() < STEP_COPIES
                && bytes < STEP_BYTES
                && let Some(at) = self.queue.pop()
            {
                let Some(l) = m.get(&at).and_then(may_move).filter(|l| self.holds(l.slab)) else { continue };
                // About to be compacted, which moves it anyway, and to fewer bytes; or its build
                // has not run yet.
                let built = m.get(&at).and_then(|s| s.compacted.as_ref()).is_none_or(|c| Structure::qword(c) != 0);
                if !built || pending.contains(&at) {
                    later.push(at);
                    if later.len() >= STEP_COPIES {
                        break;
                    }
                    continue;
                }
                bytes += l.len;
                next.push((at, l.clone()));
            }
            // (The first of the queue: taken last.)
            self.queue.splice(0..0, later);
        }
        if next.is_empty() {
            return;
        }
        // Buffers are taken with the map unlocked: a new slab may be a kernel call.
        let Some(ran) = post_build(next.len() as u64) else { return };
        let taken: Vec<_> = next
            .into_iter()
            .filter_map(|(at, from)| {
                let new = Lease::take(from.len).map(Arc::new);
                if new.is_none() {
                    count(NO_ROOM, 1);
                }
                Some((at, from, new?))
            })
            .collect();
        let back = |new: &Lease| slabs().by_id.get(&new.slab).and_then(|b| b.heap).is_some_and(|h| self.heap == Some(h));
        if taken.iter().any(|t| back(&t.2)) {
            count(NO_ROOM, 1);
            self.full = true;
            return;
        }
        // The copy reads structures the compute queue may have built.
        buildq::reader(list);
        let flying = &mut self.flying;
        let recorded = crate::list::with_recording(list as crate::object::This, |l, _| {
            let Ok(l4) = l.list.cast::<ID3D12GraphicsCommandList4>() else { return };
            // SAFETY: a live buffer.
            let ran_gpu = unsafe { ran.resource.GetGPUVirtualAddress() };
            // SAFETY: an open list, which holds both ranges and the size buffer until it has run.
            unsafe { l4.ResourceBarrier(&[uav_barrier()]) };
            for (i, (at, from, new)) in taken.into_iter().enumerate() {
                record_clone(&l4, &from, &new, ran_gpu + 8 * i as u64);
                l.hold(Box::new((from.clone(), new.clone(), ran.clone())));
                flying.push(Copy { at, from, new, ran: (ran.clone(), i as u32) });
            }
        });
        if recorded.is_none() {
            count(NO_ROOM, 1);
        }
    }
}

/// `from` copied as it is into `new`, whose size the card then writes at
/// `ran`: a mark that the copy has run, which needs no build flag.
fn record_clone(l4: &ID3D12GraphicsCommandList4, from: &Lease, new: &Lease, ran: u64) {
    let info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
        DestBuffer: ran,
        InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_CURRENT_SIZE,
    };
    // SAFETY: an open list; two live ranges of one length, held by it.
    unsafe {
        l4.CopyRaytracingAccelerationStructure(new.gpu, from.gpu, D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE);
        l4.ResourceBarrier(&[uav_barrier()]);
        l4.EmitRaytracingAccelerationStructurePostbuildInfo(&info, &[new.gpu]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn slab(id: u64, used: u64, heap: usize) -> View {
        View { id, len: SLAB, used, movable: used, heap: Some(heap) }
    }

    fn heap(number: usize, taken_mb: u64, slabs_fit: u64) -> HeapView {
        HeapView { number, taken: taken_mb * MB, slabs_fit }
    }

    #[test]
    fn a_heap_held_by_a_few_structures_is_emptied_whole() {
        let slabs = [slab(1, 4 * MB, 0), slab(2, 3 * MB, 1), slab(3, MB, 1)];
        assert_eq!(pick(&slabs, &[heap(0, 60, 2), heap(1, 8, 14)]), (vec![2, 3], Some(1)));
        assert!(pick(&slabs, &[heap(0, 60, 1), heap(1, 8, 14)]).0.is_empty(), "no room for twice the 4 MB");
        // Something else lies in it too: its slabs would not give the heap back.
        assert!(pick(&slabs, &[heap(0, 60, 2), heap(1, 9, 13)]).0.is_empty());
    }

    #[test]
    fn a_heap_is_left_where_only_an_empty_one_has_room() {
        let slabs = [slab(1, MB, 1)];
        assert!(pick(&slabs, &[heap(0, 0, 16), heap(1, 4, 15)]).0.is_empty());
    }

    #[test]
    fn what_may_not_move_keeps_its_slab_and_heap() {
        let mut slabs = [slab(1, 3 * MB, 0), slab(2, MB, 1)];
        slabs[1].movable = 0;
        assert!(pick(&slabs, &[heap(0, 60, 3), heap(1, 4, 15)]).0.is_empty());
    }

    #[test]
    fn the_thinnest_slabs_go_while_the_others_have_twice_the_room() {
        let shared = [heap(0, 60, 0)];
        let slabs = [slab(1, 3 * MB, 0), slab(2, MB / 2, 0), slab(3, 2 * MB, 0), slab(4, MB, 0), slab(5, 3 * MB, 0)];
        // 10.5 MB empty: 7 left after slab 2, 4 after slab 4 (1.5 MB to move), 2 after slab 3.
        assert_eq!(pick(&slabs, &shared), (vec![2, 4], None));
        // Full ones are left.
        let full = [slab(1, 3 * MB, 0), slab(2, 4 * MB, 0), slab(3, 4 * MB, 0)];
        assert!(pick(&full, &shared).0.is_empty());
    }

    /// On this PC's own card where it has ray tracing: a structure built with
    /// no flag at all is copied, and the card marks the copy as run.
    #[test]
    fn a_copied_structure_is_marked_as_run_on_gpu() {
        let Some(host) = crate::host::host() else {
            eprintln!("skipped: no host GPU here");
            return;
        };
        let mut tier = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
        // SAFETY: a sized structure the call fills in.
        let asked = unsafe {
            host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&raw mut tier).cast(), size_of_val(&tier) as u32)
        };
        if asked.is_err() || tier.RaytracingTier == D3D12_RAYTRACING_TIER_NOT_SUPPORTED {
            eprintln!("skipped: no ray tracing here");
            return;
        }
        let device: ID3D12Device5 = host.device.cast().unwrap();
        let make = |size: u64, heap: D3D12_HEAP_TYPE, flags, state| {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: flags,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).unwrap() };
            made.unwrap()
        };
        // SAFETY: a live buffer.
        let gpu = |r: &ID3D12Resource| unsafe { r.GetGPUVirtualAddress() };
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let vertices = make(36, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: a mapped buffer of 9 floats.
        unsafe {
            let mut at = std::ptr::null_mut();
            vertices.Map(0, None, Some(&mut at)).unwrap();
            at.cast::<[f32; 9]>().write([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
            vertices.Unmap(0, None);
        }
        let geometry = D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    VertexCount: 3,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: gpu(&vertices), StrideInBytes: 12 },
                    ..Default::default()
                },
            },
        };
        let inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_NONE,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &geometry },
        };
        let mut sizes = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        // SAFETY: whole inputs.
        unsafe { device.GetRaytracingAccelerationStructurePrebuildInfo(&inputs, &mut sizes) };
        let len = sizes.ResultDataMaxSizeInBytes.next_multiple_of(256);
        let space = make(2 * len, D3D12_HEAP_TYPE_DEFAULT, uav, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
        let scratch =
            make(sizes.ScratchDataSizeInBytes.max(256), D3D12_HEAP_TYPE_DEFAULT, uav, D3D12_RESOURCE_STATE_COMMON);
        let ran = post_build(1).unwrap();
        assert_eq!(Structure::qword(&(ran.clone(), 0)), 0);
        // (Not leases of a slab: their drop finds no slab of that number.)
        let lease = |at: u64| {
            std::mem::ManuallyDrop::new(Lease {
                slab: u64::MAX,
                at,
                len,
                resource: space.clone(),
                gpu: gpu(&space) + at,
                cached: AtomicBool::new(false),
                moving: AtomicBool::new(false),
            })
        };
        let (from, new) = (lease(0), lease(len));
        // SAFETY: a queue, a list and a fence of the test's own; all it names lives until the wait ends.
        unsafe {
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                .unwrap();
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList4 =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            let build = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: from.gpu,
                Inputs: inputs,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: gpu(&scratch),
            };
            list.BuildRaytracingAccelerationStructure(&build, None);
            list.ResourceBarrier(&[uav_barrier()]);
            record_clone(&list, &from, &new, gpu(&ran.resource));
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            device.GetDeviceRemovedReason().unwrap();
        }
        let size = Structure::qword(&(ran, 0));
        assert!(size > 0 && size <= len, "{size} of {len}");
    }
}
