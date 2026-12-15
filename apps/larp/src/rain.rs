//! LNX-xsp `LNX_RAIN_FIX`: falling rain in free roam (build 1.0.2.1).
//!
//! Idea and the title's layout from VODKA 0.7.4's rain fix (skuza-oss/vodka
//! e8e1a6c, 2ee84de: @kGierek's #2326 / #1652 of Enlil's rain fix,
//! GPL-3.0-or-later, after KetcappDev's Larp Universal Rain Fix, MIT); our own
//! code. In free roam the title's falling rain is driven by a global it only
//! fills in missions; the wet seasonal weathers' presets also carry no rain.
//! Ours, after each dynamic weather update on the title's weather thread:
//! the rain of the two blended weathers (a wet one with a dry preset takes the
//! rain of the base weather it stands for), blended, written to that global
//! while it holds the title's "not set" value or ours; given back when the
//! weather dries, a mission or cutscene owns the weather, or the switch goes
//! off. Unlike VODKA's, the weather table itself is never written: only drops.
//! Memory the title points at is checked (`VirtualQuery`) once per region and
//! the checks kept until the table or the preset manager moves (VODKA 2ee84de:
//! a query per tick stalled the title).
//!
//! `LNX_RAIN_FIX=1` turns it on; unset, `0` or `off` places nothing.
//!
//! `LNX_RAIN_FIX=full`: also the falling streaks and the rain sky. The drops
//! alone wet the ground and splash, but the streaks come from the weather's
//! preset, and the wet free-roam weathers carry a dry one. So, as VODKA does,
//! a shown wet weather with a dry preset is pointed at the preset of the base
//! weather it stands for, and pointed back (only if it still holds ours and
//! is still that kind) when it is no longer shown, dries, a mission or
//! cutscene owns the weather, or the table moves (then nothing is written).

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use larp_game::hooks::{Weather, WeatherGlobals};

/// The build these offsets are for (BLAKE3 of the exe).
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const TYPE_COUNT: usize = 0x0AB4_5E80;
const TYPES: usize = 0x0AB4_5EB8;
const PREV: usize = 0x0AB4_6190;
const NEXT: usize = 0x0AB4_6194;
const INTERP: usize = 0x0AB4_6198;
/// The falling rain's amount; negative: not set (the title's own).
const RAIN: usize = 0x09E6_FFD0;

/// A weather type's record: its preset, its kind (name hash) behind a pointer.
const STRIDE: usize = 0x38;
const PRESET: usize = 0x28;
const KIND: usize = 0x30;
/// A preset's rain amount.
const PRESET_RAIN: usize = 0x18;
/// Types below this are the base types; their kind is their first word.
const FIRST_CYCLE: usize = 17;
const MOST_TYPES: usize = 512;

/// The base type that rains for a wet kind.
fn rainy_base(kind: u32) -> Option<usize> {
    Some(match kind {
        0x54A6_9840 => 8,  // rain
        0x7D71_0BF6 => 10, // heavyrain: thunderstorm
        0xE726_79D5 => 12, // shower
        0x031E_5073 => 12, // showers: shower
        0xE7CB_5783 => 10, // heavyshower: thunderstorm
        0x995C_7F44 => 7,  // drizzle
        0x7C1C_4A13 => 10, // thunderstorm
        0x6515_D1FA => 11, // tropicalstorm: hurricane
        0x320D_0951 => 11, // hurricane
        0xB677_829F => 8,  // thunder (dry in the title): rain
        0x606D_FA69 => 10, // thunderlightning: thunderstorm
        _ => return None,
    })
}

/// `prev` blended into `next` by `t` (no next: `prev`).
fn blend(prev: f32, next: Option<f32>, t: f32) -> f32 {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    next.map_or(prev, |next| prev * (1.0 - t) + next * t)
}

/// Committed regions found readable (or writable), kept until cleared.
#[derive(Default)]
struct Checked {
    regions: Vec<(usize, usize, bool)>,
}

impl Checked {
    fn ok(&mut self, addr: usize, len: usize, write: bool) -> bool {
        let Some(end) = addr.checked_add(len) else { return false };
        if self.regions.iter().any(|&(b, e, w)| b <= addr && end <= e && (w || !write)) {
            return true;
        }
        let Some((b, e, w)) = region(addr) else { return false };
        if !(b <= addr && end <= e && (w || !write)) {
            return false;
        }
        if self.regions.len() == 16 {
            self.regions.remove(0);
        }
        self.regions.push((b, e, w));
        true
    }
}

/// The committed, readable region holding `addr`: (start, end, writable).
fn region(addr: usize) -> Option<(usize, usize, bool)> {
    /// `MEMORY_BASIC_INFORMATION` (64-bit).
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        base: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition: u16,
        size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualQuery(address: *const core::ffi::c_void, info: *mut Info, length: usize) -> usize;
    }
    const COMMIT: u32 = 0x1000;
    const GUARD: u32 = 0x100;
    if addr < 0x10000 {
        return None;
    }
    let mut info = Info::default();
    let size = std::mem::size_of::<Info>();
    // SAFETY: only probes the address.
    if unsafe { VirtualQuery(addr as *const _, &mut info, size) } != size {
        return None;
    }
    let p = info.protect;
    let read = p & (0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80) != 0;
    let write = p & (0x04 | 0x08 | 0x40 | 0x80) != 0;
    if info.state != COMMIT || p & GUARD != 0 || !read {
        return None;
    }
    Some((info.base, info.base.checked_add(info.size)?, write))
}

/// # Safety
/// `addr` readable and aligned for `T`.
unsafe fn get<T: Copy>(addr: usize) -> T {
    unsafe { (addr as *const T).read_volatile() }
}

struct Site {
    base: usize,
    g: WeatherGlobals,
}

#[derive(Default)]
struct State {
    checked: Checked,
    /// The table and preset manager the checks were made for.
    roots: (usize, usize),
    /// Held: the value found there (bits), and ours.
    held: Option<(u32, u32)>,
    /// Last state logged: driving or not.
    logged: bool,
    /// `full`: the wet types pointed at their base's preset.
    swaps: Vec<Swap>,
    /// Last swap count logged.
    logged_swaps: usize,
}

/// A wet type pointed at its base weather's preset (`LNX_RAIN_FIX=full`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Swap {
    table: usize,
    index: usize,
    kind: u32,
    original: usize,
    replacement: usize,
}

/// `LNX_RAIN_FIX`: off, drops only (`1`), or drops and the wet preset (`full`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Off,
    Drops,
    Full,
}

fn mode_of(v: &str) -> Mode {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "on" => Mode::Drops,
        "full" | "2" => Mode::Full,
        _ => Mode::Off,
    }
}

fn mode() -> Mode {
    static M: OnceLock<Mode> = OnceLock::new();
    *M.get_or_init(|| mode_of(&std::env::var("LNX_RAIN_FIX").unwrap_or_default()))
}

static SITE: OnceLock<Site> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

impl Site {
    /// A mission or a cutscene's preset manager owns the weather.
    unsafe fn scripted(&self, checked: &mut Checked) -> bool {
        unsafe {
            if get::<u8>(self.base + self.g.on_mission_flag) != 0 {
                return true;
            }
            let mgr = get::<usize>(self.base + self.g.atmos_preset_mgr_ptr);
            mgr != 0 && (!mgr.is_multiple_of(4) || !checked.ok(mgr, 8, false) || get::<u32>(mgr + 4) != 0)
        }
    }

    /// The weathers shown: (prev, next, blend).
    unsafe fn shown(&self) -> (i32, i32, f32) {
        unsafe {
            for at in [self.g.override_type_idx, self.g.force_type_idx] {
                let i = get::<i32>(self.base + at);
                if i >= 0 {
                    return (i, -1, 0.0);
                }
            }
            (get(self.base + PREV), get(self.base + NEXT), get(self.base + INTERP))
        }
    }
}

/// The rain amount of a preset (none: dry); `None` if not readable.
fn preset_rain(preset: usize, checked: &mut Checked) -> Option<f32> {
    if preset == 0 {
        return Some(0.0);
    }
    if !preset.is_multiple_of(4) || !checked.ok(preset + PRESET_RAIN, 4, false) {
        return None;
    }
    // SAFETY: checked above.
    let r = unsafe { get::<f32>(preset + PRESET_RAIN) };
    Some(if r.is_finite() { r.max(0.0) } else { 0.0 })
}

/// The kind (name hash) of record `rec`, type `i`; `None` if not readable.
///
/// # Safety
/// The record readable.
unsafe fn kind_of(rec: usize, i: usize, checked: &mut Checked) -> Option<u32> {
    unsafe {
        let named = get::<usize>(rec + KIND);
        Some(if named == 0 {
            if i < FIRST_CYCLE { get::<u32>(rec) } else { 0 }
        } else if named.is_multiple_of(4) && checked.ok(named, 4, false) {
            get::<u32>(named)
        } else {
            return None;
        })
    }
}

/// For `full`: type `i` is a wet kind with a dry preset; its base's rainy
/// preset and its kind. `Ok(None)`: nothing to point; `Err`: not readable.
///
/// # Safety
/// The table's `n` records readable.
unsafe fn swap_for(table: usize, n: usize, i: usize, checked: &mut Checked) -> Result<Option<(usize, u32)>, ()> {
    if i >= n {
        return Err(());
    }
    let rec = table + i * STRIDE;
    unsafe {
        let preset = get::<usize>(rec + PRESET);
        if preset_rain(preset, checked).ok_or(())? > 0.0 {
            return Ok(None);
        }
        let kind = kind_of(rec, i, checked).ok_or(())?;
        let Some(b) = rainy_base(kind).filter(|&b| b < n) else { return Ok(None) };
        let base = get::<usize>(table + b * STRIDE + PRESET);
        if base == 0 || base == preset || preset_rain(base, checked).ok_or(())? <= 0.0 {
            return Ok(None);
        }
        Ok(Some((base, kind)))
    }
}

/// Points back every swap the table still holds as ours.
///
/// # Safety
/// On the weather thread; `table` the live table with `n` records, checked.
unsafe fn give_back(swaps: &mut Vec<Swap>, keep: &[(usize, usize)], table: usize, n: usize, checked: &mut Checked) {
    swaps.retain(|s| {
        if keep.contains(&(s.index, s.replacement)) && s.table == table {
            return true;
        }
        if s.table == table && s.index < n {
            let rec = table + s.index * STRIDE;
            // SAFETY: the record is in the checked, writable table.
            unsafe {
                if kind_of(rec, s.index, checked) == Some(s.kind) {
                    let slot = AtomicUsize::from_ptr((rec + PRESET) as *mut usize);
                    let _ = slot.compare_exchange(s.replacement, s.original, Ordering::Relaxed, Ordering::Relaxed);
                }
            }
        }
        false
    });
}

/// The rain of type `i` of the `n` at `table`; `None` if anything is not readable.
unsafe fn rain_of(table: usize, n: usize, i: usize, checked: &mut Checked) -> Option<f32> {
    if i >= n {
        return None;
    }
    let rec = table + i * STRIDE;
    // SAFETY: the table's records were checked whole.
    let own = preset_rain(unsafe { get::<usize>(rec + PRESET) }, checked)?;
    if own > 0.0 {
        return Some(own);
    }
    // SAFETY: as above; the kind pointer is checked before reading through it.
    let kind = unsafe { kind_of(rec, i, checked)? };
    match rainy_base(kind) {
        Some(b) if b < n => preset_rain(unsafe { get::<usize>(table + b * STRIDE + PRESET) }, checked),
        _ => Some(0.0),
    }
}

/// After the title's dynamic weather update, on its weather thread.
///
/// # Safety
/// Only there: the title keeps the weather table alive for the call.
pub(crate) unsafe fn tick() {
    let Some(site) = SITE.get() else { return };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = state.get_or_insert_with(State::default);
    // SAFETY: the globals were checked at install; the title holds the table.
    unsafe {
        let base = site.base;
        let fx = AtomicU32::from_ptr((base + RAIN) as *mut u32);
        let roots = (get::<usize>(base + TYPES), get::<usize>(base + site.g.atmos_preset_mgr_ptr));
        if roots != s.roots {
            s.checked = Checked::default();
            s.roots = roots;
        }
        let want = (|| {
            if site.scripted(&mut s.checked) {
                return None;
            }
            let (table, n) = (roots.0, get::<u32>(base + TYPE_COUNT) as usize);
            if n <= FIRST_CYCLE || n > MOST_TYPES || !table.is_multiple_of(8) || !s.checked.ok(table, n * STRIDE, false) {
                return None;
            }
            let (prev, next, t) = site.shown();
            let prev = rain_of(table, n, usize::try_from(prev).ok()?, &mut s.checked)?;
            let next = match usize::try_from(next) {
                Ok(i) => Some(rain_of(table, n, i, &mut s.checked)?),
                Err(_) => None,
            };
            let r = blend(prev, next, t).min(1.0);
            (r > 0.0).then_some(r)
        })();
        if mode() == Mode::Full {
            let (table, n) = (roots.0, get::<u32>(base + TYPE_COUNT) as usize);
            let writable = n > FIRST_CYCLE && n <= MOST_TYPES && table.is_multiple_of(8) && s.checked.ok(table, n * STRIDE, true);
            let table_ok = want.is_some() && writable;
            let mut keep: Vec<(usize, usize)> = Vec::new();
            if table_ok {
                let (prev, next, _) = site.shown();
                for i in [prev, next].into_iter().filter_map(|i| usize::try_from(i).ok()) {
                    if let Some(sw) = s.swaps.iter().find(|sw| sw.table == table && sw.index == i) {
                        keep.push((i, sw.replacement));
                        continue;
                    }
                    if let Ok(Some((preset, kind))) = swap_for(table, n, i, &mut s.checked) {
                        let slot = AtomicUsize::from_ptr((table + i * STRIDE + PRESET) as *mut usize);
                        let original = slot.load(Ordering::Relaxed);
                        if slot.compare_exchange(original, preset, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                            s.swaps.push(Swap { table, index: i, kind, original, replacement: preset });
                            keep.push((i, preset));
                        }
                    }
                }
            }
            if writable {
                // Swaps of a table that moved are dropped unwritten.
                give_back(&mut s.swaps, &keep, table, n, &mut s.checked);
            } else {
                // The table is not readable as a whole: nothing is ours to put back.
                s.swaps.clear();
            }
            if s.swaps.len() != s.logged_swaps {
                s.logged_swaps = s.swaps.len();
                tracing::info!("rain (LNX_RAIN_FIX=full): {} wet weather(s) use their rain preset (streaks, rain sky)", s.logged_swaps);
            }
        }
        let now = fx.load(Ordering::Relaxed);
        match want {
            Some(r) => {
                let found = match s.held {
                    Some((found, ours)) if ours == now => found,
                    _ if f32::from_bits(now).is_finite() && f32::from_bits(now) < 0.0 => now,
                    // Someone else's value: theirs.
                    _ => {
                        s.held = None;
                        return;
                    }
                };
                let ours = r.to_bits();
                if now == ours || fx.compare_exchange(now, ours, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                    s.held = Some((found, ours));
                }
            }
            None => {
                if let Some((found, ours)) = s.held.take() {
                    let _ = fx.compare_exchange(ours, found, Ordering::Relaxed, Ordering::Relaxed);
                }
            }
        }
        if s.held.is_some() != s.logged {
            s.logged = s.held.is_some();
            tracing::info!("rain (LNX_RAIN_FIX): {}", if s.logged { "drops falling" } else { "drops given back" });
        }
    }
}

extern "system" fn hooked_update() {
    // SAFETY: the detour set the trampoline before the title ran.
    let original: extern "system" fn() = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    original();
    // SAFETY: the title's weather thread, right after its update.
    unsafe { tick() };
}

/// Before the title runs. `weather_hooked`: the weather fix already hooks
/// the dynamic update and calls [`tick`] after it.
pub(crate) fn install(hash: &str, base: usize, size: usize, weather_hooked: bool) {
    if mode() == Mode::Off {
        return;
    }
    let Some(w): Option<Weather> = (hash == BUILD).then(|| larp_game::hooks::hooks(hash).and_then(|h| h.weather)).flatten()
    else {
        tracing::warn!("rain (LNX_RAIN_FIX): not this build; nothing placed");
        return;
    };
    let g = &w.globals;
    let fields = [
        (TYPES, 8, false),
        (TYPE_COUNT, 4, false),
        (PREV, 4, false),
        (NEXT, 4, false),
        (INTERP, 4, false),
        (RAIN, 4, true),
        (g.on_mission_flag, 1, false),
        (g.atmos_preset_mgr_ptr, 8, false),
        (g.force_type_idx, 4, false),
        (g.override_type_idx, 4, false),
    ];
    let fine = fields.iter().all(|&(rva, len, write)| {
        rva + len <= size
            && (base + rva).is_multiple_of(len)
            && region(base + rva).is_some_and(|(b, e, w)| b <= base + rva && base + rva + len <= e && (w || !write))
    });
    if !fine {
        tracing::warn!("rain (LNX_RAIN_FIX): a global is not where expected; nothing placed");
        return;
    }
    if !weather_hooked {
        let f = w.update_dynamic;
        // SAFETY: this exact build, mapped at `base`, no title code running;
        // the detour compares the displaced bytes first.
        if let Err(e) = unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, hooked_update as *const () as usize, &ORIGINAL) } {
            tracing::warn!("rain (LNX_RAIN_FIX): weather update not hooked: {e}");
            return;
        }
    }
    let _ = SITE.set(Site { base, g: w.globals });
    match mode() {
        Mode::Full => tracing::info!("rain (LNX_RAIN_FIX=full): drops, streaks and rain sky driven in free roam"),
        _ => tracing::info!("rain (LNX_RAIN_FIX=1): drops driven in free roam"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(mode_of("1"), Mode::Drops);
        assert_eq!(mode_of(" FULL "), Mode::Full);
        assert_eq!(mode_of("0"), Mode::Off);
        assert_eq!(mode_of(""), Mode::Off);
    }

    #[test]
    fn full_points_a_dry_wet_type_at_its_base_and_back() {
        let mut words = vec![0u64; 18 * STRIDE / 8];
        let t = words.as_mut_ptr() as usize;
        let dry = Box::new([0f32; 8]);
        let mut wet = Box::new([0f32; 8]);
        wet[PRESET_RAIN / 4] = 0.6;
        let kind = Box::new(0x54A6_9840u32);
        // SAFETY: the test's own table.
        unsafe {
            ((t + 17 * STRIDE + PRESET) as *mut usize).write(dry.as_ptr() as usize);
            ((t + 17 * STRIDE + KIND) as *mut usize).write(&*kind as *const u32 as usize);
            ((t + 8 * STRIDE + PRESET) as *mut usize).write(wet.as_ptr() as usize);
            let mut c = Checked::default();
            assert_eq!(swap_for(t, 18, 17, &mut c), Ok(Some((wet.as_ptr() as usize, 0x54A6_9840))));
            assert_eq!(swap_for(t, 18, 8, &mut c), Ok(None), "already rains");
            assert_eq!(swap_for(t, 18, 3, &mut c), Ok(None), "not a wet kind");
            assert_eq!(swap_for(t, 18, 18, &mut c), Err(()));
            let slot = (t + 17 * STRIDE + PRESET) as *mut usize;
            slot.write(wet.as_ptr() as usize);
            let mut swaps = vec![Swap { table: t, index: 17, kind: 0x54A6_9840, original: dry.as_ptr() as usize, replacement: wet.as_ptr() as usize }];
            give_back(&mut swaps, &[(17, wet.as_ptr() as usize)], t, 18, &mut c);
            assert_eq!(swaps.len(), 1, "still shown: kept");
            assert_eq!(slot.read(), wet.as_ptr() as usize);
            give_back(&mut swaps, &[], t, 18, &mut c);
            assert!(swaps.is_empty());
            assert_eq!(slot.read(), dry.as_ptr() as usize, "pointed back");
            // A table that moved is never written.
            slot.write(wet.as_ptr() as usize);
            let mut swaps = vec![Swap { table: t + 8, index: 17, kind: 0x54A6_9840, original: dry.as_ptr() as usize, replacement: wet.as_ptr() as usize }];
            give_back(&mut swaps, &[], t, 18, &mut c);
            assert!(swaps.is_empty());
            assert_eq!(slot.read(), wet.as_ptr() as usize);
        }
    }

    #[test]
    fn blends_and_bad_blends() {
        assert_eq!(blend(0.75, None, 1.0), 0.75);
        assert_eq!(blend(0.75, Some(0.25), 0.5), 0.5);
        assert_eq!(blend(0.5, Some(1.0), f32::NAN), 0.5);
        assert_eq!(blend(0.5, Some(1.0), 7.0), 1.0);
    }

    #[test]
    fn wet_kinds_rain_as_a_base_type_and_sunny_does_not() {
        for kind in [0x54A6_9840, 0x7D71_0BF6, 0xE726_79D5, 0x995C_7F44, 0x7C1C_4A13, 0x6515_D1FA, 0xB677_829F, 0x606D_FA69] {
            assert!(rainy_base(kind).is_some_and(|b| (7..=12).contains(&b) && b != 9), "{kind:#x}");
        }
        assert_eq!(rainy_base(0x614A_1F91), None);
    }

    #[test]
    fn checks_are_kept_per_region() {
        let x = Box::new([0u64; 64]);
        let a = x.as_ptr() as usize;
        let mut c = Checked::default();
        assert!(c.ok(a, 8, true));
        assert_eq!(c.regions.len(), 1);
        assert!(c.ok(a + 8, 8, false));
        assert_eq!(c.regions.len(), 1, "same region: no new query");
        assert!(!c.ok(0x100, 8, false));
    }

    #[test]
    fn a_dry_preset_of_a_wet_kind_rains_as_its_base() {
        // 18 types; type 17 is a cycle "rain" with a dry preset, base 8 rains 0.6.
        let mut words = vec![0u64; 18 * STRIDE / 8];
        // SAFETY: the same bytes, viewed as bytes.
        let table = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), 18 * STRIDE) };
        let dry = Box::new([0f32; 8]);
        let mut wet = Box::new([0f32; 8]);
        wet[PRESET_RAIN / 4] = 0.6;
        let kind = Box::new(0x54A6_9840u32);
        let put = |t: &mut [u8], at: usize, v: usize| t[at..at + 8].copy_from_slice(&v.to_ne_bytes());
        put(table, 17 * STRIDE + PRESET, dry.as_ptr() as usize);
        put(table, 17 * STRIDE + KIND, &*kind as *const u32 as usize);
        put(table, 8 * STRIDE + PRESET, wet.as_ptr() as usize);
        let mut c = Checked::default();
        let t = table.as_ptr() as usize;
        // SAFETY: the test's own table and presets.
        unsafe {
            assert_eq!(rain_of(t, 18, 17, &mut c), Some(0.6));
            assert_eq!(rain_of(t, 18, 8, &mut c), Some(0.6));
            assert_eq!(rain_of(t, 18, 3, &mut c), Some(0.0), "no preset: dry");
            assert_eq!(rain_of(t, 18, 18, &mut c), None, "past the table");
        }
    }
}
