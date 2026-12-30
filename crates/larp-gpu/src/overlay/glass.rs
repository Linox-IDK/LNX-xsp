//! The glass look of the low panel ([`super::show_low`]), for a panel that
//! asks for it ([`super::Panel::glass`]): the title's picture shows through
//! it, blurred and darkened, its corners are round and its edge is a thin
//! bright line. `LNX_GLASS_CARD=0` (or `LARP_GLASS_CARD=0`) gives the plain
//! panel back.
//!
//! For each present, on the panel's own piece of the back buffer and nowhere
//! else:
//!
//! 1. that piece is copied into a texture of ours (`behind`);
//! 2. it is drawn a quarter as wide and as high into another (`small`), blurred
//!    from left to right on the way;
//! 3. the panel is drawn over the piece: `small` blurred from top to bottom,
//!    darkened, what is on the panel, and the edge. Corners and edge are
//!    worked out for each pixel; no picture of them is kept.
//!
//! The two textures are made when the panel comes up and let go when it goes.
//! If anything cannot be made, the panel is drawn plain, as before.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::{Panel, Texel, draw, shade};

// ---------------------------------------------------------------------------
// The look. These are the numbers to change. Lengths are for a screen of 1080
// rows and grow with it (twice as long at 4K).
// ---------------------------------------------------------------------------

/// How blurred the game is behind the panel. 0 is sharp, 4 a little, 9 soft,
/// 20 only patches of colour. More than 24 is the same as 24.
const BLUR_AMOUNT: f32 = 9.0;

/// How dark the glass is, 0 to 1: 0 is clear glass, 1 the plain dark panel.
/// Below about 0.6 the small grey text is hard to read over a bright sky.
const TINT_DARKNESS: f32 = 0.70;

/// How round the corners are: the radius of the circle in each. 0 is square.
/// The panel is 96 high, so 48 makes its ends half circles.
const CORNER_RADIUS: f32 = 20.0;

/// How bright the edge is where the light falls on it, 0 to 1. 0 is no edge.
const EDGE_BRIGHTNESS: f32 = 0.45;

/// How wide the edge is. It is never thinner than one pixel of the screen.
const EDGE_WIDTH: f32 = 1.0;

// ---------------------------------------------------------------------------

/// `small` is this many times narrower and lower than the panel. The shader
/// goes by it (`SHRINK`).
const SHRINK: u32 = 4;
/// Ten bits a colour in four bytes: display values, whatever the output is.
const SMALL: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;

const SOURCE: &str = r#"
static const float SHRINK = 4.0;
Texture2D<float4> under : register(t0); // `behind` for `shrink`, `small` for `card`
ByteAddressBuffer content : register(t1); // the panel's own pixels: colour times cover, cover
SamplerState smooth_ : register(s0);
cbuffer Look : register(b0) {
    float2 size;       // the panel's, in pixels
    float2 at;         // its left and top in the back buffer
    float3 tint;
    float darkness;
    float radius;
    float edge_bright;
    float edge_width;
    float sigma;       // of the blur, in pixels of `small`
    uint kind;         // the back buffer: 0 display values, 1 HDR10, 2 linear
    float paper_white; // nits
};
float4 corner(uint i : SV_VertexID) : SV_Position {
    float2 uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    return float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}
// From what the back buffer holds to display values, 1 the white of the panels.
float3 decoded(float3 c) {
    if (kind == 1) {
        float3 p = pow(saturate(c), 1.0 / 78.84375);
        float3 nits = pow(max(p - 0.8359375, 0.0) / max(18.8515625 - 18.6875 * p, 1e-6), 1.0 / 0.1593017578125) * 10000.0;
        float3 l = nits / paper_white;
        l = float3(dot(l, float3(1.6604910, -0.5876411, -0.0728499)),
                   dot(l, float3(-0.1245505, 1.1328999, -0.0083494)),
                   dot(l, float3(-0.0181508, -0.1005789, 1.1187297)));
        return pow(saturate(l), 1.0 / 2.2);
    }
    if (kind == 2) {
        c = saturate(c);
        return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(max(c, 1e-6), 1.0 / 2.4) - 0.055;
    }
    return c;
}
float3 encoded(float3 c) {
    c = saturate(c);
    if (kind == 1) {
        float3 l = pow(c, 2.2);
        l = float3(dot(l, float3(0.6274039, 0.3292830, 0.0433131)),
                   dot(l, float3(0.0690973, 0.9195404, 0.0113623)),
                   dot(l, float3(0.0163914, 0.0880133, 0.8955953)));
        float3 p = pow(saturate(l * paper_white / 10000.0), 0.1593017578125);
        return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
    }
    if (kind == 2) return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
    return c;
}
float weight(int i) { return exp(-0.5 * float(i * i) / max(sigma * sigma, 1e-4)); }
int reach() { return clamp(int(ceil(sigma * 2.5)), 0, 32); }

// One pixel of `small`: the 16 of `behind` it stands for (four reads between
// four pixels each), and its neighbours' to the left and right.
float4 shrink(float4 p : SV_Position) : SV_Target {
    int n = reach();
    float3 sum = 0.0;
    float all = 0.0;
    [loop] for (int i = -n; i <= n; ++i) {
        float2 middle = (p.xy + float2(i, 0.0)) * SHRINK;
        float3 c = 0.0;
        [unroll] for (int k = 0; k < 4; ++k) {
            float2 t = middle + float2(k & 1 ? 1.0 : -1.0, k & 2 ? 1.0 : -1.0);
            t = clamp(t, 0.5, size - 0.5);
            c += decoded(under.SampleLevel(smooth_, t / size, 0).rgb);
        }
        sum += c * 0.25 * weight(i);
        all += weight(i);
    }
    return float4(sum / all, 1.0);
}

float4 card(float4 p : SV_Position) : SV_Target {
    float2 q = p.xy - at;
    uint w, h;
    under.GetDimensions(w, h);
    int n = reach();
    float3 glass = 0.0;
    float all = 0.0;
    [loop] for (int i = -n; i <= n; ++i) {
        glass += under.SampleLevel(smooth_, (q / SHRINK + float2(0.0, i)) / float2(w, h), 0).rgb * weight(i);
        all += weight(i);
    }
    glass = lerp(glass / all, tint, darkness);

    uint2 texel = min(uint2(q), uint2(size) - 1);
    uint word = content.Load((texel.y * uint(size.x) + texel.x) * 4);
    float4 on = float4(word & 255, (word >> 8) & 255, (word >> 16) & 255, word >> 24) / 255.0;
    float3 c = on.rgb + glass * (1.0 - on.a);

    // How far inside the round-cornered shape this pixel is, and which way out is.
    float2 half_size = size * 0.5;
    float2 from = q - half_size;
    float2 d = abs(from) - (half_size - radius);
    float2 beyond = max(d, 0.0);
    float inside = radius - length(beyond) - min(max(d.x, d.y), 0.0);
    float2 outward = d.x > 0.0 && d.y > 0.0 ? beyond / max(length(beyond), 1e-4) : (d.x > d.y ? float2(1, 0) : float2(0, 1));
    outward *= float2(from.x < 0.0 ? -1.0 : 1.0, from.y < 0.0 ? -1.0 : 1.0);

    // The light comes from above, a little from the left; the glass lets some of it out below.
    float facing = dot(outward, normalize(float2(-0.45, -1.0)));
    float lit = 0.25 + 0.75 * (facing > 0.0 ? facing * facing : 0.5 * facing * facing);
    float line_ = saturate(edge_width + 0.5 - inside);
    c = lerp(c, 1.0, edge_bright * lit * line_);

    return float4(encoded(c), saturate(inside + 0.5));
}
"#;

/// The shader's `Look`, field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Look {
    size: [f32; 2],
    at: [f32; 2],
    tint: [f32; 3],
    darkness: f32,
    radius: f32,
    edge_bright: f32,
    edge_width: f32,
    sigma: f32,
    kind: u32,
    paper_white: f32,
}

const LOOK_WORDS: u32 = (size_of::<Look>() / 4) as u32;

impl Look {
    /// The look of a panel of `size` pixels at `scale`, over a back buffer of `texel`s.
    fn new(size: [u32; 2], at: [u32; 2], scale: f32, texel: Texel, hdr: Option<f32>) -> Look {
        let size = size.map(|v| v as f32);
        Look {
            size,
            at: at.map(|v| v as f32),
            tint: shade(0).map(|c| f32::from(c) / 255.0),
            darkness: TINT_DARKNESS.clamp(0.0, 1.0),
            radius: (CORNER_RADIUS * scale).clamp(0.0, size[0].min(size[1]) / 2.0),
            edge_bright: EDGE_BRIGHTNESS.clamp(0.0, 1.0),
            edge_width: (EDGE_WIDTH * scale).max(1.0),
            sigma: (BLUR_AMOUNT.clamp(0.0, 24.0) * scale / SHRINK as f32).min(12.8),
            kind: match texel {
                Texel::Rgba16f => 2,
                Texel::Rgb10a2 if hdr.is_some() => 1,
                _ => 0,
            },
            paper_white: hdr.unwrap_or(80.0).max(1.0),
        }
    }
}

/// Whether the user leaves the glass on.
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let set = std::env::var("LNX_GLASS_CARD").or_else(|_| std::env::var("LARP_GLASS_CARD"));
        !off(set.ok().as_deref())
    })
}

fn off(set: Option<&str>) -> bool {
    set.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Something could not be made: plain panels from here on.
static FAILED: AtomicBool = AtomicBool::new(false);

fn failed(what: &str, error: Option<windows::core::Error>) {
    if !FAILED.swap(true, Ordering::AcqRel) {
        let error = error.map_or_else(String::new, |e| e.to_string());
        tracing::warn!(what, error, "the player's glass look could not be made: it is drawn plain");
    }
}

/// What the glass is drawn with, for one back buffer format. It takes no video
/// memory worth naming, and stays once made.
struct Pass {
    format: DXGI_FORMAT,
    root: ID3D12RootSignature,
    shrink: ID3D12PipelineState,
    card: ID3D12PipelineState,
}

impl Pass {
    fn new(device: &ID3D12Device, format: DXGI_FORMAT) -> windows::core::Result<Pass> {
        use windows::core::s;
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        };
        let parameter = |kind, of| D3D12_ROOT_PARAMETER { ParameterType: kind, Anonymous: of, ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL };
        let params = [
            parameter(
                D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range } },
            ),
            parameter(
                D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: LOOK_WORDS } },
            ),
            parameter(
                D3D12_ROOT_PARAMETER_TYPE_SRV,
                D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 1, RegisterSpace: 0 } },
            ),
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        // SAFETY: the description points at the live parameters, range and
        // sampler; the blob's bytes are used before it is dropped.
        let root: ID3D12RootSignature = unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))?
        };
        let corner = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        let pipeline = |entry, format, blend: bool| {
            let pixel = crate::host::compile(SOURCE, entry, s!("ps_5_1"))?;
            let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
            let mut blending = D3D12_BLEND_DESC::default();
            // The cover is only for the corners; the target's own alpha stays.
            let write = D3D12_COLOR_WRITE_ENABLE_RED.0 | D3D12_COLOR_WRITE_ENABLE_GREEN.0 | D3D12_COLOR_WRITE_ENABLE_BLUE.0;
            blending.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: blend.into(),
                SrcBlend: D3D12_BLEND_SRC_ALPHA,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_ZERO,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                LogicOp: D3D12_LOGIC_OP_NOOP,
                RenderTargetWriteMask: write as u8,
                ..Default::default()
            };
            let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
            targets[0] = format;
            // SAFETY: the description points at live data through the call; the
            // root signature is borrowed, never released by it.
            unsafe {
                device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    VS: code(&corner),
                    PS: code(&pixel),
                    BlendState: blending,
                    SampleMask: u32::MAX,
                    RasterizerState: D3D12_RASTERIZER_DESC {
                        FillMode: D3D12_FILL_MODE_SOLID,
                        CullMode: D3D12_CULL_MODE_NONE,
                        DepthClipEnable: true.into(),
                        ..Default::default()
                    },
                    PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                    NumRenderTargets: 1,
                    RTVFormats: targets,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    ..Default::default()
                })
            }
        };
        let shrink = pipeline(s!("shrink"), SMALL, false)?;
        let card = pipeline(s!("card"), format, true)?;
        Ok(Pass { format, root, shrink, card })
    }
}

/// The pass for `format`, once it is there: it is made on a thread of its own,
/// so that no frame waits for the shaders. The panel is plain until then.
fn pass(device: &ID3D12Device, format: DXGI_FORMAT) -> Option<Arc<Pass>> {
    /// The format asked for last, and its pass once made.
    static PASS: Mutex<(i32, Option<Arc<Pass>>)> = Mutex::new((-1, None));
    let mut kept = PASS.lock().unwrap_or_else(|e| e.into_inner());
    if kept.0 != format.0 {
        *kept = (format.0, None);
        let device = device.clone();
        let made = std::thread::Builder::new().name("glass panel".into()).spawn(move || match Pass::new(&device, format) {
            Ok(pass) => {
                let mut kept = PASS.lock().unwrap_or_else(|e| e.into_inner());
                if kept.0 == format.0 {
                    kept.1 = Some(Arc::new(pass));
                }
            }
            Err(e) => failed("its shaders", Some(e)),
        });
        if made.is_err() {
            failed("a thread for its shaders", None);
        }
    }
    kept.1.clone()
}

/// The textures for a panel of one size over one back buffer format, and the
/// views of them.
struct Textures {
    size: [u32; 2],
    format: DXGI_FORMAT,
    behind: ID3D12Resource,
    small: ID3D12Resource,
    /// How the shader reads the two: `behind`, then `small`.
    views: ID3D12DescriptorHeap,
    /// How they are drawn into: the back buffer (written anew each time), then `small`.
    targets: ID3D12DescriptorHeap,
}

fn small_size(size: [u32; 2]) -> [u32; 2] {
    size.map(|v| v.div_ceil(SHRINK).max(1))
}

/// The descriptions of `behind` and `small`.
fn descriptions(size: [u32; 2], format: DXGI_FORMAT) -> [D3D12_RESOURCE_DESC; 2] {
    let of = |[width, height]: [u32; 2], format, flags| D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    [of(size, format, D3D12_RESOURCE_FLAG_NONE), of(small_size(size), SMALL, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)]
}

/// The video memory the two textures take.
fn video_memory(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> u64 {
    // SAFETY: a plain query.
    descriptions(size, format).iter().map(|d| unsafe { device.GetResourceAllocationInfo(0, std::slice::from_ref(d)) }.SizeInBytes).sum()
}

impl Textures {
    fn new(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> windows::core::Result<Textures> {
        let make = |desc: &D3D12_RESOURCE_DESC, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation of a texture.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made)? };
            let made = made.ok_or_else(windows::core::Error::empty)?;
            crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &made);
            windows::core::Result::Ok(made)
        };
        let [behind, small] = descriptions(size, format);
        // The states they are in between two frames.
        let behind = make(&behind, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let small = make(&small, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        // SAFETY: plain creations; each view is written into its slot of a heap of ours of two.
        unsafe {
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            let targets: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })?;
            for (n, texture) in [&behind, &small].into_iter().enumerate() {
                let at = slot(device, &views, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, n);
                device.CreateShaderResourceView(texture, None, at);
                crate::shows::wrote(at, Some(texture), "as the glass panel's view");
            }
            device.CreateRenderTargetView(&small, None, slot(device, &targets, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1));
            Ok(Textures { size, format, behind, small, views, targets })
        }
    }
}

/// The CPU handle of slot `n` of a heap of `kind`.
fn slot(device: &ID3D12Device, heap: &ID3D12DescriptorHeap, kind: D3D12_DESCRIPTOR_HEAP_TYPE, n: usize) -> D3D12_CPU_DESCRIPTOR_HANDLE {
    // SAFETY: plain queries.
    unsafe { D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.GetCPUDescriptorHandleForHeapStart().ptr + n * device.GetDescriptorHandleIncrementSize(kind) as usize } }
}

/// What a glass panel has while it shows.
struct Card {
    /// The number of the panel in `content`.
    number: u64,
    /// Its pixels, in the PC's memory, read by the shader from there.
    content: ID3D12Resource,
    textures: Textures,
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);

/// Lets go of all of it, once the panel is gone. What a frame still on its way
/// reads, [`record`]'s caller keeps.
pub(super) fn let_go() {
    *CARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Records the draw of `panel` (the `number`th) as glass at the place
/// `place_of` gives for its size, into `back`: a copy destination before and
/// after. Returns what the caller keeps until the list has run, or `None` with
/// nothing recorded if it is to be drawn plain. `shown` says, asked under the
/// lock, whether the panel still shows: after [`let_go`] nothing is made again.
#[allow(clippy::too_many_arguments)]
pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    texel: Texel,
    (number, panel): (u64, &Panel),
    scale: f32,
    place_of: impl FnOnce([u32; 2]) -> Option<(u32, u32)>,
    shown: impl FnOnce() -> bool,
) -> Option<Vec<ID3D12Pageable>> {
    if !on() || FAILED.load(Ordering::Acquire) {
        return None;
    }
    let pass = pass(&host.device, format)?;
    let size = draw::size(panel, scale);
    let (x, y) = place_of(size)?;
    let mut kept = CARD.lock().unwrap_or_else(|e| e.into_inner());
    if !shown() {
        return None;
    }
    let fits = kept.as_ref().is_some_and(|c| c.textures.size == size && c.textures.format == format);
    if !fits || kept.as_ref().is_some_and(|c| c.number != number) {
        let pixels = draw::raster_clear(panel, scale);
        let Some((content, data)) = host.upload_buffer(crate::hostmem::Pool::Upload, size_of_val(&pixels[..]) as u64) else {
            failed("memory for its text", None);
            return None;
        };
        // SAFETY: the new buffer, mapped, is as large as the pixels, and nothing reads it yet.
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr().cast::<u8>(), data, size_of_val(&pixels[..])) };
        match kept.as_mut().filter(|_| fits) {
            Some(card) => (card.number, card.content) = (number, content),
            None => match Textures::new(&host.device, size, format) {
                Ok(textures) => {
                    static SAID: AtomicBool = AtomicBool::new(false);
                    if !SAID.swap(true, Ordering::Relaxed) {
                        let kb = video_memory(&host.device, size, format) >> 10;
                        tracing::info!(width = size[0], height = size[1], kb, "the player's glass look: video memory while it shows (said once)");
                    }
                    *kept = Some(Card { number, content, textures });
                }
                Err(e) => {
                    *kept = None;
                    failed("its textures", Some(e));
                    return None;
                }
            },
        }
    }
    let card = kept.as_ref()?;
    let hdr = (texel == Texel::Rgb10a2 && crate::hdr::hdr_active()).then(crate::hdr::paper_white);
    let look = Look::new(size, [x, y], scale, texel, hdr);
    draw_card(&host.device, list, &pass, &card.textures, &card.content, back, &look);
    let t = &card.textures;
    // (A cast to what they all are cannot fail.)
    let keep = [t.behind.cast(), t.small.cast(), t.views.cast(), t.targets.cast(), card.content.cast()];
    Some(keep.into_iter().flatten().collect())
}

/// Records the three steps. `look.at` and `look.size` are inside `back`, which
/// is a copy destination before and after.
fn draw_card(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    pass: &Pass,
    textures: &Textures,
    content: &ID3D12Resource,
    back: &ID3D12Resource,
    look: &Look,
) {
    debug_assert_eq!(pass.format, textures.format);
    const COPY_TO: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_DEST;
    const COPY_FROM: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;
    const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
    const DRAW: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
    let [width, height] = textures.size;
    let [x, y] = look.at.map(|v| v as u32);
    let [small_w, small_h] = small_size(textures.size);
    let whole = |resource: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    // SAFETY: an open list; live resources in the states said, which the
    // caller keeps until the list has run; the boxes are inside them. A render
    // target view is read as it is set, so its slot can be written each time.
    unsafe {
        let draw = |pipeline: &ID3D12PipelineState, target: usize, view: usize, [x, y, w, h]: [u32; 4]| {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let start = textures.views.GetGPUDescriptorHandleForHeapStart().ptr;
            list.SetPipelineState(pipeline);
            list.SetGraphicsRootDescriptorTable(0, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: start + (view * step) as u64 });
            let target = slot(device, &textures.targets, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, target);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: x as f32,
                TopLeftY: y as f32,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }]);
            list.DrawInstanced(3, 1, 0, 0);
        };
        device.CreateRenderTargetView(back, None, slot(device, &textures.targets, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 0));

        list.ResourceBarrier(&[change(back, COPY_TO, COPY_FROM)]);
        let part = D3D12_BOX { left: x, top: y, front: 0, right: x + width, bottom: y + height, back: 1 };
        list.CopyTextureRegion(&whole(&textures.behind), 0, 0, 0, &whole(back), Some(&part));
        list.ResourceBarrier(&[change(&textures.behind, COPY_TO, READ), change(back, COPY_FROM, DRAW)]);

        list.SetDescriptorHeaps(&[Some(textures.views.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetGraphicsRoot32BitConstants(1, LOOK_WORDS, std::ptr::from_ref(look).cast(), 0);
        list.SetGraphicsRootShaderResourceView(2, content.GetGPUVirtualAddress());
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        draw(&pass.shrink, 1, 0, [0, 0, small_w, small_h]);
        list.ResourceBarrier(&[change(&textures.small, DRAW, READ)]);
        draw(&pass.card, 0, 1, [x, y, width, height]);

        list.ResourceBarrier(&[
            change(back, DRAW, COPY_TO),
            change(&textures.behind, READ, COPY_TO),
            change(&textures.small, READ, DRAW),
        ]);
    }
}

fn change(resource: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: 0,
                StateBefore: from,
                StateAfter: to,
            }),
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
