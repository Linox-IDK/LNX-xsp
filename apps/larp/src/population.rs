//! LNX-xsp `LNX_FPS_MODE`: fewer people and cars (build 1.0.2.1).
//!
//! Idea, factors and the title's addresses from VIctory Bogdy's FPS mode
//! (GPL-3.0-only, its `population` hooks, after upstream #2563); our own
//! code. The title asks a few small functions how dense its crowds and
//! traffic should be; each returns an `f32` in `xmm0`, which ours scales
//! after the title's own has run. The shares for `1` and `2` (max), moving
//! and parked cars apart, are `larp_game::settings::fps_factors` (`3`, custom, takes the player's own). Unset or `0`
//! places nothing. The mode's draw distances and graphics options are set with
//! the others (`larp_hle::settings`).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use larp_game::hooks::Function;

/// The build these addresses are for (BLAKE3 of the exe).
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

static PEOPLE: AtomicU32 = AtomicU32::new(0x3f80_0000);
static TRAFFIC: AtomicU32 = AtomicU32::new(0x3f80_0000);
static PARKED: AtomicU32 = AtomicU32::new(0x3f80_0000);

macro_rules! scaled {
    ($name:ident, $original:ident, $scale:ident) => {
        static $original: AtomicUsize = AtomicUsize::new(0);
        #[unsafe(naked)]
        extern "C" fn $name() {
            core::arch::naked_asm!(
                "sub rsp, 0x28",
                "call qword ptr [rip + {original}]",
                "vmulss xmm0, xmm0, dword ptr [rip + {scale}]",
                "add rsp, 0x28",
                "ret",
                original = sym $original,
                scale = sym $scale,
            )
        }
    };
}

scaled!(ped_wanted, PED_WANTED, PEOPLE);
scaled!(ped_density, PED_DENSITY, PEOPLE);
scaled!(ped_scenarios, PED_SCENARIOS, PEOPLE);
scaled!(car_density, CAR_DENSITY, TRAFFIC);
scaled!(car_parked, CAR_PARKED, PARKED);

/// Detours the title's density getters in the image at `base` when the mode
/// is on. Call before any title code runs.
pub(crate) fn install(blake3_hex: &str, base: usize) {
    let asked = std::env::var("LNX_FPS_MODE").ok();
    let custom = larp_game::settings::fps_custom(|name| std::env::var(name).ok());
    let Some(share) = larp_game::settings::fps_factors(asked.as_deref(), custom) else { return };
    if !blake3_hex.eq_ignore_ascii_case(BUILD) {
        tracing::warn!("LNX_FPS_MODE: none of this build's addresses are known; people and cars are as before");
        return;
    }
    PEOPLE.store(share.people.to_bits(), Ordering::Release);
    TRAFFIC.store(share.traffic.to_bits(), Ordering::Release);
    PARKED.store(share.parked.to_bits(), Ordering::Release);
    // (name, its address, its first bytes, ours, where the title's own goes)
    let hooks: [(&str, Function, usize, &AtomicUsize); 5] = [
        (
            "wanted people",
            Function { rva: 0x4_0580, entry: &[0x48, 0x83, 0xEC, 0x48, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x30], rip_relative: &[] },
            ped_wanted as *const () as usize,
            &PED_WANTED,
        ),
        (
            "people density",
            Function { rva: 0x4ED_4F00, entry: &[0xC5, 0xFA, 0x10, 0x05, 0x78, 0x09, 0xF0, 0x01], rip_relative: &[4] },
            ped_density as *const () as usize,
            &PED_DENSITY,
        ),
        (
            "scenario people density",
            Function { rva: 0xE_9F40, entry: &[0xC5, 0xFA, 0x10, 0x05, 0x3C, 0xB9, 0xCE, 0x06], rip_relative: &[4] },
            ped_scenarios as *const () as usize,
            &PED_SCENARIOS,
        ),
        (
            "car density",
            Function { rva: 0x513_F300, entry: &[0xC5, 0xFA, 0x10, 0x05, 0x0C, 0x8A, 0x36, 0x05], rip_relative: &[4] },
            car_density as *const () as usize,
            &CAR_DENSITY,
        ),
        (
            "parked car density",
            Function { rva: 0x4F5_66A0, entry: &[0xC5, 0xFA, 0x10, 0x05, 0x78, 0x16, 0x55, 0x05], rip_relative: &[4] },
            car_parked as *const () as usize,
            &CAR_PARKED,
        ),
    ];
    let mut placed = 0;
    for (name, f, ours, original) in hooks {
        // SAFETY: the addresses are for this exact image (its hash), mapped
        // at `base`, the first bytes are checked, and no title code runs yet.
        match unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) } {
            Ok(()) => placed += 1,
            Err(e) => tracing::warn!("LNX_FPS_MODE: {name} at title+{:#x} not placed: {e}", f.rva),
        }
    }
    tracing::info!(placed, of = 5, people = share.people, traffic = share.traffic, parked = share.parked, "LNX_FPS_MODE: fewer people and cars");
}
