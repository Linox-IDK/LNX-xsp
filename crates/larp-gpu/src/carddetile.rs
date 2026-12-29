//! Streamed textures put in rows by the card (`LNX_CARD_DETILE=1`, off by
//! default).
//!
//! The title's textures lie in memory in the console's order: blocks, and in
//! them the bits of x and y mixed (`larp_formats::texture`). A host texture
//! takes rows, so each streamed level is put in rows before it is copied:
//! by the CPU, into upload memory (`crate::mips`). With this on, the large
//! block-compressed levels go into upload memory as they are, one plain copy,
//! and a small compute shader puts them in rows.
//!
//! The idea is the Vodka port's (its GPU detiling); the code is not. There
//! the workers that read take pieces of several scratch buffers, which are
//! held until the frames using them are done, and fall back to the CPU when
//! none is free. Here nothing is taken until the copies are recorded: they
//! all go on the graphics queue, in one list a submission, so one scratch
//! buffer serves every list, filled and emptied in turns ([`turns`]), and the
//! barriers between the turns are all the waiting there is.
//!
//! **The address.** For the modes without pipe or bank XOR, the place of an
//! element is the sum of a part that depends on x and one that depends on y;
//! inside a block each bit of x or y adds a value of its own. So 8 values an
//! axis (a block is at most 256 elements wide) and the block's size say it
//! all ([`rule`]), and they are read off `Layout::offset`, so that there is
//! one definition of the layouts.
//!
//! What it does not take stays with the CPU: small levels (nothing to gain),
//! levels in a mip tail, volumes, formats of other element sizes, the first
//! load of a texture (its rows are written again until they are sent) and a
//! level the title's CPU reads.

use larp_formats::texture::{Dimension, Layout};
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::transition;

/// The constants of the shader, in its order.
const CONSTANTS: usize = 24;
type Rule = [u32; CONSTANTS];

/// The scratch buffer's size: a level of 4096 x 4096 at a byte a texel (BC7).
pub(crate) const SCRATCH: u64 = 16 << 20;
/// Levels of fewer bytes stay with the CPU.
const WORTH: u64 = 64 << 10;
/// `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`.
const PLACEMENT: u64 = 512;

/// One level of one slice for the card.
#[derive(Clone)]
pub(crate) struct Piece {
    pub(crate) subresource: u32,
    /// Where its tiled bytes start in the upload buffer.
    pub(crate) tiled: u64,
    /// Its rows, from 0.
    pub(crate) footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    /// The bytes of its rows.
    pub(crate) bytes: u64,
    pub(crate) rule: Rule,
}

/// The rule of level `mip` of `layout`: how the shader finds each of its
/// elements, and puts it in rows of `row_pitch` bytes. `None` if the level is
/// not for the card.
pub(crate) fn rule(layout: &Layout, mip: u32, row_pitch: u32) -> Option<Rule> {
    let d = &layout.desc;
    let m = layout.mips.get(mip as usize)?;
    let fits = d.dimension == Dimension::Tex2d
        && d.block == 4
        && matches!(d.element_bytes, 8 | 16)
        && d.swizzle.0 != 0
        && layout.addressable()
        && m.tail.is_none()
        && u64::from(m.width) * u64::from(m.height) * u64::from(d.element_bytes) >= WORTH;
    if !fits {
        return None;
    }
    let [w, h, _] = layout.block;
    let block_bytes = u32::try_from(layout.alignment).ok()?;
    let mut rule = [0; CONSTANTS];
    rule[..8].copy_from_slice(&[
        m.width,
        m.height,
        row_pitch,
        d.element_bytes,
        w.trailing_zeros(),
        h.trailing_zeros(),
        block_bytes.trailing_zeros(),
        m.pitch / w,
    ]);
    let start = layout.offset(mip, 0, 0, 0).ok()?;
    for bit in 0..8 {
        // (A bit the level's own size never has stays 0.)
        let at = 1 << bit;
        if at < m.width.min(w) {
            rule[8 + bit] = u32::try_from(layout.offset(mip, at, 0, 0).ok()? - start).ok()?;
        }
        if at < m.height.min(h) {
            rule[16 + bit] = u32::try_from(layout.offset(mip, 0, at, 0).ok()? - start).ok()?;
        }
    }
    Some(rule)
}

/// Level `mip` of slice `slice` of `layout` as a piece for the card, and where
/// its tiled bytes are in the image. `footprint`, `rows` (with `row_bytes` of
/// data each) and `bytes` are the device's for the host's subresource.
/// `None`: the CPU does it.
pub(crate) fn piece(
    layout: &Layout,
    (mip, slice): (u32, u32),
    subresource: u32,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    (rows, row_bytes, bytes): (u32, u64, u64),
) -> Option<(Piece, std::ops::Range<u64>)> {
    let rule = rule(layout, mip, footprint.Footprint.RowPitch)?;
    let same = rows == rule[1] && row_bytes == u64::from(rule[0]) * u64::from(rule[3]) && footprint.Footprint.Depth == 1;
    if !same || bytes > SCRATCH {
        return None;
    }
    let m = &layout.mips[mip as usize];
    let start = u64::from(slice) * layout.slice_size + m.offset;
    let end = start + u64::from(m.pitch) * u64::from(m.rows) * u64::from(layout.desc.element_bytes);
    let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, ..footprint };
    Some((Piece { subresource, tiled: 0, footprint, bytes, rule }, start..end))
}

/// For pieces of these sizes, in order: the turn each is in and its offset in
/// a buffer of `room` bytes. The pieces of a turn lie side by side.
fn turns(sizes: &[u64], room: u64) -> Vec<(u32, u64)> {
    let (mut turn, mut end) = (0, 0u64);
    sizes
        .iter()
        .map(|&size| {
            let mut at = end.next_multiple_of(PLACEMENT);
            if at + size > room {
                (turn, at) = (turn + 1, 0);
            }
            end = at + size;
            (turn, at)
        })
        .collect()
}

/// (Integers only: Microsoft's compiler and Wine's both take it.)
const SHADER: &str = r"
cbuffer Rule : register(b0) {
    uint width, height, row_pitch, element_bytes;
    uint block_w_log2, block_h_log2, block_log2, blocks_in_row;
    uint4 x_low, x_high, y_low, y_high;
};
ByteAddressBuffer tiled : register(t0);
RWByteAddressBuffer in_rows : register(u0);

uint spread(uint at, uint4 low, uint4 high) {
    uint4 v = ((at.xxxx >> uint4(0, 1, 2, 3)) & 1) * low + ((at.xxxx >> uint4(4, 5, 6, 7)) & 1) * high;
    return v.x + v.y + v.z + v.w;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) return;
    uint block = (id.y >> block_h_log2) * blocks_in_row + (id.x >> block_w_log2);
    uint from = (block << block_log2) + spread(id.x, x_low, x_high) + spread(id.y, y_low, y_high);
    uint to = id.y * row_pitch + id.x * element_bytes;
    if (element_bytes == 8) in_rows.Store2(to, tiled.Load2(from));
    else in_rows.Store4(to, tiled.Load4(from));
}
";

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    scratch: ID3D12Resource,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

impl Pass {
    /// `scratch`: a buffer of [`SCRATCH`] bytes on the card, with unordered
    /// access, in the common state.
    fn new(device: &ID3D12Device, scratch: ID3D12Resource) -> windows::core::Result<Pass> {
        let root = crate::host::root_signature_from_params(
            device,
            &[
                crate::host::root_param_constants(0, CONSTANTS as u32),
                crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            ],
        )?;
        let code = crate::host::compile(SHADER, s!("main"), s!("cs_5_1"))?;
        // SAFETY: the description borrows the root signature and the code for
        // the call.
        let pipeline = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?
        };
        Ok(Pass { root, pipeline, scratch })
    }
}

/// The pass, made at the first streamed level; `None` while the switch is
/// off, or if the host could not make it (said once, the CPU goes on).
fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        if !std::env::var("LNX_CARD_DETILE").is_ok_and(|v| matches!(v.trim(), "1" | "on")) {
            return None;
        }
        let host = crate::host::host()?;
        let scratch = host.uav_buffer(crate::hostmem::Pool::Copies, SCRATCH)?;
        match Pass::new(&host.device, scratch) {
            Ok(pass) => {
                tracing::info!("textures: LNX_CARD_DETILE=1: the card is ready to put large streamed levels in rows");
                Some(pass)
            }
            Err(e) => {
                tracing::warn!("textures: the card cannot put streamed levels in rows ({e}); the CPU goes on doing it");
                None
            }
        }
    })
    .as_ref()
}

/// Whether the card does it in this run.
pub(crate) fn on() -> bool {
    pass().is_some()
}

/// The pieces of one command list. Each comes in the order given
/// ([`Work::next`]), its rows in the scratch buffer from there until the next
/// one is asked for.
pub(crate) struct Work<'a> {
    pass: &'a Pass,
    /// Each with the buffer its tiled bytes are in, its turn and its place.
    pieces: Vec<(&'a ID3D12Resource, &'a Piece, u32, u64)>,
    next: usize,
    /// The turn whose rows are in the scratch buffer (a copy source then).
    turn: Option<u32>,
}

impl<'a> Work<'a> {
    /// `None` with nothing to do.
    pub(crate) fn new(pieces: impl Iterator<Item = (&'a ID3D12Resource, &'a Piece)>) -> Option<Work<'a>> {
        let pieces: Vec<_> = pieces.collect();
        // (A piece is made only with the pass there.)
        if pieces.is_empty() {
            return None;
        }
        // (In every build: a run with the switch on shows whether it was used.)
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("textures: the card puts the first {} levels in rows now", pieces.len()));
        Some(Work::with(pass()?, &pieces))
    }

    fn with(pass: &'a Pass, pieces: &[(&'a ID3D12Resource, &'a Piece)]) -> Work<'a> {
        let sizes: Vec<u64> = pieces.iter().map(|(_, p)| p.bytes).collect();
        let places = turns(&sizes, SCRATCH);
        let pieces = pieces.iter().zip(places).map(|(&(buffer, piece), (turn, at))| (buffer, piece, turn, at)).collect();
        Work { pass, pieces, next: 0, turn: None }
    }

    fn scratch_to(&self, list: &ID3D12GraphicsCommandList, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
        // SAFETY: a list being recorded; the scratch buffer lives as long as
        // the program.
        unsafe { list.ResourceBarrier(&[transition(&self.pass.scratch, from, to)]) };
    }

    /// The next piece's rows, a source for a copy recorded now: the buffer
    /// and the footprint in it. Records its turn's dispatches if it is the
    /// first of it: they read upload memory and write the scratch buffer, so
    /// they may stand ahead of anything else the list does.
    ///
    /// # Safety
    /// `list` is being recorded for the graphics queue, and the pieces'
    /// buffers live until it has run.
    pub(crate) unsafe fn next(&mut self, list: &ID3D12GraphicsCommandList) -> Option<(&'a ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
        let &(_, piece, turn, at) = self.pieces.get(self.next)?;
        if self.turn != Some(turn) {
            // The last turn's copies first; the list's first use of the
            // buffer takes it from the common state by itself.
            self.end(list);
            // SAFETY: as the caller says; places inside the buffers.
            unsafe {
                list.SetComputeRootSignature(&self.pass.root);
                list.SetPipelineState(&self.pass.pipeline);
                for &(buffer, piece, _, at) in self.pieces[self.next..].iter().take_while(|p| p.2 == turn) {
                    list.SetComputeRoot32BitConstants(0, CONSTANTS as u32, piece.rule.as_ptr().cast(), 0);
                    list.SetComputeRootShaderResourceView(1, buffer.GetGPUVirtualAddress() + piece.tiled);
                    list.SetComputeRootUnorderedAccessView(2, self.pass.scratch.GetGPUVirtualAddress() + at);
                    list.Dispatch(piece.rule[0].div_ceil(8), piece.rule[1].div_ceil(8), 1);
                }
            }
            self.scratch_to(list, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            self.turn = Some(turn);
        }
        self.next += 1;
        let mut footprint = piece.footprint;
        footprint.Offset = at;
        Some((&self.pass.scratch, footprint))
    }

    /// Leaves out the next `n` pieces.
    pub(crate) fn skip(&mut self, n: usize) {
        self.next += n;
    }

    /// After the copies: whatever writes the scratch buffer next, in this
    /// list or a later one of the queue, waits for them.
    pub(crate) fn end(&mut self, list: &ID3D12GraphicsCommandList) {
        if self.turn.take().is_some() {
            self.scratch_to(list, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        }
    }
}

#[cfg(test)]
mod tests;
