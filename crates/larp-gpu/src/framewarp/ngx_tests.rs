//! The model itself on made-up pictures whose colours are coordinates, so that what each output
//! pixel was read from can be told. Needs an NVIDIA card and `nvngx_latewarp.dll`:
//! `LARP_DLSS_PATH=<folder> cargo test -p larp-gpu --lib ngx_tests -- --ignored --nocapture`.

use std::mem::ManuallyDrop;

use super::tests::test_view;
use super::*;

const OUT: [u32; 2] = [2560, 1440];
const RENDER: [u32; 2] = [1280, 720];

struct Rig {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    turn: u64,
}

fn copy_location(resource: &ID3D12Resource, footprint: Option<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(resource.clone())),
        Type: if footprint.is_some() { D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT } else { D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX },
        Anonymous: match footprint {
            Some(at) => D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: at },
            None => D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        },
    }
}

impl Rig {
    fn new(device: ID3D12Device) -> Self {
        // SAFETY: plain creation calls on a live device.
        unsafe {
            let queue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                .unwrap();
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            Self { device, queue, fence, turn: 0 }
        }
    }

    fn texture(&self, size: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        self.committed(D3D12_HEAP_TYPE_DEFAULT, &desc, state)
    }

    fn committed(&self, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let mut made = None;
        // SAFETY: a complete description and a live out pointer.
        unsafe {
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    desc,
                    state,
                    None,
                    &mut made,
                )
                .unwrap();
        }
        made.unwrap()
    }

    /// Runs `record` on a list of its own and waits for the card.
    fn run(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        // SAFETY: everything recorded lives until the wait below is over.
        unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).unwrap();
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None).unwrap();
            record(&list);
            list.Close().unwrap();
            self.queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            self.turn += 1;
            self.queue.Signal(&self.fence, self.turn).unwrap();
            self.fence.SetEventOnCompletion(self.turn, Default::default()).unwrap();
            assert_eq!(self.fence.GetCompletedValue(), self.turn, "device removed");
        }
    }

    fn footprint(&self, texture: &ID3D12Resource) -> (D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u64) {
        let (mut footprint, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
        // SAFETY: a live texture and live out pointers.
        unsafe {
            self.device.GetCopyableFootprints(&texture.GetDesc(), 0, 1, 0, Some(&mut footprint), None, None, Some(&mut bytes));
        }
        (footprint, bytes)
    }

    fn buffer(&self, heap: D3D12_HEAP_TYPE, bytes: u64, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..crate::poolheap::buffer_desc(bytes) };
        self.committed(heap, &desc, state)
    }

    /// A texture of `size` holding `texels` (4 bytes each), left as a shader resource.
    fn upload(&mut self, size: [u32; 2], format: DXGI_FORMAT, texels: &[u32]) -> ID3D12Resource {
        let texture = self.texture(size, format, D3D12_RESOURCE_STATE_COPY_DEST);
        let (footprint, bytes) = self.footprint(&texture);
        let buffer = self.buffer(D3D12_HEAP_TYPE_UPLOAD, bytes, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: rows stay inside the mapped footprint; the copy is waited for.
        unsafe {
            let mut data = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut data)).unwrap();
            for (y, row) in texels.chunks_exact(size[0] as usize).enumerate() {
                let at = data.cast::<u8>().add(y * footprint.Footprint.RowPitch as usize);
                std::ptr::copy_nonoverlapping(row.as_ptr().cast(), at, row.len() * 4);
            }
            buffer.Unmap(0, None);
            let (dst, src) = (copy_location(&texture, None), copy_location(&buffer, Some(footprint)));
            self.run(|list| {
                list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                list.ResourceBarrier(&[transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            });
            drop(ManuallyDrop::into_inner(dst.pResource));
            drop(ManuallyDrop::into_inner(src.pResource));
        }
        texture
    }

    /// The texels of `texture`, which rests in UNORDERED_ACCESS.
    fn read(&mut self, texture: &ID3D12Resource, size: [u32; 2]) -> Vec<u32> {
        let (footprint, bytes) = self.footprint(texture);
        let buffer = self.buffer(D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_STATE_COPY_DEST);
        let (dst, src) = (copy_location(&buffer, Some(footprint)), copy_location(texture, None));
        let mut out = vec![0u32; (size[0] * size[1]) as usize];
        // SAFETY: as in `upload`.
        unsafe {
            self.run(|list| {
                list.ResourceBarrier(&[transition(texture, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                list.ResourceBarrier(&[transition(texture, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            });
            drop(ManuallyDrop::into_inner(dst.pResource));
            drop(ManuallyDrop::into_inner(src.pResource));
            let mut data = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut data)).unwrap();
            for (y, row) in out.chunks_exact_mut(size[0] as usize).enumerate() {
                let at = data.cast::<u8>().add(y * footprint.Footprint.RowPitch as usize);
                std::ptr::copy_nonoverlapping(at, row.as_mut_ptr().cast(), row.len() * 4);
            }
            buffer.Unmap(0, None);
        }
        out
    }
}

/// Column (and whether it is the near object's) as a colour; the row is left out.
fn code(x: u32, near: bool) -> u32 {
    (x & 0xff) | (x >> 8) << 12 | u32::from(near) << 23 | 0xff00_0000
}
fn column(texel: u32) -> (i32, bool) {
    ((texel & 0xff | (texel >> 12 & 0xf) << 8) as i32, texel >> 23 & 1 == 1)
}

/// The user's lens as measured from a picture: 31 pixels for 0.72 degrees at 2560 across.
fn view() -> View {
    let mut v = test_view([0.0, 0.0, 0.0], 0.0, 0.0);
    v.to_clip[0][0] = 1.93;
    v.to_clip[1][1] = 1.93 * 16.0 / 9.0;
    v.from_clip[0][0] = 1.0 / v.to_clip[0][0];
    v.from_clip[1][1] = 1.0 / v.to_clip[1][1];
    v
}

const NEAR_AT: std::ops::Range<u32> = 1000..1600;

/// Runs of equal source offset along a row, as `first..last near/far offset`.
fn runs(row: &[u32]) -> String {
    let mut out = String::new();
    let mut from = 0;
    let tell = |x: usize| {
        let (c, near) = column(row[x]);
        (c - x as i32, near)
    };
    for x in 1..=row.len() {
        if x == row.len() || tell(x) != tell(from) {
            let (d, near) = tell(from);
            if x - from >= 3 {
                out += &format!(" {from}..{x}{}{d:+}", if near { "N" } else { "f" });
            }
            from = x;
        }
    }
    out
}

/// The scene of the tests: a near upright board ([`NEAR_AT`]) before a far wall.
struct Scene {
    rig: Rig,
    ngx: NgxLatewarpState,
    edges: edges::Edges,
    colour: ID3D12Resource,
    depth: ID3D12Resource,
    output: ID3D12Resource,
}

impl Scene {
    fn new() -> Self {
        static READY: OnceLock<ID3D12Device> = OnceLock::new();
        let device = READY.get_or_init(|| {
            let device = field::tests::nvidia_device().unwrap();
            println!("{}", crate::dlss::prepare_on(&device).unwrap());
            device
        });
        let mut rig = Rig::new(device.clone());
        let depth_at = |metres: f64| (0.1 / metres - 0.0001) as f32;
        let colour: Vec<u32> = (0..OUT[1]).flat_map(|_| (0..OUT[0]).map(|x| code(x, NEAR_AT.contains(&x)))).collect();
        let depth: Vec<u32> = (0..RENDER[1])
            .flat_map(|_| (0..RENDER[0]).map(|x| depth_at(if NEAR_AT.contains(&(x * 2)) { 3.0 } else { 200.0 }).to_bits()))
            .collect();
        Self {
            ngx: NgxLatewarpState::new().unwrap(),
            edges: edges::Edges::default(),
            colour: rig.upload(OUT, DXGI_FORMAT_R8G8B8A8_UNORM, &colour),
            depth: rig.upload(RENDER, DXGI_FORMAT_R32_FLOAT, &depth),
            output: rig.texture(OUT, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            rig,
        }
    }

    /// The middle row after a turn, with the border filled or not.
    fn row(&mut self, deg: f64, radius: f64, fill: bool) -> Vec<u32> {
        let rendered = view();
        let target = orbit_view(&rendered, deg.to_radians(), 0.0, radius);
        let Self { rig, ngx, edges, colour, depth, output } = self;
        let device = rig.device.clone();
        let mut hold = None;
        rig.run(|list| {
            assert!(ngx.evaluate(list, colour, depth, output, OUT, RENDER, true, &target, &rendered));
            if fill {
                let turned = orbit_view(&rendered, deg.to_radians(), 0.0, 0.0);
                hold = edges.record(&device, list, colour, output, OUT, DXGI_FORMAT_R8G8B8A8_UNORM, &turned, &rendered);
                assert!(hold.is_some());
            }
        });
        let out = rig.read(output, OUT);
        let at = (OUT[1] / 2 * OUT[0]) as usize;
        out[at..at + OUT[0] as usize].to_vec()
    }
}

/// How often the near board's left edge column is shown.
fn times_shown(row: &[u32], from: u32) -> usize {
    row.iter().filter(|&&t| column(t) == (from as i32, true)).count()
}

#[test]
#[ignore = "needs an NVIDIA card and nvngx_latewarp.dll in LARP_DLSS_PATH"]
fn a_moved_camera_shows_the_near_thing_twice_and_a_turned_one_does_not() {
    let mut scene = Scene::new();
    let edge = NEAR_AT.start + 10;
    for (deg, radius) in [(0.7, 0.0), (0.7, 1.5), (0.7, 3.0), (-0.7, 0.0)] {
        println!("turn {deg}, radius {radius}, as the model leaves it:{}", runs(&scene.row(deg, radius, false)));
    }
    assert!(times_shown(&scene.row(0.7, 3.0, false), edge) >= 2);
    assert!(times_shown(&scene.row(0.7, 0.0, false), edge) <= 1);
}

#[test]
#[ignore = "needs an NVIDIA card and nvngx_latewarp.dll in LARP_DLSS_PATH"]
fn the_border_goes_on_from_the_picture_without_a_seam() {
    let mut scene = Scene::new();
    for deg in [0.7, -0.7, 1.8, 0.02] {
        let row = scene.row(deg, 0.0, true);
        println!("turn {deg}, border filled:{}", runs(&row));
        let columns: Vec<i32> = row.iter().map(|&t| column(t).0).collect();
        for (x, pair) in columns.windows(2).enumerate() {
            assert!((pair[0] - pair[1]).abs() <= 2, "turn {deg}: a seam at {x}: {pair:?}");
        }
    }
}
