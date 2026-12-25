// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_VRAM_WHO=report`: who took the card memory that is in no pool of
//! [`crate::hostmem`]. The system's count of the card's memory in use is read
//! before and after pipelines are built, upscaler features are made and the
//! swap chain is made or resized; what it grew by is summed by which, and said
//! at the end of the account's line.
//!
//! Builds that overlap are one stretch, so nothing is counted twice. Whatever
//! else allocates during a stretch is counted with it: the figures are rough.

use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy)]
pub(crate) enum Who {
    Pipelines,
    Upscaler,
    SwapChain,
}

const NAMES: [&str; 3] = ["pipelines", "upscaler", "swap chain"];

#[derive(Clone, Copy, Default)]
struct Tally {
    running: u32,
    from: u64,
    bytes: i64,
    made: u64,
}

impl Tally {
    fn enter(&mut self, used: u64) {
        if self.running == 0 {
            self.from = used;
        }
        self.running += 1;
    }

    fn leave(&mut self, used: u64) {
        self.running -= 1;
        self.made += 1;
        if self.running == 0 {
            self.bytes += used as i64 - self.from as i64;
        }
    }
}

static TALLIES: Mutex<[Tally; 3]> = Mutex::new([Tally { running: 0, from: 0, bytes: 0, made: 0 }; 3]);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::vramfull::on() || std::env::var("LNX_VRAM_WHO").is_ok_and(|v| v.trim().eq_ignore_ascii_case("report")))
}

fn used() -> u64 {
    crate::host::host().and_then(|h| h.video_memory_groups()).map_or(0, |[own, _]| own[1])
}

fn tallies() -> std::sync::MutexGuard<'static, [Tally; 3]> {
    TALLIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Leaves the stretch when dropped, so a panic in `make` does not leave it open.
struct Stretch(Who);

impl Drop for Stretch {
    fn drop(&mut self) {
        let now = used();
        tallies()[self.0 as usize].leave(now);
    }
}

/// A texture object's shape, as far as the account tells them apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Kind {
    pub(crate) format: i32,
    pub(crate) width: u64,
    pub(crate) height: u32,
    pub(crate) depth: u16,
    pub(crate) mips: u16,
    /// `D3D12_RESOURCE_FLAGS`: target 1, depth 2, unordered 4.
    pub(crate) flags: i32,
}

/// The texture objects alive by shape: how many, their bytes.
#[derive(Default)]
struct Kinds(std::collections::HashMap<Kind, (u64, u64)>);

impl Kinds {
    fn add(&mut self, kind: Kind, bytes: u64) {
        let of = self.0.entry(kind).or_default();
        *of = (of.0 + 1, of.1 + bytes);
    }

    fn sub(&mut self, kind: Kind, bytes: u64) {
        if let Some(of) = self.0.get_mut(&kind) {
            *of = (of.0.saturating_sub(1), of.1.saturating_sub(bytes));
            if of.0 == 0 {
                self.0.remove(&kind);
            }
        }
    }

    /// The bytes by use, and the shapes that take most.
    fn line(&self) -> String {
        let uses: [(&str, fn(i32) -> bool); 3] =
            [("targets", |f| f & 3 != 0), ("storage", |f| f & 3 == 0 && f & 4 != 0), ("read only", |f| f & 7 == 0)];
        let uses = uses.map(|(name, is)| {
            let of = self.0.iter().filter(|(k, _)| is(k.flags)).fold((0, 0), |s, (_, v)| (s.0 + v.0, s.1 + v.1));
            format!("{name} {} ({})", of.1 >> 20, of.0)
        });
        let mut most: Vec<_> = self.0.iter().collect();
        most.sort_by_key(|(k, v)| (std::cmp::Reverse(v.1), k.width, k.height, k.format));
        let shapes: Vec<String> = most
            .iter()
            .take(16)
            .map(|(k, v)| {
                let Kind { format, width, height, depth, mips, flags } = k;
                format!("{} for {} of {width}x{height}x{depth} m{mips} f{format} fl{flags:x}", v.1 >> 20, v.0)
            })
            .collect();
        format!("; texture objects, MB (made): {}; by shape: {}", uses.join(", "), shapes.join(", "))
    }
}

static KINDS: Mutex<Option<Kinds>> = Mutex::new(None);

/// A texture object of `kind` was made; the switch off: not counted, and
/// `None` is what [`gone`] is not to be told.
pub(crate) fn made(kind: Kind, bytes: u64) -> Option<Kind> {
    if !on() {
        return None;
    }
    KINDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().add(kind, bytes);
    Some(kind)
}

/// One [`made`] counted is gone.
pub(crate) fn gone(kind: Kind, bytes: u64) {
    if let Some(kinds) = KINDS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        kinds.sub(kind, bytes);
    }
}

/// Runs `make`, counting what the card's memory grew by while it ran.
pub(crate) fn measure<T>(who: Who, make: impl FnOnce() -> T) -> T {
    if !on() {
        return make();
    }
    let now = used();
    tallies()[who as usize].enter(now);
    let _stretch = Stretch(who);
    make()
}

/// The end of the account's line; empty with the switch off.
pub(crate) fn line() -> String {
    if !on() {
        return String::new();
    }
    let all = *tallies();
    let parts: Vec<String> =
        NAMES.iter().zip(all).map(|(n, t)| format!("{n} {} ({} made)", t.bytes / (1 << 20), t.made)).collect();
    let kinds = KINDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or_else(String::new, Kinds::line);
    let more = crate::pieces::held_line() + &crate::shadow::held_line() + &kinds;
    format!("; grew while making, MB (LNX_VRAM_WHO): {}{more}", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::{Kind, Kinds, Tally};

    #[test]
    fn texture_objects_are_told_by_use_and_shape() {
        let kind = |width, flags| Kind { format: 10, width, height: 1080, depth: 1, mips: 1, flags };
        let mut k = Kinds::default();
        k.add(kind(1920, 1), 16 << 20);
        k.add(kind(1920, 1), 16 << 20);
        k.add(kind(960, 4), 4 << 20);
        k.add(kind(64, 0), 1 << 20);
        k.sub(kind(64, 0), 1 << 20);
        assert_eq!(
            k.line(),
            "; texture objects, MB (made): targets 32 (2), storage 4 (1), read only 0 (0); by shape: 32 for 2 of \
             1920x1080x1 m1 f10 fl1, 4 for 1 of 960x1080x1 m1 f10 fl4"
        );
    }

    #[test]
    fn overlapping_builds_count_once() {
        let mut t = Tally::default();
        t.enter(100);
        t.enter(150);
        t.leave(200);
        assert_eq!(t.bytes, 0);
        t.leave(300);
        assert_eq!((t.bytes, t.made), (200, 2));
    }
}
