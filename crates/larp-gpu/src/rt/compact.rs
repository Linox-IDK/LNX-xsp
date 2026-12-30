//! `LNX_RT_COMPACT=1`: the layer compacts the static bottom levels it builds
//! at a rehydrate, which the title never asks to compact. Off unless set.
//! Method from LBM (`LARP_RT_OWN_COMPACTION`).
//!
//! A marked structure is built with `ALLOW_COMPACTION`. Once the card has
//! written its compacted size, a later rehydrate's list copies it into a
//! slab range of that size and maps the copy at the same address. The old
//! range stays alive while this list, or a top level built over it, holds it.

use std::collections::BTreeSet;

use super::*;

/// Addresses of marked structures not yet compacted.
static WAITING: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
static DONE: AtomicU64 = AtomicU64::new(0);
static SAVED: AtomicU64 = AtomicU64::new(0);

/// The most copies one list records.
const PER_LIST: usize = 32;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_RT_COMPACT").is_ok_and(|v| v.trim() == "1"))
}

fn waiting() -> std::sync::MutexGuard<'static, BTreeSet<u64>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A copy is worth its card time when it gives back a tenth or more.
fn worth(size: u64, compacted: u64) -> bool {
    compacted != 0 && size.saturating_sub(compacted) >= size.div_ceil(10).max(256)
}

/// Marks a rehydrate's job for compaction: bottom levels never updated.
pub(super) fn mark(job: &mut Job, dest: u64) {
    let update = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE.0 as u32;
    if on() && !job.top && job.flags & update == 0 {
        job.flags |= ALLOW_COMPACTION;
        waiting().insert(dest);
    }
}

/// A copy recorded and not yet known to have run.
struct Copy {
    at: u64,
    /// The source's card address and size slot: a build since changes them.
    from: u64,
    slot: (Arc<PostBuild>, u32),
    new: Arc<Lease>,
    size: u64,
    /// The card writes the copy's size here once the copy has run.
    ran: (Arc<PostBuild>, u32),
}

static FLYING: Mutex<Vec<Copy>> = Mutex::new(Vec::new());

/// Maps the copies the card has run in place of their sources. Not sooner: a
/// list of another thread may be submitted before the one holding the copy.
fn publish() {
    let ran: Vec<Copy> = {
        let mut flying = FLYING.lock().unwrap_or_else(|e| e.into_inner());
        flying.extract_if(.., |c| Structure::qword(&c.ran) != 0).collect()
    };
    if ran.is_empty() {
        return;
    }
    let mut map = map();
    let Some(m) = map.as_mut() else { return };
    for c in ran {
        // Built again or freed since the copy was recorded: left alone.
        let same = |s: &&Structure| {
            s.gpu == c.from && s.compacted.as_ref().is_some_and(|(p, i)| Arc::ptr_eq(p, &c.slot.0) && *i == c.slot.1)
        };
        let Some(s) = m.get(&c.at).filter(same) else { continue };
        let n = Structure::qword(&c.ran);
        let new = Structure {
            resource: c.new.resource.clone(),
            gpu: c.new.gpu,
            size: n,
            lease: Some(c.new.clone()),
            span: None,
            top: false,
            updatable: false,
            holds: s.holds.clone(),
            range: s.range.clone(),
            ranges: s.ranges.clone(),
            compactable: false,
            compacted: None,
            updated: None,
        };
        put(m, c.at, new);
        let saved = SAVED.fetch_add(c.size - n.min(c.size), Ordering::Relaxed) + c.size - n.min(c.size);
        let done = DONE.fetch_add(1, Ordering::Relaxed) + 1;
        if done % 512 == 1 {
            tracing::info!(done, saved_mb = saved >> 20, "ray tracing: structures compacted (LNX_RT_COMPACT)");
        }
    }
}

/// The structures still to be compacted, or whose copy is on its way ([`thin`]
/// leaves them alone until then). Not to be called with the map locked:
/// [`run`] locks it after [`WAITING`].
pub(super) fn pending() -> BTreeSet<u64> {
    if !on() {
        return BTreeSet::new();
    }
    let mut all = waiting().clone();
    all.extend(FLYING.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|c| c.at));
    all
}

/// Publishes earlier copies, then records on `list` the copies of the marked
/// structures whose compacted size is known.
pub(super) fn run(list: usize) {
    if !on() {
        return;
    }
    publish();
    // (address, card address, size slot, compacted size, size)
    let mut ready = Vec::new();
    {
        let mut marked = waiting();
        let map = map();
        let Some(m) = map.as_ref() else { return };
        marked.retain(|&at| {
            let Some(s) = m.get(&at) else { return false };
            let Some(slot) = s.compacted.as_ref().filter(|_| !s.top && !s.updatable && s.lease.is_some()) else {
                return false;
            };
            match s.compacted_size() {
                None => true,
                Some(n) if ready.len() < PER_LIST => {
                    if worth(s.size, n) {
                        ready.push((at, s.gpu, slot.clone(), n, s.size));
                    }
                    false
                }
                Some(_) => true,
            }
        });
    }
    if ready.is_empty() {
        return;
    }
    // Buffers are taken outside the map's lock: a new slab is a kernel call.
    let Some(ran) = post_build(ready.len() as u64) else { return };
    let ready: Vec<_> =
        ready.into_iter().filter_map(|r| { let l = Arc::new(Lease::take(r.3)?); Some((r, l)) }).collect();
    // The copy reads structures the compute queue may have built.
    buildq::reader(list);
    crate::list::with_recording(list as crate::object::This, |l, _| {
        let Ok(l4) = l.list.cast::<ID3D12GraphicsCommandList4>() else { return };
        // SAFETY: a live buffer.
        let ran_gpu = unsafe { ran.resource.GetGPUVirtualAddress() };
        let map = map();
        let Some(m) = map.as_ref() else { return };
        for (i, ((at, from, slot, n, size), new)) in ready.into_iter().enumerate() {
            // Built again or freed since it was picked: left alone.
            let Some(old) = m.get(&at).filter(|s| s.gpu == from).and_then(|s| s.lease.clone()) else { continue };
            let info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                DestBuffer: ran_gpu + 8 * i as u64,
                InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
            };
            // SAFETY: an open list; it holds both ranges and the size buffer until it has run.
            unsafe {
                l4.ResourceBarrier(&[uav_barrier()]);
                l4.CopyRaytracingAccelerationStructure(new.gpu, from, D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_COMPACT);
                l4.ResourceBarrier(&[uav_barrier()]);
                l4.EmitRaytracingAccelerationStructurePostbuildInfo(&info, &[new.gpu]);
            }
            l.hold(Box::new((old, new.clone(), ran.clone())));
            let copy = Copy { at, from, slot, new, size, ran: (ran.clone(), i as u32) };
            FLYING.lock().unwrap_or_else(|e| e.into_inner()).push(copy);
            debug_assert!(n <= size);
        }
    });
}

#[test]
fn only_a_tenth_or_more_is_worth_a_copy() {
    assert!(worth(10_000, 5_000));
    assert!(!worth(10_000, 9_500));
    assert!(!worth(10_000, 0));
    assert!(!worth(1_000, 2_000));
}
