//! Functions of the engine's own that ours are in the place of, for they come to the same sooner (`lnx-sooner`, which the usual engine has too).
//!
//! Each group has a switch, `LNX_NATIVE_SOONER_CURVES`, `_HIDDEN`, `_WAITS`, `_BALLS`, `_KEYS`, `_STAGES`, `_MARKS`, `_LINES` and `_GRIDS`: with `0` the engine's own run, as they did. So they do on a
//! processor without AVX2, and where the code is another than the one ours were compared with.

/// # Safety
/// The program is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) {
    let wanted = |group: &lnx_sooner::Group| super::enabled(&format!("LNX_NATIVE_{}", group.switch));
    // SAFETY: by contract; the bytes are compared.
    let replace = |put, at, begins: &[u8; 5], ours| unsafe {
        match put {
            lnx_sooner::Put::Jump => lnx_native_loader::replace(at, begins, ours),
            lnx_sooner::Put::Call => lnx_native_loader::call_site(at, begins, ours),
        }
        .map_err(|e| e.to_string())
    };
    // SAFETY: by contract.
    for (group, done) in unsafe { lnx_sooner::place(base, wanted, replace) } {
        match done {
            Ok(()) => tracing::info!("the engine: {} by ours, sooner (LNX_NATIVE_{})", group.name, group.switch),
            Err(why) => tracing::warn!("the engine: {} by its own: {why}", group.name),
        }
    }
}
