use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;

use super::super::{Art, Face, Form, Ink, Item, Picture, write_bitmap};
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
    let p = player();
    for scale in [0.5, 1.0, 4.0 / 3.0, 2.0, 4.0] {
        let look = Look::new(&p, [7, 9], scale, Texel::Rgb10a2, None);
        assert_eq!(look.size, draw::size(&p, scale).map(|v| v as f32));
        assert!(look.radius <= look.size[1] / 2.0 && look.edge_width >= 1.0, "{scale}");
        assert_eq!(look.kind, 0, "ten bits without HDR hold display values");
        assert_eq!(look.lens, [KNOB, PAUSE].map(|[x, y, r]| [x * scale, y * scale, r * scale, 0.0]));
    }
    let hdr = Look::new(&p, [0, 0], 1.0, Texel::Rgb10a2, Some(200.0));
    assert_eq!((hdr.kind, hdr.paper_white), (1, 200.0));
    assert_eq!(Look::new(&p, [0, 0], 1.0, Texel::Rgba16f, None).kind, 2);
    assert!(SOURCE.contains(&format!("float4 lens[{LENSES}];")));
    let none = Look::new(&Panel::new(300.0, 96.0), [0, 0], 1.0, Texel::Rgba8, None);
    assert_eq!(none.lens, [[0.0; 4]; LENSES]);
}

const SIZE: [f32; 2] = [300.0, 156.0];
/// The middle and the radius of the two lenses.
const KNOB: [f32; 3] = [98.25, 82.5, 8.25];
const PAUSE: [f32; 3] = [150.0, 122.25, 24.0];

/// The player's card, as a plugin draws it.
fn player() -> Panel {
    let mut p = Panel::new(SIZE[0], SIZE[1]);
    p.glass = true;
    let white = |much| (Ink::White, much);
    let round = |p: &mut Panel, at, form, much| p.items.push(Item::Round { at, radius: if form == Form::Box { 2.25 } else { 1.2 }, form, paint: white(much) });
    let lens = |[x, y, r]: [f32; 3], much| Item::Lens { at: [x - r, y - r, x + r, y + r], paint: white(much) };
    let art = Art::made(96, 96, [190, 90, 40], |_| 255);
    p.items.push(Item::Art { at: [15.75, 15.75, 60.75, 60.75], art, look: 0.5, round: 8.25 });
    p.text(72.75, 28.25, "A song", Face::Strong, 17.25, Ink::White);
    p.text(72.75, 49.25, "Somebody", Face::Body, 14.25, Ink::Silver);
    for (x, high) in [(262.125, 6.0), (267.375, 13.5), (272.625, 24.0), (277.875, 13.5), (283.125, 6.0)] {
        round(&mut p, [x - 1.125, 38.25 - high / 2.0, x + 1.125, 38.25 + high / 2.0], Form::Box, 1.0);
    }
    p.text(17.75, 82.5, "1:07", Face::Body, 12.75, Ink::Silver);
    p.right(282.25, 82.5, "4:12", Face::Body, 12.75, Ink::Silver);
    round(&mut p, [52.0, 80.25, KNOB[0] - KNOB[2], 84.75], Form::Box, 1.0);
    round(&mut p, [KNOB[0] + KNOB[2], 80.25, 248.0, 84.75], Form::Box, 0.3);
    p.items.push(lens(KNOB, 1.0));
    p.items.push(lens(PAUSE, 0.12));
    for x in [143.25, 152.25] {
        round(&mut p, [x, 114.75, x + 4.5, 129.75], Form::Box, 1.0);
    }
    for (x, form) in [(93.75, Form::Left), (104.25, Form::Left), (186.75, Form::Right), (197.25, Form::Right)] {
        round(&mut p, [x, 116.25, x + 9.0, 128.25], form, 1.0);
    }
    p
}

/// The same while it is paused: the bars of its sound wave are low, and there is a triangle on the lens.
fn paused() -> Panel {
    let mut p = player();
    for item in &mut p.items {
        if let Item::Art { art, .. } = item {
            *art = cover();
        }
        if let Item::Round { at, form, .. } = item {
            if at[0] > 255.0 {
                (at[1], at[3]) = (35.25, 41.25);
            } else if at[0] == 143.25 {
                (*at, *form) = ([144.0, 113.25, 159.0, 131.25], Form::Right);
            } else if at[0] == 152.25 {
                *at = [151.0, 121.0, 152.0, 122.0];
            }
        }
    }
    p
}

#[test]
fn what_is_on_the_panel_is_told_from_what_is_not() {
    let mut p = player();
    let clear = draw::raster_clear(&p, 1.0);
    assert_eq!(clear.len(), 300 * 156);
    // (An art's own colours are kept a little coarser.)
    let [r, g, b, cover] = clear[40 * 300 + 40];
    assert!(r.abs_diff(190) < 4 && g.abs_diff(90) < 4 && b.abs_diff(40) < 4 && cover == 255, "the picture covers");
    assert_eq!(clear[16 * 300 + 16][3], 0, "its corner is cut");
    assert_eq!(clear[150 * 300 + 40], [0; 4], "nothing there");
    assert_eq!(clear[82 * 300 + 98], [0; 4], "the knob is left to the shader");
    assert!(draw::raster(&p, 1.0).pixels[82 * 300 + 98].iter().all(|c| *c > 200), "but not on the plain panel");
    // Over the ground of the plain panel it is the plain panel.
    p.items.retain(|i| !matches!(i, Item::Lens { .. }));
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
pub(in super::super) fn scene(width: u32, height: u32) -> Picture {
    let pixels = (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            match (x * 12 / width, y * 6 / height) {
                (_, 0..=1) => [150, 205, 255],
                (a, 2..=3) if a % 3 == 0 => [250, 60, 150],
                (a, 2..=3) if a % 3 == 1 => [255, 240, 200],
                (_, 2..=3) => [20, 90, 60],
                _ if (x / (height / 59) + y / (height / 59)) % 2 == 0 => [230, 230, 230],
                _ => [25, 25, 30],
            }
        })
        .collect();
    Picture { width, height, pixels }
}

/// A picture with fine lines and soft light, larger than its place on the card by far, as the user's is.
fn cover() -> Art {
    const SIDE: u32 = 700;
    let pixels = (0..SIDE * SIDE).map(|i| {
        let (x, y) = ((i % SIDE) as f32 / SIDE as f32 - 0.5, (i / SIDE) as f32 / SIDE as f32 - 0.5);
        let (away, turn) = (x.hypot(y), y.atan2(x));
        let ring = (0.32 - away).min(away - 0.05) * SIDE as f32;
        let groove = 0.75 + 0.25 * (away * 260.0).sin() + 0.5 * (turn * 2.0 + 0.8).cos().max(0.0).powi(6);
        let ground = [200.0 - 160.0 * y, 90.0 + 90.0 * x, 120.0 + 160.0 * y];
        let disc = [40.0 * groove, 38.0 * groove, 52.0 * groove];
        std::array::from_fn(|n| (ground[n] + (disc[n] - ground[n]) * (ring + 0.5).clamp(0.0, 1.0)) as u8)
    });
    Art::of(pixels.collect(), SIDE)
}

/// An evening road: a sky, a low sun, hills, a road with its lines, lamps and their light.
/// Its own edges are smooth, so that a hard one in the picture is the card's.
pub(in super::super) fn view(width: u32, height: u32) -> Picture {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|n| a[n] + (b[n] - a[n]) * t.clamp(0.0, 1.0)) };
    let soft = |v: f32| (v * height as f32 + 0.5).clamp(0.0, 1.0);
    let colour = |x: f32, y: f32| {
        let mut c = mix([70.0, 105.0, 165.0], [255.0, 190.0, 130.0], y / 0.45);
        let sun = (x - 1.0).hypot(y - 0.33);
        c = mix(c, [255.0, 244.0, 215.0], soft(0.06 - sun) + 0.6 * (-sun * 7.0).exp());
        let hill = 0.40 + 0.05 * (x * 5.0).sin() + 0.02 * (x * 13.0 + 1.0).sin();
        c = mix(c, [58.0, 52.0, 74.0], soft(y - hill));
        let ground = 0.50 + 0.012 * (x * 21.0).sin();
        c = mix(c, mix([96.0, 92.0, 58.0], [44.0, 48.0, 34.0], (y - 0.5) * 2.0), soft(y - ground));
        // The road, wider the nearer it is.
        let far = (y - 0.5).max(0.0);
        let side = (x - 0.80 - 0.1 * far) / (0.03 + far * 1.5);
        c = mix(c, mix([84.0, 82.0, 88.0], [52.0, 52.0, 58.0], far * 2.0), soft((1.0 - side.abs()) * (0.03 + far)) * soft(y - 0.505));
        let line = (0.035 - (side.abs() - 0.88).abs()).max(if (1.0 / (far + 0.06)).fract() > 0.45 { 0.03 - side.abs() } else { -1.0 });
        c = mix(c, [235.0, 225.0, 190.0], soft(line * (0.03 + far)) * soft(y - 0.52));
        for (lamp, tall) in [(0.18, 0.12), (0.42, 0.20), (1.36, 0.16), (1.55, 0.08)] {
            c = mix(c, [32.0, 30.0, 36.0], soft(0.004 - (x - lamp as f32).abs()) * soft(y - tall) * soft(0.62 - y));
            let away = (x - lamp).hypot(y - tall);
            c = mix(c, [255.0, 236.0, 190.0], soft(0.014 - away) + 0.5 * (-away * 22.0).exp());
        }
        c
    };
    let pixels = (0..width * height)
        .map(|i| {
            let mut sum = [0.0; 3];
            for s in 0..16 {
                let (x, y) = ((i % width) as f32 + (s % 4) as f32 / 4.0 + 0.125, (i / width) as f32 + (s / 4) as f32 / 4.0 + 0.125);
                let c = colour(x / height as f32, y / height as f32);
                sum = std::array::from_fn(|n| sum[n] + c[n] / 16.0);
            }
            sum.map(|v| v.round() as u8)
        })
        .collect();
    Picture { width, height, pixels }
}

/// The colour of a texel, back/// The colour of a texel, back as a display value (HDR10 at `white` nits).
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
    let (picture, start) = (cover(), std::time::Instant::now());
    picture.finely([60, 60], 0.5);
    println!("MEASURED {picture:?} made small once: {:?}", start.elapsed());
    for (height, what) in [(1080, "1080p"), (1440, "1440p"), (2160, "4K")] {
        let size = draw::size(&player(), height as f32 / 1080.0);
        // The second time, as each second in the game: the letters are kept from the first.
        content_of(&player(), height as f32 / 1080.0);
        let start = std::time::Instant::now();
        let pixels = content_of(&player(), height as f32 / 1080.0);
        println!("MEASURED {what}: {} KB in the PC's memory, drawn in {:?}", size_of_val(&pixels[..]) >> 10, start.elapsed());
        for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT] {
            println!("MEASURED {what} {size:?} format {}: {} KB of video memory", format.0, video_memory(&device, size, format) >> 10);
        }
    }
    for scale in [1.0, 4.0 / 3.0, 2.0] {
        let mut first: Option<Picture> = None;
        for (name, format, texel, hdr) in [
            ("sdr8", DXGI_FORMAT_R8G8B8A8_UNORM, Texel::Rgba8, None),
            ("bgra8", DXGI_FORMAT_B8G8R8A8_UNORM, Texel::Bgra8, None),
            ("sdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, None),
            ("hdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, Some(200.0)),
            ("float", DXGI_FORMAT_R16G16B16A16_FLOAT, Texel::Rgba16f, None),
        ] {
            let size = draw::size(&player(), scale).map(|v| v + 2 * MARGIN);
            let got = drawn(&device, &player(), &scene(size[0], size[1]), scale, format, texel, hdr);
            if let Some(out) = std::env::var_os("GLASS_OUT") {
                let out = std::path::Path::new(&out);
                write_bitmap(&got, &out.join(format!("glass-{name}-{scale:.2}.bmp")));
                let got = drawn(&device, &paused(), &view(size[0], size[1]), scale, format, texel, hdr);
                write_bitmap(&got, &out.join(format!("view-{name}-{scale:.2}.bmp")));
                write_bitmap(&draw::raster(&player(), scale), &out.join(format!("plain-{scale:.2}.bmp")));
            }
            check(&got, scale, name);
            match &first {
                None => first = Some(got),
                Some(first) => {
                    let by: Vec<u8> = first.pixels.iter().zip(&got.pixels).flat_map(|(a, b)| (0..3).map(|n| a[n].abs_diff(b[n]))).collect();
                    let worst = by.iter().copied().max().unwrap();
                    let mean = by.iter().map(|v| f64::from(*v)).sum::<f64>() / by.len() as f64;
                    println!("{name} at {scale}: the most by {worst}, {mean:.2} on the whole");
                    // Between two pixels the card mixes what the back buffer holds, and that is not
                    // light in even steps in HDR: over the hard black and white squares it shows a little.
                    let even = hdr.is_none() && texel != Texel::Rgba16f;
                    assert!(if even { worst <= 6 } else { worst <= 48 && mean < 4.0 }, "{name} at {scale}: {worst}, {mean}");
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
    // (Of the panel, in lengths.)
    let on = |x: f32, y: f32| at(got, MARGIN + (x * scale) as u32, MARGIN + (y * scale) as u32);
    let light = |c: [u8; 3]| c.iter().map(|v| u32::from(*v)).sum::<u32>() / 3;
    // It is clear: the checkered ground behind is still to be seen, but darker.
    let ground: Vec<u32> = (0..60).map(|x| light(on(216.0 + x as f32 / 2.0, 116.0))).collect();
    let (least, most) = (*ground.iter().min().unwrap(), *ground.iter().max().unwrap());
    assert!(most > least + 30, "{name}: seen through: {least} to {most}");
    assert!(most < 185, "{name}: darkened: {least} to {most}");
    // Glossy at the top and the bottom, less so at the sides.
    let edge = [light(on(200.0, 0.0)), light(on(200.0, 155.8))];
    assert!(edge.iter().all(|e| *e > 180), "{name}: a bright edge: {edge:?}");
    // The rainbow: in the grey ground colours come up near the bottom edge, and not further in.
    let colour = |c: [u8; 3]| c.iter().max().unwrap() - c.iter().min().unwrap();
    let most_of = |y: f32| (0..90).map(|x| colour(on(40.0 + x as f32 / 2.0, y))).max().unwrap();
    assert!(most_of(148.0) > most_of(121.5) + 10, "{name}: {} {}", most_of(148.0), most_of(121.5));
    assert!(near(on(38.0, 38.0), [190, 90, 40], 3), "{name}: the picture as it is");
    assert!(light(on(146.0, 122.0)) > 220 && light(on(272.0, 38.0)) > 220, "{name}: the marks");
    // The rim of the lens behind pause, at its top.
    assert!(light(on(150.0, 98.4)) > light(on(150.0, 104.0)) + 40, "{name}: the lens's rim");
}

/// `picture` with the card on it, drawn on `device` twice over (as two frames are) and read back.
fn drawn(device: &ID3D12Device, panel: &Panel, picture: &Picture, scale: f32, format: DXGI_FORMAT, texel: Texel, hdr: Option<f32>) -> Picture {
    let pass = Pass::new(device, format, windows::core::s!("card")).unwrap();
    let look = Look::new(panel, [MARGIN; 2], scale, texel, hdr);
    run(device, &pass, &look, &content_of(panel, scale), picture, format, texel, hdr)
}

/// `picture` with what `pass` draws of `pixels` on it. `hdr` is the white of the picture.
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn run(device: &ID3D12Device, pass: &Pass, look: &Look, pixels: &[u8], picture: &Picture, format: DXGI_FORMAT, texel: Texel, hdr: Option<f32>) -> Picture {
    let size = look.size.map(|v| v as u32);
    let (width, height) = (picture.width, picture.height);
    let pitch = (width * texel.bytes() as u32).next_multiple_of(256);
    let bytes = u64::from(pitch * height);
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
    let content = buffer(D3D12_HEAP_TYPE_UPLOAD, pixels.len() as u64, D3D12_RESOURCE_STATE_GENERIC_READ);
    let mut target = description([width, height], format);
    target.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    let back = make(D3D12_HEAP_TYPE_DEFAULT, target, D3D12_RESOURCE_STATE_COPY_DEST);
    // SAFETY: everything is ours, as large as what is written to it, and alive until the queue is done.
    unsafe {
        super::super::encode_with_pq(picture, texel, hdr, mapped(&up), pitch as usize);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), mapped(&content), pixels.len());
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
        // `GLASS_TIMES=<n>` draws it so many times over, for a look at how long the card takes.
        let times = std::env::var("GLASS_TIMES").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
        for _ in 0..times {
            list.CopyTextureRegion(&texture, 0, 0, 0, &rows(&up), None);
            draw_card(device, &list, pass, &textures, &content, &back, look);
        }
        list.ResourceBarrier(&[change(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        list.CopyTextureRegion(&rows(&down), 0, 0, 0, &texture, None);
        list.Close().expect("the list is as D3D12 wants it");
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let start = std::time::Instant::now();
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        while fence.GetCompletedValue() < 1 {
            std::thread::yield_now();
        }
        if times > 2 {
            println!("MEASURED {size:?} format {}: {:?} of the card's time for each draw", format.0, start.elapsed() / times);
        }
        device.GetDeviceRemovedReason().unwrap();
        let data = mapped(&down);
        let at = |x: u32, y: u32| data.add((y * pitch) as usize + x as usize * texel.bytes());
        let pixels = (0..width * height).map(|i| display(texel, hdr, at(i % width, i / width))).collect();
        Picture { width, height, pixels }
    }
}
