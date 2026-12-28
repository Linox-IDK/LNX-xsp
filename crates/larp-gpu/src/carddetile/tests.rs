use super::*;
use larp_formats::texture::{Desc, Swizzle};

fn layout(swizzle: Swizzle, width: u32, height: u32, depth: u32, mips: u32, element_bytes: u32) -> Layout {
    Layout::new(&Desc { dimension: Dimension::Tex2d, width, height, depth, mips, element_bytes, block: 4, samples: 1, swizzle }).unwrap()
}

const MODES: [Swizzle; 4] = [Swizzle::SW_4KB_S, Swizzle::SW_4KB_D, Swizzle::SW_64KB_S, Swizzle::SW_64KB_D];

/// What the shader works out, in its own steps.
fn source(rule: &Rule, x: u32, y: u32) -> u64 {
    let spread = |at: u32, values: &[u32]| (0..8).map(|b| ((at >> b) & 1) * values[b]).sum::<u32>();
    let block = (y >> rule[5]) * rule[7] + (x >> rule[4]);
    u64::from((block << rule[6]) + spread(x, &rule[8..16]) + spread(y, &rule[16..24]))
}

#[test]
fn every_element_is_found_where_the_layout_has_it() {
    let mut levels = 0;
    for swizzle in MODES {
        for element in [8, 16] {
            // Square, wide, narrow, odd sizes, an array, one level alone.
            for (w, h, depth, mips) in [(2048, 2048, 1, 12), (4096, 512, 1, 13), (256, 2048, 1, 12), (1500, 1004, 1, 11), (1024, 1024, 3, 11), (1024, 768, 1, 1)] {
                let l = layout(swizzle, w, h, depth, mips, element);
                for mip in 0..mips {
                    let Some(r) = rule(&l, mip, 0) else { continue };
                    levels += 1;
                    let m = l.mips[mip as usize];
                    assert_eq!((r[0], r[1], r[3]), (m.width, m.height, element));
                    for slice in 0..depth {
                        let start = l.offset(mip, 0, 0, slice).unwrap();
                        for y in 0..m.height {
                            for x in 0..m.width {
                                assert_eq!(source(&r, x, y), l.offset(mip, x, y, slice).unwrap() - start, "{swizzle:?} {element} {w}x{h} mip {mip} at {x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(levels > 100, "{levels} levels looked at");
}

#[test]
fn what_the_shader_cannot_do_stays_with_the_cpu() {
    let big = |s| layout(s, 1024, 1024, 1, 11, 16);
    assert!(rule(&big(Swizzle::SW_64KB_S), 0, 4096).is_some());
    // Linear, and a mode that depends on the console's pipes.
    assert!(rule(&big(Swizzle::LINEAR), 0, 4096).is_none());
    assert!(rule(&big(Swizzle::SW_64KB_S_X), 0, 4096).is_none());
    // Small, in the tail, not there.
    assert!(rule(&big(Swizzle::SW_64KB_S), 3, 4096).is_none());
    assert!(rule(&big(Swizzle::SW_64KB_S), 9, 4096).is_none());
    assert!(rule(&big(Swizzle::SW_64KB_S), 11, 4096).is_none());
    // Not block-compressed, and a volume.
    let mut d = big(Swizzle::SW_64KB_S).desc;
    (d.block, d.element_bytes) = (1, 4);
    assert!(rule(&Layout::new(&d).unwrap(), 0, 4096).is_none());
    let volume = Desc { dimension: Dimension::Tex3d, depth: 64, mips: 1, ..big(Swizzle::SW_64KB_S).desc };
    assert!(rule(&Layout::new(&volume).unwrap(), 0, 4096).is_none());
}

#[test]
fn a_piece_is_a_whole_level_the_host_sees_alike() {
    let l = layout(Swizzle::SW_64KB_S, 1024, 512, 3, 5, 16);
    let of = |rows, row_bytes, bytes| {
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 7,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { RowPitch: 4096, Depth: 1, ..Default::default() },
        };
        piece(&l, (1, 2), 11, footprint, (rows, row_bytes, bytes))
    };
    // Level 1 is 512 x 256 texels: 128 x 64 blocks.
    let (p, tiled) = of(64, 2048, 64 * 4096).unwrap();
    assert_eq!((p.subresource, p.bytes, p.rule[2]), (11, 64 * 4096, 4096));
    let start = l.offset(1, 0, 0, 2).unwrap();
    assert_eq!(tiled.start, start);
    // To the end of its last block, inside its slice.
    let last = (0..64).flat_map(|y| (0..128).map(move |x| (x, y))).map(|(x, y)| l.offset(1, x, y, 2).unwrap()).max().unwrap();
    assert!((last + 16..=3 * l.slice_size).contains(&tiled.end), "{tiled:?}, the last element at {last:#x}");
    // Another number of rows or of bytes a row, or more than the scratch holds.
    assert!(of(63, 2048, 64 * 4096).is_none());
    assert!(of(64, 1024, 64 * 4096).is_none());
    assert!(of(64, 2048, SCRATCH + 1).is_none());
}

#[test]
fn pieces_of_a_turn_lie_side_by_side_and_fit() {
    assert_eq!(turns(&[], 4096), []);
    assert_eq!(turns(&[1000, 512, 100], 4096), [(0, 0), (0, 1024), (0, 1536)]);
    // A full buffer is followed by another turn, from its start.
    assert_eq!(turns(&[4096, 1, 4000, 96], 4096), [(0, 0), (1, 0), (2, 0), (3, 0)]);
    assert_eq!(turns(&[2048, 2048, 1], 4096), [(0, 0), (0, 2048), (1, 0)]);
}

/// The shader and the recording on a real device (Windows' own software one if
/// there is no card): the rows of every level against the CPU's, more than one
/// buffer of them, so that turns follow each other in one list.
#[test]
fn the_card_and_the_cpu_agree() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::core::Interface;

    let mut device: Option<ID3D12Device> = None;
    // SAFETY: an out pointer of ours.
    if let Err(e) = unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device) } {
        eprintln!("NOT RUN: no Direct3D 12 device here ({e})");
        return;
    }
    let device = device.unwrap();
    let buffer = |heap, size, flags, state| {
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
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
        made.unwrap()
    };
    let scratch = buffer(D3D12_HEAP_TYPE_DEFAULT, SCRATCH, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
    let pass = Pass::new(&device, scratch).unwrap();

    // Every level the card takes, of textures whose bytes are all different.
    let (mut tiled, mut pieces, mut want) = (Vec::new(), Vec::new(), Vec::new());
    for (i, swizzle) in MODES.into_iter().enumerate() {
        for (element, w, h, depth) in [(16, 2048, 2048, 1), (8, 2048, 1024, 1), (16, 1500, 1004, 2), (8, 512, 4096, 1)] {
            let l = layout(swizzle, w, h, depth, 9, element);
            let bytes: Vec<u8> = (0..l.size as u32 / 4).flat_map(|n| (n.wrapping_mul(0x9e37_79b1) ^ (i as u32 + element)).to_le_bytes()).collect();
            for mip in 0..9 {
                let m = l.mips[mip as usize];
                let pitch = (m.width * element).next_multiple_of(256);
                let Some(rule) = rule(&l, mip, pitch) else { continue };
                for slice in 0..depth {
                    let size = (pitch * m.height) as usize;
                    let mut rows = vec![0u8; size];
                    l.detile(&bytes, mip, slice, &mut rows, pitch as usize, size).unwrap();
                    let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { RowPitch: pitch, Height: m.height, Depth: 1, ..Default::default() },
                    };
                    let at = tiled.len() as u64;
                    let start = l.offset(mip, 0, 0, slice).unwrap() as usize;
                    tiled.extend_from_slice(&bytes[start..start + (m.pitch * m.rows * element) as usize]);
                    pieces.push(Piece { subresource: 0, tiled: at, footprint, bytes: rows.len() as u64, rule });
                    want.push((m.width * element, rows));
                }
            }
        }
    }
    assert!(tiled.len() as u64 > 2 * SCRATCH, "several turns");

    let size: u64 = pieces.iter().map(|p| p.bytes).sum();
    let from = buffer(D3D12_HEAP_TYPE_UPLOAD, tiled.len() as u64, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    let back = buffer(D3D12_HEAP_TYPE_READBACK, size, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    // SAFETY: our own objects, alive to the end; the copies inside them; read
    // once the queue is done.
    let got = unsafe {
        let mut p = std::ptr::null_mut();
        from.Map(0, None, Some(&mut p)).unwrap();
        std::ptr::copy_nonoverlapping(tiled.as_ptr(), p.cast(), tiled.len());
        from.Unmap(0, None);
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).unwrap();
        let memory: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memory, None).unwrap();
        let all: Vec<_> = pieces.iter().map(|p| (&from, p)).collect();
        let mut work = Work::with(&pass, &all);
        assert!(work.pieces.last().unwrap().2 >= 2, "several turns");
        let mut at = 0;
        for piece in &pieces {
            let (rows, footprint) = work.next(&list).unwrap();
            list.CopyBufferRegion(&back, at, rows, footprint.Offset, piece.bytes);
            at += piece.bytes;
        }
        assert!(work.next(&list).is_none());
        work.end(&list);
        list.Close().unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        assert_eq!(WaitForSingleObject(event, 60_000).0, 0, "the device did not finish");
        CloseHandle(event).unwrap();
        device.GetDeviceRemovedReason().unwrap();
        back.Map(0, None, Some(&mut p)).unwrap();
        std::slice::from_raw_parts(p.cast::<u8>(), size as usize).to_vec()
    };
    let mut at = 0;
    for (n, (piece, (row, rows))) in pieces.iter().zip(&want).enumerate() {
        // (What pads a row is nobody's.)
        for y in 0..piece.rule[1] as usize {
            let r = y * piece.rule[2] as usize..y * piece.rule[2] as usize + *row as usize;
            assert!(got[at + r.start..at + r.end] == rows[r], "piece {n} ({:?}), row {y}", &piece.rule[..8]);
        }
        at += rows.len();
    }
    eprintln!("compared {} levels, {} MB, in {} turns", pieces.len(), size >> 20, turns(&pieces.iter().map(|p| p.bytes).collect::<Vec<_>>(), SCRATCH).last().unwrap().0 + 1);
}
