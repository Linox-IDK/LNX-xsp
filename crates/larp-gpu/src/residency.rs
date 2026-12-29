//! WDDM video-memory residency priorities (`ID3D12Device1::SetResidencyPriority`).
//!
//! By default every D3D12 heap and committed resource receives
//! `D3D12_RESIDENCY_PRIORITY_NORMAL`. On 6–12 GiB GPUs under memory pressure,
//! WDDM's video memory manager (`VidMm`) treats render targets, depth-stencil
//! buffers, frame-generation surfaces, and GPU work heaps the same as cold
//! streamed textures or system-memory staging buffers, causing eviction stalls
//! when hot frame resources are paged out across PCIe.
//!
//! This module assigns a four-tier priority hierarchy strictly within D3D12's
//! guaranteed non-privileged range (`LOW`..=`HIGH`; `MAXIMUM` is avoided per
//! Microsoft's D3D12 guidance because it is not guaranteed on all systems):
//!
//! - [`Priority::Critical`] (`D3D12_RESIDENCY_PRIORITY_HIGH`, `0xA001_0000`):
//!   committed render targets, depth-stencil textures and depth twins, frame
//!   generation and sharpening surfaces, and card-local buffer heaps (`heaps::Kind::Card`).
//! - [`Priority::Elevated`] (`0x9000_0000`, midpoint between `NORMAL` and `HIGH`):
//!   committed unordered-access textures, shader-writable card buffers, and
//!   CPU-visible VRAM (`GPU_UPLOAD` / NVAPI CVV) allocations.
//! - *(Untouched WDDM default `NORMAL`, `0x7800_0000`)*: read-only streamed and
//!   sampled textures, so WDDM trims cold streamed textures before hot targets.
//! - [`Priority::Low`] (`D3D12_RESIDENCY_PRIORITY_LOW`, `0x5000_0000`):
//!   system-memory upload, read-back, and shared staging heaps/buffers.
//!
//! Note: D3D12 requires `SetResidencyPriority` to be called on committed
//! resources or on the owning `ID3D12Heap` (never on placed resources).
//!
//! GIMZZY: port of larpcity/larp #1450 (6308c71, GPL-3.0). Off unless `LARP_RESIDENCY_TIERS=1`
//! (larp has it on by default under `LARP_RESIDENCY_PRIORITY`). GIMZZY's own
//! `crate::placedrt::keep_on_card` (render and depth targets at `HIGH`, `LARP_RESIDENCY_PRIORITY=0`
//! turns it off) is left as it was; this adds the other tiers.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESIDENCY_PRIORITY, D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW,
    D3D12_RESIDENCY_PRIORITY_NORMAL,
    ID3D12Device, ID3D12Device1, ID3D12Heap, ID3D12Pageable, ID3D12Resource,
};
use windows::core::Interface;

/// Midpoint between `D3D12_RESIDENCY_PRIORITY_NORMAL` (`0x7800_0000`) and
/// `D3D12_RESIDENCY_PRIORITY_HIGH` (`0xA001_0000`).
const PRIORITY_ELEVATED: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY(0x9000_0000_u32 as i32);

/// Residency tier for a committed resource or `ID3D12Heap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Priority {
    /// Render targets, depth-stencil buffers, frame-gen/sharpening surfaces,
    /// and card-local buffer heaps (`D3D12_RESIDENCY_PRIORITY_HIGH`).
    Critical,
    /// Shader-writable UAV textures, card UAV buffers, and CPU-visible VRAM
    /// buffers (strictly above WDDM `NORMAL`, below `Critical`).
    Elevated,
    /// System-memory upload, read-back, and shared staging allocations
    /// (`D3D12_RESIDENCY_PRIORITY_LOW`).
    Low,
}

/// `LNX_NEAR_KEEP`: a heap of textures that are mostly far, between `LOW`
/// and `NORMAL`: it leaves a full card before every other heap there.
const PRIORITY_FAR: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY(0x6400_0000);

/// `LNX_NEAR_KEEP`: ranks a streamed texture heap under the others (`far`) or
/// puts it back at `NORMAL`, whatever `LARP_RESIDENCY_TIERS` says: only these
/// heaps are ever ranked down, nothing is ranked up. Whether the runtime took
/// it. A hint to Windows: it moves nothing itself and waits for nothing.
pub(crate) fn rank_far(device: &ID3D12Device, heap: &ID3D12Heap, far: bool) -> bool {
    let (Ok(device), Ok(heap)) = (device.cast::<ID3D12Device1>(), heap.cast::<ID3D12Pageable>()) else { return false };
    let priority = if far { PRIORITY_FAR } else { D3D12_RESIDENCY_PRIORITY_NORMAL };
    // SAFETY: arrays of one, a live heap.
    unsafe { device.SetResidencyPriority(1, [Some(heap)].as_ptr(), [priority].as_ptr()) }.is_ok()
}

impl Priority {
    #[inline]
    pub(crate) const fn raw(self) -> D3D12_RESIDENCY_PRIORITY {
        match self {
            Self::Critical => D3D12_RESIDENCY_PRIORITY_HIGH,
            Self::Elevated => PRIORITY_ELEVATED,
            Self::Low => D3D12_RESIDENCY_PRIORITY_LOW,
        }
    }

    #[inline]
    const fn bucket(self) -> usize {
        match self {
            Self::Critical => 0,
            Self::Elevated => 1,
            Self::Low => 2,
        }
    }
}

/// Applied residency priority calls by tier (`[Critical, Elevated, Low]`) plus failures.
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Cleared once if the runtime reports `ID3D12Device1` / `SetResidencyPriority` unsupported.
static SUPPORTED: AtomicBool = AtomicBool::new(true);

fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| {
            v != "0"
                && !v.eq_ignore_ascii_case("off")
                && !v.eq_ignore_ascii_case("false")
                && !v.eq_ignore_ascii_case("no")
        })
}

/// Whether WDDM residency priority tiers are set (`LARP_RESIDENCY_TIERS=1`, off unless set).
#[inline]
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var_os("LARP_RESIDENCY_TIERS");
        let on = asked.is_some() && flag_on(asked.as_deref());
        tracing::info!(on, "residency: WDDM tiered residency priorities (LARP_RESIDENCY_TIERS)");
        on
    })
}

/// Classifies a committed texture's `D3D12_RESOURCE_FLAGS` bitmask into a
/// residency tier, or `None` to leave read-only/streamed textures at WDDM's
/// default `NORMAL` priority.
///
/// Bit definitions match `D3D12_RESOURCE_FLAGS`:
/// `0x1` = `ALLOW_RENDER_TARGET`, `0x2` = `ALLOW_DEPTH_STENCIL`,
/// `0x4` = `ALLOW_UNORDERED_ACCESS`.
#[inline]
pub(crate) const fn for_texture_flags(flags: u32) -> Option<Priority> {
    const ALLOW_RENDER_TARGET: u32 = 1;
    const ALLOW_DEPTH_STENCIL: u32 = 2;
    const ALLOW_UNORDERED_ACCESS: u32 = 4;
    if flags & (ALLOW_RENDER_TARGET | ALLOW_DEPTH_STENCIL) != 0 {
        Some(Priority::Critical)
    } else if flags & ALLOW_UNORDERED_ACCESS != 0 {
        Some(Priority::Elevated)
    } else {
        None
    }
}

/// Sets the WDDM residency priority of a **committed** `ID3D12Resource`.
///
/// Must not be called on placed resources (call [`set_heap`] on their owning
/// `ID3D12Heap` instead).
pub(crate) fn set_resource(device: &ID3D12Device, resource: &ID3D12Resource, priority: Priority) {
    if !enabled() || !SUPPORTED.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(pageable) = resource.cast::<ID3D12Pageable>() {
        set_pageable(device, &pageable, priority);
    }
}

/// Sets the WDDM residency priority of an `ID3D12Heap` (covering all resources
/// placed inside it).
pub(crate) fn set_heap(device: &ID3D12Device, heap: &ID3D12Heap, priority: Priority) {
    if !enabled() || !SUPPORTED.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(pageable) = heap.cast::<ID3D12Pageable>() {
        set_pageable(device, &pageable, priority);
    }
}

fn set_pageable(device: &ID3D12Device, pageable: &ID3D12Pageable, priority: Priority) {
    let Ok(device1) = device.cast::<ID3D12Device1>() else {
        if SUPPORTED.swap(false, Ordering::Relaxed) {
            tracing::info!("residency: ID3D12Device1 unavailable; leaving default residency priorities");
        }
        return;
    };
    let objects = [Some(pageable.clone())];
    let priorities = [priority.raw()];
    // SAFETY: `objects` and `priorities` are valid 1-element arrays backed by a live pageable.
    let result = unsafe { device1.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr()) };
    match result {
        Ok(()) => {
            COUNTS[priority.bucket()].fetch_add(1, Ordering::Relaxed);
        }
        Err(e) if e.code() == E_NOTIMPL || e.code() == E_NOINTERFACE => {
            if SUPPORTED.swap(false, Ordering::Relaxed) {
                tracing::info!(error = %e, "residency: SetResidencyPriority unsupported; leaving default priorities");
            }
        }
        Err(e) => {
            COUNTS[3].fetch_add(1, Ordering::Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::debug!(error = %e, ?priority, "residency: SetResidencyPriority failed (said once)");
            }
        }
    }
}

/// The tier of a heap made for a buffer of its own. The card's copy of the
/// title's graphics heap (`Pool::FedHeap`, some 174 MB) is read by every
/// frame's shaders: below `HIGH`, Windows can move it to the PC's memory when
/// a nearly full card takes a new heap at `HIGH`, and leave it there. Seen
/// and fixed in Vodka Continued (after Darner pull request 1180 by Baphomet,
/// GPL-3.0-or-later); written again here on our tiers.
fn heap_tier(pool: crate::hostmem::Pool, raise: bool) -> Priority {
    if raise && pool == crate::hostmem::Pool::FedHeap { Priority::Critical } else { Priority::Elevated }
}

/// `LNX_TITLE_HEAP_HIGH`: on unless it is `0`.
fn raise_wanted(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

/// [`set_heap`] for a heap made for a buffer of its own, at its pool's tier.
pub(crate) fn set_buffer_heap(device: &ID3D12Device, heap: &ID3D12Heap, pool: crate::hostmem::Pool) {
    static RAISE: OnceLock<bool> = OnceLock::new();
    let raise = *RAISE.get_or_init(|| raise_wanted(std::env::var("LNX_TITLE_HEAP_HIGH").ok().as_deref()));
    let tier = heap_tier(pool, raise);
    if tier == Priority::Critical && enabled() {
        // Said once: a tester's log shows it is on.
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("residency: the title's graphics heap is kept at HIGH (LNX_TITLE_HEAP_HIGH)"));
    }
    set_heap(device, heap, tier);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostmem::Pool;

    #[test]
    fn the_titles_heap_is_kept_as_firmly_as_the_render_targets() {
        assert_eq!(heap_tier(Pool::FedHeap, true), Priority::Critical);
        assert_eq!(heap_tier(Pool::FedHeap, true).raw(), D3D12_RESIDENCY_PRIORITY_HIGH);
    }

    #[test]
    fn switched_off_it_stays_where_it_was() {
        assert_eq!(heap_tier(Pool::FedHeap, false), Priority::Elevated);
    }

    #[test]
    fn no_other_heap_is_raised() {
        for pool in [Pool::Copies, Pool::Geometry, Pool::RayTracing, Pool::Bind] {
            assert_eq!(heap_tier(pool, true), Priority::Elevated);
        }
    }

    #[test]
    fn it_is_on_unless_turned_off() {
        assert!(raise_wanted(None));
        assert!(raise_wanted(Some("1")));
        assert!(!raise_wanted(Some("0")));
        assert!(!raise_wanted(Some(" 0 ")));
    }
}
