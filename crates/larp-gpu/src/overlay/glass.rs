//! The glass look of the low panel ([`super::show_low`]), for a panel that
//! asks for it ([`super::Panel::glass`]): the title's picture shows through
//! it. Near the edge it bends, as in a thick pane with round sides, and there
//! its colours part a little; the corners are round and the edge is a thin
//! glossy line. `LNX_GLASS_CARD=0` (or `LARP_GLASS_CARD=0`) gives the plain
//! panel back.
//!
//! For each present, on the panel's own piece of the back buffer and nowhere
//! else:
//!
//! 1. that piece is copied into a texture of ours (`behind`);
//! 2. the panel is drawn over the piece: each pixel reads `behind` a little
//!    off its own place, and what is on the panel goes over that. Corners,
//!    edge and lenses ([`super::Item::Lens`]) are worked out for each pixel;
//!    no picture of them is kept. A pixel is the mean of many places inside it,
//!    more of them where the picture is bent, so that nothing there has steps.
//!
//! The texture is made when the panel comes up and let go when it goes. If
//! anything cannot be made, the panel is drawn plain, as before.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::{Item, Panel, Texel, draw, shade};

// ---------------------------------------------------------------------------
// The look. These are the numbers to change. Lengths are for a screen of 1080
// rows and grow with it (twice as long at 4K).
// ---------------------------------------------------------------------------

/// How blurred the game is behind the panel. 0 is sharp, 1 clear glass, 4 a
/// little frosted. Above about 6 it becomes grainy.
const BLUR_AMOUNT: f32 = 0.7;

/// How dark the glass is, 0 to 1: 0 is clear glass, 1 the plain dark panel.
/// Less is prettier; below about 0.3 white text is hard to read over a bright sky.
const TINT_DARKNESS: f32 = 0.38;

/// How dark the soft shadow around text and marks is, 0 to 1. It keeps them
/// readable on clear glass. 0 is no shadow.
const TEXT_SHADOW: f32 = 0.65;

/// How soft that shadow is: how far it reaches is about twice this.
const SHADOW_SOFTNESS: f32 = 2.4;

/// How round the corners are: the radius of the circle in each. 0 is square.
const CORNER_RADIUS: f32 = 22.0;

/// How bright the glossy edge is at the top and the bottom, 0 to 1 (the sides
/// have less). 0 is no edge.
const EDGE_BRIGHTNESS: f32 = 0.80;

/// How wide the edge is. It is never thinner than one pixel of the screen.
const EDGE_WIDTH: f32 = 1.0;

/// How far the picture is bent at the very edge: so far inside is what is seen
/// there. 0 is flat glass, 20 a little, 60 a lot.
const REFRACTION: f32 = 46.0;

/// How far in from the edge the bending reaches. It is strong at the edge and
/// fades to nothing here.
const REFRACTION_WIDTH: f32 = 34.0;

/// How far red and blue part where the picture bends: the rainbow. 0 is none,
/// 0.1 a hint, 0.5 a lot.
const COLOUR_SPLIT: f32 = 0.30;

/// How strongly the round pieces (the knob, and the one behind pause) bend
/// what is behind them. 0 is not at all, 1 a lot.
const LENS_BENDING: f32 = 0.55;

/// How much lighter than the rest of the glass they are, 0 to 1.
const LENS_LIGHT: f32 = 0.09;

// ---------------------------------------------------------------------------

/// So many lenses at the most, as in the shader.
const LENSES: usize = 2;

const SOURCE: &str = r#"
Texture2D<float4> behind : register(t0);
ByteAddressBuffer content : register(t1); // the panel's own pixels: colour times cover, cover; then its shadow (`draw::shadow`)
SamplerState smooth_ : register(s0);
cbuffer Look : register(b0) {
    float2 size;       // the panel's, in pixels
    float2 at;         // its left and top in the back buffer
    float3 tint;
    float darkness;
    float radius;
    float edge_bright;
    float edge_width;
    float blur;        // in pixels, as every length here
    float refraction;
    float refraction_width;
    float split;
    float text_shadow;
    float lens_bend;
    float lens_light;
    float unit;        // a length of one
    float paper_white; // nits
    float4 lens[2];    // middle, radius (0: none)
    uint kind;         // the back buffer: 0 display values, 1 HDR10, 2 linear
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

// How far `q` is inside the panel if its corners have the radius `r`, and which way out is.
float inside_of(float2 q, float r, out float2 outward) {
    float2 half_size = size * 0.5;
    r = min(r, min(half_size.x, half_size.y));
    float2 from = q - half_size;
    float2 d = abs(from) - (half_size - r);
    float2 beyond = max(d, 0.0);
    outward = d.x > 0.0 && d.y > 0.0 ? beyond / max(length(beyond), 1e-4) : (d.x > d.y ? float2(1, 0) : float2(0, 1));
    outward *= float2(from.x < 0.0 ? -1.0 : 1.0, from.y < 0.0 ? -1.0 : 1.0);
    return r - length(beyond) - min(max(d.x, d.y), 0.0);
}
// The side of a pane is round: 0 where it is flat, 1 at the very edge. (Not a
// circle's side: that is so steep at the edge that all of the picture would lie
// in the last pixels.)
float bevel(float t) {
    t = saturate(t);
    return t * t * t;
}
// From `q` to the place that is seen there: by the edge of the panel, and by the lenses alone.
float2 bend_at(float2 q, out float2 by_lens) {
    float2 side;
    // Round the corners in a wider curve than theirs, or there would be creases.
    float deep = inside_of(q, max(radius, refraction_width), side);
    by_lens = 0.0;
    [unroll] for (int n = 0; n < 2; ++n) {
        float2 from = q - lens[n].xy;
        float away = length(from);
        if (away < lens[n].z) by_lens = from / max(away, 1e-4) * lens[n].z * lens_bend * bevel(away / lens[n].z);
    }
    return by_lens - side * refraction * bevel(1.0 - deep / max(refraction_width, 1e-3));
}

// Places around the middle, more of them near it: 0 to 1 becomes -1 to 1.
float2 tent(float2 u) { return u < 0.5 ? sqrt(2.0 * u) - 1.0 : 1.0 - sqrt(2.0 - 2.0 * u); }

// What is seen at `q` through the glass: red bent by less and blue by more.
// Each read is of another place in the pixel (or around it, for the blur), with
// the bending of that place, and of another colour between red and blue.
float3 through(float2 q) {
    float2 unused;
    float apart = length(bend_at(q, unused)) * split; // from green to red, and to blue
    int reads = clamp(int(apart * 2.5), 16, 48);
    float parted = smoothstep(0.0, 1.5, apart);
    float around = max(blur * 1.8, 0.75);
    float3 sum = 0.0, all = 0.0;
    [loop] for (int i = 0; i < reads; ++i) {
        float s = (float(i) + 0.5) / float(reads) * 2.0 - 1.0; // from red to blue
        float3 w = lerp(1.0, saturate(1.0 - 1.5 * abs(s - float3(-0.66, 0.0, 0.66))), parted);
        float2 p = q + tent(frac(float(i) * float2(0.7548777, 0.5698403) + 0.5)) * around;
        float2 t = clamp(p + bend_at(p, unused) * (1.0 + split * s), 0.5, size - 0.5);
        sum += decoded(behind.SampleLevel(smooth_, t / size, 0).rgb) * w;
        all += w;
    }
    return sum / all;
}

float4 content_at(int2 p) {
    p = clamp(p, 0, int2(size) - 1);
    uint word = content.Load(uint(p.y * int(size.x) + p.x) * 4);
    return float4(word & 255, (word >> 8) & 255, (word >> 16) & 255, word >> 24) / 255.0;
}
// Between pixels too: a lens moves what is on the panel by parts of one.
float4 content_near(float2 q) {
    float2 p = q - 0.5;
    int2 i = int2(floor(p));
    float2 f = p - floor(p);
    return lerp(lerp(content_at(i), content_at(i + int2(1, 0)), f.x),
                lerp(content_at(i + int2(0, 1)), content_at(i + 1), f.x), f.y);
}
// The shadow lies behind the pixels, a byte for two by two of them.
float shadow_at(int2 p) {
    int2 half_size = (int2(size) + 1) / 2;
    p = clamp(p, 0, half_size - 1);
    uint n = uint(size.x) * uint(size.y) * 4 + uint(p.y * half_size.x + p.x);
    return float((content.Load(n & ~3u) >> ((n & 3) * 8)) & 255) / 255.0;
}
float shadow_near(float2 q) {
    float2 p = q * 0.5 - 0.5;
    int2 i = int2(floor(p));
    float2 f = p - floor(p);
    return lerp(lerp(shadow_at(i), shadow_at(i + int2(1, 0)), f.x),
                lerp(shadow_at(i + int2(0, 1)), shadow_at(i + 1), f.x), f.y);
}

float4 card(float4 p : SV_Position) : SV_Target {
    float2 q = p.xy - at;
    float2 outward, moved;
    float inside = inside_of(q, radius, outward);
    bend_at(q, moved);
    float in_lens = 0.0, rim = 0.0;
    [unroll] for (int n = 0; n < 2; ++n) {
        float2 from = q - lens[n].xy;
        float away = length(from);
        float r = lens[n].z;
        if (r > 0.0) {
            float up = from.y / max(away, 1e-4);
            in_lens = max(in_lens, saturate(r - away + 0.5));
            // A thin ring just inside its border, bright at its top and its bottom.
            float thick = edge_width * 1.5;
            rim = max(rim, pow(saturate(0.5 * thick + 0.5 - abs(r - 0.5 * thick - away)), 0.7) * (0.12 + 0.88 * up * up));
        }
    }
    float3 c = lerp(through(q), tint, darkness);
    c *= 1.0 - text_shadow * smoothstep(0.0, 0.6, shadow_near(q + moved));
    c = lerp(c, 1.0, lens_light * in_lens);

    // What is on the panel, bent in a lens too.
    float4 on = content_at(int2(q));
    if (in_lens > 0.0) on = lerp(on, content_near(q + moved), in_lens);
    c = on.rgb + c * (1.0 - on.a);

    // The edge: the light falls on it from above, and some comes out below.
    float lit = 0.22 + 0.78 * outward.y * outward.y * (outward.y < 0.0 ? 1.0 : 0.8);
    float line_ = saturate(edge_width + 0.5 - inside);
    // Half a pixel of a bright line is more than half as bright to the eye: without this it is beaded.
    c = lerp(c, 1.0, edge_bright * max(lit * pow(line_, 0.7), rim));
    return float4(encoded(c), saturate(inside + 0.5));
}

// The see-through panel ([`super::clear`]): only its pixels over the picture, neither bent nor blurred.
// They are mixed as display values, as the panel was drawn. Unlike `decoded` this keeps what is brighter
// than the panels' white, or a bright sky would end where the panel begins.
static const float3x3 WIDER = { 0.6274039, 0.3292830, 0.0433131, 0.0690973, 0.9195404, 0.0113623, 0.0163914, 0.0880133, 0.8955953 };
float3 shown(float3 c) {
    if (kind == 1) {
        float3 p = pow(saturate(c), 1.0 / 78.84375);
        return pow(pow(max(p - 0.8359375, 0.0) / max(18.8515625 - 18.6875 * p, 1e-6), 1.0 / 0.1593017578125) * 10000.0 / paper_white, 1.0 / 2.2);
    }
    if (kind == 2) return sign(c) * (abs(c) <= 0.0031308 ? abs(c) * 12.92 : 1.055 * pow(max(abs(c), 1e-6), 1.0 / 2.4) - 0.055);
    return c;
}
float4 see_through(float4 p : SV_Position) : SV_Target {
    int2 q = int2(p.xy - at);
    float4 on = content_at(q);
    if (on.a <= 0.0) discard;
    // In HDR10 the panel's own colour is to be in the back buffer's wider primaries.
    if (kind == 1) on.rgb = pow(saturate(mul(WIDER, pow(saturate(on.rgb / on.a), 2.2))), 1.0 / 2.2) * on.a;
    float3 c = on.rgb + shown(behind.Load(int3(q, 0)).rgb) * (1.0 - on.a);
    if (kind == 1) {
        float3 l = pow(saturate(pow(c, 2.2) * paper_white / 10000.0), 0.1593017578125);
        c = pow((0.8359375 + 18.8515625 * l) / (1.0 + 18.6875 * l), 78.84375);
    }
    if (kind == 2) c = sign(c) * (abs(c) <= 0.04045 ? abs(c) / 12.92 : pow((abs(c) + 0.055) / 1.055, 2.4));
    return float4(c, 1.0);
}
"#;

/// The shader's `Look`, field for field.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Look {
    size: [f32; 2],
    at: [f32; 2],
    tint: [f32; 3],
    darkness: f32,
    radius: f32,
    edge_bright: f32,
    edge_width: f32,
    blur: f32,
    refraction: f32,
    refraction_width: f32,
    split: f32,
    text_shadow: f32,
    lens_bend: f32,
    lens_light: f32,
    unit: f32,
    paper_white: f32,
    lens: [[f32; 4]; LENSES],
    kind: u32,
}

const LOOK_WORDS: u32 = (size_of::<Look>() / 4) as u32;

impl Look {
    /// Of a see-through panel, which only asks where it is and what the back buffer holds.
    pub(super) fn see_through(size: [u32; 2], at: [u32; 2], texel: Texel, hdr: Option<f32>) -> Look {
        let mut look = Look::new(&Panel::default(), at, 1.0, texel, hdr);
        look.size = size.map(|v| v as f32);
        look
    }

    /// The look of `panel` at `scale`, over a back buffer of `texel`s.
    fn new(panel: &Panel, at: [u32; 2], scale: f32, texel: Texel, hdr: Option<f32>) -> Look {
        let size = draw::size(panel, scale).map(|v| v as f32);
        let mut lens = [[0.0; 4]; LENSES];
        let lenses = panel.items.iter().filter_map(|i| match i {
            Item::Lens { at, .. } => Some(draw::circle(*at).map(|v| v * scale)),
            _ => None,
        });
        for (to, [x, y, r]) in lens.iter_mut().zip(lenses) {
            *to = [x, y, r, 0.0];
        }
        Look {
            size,
            at: at.map(|v| v as f32),
            tint: shade(0).map(|c| f32::from(c) / 255.0),
            darkness: TINT_DARKNESS.clamp(0.0, 1.0),
            radius: (CORNER_RADIUS * scale).clamp(0.0, size[0].min(size[1]) / 2.0),
            edge_bright: EDGE_BRIGHTNESS.clamp(0.0, 1.0),
            edge_width: (EDGE_WIDTH * scale).max(1.0),
            blur: BLUR_AMOUNT.max(0.0) * scale,
            refraction: REFRACTION.max(0.0) * scale,
            refraction_width: REFRACTION_WIDTH.max(0.0) * scale,
            split: COLOUR_SPLIT.clamp(0.0, 1.0),
            text_shadow: TEXT_SHADOW.clamp(0.0, 1.0),
            lens_bend: LENS_BENDING.clamp(0.0, 2.0),
            lens_light: LENS_LIGHT.clamp(0.0, 1.0),
            unit: scale,
            paper_white: hdr.unwrap_or(80.0).max(1.0),
            lens,
            kind: match texel {
                Texel::Rgba16f => 2,
                Texel::Rgb10a2 if hdr.is_some() => 1,
                _ => 0,
            },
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

pub(super) fn off(set: Option<&str>) -> bool {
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
pub(super) struct Pass {
    format: DXGI_FORMAT,
    root: ID3D12RootSignature,
    card: ID3D12PipelineState,
}

impl Pass {
    /// `entry` is the function of [`SOURCE`] that draws the panel.
    pub(super) fn new(device: &ID3D12Device, format: DXGI_FORMAT, entry: windows::core::PCSTR) -> windows::core::Result<Pass> {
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
        let card = {
            let pixel = crate::host::compile(SOURCE, entry, s!("ps_5_1"))?;
            let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
            let mut blending = D3D12_BLEND_DESC::default();
            // The cover is only for the corners; the target's own alpha stays.
            let write = D3D12_COLOR_WRITE_ENABLE_RED.0 | D3D12_COLOR_WRITE_ENABLE_GREEN.0 | D3D12_COLOR_WRITE_ENABLE_BLUE.0;
            blending.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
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
                })?
            }
        };
        Ok(Pass { format, root, card })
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
        let made = std::thread::Builder::new().name("glass panel".into()).spawn(move || match Pass::new(&device, format, windows::core::s!("card")) {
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

/// The texture for a panel of one size over one back buffer format, and the views.
pub(super) struct Textures {
    pub(super) size: [u32; 2],
    pub(super) format: DXGI_FORMAT,
    behind: ID3D12Resource,
    /// How the shader reads it.
    view: ID3D12DescriptorHeap,
    /// How the back buffer is drawn into: written anew each time.
    target: ID3D12DescriptorHeap,
}

/// The description of `behind`.
fn description([width, height]: [u32; 2], format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

/// The video memory it takes.
pub(super) fn video_memory(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> u64 {
    // SAFETY: a plain query.
    unsafe { device.GetResourceAllocationInfo(0, &[description(size, format)]) }.SizeInBytes
}

impl Textures {
    /// What a list that draws with them reads. (A cast to what they all are cannot fail.)
    pub(super) fn kept(&self) -> impl Iterator<Item = ID3D12Pageable> {
        [self.behind.cast(), self.view.cast(), self.target.cast()].into_iter().flatten()
    }

    pub(super) fn new(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> windows::core::Result<Textures> {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // In the state it is in between two frames.
        // SAFETY: plain creation of a texture.
        unsafe {
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &description(size, format),
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut made,
            )?
        };
        let behind = made.ok_or_else(windows::core::Error::empty)?;
        crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &behind);
        let heap_of = |kind, flags| D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, Flags: flags, NodeMask: 0 };
        // SAFETY: plain creations; the view is written into the one slot of a heap of ours.
        unsafe {
            let view: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&heap_of(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE))?;
            let target: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&heap_of(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, D3D12_DESCRIPTOR_HEAP_FLAG_NONE))?;
            let at = view.GetCPUDescriptorHandleForHeapStart();
            device.CreateShaderResourceView(&behind, None, at);
            crate::shows::wrote(at, Some(&behind), "as the glass panel's view");
            Ok(Textures { size, format, behind, view, target })
        }
    }
}

/// What the shader reads as `content`: what is on `panel`, and the shadow of it.
fn content_of(panel: &Panel, scale: f32) -> Vec<u8> {
    let pixels = draw::raster_clear(panel, scale);
    let shadow = draw::shadow(&pixels, draw::size(panel, scale)[0] as usize, SHADOW_SOFTNESS.max(0.0) * scale);
    let mut bytes = pixels.into_flattened();
    bytes.extend(shadow);
    // Whole words: the shader reads no less.
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes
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
    super::Art::let_go_fine();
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
        let bytes = content_of(panel, scale);
        let Some((content, data)) = host.upload_buffer(crate::hostmem::Pool::Upload, bytes.len() as u64) else {
            failed("memory for its text", None);
            return None;
        };
        // SAFETY: the new buffer, mapped, is as large as the bytes, and nothing reads it yet.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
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
    let look = Look::new(panel, [x, y], scale, texel, hdr);
    draw_card(&host.device, list, &pass, &card.textures, &card.content, back, &look);
    Some(card.textures.kept().chain(card.content.cast().ok()).collect())
}

/// Records the two steps. `look.at` and `look.size` are inside `back`, which
/// is a copy destination before and after.
pub(super) fn draw_card(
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
        let target = textures.target.GetCPUDescriptorHandleForHeapStart();
        device.CreateRenderTargetView(back, None, target);

        list.ResourceBarrier(&[change(back, COPY_TO, COPY_FROM)]);
        let part = D3D12_BOX { left: x, top: y, front: 0, right: x + width, bottom: y + height, back: 1 };
        list.CopyTextureRegion(&whole(&textures.behind), 0, 0, 0, &whole(back), Some(&part));
        list.ResourceBarrier(&[change(&textures.behind, COPY_TO, READ), change(back, COPY_FROM, DRAW)]);

        list.SetDescriptorHeaps(&[Some(textures.view.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetPipelineState(&pass.card);
        list.SetGraphicsRootDescriptorTable(0, textures.view.GetGPUDescriptorHandleForHeapStart());
        list.SetGraphicsRoot32BitConstants(1, LOOK_WORDS, std::ptr::from_ref(look).cast(), 0);
        list.SetGraphicsRootShaderResourceView(2, content.GetGPUVirtualAddress());
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.OMSetRenderTargets(1, Some(&target), false, None);
        list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: x as f32,
            TopLeftY: y as f32,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        list.RSSetScissorRects(&[RECT { left: x as i32, top: y as i32, right: (x + width) as i32, bottom: (y + height) as i32 }]);
        list.DrawInstanced(3, 1, 0, 0);

        list.ResourceBarrier(&[change(back, DRAW, COPY_TO), change(&textures.behind, READ, COPY_TO)]);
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
pub(super) mod tests;
