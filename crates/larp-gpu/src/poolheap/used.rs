// LNX-xsp. SPDX-License-Identifier: GPL-3.0-or-later
//! `LNX_POOL_USED`: which members of the alias pool the title really asks for.
//!
//! The title places all of its pool at once, also the targets of passes this
//! place, these settings or this console never run. The layout has to give
//! each a place before any is used, so the pool's heap holds room for them
//! too. What was asked for is known only later; but the same settings give the
//! same pool at the next start, so it is kept in a file of the cache
//! (`pool-used.txt`), by a mark of the whole pool (each member's place, size
//! and description).
//!
//! - unset: the pool is laid out as before. The file is written, and the log
//!   says what the used ones alone would take.
//! - `1`: those the file names are laid out by themselves. The others go where
//!   they fit under that top, by the same rule as ever (two overlap only where
//!   the title has them share a page), and what does not fit goes to a second
//!   heap, made when one of its members is first asked for. A pool the file
//!   does not know is laid out as before.
//! - `0`: nothing kept, nothing said.
//!
//! A member is never without a place, so a wrong guess costs memory (the
//! second heap) and one heap creation, not a picture. The file only gains
//! members for a mark: one used in any run counts as used.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::pack;
use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC;

/// A pool new to the file is written once it has lived this long: a look at
/// the menu says little about the world.
const FIRST_AFTER: Duration = Duration::from_secs(180);
/// Between two writes.
const EVERY: Duration = Duration::from_secs(60);
/// The pools the file keeps, the last used first.
const KEPT: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    Watch,
    On,
}

fn mode_of(text: Option<&str>) -> Mode {
    match text.map(str::trim) {
        Some("0") => Mode::Off,
        Some("1") => Mode::On,
        _ => Mode::Watch,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let text = std::env::var("LNX_POOL_USED").or_else(|_| std::env::var("LARP_POOL_USED")).ok();
        mode_of(text.as_deref())
    })
}

/// What the used members alone would take is worked out from this.
pub(super) struct Plan {
    /// Each member's place in the pool, and what it takes.
    pub(super) items: Vec<(usize, pack::Item)>,
    pub(super) shares: Vec<Vec<bool>>,
    pub(super) heaps_n: usize,
    pub(super) search: bool,
}

impl Plan {
    /// The bytes of a layout of `used` alone, and of the second heap the rest
    /// would need.
    fn bytes(&self, used: &BTreeSet<usize>) -> [u64; 2] {
        let items: Vec<pack::Item> = self.items.iter().map(|i| i.1).collect();
        let most = |i: usize, j: usize| if self.shares[i][j] { u64::MAX } else { 0 };
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(items[i].size), self.items[i].0));
        let (first, rest): (Vec<usize>, Vec<usize>) = order.into_iter().partition(|&i| used.contains(&self.items[i].0));
        let make = if self.search { pack::search } else { pack::pack };
        let first = make(&items, &most, self.heaps_n, &first);
        pack::split(&items, &most, self.heaps_n, first, &rest).bytes
    }
}

/// A layout's members asked for.
pub(super) struct Used {
    mark: u64,
    members: usize,
    since: Instant,
    /// Those of past runs, where the file has the pool; and those of this one.
    past: Option<BTreeSet<usize>>,
    now: BTreeSet<usize>,
    /// Something was asked for that is not in the file yet.
    new: bool,
    title_pages: u64,
    plan: Option<std::sync::Arc<Plan>>,
}

/// For a row of the panel: how the pool's memory stands.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Summary {
    /// `LNX_POOL_USED=1` and the file knew this pool.
    pub on: bool,
    /// The members of the pool, and those asked for in this run.
    pub members: u32,
    pub used: u32,
    /// The bytes its heaps hold on the card, and of them the second heap's
    /// (0: not made).
    pub held: u64,
    pub second: u64,
    /// The title's own memory under the pool: what a perfect layout comes near.
    pub title: u64,
    /// What the used ones alone would take (0: not worked out yet).
    pub used_alone: u64,
}

static SUMMARY: Mutex<Option<Summary>> = Mutex::new(None);
/// Whether [`frame`] has anything to look at.
static NEW: AtomicBool = AtomicBool::new(false);

fn told() -> std::sync::MutexGuard<'static, Option<Summary>> {
    SUMMARY.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pool laid out last; `None` before there is one, or with
/// `LNX_POOL_USED=0`.
pub fn summary() -> Option<Summary> {
    *told()
}

impl Used {
    pub(super) fn new(
        mark: u64,
        members: usize,
        past: Option<BTreeSet<usize>>,
        title_pages: u64,
        held: u64,
        plan: Option<Plan>,
    ) -> Used {
        // The file's, whether or not the layout was made by it.
        let on = past.is_some();
        if mode() != Mode::Off {
            *told() = Some(Summary { on, members: members as u32, held, title: title_pages, ..Default::default() });
        }
        Used {
            mark,
            members,
            since: Instant::now(),
            past: past.or_else(|| if mode() == Mode::Off { None } else { read().and_then(|t| find(&t, mark)) }),
            now: BTreeSet::new(),
            new: false,
            title_pages,
            plan: plan.map(std::sync::Arc::new),
        }
    }

    /// The member at `offset` of the pool was asked for.
    pub(super) fn add(&mut self, offset: usize) {
        if mode() == Mode::Off || !self.now.insert(offset) {
            return;
        }
        if let Some(s) = told().as_mut() {
            s.used = self.now.len() as u32;
        }
        if self.past.as_ref().is_none_or(|p| !p.contains(&offset)) {
            self.new = true;
            NEW.store(true, Relaxed);
        }
    }

    /// The second heap was made: the guess was wrong for one of its members.
    pub(super) fn second_made(&self, bytes: u64) {
        if let Some(s) = told().as_mut() {
            s.held += bytes;
            s.second += bytes;
        }
        tracing::info!(
            "alias pool: a member past runs did not use was asked for: the second heap is made, {} MB (LNX_POOL_USED=1; the \
             next start knows it)",
            bytes >> 20
        );
    }

    /// What to write now, if it is time.
    fn due(&mut self, now: Instant) -> Option<BTreeSet<usize>> {
        if !self.new || (self.past.is_none() && now.duration_since(self.since) < FIRST_AFTER) {
            return None;
        }
        self.new = false;
        let past = self.past.get_or_insert_default();
        past.extend(&self.now);
        Some(past.clone())
    }
}

/// The mark of a pool: every member's place in it, its size and its
/// description, in the pool's order (FNV-1a).
pub(super) fn mark(members: impl Iterator<Item = (usize, u64, D3D12_RESOURCE_DESC)>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |v: u64| {
        for b in v.to_le_bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    };
    for (offset, size, d) in members {
        add(offset as u64);
        add(size);
        add(d.Width);
        add(u64::from(d.Height) << 32 | u64::from(d.DepthOrArraySize) << 16 | u64::from(d.MipLevels));
        add((d.Format.0 as u64) << 32 | u64::from(d.Flags.0 as u32));
        add((d.Dimension.0 as u64) << 32 | u64::from(d.SampleDesc.Count));
    }
    hash
}

/// The members past runs asked for of the pool of `mark`, with
/// `LNX_POOL_USED=1`.
pub(super) fn past(mark: u64) -> Option<BTreeSet<usize>> {
    if mode() != Mode::On {
        return None;
    }
    let known = read().and_then(|t| find(&t, mark));
    if known.is_none() {
        tracing::info!(
            "alias pool: LNX_POOL_USED=1, but these settings' pool is not in the file yet: laid out whole, as without it; it is \
             written after {} minutes",
            FIRST_AFTER.as_secs() / 60
        );
    }
    known
}

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LARP_CACHE_DIR")?).join("pool-used.txt"))
}

fn read() -> Option<String> {
    std::fs::read_to_string(path()?).ok()
}

/// A line of the file: the mark, then the members' places in 64 KiB pages and
/// bytes past them, all hexadecimal. `None` for a line that is not one.
fn parse(line: &str) -> Option<(u64, BTreeSet<usize>)> {
    let mut words = line.split_ascii_whitespace();
    let mark = u64::from_str_radix(words.next()?, 16).ok()?;
    let count: usize = words.next()?.parse().ok()?;
    let used = words.map(|w| usize::from_str_radix(w, 16).ok()).collect::<Option<BTreeSet<usize>>>()?;
    // Cut short (a write that did not end): not trusted.
    (used.len() == count && count > 0).then_some((mark, used))
}

fn find(text: &str, mark: u64) -> Option<BTreeSet<usize>> {
    text.lines().filter_map(parse).find(|l| l.0 == mark).map(|l| l.1)
}

/// The file with `used` for `mark` first, over what it had for it, and the
/// other pools after it.
fn with(text: &str, mark: u64, used: &BTreeSet<usize>) -> String {
    let line = |mark: u64, used: &BTreeSet<usize>| {
        let mut line = format!("{mark:016x} {}", used.len());
        used.iter().for_each(|u| line.push_str(&format!(" {u:x}")));
        line.push('\n');
        line
    };
    let mut out = line(mark, used);
    for (m, u) in text.lines().filter_map(parse).filter(|l| l.0 != mark).take(KEPT - 1) {
        out.push_str(&line(m, &u));
    }
    out
}

/// At each present: writes what is new, off this thread, and says what the
/// used ones alone would take. One load where nothing is new.
pub(crate) fn frame() {
    if !NEW.load(Relaxed) {
        return;
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let now = Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| now.duration_since(at) < EVERY) {
            return;
        }
        *last = Some(now);
    }
    let found = {
        let mut g = super::state();
        // (Members are added under the same lock.)
        let waits = NEW.swap(false, Relaxed);
        // The current placement's: an earlier pool's members ask for nothing.
        let Some(l) = g.as_mut().and_then(|s| s.layouts.last_mut()) else { return };
        let Some(used) = l.used.due(now) else {
            NEW.store(waits && l.used.new, Relaxed);
            return;
        };
        (l.used.mark, used, l.used.members, l.used.title_pages, l.held, l.used.plan.clone())
    };
    let work = move || {
        let (mark, used, members, title, held, plan) = found;
        let alone = plan.map(|p| p.bytes(&used));
        if let (Some(a), Some(s)) = (alone, told().as_mut()) {
            s.used_alone = a[0];
        }
        tracing::info!(
            "alias pool: {} of {members} members used in this run and past ones of these settings; its heaps hold {} MB; the used \
             ones alone would take {}; the title's own pages under the pool {} MB (LNX_POOL_USED: 1 makes room for the used \
             ones only, 0 turns this off)",
            used.len(),
            held >> 20,
            alone.map_or("(not worked out)".to_owned(), |a| format!("{} MB, a second heap for the rest {} MB", a[0] >> 20, a[1] >> 20)),
            title >> 20,
        );
        let Some(path) = path() else { return };
        // Another writer is not expected; the new file takes the old one's
        // place whole.
        let text = with(&read().unwrap_or_default(), mark, &used);
        let beside = path.with_extension("tmp");
        if let Err(e) = std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, &path)) {
            tracing::warn!("alias pool: {} could not be written: {e} (LNX_POOL_USED)", path.display());
        }
    };
    if let Err(e) = std::thread::Builder::new().name("lnx-pool-used".into()).spawn(work) {
        tracing::warn!("alias pool: no thread to keep what was used: {e} (LNX_POOL_USED)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[usize]) -> BTreeSet<usize> {
        v.iter().copied().collect()
    }

    #[test]
    fn the_switch() {
        assert_eq!([None, Some("report"), Some(" 1 "), Some("0")].map(mode_of), [Mode::Watch, Mode::Watch, Mode::On, Mode::Off]);
    }

    #[test]
    fn the_file_keeps_each_pool_and_the_last_first() {
        let text = with("", 7, &set(&[0, 0x1_0000]));
        let text = with(&text, 9, &set(&[0x2_0000]));
        assert_eq!(find(&text, 7), Some(set(&[0, 0x1_0000])));
        assert_eq!(find(&text, 9), Some(set(&[0x2_0000])));
        assert_eq!(find(&text, 8), None);
        let text = with(&text, 7, &set(&[0, 0x1_0000, 0x3_0000]));
        assert_eq!(text.lines().count(), 2);
        assert_eq!(parse(text.lines().next().unwrap()), Some((7, set(&[0, 0x1_0000, 0x3_0000]))));
        let many = (100..200).fold(text, |t, m| with(&t, m, &set(&[1])));
        assert_eq!(many.lines().count(), KEPT);
        assert!(find(&many, 199).is_some() && find(&many, 7).is_none());
    }

    #[test]
    fn a_broken_line_is_no_pool() {
        for line in ["", "zz 1 0", "7", "7 2 0", "7 1 x", "7 0"] {
            assert_eq!(parse(line), None, "{line:?}");
        }
    }

    #[test]
    fn a_new_pool_waits_and_a_known_one_only_gains() {
        let at = Instant::now();
        let mut used = Used {
            mark: 1,
            members: 3,
            since: at,
            past: None,
            now: set(&[1]),
            new: true,
            title_pages: 0,
            plan: None,
        };
        assert_eq!(used.due(at + Duration::from_secs(5)), None);
        assert_eq!(used.due(at + FIRST_AFTER), Some(set(&[1])));
        assert_eq!(used.due(at + FIRST_AFTER), None, "nothing new");
        used.past = Some(set(&[1, 5]));
        used.now.insert(3);
        used.new = true;
        assert_eq!(used.due(at), Some(set(&[1, 3, 5])));
    }

    #[test]
    fn the_plan_counts_the_used_ones_alone() {
        let item = |size: u64| pack::Item { size: size << 16, alignment: 1 << 16, heap: 0 };
        // 0 and 1 may share; 2 shares with none.
        let mut shares = vec![vec![false; 3]; 3];
        (shares[0][1], shares[1][0]) = (true, true);
        let plan = Plan { items: vec![(0, item(4)), (10, item(3)), (20, item(2))], shares, heaps_n: 1, search: false };
        assert_eq!(plan.bytes(&set(&[0, 10, 20])), [6 << 16, 0]);
        assert_eq!(plan.bytes(&set(&[0, 10])), [4 << 16, 2 << 16]);
        assert_eq!(plan.bytes(&set(&[0, 20])), [6 << 16, 0], "10 lies over 0");
    }
}

/// The whole way on a real device, in two placements of one pool.
#[cfg(test)]
mod device_tests {
    use super::*;
    use crate::poolheap::{STATE, Slot, gone, member, texture};
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    const BASE: usize = 0x5000_0000_0000;
    const STEP: usize = 64 << 20;

    fn target(width: u64, height: u32) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        }
    }

    /// The pool's pages: 0 and 1 show the same ones, 2 and 3 their own.
    fn pages(from: usize, to: usize, out: &mut Vec<(usize, [usize; 2])>) -> bool {
        for (i, group) in [0usize, 0, 1, 2].into_iter().enumerate() {
            let at = BASE + i * STEP;
            out.extend((0..16).map(|p| (at + (p << 16), [group, p])).filter(|p| (from..to).contains(&p.0)));
        }
        true
    }

    fn place_pool(descs: &[D3D12_RESOURCE_DESC; 4]) {
        crate::regions::reserved(BASE, 4 * STEP, 0x2040_2000, 0x23, 0x2404, false);
        for (i, d) in descs.iter().enumerate() {
            member(100 + i, BASE + i * STEP, BASE + i * STEP + (16 << 16), *d, Box::new([]));
        }
    }

    #[test]
    #[ignore = "wants a D3D12 device and sets switches for the process: run alone"]
    fn what_was_not_used_gets_its_memory_when_it_is_asked_for() {
        let dir = std::env::temp_dir().join(format!("lnx-pool-used-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: run alone, before anything reads them.
        unsafe {
            std::env::set_var("LNX_POOL_USED", "1");
            std::env::set_var("LARP_ALIAS_SHARE", "1");
            std::env::set_var("LARP_CACHE_DIR", &dir);
        }
        crate::regions::mapped_pages_from(pages);
        let descs = [target(2560, 1440), target(1712, 960), target(1280, 720), target(2560, 1440)];
        let ask = |i: usize| {
            let (heap, offset) = texture(BASE + i * STEP, &descs[i]).unwrap_or_else(|| panic!("{i} has no place"));
            // The place is good: the device makes the texture there.
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a live heap and a place of its layout.
            unsafe {
                let device = &crate::host::host().unwrap().device;
                device.CreatePlacedResource(&heap, offset, &descs[i], D3D12_RESOURCE_STATE_COMMON, None, &mut made).unwrap();
                (heap.GetDesc().SizeInBytes, offset, windows::core::Interface::as_raw(&heap) as usize)
            }
        };

        // The first run: not in the file, one heap for all four.
        place_pool(&descs);
        let whole = ask(0);
        assert_eq!((ask(1).2, whole.0), (whole.2, summary().unwrap().held));
        assert!(!summary().unwrap().on);
        let (mark, used) = {
            let mut g = STATE.lock().unwrap();
            let l = g.as_mut().unwrap().layouts.last_mut().unwrap();
            assert_eq!(l.heaps.len(), 1);
            (l.used.mark, l.used.due(Instant::now() + FIRST_AFTER).unwrap())
        };
        assert_eq!(used, [0, STEP].into());
        std::fs::write(path().unwrap(), with("", mark, &used)).unwrap();
        (0..4).for_each(|i| gone(100 + i, BASE + i * STEP));

        // The next: 0 and 1 lie over each other in a heap of 0's size.
        place_pool(&descs);
        let first = ask(0);
        assert_eq!((ask(1).2, first.2), (first.2, first.2));
        assert!(first.0 < whole.0, "{} of {}", first.0, whole.0);
        let s = summary().unwrap();
        assert_eq!((s.on, s.members, s.used, s.held, s.second), (true, 4, 2, first.0, 0));
        assert!(matches!(STATE.lock().unwrap().as_ref().unwrap().layouts.last().unwrap().heaps[1], Slot::Later(_)));

        // 3 was not used before: its heap is made now, and 2 has room there or its own place in it.
        let late = ask(3);
        assert_ne!(late.2, first.2);
        assert_eq!(ask(2).2, late.2);
        let s = summary().unwrap();
        assert_eq!((s.used, s.held, s.second), (4, first.0 + late.0, late.0));
        println!("whole {} KB, used alone {} KB, second {} KB", whole.0 >> 10, first.0 >> 10, late.0 >> 10);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
