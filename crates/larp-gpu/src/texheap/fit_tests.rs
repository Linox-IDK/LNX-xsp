//! The allocator on the software adapter: a texture placed only where there
//! is room already ([`super::fitting`]).

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

use super::*;

const BLOCK: u64 = 8 << 20;

struct Rig {
    device: ID3D12Device,
    heaps: *mut c_void,
}

impl Rig {
    fn new() -> Rig {
        // SAFETY: plain creation of objects of the test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device = device.unwrap();
            let mut heaps = std::ptr::null_mut();
            larp_d3d12ma_create(device.as_raw(), adapter.as_raw(), BLOCK, &mut heaps).ok().unwrap();
            Rig { device, heaps }
        }
    }

    /// A texture of `side` x `side` at 4 bytes, `grow` as the shim has it.
    fn place(&self, side: u32, grow: i32) -> Option<ID3D12Resource> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: side.into(),
            Height: side,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture = std::ptr::null_mut();
        let (mut bytes, mut how, mut saved) = (0, 0, 0);
        // SAFETY: the rig's live objects; out pointers of ours.
        unsafe {
            let made = larp_d3d12ma_texture(
                self.heaps,
                self.device.as_raw(),
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST.0,
                grow,
                &mut texture,
                &mut bytes,
                &mut how,
                &mut saved,
            );
            (made.is_ok() && !texture.is_null()).then(|| ID3D12Resource::from_raw(texture))
        }
    }

    fn fills(&self) -> Vec<(usize, u64, u32)> {
        fills_of(self.heaps)
    }
}

#[test]
fn a_texture_that_must_fit_makes_no_heap_and_takes_no_empty_one() {
    const GROW: i32 = 1;
    let rig = Rig::new();
    assert!(rig.place(512, FIT_ONLY).is_none(), "no heap yet");
    assert!(rig.fills().is_empty(), "and none made");
    // Two heaps: 4 + 2 MB in the first; the 4 MB that finds no room there in the second.
    let a = rig.place(1024, GROW).unwrap();
    let small = rig.place(512, GROW).unwrap();
    let b = rig.place(1024, GROW).unwrap();
    let [first, second] = [&a, &b].map(|t| heap_of(t).unwrap());
    assert_ne!(first, second);
    assert_eq!(heap_of(&small), Some(first));
    drop(small);
    // Fits in either.
    let c = rig.place(512, FIT_ONLY).unwrap();
    assert!([first, second].contains(&heap_of(&c).unwrap()));
    // Not into a heap being emptied.
    set_draining(&[first]);
    let d = rig.place(512, FIT_ONLY).unwrap();
    assert_eq!(heap_of(&d), Some(second));
    // (The allocator gives an empty heap back at the next free in another: the one of `d` goes first.)
    drop(d);
    drop((a, c));
    // The first is empty now and the second full: no room that counts.
    let e = rig.place(1024, GROW).unwrap();
    assert_eq!(heap_of(&e), Some(second));
    set_draining(&[]);
    assert!(rig.fills().contains(&(first, 0, 0)), "{:?}", rig.fills());
    assert!(rig.place(512, FIT_ONLY).is_none(), "not into the empty heap");
    assert!(rig.place(64, FIT_ONLY).is_none(), "nor a small texture into another pool");
    let f = rig.place(512, GROW).unwrap();
    assert_eq!(heap_of(&f), Some(first), "the title's still takes it");
}

/// `LNX_NEAR_KEEP`: a heap is found by its id while it is there, ranked down
/// and back, and its textures and their places are as they were.
#[test]
fn a_heap_is_ranked_by_its_id_while_it_lives() {
    let rig = Rig::new();
    let texture = rig.place(512, 1).unwrap();
    let id = heap_of(&texture).unwrap();
    let before = rig.fills();
    let heap = heap_named_in(rig.heaps, id).unwrap();
    assert_eq!(heap.as_raw() as usize, id);
    assert!(crate::residency::rank_far(&rig.device, &heap, true));
    assert!(crate::residency::rank_far(&rig.device, &heap, false));
    drop(heap);
    assert_eq!((rig.fills(), heap_of(&texture)), (before, Some(id)));
    assert!(heap_named_in(rig.heaps, id + 8).is_none(), "an id of no heap names none");
    assert!(heap_named_in(rig.heaps, 0).is_none());
}

/// `LNX_SLOW_MAKE`: a heap is told once, by the thread and the make that made it.
#[test]
fn a_heap_made_for_a_texture_is_told_with_it() {
    let rig = Rig::new();
    let told = || {
        let mut made = [0u64; 2];
        // SAFETY: two values, ours.
        unsafe { lnx_d3d12ma_heap_made(made.as_mut_ptr()) };
        made
    };
    assert_eq!(told(), [0, 0]);
    let first = rig.place(512, 1).unwrap();
    let [ns, bytes] = told();
    assert!(ns > 0 && bytes == BLOCK, "{ns} {bytes}");
    let second = rig.place(512, 1).unwrap();
    assert_eq!(told(), [0, 0], "it had room in the heap");
    // Larger than a heap: one of its own.
    let own = rig.place(2048, 1).unwrap();
    assert!(told()[1] >= 16 << 20);
    drop((first, second, own));
}

/// `LNX_EARLY_ROOM`: textures in the PC's memory lie in heaps of their own,
/// which the card's pools do not name; a target is refused.
#[test]
fn a_texture_in_the_pcs_memory_is_in_no_heap_of_the_cards() {
    let rig = Rig::new();
    let on_card = rig.place(512, 1).unwrap();
    let before = rig.fills();
    let desc = |side: u32, flags| D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: side.into(),
        Height: side,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let make = |d: &D3D12_RESOURCE_DESC| texture_in_pc(rig.heaps, rig.device.as_raw(), d, D3D12_RESOURCE_STATE_COPY_DEST);
    let (texture, bytes) = make(&desc(512, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    assert!(bytes >= 1 << 20);
    assert!(make(&desc(512, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)).is_none());
    assert!(make(&desc(4096, D3D12_RESOURCE_FLAG_NONE)).is_none(), "larger than a heap there");
    assert_eq!(rig.fills(), before);
    let there = || {
        let mut b = [0u64; 2];
        let [all, taken] = &mut b;
        // SAFETY: a live allocator; the out pointers are ours.
        unsafe { lnx_d3d12ma_pc_bytes(rig.heaps, all, taken) };
        b
    };
    assert_eq!(there()[1], bytes);
    drop(texture);
    assert_eq!(there()[1], 0, "its piece goes back with it");
    drop(on_card);
}

/// On this PC's own card: what is copied into a texture in the PC's memory is
/// what is copied out of it.
#[test]
fn a_texture_in_the_pcs_memory_keeps_its_bytes_on_gpu() {
    let Some(host) = crate::host::host() else {
        eprintln!("skipped: no host GPU here");
        return;
    };
    const SIDE: u32 = 256;
    const LEN: usize = (SIDE * SIDE * 4) as usize;
    let device = &host.device;
    let desc = |dimension, width, height, layout, format| D3D12_RESOURCE_DESC {
        Dimension: dimension,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: layout,
        ..Default::default()
    };
    let buffer = |heap, state| {
        let d = desc(D3D12_RESOURCE_DIMENSION_BUFFER, LEN as u64, 1, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, Default::default());
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &d, state, None, &mut made).unwrap() };
        made.unwrap()
    };
    let up = buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
    let back = buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
    let texels = desc(
        D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        SIDE.into(),
        SIDE,
        D3D12_TEXTURE_LAYOUT_UNKNOWN,
        DXGI_FORMAT_R8G8B8A8_UNORM,
    );
    let texture = in_pc(|| texture(host, &texels, D3D12_RESOURCE_STATE_COPY_DEST)).expect("a texture in the PC's memory");
    let (mut heap, mut flags) = (D3D12_HEAP_PROPERTIES::default(), D3D12_HEAP_FLAGS::default());
    // SAFETY: a live texture; what follows is a queue, a list and a fence of the test's own, all
    // that they name alive until the wait ends, and mapped buffers of `LEN` bytes.
    unsafe {
        texture.GetHeapProperties(Some(&mut heap), Some(&mut flags)).unwrap();
        assert_eq!((heap.Type, heap.MemoryPoolPreference), (D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0));
        let mut at = std::ptr::null_mut();
        up.Map(0, None, Some(&mut at)).unwrap();
        for i in 0..LEN {
            at.cast::<u8>().add(i).write((i * 7 + i / 251) as u8);
        }
        up.Unmap(0, None);
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .unwrap();
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
        let level = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            ..Default::default()
        };
        let rows = |of: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(of),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        Width: SIDE,
                        Height: SIDE,
                        Depth: 1,
                        RowPitch: SIDE * 4,
                    },
                },
            },
        };
        list.CopyTextureRegion(&level, 0, 0, 0, &rows(&up), None);
        list.ResourceBarrier(&[crate::host::transition(
            &texture,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyTextureRegion(&rows(&back), 0, 0, 0, &level, None);
        list.Close().unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
        device.GetDeviceRemovedReason().unwrap();
        let (mut sent, mut got) = (std::ptr::null_mut(), std::ptr::null_mut());
        up.Map(0, None, Some(&mut sent)).unwrap();
        back.Map(0, None, Some(&mut got)).unwrap();
        let bytes = |at: *mut c_void| std::slice::from_raw_parts(at.cast::<u8>(), LEN);
        assert!(bytes(sent) == bytes(got));
    }
}
