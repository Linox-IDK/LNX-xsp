//! Host textures for the textures the title places, cut from heaps that
//! stay.
//!
//! A committed texture is an allocation of the graphics kernel's on
//! Microsoft's runtime, and the title places textures by the thousand a
//! second while it streams: a capture of a drive had 171,774 of them in
//! 150 s at 0.31 ms each on the title's render thread, 72% of the time of
//! its long frames. A texture placed in a heap that
//! is there already asks the kernel for nothing.
//!
//! The heaps and their pieces are D3D12 Memory Allocator's (`d3d12ma/`,
//! built by `build.rs`), behind the functions here: heaps of [`BLOCK`]
//! bytes in two pools of the layer's, by what they may hold
//! (`d3d12ma/shim.cpp` has why the pools are the layer's and their heaps of
//! one size), and a piece taken back when the host destroys the texture
//! placed in it (the piece is the texture's private data).
//!
//! Whether a heap may be made for a texture is the budget's word
//! (`crate::cardmem::may_grow`): while the card's use with one more heap is
//! at or under the target, it may; from there a texture takes free space of
//! the heaps there are, which `crate::mips` holds free by dropping kept
//! textures. A texture that finds no room there has a heap made all the
//! same, counted: it is one the title shows. A texture larger than a heap
//! has a heap of its own, counted.
//!
//! A texture that takes 128 KiB or less at the default 64 KiB is placed
//! on 4 KiB instead where the host allows it and it then takes less
//! (`d3d12ma/shim.cpp` `on_4k`): the title streams tens of thousands of
//! textures smaller than 64 KiB, and at the default each takes that. They
//! have heaps of their own, so that their coming and going leaves the
//! larger textures' heaps whole spaces.
//! Counted with the budget's line (`crate::cardmem`).
//!
//! The layer lets a texture go only once the submissions that name
//! it have finished, so a piece is not taken again while the card may use
//! it. A piece holds what the texture before it held: the levels a
//! placement shows are uploaded before they are read
//! (`crate::texevents`).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Heap, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::core::{HRESULT, Interface};

unsafe extern "C" {
    fn larp_d3d12ma_create(device: *mut c_void, adapter: *mut c_void, block: u64, heaps: *mut *mut c_void) -> HRESULT;
    fn lnx_d3d12ma_heap_made(made: *mut u64);
    fn larp_d3d12ma_tighter(heaps: *mut c_void, on: i32);
    fn larp_d3d12ma_texture(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        grow: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
        how: *mut u32,
        saved: *mut u64,
    ) -> HRESULT;
    fn lnx_d3d12ma_texture_pc(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
    ) -> HRESULT;
    fn lnx_d3d12ma_pc_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64);
    fn larp_d3d12ma_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64);
    fn larp_d3d12ma_blocks(heaps: *mut c_void, count: *mut u64, bytes: *mut u64);
    fn lnx_d3d12ma_block_fills(heaps: *mut c_void, taken: *mut u64, blocks: *mut *mut c_void, pools: *mut u32, cap: u32) -> u32;
    fn lnx_d3d12ma_heap_of(texture: *mut c_void) -> *mut c_void;
    fn lnx_d3d12ma_heap_referenced(heaps: *mut c_void, id: *const c_void) -> *mut c_void;
    fn lnx_d3d12ma_set_draining(heaps: *const *mut c_void, n: u32);
    fn lnx_d3d12ma_draining_skips() -> u64;
    #[allow(clippy::too_many_arguments)]
    fn larp_d3d12ma_texture_timed(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        grow: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
        how: *mut u32,
        saved: *mut u64,
        timed: *mut u64,
    ) -> HRESULT;
}

/// `LARP_TEX_MAKE` (report, recycle, ahead): the makes of host textures
/// measured, dropped ones parked by shape, makes moved off frame threads.
pub(crate) mod make;

/// `LARP_TEX_SPARES=report|1`: empty heaps kept as spares (a bound, given
/// back while the card is over its target).
mod spares;

#[cfg(test)]
mod fit_tests;

/// The shim's `grow` for a texture that is placed only where a heap in use
/// has room for it: no heap is made, and an empty one is not taken.
const FIT_ONLY: i32 = 2;

thread_local! {
    static FITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `make`, whose textures ([`texture`]) are placed only where a heap in
/// use has room, for a move (`crate::lnxvram`): one refused is no failure and
/// is not counted as one.
pub(crate) fn fitting<R>(make: impl FnOnce() -> R) -> R {
    FITTING.set(true);
    let made = make();
    FITTING.set(false);
    made
}

/// Whether this thread is in [`fitting`].
pub(crate) fn is_fitting() -> bool {
    FITTING.get()
}

/// Host textures the allocator or the host refused (`texture` gave none),
/// since the start: a must-be-zero of `LARP_CARD_RESERVE_MB`.
pub(crate) static REFUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), since the start (`crate::cardmem`'s own count is swapped
/// by its debug line).
pub(crate) static PAST_TARGET_ALL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The size of a heap of the pools': textures of up to this are cut from
/// such heaps (the allocator's own default size for its heaps).
pub(crate) const BLOCK: u64 = 64 << 20;

/// LNX-xsp `LARP_TEX_PACK`: how the streamed textures' heaps are packed, to
/// leave less of them empty (half of them were holes on an 8 GB card):
/// - unset or `off`: as before.
/// - `blocks`: heaps of 32 MB in place of 64: a half-used heap strands
///   less, and an empty one goes back sooner. Textures of 32 to 64 MB then
///   get a heap of their own, as larger ones do.
/// - `tighter`: each texture in the smallest hole it fits (the allocator's
///   minimum-memory strategy) in place of its default balanced one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pack {
    Off,
    Blocks,
    Tighter,
}

pub(crate) fn pack() -> Pack {
    static PACK: OnceLock<Pack> = OnceLock::new();
    *PACK.get_or_init(|| match std::env::var("LARP_TEX_PACK").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "blocks" => Pack::Blocks,
        "tighter" => Pack::Tighter,
        "off" => Pack::Off,
        _ if auto_blocks() => Pack::Blocks,
        _ => Pack::Off,
    })
}

/// From Vodka 0.7.0: with `LARP_TEX_PACK` unset, 32 MB heaps on a card
/// whose budget is under 10 GB or with under 4 GB of headroom left, since
/// each half-used 64 MB heap strands more there. `LARP_TEX_PACK_AUTO=0` off.
fn auto_blocks() -> bool {
    if std::env::var_os("LARP_TEX_PACK_AUTO").is_some_and(|v| v == "0") {
        return false;
    }
    crate::cardmem::figures()
        .is_some_and(|f| f.budget < 10 << 30 || f.target().saturating_sub(f.used) < 4 << 30)
}

/// The heap size in use: `LNX_TEX_BLOCK_MB` when set, else [`BLOCK`], or 32 MB with
/// `LARP_TEX_PACK=blocks`.
pub(crate) fn block() -> u64 {
    if let Some(mb) = lnx_block_mb() {
        return mb << 20;
    }
    if pack() == Pack::Blocks { 32 << 20 } else { BLOCK }
}

/// LNX-xsp `LNX_TEX_BLOCK_MB=<8..256>`: the streamed textures' heap size, apart from
/// `LARP_TEX_PACK`, so small heaps go with `tighter` packing too (`LARP_TEX_PACK` is one
/// mode at a time, and the 8 GB preset's `tighter` left 64 MB heaps). Unset: as before.
fn lnx_block_mb() -> Option<u64> {
    static MB: OnceLock<Option<u64>> = OnceLock::new();
    *MB.get_or_init(|| {
        let mb = std::env::var("LNX_TEX_BLOCK_MB").ok()?.trim().parse::<u64>().ok().filter(|mb| (8..=256).contains(mb))?;
        tracing::info!(mb, tighter = pack() == Pack::Tighter, "LNX_TEX_BLOCK_MB: streamed textures' heaps of {mb} MB");
        Some(mb)
    })
}

/// The allocator and its pools (the shim's `Heaps`), kept for the run.
struct Allocator(*mut c_void);
// SAFETY: D3D12 Memory Allocator's allocator is made for use from any
// thread (its own locks).
unsafe impl Send for Allocator {}
// SAFETY: as above.
unsafe impl Sync for Allocator {}

static ALLOCATOR: OnceLock<Option<Allocator>> = OnceLock::new();

fn allocator(host: &crate::host::Host) -> Option<&'static Allocator> {
    ALLOCATOR
        .get_or_init(|| {
            // SAFETY: plain queries and object creation; the allocator
            // holds the device and the adapter it is given.
            let made = unsafe {
                (|| -> windows::core::Result<Allocator> {
                    let adapter: IDXGIAdapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?
                        .EnumAdapterByLuid(host.device.GetAdapterLuid())?;
                    let mut allocator = std::ptr::null_mut();
                    larp_d3d12ma_create(host.device.as_raw(), adapter.as_raw(), block(), &mut allocator).ok()?;
                    larp_d3d12ma_tighter(allocator, i32::from(pack() == Pack::Tighter));
                    Ok(Allocator(allocator))
                })()
            };
            match made {
                Ok(allocator) => {
                    // `LARP_TEX_SPARES`: the patch's switch, before the first allocation.
                    spares::made();
                    tracing::info!(
                        "placed textures: host textures cut from D3D12 Memory Allocator's heaps of {} MB in the \
                         layer's pools, a heap made while the card's budget allows",
                        block() >> 20
                    );
                    Some(allocator)
                }
                Err(e) => {
                    tracing::error!(error = %e, "placed textures: no allocator for their host textures: none is made");
                    None
                }
            }
        })
        .as_ref()
}

/// A host texture of `desc` (the host's layout) in `state`, placed in a
/// piece of a heap of the allocator's (module comment: whether one may be
/// made for it). `None`, said once, if the allocator or the host refuses
/// it.
#[track_caller]
pub(crate) fn texture(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    let allocator = allocator(host)?;
    if IN_PC.get() {
        let (texture, bytes) = texture_in_pc(allocator.0, host.device.as_raw(), desc, state)?;
        // SAFETY: the caller's whole description.
        crate::hostmem::streamed_followed(&texture, unsafe { &*desc }, crate::hostmem::Place::Pc, bytes);
        return Some(texture);
    }
    let _stutter = crate::stutters::wait(crate::stutters::Wait::Memory); // `LNX_STUTTERS`
    let mut slow = crate::slowmake::begin(crate::slowmake::What::HeapTexture, 0); // `LNX_SLOW_MAKE`
    // `LARP_TEX_SPARES`: the card's pressure, once a frame (off: nothing).
    if spares::mode() != 0 {
        spares::frame(allocator.0);
    }
    let mut texture = std::ptr::null_mut();
    let (mut bytes, mut how, mut saved) = (0u64, 0u32, 0u64);
    // `LARP_TEX_MAKE`: the make timed in its parts (`make::placed`).
    let timing = make::report_on().then(std::time::Instant::now);
    let grow = if is_fitting() { FIT_ONLY } else { crate::cardmem::may_grow(block()).into() };
    let mut timed = [0u64; 5];
    // SAFETY: the allocator and the device are live; `desc` is a whole
    // description the caller holds; the out pointers are ours (`timed`
    // holds the five values the timed call adds to).
    let made = unsafe {
        if timing.is_some() {
            larp_d3d12ma_texture_timed(
                allocator.0,
                host.device.as_raw(),
                desc,
                state.0,
                grow,
                &mut texture,
                &mut bytes,
                &mut how,
                &mut saved,
                timed.as_mut_ptr(),
            )
        } else {
            larp_d3d12ma_texture(
                allocator.0,
                host.device.as_raw(),
                desc,
                state.0,
                grow,
                &mut texture,
                &mut bytes,
                &mut how,
                &mut saved,
            )
        }
    };
    if let Some(mut slow) = slow.take() {
        let mut heap = [0u64; 2];
        // SAFETY: two values, ours.
        unsafe { lnx_d3d12ma_heap_made(heap.as_mut_ptr()) };
        slow.took(bytes, heap);
    }
    if let Some(from) = timing {
        make::placed(from, timed, bytes, how, made.is_ok() && !texture.is_null());
    }
    if is_fitting() && (made.is_err() || texture.is_null()) {
        return None;
    }
    if made.is_err() || texture.is_null() {
        REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                error = %windows::core::Error::from(made),
                bytes,
                "placed textures: a host texture could not be placed in a heap: none is made (said once)"
            );
        });
        return None;
    }
    match how & 3 {
        1 => {
            crate::cardmem::add(crate::cardmem::PAST_TARGET, 1);
            PAST_TARGET_ALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        2 => crate::cardmem::add(crate::cardmem::OWN_HEAP, 1),
        _ => {}
    }
    crate::cardmem::add(crate::cardmem::PLACED, 1);
    if how & 4 != 0 {
        crate::cardmem::add(crate::cardmem::PLACED_SMALL, 1);
        crate::cardmem::add(crate::cardmem::PLACED_SMALL_SAVED, saved);
    }
    crate::made::at("texture placed in a heap", bytes);
    // SAFETY: a reference the call gave us.
    let texture = unsafe { ID3D12Resource::from_raw(texture) };
    // SAFETY: the caller's whole description.
    crate::hostmem::streamed_followed(&texture, unsafe { &*desc }, crate::hostmem::Place::Card, bytes); // `LNX_VRAM_FULL`
    Some(texture)
}

thread_local! {
    static IN_PC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `make`, whose textures ([`texture`]) are placed in the PC's memory
/// (`LNX_EARLY_ROOM`, `crate::lnxvram::early`) or not at all: a refusal is no
/// failure and is not counted as one.
pub(crate) fn in_pc<R>(make: impl FnOnce() -> R) -> R {
    IN_PC.set(true);
    let made = make();
    IN_PC.set(false);
    made
}

/// [`texture`] in the PC's memory.
fn texture_in_pc(
    heaps: *mut c_void,
    device: *mut c_void,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<(ID3D12Resource, u64)> {
    let (mut texture, mut bytes) = (std::ptr::null_mut(), 0u64);
    // SAFETY: a live allocator and device, a whole description, out pointers of ours.
    let made = unsafe { lnx_d3d12ma_texture_pc(heaps, device, desc, state.0, &mut texture, &mut bytes) };
    // SAFETY: a reference the call gave us.
    (made.is_ok() && !texture.is_null()).then(|| (unsafe { ID3D12Resource::from_raw(texture) }, bytes))
}

/// The bytes of the heaps in the PC's memory, and of them those taken.
pub(crate) fn pc_bytes() -> [u64; 2] {
    let Some(allocator) = ALLOCATOR.get().and_then(Option::as_ref).filter(|_| crate::lnxvram::early::on()) else {
        return [0; 2];
    };
    let (mut heaps, mut taken) = (0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe { lnx_d3d12ma_pc_bytes(allocator.0, &mut heaps, &mut taken) };
    [heaps, taken]
}

/// The bytes of the heaps on the card and, of them, those in pieces taken
/// (the allocator's own counts); `None` before the first texture. A piece
/// given back is free space of its heap, for the next texture: the heap
/// itself goes back to the system only when it is empty, so letting
/// textures go lowers the second figure and, as a rule, not the card's
/// memory in use.
pub(crate) fn bytes() -> Option<[u64; 2]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut heaps, mut taken) = (0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe { larp_d3d12ma_bytes(allocator.0, &mut heaps, &mut taken) };
    Some([heaps, taken])
}

/// LNX-xsp `LNX_VRAM`: each heap of the pools (each [`block`] bytes) as
/// (its id, the bytes taken in it), at most 1024 heaps; `None` before the
/// first texture. The id is the heap's address: only compared, never used.
/// A pass over the heaps under the pools' read locks: for a pass, not a frame.
pub(crate) fn block_fills() -> Option<Vec<(usize, u64)>> {
    Some(pool_fills()?.into_iter().map(|(id, taken, _)| (id, taken)).collect())
}

/// [`block_fills`] with each heap's pool (a number: a texture is only ever
/// placed in the heaps of one).
pub(crate) fn pool_fills() -> Option<Vec<(usize, u64, u32)>> {
    Some(fills_of(ALLOCATOR.get()?.as_ref()?.0))
}

fn fills_of(heaps: *mut c_void) -> Vec<(usize, u64, u32)> {
    const CAP: usize = 1024;
    let mut taken = vec![0u64; CAP];
    let mut ids = vec![std::ptr::null_mut::<c_void>(); CAP];
    let mut pools = vec![0u32; CAP];
    // SAFETY: a live allocator of the shim's; the arrays hold the cap's values.
    let n = unsafe { lnx_d3d12ma_block_fills(heaps, taken.as_mut_ptr(), ids.as_mut_ptr(), pools.as_mut_ptr(), CAP as u32) };
    (0..(n as usize).min(CAP)).map(|i| (ids[i] as usize, taken[i], pools[i])).collect()
}

/// LNX-xsp `LNX_VRAM`: the id of the pool heap `texture` is placed in (as
/// [`block_fills`] names it); none for a texture not placed here or in a heap
/// of its own.
pub(crate) fn heap_of(texture: &ID3D12Resource) -> Option<usize> {
    // SAFETY: a live resource; the shim reads its private data and releases what it took.
    let heap = unsafe { lnx_d3d12ma_heap_of(texture.as_raw()) };
    (!heap.is_null()).then_some(heap as usize)
}

/// LNX-xsp `LNX_NEAR_KEEP`: the pool heap named `id` by [`pool_fills`], held
/// by the caller; none if it has gone back to the system. (A later heap may
/// have the same address: the caller gets that one.)
pub(crate) fn heap_named(id: usize) -> Option<ID3D12Heap> {
    heap_named_in(ALLOCATOR.get()?.as_ref()?.0, id)
}

fn heap_named_in(heaps: *mut c_void, id: usize) -> Option<ID3D12Heap> {
    // SAFETY: a live allocator of the shim's; `id` is only compared, and the heap comes referenced.
    unsafe {
        let heap = lnx_d3d12ma_heap_referenced(heaps, id as *const c_void);
        (!heap.is_null()).then(|| ID3D12Heap::from_raw(heap))
    }
}

/// LNX-xsp `LNX_VRAM`: the heaps no new texture is placed in (at most 16;
/// none: every heap takes textures again).
pub(crate) fn set_draining(ids: &[usize]) {
    let heaps: Vec<*mut c_void> = ids.iter().take(16).map(|&id| id as *mut c_void).collect();
    // SAFETY: plain stores of the ids into the patch's table.
    unsafe { lnx_d3d12ma_set_draining(heaps.as_ptr(), heaps.len() as u32) };
}

/// LNX-xsp `LNX_VRAM`: how many times a placement passed over a draining heap.
pub(crate) fn draining_skips() -> u64 {
    // SAFETY: a plain load.
    unsafe { lnx_d3d12ma_draining_skips() }
}

/// The pools' heaps, their count and bytes, and the bytes of all the
/// allocator's heaps (the rest are heaps of one texture); `None` before
/// the first texture. A pass over the heaps: for a line, not a frame.
pub(crate) fn blocks() -> Option<[u64; 3]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut count, mut pooled, mut all, mut taken) = (0u64, 0u64, 0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe {
        larp_d3d12ma_blocks(allocator.0, &mut count, &mut pooled);
        larp_d3d12ma_bytes(allocator.0, &mut all, &mut taken);
    }
    Some([count, pooled, all])
}
