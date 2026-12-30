//! LNX-xsp: `LNX_DLSS_NR=1`, NVIDIA DLSS 5 neural rendering on the finished
//! picture. Experimental, off unless set.
//!
//! Our own take (learned from VODKA's `dlss/nr`, written anew): it runs in
//! the present's own copy, on the picture the title hands to the display,
//! only when that picture is plain 8-bit RGBA at the window's size (the model
//! takes that format). At full size the model reads a copy. At smaller sizes a
//! filtered proxy drives a lighting correction on the original. Its guides are the frame's
//! depth and motion vectors (`crate::dlssfg::guides_for_nr`), which the
//! upscaler dispatch (our DLSS or FSR) gathers. Without them (a menu, a film,
//! the title's own upscaler) the picture is shown as it is.
//!
//! Needs NVIDIA's signed `nvngx_dlssnr.dll` in the DLSS model folder (`bin\dlss`),
//! an RTX card and a driver that has the feature. NGX feature 18 is reserved in
//! the public headers; the parameter names are the community's and may change.
//! Not done: frame generation on (the picture FG shows does not pass here),
//! HDR pictures.
//!
//! Tuning: `LNX_DLSS_NR_INTENSITY` (0..1, default 1).
//!
//! `LNX_DLSS_NR_LAYERS=2` or `3`: the model a second and a third time over its
//! own picture, each a feature of its own with its own history. A stronger
//! change for much more time and video memory (about 400 MB a layer at
//! 2560x1440). If a layer cannot be made or run, those before it stay.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use crate::dlss::{Map, succeeded};
use crate::host::{Host, transition};

/// `NVSDK_NGX_Feature_Reserved18`: neural rendering.
const FEATURE: i32 = 18;

/// The model's input, between presents: read by the model.
const PROXY_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// The model's output, between presents: copied to the back buffer.
const OUTPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

/// `LNX_DLSS_NR=1` (or `on`).
pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LNX_DLSS_NR").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!("DLSS neural rendering (LNX_DLSS_NR=1): on, experimental");
        }
        on
    })
}

fn intensity() -> f32 {
    static V: OnceLock<f32> = OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("LNX_DLSS_NR_INTENSITY")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(1.0, |v| v.clamp(0.0, 1.0))
    })
}

/// The most layers.
const MOST_LAYERS: u32 = 3;

/// "1 layer", "2 layers".
fn count(n: usize) -> String {
    format!("{n} layer{}", if n == 1 { "" } else { "s" })
}

/// `LNX_DLSS_NR_LAYERS`: how many times the model runs over one picture. One
/// unless more are asked for, at most [`MOST_LAYERS`].
fn layers_from(said: Option<&str>) -> u32 {
    said.and_then(|v| v.trim().parse::<u32>().ok()).map_or(1, |n| n.clamp(1, MOST_LAYERS))
}

fn layers() -> u32 {
    static V: OnceLock<u32> = OnceLock::new();
    *V.get_or_init(|| layers_from(std::env::var("LNX_DLSS_NR_LAYERS").ok().as_deref()))
}

fn working_size(full: [u32; 2]) -> [u32; 2] {
    static QUARTERS: OnceLock<u32> = OnceLock::new();
    let quarters = *QUARTERS.get_or_init(|| match std::env::var("LNX_DLSS_NR_SCALE").as_deref().map(str::trim) {
        Ok("0.5") => 2,
        Ok("0.75") => 3,
        _ => 4,
    });
    if quarters == 4 { full } else { full.map(|n| ((n * quarters + 16) / 32).max(1) * 8) }
}

// Each size owns immutable descriptor tables so later presents cannot overwrite
// descriptors still in flight. Keeping a private source also supports copy-only title textures.
struct Scaled {
    source: ID3D12Resource,
    result: ID3D12Resource,
    root: ID3D12RootSignature,
    pipelines: [ID3D12PipelineState; 2],
    heap: ID3D12DescriptorHeap,
    stride: u32,
}

impl Scaled {
    fn new(host: &Host, full: [u32; 2], proxy: &ID3D12Resource, output: &ID3D12Resource) -> Option<Self> {
        use windows::core::s;
        let source = texture(host, full, false, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let result = texture(host, full, true, OUTPUT_REST)?;
        let shader = include_str!("dlssnr_scale.hlsl");
        let down = crate::host::compile(shader, s!("downsample"), s!("cs_5_1")).ok()?;
        let resolve = crate::host::compile(shader, s!("resolve"), s!("cs_5_1")).ok()?;
        // SAFETY: both shaders embed the same root signature. The device consumes
        // live bytecode and each descriptor references a texture kept by this state.
        unsafe {
            let device = &host.device;
            let root: ID3D12RootSignature = device.CreateRootSignature(0, &down).ok()?;
            let pipeline = |code: &[u8]| device.CreateComputePipelineState::<ID3D12PipelineState>(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            }).ok();
            let pipelines = [pipeline(&down)?, pipeline(&resolve)?];
            let ty = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
            let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: ty, NumDescriptors: 8, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0,
            }).ok()?;
            let stride = device.GetDescriptorHandleIncrementSize(ty);
            let start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + i * stride as usize };
            for (i, input) in [(0, &source), (1, &source), (2, &source), (4, &source), (5, proxy), (6, output)] {
                device.CreateShaderResourceView(input, None, at(i));
            }
            device.CreateUnorderedAccessView(proxy, None::<&ID3D12Resource>, None, at(3));
            device.CreateUnorderedAccessView(&result, None::<&ID3D12Resource>, None, at(7));
            Some(Self { source, result, root, pipelines, heap, stride })
        }
    }

    fn dispatch(&self, list: &ID3D12GraphicsCommandList, resolve: bool, size: [u32; 2]) {
        // SAFETY: the tables and pipelines live with the textures through retirement.
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipelines[usize::from(resolve)]);
            let mut table = self.heap.GetGPUDescriptorHandleForHeapStart();
            if resolve { table.ptr += 4 * u64::from(self.stride); }
            list.SetComputeRootDescriptorTable(0, table);
            list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
    }
}

/// One instance of the model: NGX's handle, with a history of its own, and its map.
struct Feature {
    handle: usize,
    params: usize,
}

/// The model once more, over the picture of the layer before.
struct Layer {
    feature: Feature,
    /// The picture of the layer before, which this one reads. At rest in UNORDERED_ACCESS.
    between: ID3D12Resource,
}

/// What is let go once no list in flight names it.
struct Gone {
    more: Vec<Layer>,
    whole: Option<State>,
}

// SAFETY: as [`State`].
unsafe impl Send for Gone {}

impl Gone {
    fn features(&self) -> impl Iterator<Item = &Feature> {
        let whole = self.whole.iter().flat_map(|s| std::iter::once(&s.first).chain(s.more.iter().map(|m| &m.feature)));
        self.more.iter().map(|m| &m.feature).chain(whole)
    }
}

/// The features and their textures for one presentation size.
struct State {
    first: Feature,
    /// The layers after the first, in their order.
    more: Vec<Layer>,
    size: [u32; 2],
    scaled: Option<Scaled>,
    proxy: ID3D12Resource,
    output: ID3D12Resource,
    reset: bool,
}

// SAFETY: a handle and a map of NGX's, used only under `crate::dlss::lock`,
// and COM resources that may move between threads.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Once making or running it failed for good: the picture is shown as it is.
static GIVEN_UP: AtomicBool = AtomicBool::new(false);
static RUNS: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
/// Features (and textures) of an earlier picture size, and layers that did not run, with the present they were last used at.
static RETIRED: Mutex<Vec<(u64, Gone)>> = Mutex::new(Vec::new());
static SKIPS: AtomicU64 = AtomicU64::new(0);

fn give_up(why: &str) {
    if !GIVEN_UP.swap(true, Relaxed) {
        tracing::warn!("DLSS neural rendering: off for this run: {why}");
    }
}

fn texture(host: &Host, size: [u32; 2], uav: bool, state: D3D12_RESOURCE_STATES) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    let _slow = crate::slowmake::texture(crate::slowmake::What::FrameGen, &desc); // `LNX_SLOW_MAKE`
    // SAFETY: plain creation of a texture.
    match unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) } {
        Ok(()) => made,
        Err(e) => {
            tracing::warn!(error = %e, "DLSS neural rendering: a texture could not be made");
            None
        }
    }
}

/// An instance of the model for a picture of `size`, made on `list`, or why not.
fn feature(host: &Host, list: &ID3D12GraphicsCommandList, size: [u32; 2]) -> Result<Feature, String> {
    let ngx = crate::dlss::ngx().ok_or("NGX is not loaded")?;
    let mut params = std::ptr::null_mut();
    // SAFETY: the core's allocator and its out pointer.
    if !succeeded(unsafe { (ngx.allocate)(&mut params) }) || params.is_null() {
        return Err("NGX gave no parameter map".into());
    }
    let map = Map { params, layout: ngx.layout };
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"DLSSNR.Hint.Render.Preset", 0);
    tune(&map);
    // No interface, mask or back buffer planes of ours.
    for name in [c"DLSSNR.ControlMask", c"DLSSNR.UI", c"DLSSNR.UIAlpha", c"DLSSNR.Backbuffer"] {
        map.set_resource(name, std::ptr::null_mut());
    }
    let mut handle = std::ptr::null_mut();
    host.log_video_memory("right before the DLSS neural rendering feature is made");
    // SAFETY: an open host list, a map of the core's and its out pointer.
    let result = crate::vramwho::measure(crate::vramwho::Who::Upscaler, || unsafe { (ngx.create)(list.as_raw(), FEATURE, params, &mut handle) });
    host.log_video_memory("right after the DLSS neural rendering feature is made");
    if !succeeded(result) || handle.is_null() {
        // SAFETY: a map from `allocate`.
        unsafe { (ngx.destroy)(params) };
        return Err(format!(
            "the feature was not made ({result:#x}); is nvngx_dlssnr.dll (NVIDIA-signed) in bin\\dlss, \
             and the card an RTX one with a current driver?"
        ));
    }
    Ok(Feature { handle: handle as usize, params: params as usize })
}

/// One more layer for a picture of `size`.
fn one_more(host: &Host, list: &ID3D12GraphicsCommandList, size: [u32; 2]) -> Result<Layer, String> {
    let between = texture(host, size, true, D3D12_RESOURCE_STATE_UNORDERED_ACCESS).ok_or("no texture between the layers")?;
    Ok(Layer { feature: feature(host, list, size)?, between })
}

/// The features and textures for `size`, made on `list`.
fn make(host: &Host, list: &ID3D12GraphicsCommandList, full: [u32; 2], size: [u32; 2]) -> Option<State> {
    let smaller = full != size;
    let proxy = texture(host, size, smaller, PROXY_REST)?;
    let output = texture(host, size, true, OUTPUT_REST)?;
    let scaled = if smaller {
        Some(Scaled::new(host, full, &proxy, &output).or_else(|| { give_up("could not create the scaling passes"); None })?)
    } else { None };
    let first = feature(host, list, size).map_err(|why| give_up(&why)).ok()?;
    // As many as can be made: the first that cannot ends it.
    let mut more = Vec::new();
    while 1 + more.len() < layers() as usize {
        match one_more(host, list, size) {
            Ok(layer) => more.push(layer),
            Err(why) => {
                tracing::warn!("DLSS neural rendering: {} only, layer {} was not made: {why}", count(1 + more.len()), 2 + more.len());
                break;
            }
        }
    }
    tracing::info!(size = format_args!("{}x{}", size[0], size[1]), intensity = intensity(), layers = 1 + more.len(), "DLSS neural rendering: feature made");
    Some(State { first, more, size: full, scaled, proxy, output, reset: true })
}

fn tune(map: &Map) {
    map.set_f32(c"DLSSNR.Intensity", intensity());
    map.set_u32(c"DLSSNR.Style", 0);
    map.set_f32(c"DLSSNR.LocalStructureStrength", 1.0);
    map.set_f32(c"DLSSNR.LocalToneStrength", 0.0);
    map.set_f32(c"DLSSNR.SkinStructureStrength", -1.0);
    map.set_u32(c"DLSSNR.UseAutoMask", 1);
}

fn region(map: &Map, names: [&std::ffi::CStr; 4], size: [u32; 2]) {
    map.set_u32(names[0], 0);
    map.set_u32(names[1], 0);
    map.set_u32(names[2], size[0]);
    map.set_u32(names[3], size[1]);
}

fn extent(texture: &ID3D12Resource) -> [u32; 2] {
    // SAFETY: a live resource.
    let desc = unsafe { texture.GetDesc() };
    [desc.Width as u32, desc.Height]
}

/// The part of a guide the frame uses: what it said, within the texture.
fn used(said: [u32; 2], texture: [u32; 2]) -> [u32; 2] {
    let side = |s: u32, t: u32| if s == 0 { t } else { s.min(t) };
    [side(said[0], texture[0]), side(said[1], texture[1])]
}

/// Called by the present's copy with `picture` readable as a copy source and
/// `list` open: records the model over it and gives the texture to show in
/// its place (in COPY_SOURCE), or None to show the picture as it is.
/// Whether the model was given up for this run.
pub(crate) fn given_up() -> bool {
    GIVEN_UP.load(Relaxed)
}

/// Wanted and not given up: the picture still goes through the model.
pub(crate) fn running() -> bool {
    wanted() && !given_up()
}

pub(crate) fn run(host: &Host, list: &ID3D12GraphicsCommandList, picture: &ID3D12Resource) -> Option<ID3D12Resource> {
    if !wanted() || GIVEN_UP.load(Relaxed) {
        return None;
    }
    // SAFETY: a live resource.
    let desc = unsafe { picture.GetDesc() };
    if desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM || desc.SampleDesc.Count != 1 {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(format = desc.Format.0, "DLSS neural rendering: the picture is not 8-bit RGBA; shown as it is (said once)");
        }
        return None;
    }
    if crate::dlss::upscaler() != crate::dlss::DLSS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("DLSS neural rendering: needs the upscaler on DLSS; shown as it is until then (said once)");
        }
        return None;
    }
    let Some(guides) = crate::dlssfg::guides_for_nr() else {
        SKIPS.fetch_add(1, Relaxed);
        return None;
    };
    let full = [desc.Width as u32, desc.Height];
    let size = working_size(full);
    let _ngx = crate::dlss::lock();
    let ngx = crate::dlss::ngx()?;
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let now = PRESENTS.fetch_add(1, Relaxed);
    {
        // Features of an earlier size, let go some presents after their last use.
        let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
        retired.retain(|(at, old)| {
            if now < at + 8 {
                return true;
            }
            for f in old.features() {
                // SAFETY: NGX's handle and map, no list in flight names them any more.
                unsafe {
                    (ngx.release)(f.handle as *mut _);
                    (ngx.destroy)(f.params as *mut _);
                }
            }
            false
        });
        if state.as_ref().is_some_and(|s| s.size != full) {
            retired.extend(state.take().map(|old| (now, Gone { more: Vec::new(), whole: Some(old) })));
        }
    }
    if state.is_none() {
        *state = make(host, list, full, size);
    }
    let s = state.as_mut()?;
    let depth = used(guides.render, extent(&guides.depth));
    let vectors = used(guides.vectors_size, extent(&guides.vectors));
    let reset = s.reset || guides.reset;
    // One run of a layer: `color` in, readable by shaders; `output` in UNORDERED_ACCESS.
    let evaluate = |f: &Feature, color: &ID3D12Resource, output: &ID3D12Resource| {
        let map = Map { params: f.params as *mut _, layout: ngx.layout };
        map.set_resource(c"DLSSNR.Color", color.as_raw());
        map.set_resource(c"DLSSNR.Depth", guides.depth.as_raw());
        map.set_resource(c"DLSSNR.MVec", guides.vectors.as_raw());
        map.set_resource(c"DLSSNR.Output", output.as_raw());
        map.set_u32(c"DLSSNR.Enabled", 1);
        map.set_u32(c"DLSSNR.Width", size[0]);
        map.set_u32(c"DLSSNR.Height", size[1]);
        map.set_u32(c"DLSSNR.DepthInverted", u32::from(guides.depth_inverted));
        map.set_u32(c"DLSSNR.Reset", u32::from(reset));
        region(&map, [c"DLSSNR.ColorSubrectBaseX", c"DLSSNR.ColorSubrectBaseY", c"DLSSNR.ColorSubrectWidth", c"DLSSNR.ColorSubrectHeight"], size);
        region(&map, [c"DLSSNR.OutputSubrectBaseX", c"DLSSNR.OutputSubrectBaseY", c"DLSSNR.OutputSubrectWidth", c"DLSSNR.OutputSubrectHeight"], size);
        region(&map, [c"DLSSNR.DepthSubrectBaseX", c"DLSSNR.DepthSubrectBaseY", c"DLSSNR.DepthSubrectWidth", c"DLSSNR.DepthSubrectHeight"], depth);
        region(&map, [c"DLSSNR.MVecSubrectBaseX", c"DLSSNR.MVecSubrectBaseY", c"DLSSNR.MVecSubrectWidth", c"DLSSNR.MVecSubrectHeight"], vectors);
        let scale = |v: f32| if v == 0.0 { 1.0 } else { v };
        map.set_f32(c"DLSSNR.MVecScaleX", scale(guides.vectors_scale[0]));
        map.set_f32(c"DLSSNR.MVecScaleY", scale(guides.vectors_scale[1]));
        tune(&map);
        // SAFETY: an open host list, the feature's own handle and map, and the
        // textures and guides named above in the states said.
        unsafe { (ngx.evaluate)(list.as_raw(), f.handle as *const _, map.params, std::ptr::null()) }
    };
    // SAFETY: an open host list; our textures in their states of rest, the
    // picture readable as a copy source, the guides at frame generation's
    // rest (read by shaders).
    let mut ran = s.more.len();
    let result = unsafe {
        if let Some(pass) = &s.scaled {
            list.CopyResource(&pass.source, picture);
            list.ResourceBarrier(&[
                transition(&pass.source, D3D12_RESOURCE_STATE_COPY_DEST, PROXY_REST),
                transition(&s.proxy, PROXY_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                transition(&s.output, OUTPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            ]);
            pass.dispatch(list, false, size);
            list.ResourceBarrier(&[transition(&s.proxy, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PROXY_REST)]);
        } else {
            list.ResourceBarrier(&[
                transition(&s.proxy, PROXY_REST, D3D12_RESOURCE_STATE_COPY_DEST),
                transition(&s.output, OUTPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            ]);
            list.CopyResource(&s.proxy, picture);
            list.ResourceBarrier(&[transition(&s.proxy, D3D12_RESOURCE_STATE_COPY_DEST, PROXY_REST)]);
        }
        // Each layer draws into the next one's input, the last into `output`.
        let into = |next: usize| s.more.get(next).map_or(&s.output, |m| &m.between);
        let result = evaluate(&s.first, &s.proxy, into(0));
        if succeeded(result) {
            for (i, layer) in s.more.iter().enumerate() {
                list.ResourceBarrier(&[transition(&layer.between, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PROXY_REST)]);
                let again = evaluate(&layer.feature, &layer.between, into(i + 1));
                if succeeded(again) {
                    list.ResourceBarrier(&[transition(&layer.between, PROXY_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
                    continue;
                }
                // The picture of the layer before is shown in its place.
                tracing::warn!("DLSS neural rendering: {} from here on, layer {} did not run ({again:#x})", count(1 + i), i + 2);
                list.ResourceBarrier(&[
                    transition(&layer.between, PROXY_REST, D3D12_RESOURCE_STATE_COPY_SOURCE),
                    transition(&s.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST),
                ]);
                list.CopyResource(&s.output, &layer.between);
                list.ResourceBarrier(&[
                    transition(&layer.between, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                    transition(&s.output, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                ]);
                ran = i;
                break;
            }
        }
        if let Some(pass) = &s.scaled {
            if succeeded(result) {
                list.ResourceBarrier(&[
                    transition(&s.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PROXY_REST),
                    transition(&pass.result, OUTPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                ]);
                pass.dispatch(list, true, full);
                list.ResourceBarrier(&[
                    transition(&pass.result, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, OUTPUT_REST),
                    transition(&s.output, PROXY_REST, OUTPUT_REST),
                ]);
            } else {
                list.ResourceBarrier(&[transition(&s.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, OUTPUT_REST)]);
            }
            list.ResourceBarrier(&[transition(&pass.source, PROXY_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
        } else {
            list.ResourceBarrier(&[transition(&s.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, OUTPUT_REST)]);
        }
        result
    };
    s.reset = false;
    if ran < s.more.len() {
        // Not tried again; what they hold on the card is let go once this list has run.
        let gone = Gone { more: s.more.split_off(ran), whole: None };
        RETIRED.lock().unwrap_or_else(|e| e.into_inner()).push((now, gone));
    }
    if !succeeded(result) {
        give_up(&format!("evaluating it failed ({result:#x})"));
        return None;
    }
    let runs = RUNS.fetch_add(1, Relaxed) + 1;
    if runs == 1 || runs % 18_000 == 0 {
        tracing::info!(runs, working_size = format_args!("{}x{}", size[0], size[1]), skipped = SKIPS.load(Relaxed), "DLSS neural rendering: pictures enhanced so far (skipped: no depth and motion vectors)");
    }
    Some(s.scaled.as_ref().map_or(&s.output, |pass| &pass.result).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_layer_unless_more_are_asked_for_and_never_over_three() {
        assert_eq!(layers_from(None), 1);
        assert_eq!(layers_from(Some("1")), 1);
        assert_eq!(layers_from(Some("2")), 2);
        assert_eq!(layers_from(Some(" 2 ")), 2);
        assert_eq!(layers_from(Some("3")), 3);
        assert_eq!(layers_from(Some("7")), 3);
        assert_eq!(layers_from(Some("0")), 1);
        assert_eq!(layers_from(Some("many")), 1);
        assert_eq!([1, 2].map(count), ["1 layer", "2 layers"]);
    }
}
