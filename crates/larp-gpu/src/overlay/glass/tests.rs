use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;

use super::super::{Art, Face, Ink, Item, Picture, write_bitmap};
use super::*;

#[test]
fn the_switch() {
    for on in [None, Some(""), Some("1"), Some("on")] {
        assert!(!off(on), "{on:?}");
    }
    for v in ["0", " 0 ", "OFF", "false", "no"] {
        assert!(off(Some(v)), "{v}");
    }
}

#[test]
fn the_numbers_reach_the_shader_within_bounds() {
    for scale in [0.5, 1.0, 4.0 / 3.0, 2.0, 4.0] {
        let size = [300.0, 96.0].map(|v: f32| (v * scale) as u32);
        let look = Look::new(size, [7, 9], scale, Texel::Rgb10a2, None);
        assert!(look.radius <= size[1] as f32 / 2.0 && look.edge_width >= 1.0 && look.sigma <= 12.8, "{scale}");
        assert_eq!(look.kind, 0, "ten bits without HDR hold display values");
    }
    let hdr = Look::new([300, 96], [0, 0], 1.0, Texel::Rgb10a2, Some(200.0));
    assert_eq!((hdr.kind, hdr.paper_white), (1, 200.0));
    assert_eq!(Look::new([300, 96], [0, 0], 1.0, Texel::Rgba16f, None).kind, 2);
    assert!(SOURCE.contains(&format!("SHRINK = {SHRINK}.0;")));
    assert_eq!(small_size([300, 96]), [75, 24]);
    assert_eq!(small_size([401, 1]), [101, 1]);
}

/// The player's card, as a plugin draws it.
fn player() -> Panel {
    let mut p = Panel::new(300.0, 96.0);
    p.glass = true;
    let art = Art::made(96, 96, [190, 90, 40], |_| 255);
    p.items.push(Item::Art { at: [0.0, 0.0, 96.0, 96.0], art, look: 0.5 });
    p.text(108.0, 23.0, "A song", Face::Strong, 16.0, Ink::White);
    p.text(108.0, 43.0, "Somebody", Face::Body, 13.0, Ink::Silver);
    p.text(108.0, 65.0, "1:07", Face::Body, 13.0, Ink::Silver);
    p.right(288.0, 65.0, "4:12", Face::Body, 13.0, Ink::Dim);
    p.fill([142.0, 64.0, 254.0, 66.0], Ink::Shade(45));
    p.fill([142.0, 64.0, 172.0, 66.0], Ink::Accent);
    p
}

#[test]
fn what_is_on_the_panel_is_told_from_what_is_not() {
    let p = player();
    let clear = draw::raster_clear(&p, 1.0);
    assert_eq!(clear.len(), 300 * 96);
    // (An art's own colours are kept a little coarser.)
    let [r, g, b, cover] = clear[50 * 300 + 50];
    assert!(r.abs_diff(190) < 4 && g.abs_diff(90) < 4 && b.abs_diff(40) < 4 && cover == 255, "the picture covers");
    assert_eq!(clear[90 * 300 + 200], [0; 4], "nothing there");
    // Over the ground of the plain panel it is the plain panel.
    let plain = draw::raster(&p, 1.0);
    let ground = shade(0);
    for (i, (c, want)) in clear.iter().zip(&plain.pixels).enumerate() {
        for n in 0..3 {
            let got = i32::from(c[n]) + (i32::from(ground[n]) * (255 - i32::from(c[3])) + 127) / 255;
            assert!((got - i32::from(want[n])).abs() <= 3, "pixel {i}: {c:?} {want:?}");
        }
    }
}

/// A bright sky, dark ground and coloured things: what is hard to read text over.
fn scene(width: u32, height: u32) -> Picture {
    let pixels = (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            match (x * 12 / width, y * 6 / height) {
                (_, 0..=1) => [150, 205, 255],
                (a, 2..=3) if a % 3 == 0 => [250, 60, 150],
                (a, 2..=3) if a % 3 == 1 => [255, 240, 200],
                (_, 2..=3) => [20, 90, 60],
                _ if (x / 4 + y / 4) % 2 == 0 => [230, 230, 230],
                _ => [25, 25, 30],
            }
        })
        .collect();
    Picture { width, height, pixels }
}

/// The colour of a texel, back as a display value (HDR10 at `white` nits).
fn display(texel: Texel, hdr: Option<f32>, at: *const u8) -> [u8; 3] {
    // SAFETY: the caller's: a texel is there.
    unsafe {
        match texel {
            Texel::Rgba8 => at.cast::<[u8; 3]>().read_unaligned(),
            Texel::Bgra8 => {
                let [b, g, r] = at.cast::<[u8; 3]>().read_unaligned();
                [r, g, b]
            }
            Texel::Rgb10a2 => {
                let word = at.cast::<u32>().read_unaligned();
                let c = [0, 10, 20].map(|s| f64::from(word >> s & 1023) / 1023.0);
                let Some(white) = hdr else { return c.map(|v| (v * 255.0).round() as u8) };
                let l = c.map(|v| {
                    let p = v.powf(1.0 / 78.84375);
                    ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125) * 10000.0 / f64::from(white)
                });
                [[1.6604910, -0.5876411, -0.0728499], [-0.1245505, 1.1328999, -0.0083494], [-0.0181508, -0.1005789, 1.1187297]]
                    .map(|r: [f64; 3]| ((r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8)
            }
            Texel::Rgba16f => at.cast::<[u16; 3]>().read_unaligned().map(|h| {
                let v = f32::from_bits((u32::from(h & 0x7fff) << 13) + if h & 0x7fff == 0 { 0 } else { 112 << 23 });
                let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (s.clamp(0.0, 1.0) * 255.0).round() as u8
            }),
        }
    }
}

/// The whole of it on a real device: the picture around the card is as it was,
/// its corners too, and the card is the same in every format a back buffer has.
/// `GLASS_OUT=<folder>` writes the pictures; `GLASS_DEBUG=1` asks the debug layer
/// (only for this test alone: it takes the devices of others down).
#[test]
fn the_card_is_glass_and_nothing_else_changes() {
    let debug = std::env::var_os("GLASS_DEBUG").is_some();
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: out pointers of ours.
    unsafe {
        if debug {
            let mut d: Option<ID3D12Debug> = None;
            D3D12GetDebugInterface(&mut d).expect("the debug layer is installed");
            d.unwrap().EnableDebugLayer();
        }
        if let Err(e) = D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device) {
            eprintln!("NOT RUN: no Direct3D 12 device here ({e})");
            return;
        }
    }
    let device = device.unwrap();
    for (height, what) in [(1080, "1080p"), (1440, "1440p"), (2160, "4K")] {
        let size = draw::size(&player(), height as f32 / 1080.0);
        for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT] {
            println!("MEASURED {what} {size:?} format {}: {} KB of video memory", format.0, video_memory(&device, size, format) >> 10);
        }
    }
    for scale in [1.0, 2.0] {
        let mut first: Option<Picture> = None;
        for (name, format, texel, hdr) in [
            ("sdr8", DXGI_FORMAT_R8G8B8A8_UNORM, Texel::Rgba8, None),
            ("bgra8", DXGI_FORMAT_B8G8R8A8_UNORM, Texel::Bgra8, None),
            ("sdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, None),
            ("hdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, Some(200.0)),
            ("float", DXGI_FORMAT_R16G16B16A16_FLOAT, Texel::Rgba16f, None),
        ] {
            let got = drawn(&device, scale, format, texel, hdr);
            if let Some(out) = std::env::var_os("GLASS_OUT") {
                write_bitmap(&got, &std::path::Path::new(&out).join(format!("glass-{name}-{scale}.bmp")));
            }
            check(&got, scale, name);
            match &first {
                None => first = Some(got),
                Some(first) => {
                    let worst = first.pixels.iter().zip(&got.pixels).flat_map(|(a, b)| (0..3).map(|n| a[n].abs_diff(b[n]))).max();
                    // (HDR10 mixes the corners' pixels in its own steps, and those are few.)
                    let far = first.pixels.iter().zip(&got.pixels).filter(|(a, b)| (0..3).any(|n| a[n].abs_diff(b[n]) > 6)).count();
                    assert!(far <= 200, "{name} at {scale}: {far} pixels differ, the most by {worst:?}");
                }
            }
        }
    }
    if debug {
        let queue: ID3D12InfoQueue = device.cast().unwrap();
        // SAFETY: plain queries; the message is read inside its buffer.
        unsafe {
            for i in 0..queue.GetNumStoredMessages() {
                let mut size = 0;
                let _ = queue.GetMessage(i, None, &mut size);
                let mut room = vec![0u64; size.div_ceil(8)];
                queue.GetMessage(i, Some(room.as_mut_ptr().cast()), &mut size).unwrap();
                let m = &*room.as_ptr().cast::<D3D12_MESSAGE>();
                let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
                println!("{:?}: {}", m.Severity, String::from_utf8_lossy(text));
                assert!(m.Severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0, "the debug layer is content");
            }
        }
    }
}

const MARGIN: u32 = 40;

fn check(got: &Picture, scale: f32, name: &str) {
    let of = scene(got.width, got.height);
    let [w, h] = draw::size(&player(), scale);
    let at = |p: &Picture, x: u32, y: u32| p.pixels[(y * p.width + x) as usize];
    let near = |a: [u8; 3], b: [u8; 3], by: u8| (0..3).all(|n| a[n].abs_diff(b[n]) <= by);
    for y in 0..got.height {
        for x in 0..got.width {
            if !(MARGIN..MARGIN + w).contains(&x) || !(MARGIN..MARGIN + h).contains(&y) {
                assert!(near(at(got, x, y), at(&of, x, y), 2), "{name}: outside, at ({x}, {y})");
            }
        }
    }
    let r = (CORNER_RADIUS * scale) as u32;
    if r >= 8 {
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| (x + MARGIN, y + MARGIN)) {
            assert!(near(at(got, x, y), at(&of, x, y), 2), "{name}: the corner at ({x}, {y}) is cut off");
        }
    }
    // The checkered ground behind is even grey now, and dark.
    let ground: Vec<u8> = (w * 5 / 10..w * 9 / 10).map(|x| at(got, MARGIN + x, MARGIN + h * 88 / 100)[1]).collect();
    let (least, most) = (*ground.iter().min().unwrap(), *ground.iter().max().unwrap());
    assert!(most - least < 25, "{name}: blurred: {least} to {most}");
    assert!(most < 110 && least > shade(0)[1], "{name}: darkened, not black: {least} to {most}");
    // The edge at the top is brighter than the glass under it.
    let bright = |y: u32| u32::from(at(got, MARGIN + w * 7 / 10, MARGIN + y)[0]);
    assert!(bright(0) > bright((6.0 * scale) as u32) + 30, "{name}: a bright edge");
    assert!(near(at(got, MARGIN + h / 2, MARGIN + h / 2), [190, 90, 40], 3), "{name}: the picture as it is");
}

/// A scene with the card on it, drawn on `device` twice over (as two frames are) and read back.
fn drawn(device: &ID3D12Device, scale: f32, format: DXGI_FORMAT, texel: Texel, hdr: Option<f32>) -> Picture {
    let panel = player();
    let size = draw::size(&panel, scale);
    let picture = scene(size[0] + 2 * MARGIN, size[1] + 2 * MARGIN);
    let (width, height) = (picture.width, picture.height);
    let pitch = (width * texel.bytes() as u32).next_multiple_of(256);
    let bytes = u64::from(pitch * height);
    let pass = Pass::new(device, format).unwrap();
    let textures = Textures::new(device, size, format).unwrap();
    let make = |heap, desc: D3D12_RESOURCE_DESC, state| {
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
        made.unwrap()
    };
    let buffer = |heap, size, state| {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        make(heap, desc, state)
    };
    let mapped = |b: &ID3D12Resource| {
        let mut data = std::ptr::null_mut();
        // SAFETY: a buffer the processor can reach, mapped whole.
        unsafe { b.Map(0, None, Some(&mut data)) }.unwrap();
        data.cast::<u8>()
    };
    let up = buffer(D3D12_HEAP_TYPE_UPLOAD, bytes, D3D12_RESOURCE_STATE_GENERIC_READ);
    let down = buffer(D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_STATE_COPY_DEST);
    let pixels = draw::raster_clear(&panel, scale);
    let content = buffer(D3D12_HEAP_TYPE_UPLOAD, size_of_val(&pixels[..]) as u64, D3D12_RESOURCE_STATE_GENERIC_READ);
    let mut target = descriptions([width, height], format)[0];
    target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    let back = make(D3D12_HEAP_TYPE_DEFAULT, target, D3D12_RESOURCE_STATE_COPY_DEST);
    let look = Look::new(size, [MARGIN; 2], scale, texel, hdr);
    // SAFETY: everything is ours, as large as what is written to it, and alive until the queue is done.
    unsafe {
        super::super::encode_with_pq(&picture, texel, hdr, mapped(&up), pitch as usize);
        std::ptr::copy_nonoverlapping(pixels.as_ptr().cast(), mapped(&content), size_of_val(&pixels[..]));
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
        let rows = |b: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(b),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: width, Height: height, Depth: 1, RowPitch: pitch },
                },
            },
        };
        let texture = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&back),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        for _ in 0..2 {
            list.CopyTextureRegion(&texture, 0, 0, 0, &rows(&up), None);
            draw_card(device, &list, &pass, &textures, &content, &back, &look);
        }
        list.ResourceBarrier(&[change(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        list.CopyTextureRegion(&rows(&down), 0, 0, 0, &texture, None);
        list.Close().expect("the list is as D3D12 wants it");
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        while fence.GetCompletedValue() < 1 {
            std::thread::yield_now();
        }
        device.GetDeviceRemovedReason().unwrap();
        let data = mapped(&down);
        let at = |x: u32, y: u32| data.add((y * pitch) as usize + x as usize * texel.bytes());
        let pixels = (0..width * height).map(|i| display(texel, hdr, at(i % width, i / width))).collect();
        Picture { width, height, pixels }
    }
}
