// SPDX-License-Identifier: GPL-3.0-or-later

//! Faults of the game's own that a PC meets and a console does not, or seldom: each kept from ending the game, or put
//! right, in the game's code (build 1.0.2.1 only).
//!
//! Every fix has a switch (`=0` leaves the game's code alone; F10 and the launcher have them all) and a module that says
//! what goes wrong and where. What they share is here: a place of the game's code is compared byte for byte before
//! anything is written, one line in the log says what was put in, and what was caught is counted, for the crash report
//! and the end of a run. The findings are other projects', named in each module and in `docs/CREDITS.md`; the code is
//! ours.

mod jobs;
mod objects;
mod phone;
mod records;
mod small;
mod titlesearch;
mod vehicles;
mod world;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The first 16 hex digits of build 1.0.2.1's BLAKE3 hash.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// Bytes of the game's code, at an offset in its image.
struct Place {
    at: usize,
    bytes: &'static [u8],
}

/// The bytes at `at`.
///
/// # Safety
/// `len` readable bytes lie there, which nothing changes while they are looked at.
unsafe fn code<'a>(at: usize, len: usize) -> &'a [u8] {
    // SAFETY: the caller's promise.
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }
}

/// Whether all of `places` hold the bytes they should.
///
/// # Safety
/// `base` is the mapped image and reaches past every place.
unsafe fn same(base: usize, places: &[Place]) -> Result<(), String> {
    // SAFETY: the caller's promise.
    match places.iter().find(|p| unsafe { code(base + p.at, p.bytes.len()) } != p.bytes) {
        Some(p) => Err(format!("the code at +{:#x} is not the one known", p.at)),
        None => Ok(()),
    }
}

/// `what` with the place's offset, for an error of the loader's.
fn at(place: usize) -> impl Fn(larp_loader::DetourError) -> String {
    move |e| format!("+{place:#x}: {e}")
}

fn switched_on(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Something caught since the start, with the words for it.
struct Caught {
    times: AtomicU64,
    /// After the number: "times ...".
    words: &'static str,
}

impl Caught {
    const fn new(words: &'static str) -> Self {
        Self { times: AtomicU64::new(0), words }
    }

    /// Counts `n`, with a line in the log at the first and then at most one for each doubling.
    fn add(&self, n: u64) {
        let before = self.times.fetch_add(n, Relaxed);
        if n > 0 && (before == 0 || before.ilog2() != (before + n).ilog2()) {
            tracing::warn!("game fix: {} {}", before + n, self.words);
        }
    }

    fn said(&self) -> Option<String> {
        let n = self.times.load(Relaxed);
        (n > 0).then(|| format!("game fix: {n} {}", self.words))
    }
}

/// One fix: its switch, what it is called in the log, and what puts it in.
type Fix = (&'static str, &'static str, unsafe fn(usize) -> Result<(), String>);

const FIXES: &[Fix] = &[
    ("LNX_BUSY_SCENES", "busy scenes (room for 40,000 draw records, and no crash past them)", records::place),
    ("LNX_JOB_SLOTS", "job slots (more of them, for a processor with no time left)", jobs::place),
    ("LNX_OBJECT_LIST", "object list (kept within its room)", objects::place),
    ("LNX_TITLE_SEARCH", "title screen search (nothing found is an answer)", titlesearch::place),
    ("LNX_VEHICLE_LIST", "vehicle list (one that leads back into itself is not walked)", vehicles::place),
    ("LNX_INTERIOR_GUARD", "interiors (one that is not loaded yet is passed over)", world::interiors),
    ("LNX_PART_GUARD", "body parts (one that is missing is an answer)", world::parts),
    ("LNX_PHONE_PHOTO", "phone photos (taken once the flash has faded)", phone::photo),
    ("LNX_PHONE_LIGHT", "phone brightness (no jump as it comes up or goes away)", phone::light),
    ("LNX_WATER_GLASS", "glass seen from under water", small::glass),
    ("LNX_MISSION_WAITS", "mission waits (scripts hear 60 FPS where there is no limit)", small::rate),
];

/// Puts in every fix that is not switched off.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(hash: &str, base: usize) {
    if !hash.to_ascii_lowercase().starts_with(BUILD_1_0_2_1) {
        tracing::warn!("game fixes: known for build 1.0.2.1 only, none put in");
        return;
    }
    for (switch, name, place) in FIXES {
        if !switched_on(std::env::var(switch).ok().as_deref()) {
            tracing::info!("game fix: {name}: off ({switch}=0)");
            continue;
        }
        // SAFETY: the caller's promise; the places are this build's.
        match unsafe { place(base) } {
            Ok(()) => tracing::info!("game fix: {name}: on ({switch}=0: off)"),
            Err(why) => tracing::warn!("game fix: {name}: not put in: {why}"),
        }
    }
}

fn each_said(line: &mut dyn FnMut(String)) {
    [
        records::said(),
        jobs::said(),
        objects::LEFT_OUT.said(),
        titlesearch::NOTHING.said(),
        vehicles::BROKEN.said(),
        world::NOT_LOADED.said(),
        world::parts_said(),
    ]
    .into_iter()
    .flatten()
    .for_each(line);
}

/// For the crash report.
pub fn crash_lines(line: &mut dyn FnMut(String)) {
    each_said(line);
}

/// For the end of a run.
pub fn summary() {
    each_said(&mut |said| tracing::info!("{said}"));
}

/// Address space laid out as the game's image, of which only what a test writes is there.
#[cfg(all(test, windows))]
mod image {
    use super::Place;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    pub struct Image {
        pub base: usize,
    }

    impl Image {
        pub fn new(places: &[Place]) -> Self {
            // SAFETY: a new reservation of our own, as large as the image is in memory.
            let base = unsafe { VirtualAlloc(std::ptr::null(), 0xAD0_0000, MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as usize;
            assert_ne!(base, 0, "no address space");
            let image = Self { base };
            for p in places {
                image.write(p.at, p.bytes);
            }
            image
        }

        pub fn commit(&self, at: usize, len: usize) {
            // SAFETY: inside our reservation; committing a page again leaves what it holds.
            let got = unsafe { VirtualAlloc((self.base + at) as *const _, len, MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
            assert!(!got.is_null(), "+{at:#x} not committed");
        }

        pub fn write(&self, at: usize, bytes: &[u8]) {
            if bytes.is_empty() {
                return;
            }
            self.commit(at, bytes.len());
            // SAFETY: committed just now.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.base + at) as *mut u8, bytes.len()) };
        }

        pub fn read<T: Copy>(&self, at: usize) -> T {
            // SAFETY: committed by the test that asks.
            unsafe { ((self.base + at) as *const T).read_unaligned() }
        }

        /// An address of a function of ours, as code that jumps to it: `jmp [rip+0]`.
        pub fn stand_in(&self, at: usize, function: usize) {
            let mut code = vec![0xff, 0x25, 0, 0, 0, 0];
            code.extend_from_slice(&(function as u64).to_le_bytes());
            self.write(at, &code);
        }
    }

    impl Drop for Image {
        fn drop(&mut self) {
            // SAFETY: our own reservation, whose code no thread runs any more.
            unsafe { VirtualFree(self.base as *mut _, 0, MEM_RELEASE) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fix_is_on_unless_it_is_switched_off() {
        assert!(switched_on(None) && switched_on(Some("")) && switched_on(Some("1")));
        for off in ["0", " off ", "FALSE", "no"] {
            assert!(!switched_on(Some(off)), "{off:?}");
        }
    }

    #[test]
    fn every_fix_has_its_row_in_the_settings() {
        use larp_game::settings::{SETTINGS, Target};
        for (switch, ..) in FIXES {
            let row = SETTINGS.iter().find(|s| matches!(s.target, Target::Switch(var, ..) if var == *switch));
            let row = row.unwrap_or_else(|| panic!("{switch} is not in the settings"));
            assert!(matches!(row.target, Target::Switch(_, ["0", "1"], "on")), "{switch}: off, on, and on unless chosen");
        }
    }

    #[test]
    fn a_count_is_said_only_once_there_is_one() {
        let caught = Caught::new("things");
        assert_eq!(caught.said(), None);
        caught.add(0);
        assert_eq!(caught.said(), None);
        caught.add(3);
        caught.add(1);
        assert_eq!(caught.said().unwrap(), "game fix: 4 things");
    }

    #[cfg(windows)]
    #[test]
    fn code_that_differs_by_a_byte_is_refused_by_every_fix() {
        let image = image::Image::new(&[]);
        for places in [records::PLACES, objects::PLACES, titlesearch::PLACES, vehicles::PLACES, world::INTERIOR_PLACES, world::PART_PLACES, small::GLASS_PLACES] {
            for p in places {
                let mut other = p.bytes.to_vec();
                *other.last_mut().unwrap() ^= 1;
                image.write(p.at, &other);
            }
        }
        for (switch, _, place) in FIXES {
            // The others read more of the image than this test has.
            if matches!(*switch, "LNX_JOB_SLOTS" | "LNX_PHONE_LIGHT" | "LNX_PHONE_PHOTO" | "LNX_MISSION_WAITS") {
                continue;
            }
            // SAFETY: the test's own image, whose code nothing runs.
            assert!(unsafe { place(image.base) }.is_err(), "{switch}");
        }
    }
}
