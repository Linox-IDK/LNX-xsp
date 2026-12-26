//! `LARP_ROWS_KEEP=report|1` (off by default; read once): the title's CPU
//! row reader (`tex_rows_u32_read_from_memory_q`, title+0x404D770, replaced
//! in `apps/larp` `mips.rs` `rows_from_memory`) reads the first rows of a
//! texture's memory itself, with no layout object. For a loaded texture the
//! memory field holds our handle, and the bytes come from the layer's
//! rebuild of the placement (`memory_start`, a read-back of the host
//! texture re-tiled). Where the layer has no host texture for the handle
//! (no console layout known for its description, a level image not to be
//! had) the rebuild returns nothing and the title is stopped at
//! title+0x404D956. The fix: keep the placement's first bytes (the rows the
//! reader can reach: `4 * rows * words` from the width field, at most the
//! placement) when the handle is handed out, and serve them where the
//! rebuild fails. They are the very bytes the title placed, i.e. what the
//! console's reader would read; they are forgotten for good once a resource
//! object is made at the handle (from then on the texels may change).
//!
//! Port after the cnf-source-2026-12-06e drop (larp-dilih 1.1,
//! GPL-3.0-or-later, its `row_prefix` / `placed_row_prefix`); our own code.
//! Theirs serves the kept bytes FIRST; so does ours since `LNX_ROWS_FIRST`.
//!
//! `LNX_ROWS_FIRST` (on unless `0`; with `LARP_ROWS_KEEP=1`): the kept bytes
//! are served at once, without the rebuild. The title reads an object's rows
//! at its first use, on a job worker, under one lock for all such objects
//! (title+0x582DD), and the rebuild waited for the card there, behind
//! everything sent to it: 15 to 80 ms in which every other worker that came
//! to that lock stood still, and the main thread with them. Of 1328 rebuilds
//! in 47 runs none differed from the kept bytes. `0`: rebuilt, compared, and
//! the kept bytes served only where the rebuild fails, as before.
//!
//! - `report`: kept and compared with every rebuild; served never (the stop
//!   stays): counts the stops `1` would have prevented.
//! - `1`: the same, and served where the rebuild fails.
//!
//! MUST BE ZERO: kept bytes shorter than the reader asks while the placement
//! holds more (the width field changed between the place and the read: our
//! length would be wrong; not served then). A `rows keep` line at exit and at
//! every stop / serve.

use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const OFF: u8 = 0;
pub const REPORT: u8 = 1;
pub const LIVE: u8 = 2;

static MODE: OnceLock<u8> = OnceLock::new();

/// The switch, read on first use (and the exit line registered then).
pub fn mode() -> u8 {
    *MODE.get_or_init(|| {
        let mode = match std::env::var("LARP_ROWS_KEEP").ok().as_deref().map(str::trim) {
            None | Some("") | Some("0") | Some("off") => OFF,
            Some("report") => REPORT,
            Some("1") => LIVE,
            Some(other) => {
                tracing::warn!("rows keep (LARP_ROWS_KEEP={other}): not report or 1; off");
                OFF
            }
        };
        if mode != OFF {
            tracing::info!(
                "rows keep (LARP_ROWS_KEEP={}): the first bytes of each loaded texture's placement kept for the \
                 title's row reader{}; a `rows keep` line at exit",
                name(mode),
                if mode == LIVE {
                    ", served where the layer's rebuild fails (else the title stops at title+0x404D956)"
                } else {
                    ", compared with the rebuild, never served (report)"
                }
            );
            crate::stall::on_exit(|| line("at exit, the whole run"));
        }
        mode
    })
}

/// `LNX_ROWS_FIRST`: the kept bytes instead of a rebuild.
fn first_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = mode() == LIVE && crate::switch_on("LNX_ROWS_FIRST");
        if mode() != OFF {
            tracing::info!(on, "rows keep: the kept bytes are served first, with no wait for the card (LNX_ROWS_FIRST)");
        }
        on
    })
}

/// The kept bytes (and their placement's size), if they answer a reader of
/// `len` bytes without a rebuild (`LNX_ROWS_FIRST`).
pub fn first(kept: Option<&(Arc<[u8]>, u64)>, len: usize) -> Option<Arc<[u8]>> {
    let bytes = first_on().then(|| enough(kept, len)).flatten()?;
    count(Ev::ServedFirst, 1);
    Some(bytes)
}

/// All a reader of `len` bytes can get: that many, or the whole placement.
fn enough(kept: Option<&(Arc<[u8]>, u64)>, len: usize) -> Option<Arc<[u8]>> {
    let (bytes, size) = kept?;
    (bytes.len() >= len || bytes.len() as u64 >= *size).then(|| bytes.clone())
}

fn name(mode: u8) -> &'static str {
    if mode == LIVE { "1" } else { "report" }
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Ev {
    /// Placements kept, and their bytes.
    Kept,
    KeptBytes,
    /// Kept bytes forgotten because a resource object was made at the handle.
    DroppedObject,
    /// The row reader's asks (its cache missed).
    Asked,
    /// Of them: nothing kept for the handle (an object made, or switch set
    /// after the place).
    NothingKept,
    /// The rebuild and the kept bytes over their common length: equal / not
    /// (information: the rebuild zeroes what lies between levels).
    Same,
    Different,
    /// The rebuild failed (today: the title stops): kept bytes there (`1`
    /// serves them; `report` stops as today) / nothing kept (stops in both).
    WouldStop,
    Served,
    StopNothingKept,
    /// MUST BE ZERO: kept shorter than asked while the placement is longer.
    Short,
    /// Served with no rebuild ([`first`]).
    ServedFirst,
}
const N: usize = 12;
static C: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

pub fn count(e: Ev, n: u64) {
    C[e as usize].fetch_add(n, Relaxed);
}

/// The line (`when`: "at exit, the whole run", or the event that prints it).
pub fn line(when: &str) {
    let m = *MODE.get().unwrap_or(&OFF);
    if m == OFF {
        return;
    }
    let g = |e: Ev| C[e as usize].load(Relaxed);
    tracing::info!(
        "rows keep (LARP_ROWS_KEEP={}) {when}: kept {} ({} KB), forgotten at a resource object {}; rows asked {}, served at once {}, \
         of them nothing kept {}, rebuild = kept {}, differing {} (information); rebuild failed with bytes kept {} \
         ({}), served {}; failed with nothing kept {} (stopped in any mode); kept shorter than asked {} (must be zero)",
        name(m),
        g(Ev::Kept),
        g(Ev::KeptBytes) / 1024,
        g(Ev::DroppedObject),
        g(Ev::Asked),
        g(Ev::ServedFirst),
        g(Ev::NothingKept),
        g(Ev::Same),
        g(Ev::Different),
        g(Ev::WouldStop),
        if m == LIVE { "served instead of the stop" } else { "report: the title stopped as today; `1` would serve" },
        g(Ev::Served),
        g(Ev::StopNothingKept),
        g(Ev::Short),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_bytes_answer_only_a_reader_they_are_enough_for() {
        let kept = |n: usize, size: u64| (Arc::<[u8]>::from(vec![7u8; n]), size);
        let answer = |k: &(Arc<[u8]>, u64), len| enough(Some(k), len).map(|b| b.len());
        assert_eq!(answer(&kept(64, 4096), 64), Some(64));
        assert_eq!(answer(&kept(128, 4096), 64), Some(128));
        assert_eq!(answer(&kept(64, 64), 100), Some(64), "all the placement has");
        assert_eq!(answer(&kept(64, 4096), 100), None, "the placement has more: rebuilt");
        assert!(enough(None, 64).is_none(), "nothing kept, or forgotten at an object: rebuilt");
    }
}
