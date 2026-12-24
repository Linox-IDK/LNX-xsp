//! The border the model leaves as it was. Where a turn asks for a point beyond the picture,
//! the model gives the picture's own pixel of that place, not turned: a strip as wide as the
//! turn (31 pixels for 0.7 degrees at 2560 across) stands there twice, with a seam. This pass
//! writes the mirrored picture into that strip alone; it needs no texture of its own.

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{View, field, uav_compatible_format};
use crate::host;

const SLOTS: usize = 8;
const VIEWS: u32 = 2;
const WORDS: u32 = 18;

const SHADER: &str = r#"
cbuffer Turn : register(b0) {
    row_major float4x4 shown_to_drawn;
    int2 size;
};
Texture2D<float4> drawn : register(t0);
RWTexture2D<float4> shown : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 p = int2(id.xy);
    if (any(p >= size)) return;
    float2 uv = (float2(p) + 0.5) / float2(size);
    float4 clip = mul(float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), shown_to_drawn);
    float2 at = (clip.xy / clip.w * float2(0.5, -0.5) + 0.5) * float2(size);
    if (all(at >= 0.0) && all(at < float2(size))) return;
    int2 from = int2(floor(at));
    from = min(max(from, -1 - from), 2 * size - 1 - from);
    shown[p] = drawn.Load(int3(clamp(from, 0, size - 1), 0));
}
"#;

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    slots: [Arc<()>; SLOTS],
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let range = |RangeType, at| D3D12_DESCRIPTOR_RANGE {
            RangeType,
            NumDescriptors: 1,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1)];
        let table = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let root = host::root_signature_from_params(device, &[host::root_param_constants(0, WORDS), table])?;
        let code = host::compile(SHADER, s!("main"), s!("cs_5_1"))?;
        // SAFETY: the descriptions borrow the root and the bytecode for the calls.
        unsafe {
            let pipeline = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?;
            let heap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: SLOTS as u32 * VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Self { root, pipeline, heap, slots: std::array::from_fn(|_| Arc::new(())) })
        }
    }
}

/// What the recorded list uses, kept until it has run.
#[must_use]
pub(crate) struct Hold {
    _slot: Arc<()>,
    _pass: Arc<Pass>,
}

#[derive(Default)]
pub(super) struct Edges {
    pass: Option<Arc<Pass>>,
    failed: bool,
}

impl Edges {
    /// Fills the strip in `output` (UNORDERED_ACCESS) from `drawn` (NON_PIXEL_SHADER_RESOURCE,
    /// of format `format`). `target` must be `rendered` turned in place. None: nothing recorded.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        drawn: &ID3D12Resource,
        output: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        target: &View,
        rendered: &View,
    ) -> Option<Hold> {
        if self.failed {
            return None;
        }
        let matrix = field::projection(target, rendered)?;
        if self.pass.is_none() {
            match Pass::new(device) {
                Ok(pass) => self.pass = Some(Arc::new(pass)),
                Err(error) => {
                    tracing::warn!(%error, "frame warp: no pass for the picture's border; it stays as the model leaves it");
                    self.failed = true;
                    return None;
                }
            }
        }
        let pass = self.pass.as_ref()?;
        let slot = pass.slots.iter().position(|s| Arc::strong_count(s) == 1)?;
        let mut constants = [0u32; WORDS as usize];
        for (word, value) in constants.iter_mut().zip(matrix) {
            *word = value.to_bits();
        }
        constants[16..].copy_from_slice(&size);
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            // The stored values: an sRGB view would decode them.
            Format: uav_compatible_format(format),
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
            },
        };
        // SAFETY: the slot is this list's alone until its hold goes; both textures are live and
        // in the states asked; the barrier orders this pass after the model's writes.
        unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = slot as u32 * VIEWS * step;
            let cpu = |i: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: pass.heap.GetCPUDescriptorHandleForHeapStart().ptr + (first + i * step) as usize,
            };
            device.CreateShaderResourceView(drawn, Some(&srv), cpu(0));
            device.CreateUnorderedAccessView(output, None, None, cpu(1));
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::transmute_copy(output) }),
                },
            }]);
            list.SetDescriptorHeaps(&[Some(pass.heap.clone())]);
            list.SetComputeRootSignature(&pass.root);
            list.SetPipelineState(&pass.pipeline);
            list.SetComputeRoot32BitConstants(0, WORDS, constants.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: pass.heap.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(first),
            });
            list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
        Some(Hold { _slot: pass.slots[slot].clone(), _pass: pass.clone() })
    }
}
