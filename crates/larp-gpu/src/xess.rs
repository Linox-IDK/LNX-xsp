//! Intel XeSS super resolution in place of the title's FidelityFX upscaler
//! (`upscaler = xess`, never the default): the third answer of
//! [`crate::dlss`], whose entry points pass a context made for XeSS here.
//!
//! Intel's runtime is not part of this program and none is shipped: the
//! player puts `libxess.dll` of Intel's XeSS SDK in the folder `xess` beside
//! this program, beside the program itself, or in the folder
//! `LNX_XESS_PATH` names. Without it nothing is loaded and the menu says
//! what is missing; `LNX_XESS=0` does not look for it. It runs on any card
//! with Shader Model 6.4 (on Intel's own by its matrix units).
//!
//! The structures are Intel's public API (`xess.h`, `xess_d3d12.h`, packed
//! to 8). What the title states for FidelityFX is what XeSS takes, by both
//! developer guides: jitter in pixels within half a pixel and of the same
//! sign (`LNX_XESS_JITTER=negate` turns it round, should it look wrong),
//! motion vectors from this frame to the one before, scaled to pixels, the
//! exposure as a factor of the colour, and the pre-exposure to be taken out
//! of it. The inputs are readable by a compute shader and the output is
//! writable; the runtime records no barriers on them.
//!
//! An XeSS context is made at the first dispatch, for one output size,
//! quality and set of flags; another of these is a context made anew, and
//! the one before goes when the lists that recorded it have run. Should
//! the runtime fail, XeSS counts as missing from then on, and the title's
//! own upscaler is back at the frame reset this asks for
//! ([`crate::dlss::render_frame_begins`]).

use std::ffi::{CStr, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use windows::core::Interface;

use crate::object::This;

const DLL: &str = "libxess.dll";

/// `xess_context_handle_t`.
type Handle = *mut c_void;

/// `xess_d3d12_init_params_t`.
#[repr(C)]
struct InitParams {
    output: [u32; 2],
    quality: i32,
    flags: u32,
    creation_node: u32,
    visible_node: u32,
    buffer_heap: *mut c_void,
    buffer_heap_at: u64,
    texture_heap: *mut c_void,
    texture_heap_at: u64,
    pipelines: *mut c_void,
}

/// `xess_d3d12_execute_params_t`.
#[repr(C)]
struct ExecuteParams {
    color: *mut c_void,
    vectors: *mut c_void,
    depth: *mut c_void,
    exposure: *mut c_void,
    responsive: *mut c_void,
    output: *mut c_void,
    jitter: [f32; 2],
    exposure_scale: f32,
    reset: u32,
    render: [u32; 2],
    /// Where each picture starts in its texture: colour, motion vectors,
    /// depth, responsive mask, reserved, output.
    bases: [[u32; 2]; 6],
    descriptors: *mut c_void,
    descriptors_at: u32,
}

const _: () = {
    assert!(std::mem::size_of::<InitParams>() == 0x40);
    assert!(std::mem::offset_of!(InitParams, buffer_heap) == 0x18);
    assert!(std::mem::offset_of!(ExecuteParams, jitter) == 0x30);
    assert!(std::mem::offset_of!(ExecuteParams, bases) == 0x48);
    assert!(std::mem::offset_of!(ExecuteParams, descriptors) == 0x78);
    assert!(std::mem::size_of::<ExecuteParams>() == 0x88);
};

/// `xess_init_flags_t`.
const HIGH_RES_MV: u32 = 1 << 0;
const INVERTED_DEPTH: u32 = 1 << 1;
const EXPOSURE_TEXTURE: u32 = 1 << 2;
const LDR_COLOR: u32 = 1 << 6;
const JITTERED_MV: u32 = 1 << 7;
const AUTO_EXPOSURE: u32 = 1 << 8;

/// `FFX_UPSCALE_ENABLE_*`, what the title's context is made with.
const FFX_HDR: u32 = 1 << 0;
const FFX_DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const FFX_MV_JITTERED: u32 = 1 << 2;
const FFX_DEPTH_INVERTED: u32 = 1 << 3;
const FFX_AUTO_EXPOSURE: u32 = 1 << 5;

/// `xess_quality_settings_t`: each takes a render size from the output's
/// down to its own part of it, native anti-aliasing the output's alone.
const NATIVE: i32 = 106;
const ULTRA_QUALITY: i32 = 104;
const QUALITY: i32 = 103;
const BALANCED: i32 = 102;
const PERFORMANCE: i32 = 101;
const ULTRA_PERFORMANCE: i32 = 100;

/// The best quality that takes a render of this size (the guide's "Dynamic
/// range": from the output's own size to 1/1.5, 1/1.7, 1/2, 1/2.3 and 1/3).
fn quality_for(render: [u32; 2], output: [u32; 2]) -> i32 {
    if render == output {
        return NATIVE;
    }
    let part = |i: usize| output[i] as f32 / render[i].max(1) as f32;
    match part(0).max(part(1)) {
        r if r <= 1.5 => ULTRA_QUALITY,
        r if r <= 1.7 => QUALITY,
        r if r <= 2.0 => BALANCED,
        r if r <= 2.3 => PERFORMANCE,
        _ => ULTRA_PERFORMANCE,
    }
}

/// The init flags for the title's create flags.
fn flags_for(title: u32, exposure_given: bool) -> u32 {
    let said = |flag: u32, ours: u32| if title & flag != 0 { ours } else { 0 };
    let exposure = if title & FFX_AUTO_EXPOSURE != 0 || !exposure_given { AUTO_EXPOSURE } else { EXPOSURE_TEXTURE };
    said(FFX_DISPLAY_RESOLUTION_MV, HIGH_RES_MV)
        | said(FFX_MV_JITTERED, JITTERED_MV)
        | said(FFX_DEPTH_INVERTED, INVERTED_DEPTH)
        | if title & FFX_HDR == 0 { LDR_COLOR } else { 0 }
        | exposure
}

/// Where the runtime may be: in the folder `named`, else in `xess` beside
/// the program or beside it. Whole paths only, so that Windows never looks
/// for the name in folders of its own choice.
fn places(named: Option<&str>, program: Option<&Path>) -> Vec<PathBuf> {
    let folders = match named.map(str::trim).filter(|n| !n.is_empty()) {
        Some(named) => vec![PathBuf::from(named)],
        None => program.map_or(Vec::new(), |p| vec![p.join("xess"), p.to_owned()]),
    };
    folders.into_iter().filter(|f| f.is_absolute()).map(|f| f.join(DLL)).collect()
}

/// Loads the runtime from the first of `places` that has it.
fn open(places: &[PathBuf]) -> Result<usize, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    let Some(path) = places.iter().find(|p| p.is_file()) else {
        let at = places.first().map_or("LNX_XESS_PATH is not a whole path".to_owned(), |p| p.display().to_string());
        return Err(format!("no {DLL} of Intel's XeSS SDK ({at})"));
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a terminated whole path, to a file the player put there.
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    if module.is_null() {
        return Err(format!("{} does not load ({})", path.display(), std::io::Error::last_os_error()));
    }
    Ok(module as usize)
}

type GetVersion = unsafe extern "C" fn(out: *mut [u16; 4]) -> i32;
type Create = unsafe extern "C" fn(device: *mut c_void, out: *mut Handle) -> i32;
type Init = unsafe extern "C" fn(context: Handle, params: *const InitParams) -> i32;
type Execute = unsafe extern "C" fn(context: Handle, list: *mut c_void, params: *const ExecuteParams) -> i32;
type Destroy = unsafe extern "C" fn(context: Handle) -> i32;
type SetScale = unsafe extern "C" fn(context: Handle, x: f32, y: f32) -> i32;
type SetExposure = unsafe extern "C" fn(context: Handle, scale: f32) -> i32;
type SetLogging = unsafe extern "C" fn(context: Handle, level: i32, callback: Message) -> i32;
/// `xess_app_log_callback_t`.
type Message = unsafe extern "C" fn(text: *const std::ffi::c_char, level: i32);

/// The runtime's exports.
struct Api {
    create: Create,
    init: Init,
    execute: Execute,
    destroy: Destroy,
    vectors_scale: SetScale,
    exposure_multiplier: SetExposure,
    logging: SetLogging,
}

static API: OnceLock<Api> = OnceLock::new();
/// The runtime's answer, at the first ask.
static PREPARED: OnceLock<Result<String, String>> = OnceLock::new();
/// A call failed: not used again in this run.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// One caller of the runtime at a time: it is not thread-safe.
static CALLS: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    CALLS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `xess_result_t`: 0, or above for a warning.
fn worked(result: i32) -> bool {
    result >= 0
}

fn result_name(result: i32) -> String {
    let name = match result {
        2 => "the driver is older than the runtime wants",
        -1 => "the card is not supported",
        -2 => "the driver is not supported",
        -4 => "an argument it does not take",
        -5 => "out of video memory",
        -6 => "a device error",
        -11 => "it cannot load a library of its own",
        _ => return format!("result {result}"),
    };
    format!("{name} (result {result})")
}

/// Loads the runtime and asks it for a context on the host device, which it
/// refuses where it cannot run. Ok: the line to print; Err: why XeSS is not
/// there.
pub fn prepare() -> Result<String, String> {
    PREPARED.get_or_init(load).clone()
}

fn load() -> Result<String, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    if std::env::var("LNX_XESS").is_ok_and(|v| v.trim() == "0") {
        return Err("LNX_XESS=0".to_owned());
    }
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    let named = std::env::var("LNX_XESS_PATH").ok();
    let program = std::env::current_exe().ok();
    let module = open(&places(named.as_deref(), program.as_deref().and_then(Path::parent)))?;
    let export = |name: &CStr| {
        // SAFETY: a loaded module, never unloaded, and a terminated name.
        unsafe { GetProcAddress(module as _, name.as_ptr().cast()) }
            .map(|f| f as usize)
            .ok_or_else(|| format!("{DLL} has no {}", name.to_string_lossy()))
    };
    // SAFETY: the runtime's exports, of these signatures (`xess.h`,
    // `xess_d3d12.h`).
    let (version, api) = unsafe {
        (
            std::mem::transmute::<usize, GetVersion>(export(c"xessGetVersion")?),
            Api {
                create: std::mem::transmute::<usize, Create>(export(c"xessD3D12CreateContext")?),
                init: std::mem::transmute::<usize, Init>(export(c"xessD3D12Init")?),
                execute: std::mem::transmute::<usize, Execute>(export(c"xessD3D12Execute")?),
                destroy: std::mem::transmute::<usize, Destroy>(export(c"xessDestroyContext")?),
                vectors_scale: std::mem::transmute::<usize, SetScale>(export(c"xessSetVelocityScale")?),
                exposure_multiplier: std::mem::transmute::<usize, SetExposure>(export(c"xessSetExposureMultiplier")?),
                logging: std::mem::transmute::<usize, SetLogging>(export(c"xessSetLoggingCallback")?),
            },
        )
    };
    let _one = one_at_a_time();
    let mut v = [0u16; 4];
    // SAFETY: an out pointer to `xess_version_t`.
    unsafe { version(&mut v) };
    let mut handle: Handle = std::ptr::null_mut();
    // SAFETY: the host device and an out pointer.
    let result = unsafe { (api.create)(host.device.as_raw(), &mut handle) };
    if !handle.is_null() {
        // SAFETY: the context just made, used by nothing.
        unsafe { (api.destroy)(handle) };
    }
    let version = format!("{}.{}.{}", v[0], v[1], v[2]);
    if !worked(result) || handle.is_null() {
        return Err(format!("Intel XeSS {version} does not run here: {}", result_name(result)));
    }
    let _ = API.set(api);
    Ok(format!("Intel XeSS {version}{}", if result == 0 { String::new() } else { format!("; {}", result_name(result)) }))
}

/// XeSS can answer: [`prepare`] found the runtime, and no call failed since.
pub fn ready() -> bool {
    API.get().is_some() && !BROKEN.load(Relaxed)
}

/// A call failed: the title's own upscaler from the next frame reset on.
fn broke(what: &str, result: i32) {
    let why = format!("{what} failed: {}", result_name(result));
    if !BROKEN.swap(true, Relaxed) {
        tracing::error!("XeSS: {why}; not used again in this run, the title's own upscaler takes over");
    }
    crate::dlss::missing(crate::dlss::XESS, &why);
}

/// The runtime's messages, the first 50.
unsafe extern "C" fn message(text: *const std::ffi::c_char, level: i32) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if text.is_null() || SAID.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    // SAFETY: the runtime passes a terminated string, valid for the call.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    tracing::warn!(level, "XeSS: the runtime says: {}", text.trim_end());
}

/// What an XeSS context is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Made {
    output: [u32; 2],
    quality: i32,
    flags: u32,
}

/// What the last dispatch of an XeSS context left.
#[derive(Debug, Default)]
struct History {
    /// The title's dispatch that goes on from it, and when it was.
    next: Option<(u64, Instant)>,
}

impl History {
    fn starts_over(&self, dispatch: u64, now: Instant) -> bool {
        self.next.is_none_or(|(next, at)| {
            next != dispatch || crate::dlss::history_is_old(Some(now.saturating_duration_since(at)))
        })
    }
}

/// A context of the runtime's. Destroyed when the last share goes: the
/// title's context's, and each host list's that recorded a dispatch of it
/// ([`crate::host::HostList::hold`]), let go once it has run.
struct Runtime {
    handle: Handle,
    made: Made,
    history: Mutex<History>,
}

// SAFETY: the runtime's handle, used under `CALLS`.
unsafe impl Send for Runtime {}
// SAFETY: as above.
unsafe impl Sync for Runtime {}

impl Drop for Runtime {
    fn drop(&mut self) {
        let Some(api) = API.get() else { return };
        let _one = one_at_a_time();
        // SAFETY: a context the runtime made, used by nothing still to run.
        let result = unsafe { (api.destroy)(self.handle) };
        if !worked(result) {
            tracing::warn!(result, "XeSS: a context could not be destroyed");
        }
    }
}

impl Runtime {
    fn make(made: Made) -> Option<Runtime> {
        let _zone = larp_tracy::zone!("upscaler: XeSS context");
        let (api, host) = (API.get()?, crate::host::host()?);
        host.log_video_memory("right before the XeSS context is made");
        let mut handle: Handle = std::ptr::null_mut();
        let one = one_at_a_time();
        // SAFETY: the host device and an out pointer.
        let result = unsafe { (api.create)(host.device.as_raw(), &mut handle) };
        if !worked(result) || handle.is_null() {
            drop(one);
            broke("making a context", result);
            return None;
        }
        let params = InitParams {
            output: made.output,
            quality: made.quality,
            flags: made.flags,
            creation_node: 1,
            visible_node: 1,
            buffer_heap: std::ptr::null_mut(),
            buffer_heap_at: 0,
            texture_heap: std::ptr::null_mut(),
            texture_heap_at: 0,
            pipelines: std::ptr::null_mut(),
        };
        // SAFETY: the context just made, a callback that lives as long as
        // the program, and parameters alive for the call.
        let result = crate::vramwho::measure(crate::vramwho::Who::Upscaler, || unsafe {
            (api.logging)(handle, 2, message);
            (api.init)(handle, &params)
        });
        drop(one);
        // (From here on the context goes with this.)
        let runtime = Runtime { handle, made, history: Mutex::default() };
        host.log_video_memory("right after the XeSS context is made");
        if !worked(result) {
            broke("setting a context up", result);
            return None;
        }
        tracing::info!(
            output = format_args!("{}x{}", made.output[0], made.output[1]),
            quality = made.quality,
            flags = format_args!("{:#x}", made.flags),
            "XeSS: context made"
        );
        Some(runtime)
    }
}

/// The XeSS side of a context the title made; the runtime's is made at the
/// first dispatch.
#[derive(Default)]
pub(crate) struct Context {
    runtime: Mutex<Option<Arc<Runtime>>>,
}

fn negate_jitter() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LNX_XESS_JITTER").is_ok_and(|v| v.trim() == "negate"))
}

/// `ffxDispatch` on an XeSS context: the title's `desc` (its
/// `dispatch`-th) recorded into its host list where the dispatch stands,
/// then the layer's sharpening ([`crate::sharpen`]).
pub(crate) fn dispatch(ctx: &Context, title_flags: u32, desc: *const u8, dispatch: u64, title_list: This) -> u32 {
    use crate::fsr::{DispatchUpscale, OUTPUT, REQUIRED};
    let _zone = larp_tracy::zone!("upscaler: XeSS dispatch");
    // SAFETY: the title's description of this type.
    let title = unsafe { desc.cast::<DispatchUpscale>().read_unaligned() };
    let Some(api) = API.get().filter(|_| ready()) else { return crate::ffx::ERROR };
    if !crate::list::go_direct(title_list, crate::computegate::Class::ForeignEvaluate) {
        return crate::ffx::ERROR;
    }
    let mut code = crate::ffx::ERROR;
    crate::list::with_state(title_list, |list, state| {
        let named = title.resources.map(|r| r.resource as This);
        let exposure_at = 3;
        // The masks (4, 5) are not passed: Intel's guide advises them only
        // where they are seen to help.
        let used = |i: usize| i <= exposure_at || i == OUTPUT;
        let host: Vec<_> = (0..title.resources.len())
            .map(|i| match i {
                OUTPUT => crate::dlss::output_resource(list, named[i]),
                i if used(i) => crate::dlss::input_resource(list, named[i]),
                _ => None,
            })
            .collect();
        let missing: Vec<usize> = REQUIRED.into_iter().chain([OUTPUT]).filter(|&i| host[i].is_none()).collect();
        if !missing.is_empty() {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    ?missing,
                    "XeSS: a dispatch recorded nothing; a resource the title named (by its place: colour 0, depth 1, \
                     motion vectors 2, output 6) has no host copy, and the output keeps what it had (said once)"
                );
            }
            return;
        }
        let raw = |i: usize| host[i].map_or(std::ptr::null_mut(), |r| r.as_raw());
        let made = Made {
            output: title.upscale,
            quality: quality_for(title.render, title.upscale),
            flags: flags_for(title_flags, host[exposure_at].is_some()),
        };
        let (runtime, old) = {
            let mut slot = ctx.runtime.lock().unwrap_or_else(|e| e.into_inner());
            match &*slot {
                Some(r) if r.made == made => (Some(r.clone()), None),
                _ => {
                    let new = Runtime::make(made).map(Arc::new);
                    (new.clone(), std::mem::replace(&mut *slot, new))
                }
            }
        };
        // Lists still to run hold shares of their own.
        drop(old);
        let Some(runtime) = runtime else { return };
        crate::cardzones::own_all(list, "layer: upscaler evaluate (XeSS)"); // `LARP_CARD_TIMES=all`
        let moved = crate::fsr::to_move(&title, used);
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, from, to);
        }
        let jitter = crate::dlss::sanitize_jitter(title.jitter);
        let scale = crate::dlss::sanitize_mv_scale(title.vectors_scale);
        let (pre_exposure, _) = crate::dlss::sanitize_scalars(title.pre_exposure, title.frame_ms);
        let now = Instant::now();
        let mut history = runtime.history.lock().unwrap_or_else(|e| e.into_inner());
        let reset = title.reset != 0 || history.starts_over(dispatch, now);
        let params = ExecuteParams {
            color: raw(0),
            vectors: raw(2),
            depth: raw(1),
            exposure: if made.flags & EXPOSURE_TEXTURE != 0 { raw(exposure_at) } else { std::ptr::null_mut() },
            responsive: std::ptr::null_mut(),
            output: raw(OUTPUT),
            jitter: if negate_jitter() { jitter.map(|j| -j) } else { jitter },
            exposure_scale: 1.0,
            reset: u32::from(reset),
            render: title.render,
            bases: [[0; 2]; 6],
            descriptors: std::ptr::null_mut(),
            descriptors_at: 0,
        };
        let result = {
            let _one = one_at_a_time();
            // SAFETY: a context set up, an open host list and live host
            // resources, in the states the guide asks for.
            unsafe {
                (api.vectors_scale)(runtime.handle, scale[0], scale[1]);
                (api.exposure_multiplier)(runtime.handle, 1.0 / pre_exposure);
                (api.execute)(runtime.handle, list.list.as_raw(), &params)
            }
        };
        history.next = worked(result).then_some((dispatch.wrapping_add(1), now));
        drop(history);
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, to, from);
        }
        // The runtime left the list in a state of its own.
        state.after_foreign(list);
        // The list's run needs the context: destroyed only after it.
        list.hold(Box::new(runtime));
        if !worked(result) {
            broke("upscaling", result);
            return;
        }
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!("XeSS: it does the upscaling");
        }
        code = crate::ffx::OK;
        crate::sharpen::record(list, state, raw(OUTPUT), title_flags & FFX_HDR != 0);
        // The frame's depth, motion vectors and camera, for the frame
        // generated at its present.
        crate::dlssfg::dispatched(
            list,
            title_list,
            &crate::dlssfg::Dispatched {
                depth: named[1],
                vectors: named[2],
                render: title.render,
                upscale: title.upscale,
                vectors_scale: title.vectors_scale,
                jitter: title.jitter,
                reset: title.reset != 0,
                planes: title.planes,
                fov: title.fov,
                depth_inverted: title_flags & FFX_DEPTH_INVERTED != 0,
                vectors_jittered: title_flags & FFX_MV_JITTERED != 0,
                vectors_at_output: title_flags & FFX_DISPLAY_RESOLUTION_MV != 0,
            },
        );
    });
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_quality_is_one_that_takes_the_render_size() {
        let at = |w, h| quality_for([w, h], [2560, 1440]);
        assert_eq!(at(2560, 1440), NATIVE);
        assert_eq!(at(2544, 1424), ULTRA_QUALITY, "native takes the output's own size alone");
        assert_eq!(at(1712, 960), ULTRA_QUALITY);
        assert_eq!(at(1520, 848), QUALITY);
        assert_eq!(at(1488, 832), BALANCED, "0.58 of the output");
        assert_eq!(at(1280, 720), BALANCED, "one half");
        assert_eq!(at(1120, 640), PERFORMANCE);
        assert_eq!(at(848, 480), ULTRA_PERFORMANCE);
        // By the side that is scaled most.
        assert_eq!(at(2560, 720), BALANCED);
    }

    #[test]
    fn the_flags_say_what_the_title_gives() {
        assert_eq!(flags_for(FFX_HDR | FFX_DEPTH_INVERTED, true), INVERTED_DEPTH | EXPOSURE_TEXTURE);
        assert_eq!(flags_for(FFX_HDR, false), AUTO_EXPOSURE);
        assert_eq!(flags_for(FFX_HDR | FFX_AUTO_EXPOSURE, true), AUTO_EXPOSURE, "asked by the title");
        assert_eq!(
            flags_for(FFX_DISPLAY_RESOLUTION_MV | FFX_MV_JITTERED, true),
            HIGH_RES_MV | JITTERED_MV | EXPOSURE_TEXTURE | LDR_COLOR
        );
    }

    #[test]
    fn the_runtime_is_looked_for_where_the_player_puts_it() {
        let program = Path::new(r"C:\play\bin");
        assert_eq!(
            places(None, Some(program)),
            [PathBuf::from(r"C:\play\bin\xess\libxess.dll"), PathBuf::from(r"C:\play\bin\libxess.dll")]
        );
        assert_eq!(places(Some(r"D:\intel"), Some(program)), [PathBuf::from(r"D:\intel\libxess.dll")]);
        // Windows looks a bare name up in its own folders: never asked.
        assert!(places(Some("intel"), Some(program)).is_empty());
        assert_eq!(places(Some("  "), Some(program)).len(), 2);
    }

    #[test]
    fn the_history_starts_over_after_a_gap() {
        let now = Instant::now();
        assert!(History::default().starts_over(1, now));
        let went = History { next: Some((8, now)) };
        assert!(!went.starts_over(8, now + Duration::from_millis(33)));
        assert!(went.starts_over(9, now + Duration::from_millis(33)), "a dispatch between was not ours");
        assert!(went.starts_over(8, now + Duration::from_secs(30)));
    }

    #[test]
    fn without_the_file_it_says_which() {
        let folder = std::env::temp_dir().join("lnx-no-xess-here");
        let why = open(&places(folder.to_str(), None)).err().expect("no such folder");
        assert!(why.contains("libxess.dll") && why.contains("lnx-no-xess-here"), "{why}");
    }
}
