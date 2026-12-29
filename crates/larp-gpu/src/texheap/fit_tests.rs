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
