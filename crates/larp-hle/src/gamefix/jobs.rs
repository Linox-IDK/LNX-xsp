// SPDX-License-Identifier: GPL-3.0-or-later

//! The crash of a processor that has no time left (`0x80000003` at `+0x8f67e7`).
//!
//! The game splits the work of a frame into batches of jobs for its threads. Each batch holds one of a few slots until its
//! last job is done. Where the processor is busy (an old one, one with few cores, a recording beside the game) batches
//! take longer, and the one that finds every slot in use runs into the breakpoint the game has there.
//!
//! The pool gets four times the slots, and at least 16 (0.04 MB each, made once at the start). A batch that finds none
//! even so waits until one is given back: `larp_loader::enable_job_wait`, under the same switch.
//!
//! The larger pool is larp-more-better's (`jobpool.rs`), the least of 16 mythical-larp's by way of PengVIn, the waiting
//! recompdev's in tequila and VODKA.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{Place, at};

/// In the pool's maker, the call that looks up how many slots it has.
const ASKS: Place = Place { at: 0x5ad_a160, bytes: &ASKS_CALL };
const ASKS_CALL: [u8; 5] = [0xe8, 0xdb, 0x4d, 0x5f, 0xff];
/// `(table, buckets, name, default) -> count`, for all of the game's pools.
const LOOK_UP: usize = 0x50c_ef40;
/// This pool's name.
const NAME: u32 = 0x2b86_8553;

const TIMES: u32 = 4;
const LEAST: u32 = 16;
/// 154 MB: far more than any count seen, for a number that makes no sense.
const MOST: u32 = 4096;

static LOOK_UP_AT: AtomicUsize = AtomicUsize::new(0);
static SAID: AtomicBool = AtomicBool::new(false);

fn more_than(count: u32) -> u32 {
    count.saturating_mul(TIMES).max(LEAST).min(MOST).max(count)
}

extern "system" fn look_up(table: usize, buckets: u32, name: u32, default: u32) -> u32 {
    // SAFETY: the game's function, kept before the call was led here, with its own arguments.
    let own: extern "system" fn(usize, u32, u32, u32) -> u32 = unsafe { std::mem::transmute(LOOK_UP_AT.load(Ordering::Acquire)) };
    let count = own(table, buckets, name, default);
    if name != NAME {
        return count;
    }
    let made = more_than(count);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("job slots: {made} in place of {count}");
    }
    made
}

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    LOOK_UP_AT.store(base + LOOK_UP, Ordering::Release);
    // SAFETY: the caller's promise; the call's bytes are compared by the loader.
    unsafe { larp_loader::call_site(base + ASKS.at, &ASKS_CALL, look_up as *const () as usize) }.map_err(at(ASKS.at))?;
    // SAFETY: as above.
    if unsafe { larp_loader::enable_job_wait(base) } {
        Ok(())
    } else {
        Err("there are more slots, but one that finds none does not wait: the code there is not the one known".into())
    }
}

pub(super) fn said() -> Option<String> {
    let (times, ms) = larp_loader::job_waits();
    (times > 0).then(|| format!("game fix: {times} times every job slot was in use; {ms} ms waited in all (each would have been a crash)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_times_the_slots_and_sixteen_at_least() {
        assert_eq!([0, 1, 3, 4, 5, 64, 2000, 5000, u32::MAX].map(more_than), [16, 16, 16, 16, 20, 256, 4096, 5000, u32::MAX]);
    }

    #[cfg(windows)]
    #[test]
    fn only_this_pool_gets_more() {
        extern "system" fn three(_: usize, _: u32, _: u32, default: u32) -> u32 {
            3 * default
        }
        let image = crate::gamefix::image::Image::new(&[]);
        image.stand_in(LOOK_UP, three as *const () as usize);
        // sub rsp, 28h | the call | add rsp, 28h; ret
        image.write(ASKS.at - 4, &[0x48, 0x83, 0xec, 0x28]);
        image.write(ASKS.at, &ASKS_CALL);
        image.write(ASKS.at + 5, &[0x48, 0x83, 0xc4, 0x28, 0xc3]);
        // SAFETY: the test's image; the code of the waiting is not in it, and its page is read.
        image.commit(0x8f_6000, 0x1000);
        assert!(unsafe { place(image.base) }.unwrap_err().contains("does not wait"));
        // SAFETY: the code just written.
        let ask: extern "system" fn(usize, u32, u32, u32) -> u32 = unsafe { std::mem::transmute(image.base + ASKS.at - 4) };
        assert_eq!((ask(0, 1, NAME, 1), ask(0, 1, NAME + 1, 1)), (16, 3));
    }
}
