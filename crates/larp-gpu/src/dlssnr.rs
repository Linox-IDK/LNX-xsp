//! LNX-xsp: `LNX_DLSS_NR=1`, NVIDIA DLSS 5 neural rendering on the finished
//! picture. Experimental, off unless set.
//!
//! Our own take (learned from VODKA's `dlss/nr`, written anew): it runs in
//! the present's own copy, on the picture the title hands to the display,
//! only when that picture is plain 8-bit RGBA at the window's size (the model
//! takes that format, so the picture is copied in as it is, with no colour
//! pass of ours). Its guides are frame generation's copies of the frame's
//! depth and motion vectors (`crate::dlssfg::guides_for_nr`), which the
//! upscaler dispatch (our DLSS or FSR) gathers. Without them (a menu, a film,
//! the title's own upscaler) the picture is shown as it is.
//!
//! Needs NVIDIA's signed `nvngx_dlssnr.dll` in the DLSS model folder (`bin\dlss`),
//! an RTX card and a driver that has the feature. NGX feature 18 is reserved in
//! the public headers; the parameter names are the community's and may change.
//! Not done: frame generation on (the picture FG shows does not pass here),
//! HDR pictures, a smaller working size.
//!
//! Tuning: `LNX_DLSS_NR_INTENSITY` (0..1, default 1).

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

/// The feature and our two textures, for one picture size.
struct State {
    handle: usize,
    params: usize,
    size: [u32; 2],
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
/// Features (and textures) of an earlier picture size, with the present they were last used at.
static RETIRED: Mutex<Vec<(u64, State)>> = Mutex::new(Vec::new());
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
    // SAFETY: plain creation of a texture.
    match unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) } {
        Ok(()) => made,
        Err(e) => {
            tracing::warn!(error = %e, "DLSS neural rendering: a texture could not be made");
            None
        }
    }
}

/// The feature for `size`, made on `list`.
fn make(host: &Host, list: &ID3D12GraphicsCommandList, size: [u32; 2]) -> Option<State> {
    let ngx = crate::dlss::ngx()?;
    let mut params = std::ptr::null_mut();
    // SAFETY: the core's allocator and its out pointer.
    if !succeeded(unsafe { (ngx.allocate)(&mut params) }) || params.is_null() {
        give_up("NGX gave no parameter map");
        return None;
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
    let result = unsafe { (ngx.create)(list.as_raw(), FEATURE, params, &mut handle) };
    host.log_video_memory("right after the DLSS neural rendering feature is made");
    if !succeeded(result) || handle.is_null() {
        // SAFETY: a map from `allocate`.
        unsafe { (ngx.destroy)(params) };
        give_up(&format!(
            "the feature was not made ({result:#x}); is nvngx_dlssnr.dll (NVIDIA-signed) in bin\\dlss, \
             and the card an RTX one with a current driver?"
        ));
        return None;
    }
    let proxy = texture(host, size, false, PROXY_REST)?;
    let output = texture(host, size, true, OUTPUT_REST)?;
    tracing::info!(size = format_args!("{}x{}", size[0], size[1]), intensity = intensity(), "DLSS neural rendering: feature made");
    Some(State { handle: handle as usize, params: params as usize, size, proxy, output, reset: true })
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
    let size = [desc.Width as u32, desc.Height];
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
            // SAFETY: NGX's handle and map, no list in flight names them any more.
            unsafe {
                (ngx.release)(old.handle as *mut _);
                (ngx.destroy)(old.params as *mut _);
            }
            false
        });
        if state.as_ref().is_some_and(|s| s.size != size) {
            retired.extend(state.take().map(|old| (now, old)));
        }
    }
    if state.is_none() {
        *state = make(host, list, size);
    }
    let s = state.as_mut()?;
    let map = Map { params: s.params as *mut _, layout: ngx.layout };
    let depth = used(guides.render, extent(&guides.depth));
    let vectors = used(guides.vectors_size, extent(&guides.vectors));
    map.set_resource(c"DLSSNR.Color", s.proxy.as_raw());
    map.set_resource(c"DLSSNR.Depth", guides.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", guides.vectors.as_raw());
    map.set_resource(c"DLSSNR.Output", s.output.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"DLSSNR.DepthInverted", u32::from(guides.depth_inverted));
    map.set_u32(c"DLSSNR.Reset", u32::from(s.reset || guides.reset));
    region(&map, [c"DLSSNR.ColorSubrectBaseX", c"DLSSNR.ColorSubrectBaseY", c"DLSSNR.ColorSubrectWidth", c"DLSSNR.ColorSubrectHeight"], size);
    region(&map, [c"DLSSNR.OutputSubrectBaseX", c"DLSSNR.OutputSubrectBaseY", c"DLSSNR.OutputSubrectWidth", c"DLSSNR.OutputSubrectHeight"], size);
    region(&map, [c"DLSSNR.DepthSubrectBaseX", c"DLSSNR.DepthSubrectBaseY", c"DLSSNR.DepthSubrectWidth", c"DLSSNR.DepthSubrectHeight"], depth);
    region(&map, [c"DLSSNR.MVecSubrectBaseX", c"DLSSNR.MVecSubrectBaseY", c"DLSSNR.MVecSubrectWidth", c"DLSSNR.MVecSubrectHeight"], vectors);
    let scale = |v: f32| if v == 0.0 { 1.0 } else { v };
    map.set_f32(c"DLSSNR.MVecScaleX", scale(guides.vectors_scale[0]));
    map.set_f32(c"DLSSNR.MVecScaleY", scale(guides.vectors_scale[1]));
    tune(&map);
    // SAFETY: an open host list; our textures in their states of rest, the
    // picture readable as a copy source, the guides at frame generation's
    // rest (read by shaders).
    let result = unsafe {
        list.ResourceBarrier(&[
            transition(&s.proxy, PROXY_REST, D3D12_RESOURCE_STATE_COPY_DEST),
            transition(&s.output, OUTPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        list.CopyResource(&s.proxy, picture);
        list.ResourceBarrier(&[transition(&s.proxy, D3D12_RESOURCE_STATE_COPY_DEST, PROXY_REST)]);
        let result = (ngx.evaluate)(list.as_raw(), s.handle as *const _, map.params, std::ptr::null());
        // (The transition waits for the model's writes.)
        list.ResourceBarrier(&[transition(&s.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, OUTPUT_REST)]);
        result
    };
    s.reset = false;
    if !succeeded(result) {
        give_up(&format!("evaluating it failed ({result:#x})"));
        return None;
    }
    let runs = RUNS.fetch_add(1, Relaxed) + 1;
    if runs == 1 || runs % 18_000 == 0 {
        tracing::info!(runs, skipped = SKIPS.load(Relaxed), "DLSS neural rendering: pictures enhanced so far (skipped: no depth and motion vectors)");
    }
    Some(s.output.clone())
}
