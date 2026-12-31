//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

const UI_FRONTEND_ACTIVE: usize = 0x0984_8c01;

const USER_PAUSE: usize = 0x0abb_e2e0;

const MENU_PAUSE: usize = 0x0abb_e2e1;

const SYS_PAUSE: usize = 0x0744_6278;

const UI_HUD_MGR: usize = 0x0999_abd8;

const HUD_STD_STATE_VFN: usize = 0x04df_8430;

const HUD_PAUSE_MENU: u32 = 0x01c4_6ad2; // joaat("pause_menu")

/// The pages that hide the world: the title asks for the first four at one place (`0x144ec8ab0`: one whose name is not
/// known, `help_menu` and `progress` beside `pause_menu`), and for `map` beside them wherever it asks for those
/// (`0x144ec8a80`; `0x14123de70` puts the two and the pause bytes together).
const HUD_PAGES: [u32; 5] = [HUD_PAUSE_MENU, 0x7b28_cd27, 0xd18a_333e, 0x40f5_7733, 0x8646_b488];

fn ptr_ok(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
}

/// The HUD component `hash`, from the HUD manager's sorted table (`count` entries at `entries`), when it keeps its state
/// where the standard ones do.
unsafe fn hud_comp(base: usize, entries: u64, count: usize, hash: u32) -> Option<u64> {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let entry = entries + (mid * 16) as u64;
        // SAFETY: the caller checked `entries` points at a table of `count` entries.
        let entry_hash = unsafe { (entry as *const u32).read_unaligned() };
        match entry_hash.cmp(&hash) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                // SAFETY: each pointer is checked before it is read through.
                return unsafe {
                    let comp = ((entry + 8) as *const u64).read_unaligned();
                    let vtbl = if ptr_ok(comp) { (comp as *const u64).read_unaligned() } else { 0 };
                    let standard = ptr_ok(vtbl)
                        && ((vtbl + 0x28) as *const u64).read_unaligned() == (base + HUD_STD_STATE_VFN) as u64;
                    standard.then_some(comp)
                };
            }
        }
    }
    None
}

/// Whether the page `hash` is open or on its way out, as the title asks it of its pages: its state is 2 or more.
unsafe fn hud_page_up(base: usize, entries: u64, count: usize, hash: u32) -> bool {
    // SAFETY: as above.
    unsafe { hud_comp(base, entries, count, hash).is_some_and(|comp| ((comp + 0x3a) as *const u8).read() >= 2) }
}

/// The HUD table, when it is there: `(entries, count)`.
unsafe fn hud_table(base: usize) -> Option<(u64, usize)> {
    // SAFETY: `base + UI_HUD_MGR` lies in the known build's `.data`; the
    // manager is checked before it is read through.
    unsafe {
        let mgr = ((base + UI_HUD_MGR) as *const u64).read_unaligned();
        if !ptr_ok(mgr) {
            return None;
        }
        let entries = ((mgr + 0x20) as *const u64).read_unaligned();
        let count = ((mgr + 0x28) as *const u16).read_unaligned() as usize;
        ((1..=4096).contains(&count) && ptr_ok(entries)).then_some((entries, count))
    }
}

/// Whether the title's pause menu, its map or a page beside them is open, as the
/// title asks it itself ([`HUD_PAGES`]). Not told by a pause, nor
/// by the map's own hooks (`crate::mapmouse`), which `LNX_USUAL_MAP_MOUSE=0` leaves
/// out. Always false on a build the HUD table is not known for.
pub fn is_title_menu_open() -> bool {
    let base = KNOWN.load(Ordering::Acquire);
    // SAFETY: `KNOWN` is set only for the known build; the table is checked by `hud_table`.
    base != 0
        && unsafe {
            hud_table(base)
                .is_some_and(|(entries, count)| HUD_PAGES.iter().any(|page| hud_page_up(base, entries, count, *page)))
        }
}

/// Whether the title's pause menu itself is open, as [`is_title_menu_open`] tells it with the map and the other pages.
pub fn is_pause_menu_open() -> bool {
    let base = KNOWN.load(Ordering::Acquire);
    // SAFETY: as in [`is_title_menu_open`].
    base != 0
        && unsafe { hud_table(base).is_some_and(|(entries, count)| hud_page_up(base, entries, count, HUD_PAUSE_MENU)) }
}

/// Whether this build's menus are known: else none of them is ever said to be open.
pub fn knows_the_menus() -> bool {
    known_image() != 0
}

/// The title's image once it is known to be build 1.0.2.1; 0 else.
pub(crate) fn known_image() -> usize {
    KNOWN.load(Ordering::Acquire)
}

/// Whether the title is paused or shows its own menu over the world (the map
/// among them): no name of a player belongs over that. Always false on a
/// build these are not known for.
pub fn is_world_covered() -> bool {
    let base = KNOWN.load(Ordering::Acquire);
    if base == 0 {
        return false;
    }
    // SAFETY: `KNOWN` is set only for the known build; the RVAs lie in its `.data`.
    unsafe {
        [UI_FRONTEND_ACTIVE, USER_PAUSE, MENU_PAUSE, SYS_PAUSE]
            .into_iter()
            .any(|at| *((base + at) as *const u8) != 0)
            || is_title_menu_open()
    }
}
