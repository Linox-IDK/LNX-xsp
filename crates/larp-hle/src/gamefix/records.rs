// SPDX-License-Identifier: GPL-3.0-or-later

//! The crash of a very full scene (`0xC0000005`, a write to `0x10` at `+0x4f3fc13`).
//!
//! Each set of textures and buffers something is drawn with has a record of 48 bytes in a pool of 20,000, made once at
//! the start. With all of them in use the function that hands one out (`+0x4f3fad0`) looks once more under its lock, gets
//! none, and writes the new record to the address it got: 0.
//!
//! Two things are done about it:
//!
//! - **Room.** The pool gets 40,000 records, and so does the pool of 32-byte records beside it. 40,000 is as far as it
//!   goes: the list of records to be freed each frame has that many places. The two regions the pools lie in are made
//!   4 MB larger each; where Windows has no room for that, they and the pools stay as the game has them.
//! - **The end.** A thread that finds no record even so gets the game's own record for "nothing", which it makes first and
//!   never frees, and a place of ours to write to. What it draws may lack its textures for a moment.
//!
//! The larger pool is larp-more-better's (`poolfix.rs`); its end is @sanleesam's, in VODKA (pull request 3802). Ours
//! differs in that the end needs no call into Rust from the game's code, so no register but the two it answers in changes.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::{Place, at};

/// `() -> u8`: takes the memory of the two regions, of the sizes at [`REGIONS`].
const TAKE_REGIONS: Place = Place { at: 0x5c5_ff00, bytes: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40] };
/// `(numbers, bytes, u32)`: lays the pools out in them. The count of 48-byte records is at [`COUNT_AT`] in its numbers.
const LAY_OUT: Place = Place { at: 0x0cc_8170, bytes: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53] };
/// `(pool) -> count`: how many each of the 24 small pools has. `mov rax, [rip+...]`.
const COUNT_OF: Place = Place { at: 0x50c_ef10, bytes: &[0x48, 0x8b, 0x05, 0xd9, 0xff, 0xae, 0x05] };
/// In the function that hands a record out, once it has one or none: `mov [rsi], eax` (its number, to the caller);
/// `mov rax, rdi` (its address, 0 for none).
const HANDED: Place = Place { at: 0x4f3_fc06, bytes: &[0x89, 0x06, 0x48, 0x89, 0xf8] };
pub(super) const PLACES: &[Place] = &[TAKE_REGIONS, LAY_OUT, COUNT_OF, HANDED];

/// The sizes of the two regions (u64), in the image.
const REGIONS: [usize; 2] = [0xa94_3918, 0xa94_3920];
/// The number (u32) of the record for "nothing", in the image.
const NOTHING: usize = 0x6ba_7c30;
const COUNT_AT: usize = 0x18;
/// The pool of 32-byte records among the 24.
const SMALL_POOL: u32 = 9;

const MOST: u32 = 40_000;
/// What each region grows by: the 20,000 records are under 1 MB, the rest is for how the pools are laid out.
const MORE: u64 = 4 << 20;

static BASE: AtomicUsize = AtomicUsize::new(0);
/// All three functions lead here: a pool is made larger only then.
static READY: AtomicBool = AtomicBool::new(false);
/// The regions were taken at their larger size.
static ROOM: AtomicBool = AtomicBool::new(false);
static TAKE_REGIONS_WAS: AtomicUsize = AtomicUsize::new(0);
static LAY_OUT_WAS: AtomicUsize = AtomicUsize::new(0);
static COUNT_OF_WAS: AtomicUsize = AtomicUsize::new(0);

/// As many as the game has, or [`MOST`] where that is more. A pool it does not make stays unmade.
fn more_than(count: u32) -> u32 {
    if count == 0 { 0 } else { count.max(MOST) }
}

/// Takes the regions with `take`, larger at first. `sizes` keep what they were taken with.
fn take_larger(sizes: [&AtomicU64; 2], take: impl Fn() -> u8) -> (u8, bool) {
    let was = sizes.map(|s| s.load(Ordering::Relaxed));
    if was.contains(&0) {
        return (take(), false);
    }
    for (size, was) in sizes.iter().zip(was) {
        size.store(was + MORE, Ordering::Relaxed);
    }
    let taken = take();
    if taken != 0 {
        return (taken, true);
    }
    // The game gave back what it had taken of them; now as it would have asked.
    for (size, was) in sizes.iter().zip(was) {
        size.store(was, Ordering::Relaxed);
    }
    (take(), false)
}

extern "system" fn take_regions() -> u8 {
    // SAFETY: the function as it was, kept before this one was led to.
    let take: extern "system" fn() -> u8 = unsafe { std::mem::transmute(TAKE_REGIONS_WAS.load(Ordering::Acquire)) };
    if !READY.load(Ordering::Acquire) {
        return take();
    }
    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: two aligned numbers of the image, which only this function's own thread reads at the start.
    let sizes = REGIONS.map(|r| unsafe { &*((base + r) as *const AtomicU64) });
    let (taken, larger) = take_larger(sizes, || take());
    ROOM.store(larger, Ordering::Release);
    if !larger {
        tracing::warn!("busy scenes: no room for larger pools, they stay as the game has them");
    }
    taken
}

extern "system" fn lay_out(numbers: *mut u8, bytes: usize, third: u32) -> usize {
    // SAFETY: as above.
    let lay: extern "system" fn(*mut u8, usize, u32) -> usize = unsafe { std::mem::transmute(LAY_OUT_WAS.load(Ordering::Acquire)) };
    if ROOM.load(Ordering::Acquire) && !numbers.is_null() {
        // SAFETY: the numbers the game made for this call, on its stack.
        unsafe {
            let count = numbers.add(COUNT_AT).cast::<u32>();
            let was = count.read_unaligned();
            count.write_unaligned(more_than(was));
            tracing::info!("busy scenes: {} draw records in place of {was}", more_than(was));
        }
    }
    lay(numbers, bytes, third)
}

extern "system" fn count_of(pool: u32) -> u32 {
    // SAFETY: as above.
    let of: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(COUNT_OF_WAS.load(Ordering::Acquire)) };
    let count = of(pool);
    if pool == SMALL_POOL && ROOM.load(Ordering::Acquire) { more_than(count) } else { count }
}

/// Where a thread writes a record it did not get, and how many did.
#[repr(C, align(64))]
struct Spill {
    times: AtomicU32,
    _pad: u32,
    /// The address of [`NOTHING`].
    nothing: AtomicUsize,
    _rest: [u64; 6],
    /// One of 64 for a thread, by the low byte of its number (a multiple of 4), so that two seldom share one. Nobody
    /// reads them.
    places: std::cell::UnsafeCell<[[u8; 64]; 64]>,
}
// SAFETY: the places are written by the game's code alone and read by nobody; the rest is atomic.
unsafe impl Sync for Spill {}

static SPILL: Spill = Spill {
    times: AtomicU32::new(0),
    _pad: 0,
    nothing: AtomicUsize::new(0),
    _rest: [0; 6],
    places: std::cell::UnsafeCell::new([[0; 64]; 64]),
};

/// In place of [`HANDED`]: the same, once a record that is not there (`rdi` 0) has become the one for "nothing".
fn handed_stub(spill: &'static Spill) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xff, 0x75, 0]; // test rdi, rdi; jnz there
    let from = code.len();
    code.extend([0x65, 0x0f, 0xb6, 0x3c, 0x25, 0x48, 0, 0, 0]); // movzx edi, byte gs:[48h] (the thread's number)
    code.extend([0xc1, 0xe7, 0x04]); // shl edi, 4 (its 64ths times 64)
    code.extend([0x48, 0xb8]); // mov rax, spill
    code.extend((std::ptr::from_ref(spill) as u64).to_le_bytes());
    code.extend([0x48, 0x8d, 0x7c, 0x38, 0x40]); // lea rdi, [rax+rdi+40h] (its place)
    code.extend([0xf0, 0xff, 0x00]); // lock inc dword [rax]
    code.extend([0x48, 0x8b, 0x40, 0x08]); // mov rax, [rax+8]
    code.extend([0x8b, 0x00]); // mov eax, [rax] (the number of "nothing")
    code[from - 1] = (code.len() - from) as u8;
    code.extend(HANDED.bytes); // there:
    code.push(0xc3);
    code
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: the caller's promise, here and below; each of the loader's functions compares its bytes again.
    unsafe {
        super::same(base, PLACES)?;
        SPILL.nothing.store(base + NOTHING, Ordering::Release);
        larp_loader::call_stub(base + HANDED.at, HANDED.bytes, &handed_stub(&SPILL)).map_err(at(HANDED.at))?;
        BASE.store(base, Ordering::Release);
        for (place, rip_relative, ours, was) in [
            (&TAKE_REGIONS, &[][..], take_regions as *const () as usize, &TAKE_REGIONS_WAS),
            (&LAY_OUT, &[][..], lay_out as *const () as usize, &LAY_OUT_WAS),
            (&COUNT_OF, &[3][..], count_of as *const () as usize, &COUNT_OF_WAS),
        ] {
            larp_loader::detour(base + place.at, place.bytes, rip_relative, ours, was).map_err(at(place.at))?;
        }
    }
    READY.store(true, Ordering::Release);
    Ok(())
}

pub(super) fn said() -> Option<String> {
    let times = SPILL.times.load(Ordering::Relaxed);
    (times > 0).then(|| format!("game fix: {times} times the draw records were all in use (each would have been a crash)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_grows_to_its_most_and_never_shrinks() {
        assert_eq!([0, 1, 20_000, 40_000, 50_000].map(more_than), [0, 40_000, 40_000, 40_000, 50_000]);
    }

    #[test]
    fn regions_that_do_not_fit_are_taken_as_the_game_asks() {
        let run = |start: [u64; 2], most: u64| {
            let sizes = start.map(AtomicU64::new);
            let got = take_larger([&sizes[0], &sizes[1]], || u8::from(sizes.iter().all(|s| s.load(Ordering::Relaxed) <= most)));
            (got, sizes.map(AtomicU64::into_inner))
        };
        assert_eq!(run([100, 200], u64::MAX), ((1, true), [100 + MORE, 200 + MORE]));
        assert_eq!(run([100, 200], 1000), ((1, false), [100, 200]));
        assert_eq!(run([100, 200], 1), ((0, false), [100, 200]), "a start without memory fails as it did");
        assert_eq!(run([0, 200], u64::MAX), ((1, false), [0, 200]), "sizes that are not set yet");
    }

    #[cfg(windows)]
    mod run {
        use super::*;
        use crate::gamefix::image::Image;
        use std::sync::atomic::AtomicU32 as Seen;

        static LAID: Seen = Seen::new(0);
        extern "system" fn takes() -> u8 {
            1
        }
        extern "system" fn lays(numbers: *const u8, bytes: usize, third: u32) -> usize {
            // SAFETY: the test's numbers.
            LAID.store(unsafe { numbers.add(COUNT_AT).cast::<u32>().read_unaligned() }, Ordering::Relaxed);
            bytes + third as usize
        }

        /// Our stand-in behind the bytes of the game's that a detour carries along.
        fn function(image: &Image, place: &Place, undo: &[u8], to: usize) {
            image.write(place.at + place.bytes.len(), undo);
            image.stand_in(place.at + place.bytes.len() + undo.len(), to);
        }

        #[test]
        fn a_full_scene_gets_more_records_and_past_them_the_one_for_nothing() {
            let image = Image::new(PLACES);
            // add rsp, 40h; pop rbx, rdi, rsi, r14, r15
            function(&image, &TAKE_REGIONS, &[0x48, 0x83, 0xc4, 0x40, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0x41, 0x5f], takes as *const () as usize);
            // pop rbx, rbp, rdi, rsi, r12, r13, r14, r15
            function(&image, &LAY_OUT, &[0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f], lays as *const () as usize);
            // mov eax, [rax+rcx*4]; ret: the counts, by the pointer the first instruction loads.
            image.write(COUNT_OF.at + 7, &[0x8b, 0x04, 0x88, 0xc3]);
            let counts: [u32; 24] = std::array::from_fn(|i| 100 + i as u32);
            image.write(COUNT_OF.at + 7 + 0x5ae_ffd9, &(counts.as_ptr() as u64).to_le_bytes());
            for r in REGIONS {
                image.write(r, &(64u64 << 20).to_le_bytes());
            }
            image.write(NOTHING, &7u32.to_le_bytes());
            // push rsi; push rdi; mov rsi, rdx; mov rdi, rcx; mov eax, r8d | handed | pop rdi; pop rsi; ret
            let before = [0x56, 0x57, 0x48, 0x89, 0xd6, 0x48, 0x89, 0xcf, 0x44, 0x89, 0xc0];
            image.write(HANDED.at - before.len(), &before);
            image.write(HANDED.at + HANDED.bytes.len(), &[0x5f, 0x5e, 0xc3]);

            // SAFETY: the test's own image; nothing runs its code yet.
            unsafe { place(image.base) }.unwrap();
            // SAFETY: the code written above, of these signatures.
            let (take, lay, of, hand) = unsafe {
                (
                    std::mem::transmute::<usize, extern "system" fn() -> u8>(image.base + TAKE_REGIONS.at),
                    std::mem::transmute::<usize, extern "system" fn(*mut u8, usize, u32) -> usize>(image.base + LAY_OUT.at),
                    std::mem::transmute::<usize, extern "system" fn(u32) -> u32>(image.base + COUNT_OF.at),
                    std::mem::transmute::<usize, extern "system" fn(usize, *mut u32, u32) -> usize>(image.base + HANDED.at - before.len()),
                )
            };
            assert_eq!((of(SMALL_POOL), of(3)), (109, 103), "nothing grows before its room is there");
            assert_eq!(take(), 1);
            assert_eq!(REGIONS.map(|r| image.read::<u64>(r)), [68 << 20; 2]);
            assert_eq!((of(SMALL_POOL), of(3)), (MOST, 103));
            let mut numbers = [0u8; 0x20];
            numbers[COUNT_AT..][..4].copy_from_slice(&20_000u32.to_le_bytes());
            assert_eq!(lay(numbers.as_mut_ptr(), 5, 6), 11);
            assert_eq!(LAID.load(Ordering::Relaxed), MOST);

            let mut number = 0;
            assert_eq!((hand(0x1234_5678_9abc, &mut number, 55), number), (0x1234_5678_9abc, 55), "a record is handed on as it is");
            assert_eq!(SPILL.times.load(Ordering::Relaxed), 0);
            let place = hand(0, &mut number, 55);
            assert_eq!((number, SPILL.times.load(Ordering::Relaxed)), (7, 1));
            let places = SPILL.places.get() as usize;
            assert!((places..places + 64 * 64).contains(&place) && place % 64 == 0, "a whole place of ours");
        }
    }
}
