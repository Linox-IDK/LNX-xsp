//! Zeros for a texture of the alias pool that the title takes into use with
//! a discard and then lets its shaders read (`LNX_ALIAS_ZERO=0`: off; `all`:
//! each of them; unset: those [`needs`] names).
//!
//! On the console a discarded compressed texture reads as zero until it is
//! written: the discard only marks its metadata as cleared. The host's
//! discard promises nothing, and where the pool's textures share memory
//! (`LARP_ALIAS_SHARE`) the texels a shader has not written yet are what
//! another texture left there. A program that fills part of a scratch
//! texture and reads all of it then takes in foreign values; one that keeps
//! its result from frame to frame keeps them. That the title does this, its
//! water among others, was found by LMB and Bogdy; the code is our own.
//!
//! The title's own barrier is recorded as it is: its discard flag makes the
//! texture's contents valid, whatever they are. Behind it the texture is
//! taken to a layout it can be zeroed in and back to the one the title named:
//! a clear where it is a render target of a plain format, else a copy of
//! zeros.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

use super::*;

const DEPTH: u32 = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0 as u32;
const TARGET: u32 = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0 as u32;
const UNORDERED: u32 = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32;

/// `D3D12_BARRIER_SYNC_SPLIT`: one half of a barrier the title made in two.
const SYNC_SPLIT: u32 = 0x8000_0000;

/// The layouts only draws, clears, copies and resolves write in, on every
/// queue: what follows is a write of the title's that needs no zeros.
const FIXED_WRITES: [i32; 6] = [2, 4, 8, 10, 23, 29];

/// `LNX_ALIAS_ZERO`: which discarded textures are given zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    /// Those that [`needs`] zeros.
    Need,
    /// Each one the title discards for its shaders.
    All,
}

fn mode_of(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("0") => Mode::Off,
        Some("all") => Mode::All,
        _ => Mode::Need,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var("LARP_ALIAS_ZERO").ok().as_deref());
        tracing::info!(?mode, "alias pool: textures discarded for shaders are given zeros (LNX_ALIAS_ZERO: 0, need, all)");
        mode
    })
}

/// Whether `t` takes a texture out of no layout, with a discard, to one its
/// shaders read or write it in.
fn discards_for_shaders(t: &Texture) -> bool {
    t.layout[0] == LAYOUT_UNDEFINED
        && t.layout[1] != LAYOUT_UNDEFINED
        && t.flags & 1 != 0
        && t.sync[1] != SYNC_NONE
        && !FIXED_WRITES.contains(&(t.layout[1] as i32))
}

/// Whether ranges `a` and `b` of one texture may have a mip and slice in
/// common. An index is not placed among ranges of mips without the texture's
/// count of them, so the two are taken to meet.
fn meet(a: [u32; 6], b: [u32; 6]) -> bool {
    let whole = |r: [u32; 6]| r[0] == ALL_SUBRESOURCES && r[1] == 0;
    if a == b || whole(a) || whole(b) {
        return true;
    }
    match (a[1], b[1]) {
        (0, 0) => a[0] == b[0],
        (0, _) | (_, 0) => true,
        _ => {
            let cross = |at: usize| {
                let end = |r: [u32; 6]| r[at].saturating_add(r[at + 1].max(1));
                a[at] < end(b) && b[at] < end(a)
            };
            cross(0) && cross(2)
        }
    }
}

/// The layout the call leaves the range of `textures[i]` in: that of the last
/// entry naming the same range. `None` where another entry names a range that
/// meets it, where a discard of the same range before it is given the zeros,
/// or where the title made one of the barriers in two halves.
///
/// Without `mips` (`LNX_ALIAS_ZERO_MIPS=0`) as this was first: `None` as soon
/// as the call names two ranges of the texture. The title discards the mips
/// of its half-size reflection and light chains one by one, so those were
/// left holding what other textures had written.
fn left_in(textures: &[Texture], i: usize, mips: bool) -> Option<u32> {
    ends_in(textures, i, mips).filter(|&l| l != LAYOUT_UNDEFINED && !FIXED_WRITES.contains(&(l as i32)))
}

/// [`left_in`], in whichever layout.
fn ends_in(textures: &[Texture], i: usize, mips: bool) -> Option<u32> {
    let t = &textures[i];
    let mut layout = None;
    for (j, other) in textures.iter().enumerate().filter(|(_, o)| o.resource == t.resource) {
        if mips {
            if !meet(t.sub, other.sub) {
                continue;
            }
            if other.sub != t.sub || other.sync.contains(&SYNC_SPLIT) || j < i && discards_for_shaders(other) {
                return None;
            }
        } else if other.sub != t.sub || j < i {
            return None;
        }
        layout = Some(other.layout[1]);
    }
    layout
}

/// `LNX_ALIAS_ZERO_MIPS`: whether ranges of one texture that do not meet are
/// each given zeros ([`left_in`]).
fn mips_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_ALIAS_ZERO_MIPS").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, "alias pool: textures discarded mip by mip are given zeros too (LNX_ALIAS_ZERO_MIPS)");
        on
    })
}

/// The entries of the call to give zeros behind it, with the layout each is
/// left in. An entry that waits for nothing is made to wait for all before
/// it: the zeros are a write the title does not know of, and the memory may
/// still be in use by the texture that had it.
pub(super) fn pick(read: &mut Read) -> Vec<(usize, u32)> {
    let mut picked = Vec::new();
    let discards = |t: &Texture| t.layout[0] == LAYOUT_UNDEFINED && t.flags & 1 != 0;
    if !read.textures.iter().any(discards) || mode() == Mode::Off {
        return picked;
    }
    let sizes = crate::dlss::sizes();
    for i in 0..read.textures.len() {
        let t = &read.textures[i];
        let for_shaders = discards_for_shaders(t);
        if !for_shaders && !(mode() == Mode::Need && discards(t) && t.layout[1] == LAYOUT_RENDER_TARGET) {
            continue;
        }
        let copy = &read.copies[read.says[i].0];
        let flags = copy.flags();
        if !copy.pooled() || flags & DEPTH != 0 || flags & (TARGET | UNORDERED) == 0 {
            continue;
        }
        let layout = if for_shaders {
            left_in(&read.textures, i, mips_apart())
        } else {
            // SAFETY: a plain query on a live resource.
            let shape = shape_of(&unsafe { copy.texture.GetDesc() });
            if !waters_edge(t, shape, sizes) {
                continue;
            }
            ends_in(&read.textures, i, true).filter(|&l| l == LAYOUT_RENDER_TARGET)
        };
        let Some(layout) = layout else {
            LEFT.fetch_add(1, Relaxed);
            continue;
        };
        if for_shaders && mode() == Mode::Need {
            // SAFETY: a plain query on a live resource.
            let desc = unsafe { copy.texture.GetDesc() };
            if !needs(shape_of(&desc), layout, sizes) {
                note(&desc, 0, Given::Nothing, layout);
                continue;
            }
        }
        picked.push((i, layout));
        if read.textures[i].sync[0] == SYNC_NONE {
            read.textures[i].sync[0] = SYNC_ALL;
        }
        // The list writes the texture now, for the order between the queues.
        read.says[i].1 = true;
    }
    picked
}

/// The mips and slices range `sub` names in a texture of `mips` and `slices`:
/// first mip, mips, first slice, slices.
fn range(sub: [u32; 6], mips: u32, slices: u32) -> [u32; 4] {
    match sub {
        [ALL_SUBRESOURCES, 0, ..] => [0, mips, 0, slices],
        [index, 0, ..] => [index % mips, 1, (index / mips).min(slices - 1), 1],
        [mip, count, slice, many, ..] => {
            let (mip, slice) = (mip.min(mips - 1), slice.min(slices - 1));
            [mip, count.min(mips - mip), slice, many.clamp(1, slices - slice)]
        }
    }
}

/// Whether no render target view can be made in `format` as it stands.
fn typeless(format: i32) -> bool {
    matches!(format, 1 | 5 | 9 | 15 | 19 | 23 | 27 | 33 | 39 | 44 | 48 | 53 | 60 | 70 | 73 | 76 | 79 | 82 | 90 | 92 | 94 | 97)
}

/// Whether a texture of `shape` the title discards into `layout` shows what
/// was in its memory unless it is given zeros, at `sizes`: the title's render
/// size and its output's.
///
/// Its programs write most of these whole before anything reads them, and
/// zeros for those are bytes moved for nothing: some 160 MB a frame at
/// 1920x1080. Which are, the PengVIn project measured, by filling each class
/// of texture with a loud colour and looking for it in the picture; the
/// classes that cost the most are named here. All else is given zeros: what
/// is only read, the half-size light and reflection textures and their mips,
/// and whatever has a shape or format not known.
fn needs(shape: Shape, layout: u32, sizes: [u32; 4]) -> bool {
    let Shape { size, depth, format } = shape;
    let [render, output] = [[sizes[0], sizes[1]], [sizes[2], sizes[3]]];
    if layout != LAYOUT_UNORDERED_ACCESS || sizes.contains(&0) {
        return true;
    }
    if depth > 1 {
        // The light volumes: a cell for 16x16 pixels.
        let cells = size == render.map(|side| side.div_ceil(16));
        return !(cells && matches!(format, 24 | 26 | 42));
    }
    let half = (0..2).all(|i| size[i] == render[i] / 2 || size[i] == render[i].div_ceil(2));
    let whole = size == render || size == output;
    // The shadow maps' own targets.
    let shadow = size[0] >= 2048 && size[1] >= 2048 && matches!(format, 42 | 62);
    !(shadow
        || whole && matches!(format, 10 | 24 | 26 | 28 | 41 | 42 | 49 | 61 | 62)
        || half && matches!(format, 34 | 41 | 42 | 49 | 54 | 57))
}

/// Whether `t` is the texture of the water's edges, discarded to be drawn
/// into: the title draws part of it and reads all. (The one such target
/// PengVIn found to need zeros.)
fn waters_edge(t: &Texture, shape: Shape, sizes: [u32; 4]) -> bool {
    t.layout == [LAYOUT_UNDEFINED, LAYOUT_RENDER_TARGET]
        && t.flags & 1 != 0
        && t.sync[1] != SYNC_NONE
        && shape.depth == 1
        && shape.format == 49
        && shape.size == [sizes[0], sizes[1]]
}

/// The bytes of `range` ([`range`]) of a texture of `mips`, `slices` and
/// `bytes`.
fn share(range: [u32; 4], mips: u32, slices: u32, bytes: u64) -> u64 {
    let [first, count, _, many] = range;
    let texels = |first: u32, count: u32| (first..first + count).map(|m| (1u64 << 40) >> (2 * m.min(20))).sum::<u64>();
    let part = u128::from(texels(first, count)) * u128::from(many);
    let whole = u128::from(texels(0, mips)) * u128::from(slices);
    (u128::from(bytes) * part / whole.max(1)) as u64
}

/// What of a texture says whether it needs zeros.
#[derive(Clone, Copy)]
struct Shape {
    size: [u32; 2],
    /// Layers of a volume; 1 for others.
    depth: u32,
    format: i32,
}

fn shape_of(desc: &D3D12_RESOURCE_DESC) -> Shape {
    let volume = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    Shape {
        size: [desc.Width as u32, desc.Height],
        depth: if volume { u32::from(desc.DepthOrArraySize) } else { 1 },
        format: desc.Format.0,
    }
}

/// The barriers that take `t`'s range from `layout` to where it is cleared or
/// copied into, and back.
fn turns(t: &Texture, layout: u32, clear: bool) -> [Texture; 2] {
    let (to, sync, access) = if clear {
        (LAYOUT_RENDER_TARGET, D3D12_BARRIER_SYNC_RENDER_TARGET.0 as u32, D3D12_BARRIER_ACCESS_RENDER_TARGET.0 as u32)
    } else {
        (LAYOUT_COPY_DEST, SYNC_COPY, ACCESS_COPY_DEST)
    };
    let there = Texture { sync: [SYNC_ALL, sync], access: [ACCESS_COMMON, access], layout: [layout, to], flags: 0, ..*t };
    [there, Texture { sync: [sync, SYNC_ALL], access: [access, ACCESS_COMMON], layout: [to, layout], ..there }]
}

/// Gives zeros to what [`pick`] picked of `read`, behind its barriers.
pub(super) fn zero(list: &HostList, read: &Read, picked: &[(usize, u32)]) {
    let Some(host) = crate::host::host() else { return };
    // SAFETY: a plain query of an open list.
    let compute = unsafe { list.list7.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE;
    let (mut there, mut back, mut work) = (Vec::new(), Vec::new(), Vec::new());
    for &(i, layout) in picked {
        let t = &read.textures[i];
        let copy = &read.copies[read.says[i].0];
        // SAFETY: a plain query on a live resource.
        let desc = unsafe { copy.texture.GetDesc() };
        if desc.SampleDesc.Count > 1 || compute && !compute_layout(layout) {
            LEFT.fetch_add(1, Relaxed);
            continue;
        }
        let clear = !compute
            && copy.flags() & TARGET != 0
            && !typeless(desc.Format.0)
            && desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
            && view_slot().is_some();
        // (The water's edges are cleared or left: a copy would cost more.)
        if !clear && (layout == LAYOUT_RENDER_TARGET || zeros().is_none()) {
            LEFT.fetch_add(1, Relaxed);
            continue;
        }
        let [to, from] = turns(t, layout, clear);
        there.push(to);
        back.push(from);
        let mips = u32::from(desc.MipLevels).max(1);
        let volume = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        let slices = if volume { 1 } else { u32::from(desc.DepthOrArraySize).max(1) };
        let range = range(t.sub, mips, slices);
        let bytes = share(range, mips, slices, copy.host_bytes());
        work.push((copy, desc, mips, range, clear));
        note(&desc, bytes, if clear { Given::Clear } else { Given::Copy }, layout);
    }
    if work.is_empty() {
        return;
    }
    record(&list.list7, &[], &there);
    for (copy, desc, mips, range, clear) in work {
        if clear {
            if let Some(slot) = view_slot() {
                clear_range(&host.device, slot, &list.list7, &copy.texture, &desc, range);
            }
        } else if let Some(zeros) = zeros() {
            copy_range(&host.device, zeros, &list.list7, &copy.texture, &desc, mips, range);
        }
    }
    record(&list.list7, &[], &back);
}

/// This thread's view heap for the clears, of one view: the host reads a
/// target's view as the clear is recorded, so the next may take its place.
fn view_slot() -> Option<D3D12_CPU_DESCRIPTOR_HANDLE> {
    thread_local! {
        static HEAP: Option<ID3D12DescriptorHeap> = crate::host::host().and_then(|h| {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() };
            // SAFETY: plain creation.
            unsafe { h.device.CreateDescriptorHeap(&desc) }.ok()
        });
    }
    // SAFETY: a plain query of a live heap.
    HEAP.with(|h| h.as_ref().map(|h| unsafe { h.GetCPUDescriptorHandleForHeapStart() }))
}

/// Clears `range` of `texture`, in RENDER_TARGET, to zero.
fn clear_range(
    device: &ID3D12Device,
    slot: D3D12_CPU_DESCRIPTOR_HANDLE,
    list: &ID3D12GraphicsCommandList7,
    texture: &ID3D12Resource,
    desc: &D3D12_RESOURCE_DESC,
    range: [u32; 4],
) {
    let [first, count, slice, slices] = range;
    for mip in first..first + count {
        let view = D3D12_RENDER_TARGET_VIEW_DESC {
            Format: desc.Format,
            ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2DARRAY,
            Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_RTV { MipSlice: mip, FirstArraySlice: slice, ArraySize: slices, PlaneSlice: 0 },
            },
        };
        // SAFETY: a view of a live texture in its own format, in our heap's
        // slot; an open direct list, which reads the view now.
        unsafe {
            device.CreateRenderTargetView(texture, Some(&view), slot);
            list.ClearRenderTargetView(slot, &[0.0; 4], None);
        }
    }
}

/// The bytes of [`zeros`].
const ZEROS: u64 = 8 << 20;

/// [`ZEROS`] bytes of zeros on the card, for the run: a committed buffer as
/// the system makes it, never written.
fn zeros() -> Option<&'static ID3D12Resource> {
    static BUFFER: OnceLock<Option<ID3D12Resource>> = OnceLock::new();
    BUFFER.get_or_init(|| crate::host::host()?.uav_buffer(crate::hostmem::Pool::Copies, ZEROS)).as_ref()
}

/// The parts a subresource of `rows` rows of `pitch` bytes and `depth` layers
/// is filled in from [`ZEROS`] bytes: first row, first layer, rows, layers.
fn parts(rows: u32, depth: u32, pitch: u32) -> Vec<[u32; 4]> {
    let layer = u64::from(rows) * u64::from(pitch);
    let (rows_each, layers_each) = if layer <= ZEROS {
        (rows.max(1), (ZEROS / layer.max(1)).min(u64::from(depth.max(1))) as u32)
    } else {
        (((ZEROS / u64::from(pitch)) as u32).max(1), 1)
    };
    let mut parts = Vec::new();
    for z in (0..depth).step_by(layers_each as usize) {
        for y in (0..rows).step_by(rows_each as usize) {
            parts.push([y, z, rows_each.min(rows - y), layers_each.min(depth - z)]);
        }
    }
    parts
}

/// Copies zeros into `range` of `texture`, in COPY_DEST.
fn copy_range(
    device: &ID3D12Device,
    zeros: &ID3D12Resource,
    list: &ID3D12GraphicsCommandList7,
    texture: &ID3D12Resource,
    desc: &D3D12_RESOURCE_DESC,
    mips: u32,
    range: [u32; 4],
) {
    let [first, count, slice, slices] = range;
    for index in (slice..slice + slices).flat_map(|s| (first..first + count).map(move |m| m + s * mips)) {
        let mut whole = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        // SAFETY: a plain query of the device for one subresource.
        unsafe { device.GetCopyableFootprints(desc, index, 1, 0, Some(&mut whole), None, None, None) };
        let footprint = whole.Footprint;
        if footprint.RowPitch == 0 || footprint.RowPitch == u32::MAX {
            continue;
        }
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: index },
        };
        for [y, z, rows, layers] in parts(footprint.Height, footprint.Depth, footprint.RowPitch) {
            let from = D3D12_TEXTURE_COPY_LOCATION {
                // SAFETY: as above.
                pResource: unsafe { std::mem::transmute_copy(zeros) },
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Height: rows, Depth: layers, ..footprint },
                    },
                },
            };
            // SAFETY: an open list, a texture it holds (`HostList::stated`)
            // and a buffer kept for the run.
            unsafe { list.CopyTextureRegion(&to, 0, y, z, &from, None) };
        }
    }
}

static CLEARED: AtomicU64 = AtomicU64::new(0);
static COPIED: AtomicU64 = AtomicU64::new(0);
static COPIED_BYTES: AtomicU64 = AtomicU64::new(0);
/// Discards for shaders whose texture [`needs`] no zeros.
static NO_NEED: AtomicU64 = AtomicU64::new(0);
/// Discards for shaders left as they were, though not known to need nothing.
static LEFT: AtomicU64 = AtomicU64::new(0);

/// What a discarded texture is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Given {
    Clear,
    Copy,
    Nothing,
}

/// Counts one; says each shape of texture once, and the counts every 600
/// frames.
fn note(desc: &D3D12_RESOURCE_DESC, bytes: u64, given: Given, layout: u32) {
    static SHAPES: Mutex<BTreeSet<([u64; 5], u32, Given)>> = Mutex::new(BTreeSet::new());
    static SAID_AT: AtomicU64 = AtomicU64::new(0);
    const SHAPES_SAID: usize = 256;
    match given {
        Given::Clear => CLEARED.fetch_add(1, Relaxed),
        Given::Copy => {
            COPIED_BYTES.fetch_add(bytes, Relaxed);
            COPIED.fetch_add(1, Relaxed)
        }
        Given::Nothing => NO_NEED.fetch_add(1, Relaxed),
    };
    let D3D12_RESOURCE_DESC { Width: w, Height: h, DepthOrArraySize: d, MipLevels: mips, .. } = *desc;
    let shape = ([w, h.into(), d.into(), mips.into(), desc.Format.0 as u64], layout, given);
    let new = {
        let mut shapes = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
        shapes.len() < SHAPES_SAID && shapes.insert(shape)
    };
    if new {
        tracing::info!(
            size = format_args!("{w}x{h}x{d}"),
            mips,
            format = desc.Format.0,
            layout,
            ?given,
            "alias pool: a discarded texture's zeros (LNX_ALIAS_ZERO; once a shape)"
        );
    }
    let frame = crate::frame::current() as u64;
    let last = SAID_AT.load(Relaxed);
    if frame >= last + 600 && SAID_AT.compare_exchange(last, frame, Relaxed, Relaxed).is_ok() {
        tracing::info!(
            cleared = CLEARED.load(Relaxed),
            copied = COPIED.load(Relaxed),
            copied_mb = COPIED_BYTES.load(Relaxed) >> 20,
            no_need = NO_NEED.load(Relaxed),
            left = LEFT.load(Relaxed),
            frame,
            "alias pool: discarded textures given zeros so far (LNX_ALIAS_ZERO)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(resource: usize, layout: [u32; 2], sub: [u32; 6], flags: u32) -> Texture {
        Texture { sync: [SYNC_NONE, SYNC_ALL], access: [ACCESS_NO_ACCESS, ACCESS_COMMON], layout, resource: resource as *mut _, sub, flags }
    }

    #[test]
    fn only_a_discard_for_shaders_is_taken() {
        let u = LAYOUT_UNDEFINED;
        for to in [LAYOUT_COMMON, LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS, LAYOUT_SHADER_RESOURCE, 20, 26] {
            assert!(discards_for_shaders(&entry(8, [u, to], WHOLE, 1)), "{to}");
            assert!(!discards_for_shaders(&entry(8, [u, to], WHOLE, 0)), "no discard");
            assert!(!discards_for_shaders(&entry(8, [LAYOUT_COMMON, to], WHOLE, 1)), "kept contents");
        }
        for to in [u, LAYOUT_RENDER_TARGET, LAYOUT_DEPTH_STENCIL_WRITE, LAYOUT_COPY_DEST, LAYOUT_RESOLVE_DEST, 23, 29] {
            assert!(!discards_for_shaders(&entry(8, [u, to], WHOLE, 1)), "{to}");
        }
    }

    #[test]
    fn zeros_go_in_from_the_layout_the_call_ends_in() {
        let (u, ua, read) = (LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ);
        let one = [3, 0, 0, 0, 0, 0];
        let first = entry(8, [u, ua], WHOLE, 1);
        for mips in [false, true] {
            assert_eq!(left_in(&[first, entry(16, [read, ua], WHOLE, 0)], 0, mips), Some(ua));
            assert_eq!(left_in(&[first, entry(8, [ua, read], WHOLE, 0)], 0, mips), Some(read));
            // Written by the title at once; of two ranges that meet.
            assert_eq!(left_in(&[first, entry(8, [ua, LAYOUT_RENDER_TARGET], WHOLE, 0)], 0, mips), None);
            assert_eq!(left_in(&[first, entry(8, [ua, read], one, 0)], 0, mips), None);
        }
        // Let go of and taken again by one call.
        let again = [entry(8, [read, u], WHOLE, 0), first];
        assert_eq!([false, true].map(|mips| left_in(&again, 1, mips)), [None, Some(ua)]);
        // Discarded twice: zeros once.
        assert_eq!([0, 1].map(|i| left_in(&[first, first], i, true)), [Some(ua), None]);
    }

    /// The title discards a texture's mips one by one, in one call.
    #[test]
    fn each_mip_of_a_chain_is_given_zeros() {
        let (u, ua, read) = (LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ);
        let single = |mip| [mip, 0, 0, 0, 0, 0];
        let ranged = |mip| [mip, 1, 0, 1, 0, 1];
        let chain = |sub: &dyn Fn(u32) -> [u32; 6]| -> Vec<Texture> { (0..4).map(|m| entry(8, [u, ua], sub(m), 1)).collect() };
        for call in [chain(&single), chain(&ranged)] {
            assert!((0..4).all(|i| left_in(&call, i, true) == Some(ua)));
            assert!((0..4).all(|i| left_in(&call, i, false).is_none()), "as it was");
        }
        // One of them is read behind its discard in the same call.
        let mut call = chain(&ranged);
        call.push(entry(8, [ua, read], ranged(2), 0));
        assert_eq!([1, 2, 3].map(|i| left_in(&call, i, true)), [Some(ua), Some(read), Some(ua)]);
        // A range over two of them, and an index beside ranges, may meet them.
        call.push(entry(8, [ua, read], [0, 2, 0, 1, 0, 1], 0));
        assert_eq!([0, 1, 3].map(|i| left_in(&call, i, true)), [None, None, Some(ua)]);
        assert_eq!(left_in(&[call[0], entry(8, [u, ua], single(3), 1)], 0, true), None);
    }

    #[test]
    fn half_a_split_barrier_is_left_alone() {
        let mut t = entry(8, [LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS], WHOLE, 1);
        t.sync[1] = SYNC_SPLIT;
        assert_eq!(left_in(&[t], 0, true), None);
    }

    /// 1920x1080 drawn at 1280x720, and drawn as it is.
    const SIZES: [[u32; 4]; 2] = [[1280, 720, 1920, 1080], [1920, 1080, 1920, 1080]];

    #[test]
    fn reflection_and_unknown_textures_need_zeros() {
        let flat = |w, h, format| Shape { size: [w, h], depth: 1, format };
        for sizes in SIZES {
            let half = [sizes[0] / 2, sizes[1] / 2];
            for format in [2, 10, 26] {
                assert!(needs(flat(half[0], half[1], format), LAYOUT_UNORDERED_ACCESS, sizes), "half size, format {format}");
            }
            // Read as it is; of a size or format nothing is known of.
            assert!(needs(flat(sizes[0], sizes[1], 28), LAYOUT_GENERIC_READ, sizes));
            assert!(needs(flat(512, 512, 2), LAYOUT_UNORDERED_ACCESS, sizes));
            assert!(needs(flat(sizes[0], sizes[1] + 8, 10), LAYOUT_UNORDERED_ACCESS, sizes));
            assert!(needs(flat(half[0], half[1], 28), LAYOUT_UNORDERED_ACCESS, sizes));
            // The water's edges.
            assert!(needs(flat(sizes[0], sizes[1], 49), LAYOUT_RENDER_TARGET, sizes));
        }
        // Before the title's first frame its sizes are not known.
        assert!(needs(flat(1920, 1080, 10), LAYOUT_UNORDERED_ACCESS, [0; 4]));
    }

    #[test]
    fn textures_written_whole_need_no_zeros() {
        for sizes in SIZES {
            let no = |w, h, depth, format| assert!(!needs(Shape { size: [w, h], depth, format }, LAYOUT_UNORDERED_ACCESS, sizes));
            for format in [10, 24, 26, 41, 42, 49, 61, 62] {
                no(sizes[0], sizes[1], 1, format);
                no(sizes[2], sizes[3], 1, format);
            }
            for format in [34, 41, 42, 49, 54, 57] {
                no(sizes[0] / 2, sizes[1] / 2, 1, format);
            }
            for format in [24, 26, 42] {
                no(sizes[0].div_ceil(16), sizes[1].div_ceil(16), 68, format);
            }
            no(2048, 2048, 1, 42);
            no(2048, 4096, 1, 62);
        }
        // An odd render size's half is rounded either way.
        for [w, h] in [[1129, 635], [1130, 636]] {
            assert!(!needs(Shape { size: [w, h], depth: 1, format: 42 }, LAYOUT_UNORDERED_ACCESS, [2259, 1271, 3840, 2160]));
        }
    }

    #[test]
    fn only_the_waters_edge_is_cleared_to_be_drawn_into() {
        let sizes = SIZES[0];
        let drawn = entry(8, [LAYOUT_UNDEFINED, LAYOUT_RENDER_TARGET], WHOLE, 1);
        let edge = Shape { size: [1280, 720], depth: 1, format: 49 };
        assert!(waters_edge(&drawn, edge, sizes));
        assert!(!waters_edge(&drawn, Shape { format: 28, ..edge }, sizes));
        assert!(!waters_edge(&drawn, Shape { size: [2048, 2048], ..edge }, sizes));
        assert!(!waters_edge(&Texture { flags: 0, ..drawn }, edge, sizes));
        assert_eq!((ends_in(&[drawn], 0, true), left_in(&[drawn], 0, true)), (Some(LAYOUT_RENDER_TARGET), None));
    }

    #[test]
    fn the_switch_names_its_modes() {
        let said = [None, Some("1"), Some("need"), Some(" 0 "), Some("all")].map(mode_of);
        assert_eq!(said, [Mode::Need, Mode::Need, Mode::Need, Mode::Off, Mode::All]);
    }

    #[test]
    fn a_mip_counts_for_its_own_bytes() {
        // 64 + 16 + 4 + 1 texels, times two slices.
        assert_eq!(share([0, 4, 0, 2], 4, 2, 1700), 1700);
        assert_eq!(share([0, 1, 0, 1], 4, 2, 1700), 640);
        assert_eq!(share([2, 2, 1, 1], 4, 2, 1700), 50);
    }

    #[test]
    fn a_range_stays_in_its_texture() {
        assert_eq!(range(WHOLE, 5, 6), [0, 5, 0, 6]);
        assert_eq!(range([7, 0, 0, 0, 0, 0], 5, 6), [2, 1, 1, 1]);
        assert_eq!(range([1, 2, 3, 2, 0, 1], 5, 6), [1, 2, 3, 2]);
        assert_eq!(range([4, 9, 5, 9, 0, 1], 5, 6), [4, 1, 5, 1]);
    }

    #[test]
    fn the_parts_cover_a_subresource_once_and_fit_the_zeros() {
        for (rows, depth, pitch) in [(2160, 1, 3840 * 16), (256, 1, 1024), (64, 200, 4096), (1, 1, 256), (1080, 3, 30720)] {
            let mut seen = vec![0u8; (rows * depth) as usize];
            for [y, z, r, d] in parts(rows, depth, pitch) {
                assert!(u64::from(r) * u64::from(pitch) * u64::from(d) <= ZEROS);
                for z in z..z + d {
                    for y in y..y + r {
                        seen[(z * rows + y) as usize] += 1;
                    }
                }
            }
            assert!(seen.iter().all(|&n| n == 1), "{rows} {depth} {pitch}");
        }
    }

    #[test]
    fn typeless_targets_are_copied_into() {
        assert!(typeless(27) && typeless(33));
        assert!(!typeless(26) && !typeless(10) && !typeless(41));
    }

    /// On the software adapter under the debug layer: textures placed over
    /// memory full of ones read zero behind a discard and what this module
    /// records, and the layer has nothing to say. Alone in its process: the
    /// layer is turned on for all of it.
    #[test]
    #[ignore = "turns the debug layer on for the process: run alone"]
    fn a_texture_over_used_memory_reads_zero() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, IDXGIAdapter, IDXGIFactory4};
        const SIZE: u64 = 4 << 20;
        // SAFETY: a plain D3D12 program on objects of its own, waited for.
        unsafe {
            let mut layer: Option<ID3D12Debug> = None;
            D3D12GetDebugInterface(&mut layer).unwrap();
            layer.unwrap().EnableDebugLayer();
            let factory: IDXGIFactory4 = CreateDXGIFactory2(Default::default()).unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            let said: ID3D12InfoQueue = device.cast().unwrap();
            let buffer = |kind, state| {
                let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..crate::poolheap::buffer_desc(SIZE) };
                let mut made: Option<ID3D12Resource> = None;
                device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).unwrap();
                made.unwrap()
            };
            let ones = buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
            let zeros = buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
            let out = buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            let mut at = std::ptr::null_mut();
            ones.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::write_bytes(at.cast::<u8>(), 0x3f, SIZE as usize);
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })
                .unwrap();
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let mut ran = 0;
            // (a plain float target; one shaders alone write)
            for (clear, flags) in [
                (true, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
                (false, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
            ] {
                let heap = D3D12_HEAP_DESC {
                    SizeInBytes: SIZE,
                    Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    Flags: D3D12_HEAP_FLAG_ALLOW_ALL_BUFFERS_AND_TEXTURES,
                    ..Default::default()
                };
                let mut memory: Option<ID3D12Heap> = None;
                device.CreateHeap(&heap, &mut memory).unwrap();
                let memory = memory.unwrap();
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 256,
                    Height: 256,
                    DepthOrArraySize: 2,
                    MipLevels: 2,
                    Format: DXGI_FORMAT(41), // R32_FLOAT
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: flags,
                    ..Default::default()
                };
                let device10: ID3D12Device10 = device.cast().unwrap();
                let desc1 = D3D12_RESOURCE_DESC1 {
                    Dimension: desc.Dimension,
                    Width: desc.Width,
                    Height: desc.Height,
                    DepthOrArraySize: desc.DepthOrArraySize,
                    MipLevels: desc.MipLevels,
                    Format: desc.Format,
                    SampleDesc: desc.SampleDesc,
                    Flags: desc.Flags,
                    ..Default::default()
                };
                let mut texture: Option<ID3D12Resource> = None;
                device10.CreatePlacedResource2(&memory, 0, &desc1, D3D12_BARRIER_LAYOUT_COMMON, None, None, &mut texture).unwrap();
                let texture = texture.unwrap();
                let mut under: Option<ID3D12Resource> = None;
                let plain = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..crate::poolheap::buffer_desc(SIZE) };
                device.CreatePlacedResource(&memory, 0, &plain, D3D12_RESOURCE_STATE_COMMON, None, &mut under).unwrap();
                let under = under.unwrap();

                // (discarded as one; subresource by subresource in one call)
                for (zeroing, by_one) in [(false, false), (true, false), (false, true), (true, true)] {
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                    let list: ID3D12GraphicsCommandList7 =
                        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                    list.CopyResource(&under, &ones);
                    let taken = Texture {
                        sync: [SYNC_ALL, SYNC_ALL],
                        access: [ACCESS_NO_ACCESS, ACCESS_UNORDERED_ACCESS],
                        layout: [LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS],
                        resource: texture.as_raw(),
                        sub: WHOLE,
                        flags: 1,
                    };
                    assert!(discards_for_shaders(&taken));
                    let call: Vec<Texture> = if by_one {
                        (0..4).map(|index| Texture { sub: [index, 0, 0, 0, 0, 0], ..taken }).collect()
                    } else {
                        vec![taken]
                    };
                    record_plain(&list, &[], &call);
                    if zeroing {
                        let turned: Vec<[Texture; 2]> =
                            (0..call.len()).map(|i| turns(&call[i], left_in(&call, i, true).unwrap(), clear)).collect();
                        record_plain(&list, &[], &turned.iter().map(|t| t[0]).collect::<Vec<_>>());
                        for t in &call {
                            let part = range(t.sub, 2, 2);
                            if clear {
                                clear_range(&device, views.GetCPUDescriptorHandleForHeapStart(), &list, &texture, &desc, part);
                            } else {
                                copy_range(&device, &zeros, &list, &texture, &desc, 2, part);
                            }
                        }
                        record_plain(&list, &[], &turned.iter().map(|t| t[1]).collect::<Vec<_>>());
                    }
                    let [there, _] = around(&texture, WHOLE, LAYOUT_UNORDERED_ACCESS, ACCESS_COPY_SOURCE);
                    record_plain(&list, &[], &[there]);
                    let mut prints = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); 4];
                    let mut total = 0;
                    device.GetCopyableFootprints(&desc, 0, 4, 0, Some(prints.as_mut_ptr()), None, None, Some(&mut total));
                    for (i, print) in prints.iter().enumerate() {
                        let to = D3D12_TEXTURE_COPY_LOCATION {
                            pResource: std::mem::transmute_copy(&out),
                            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *print },
                        };
                        let from = D3D12_TEXTURE_COPY_LOCATION {
                            pResource: std::mem::transmute_copy(&texture),
                            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i as u32 },
                        };
                        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                    }
                    list.Close().unwrap();
                    queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().unwrap())]);
                    ran += 1;
                    queue.Signal(&fence, ran).unwrap();
                    fence.SetEventOnCompletion(ran, Default::default()).unwrap();
                    let mut read = std::ptr::null_mut();
                    out.Map(0, None, Some(&mut read)).unwrap();
                    let texels = |i: usize| {
                        let p: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT = &prints[i];
                        std::slice::from_raw_parts(read.cast::<u8>().add(p.Offset as usize).cast::<u32>(), p.Footprint.Width as usize)
                    };
                    let foreign = (0..4).filter(|&i| texels(i).iter().any(|&t| t != 0)).count();
                    out.Unmap(0, None);
                    eprintln!("clear {clear}, one by one {by_one}, given zeros {zeroing}: {foreign} of 4 subresources hold foreign values");
                    if zeroing {
                        assert_eq!(foreign, 0, "clear {clear}");
                    } else {
                        // (Reading it as it is, a target is one the layer calls uninitialised.)
                        eprintln!("as it is, the layer says {} things", said.GetNumStoredMessages());
                        said.ClearStoredMessages();
                    }
                }
            }
            let mut wrong = Vec::new();
            for i in 0..said.GetNumStoredMessages() {
                let mut size = 0;
                said.GetMessage(i, None, &mut size).unwrap();
                let mut bytes = vec![0u64; size.div_ceil(8)];
                said.GetMessage(i, Some(bytes.as_mut_ptr().cast()), &mut size).unwrap();
                let m = &*bytes.as_ptr().cast::<D3D12_MESSAGE>();
                let text = std::ffi::CStr::from_ptr(m.pDescription.cast()).to_string_lossy().into_owned();
                if m.Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0 {
                    wrong.push(text);
                } else {
                    eprintln!("the layer says: {text}");
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }
}
