//! Making the device, its queues and what the card can do.

use super::*;

/// The host GPU, created on first use; `None` without one (a run then
pub(super) static HOST: OnceLock<Option<Host>> = OnceLock::new();

/// behaves as before: nothing executes).
pub(crate) fn host() -> Option<&'static Host> {
    HOST.get_or_init(|| match create() {
        Ok(host) => Some(host),
        Err(e) => {
            tracing::error!(error = %e, "host device: no D3D12 device; command lists will not run");
            None
        }
    })
    .as_ref()
}

/// The host GPU if it is there already: never makes it.
pub(crate) fn made() -> Option<&'static Host> {
    HOST.get().and_then(Option::as_ref)
}

pub(super) fn create() -> windows::core::Result<Host> {
    // Before the device: vkd3d-proton reads its options when it is made.
    crate::pipeline::prepare_host();
    // And PIX's capture libraries hook its making.
    crate::pix::load();
    // And NVIDIA's Aftermath takes no device made before it was enabled.
    #[cfg(feature = "aftermath")]
    crate::aftermath::enable();
    // And NVIDIA's driver applies this program's profile to the process,
    // which has the shader heap setting from here on.
    crate::nvprofile::apply();
    // And Skodar (Streamline), where its frame generation was chosen.
    crate::skodar::init();
    // SAFETY: plain D3D12 object creation with valid descriptions.
    unsafe {
        // The debug layer under its switch, in every build: a fault that
        // shows only at a release build's frame times is looked for there.
        let debug = std::env::var_os("LARP_D3D12_DEBUG").is_some();
        if debug {
            let mut layer: Option<ID3D12Debug> = None;
            match D3D12GetDebugInterface(&mut layer) {
                Ok(()) => layer.iter().for_each(|l| l.EnableDebugLayer()),
                Err(e) => tracing::warn!(error = %e, "D3D12 debug layer: not available (LARP_D3D12_DEBUG)"),
            }
            // GPU-based validation (`LARP_D3D12_GBV`): out-of-range
            // descriptor heap indices and the like become messages naming
            // the command instead of page faults. Without state tracking
            // (directly indexed textures are not transitioned).
            if std::env::var_os("LARP_D3D12_GBV").is_some()
                && let Some(l) = &layer
            {
                if let Ok(d1) = l.cast::<ID3D12Debug1>() {
                    d1.SetEnableGPUBasedValidation(true);
                }
                if let Ok(d2) = l.cast::<ID3D12Debug2>() {
                    d2.SetGPUBasedValidationFlags(
                        D3D12_GPU_BASED_VALIDATION_FLAGS_DISABLE_STATE_TRACKING,
                    );
                }
                tracing::debug!("D3D12 debug layer: GPU-based validation on (LARP_D3D12_GBV)");
            }
        }
        // Device-removed data (the command that faulted, the faulting
        // address), read when the device is removed.
        if dred_on() {
            let mut dred: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
            if D3D12GetDebugInterface(&mut dred).is_ok()
                && let Some(dred) = dred
            {
                dred.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                dred.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            }
        }
        let mut device: Option<ID3D12Device> = None;
        // LNX-xsp: `LNX_GPU` picks the card on a PC with more than one (else Windows' default).
        match lnx_gpu_adapter() {
            Some(adapter) => D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?,
            None => D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device)?,
        }
        let device = device.ok_or_else(windows::core::Error::empty)?;
        // Before any swap chain is made.
        // The card's maker and wave size, before Streamline and any translation.
        crate::vendor::at_device(&device);
        // Before Streamline, built-in passes or title pipelines create static samplers.
        crate::pipeline::samplers::prime(&device);
        crate::cardbusy::start(); // `LARP_CARD_BUSY`: the card's use by the system's count
        crate::memwatch::start(); // `LARP_MEMORY_WATCH`: memory figures when frames collapse
        crate::streamline::init(&device);
        crate::tdr::log();
        #[cfg(feature = "aftermath")]
        crate::aftermath::initialize(&device);
        enhanced_barriers(&device)?;
        // Shader model 6.10 (0x6A): ray queries give a triangle hit's corners, which the
        // replacements compiled at that model read in place of the layer's copies. A runtime or
        // driver without it refuses or answers lower. `LARP_SM_6_10=0` keeps the copies.
        let mut model = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL(0x6A) };
        let corners = device
            .CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut model).cast(), size_of_val(&model) as u32)
            .is_ok()
            && model.HighestShaderModel.0 >= 0x6A
            && !std::env::var("LARP_SM_6_10").is_ok_and(|v| v.trim() == "0");
        crate::shader_replace::set_triangle_positions(corners);
        // The runtime's background work (the driver compiling shaders again
        // on the "D3D Background Thread"s, for minutes after pipelines were
        // made or loaded) is left as it is: while those threads ran, the
        // same shot took 1,000-1,200 ms a frame, and 830-950 ms from the
        // moment they stopped (one run), but whether
        // the card is slower with the shaders it then keeps is not known.
        let messages = debug
            .then(|| device.cast::<ID3D12InfoQueue>().ok())
            .flatten();
        // Through Skodar's (Streamline's) proxy of the device where its frame generation runs.
        let queue: ID3D12CommandQueue = match crate::skodar::device_made(&device) {
            Some(native) => native,
            None => device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })?,
        };
        let compute: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: crate::queues::compute_type(),
            ..Default::default()
        })?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let compute_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let copy_queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_COPY,
            ..Default::default()
        })?;
        let copy_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let tiles_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let event = CreateEventW(None, false, false, None)?;
        let rtv_size = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
        let adapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|factory| factory.EnumAdapterByLuid::<IDXGIAdapter3>(device.GetAdapterLuid()))
            .ok();
        tracing::info!("host device: D3D12 device made");
        Ok(Host {
            device,
            queues: [queue, compute],
            graphics_queue_lock: Mutex::new(()),
            fences: [fence, compute_fence],
            submitted: Mutex::new([0; 2]),
            signalled: [const { std::sync::atomic::AtomicU64::new(0) }; 2],
            waited: Mutex::new([0; 2]),
            ordered: [const { std::sync::atomic::AtomicU64::new(0) }; 2],
            sends_made: std::sync::atomic::AtomicBool::new(false),
            sends_at: std::sync::atomic::AtomicU64::new(0),
            copy_queue,
            copy_fence,
            copy_sent: std::sync::atomic::AtomicU64::new(0),
            copy_waited: Mutex::new([0; 2]),
            tiles_fence,
            tiles_sent: std::sync::atomic::AtomicU64::new(0),
            tiles_waited: std::sync::atomic::AtomicU64::new(0),
            event,
            rtv_size,
            messages,
            presenter: Mutex::new(None),
            adapter,
        })
    }
}

/// What the host device must have for the layer's barriers: D3D12 enhanced
/// barriers (`D3D12_OPTIONS12.EnhancedBarriersSupported`), and its lists as
/// `ID3D12GraphicsCommandList7`, whose `Barrier` records them. The title's
/// barrier groups and the layer's own waits go to the host as enhanced
/// barriers (`crate::barriers`), and a title texture's host texture is
/// made in the layout the title names, which `ID3D12Device10` takes. The
/// error names the missing one; a device without it is no host device.
pub(super) fn enhanced_barriers(device: &ID3D12Device) -> windows::core::Result<()> {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
    // SAFETY: writes `options` of the given size.
    let ok = unsafe {
        device
            .CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS12, (&raw mut options).cast(), size_of_val(&options) as u32)
            .is_ok()
    };
    if !ok || !options.EnhancedBarriersSupported.as_bool() {
        return Err(windows::core::Error::new(
            DXGI_ERROR_UNSUPPORTED,
            "the host device has no D3D12 enhanced barriers (D3D12_OPTIONS12.EnhancedBarriersSupported), which \
             the layer requires",
        ));
    }
    device.cast::<ID3D12Device10>().map_err(|e| {
        windows::core::Error::new(
            e.code(),
            "the host device is no ID3D12Device10 (D3D12 enhanced barriers: a texture made in a layout), which the \
             layer requires",
        )
    })?;
    crate::allocators::closed_list(crate::allocators::DIRECT, device)?
        .cast::<ID3D12GraphicsCommandList7>()
        .map(drop)
        .map_err(|e| {
            windows::core::Error::new(
                e.code(),
                "the host device's command lists are no ID3D12GraphicsCommandList7 (D3D12 enhanced barriers), \
                 which the layer requires",
            )
        })
}

/// Places of a list's `held_lately`.
pub(super) const HELD_LATELY: usize = 8;

/// A host command list, recorded from allocators of the threads that open
/// it (`crate::allocators`).
/// LNX-xsp: `LNX_GPU`, the card the device is made on, for PCs with more than one:
/// `fast` (or `high`) the high-performance one as Windows ranks them, a number the
/// card at that place in Windows' list (0 first), any other text the first card
/// whose name holds it (`4070`, `radeon`). Unset, empty or not found: Windows' default.
pub(super) fn lnx_gpu_adapter() -> Option<IDXGIAdapter1> {
    let wanted = std::env::var("LNX_GPU").ok()?.trim().to_ascii_lowercase();
    if wanted.is_empty() || wanted == "default" || wanted == "off" {
        return None;
    }
    // SAFETY: plain DXGI factory and adapter queries.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        let name = |a: &IDXGIAdapter1| {
            a.GetDesc1().map(|d| {
                let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                let soft = d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
                (String::from_utf16_lossy(&d.Description[..end]), soft)
            })
        };
        let mut cards = Vec::new();
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else { break };
            if let Ok((n, soft)) = name(&a) {
                tracing::info!(index = i, name = %n, software = soft, "LNX_GPU: card in Windows' list");
                if !soft {
                    cards.push((i, n, a));
                }
            }
        }
        let picked = if wanted == "fast" || wanted == "high" {
            factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok()
                .and_then(|a| name(&a).ok().filter(|(_, soft)| !soft).map(|(n, _)| (n, a)))
        } else if let Ok(index) = wanted.parse::<u32>() {
            cards.into_iter().find(|(i, _, _)| *i == index).map(|(_, n, a)| (n, a))
        } else {
            cards.into_iter().find(|(_, n, _)| n.to_ascii_lowercase().contains(&wanted)).map(|(_, n, a)| (n, a))
        };
        match picked {
            Some((n, a)) => {
                tracing::info!(card = %n, "LNX_GPU: the device is made on this card");
                Some(a)
            }
            None => {
                tracing::warn!(asked = %wanted, "LNX_GPU: no card matches; Windows' default card is used");
                None
            }
        }
    }
}

impl Host {
    /// Whether the host runs mesh shaders at shader model 6.6 (translated
    /// mesh shaders need both); logged once.
    pub(crate) fn mesh_shaders(&self) -> bool {
        static MESH: OnceLock<bool> = OnceLock::new();
        *MESH.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
            let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: D3D_SHADER_MODEL_6_6,
            };
            // SAFETY: each query writes its own structure of the given size.
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS7,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
                    && self
                        .device
                        .CheckFeatureSupport(
                            D3D12_FEATURE_SHADER_MODEL,
                            (&raw mut model).cast(),
                            size_of_val(&model) as u32,
                        )
                        .is_ok()
            };
            let mesh = ok
                && options.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED
                && model.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0;
            tracing::info!(supported = mesh, "host device: mesh shaders");
            mesh
        })
    }

    /// The host device as `ID3D12Device10` if it reports relaxed format
    /// casting (`D3D12_OPTIONS12.RelaxedFormatCastingSupported`): what makes
    /// a texture castable to formats outside its family
    /// (`crate::formatviews`); with the answer and whether the device has
    /// that interface. Asked once.
    pub(crate) fn format_casting(&self) -> (Option<&'static ID3D12Device10>, bool, bool) {
        static CASTING: OnceLock<(Option<ID3D12Device10>, bool, bool)> = OnceLock::new();
        let (device, relaxed, device10) = CASTING.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
            // SAFETY: writes `options` of the given size.
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS12,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            let relaxed = ok && options.RelaxedFormatCastingSupported.as_bool();
            let device = self.device.cast::<ID3D12Device10>().ok();
            let device10 = device.is_some();
            (device.filter(|_| relaxed), relaxed, device10)
        });
        (device.as_ref(), *relaxed, *device10)
    }

    /// The host device as `ID3D12Device10`, whose creation calls take a
    /// texture's first layout (`crate::resource` `host_texture`).
    pub(crate) fn device10(&self) -> Option<&'static ID3D12Device10> {
        static DEVICE: OnceLock<Option<ID3D12Device10>> = OnceLock::new();
        DEVICE.get_or_init(|| self.device.cast().ok()).as_ref()
    }

    /// Whether the host GPU supports the depth bounds test; logged once.
    pub(crate) fn depth_bounds(&self) -> bool {
        static BOUNDS: OnceLock<bool> = OnceLock::new();
        *BOUNDS.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS2::default();
            // SAFETY: writes `options` of the given size.
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS2,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            let supported = ok && options.DepthBoundsTestSupported.as_bool();
            tracing::info!(supported, "host device: depth bounds test");
            supported
        })
    }
}
