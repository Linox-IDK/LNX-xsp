//! The level of the far trees' pictures the title loads, lowered with their
//! sampler's bias (`larp_gpu::fartrees`; `LNX_FAR_TREES=0`: neither).
//!
//! What the code is (build 1.0.2.1, image offsets): the title picks how many
//! levels of a tree's pictures to load from what the shader says it read,
//! plus an offset (+0x7676648), at +0xc70280. The shader works that level out
//! without its sampler's bias. The offset is written by the setter of the
//! imposter quality alone (+0x5eb78d0: from a table by quality, 0, 0, -1,
//! -1), which has one caller, the settings' (+0x2243710). That call is
//! hooked: once the setter has returned, the bias is added to what it wrote.
//! (The table itself is a constant that other code reads too.)

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use larp_loader::callhook::{self, Regs};

const CALL: usize = 0x0224_3710;
const SETTER: usize = 0x05eb_78d0;
/// The setter whole: its length and FNV-1a 64.
const SETTER_CODE: (usize, u64) = (0x31, 0x24d2_ced2_79d2_8d1c);
const OFFSET: usize = 0x0767_6648;
/// The setter leaves the offset alone from this quality up.
const QUALITIES: u32 = 4;

static BASE: AtomicUsize = AtomicUsize::new(0);
static AFTER: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Where the setter returns to.
    static RETURN: Cell<u64> = const { Cell::new(0) };
}

/// (Before the setter.) It returns to [`set`], when it is to write.
unsafe extern "C" fn setting(regs: *mut Regs) {
    // SAFETY: the thunk's saved registers; `ret` is the return address,
    // which the stub takes.
    let regs = unsafe { &mut *regs };
    if (regs.rcx as u32) < QUALITIES {
        RETURN.set(regs.ret);
        regs.ret = AFTER.load(Relaxed) as u64;
    }
}

/// (The setter returned.) The bias on top of the offset it wrote.
unsafe extern "C" fn set(_rax: u64, slot: *mut u64) {
    // SAFETY: the stub's slot for the return address.
    unsafe { *slot = RETURN.get() };
    let at = (BASE.load(Relaxed) + OFFSET) as *mut f32;
    // SAFETY: the title's float, just written by its setter on this thread.
    unsafe { at.write(lowered(at.read(), larp_hle::fartrees::bias())) };
}

/// Only ever to a finer level.
fn lowered(offset: f32, bias: f32) -> f32 {
    offset + bias.min(0.0)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Hooks the call in the title image of `size` bytes at `base`. Call before
/// the title runs.
pub fn install(base: usize, size: usize) {
    if std::env::var("LNX_FAR_TREES").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("title patch: far trees left as the title has them (LNX_FAR_TREES=0)");
        return;
    }
    let (len, fnv) = SETTER_CODE;
    // SAFETY: read only when inside the mapped image.
    let known = SETTER + len <= size
        && OFFSET + 4 <= size
        && unsafe { fnv1a64(std::slice::from_raw_parts((base + SETTER) as *const u8, len)) } == fnv;
    if !known {
        tracing::warn!("title patch: far trees: the levels loaded are left as they are (another build?)");
        return;
    }
    let hooked = callhook::after_stub(set).and_then(|stub| {
        BASE.store(base, Relaxed);
        AFTER.store(stub, Relaxed);
        // SAFETY: no title code runs yet; the call is checked there.
        unsafe { callhook::redirect_call(base + CALL, base + SETTER, setting) }
    });
    match hooked {
        Ok(()) => tracing::info!("title patch: far trees: finer levels loaded with an upscaler and \"Sharper textures\" (LNX_FAR_TREES=0 turns it off)"),
        Err(e) => tracing::warn!("title patch: far trees: the levels loaded are left as they are: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_only_goes_down() {
        assert_eq!(lowered(-1.0, -1.0), -2.0);
        assert_eq!(lowered(0.0, 0.0), 0.0);
        assert_eq!(lowered(-1.0, 0.5), -1.0);
    }

    #[test]
    fn another_build_is_left_alone() {
        let image = [0xccu8; 64];
        install(image.as_ptr() as usize, image.len());
        assert!(image.iter().all(|&b| b == 0xcc));
        assert_eq!(BASE.load(Relaxed), 0);
    }
}
