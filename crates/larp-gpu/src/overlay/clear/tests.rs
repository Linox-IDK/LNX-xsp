use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;

use super::super::glass::tests::{run, scene, view};
use super::super::{Face, Ink, Item, Picture, write_bitmap};
use super::*;

/// A round dial with a shade under it, marks, a pointer and a number.
fn dial() -> Panel {
    let mut p = Panel::new(400.0, 394.0);
    let around = |r: f32| [200.0 - r, 196.0 - r, 200.0 + r, 196.0 + r];
    p.items.push(Item::Soft { at: around(158.0), soft: 16.0, paint: (Ink::Rgb([8, 8, 14]), 0.59) });
    p.items.push(Item::Shadow { by: [2.0, 3.0], soft: 3.0, much: 0.55 });
    let on = |turn: f32, r: f32| [200.0 + r * turn.cos(), 196.0 + r * turn.sin()];
    let ring = |from: f32, to: f32, r0: f32, r1: f32| -> Vec<[f32; 2]> {
        let turn = |n: i32| from + (to - from) * n as f32 / 80.0;
        (0..=80).map(|n| on(turn(n), r1)).chain((0..=80).rev().map(|n| on(turn(n), r0))).collect()
    };
    p.items.push(Item::Shape { corners: ring(2.3, 5.0, 138.0, 150.0), paint: (Ink::Rgb([248, 248, 250]), 0.92) });
    p.items.push(Item::Shape { corners: ring(5.0, 6.1, 143.0, 151.0), paint: (Ink::Rgb([232, 45, 98]), 1.0) });
    for n in 0..46 {
        let turn = 2.3 + 3.8 * n as f32 / 45.0;
        p.items.push(Item::Shape { corners: ring(turn, turn + 0.01, 121.0, 133.0), paint: (Ink::White, 0.8) });
    }
    p.middle(200.0, 182.0, "3", Face::Dial, 40.0, Ink::White);
    p.right(356.0, 290.0, "074", Face::Dial, 90.0, Ink::White);
    p
}

fn device() -> Option<ID3D12Device> {
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: an out pointer of ours.
    match unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device) } {
        Ok(()) => device,
        Err(e) => {
            eprintln!("NOT RUN: no Direct3D 12 device here ({e})");
            None
        }
    }
}

const MARGIN: u32 = 24;

/// `under` with `pixels` on it, put together here.
fn composed(under: &Picture, [w, h]: [u32; 2], pixels: &[[u8; 4]]) -> Picture {
    let mut out = Picture { width: under.width, height: under.height, pixels: under.pixels.clone() };
    for (i, over) in pixels.iter().enumerate() {
        let (x, y) = (MARGIN + i as u32 % w, MARGIN + i as u32 / w);
        let to = &mut out.pixels[(y * under.width + x) as usize];
        let [r, g, b, _] = draw::laid([to[0], to[1], to[2], 255], *over);
        *to = [r, g, b];
    }
    assert_eq!(pixels.len() as u32, w * h);
    out
}

/// On a real device, over every format a back buffer has: what is not covered
/// is as it was, and the rest is as mixed on the processor.
/// `CLEAR_OUT=<folder>` writes the pictures. `GLASS_TIMES=<n>` says how long the card takes.
#[test]
fn the_card_lays_it_on_as_the_processor_does() {
    let Some(device) = device() else { return };
    let panel = dial();
    for scale in [1.0, 4.0 / 3.0, 2.0] {
        let size = draw::size(&panel, scale);
        let pixels = draw::raster_see_through(&panel, scale);
        for (name, format, texel, hdr) in [
            ("sdr8", DXGI_FORMAT_R8G8B8A8_UNORM, Texel::Rgba8, None),
            ("bgra8", DXGI_FORMAT_B8G8R8A8_UNORM, Texel::Bgra8, None),
            ("sdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, None),
            ("hdr10", DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2, Some(200.0)),
            ("float", DXGI_FORMAT_R16G16B16A16_FLOAT, Texel::Rgba16f, None),
        ] {
            let pass = Pass::new(&device, format, windows::core::s!("see_through")).unwrap();
            let look = Look::see_through(size, [MARGIN; 2], texel, hdr);
            for (what, under) in [("scene", scene(size[0] + 2 * MARGIN, size[1] + 2 * MARGIN)), ("view", view(size[0] + 2 * MARGIN, size[1] + 2 * MARGIN))] {
                let got = run(&device, &pass, &look, pixels.as_flattened(), &under, format, texel, hdr);
                let want = composed(&under, size, &pixels);
                if let Some(out) = std::env::var_os("CLEAR_OUT") {
                    write_bitmap(&got, &std::path::Path::new(&out).join(format!("clear-{what}-{name}-{scale:.2}.bmp")));
                }
                let (mut most, mut sum) = ([0u8; 2], 0u64);
                for (i, (got, want)) in got.pixels.iter().zip(&want.pixels).enumerate() {
                    let (x, y) = (i as u32 % under.width, i as u32 / under.width);
                    let on = |at: u32, len: u32| (MARGIN..MARGIN + len).contains(&at);
                    let cover = if on(x, size[0]) && on(y, size[1]) { pixels[((y - MARGIN) * size[0] + x - MARGIN) as usize][3] } else { 0 };
                    let by = (0..3).map(|n| got[n].abs_diff(want[n])).max().unwrap();
                    sum += u64::from(by);
                    most[usize::from(cover > 0)] = most[usize::from(cover > 0)].max(by);
                }
                let mean = sum as f64 / got.pixels.len() as f64;
                println!("{what} {name} at {scale:.2}: off by {} where nothing is, by {} on it, {mean:.3} on the whole", most[0], most[1]);
                assert!(most[0] <= 2, "{name}: the title's picture is left alone: {}", most[0]);
                // (In HDR10 a mark's edge is mixed in the back buffer's own primaries.)
                let bound = if hdr.is_some() { 14 } else { 2 };
                assert!(most[1] <= bound && mean < 1.0, "{name} at {scale}: {most:?}, {mean}");
            }
        }
    }
}

/// A sky brighter than the panels' white stays so under the edge of a shade.
#[test]
fn what_is_brighter_than_white_is_not_cut_off() {
    let Some(device) = device() else { return };
    let mut panel = Panel::new(200.0, 200.0);
    panel.items.push(Item::Soft { at: [30.0, 30.0, 170.0, 170.0], soft: 10.0, paint: (Ink::Rgb([0; 3]), 0.5) });
    let (size, pixels) = (draw::size(&panel, 1.0), draw::raster_see_through(&panel, 1.0));
    let under = scene(size[0] + 2 * MARGIN, size[1] + 2 * MARGIN);
    let (format, texel) = (DXGI_FORMAT_R10G10B10A2_UNORM, Texel::Rgb10a2);
    let pass = Pass::new(&device, format, windows::core::s!("see_through")).unwrap();
    // The picture's white is 1000 nits, the panels' 200.
    let look = Look::see_through(size, [MARGIN; 2], texel, Some(200.0));
    let got = run(&device, &pass, &look, pixels.as_flattened(), &under, format, texel, Some(1000.0));
    let want = composed(&under, size, &pixels);
    let most = got.pixels.iter().zip(&want.pixels).flat_map(|(a, b)| (0..3).map(|n| a[n].abs_diff(b[n]))).max().unwrap();
    assert!(most <= 6, "{most}");
}

#[test]
fn what_it_costs() {
    let panel = dial();
    for (height, what) in [(1080, "1080p"), (1440, "1440p"), (2160, "4K")] {
        let scale = super::super::low_scale(height);
        // The second time: the letters are kept from the first.
        draw::raster_see_through(&panel, scale);
        let began = std::time::Instant::now();
        let pixels = draw::raster_see_through(&panel, scale);
        println!("MEASURED {what} {:?}: {} KB in the PC's memory, drawn in {:?}", draw::size(&panel, scale), pixels.as_flattened().len() >> 10, began.elapsed());
        if let Some(device) = device() {
            for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT] {
                println!("MEASURED {what} format {}: {} KB of video memory", format.0, video_memory(&device, draw::size(&panel, scale), format) >> 10);
            }
        }
    }
}

/// The pixels come from the other thread, once for each panel; an older one's until the last one asked for is made.
#[test]
fn pixels_are_made_on_the_side() {
    let panel = |width: f32| {
        let mut p = Panel::new(width, 10.0);
        p.fill([0.0, 0.0, width, 10.0], Ink::Rgb([9, 8, 7]));
        Some(p)
    };
    let one = 1.0f32.to_bits();
    let wait = |key: Key, width: f32| {
        for _ in 0..500 {
            if let Some((made, size, pixels)) = Work::take(key, || panel(width))
                && made == key
            {
                return Some((size, pixels));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    };
    assert!(Work::take((1, one), || panel(20.0)).is_none(), "nobody waits for it");
    let (size, pixels) = wait((1, one), 20.0).expect("made");
    assert_eq!((size, pixels.len(), pixels[0]), ([20, 10], 200, [9, 8, 7, 255]));
    // A new panel at every look, faster than they are taken: older ones still come out.
    let mut seen = 0;
    for n in 4..40 {
        std::thread::sleep(Duration::from_millis(10));
        seen += u32::from(Work::take((n, one), || panel(20.0)).is_some_and(|m| m.0.0 < n));
    }
    assert!(seen > 0, "a panel that always changes is still shown");
    // Another scale: what was made at the old one is not handed out.
    let (size, _) = wait((3, 2.0f32.to_bits()), 30.0).expect("made");
    assert_eq!(size, [60, 20]);
    assert!(Work::take((3, one), || None).is_none(), "gone before it was asked for: nothing");
    Work::forget();
    assert!(Work::lock().made.is_none() && Work::lock().asked.is_none());
}
