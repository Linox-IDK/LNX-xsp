//! The swap chain and the frame on it.

use super::*;

/// The swap chain formats a presented texture can be copied into: its own
/// family's.
pub(super) fn swap_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format.0 {
        27..=32 => DXGI_FORMAT_R8G8B8A8_UNORM,
        87 | 90 | 91 => DXGI_FORMAT_B8G8R8A8_UNORM,
        23..=25 => DXGI_FORMAT_R10G10B10A2_UNORM,
        9..=14 => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => return None,
    })
}

pub(super) const BUFFERS: u32 = 3;

/// `LARP_SWAP_BUFFERS` (2 to 4; unset: [`BUFFERS`]): the swap chain's back
/// buffers before the one Skodar adds. After a present on a flip-model swap
/// chain the queue does not begin what follows until the back buffer the
/// next present names is off the screen. With two that is the buffer shown
/// now, freed only once the present just made reaches the screen: the card
/// stood idle about 0.34 ms a frame after the present's copy, the most of
/// any one place (`LARP_CARD_TIMES=all`, 8 Dec 2026, "a list the queue had
/// and not begun, after layer: the present's copy"). With three it is the
/// buffer shown before that, already freed: three is the default since
/// it measured 4.3 ms a frame idle there with two and 2.1 ms with three
/// (1440p, frame generation 3x, 14 Dec 2026); `LARP_SWAP_BUFFERS=2` is the
/// old behavior. Back buffers are named by
/// `GetCurrentBackBufferIndex` at each present, so nothing else counts them.
pub(super) fn swap_buffers() -> u32 {
    static N: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        let text = std::env::var("LARP_SWAP_BUFFERS").unwrap_or_default();
        match text.trim() {
            "" => BUFFERS,
            t => match t.parse::<u32>() {
                Ok(n @ 2..=4) => {
                    tracing::info!("swap chain: {n} back buffers (LARP_SWAP_BUFFERS)");
                    n
                }
                _ => {
                    tracing::warn!("swap chain: LARP_SWAP_BUFFERS={t} is not 2, 3 or 4; {BUFFERS} back buffers");
                    BUFFERS
                }
            },
        }
    })
}

/// The swap chain's back buffers: one more where Skodar's Streamline presents through it.
pub(crate) fn swap_chain_buffer_count() -> u32 {
    crate::dlssfg::swap_chain_buffers(swap_buffers())
}

/// Whether the swap chain was made to present without waiting for the
/// screen's refresh and with tearing allowed (the system says it can:
/// `DXGI_FEATURE_PRESENT_ALLOW_TEARING`). A present that names it goes to the
/// screen when it is made, which a screen of variable refresh follows
/// (G-SYNC, FreeSync); one that does not is held to the fixed refresh, in a
/// window as on the whole screen. Set where the swap chain is made.
pub(super) static TEARING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) static OVERSIZED_SWAPCHAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The swap chain's flags, at its making and at every resize (which must
/// name them again).
pub(super) fn swap_chain_flags() -> DXGI_SWAP_CHAIN_FLAG {
    if TEARING.load(Ordering::Relaxed) { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING } else { DXGI_SWAP_CHAIN_FLAG(0) }
}

/// The flags of a present at interval 0 ([`TEARING`]).
pub(crate) fn present_flags() -> DXGI_PRESENT {
    if TEARING.load(Ordering::Relaxed) { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) }
}

pub(super) struct Presenter {
    pub(super) swap_chain: IDXGISwapChain3,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: DXGI_FORMAT,
    pub(super) copy: HostList,
    /// With presents sent ahead ([`late`]): a list for each
    /// present in the air, and the submission it last flew as (it is used
    /// again once that one has finished).
    pub(super) ahead: Vec<(HostList, u64)>,
    pub(super) hwnd: HWND,
    pub(super) meter: Meter,
}

impl Host {
    /// Shows `shown`, a title texture's host copy, as frame `frame` (saved
    /// if captures are on), with the planes `over` laid over it in their
    /// order (`crate::planes`); the window's picture has the size of the
    /// largest of them (of the first with `LARP_PRESENT_SIZE=output`,
    /// [`PresentSize`]). The title has handed them to the display, which
    /// on the host is the common layout (`crate::barriers`): the copy and
    /// the draws read them there, bracketed like any of the layer's own at
    /// a submission if they are not. `None` if nothing was shown; else, in
    /// diagnostics builds, whether the frame was black.
    pub(crate) fn present(
        &self,
        shown: &crate::resource::HostTexture,
        over: &[std::sync::Arc<crate::resource::HostTexture>],
        frame: u64,
    ) -> Option<bool> {
        let _zone = larp_tracy::zone!("present: copy and Present");
        presentq::title_frame(self);
        let texture = &shown.texture;
        // SAFETY: a live resource.
        let desc = unsafe { texture.GetDesc() };
        let Some(format) = swap_format(desc.Format) else {
            tracing::warn!(format = desc.Format.0, "present: a picture of this format cannot be presented");
            return None;
        };
        // The planes laid over the first, each with the format it is read
        // in: its own as the window has it.
        let over: Vec<(&crate::resource::HostTexture, DXGI_FORMAT, u32, u32)> = over
            .iter()
            .filter_map(|plane| {
                // SAFETY: a live resource.
                let of = unsafe { plane.texture.GetDesc() };
                let Some(viewed) = swap_format(of.Format) else {
                    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if !ONCE.swap(true, Ordering::Relaxed) {
                        tracing::warn!(format = of.Format.0, "present: a plane of this format is not shown (said once)");
                    }
                    return None;
                };
                Some((&**plane, viewed, of.Width as u32, of.Height))
            })
            .collect();
        let own = (desc.Width as u32, desc.Height);
        let largest = over.iter().fold(own, |(w, h), plane| (w.max(plane.2), h.max(plane.3)));
        // LARP_PRESENT_SIZE=output: the picture has the first plane's size
        // (the title's back buffer, the output); larger planes are drawn
        // into it scaled down once ([`PresentSize`]).
        let mode = present_size();
        let (width, height) = if mode == PresentSize::Output { own } else { largest };
        // The first plane is copied where it has the picture's size, and
        // drawn stretched where it has not.
        let whole = own == (width, height) && !crate::planes::exposure_active();
        if !over.is_empty() {
            static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !ONCE.swap(true, Ordering::Relaxed) {
                tracing::debug!(
                    first = ?own,
                    over = ?over.iter().map(|plane| (plane.2, plane.3)).collect::<Vec<_>>(),
                    picture = ?(width, height),
                    frame,
                    "present: the title presents more than one plane; the later ones are blended over the first"
                );
            }
        }
        let mut presenter = self.presenter.lock().unwrap_or_else(|e| e.into_inner());
        // The window the swap chain was made for can be destroyed after it
        // (#1325: the title's first window went at frame 3 and another took
        // its place). Presents to a dead window show nothing, so the visible
        // one stayed white: make the swap chain again for the current window.
        if let Some(p) = presenter.as_ref()
            && !window_alive(p.hwnd)
        {
            tracing::warn!(
                hwnd = format_args!("{:p}", p.hwnd.0),
                frame,
                "swap chain: its window was destroyed; making it again for the title's current window"
            );
            // As before a resize: nothing of ours still holds a back buffer.
            settle_now(WHY_SYNC);
            crate::dlssfg::before_resize();
            // Not the window shown in any more: until a swap chain is made
            // for another, the helpers that read it find none.
            SHOWN_IN.store(0, Ordering::Release);
            *presenter = None;
        }
        if presenter.is_none() {
            *presenter = match self.presenter(width, height, format) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!(error = %e, "swap chain: not made");
                    return None;
                }
            };
        }
        let p = presenter.as_mut()?;
        if mode != PresentSize::Stock && !PRESENT_SIZES_SAID.load(Ordering::Relaxed) {
            say_present_sizes(mode, p.hwnd, own, &over.iter().map(|plane| (plane.2, plane.3)).collect::<Vec<_>>(), largest);
        }
        if (p.width, p.height, p.format) != (width, height, format) {
            // Presents sent ahead hold back buffers until they have run.
            settle_now(WHY_SYNC);
            crate::dlssfg::before_resize();
            // (`LARP_PRESENT_QUEUE=1`: the present queue's presents too.)
            presentq::idle(self);
            // SAFETY: no back buffer is held; every submission was waited for.
            let resized = crate::vramwho::measure(crate::vramwho::Who::SwapChain, || unsafe {
                p.swap_chain
                    .ResizeBuffers(swap_chain_buffer_count(), width, height, format, swap_chain_flags())
            });
            match resized {
                Ok(()) => {
                    (p.width, p.height, p.format) = (width, height, format);
                    crate::hdr::apply_swap_chain(&p.swap_chain, format);
                    tracing::info!(
                        width,
                        height,
                        format = format.0,
                        frame,
                        "swap chain: buffers made again for another size or format"
                    );
                    self.log_video_memory("right after the swap chain's buffers were made again");
                }
                Err(e) => {
                    tracing::warn!(error = %e, width, height, "swap chain: not resized");
                    return None;
                }
            }
        }
        // Frame generation shows the frame itself, behind the frames it
        // generates before it, unless the frame is read back at once.
        let read_now = crate::capture::wanted(frame) || crate::capture::listed(frame);
        let laid: Vec<crate::dlssfg::Over> = over.iter().map(|plane| (plane.0, plane.1)).collect();
        if crate::dlssfg::present(self, &p.swap_chain, shown, &laid, [own.0, own.1], [width, height], format, read_now) {
            p.meter.frame(p.hwnd);
            return Some(false);
        }
        // `LARP_PRESENT_QUEUE=1`: the graphics queue goes behind the last
        // present before a list of ours writes a buffer of the swap chain.
        presentq::behind(self);
        // SAFETY: our swap chain, list and a live source texture.
        unsafe {
            let index = p.swap_chain.GetCurrentBackBufferIndex();
            let Ok(back) = p.swap_chain.GetBuffer::<ID3D12Resource>(index) else {
                return None;
            };
            presentq::back_buffer_written(self);
            // Sent ahead ([`late`]) unless the frame is to be
            // read back at once (a saved or listed frame): then a list of
            // its own, one whose last flight has finished or a new one.
            let mut air = 0;
            let slot = if late() && !read_now {
                let finished = FINISHED.load(Ordering::Acquire);
                air = p.ahead.iter().filter(|(_, flown)| *flown > finished).count() as u64;
                p.ahead.iter().position(|(_, flown)| *flown <= finished).or_else(|| {
                    let list = self.new_list().ok()?;
                    list.close();
                    p.ahead.push((list, 0));
                    Some(p.ahead.len() - 1)
                })
            } else {
                None
            };
            let copy = match slot {
                Some(i) => &p.ahead[i].0,
                None => &p.copy,
            };
            copy.reset();
            let list = &copy.list;
            // Its card time under its own name; it goes with the
            // submission made of it below (`crate::cardzones::layer`).
            crate::cardzones::layer(list, false, "layer: the present's copy");
            // LNX-xsp: `LNX_FRAME_WARP=1`, the picture turned by the input newer than it, before the
            // panel and the planes are drawn over it. Not on a saved frame or a scaled picture. The
            // speckle filter and the exposure are drawn before the warp, so a warped frame has them
            // too and is copied whole.
            let warped = if crate::framewarp::active() {
                use crate::framewarp::{Miss, WarpPath, WarpWork};
                let inputs = if crate::dlssfg::generated_each() != 0 {
                    Err(Miss::FrameGeneration)
                } else if crate::dlssnr::running() {
                    Err(Miss::NeuralRendering) // (it reads the same inputs, later)
                } else {
                    crate::dlssfg::take_for_framewarp()
                };
                let out = inputs.and_then(|inputs| {
                    if read_now {
                        return Err(Miss::SavedFrame);
                    }
                    if own != (width, height) {
                        return Err(Miss::Scaled);
                    }
                    let mut work = WarpWork::default();
                    let target = crate::framewarp::record_warp(self, list, shown, [width, height], format, &inputs, WarpPath::Direct, &mut work);
                    let out = target.and_then(|_| work.output.clone().ok_or(Miss::Refused));
                    copy.hold(Box::new((inputs.depth, work)));
                    out
                });
                crate::framewarp::presented(out.as_ref().err().copied(), !over.is_empty());
                out.ok()
            } else {
                None
            };
            let whole = whole || warped.is_some();
            // LNX-xsp: `LNX_DLSS_NR=1` with the picture drawn (speckle filter, exposure) at its own
            // size: the model reads it by a copy, and its picture is drawn in its place.
            let nr = !whole && own == (width, height) && crate::dlssnr::running();
            let reads = if whole || nr { crate::barriers::ACCESS_COPY_SOURCE } else { crate::barriers::ACCESS_SHADER_RESOURCE };
            let (mut read, mut unread) = crate::barriers::bracket(shown, reads);
            for plane in &over {
                let (there, from) = crate::barriers::bracket(plane.0, crate::barriers::ACCESS_SHADER_RESOURCE);
                read.extend(there);
                unread.extend(from);
            }
            crate::barriers::record_textures(list, &read);
            // The picture: the first plane, then the others over it. With
            // planes drawn, a saved frame is read from the picture.
            let drawn = !whole || !over.is_empty();
            let mut state = D3D12_RESOURCE_STATE_PRESENT;
            let to = |state: &mut D3D12_RESOURCE_STATES, next: D3D12_RESOURCE_STATES| {
                list.ResourceBarrier(&[transition(&back, *state, next)]);
                *state = next;
            };
            if whole {
                // LNX-xsp: `LNX_DLSS_NR=1`, the model's picture in place of the title's.
                let enhanced = crate::dlssnr::run(self, list, texture);
                to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
                list.CopyResource(&back, warped.as_ref().or(enhanced.as_ref()).unwrap_or(texture));
            }
            let enhanced_drawn = if nr { crate::dlssnr::run(self, list, texture) } else { None };
            if nr && enhanced_drawn.is_none() {
                // The model skipped this picture: copied as it is (no filter this frame).
                to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
                list.CopyResource(&back, texture);
            }
            if drawn {
                to(&mut state, D3D12_RESOURCE_STATE_RENDER_TARGET);
                if let Some(out) = &enhanced_drawn {
                    list.ResourceBarrier(&[transition(out, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
                    crate::planes::record(self, list, &back, [width, height], format, out, windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM, false);
                    list.ResourceBarrier(&[transition(out, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                } else if !whole && !nr {
                    crate::planes::record(self, list, &back, [width, height], format, texture, format, false);
                }
                for plane in &over {
                    crate::planes::record(self, list, &back, [width, height], format, &plane.0.texture, plane.1, true);
                }
            }
            let capture = crate::capture::wanted(frame)
                .then(|| {
                    if drawn {
                        to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                        crate::capture::read_back(&self.device, list, &back)
                    } else {
                        crate::capture::read_back(&self.device, list, texture)
                    }
                })
                .flatten();
            if state != D3D12_RESOURCE_STATE_COPY_DEST {
                to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
            }
            // The layer's panel over the frame, if one shows.
            let overlay =
                if crate::overlay::shown() { crate::overlay::record(self, list, &back, format, width, height) } else { None };
            #[cfg(feature = "diagnostics")]
            let probe = if slot.is_some() { None } else { crate::capture::probe(&self.device, list, texture) };
            // Diagnostics: rows for the pass recorder's flash detector.
            #[cfg(feature = "diagnostics")]
            let rows = crate::passrec::rows(list, texture, frame);
            crate::barriers::record_textures(list, &unread);
            list.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PRESENT)]);
            crate::cardzones::layer_close(list);
            copy.close();
            let flown = match slot {
                Some(i) => {
                    let flown = self.execute_own(copy);
                    p.ahead[i].1 = flown;
                    flown
                }
                None => {
                    self.execute(&[copy]);
                    0
                }
            };
            // The buffer is left in the present state (= common) above.
            presentq::back_buffer_sent(self);
            presentq::handed(D3D12_RESOURCE_STATE_PRESENT);
            #[cfg(feature = "diagnostics")]
            crate::passrec::rows_sent(rows, flown);
            if let Some(panel) = overlay {
                // Until the list that copies from it has run.
                retire(panel);
            }
            if let Some((buffer, footprint)) = capture {
                crate::capture::save_read_back(frame, &buffer, &footprint);
            }
            {
                let _zone = larp_tracy::zone!("swap chain Present");
                presentq::before_present(self);
                let called = std::time::Instant::now();
                let _call = crate::stallstacks::present_call(); // `LARP_STALL_STACKS`: present_call_ms
                let _stutter = crate::stutters::wait(crate::stutters::Wait::Display);
                presented(self.present_swap_chain(&p.swap_chain));
                let took = called.elapsed();
                presentq::after_present(self);
                if flown != 0 {
                    present_ahead(flown, air, took);
                }
                crate::skodar::presented();
            }
            p.meter.frame(p.hwnd);
            #[cfg(feature = "diagnostics")]
            return Some(probe.is_some_and(|b| crate::capture::black(&b)));
            #[cfg(not(feature = "diagnostics"))]
            Some(false)
        }
    }

    /// The graphics queue's timestamps a second (`framewarp`'s GPU time).
    pub(crate) fn graphics_timestamp_frequency(&self) -> Option<u64> {
        // SAFETY: a live queue.
        unsafe { self.queues[crate::queues::GRAPHICS].GetTimestampFrequency() }.ok().filter(|&f| f > 0)
    }

    pub(super) fn presenter(
        &self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> windows::core::Result<Presenter> {
        let hwnd = match title_window() {
            Some(hwnd) => hwnd,
            None => window(width, height)?,
        };
        self.log_video_memory("right before the swap chain is made");
        // SAFETY: plain object creation for our window.
        unsafe {
            let mut factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            // With Streamline, its proxy: the swap chain made through it is
            // Streamline's, which presents and paces DLSS-G's frames.
            if let Some(proxy) = crate::streamline::upgrade_factory(&factory) {
                factory = proxy;
            }
            // Presents that the screen's refresh does not hold, where the
            // system has them ([`TEARING`]).
            let mut tearing = windows::core::BOOL(0);
            let asked = factory.cast::<IDXGIFactory5>().and_then(|f| {
                f.CheckFeatureSupport(
                    DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                    std::ptr::from_mut(&mut tearing).cast(),
                    std::mem::size_of::<windows::core::BOOL>() as u32,
                )
            });
            let no_tearing = std::env::var("LARP_NO_TEARING")
                .ok()
                .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"));
            // Also disable ALLOW_TEARING automatically if swap chain exceeds monitor resolution
            // (e.g., 3840x2160 on a 2560x1440@240Hz DSC display) to prevent No Signal on Alt+Enter.
            let oversized = {
                use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
                #[link(name = "user32")]
                unsafe extern "system" {
                    fn SetThreadDpiAwarenessContext(context: isize) -> isize;
                }
                /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
                const PER_MONITOR: isize = -4;
                // The monitor in its own pixels, as the swap chain's are, whatever
                // the process declared of itself (one that declared nothing is told
                // a monitor scaled by its DPI).
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let was = SetThreadDpiAwarenessContext(PER_MONITOR);
                let known = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool();
                if was != 0 {
                    SetThreadDpiAwarenessContext(was);
                }
                if known {
                    let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(0) as u32;
                    let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(0) as u32;
                    width > mw || height > mh
                } else {
                    false
                }
            };
            OVERSIZED_SWAPCHAIN.store(oversized, Ordering::Relaxed);
            TEARING.store(!no_tearing && !oversized && asked.is_ok() && tearing.as_bool(), Ordering::Relaxed);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: swap_chain_buffer_count(),
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: swap_chain_flags().0 as u32,
                ..Default::default()
            };
            // Through Skodar's (Streamline's) proxies where its frame generation runs.
            let proxied = crate::skodar::swap_chain_factory(&factory).map(|(proxy, queue)| {
                proxy.CreateSwapChainForHwnd(&queue, hwnd, &desc, None, None).and_then(|s| s.cast::<IDXGISwapChain3>())
            });
            let swap_chain = crate::vramwho::measure(crate::vramwho::Who::SwapChain, || -> windows::core::Result<_> { Ok(match proxied {
                Some(Ok(swap_chain)) => {
                    crate::skodar::swap_chain_made(true, None);
                    swap_chain
                }
                made => {
                    if let Some(Err(e)) = &made {
                        crate::skodar::swap_chain_made(false, Some(e));
                    }
                    factory
                        .CreateSwapChainForHwnd(&self.swap_chain_queue(), hwnd, &desc, None, None)?
                        .cast::<IDXGISwapChain3>()?
                }
            }) })?;
            crate::hdr::apply_swap_chain(&swap_chain, format);
            // DXGI's own Alt+Enter puts the swap chain into its full-screen
            // state, where a flip-model swap chain presents nothing until
            // its buffers are made again for the screen; ours follow the
            // title's picture. The layer takes the key itself
            // ([`alt_enter`]). On the factory the swap chain names as its
            // parent, which is the one whose association counts.
            let associated = swap_chain
                .GetParent::<IDXGIFactory1>()
                .and_then(|parent| parent.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER));
            if let Err(e) = associated {
                tracing::warn!(error = %e, "window: DXGI still handles Alt+Enter (its full-screen state shows nothing)");
            }
            SHOWN_IN.store(hwnd.0 as usize, Ordering::Release);
            caption_colours(hwnd.0 as isize);
            if FULLSCREEN.load(Ordering::Acquire) {
                send_fullscreen();
            }
            let copy = self.new_list()?;
            copy.close();
            tracing::info!(
                width,
                height,
                format = format.0,
                tearing = TEARING.load(Ordering::Relaxed),
                "swap chain: presenting to a window"
            );
            self.log_video_memory("right after the swap chain is made");
            Ok(Presenter {
                swap_chain,
                width,
                height,
                format,
                copy,
                ahead: Vec::new(),
                hwnd,
                meter: Meter::new(),
            })
        }
    }
}

/// `LARP_PRESENT_SIZE` (ours, read once): the size of the window's picture.
/// Unset: the largest of the planes the title presents, as it always was;
/// with the title's UI plane on at 3840x2160 for a 2560x1440 output that
/// is 4K, and the swap chain, the HUD-less copy and frame generation follow
/// it, and the desktop scales it back to the monitor. `output`: the first
/// plane's size, the title's back buffer, which is the output: the scene
/// is copied 1:1 and a larger plane (the UI) is drawn scaled down once with
/// an area filter (`crate::planes`); swap chain, HUD-less copy and frame
/// generation follow. `report`: as unset, with the one line of sizes
/// [`say_present_sizes`] (said with `output` too).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PresentSize {
    Stock,
    Output,
    Report,
}

pub(super) fn present_size() -> PresentSize {
    static MODE: std::sync::OnceLock<PresentSize> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_PRESENT_SIZE").as_deref().map(str::trim) {
        Ok("output") => PresentSize::Output,
        Ok("report") => PresentSize::Report,
        Ok("") | Err(_) => PresentSize::Stock,
        Ok(other) => {
            tracing::warn!(value = other, "LARP_PRESENT_SIZE: not output or report; presented as unset");
            PresentSize::Stock
        }
    })
}

/// Whether [`say_present_sizes`] has said its line.
pub(super) static PRESENT_SIZES_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Once a run, with `LARP_PRESENT_SIZE` set: every stage's size as it is and
/// as it would be with the other setting. Waits for a frame that frame
/// generation got inputs of (for the render size), at most 600 presents.
/// `own` is the title's back buffer, `planes` the planes over it, `largest`
/// the largest of all.
pub(super) fn say_present_sizes(mode: PresentSize, hwnd: HWND, own: (u32, u32), planes: &[(u32, u32)], largest: (u32, u32)) {
    static PRESENTS: AtomicU32 = AtomicU32::new(0);
    let render = crate::dlssfg::last_render();
    if render.is_none() && PRESENTS.fetch_add(1, Ordering::Relaxed) < 600 {
        return;
    }
    if PRESENT_SIZES_SAID.swap(true, Ordering::Relaxed) {
        return;
    }
    let (client, monitor) = window_and_monitor(hwnd);
    let wh = |s: (u32, u32)| format!("{}x{}", s.0, s.1);
    let (now, other) = if mode == PresentSize::Output { (own, largest) } else { (largest, own) };
    let ui = if planes.is_empty() { "none".to_string() } else { planes.iter().map(|&p| wh(p)).collect::<Vec<_>>().join(",") };
    let (render, vectors) = match render {
        Some((r, v)) => (wh((r[0], r[1])), wh((v[0], v[1]))),
        None => ("unknown (no frame-generation inputs yet)".into(), "unknown".into()),
    };
    let generating = crate::dlssfg::generated_each();
    let scaled = planes.iter().any(|&(w, h)| w > now.0 || h > now.1);
    let line = format!(
        "LARP_PRESENT_SIZE={}: render {render}; upscaler output (the title's back buffer) {}; UI plane {ui}{}; \
         window picture {} (other setting {}); swap chain {} ({}); HUD-less copy {} as a {} ({}); frame \
         generation extent {} ({}), depth {render}, motion vectors {vectors}, {} generated to each frame; window \
         client {}; monitor {}{}",
        if mode == PresentSize::Output { "output" } else { "report" },
        wh(own),
        if scaled { " (drawn scaled down by the layer, area filter)" } else { "" },
        wh(now),
        wh(other),
        wh(now),
        wh(other),
        wh(now),
        if now == own { "copy" } else { "stretched draw" },
        wh(other),
        wh(now),
        wh(other),
        generating,
        client.map_or("unknown".into(), wh),
        monitor.map_or("unknown".into(), wh),
        match (client, now == client.unwrap_or(now)) {
            (Some(_), false) => "; the desktop scales the picture to the window",
            _ => "",
        }
    );
    tracing::info!("{line}");
}

/// The result of a swap chain's Present: one other than plain success is
/// said once for each result, since a swap chain that shows nothing says
/// why only there.
pub(crate) fn presented(result: windows::core::HRESULT) {
    crate::overlay::perf::presented();
    crate::stallstacks::presented(); // `LARP_STALL_STACKS`: frame lengths for the short captures
    if result.0 == 0 {
        return;
    }
    static SAID: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.contains(&result.0) {
        said.push(result.0);
        tracing::warn!(
            result = format_args!("{:#010x}", result.0 as u32),
            message = %result.message(),
            "swap chain: Present did not plainly succeed (said once per result)"
        );
    }
}
