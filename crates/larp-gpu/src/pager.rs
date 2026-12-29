//! The layer's allocator of streamed memory, in place of the title's pager.
//!
//! **What it replaces.** The title's pager hands streamed resources
//! address ranges in two windows (A for the CPU, B for the GPU) and
//! maps pool pages under them with page-mapping calls on its own copy
//! queue. Here the windows are one
//! arena of ordinary title memory, write-watched like any plain reservation
//! (`crate::watch`), and nothing is mapped or unmapped in it: the
//! front end replaces the pager's entry points whole (`apps/larp`
//! `hooks::stream_pager`) and they call this module. `xmem_pager_init`
//! publishes the arena as both windows, so every address the title derives
//! from them (window B to A and back) is the arena address itself; the
//! title's own windows stay reserved and idle.
//!
//! **The arena.** A reservation of the window's size in the title's own
//! window's address range, made by the runtime as the title's plain
//! reservations are (`larp_hle` xmem `XMemVirtualAlloc`, registered in
//! `crate::regions`). Its pages are committed where the title's pager
//! mapped pool pages and decommitted where it unmapped them: a block's
//! first pages, as many as its chunk's size rounded to 64 KiB (the title
//! maps no more of a block), and a small page, at the hand-out; all of them
//! when the block or the emptied small page goes back to the free ones
//! (one a storage read still writes: when it leaves its rest). So what the
//! process has committed of the arena is what is handed out, and a title
//! or layer access to memory given back faults as it would on the console
//! once the unmap ran, where it read whatever the next owner wrote. The
//! layer's own reads of title memory at an address it holds from before a
//! release go through the kernel and fail there (`crate::safecopy`). Two
//! of its accesses come after the recording. The rectangle expansion
//! (`crate::draw`) reads its vertices at the submission: a streamed
//! buffer's only where a pipeline got no rectangle stage and its vertex
//! buffer is a piece (the pieces' line counts those reads). It reads a
//! piece's system copy with a copy that fails instead of faulting
//! (`crate::safecopy` `copy_known`): a page decommitted by then leaves the
//! rectangles zeroed and not drawn (counted in the pieces' line), and one
//! handed out again holds the next owner's bytes, as on the console. A
//! read-back's rows (`crate::host` `read_backs`) are written to the
//! address of the title's buffer object, which for a streamed buffer is
//! its piece's and no memory at all (`crate::pieces`).
//!
//! **The shapes.** As the title's pager hands them out:
//! - A chunk of over 61441 bytes gets a block of its own: 64 KiB pages, a
//!   power of two of them, aligned to the block's size, from a buddy
//!   allocator over the arena's pages ([`Buddy`]); the lowest free address
//!   that fits is taken.
//! - A smaller chunk gets 4 KiB slots in a small page (one 64 KiB page of 16
//!   slots); a chunk of the CPU (a resource map's virtual chunk) and one of
//!   the GPU (a physical chunk) never share a page. The first run of free
//!   slots that fits is taken, in the lowest page that has one.
//! - A map with a page count (`small_pages`, the trim of its last virtual
//!   chunk) gives back all of that chunk but its first slots: its page
//!   becomes a small page whose first `small_pages` slots stay handed out.
//!
//! **The budget.** The title's counter `g_mem_stream_pool_used` is kept as
//! the title's pager keeps it, under the title's own lock
//! (`g_xmem_pager_lock`, through the title's lock functions): a block adds
//! its chunk's size rounded to 64 KiB at the map's success, a new small
//! page adds 64 KiB, a small page emptied takes it back. A map whose
//! estimate does not fit under `g_mem_stream_pool_budget` is refused and
//! sets `g_mem_stream_starved`; a new small page is refused when the
//! counter stands at the budget. The peak is kept. This module keeps its
//! own count from what it holds, for the frame line beside the title's.
//!
//! **The GPU side.** Nothing of the arena is on the card: a buffer whose
//! memory lies in it has a piece of the layer's buffers (`crate::pieces`),
//! made from its bytes there and released when the memory comes back here
//! (a block, a small page's slots), and the ray-tracing structures named
//! in that memory end with it (`crate::rt::released`). Mip levels hold no
//! range of the arena: they are held under handles (`crate::mips`). A
//! loaded texture's bytes come with its chunk and go to the card under a
//! handle at the place; the pages that hold nothing else stay handed out
//! and committed, their content given up (`crate::streamed::placed`). Where
//! the title's pager would have unmapped pages of window B, the texture
//! events hear it (`crate::texevents::unmapped`).
//!
//! **Reads in flight.** The title's pager counts a block's users: a storage
//! read into a block holds it from its enqueue to its batch's poll, so a
//! block released meanwhile is not handed out again until the read is done.
//! Here a block or an emptied small page that a read the layer serves still
//! writes ([`install`]'s question, answered by the storage queue) rests
//! until it does not, and is looked at again before the next block is taken.
//! The title's count leaves at the release, as the title's does.
//!
//! **Checks.** A wrong hand-out corrupts memory silently. Every hand-out is
//! taken from free space only, so two live ones cannot overlap; every
//! release is checked against what is live there (a block of that shape, or
//! slots all handed out), and one that does not match is refused and said
//! loudly ([`breach`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::{self, Relaxed}};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

/// Why a [`FreeSignal`] wait ended, from the condvar result: the wait ended
/// with its predicate false (the generation moved past the starting epoch),
/// or at the backoff deadline with the predicate still true.
///
/// Two limits matter, both verified by removing `notify_all` from
/// `notify_up_to`: after a lost notification the generation has still moved
/// (it is bumped before notifying), and `wait_timeout_while` rechecks the
/// predicate when its inner wait times out, so it then still reports the
/// predicate-false outcome. `WaitEnd` alone therefore cannot distinguish a
/// prompt wake from a lost wake discovered at the deadline. The tests that
/// prove a wake pair it with the bounded exit handshake in `ParkedWaiter`:
/// the waiter parks far longer than the exit bound, so an exit received
/// inside the bound can only have been ended by the predicate change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WaitEnd {
    /// The wait ended with the predicate false: the generation had moved.
    Freed,
    /// The deadline expired with the predicate still true: the generation
    /// had not moved, so nothing freed this wait's signal.
    Timeout,
}

/// The pager's page and a small page's slot.
pub const PAGE: usize = 64 << 10;
const SLOT: usize = 4 << 10;
/// The smallest chunk that gets a block of its own (the title's
/// `xmem_pager_alloc_resource_map`: a chunk of 0 to 61441 bytes gets slots).
const BIG: u64 = 61442;
/// Orders of the buddy allocator: blocks of 1 to 2^MAX_ORDER pages.
const MAX_ORDER: usize = 20;

/// Where the title keeps what the allocator works with: offsets resolved to
/// addresses in its image.
#[derive(Clone, Copy, Debug)]
pub struct Title {
    /// `g_xmem_pager_lock` and the title's functions that take and give
    /// it (`fn(&lock)`).
    pub lock: usize,
    pub lock_fn: usize,
    pub unlock_fn: usize,
    /// `g_mem_stream_pool_used`, `g_mem_stream_pool_budget` (eight bytes
    /// each), `g_mem_stream_starved` (a byte) and the peak of the used
    /// count (eight bytes).
    pub used: usize,
    pub budget: usize,
    pub starved: usize,
    pub peak: usize,
    /// `g_mem_stream_category_budgets`: [`CATEGORIES`] budgets of eight
    /// bytes each.
    pub categories: usize,
    /// `g_sys_pause_q`, the title's pause reasons (a byte); 0: unknown.
    pub pause: usize,
}

/// LNX-xsp: a budget lowered by following the card ([`follow`]) lends the
/// same way, up to the title's own.
///
/// MiniXS 2.2 (the 8 GB teleport deadlock): bit 1 of `g_sys_pause_q` is held
/// while the title holds the game for the streaming around a point. With a
/// budget lowered by `--stream-budget` and the pool full, nothing it waits
/// for can come in and the title breaks into the debugger (`0x80000003`).
/// In that pause a refused hand-out raises the budget instead (a loan), up
/// to the title's own, less what the card has no room for (at least
/// [`EMERGENCY_PAUSE_LOAN`]); after the pause it steps back down with the
/// use. `LARP_STREAM_LOAN=0`: off.
pub const STREAMING_PAUSE: u8 = 1 << 1;
const LOAN_STEP: u64 = 64 << 20;
const EMERGENCY_PAUSE_LOAN: u64 = 256 << 20;
/// The title's own budget and the lowered one; 0 while not lowered.
static OWN: AtomicU64 = AtomicU64::new(0);
static LOWERED: AtomicU64 = AtomicU64::new(0);
/// The ceiling of the pause held now; 0 outside one.
static CEILING: AtomicU64 = AtomicU64::new(0);
static LOANS: AtomicU64 = AtomicU64::new(0);
/// Said once that a hand-out was refused in this pause.
static REFUSED_IN_PAUSE: AtomicBool = AtomicBool::new(false);

fn loan_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_STREAM_LOAN").is_none_or(|v| v != "0"))
}

/// The title's streaming categories, each with a budget of its own.
const CATEGORIES: usize = 10;

/// Where the title keeps the allocator's lock and counters ([`install`]).
static TITLE: OnceLock<Title> = OnceLock::new();
/// The pool budget the launch asked for, in bytes; 0 for the title's own
/// ([`install`], [`lower_budget`]).
static ASKED: AtomicU64 = AtomicU64::new(0);
/// Whether a storage read the layer serves, not finished, writes `[at, at +
/// len)` (`larp_hle` dstorage `destination_in_flight`).
static IN_FLIGHT: OnceLock<fn(usize, usize) -> bool> = OnceLock::new();
/// The arena's start and length, from [`open`].
static ARENA: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
/// The length of the reservation [`open`] was given, which the title is told as its windows'
/// size (the arena is its whole 64 KiB pages).
static RESERVED: AtomicUsize = AtomicUsize::new(0);

/// Whether any of `[at, at + len)` lies in the address range of streamed memory: the
/// reservation published as the pager's windows, `[base, base + its size)` as the title tests
/// an address against them (false before [`open`]). No buffer of `crate::rt` that holds
/// ray-tracing structures has a card range that meets it, so a structure's card address is
/// never a prebuilt structure's title address, nor an address the title would rebase as one
/// of its windows'.
pub(crate) fn meets_window(at: u64, len: u64) -> bool {
    let (base, size) = (ARENA[0].load(Relaxed) as u64, RESERVED.load(Relaxed) as u64);
    size != 0 && at < base + size && base < at.saturating_add(len.max(1))
}

/// Whether `[at, at + len)` lies in the arena (none before [`open`]).
pub(crate) fn in_arena(at: usize, len: usize) -> bool {
    let (base, size) = (ARENA[0].load(Relaxed), ARENA[1].load(Relaxed));
    size != 0 && at >= base && at.checked_add(len).is_some_and(|end| end <= base + size)
}

/// The front end replaced the pager's entry points; `title` is where the
/// title keeps its lock and counters, `in_flight` whether a storage read
/// still writes a range, `budget` the pool budget the launch asked for in
/// place of the title's ([`lower_budget`]). Call before the title runs.
pub fn install(title: Title, in_flight: fn(usize, usize) -> bool, budget: Option<u64>) {
    let _ = TITLE.set(title);
    let _ = IN_FLIGHT.set(in_flight);
    ASKED.store(budget.unwrap_or(0), Relaxed);
}

/// The budget the launch asked for (`larp run --stream-budget`) takes
/// the place of the title's, with the category budgets lowered in its
/// ratio.
///
/// The title's budgets are constants its graphics init sets by the console
/// it sees (`xmem_set_stream_budgets`: the pool's and one for each
/// category), sized for a console's memory; it asks the system nothing.
/// The card's memory the layer takes for streamed textures and buffers
/// follows what the title streams, so a card with less memory than the
/// console needs the title to stream less, and the budgets are the title's
/// own means for that: its fit lowers the level caps of the lowest
/// priority owners of a category that is over its budget, and a hand-out
/// past the pool's is refused. Lowering the pool's alone would refuse
/// loads without telling the fit what to thin, hence the categories.
///
/// Called from [`open`]: the title's init calls the pager's init right
/// after it has set the budgets and has read the pool's for nothing but
/// that call's arguments, and no hand-out comes before it. A budget is a
/// multiple of 64 KiB, as the title counts its use (a small page is
/// refused where the use equals the budget). Only lower: one at or above
/// the title's leaves the title's.
fn lower_budget() {
    let asked = ASKED.load(Relaxed) & !0xFFFF;
    if asked == 0 {
        return;
    }
    let t = title();
    // SAFETY: the title's pool budget, eight bytes in its mapped image.
    let own = unsafe { (t.budget as *const u64).read_volatile() };
    if own == 0 || asked >= own {
        tracing::warn!(
            asked_mb = asked >> 20,
            title_mb = own >> 20,
            "streamed memory: the budget asked for (--stream-budget) is not below the title's, which stays"
        );
        return;
    }
    let mut categories = [[0u64; 2]; CATEGORIES];
    for (i, c) in categories.iter_mut().enumerate() {
        let at = (t.categories + i * 8) as *mut u64;
        // SAFETY: the title's ten budgets, eight bytes each, in its mapped
        // image; its init thread is in the pager's init and nothing reads
        // them before a hand-out.
        unsafe {
            c[0] = at.read_volatile();
            c[1] = ((u128::from(c[0]) * u128::from(asked) / u128::from(own)) as u64) & !0xFFFF;
            at.write_volatile(c[1]);
        }
    }
    // SAFETY: the title's pool budget, as above.
    unsafe { (t.budget as *mut u64).write_volatile(asked) };
    OWN.store(own, Relaxed);
    LOWERED.store(asked, Relaxed);
    let mb = |i: usize| categories.iter().map(|c| format!("{:.1}", c[i] as f64 / 1048576.0)).collect::<Vec<_>>().join(", ");
    tracing::info!(
        "streamed memory: the title's pool budget lowered from {} MB to {} MB (--stream-budget), its category budgets from {} MB to {} MB",
        own >> 20,
        asked >> 20,
        mb(0),
        mb(1)
    );
}

/// `LARP_STREAM_FOLLOW=1` ( off unless set): the title's
/// streaming budgets follow the card memory the system really gives.
///
/// The title's budgets are constants sized for a console ([`lower_budget`]).
/// When another program holds a large part of the card, the system's budget
/// for this process falls far below what those constants make the title
/// stream (measured 8 Dec 2026: 8.3 GB of 16 beside another game, 12.9 GB
/// alone), the kept textures are all dropped and the use still sits at the
/// budget: textures are then thrown out and read again in turn. The title's
/// own answer to less memory is its fit, which lowers the level caps of the
/// lowest priority owners of a category over its budget, so this lowers
/// the category budgets by a sixteenth of the title's own at a time while
/// the use stays within a thirty-second of the budget for [`FOLLOW_OVER`],
/// and gives a sixteenth back after a while with room under the layer's
/// target ([`Back`]). Never under [`FOLLOW_LEAST`] sixteenths,
/// never over the title's own (or the launch's `--stream-budget`).
///
/// The pool's budget is lowered with them but never under the pool's use
/// plus [`FOLLOW_POOL_ROOM`]: a hand-out past the pool's budget is refused,
/// and the use only falls as the fit thins, so the pool's follows it down.
static BASE: OnceLock<(u64, [u64; CATEGORIES])> = OnceLock::new();

const FOLLOW_LEAST: u32 = 8;
const FOLLOW_OVER: std::time::Duration = std::time::Duration::from_secs(8);
const FOLLOW_POOL_ROOM: u64 = 128 << 20;
const FOLLOW_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// When [`follow`] gives a sixteenth back: after `held` with `spare` bytes
/// free under the layer's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Back {
    spare: u64,
    held: std::time::Duration,
}

/// `LNX_STREAM_BACK=0`: 2 GB free for 45 s, as before.
const BACK_BEFORE: Back = Back { spare: 2 << 30, held: std::time::Duration::from_secs(45) };
/// The least room asked for.
const BACK_LEAST: u64 = 512 << 20;
/// A budget from which on [`BACK_LARGE_HELD`] is enough (a 12 GB card is given
/// about 11).
const BACK_LARGE: u64 = 10 << 30;
const BACK_LARGE_HELD: std::time::Duration = std::time::Duration::from_secs(15);

/// `LNX_STREAM_BACK` (on unless `0`): the budgets come back once two steps'
/// worth of the title's own pool is free, and sooner on a large card.
///
/// 2 GB free is a third of an 8 GB card's budget and much of a 12 GB one's:
/// one full moment (a load, another program) can leave the budgets at half
/// for the run. In 43 logged runs on an 8 GB card they went down in each and
/// came back in none. (There the use never fell under the target afterwards,
/// so this gives that card nothing back while it is that full.)
///
/// What a step gives back is at most a sixteenth of the pool, so with two
/// free the use ends a step under the target and under the line where a step
/// down begins ([`follow_line`]): no going back and forth. That a large card
/// near its target should get its detail back sooner is larp-more-better
/// 0.8.1's idea; its pressure levels are not ours, and neither is its code.
fn back(pool: u64, budget: u64, on: bool) -> Back {
    if !on {
        return BACK_BEFORE;
    }
    Back {
        spare: (pool / 8).clamp(BACK_LEAST, BACK_BEFORE.spare),
        held: if budget >= BACK_LARGE { BACK_LARGE_HELD } else { BACK_BEFORE.held },
    }
}

fn back_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch_on("LNX_STREAM_BACK");
        tracing::info!(on, "streamed memory: lowered budgets come back with less room free (LNX_STREAM_BACK=0 turns it off)");
        on
    })
}

struct Follow {
    sixteenths: u32,
    looked: Option<std::time::Instant>,
    over_since: Option<std::time::Instant>,
    room_since: Option<std::time::Instant>,
}

/// The pool budget [`follow`] set last; 0: none. A loan is repaid down to
/// it rather than to the lowered budget.
static FOLLOW_POOL: AtomicU64 = AtomicU64::new(0);

static FOLLOW: Mutex<Follow> = Mutex::new(Follow { sixteenths: 16, looked: None, over_since: None, room_since: None });

fn follow_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_STREAM_FOLLOW").is_ok_and(|v| !matches!(v.trim(), "" | "0" | "off"));
        if on {
            tracing::info!(
                "streamed memory: the title's streaming budgets follow the card memory the system gives (LARP_STREAM_FOLLOW)"
            );
        }
        on
    })
}

/// The sixteenths after a look: one less after `over` at the budget, one
/// more after `room` with memory to spare for `held`, else the same.
fn follow_step(sixteenths: u32, over: std::time::Duration, room: std::time::Duration, held: std::time::Duration) -> u32 {
    if over >= FOLLOW_OVER {
        sixteenths.saturating_sub(1).max(FOLLOW_LEAST)
    } else if room >= held {
        (sixteenths + 1).min(16)
    } else {
        sixteenths
    }
}

/// The use past which [`follow`] steps down.
fn follow_line(budget: u64) -> u64 {
    budget.saturating_sub((budget / 32).max(128 << 20))
}

/// A budget of `base` at `sixteenths`, a multiple of 64 KiB.
fn follow_budget(base: u64, sixteenths: u32) -> u64 {
    ((u128::from(base) * u128::from(sixteenths) / 16) as u64) & !0xFFFF
}

/// The pool's budget at `sixteenths`: not under the pool's use plus
/// [`FOLLOW_POOL_ROOM`], not over the base.
fn follow_pool(base: u64, sixteenths: u32, used: u64) -> u64 {
    let floor = used.saturating_add(FOLLOW_POOL_ROOM + 0xFFFF) & !0xFFFF;
    follow_budget(base, sixteenths).max(floor).min(base)
}

/// The card's memory was looked at ([`crate::cardmem`], once a frame):
/// `budget`, `target` and `used` as the layer goes by them.
pub(crate) fn follow(budget: u64, target: u64, used: u64) {
    if !follow_on() {
        return;
    }
    let (Some(t), Some(&(pool, categories))) = (TITLE.get(), BASE.get()) else { return };
    let now = std::time::Instant::now();
    let mut f = FOLLOW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if f.looked.is_some_and(|at| now.duration_since(at) < FOLLOW_EVERY) {
        return;
    }
    // A loan in the title's streaming pause holds the budget (`Locked::lend`):
    // a step now would take it back and bring the deadlock back.
    if CEILING.load(Relaxed) != 0 {
        return;
    }
    f.looked = Some(now);
    let over = used > follow_line(budget);
    let back = back(pool, budget, back_on());
    // (`LNX_CARD_TARGET_PCT` can put the target over the line.)
    let under = if back_on() { target.min(follow_line(budget)) } else { target };
    let room = used.saturating_add(back.spare) < under;
    f.over_since = if over { f.over_since.or(Some(now)) } else { None };
    f.room_since = if room { f.room_since.or(Some(now)) } else { None };
    let since = |at: Option<std::time::Instant>| at.map_or(std::time::Duration::ZERO, |at| now.duration_since(at));
    let next = follow_step(f.sixteenths, since(f.over_since), since(f.room_since), back.held);
    // SAFETY: the title's counter and budgets, eight bytes each in its
    // mapped image, as in `lower_budget`; an aligned eight-byte store is
    // whole to the title's readers.
    let pool_used = unsafe { (t.used as *const u64).read_volatile() };
    let pool_next = follow_pool(pool, next, pool_used);
    if next == f.sixteenths {
        // The pool's budget follows the use down after a step.
        if next < 16 {
            // SAFETY: as above.
            unsafe { (t.budget as *mut u64).write_volatile(pool_next) };
            FOLLOW_POOL.store(pool_next, Relaxed);
        }
        return;
    }
    for (i, &own) in categories.iter().enumerate() {
        // SAFETY: as above.
        unsafe { ((t.categories + i * 8) as *mut u64).write_volatile(follow_budget(own, next)) };
    }
    // SAFETY: as above.
    unsafe { (t.budget as *mut u64).write_volatile(pool_next) };
    FOLLOW_POOL.store(pool_next, Relaxed);
    tracing::info!(
        from_sixteenths = f.sixteenths,
        to_sixteenths = next,
        pool_budget_mb = pool_next >> 20,
        pool_used_mb = pool_used >> 20,
        own_pool_mb = pool >> 20,
        card_budget_mb = budget >> 20,
        card_used_mb = used >> 20,
        "streamed memory: the title's streaming budgets changed with the card memory the system gives (LARP_STREAM_FOLLOW)"
    );
    f.sixteenths = next;
    (f.over_since, f.room_since) = (None, None);
}

/// The budgets the title runs with (its own, or the launch's lower ones)
/// are kept for [`follow`]. Called from [`open`] after [`lower_budget`].
fn keep_base() {
    let t = title();
    let mut categories = [0u64; CATEGORIES];
    for (i, c) in categories.iter_mut().enumerate() {
        // SAFETY: as in `lower_budget`.
        *c = unsafe { ((t.categories + i * 8) as *const u64).read_volatile() };
    }
    // SAFETY: as in `lower_budget`.
    let pool = unsafe { (t.budget as *const u64).read_volatile() };
    if pool != 0 {
        let _ = BASE.set((pool, categories));
    }
}


/// The arena `[base, base + len)` was reserved (in place of
/// `xmem_pager_init`): hand-outs come from it from now on.
pub fn open(base: usize, len: usize) {
    let pages = (len / PAGE) as u32;
    RESERVED.store(len, Relaxed);
    ARENA[0].store(base, Relaxed);
    ARENA[1].store(pages as usize * PAGE, Relaxed);
    *state() = Some(State::new(base, pages));
    lower_budget();
    keep_base();
    tracing::debug!(
        base = format_args!("{base:#x}"),
        len = format_args!("{:#x}", pages as usize * PAGE),
        "streamed memory: the layer's allocator serves the pager's hand-outs from this arena (both of the pager's \
         windows)"
    );
    // A structure buffer made before the range was known may meet it (counted).
    crate::rt::window_opened(base as u64, len as u64);
}

/// The arena of `len` bytes could not be reserved: the pager's windows
/// stay unset (said).
pub fn not_reserved(len: usize) {
    tracing::error!(
        len = format_args!("{len:#x}"),
        "streamed memory: the arena could not be reserved; the pager's windows stay unset"
    );
}

fn title() -> &'static Title {
    TITLE.get().expect("the allocator is installed before the title runs")
}

/// The title's lock, held while this lives.
struct Locked(&'static Title);

impl Locked {
    fn take() -> Locked {
        let t = title();
        // SAFETY: the title's lock function on its lock, as its pager calls it.
        let lock: extern "system" fn(usize) = unsafe { std::mem::transmute(t.lock_fn) };
        lock(t.lock);
        Locked(t)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: as above.
        let unlock: extern "system" fn(usize) = unsafe { std::mem::transmute(self.0.unlock_fn) };
        unlock(self.0.lock);
    }
}

impl Locked {
    fn used(&self) -> u64 {
        // SAFETY: the title's counter, eight bytes in its image; written
        // under the lock this holds.
        unsafe { (self.0.used as *const u64).read_volatile() }
    }
    fn set_used(&self, v: u64) {
        // SAFETY: as above.
        unsafe { (self.0.used as *mut u64).write_volatile(v) }
    }
    fn budget(&self) -> u64 {
        // SAFETY: as above.
        unsafe { (self.0.budget as *const u64).read_volatile() }
    }
    fn set_budget(&self, v: u64) {
        // SAFETY: the title's pool budget, eight bytes in its image; read
        // by the title under the lock this holds.
        unsafe { (self.0.budget as *mut u64).write_volatile(v) }
    }
    fn streaming_pause(&self) -> bool {
        // SAFETY: the title's pause reasons, a byte in its image.
        self.0.pause != 0 && unsafe { (self.0.pause as *const u8).read_volatile() } & STREAMING_PAUSE != 0
    }
    /// A hand-out of `asked` bytes past the budget: lent in the title's
    /// streaming pause (true), refused otherwise.
    fn lend(&self, asked: u64) -> bool {
        if !self.streaming_pause() {
            return false;
        }
        let limit = loan_limit(LOWERED.load(Relaxed), OWN.load(Relaxed), FOLLOW_POOL.load(Relaxed), BASE.get().map_or(0, |b| b.0));
        let lent = loan_on() && limit != 0 && self.borrow(asked, limit);
        if !lent && !REFUSED_IN_PAUSE.swap(true, Relaxed) {
            tracing::warn!(
                "streamed memory: the title waits for streaming with its pool full at {} MB: a hand-out is refused",
                self.budget() >> 20
            );
        }
        lent
    }
    /// A loan of `asked` bytes, the budget at most `limit` with it.
    fn borrow(&self, asked: u64, limit: u64) -> bool {
        let budget = self.budget();
        let mut ceiling = CEILING.load(Relaxed);
        if ceiling == 0 {
            let room = crate::cardmem::room();
            ceiling = loan_ceiling(budget, limit, room);
            CEILING.store(ceiling, Relaxed);
            tracing::info!(
                "streamed memory: the title waits for streaming with its pool full at {} MB: hand-outs are lent \
                 up to {} MB in this pause (LARP_STREAM_LOAN)",
                budget >> 20,
                ceiling >> 20
            );
        }
        let Some(to) = loan(self.used(), asked, budget, ceiling) else { return false };
        self.set_budget(to);
        LOANS.fetch_add(1, Relaxed);
        true
    }
    /// Outside the pause, a lent budget steps back down with the use.
    fn repay(&self) {
        if REFUSED_IN_PAUSE.load(Relaxed) && !self.streaming_pause() {
            REFUSED_IN_PAUSE.store(false, Relaxed);
            tracing::info!("streamed memory: the streaming pause is over after a refused hand-out");
        }
        let lowered = repay_to(LOWERED.load(Relaxed), FOLLOW_POOL.load(Relaxed));
        if lowered == 0 || (CEILING.load(Relaxed) == 0 && self.budget() <= lowered) || self.streaming_pause() {
            return;
        }
        let budget = self.budget();
        if CEILING.swap(0, Relaxed) != 0 {
            tracing::info!(
                loans = LOANS.load(Relaxed),
                "streamed memory: the streaming pause is over at {} MB; the budget steps back to {} MB as the use falls",
                budget >> 20,
                lowered >> 20
            );
        }
        let to = repaid(budget, lowered, self.used());
        if to != budget {
            self.set_budget(to);
        }
    }
    fn starve(&self) {
        // SAFETY: the title's flag, a byte in its image.
        unsafe { (self.0.starved as *mut u8).write_volatile(1) }
    }
    fn peak(&self) {
        let used = self.used();
        // SAFETY: the title's peak, eight bytes in its image.
        unsafe {
            let peak = self.0.peak as *mut u64;
            if peak.read_volatile() < used {
                peak.write_volatile(used);
            }
        }
    }
}

/// What a block was handed out for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A resource map's virtual chunk: the CPU's.
    Cpu,
    /// A physical chunk: the GPU's.
    Gpu,
}

#[derive(Clone, Copy, Debug)]
struct Block {
    order: u8,
    kind: Kind,
    /// Its first pages that are committed: its chunk's.
    committed: u32,
}

/// A small page: whether it holds GPU chunks, and which of its 16 slots are
/// handed out.
#[derive(Clone, Copy, Debug)]
struct Small {
    gpu: bool,
    used: u16,
}

/// The longest run of free slots in a small page's bitmap: its start and
/// length.
fn longest_free(used: u16) -> (u32, u32) {
    let (mut best, mut at, mut run) = ((0, 0), 0, 0);
    for slot in 0..16 {
        if used >> slot & 1 == 0 {
            if run == 0 {
                at = slot;
            }
            run += 1;
            if run > best.1 {
                best = (at, run);
            }
        } else {
            run = 0;
        }
    }
    best
}

/// The first run of `n` free slots in a small page's bitmap.
fn first_fit(used: u16, n: u32) -> Option<u32> {
    let mask = ((1u32 << n) - 1) as u16;
    (0..=16 - n).find(|&slot| used & (mask << slot) == 0)
}

/// The buddy allocator over the arena's pages: free blocks by order, each
/// at a page aligned to its size.
struct Buddy {
    free: Vec<BTreeSet<u32>>,
}

impl Buddy {
    fn new(pages: u32) -> Buddy {
        let mut free = vec![BTreeSet::new(); MAX_ORDER + 1];
        let mut at = 0u32;
        while at < pages {
            let order = (0..=MAX_ORDER as u32)
                .rev()
                .find(|&k| at % (1 << k) == 0 && at as u64 + (1u64 << k) <= pages as u64)
                .unwrap_or(0);
            free[order as usize].insert(at);
            at += 1 << order;
        }
        Buddy { free }
    }

    /// A block of 2^`order` pages: the lowest free one that fits.
    fn take(&mut self, order: usize) -> Option<u32> {
        let (mut k, at) =
            (order..=MAX_ORDER).filter_map(|k| Some((k, *self.free[k].first()?))).min_by_key(|&(_, at)| at)?;
        self.free[k].remove(&at);
        while k > order {
            k -= 1;
            self.free[k].insert(at + (1 << k));
        }
        Some(at)
    }

    fn give(&mut self, mut at: u32, mut order: usize) {
        while order < MAX_ORDER {
            let buddy = at ^ (1 << order);
            if !self.free[order].remove(&buddy) {
                break;
            }
            at = at.min(buddy);
            order += 1;
        }
        self.free[order].insert(at);
    }
}

/// The order of the block for `bytes`: the power of two of pages that holds
/// them.
fn order_for(bytes: u64) -> usize {
    let pages = bytes.div_ceil(PAGE as u64).max(1);
    pages.next_power_of_two().trailing_zeros() as usize
}

fn round64k(bytes: u64) -> u64 {
    bytes.wrapping_add(0xFFFF) & !0xFFFF
}

struct State {
    base: usize,
    pages: u32,
    buddy: Buddy,
    /// Live blocks by first page.
    blocks: BTreeMap<u32, Block>,
    /// Small pages by page, and per class (CPU 0, GPU 1) and longest free
    /// run (1 to 16) the pages that have it.
    small: BTreeMap<u32, Small>,
    runs: [[BTreeSet<u32>; 17]; 2],
    /// Blocks given back while a storage read still wrote them (first
    /// page, order and committed pages): free again once it does not
    /// ([`State::settle`]).
    resting: Vec<(u32, usize, u32)>,
    /// What is handed out, by the allocator's own count: blocks of chunks
    /// (their chunks' bytes rounded to 64 KiB), small pages (64 KiB each).
    counted: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn new(base: usize, pages: u32) -> State {
        State {
            base,
            pages,
            buddy: Buddy::new(pages),
            blocks: BTreeMap::new(),
            small: BTreeMap::new(),
            runs: std::array::from_fn(|_| std::array::from_fn(|_| BTreeSet::new())),
            resting: Vec::new(),
            counted: 0,
        }
    }

    fn address(&self, page: u32) -> usize {
        self.base + page as usize * PAGE
    }

    /// The arena page of `address`, if it lies in the arena.
    fn page_of(&self, address: usize) -> Option<u32> {
        let off = address.checked_sub(self.base)?;
        let page = (off / PAGE) as u32;
        (page < self.pages).then_some(page)
    }

    /// Whether a storage read still writes the block of 2^`order` pages at
    /// `page`. Each ask walks the storage requests under the scheduler's
    /// lock, with this allocator's held: counted, with its time.
    fn written(&self, page: u32, order: usize) -> bool {
        let Some(f) = IN_FLIGHT.get() else { return false };
        let started = std::time::Instant::now();
        let written = f(self.address(page), PAGE << order);
        add(IN_FLIGHT_ASKS, 1);
        add(IN_FLIGHT_NS, started.elapsed().as_nanos() as u64);
        written
    }

    /// A block nothing holds any more, its first `committed` pages
    /// committed, goes back to the free ones and its pages to the system,
    /// unless a storage read still writes it: then it rests as it is.
    fn give(&mut self, page: u32, order: usize, committed: u32) {
        if self.written(page, order) {
            self.resting.push((page, order, committed));
            add(RESTED, 1);
        } else {
            self.decommit(page, committed);
            self.buddy.give(page, order);
        }
    }

    /// The resting blocks whose reads are done go back to the free ones.
    fn settle(&mut self) {
        if self.resting.is_empty() {
            return;
        }
        let resting = std::mem::take(&mut self.resting);
        for (page, order, committed) in resting {
            if self.written(page, order) {
                self.resting.push((page, order, committed));
            } else {
                self.decommit(page, committed);
                self.buddy.give(page, order);
            }
        }
    }

    /// Commits `pages` pages from `page`, which a hand-out takes from the
    /// free ones (none of them committed); false if the host refused.
    fn commit(&self, page: u32, pages: u32) -> bool {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
        let _zone = larp_tracy::zone_fine!("streamed: arena pages committed");
        let started = std::time::Instant::now();
        let (at, len) = (self.address(page), pages as usize * PAGE);
        // SAFETY: inside the arena's reservation, which is ours.
        let done = unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT, PAGE_READWRITE) };
        add(SYSTEM_NS, started.elapsed().as_nanos() as u64);
        if done.is_null() {
            tracing::error!(
                at = format_args!("{at:#x}"),
                len = format_args!("{len:#x}"),
                error = std::io::Error::last_os_error().to_string(),
                "streamed memory: the host refused to commit pages of the arena; the hand-out is refused"
            );
            return false;
        }
        add(COMMITS, 1);
        COMMITTED.fetch_add(len as u64, Relaxed);
        true
    }

    /// The `pages` committed pages from `page`, of a block that goes back
    /// to the free ones, go back to the system. Refused (said): they stay
    /// committed and counted, a later hand-out's commit finds them so, and
    /// the count of committed bytes runs high by them from then on.
    fn decommit(&self, page: u32, pages: u32) {
        use windows_sys::Win32::System::Memory::{MEM_DECOMMIT, VirtualFree};
        let _zone = larp_tracy::zone_fine!("streamed: arena pages decommitted");
        let started = std::time::Instant::now();
        let (at, len) = (self.address(page), pages as usize * PAGE);
        // SAFETY: pages of the arena's reservation that nothing is handed
        // out in and no storage read writes (`give`, `settle`).
        let done = unsafe { VirtualFree(at as *mut _, len, MEM_DECOMMIT) } != 0;
        add(SYSTEM_NS, started.elapsed().as_nanos() as u64);
        if !done {
            tracing::error!(
                at = format_args!("{at:#x}"),
                len = format_args!("{len:#x}"),
                error = std::io::Error::last_os_error().to_string(),
                "streamed memory: the host refused to decommit pages of the arena; they stay committed"
            );
            return;
        }
        add(DECOMMITS, 1);
        COMMITTED.fetch_sub(len as u64, Relaxed);
    }

    /// A block that holds `bytes`, handed out as `kind`: it counts `bytes`
    /// (a multiple of 64 KiB).
    fn block(&mut self, bytes: u64, kind: Kind) -> Option<usize> {
        let order = order_for(bytes);
        self.settle();
        let Some(page) = self.buddy.take(order) else {
            add(REFUSED_ROOM, 1);
            return None;
        };
        let committed = (round64k(bytes) / PAGE as u64) as u32;
        if !self.commit(page, committed) {
            self.buddy.give(page, order);
            add(REFUSED_ROOM, 1);
            return None;
        }
        self.blocks.insert(page, Block { order: order as u8, kind, committed });
        self.counted += round64k(bytes);
        Some(self.address(page))
    }

    /// Gives back the block at `address` that was handed out as `kind` for
    /// `bytes`: its bytes counted, or None (said) if no such block is live.
    fn unblock(&mut self, address: usize, bytes: u64, kind: Kind, what: &str) -> Option<Block> {
        let page = self.page_of(address).filter(|&p| self.address(p) == address);
        let Some((page, b)) = page.and_then(|p| Some((p, *self.blocks.get(&p)?))) else {
            breach(format_args!("{what}: {address:#x}+{bytes:#x} is no block handed out; nothing is given back"));
            return None;
        };
        if b.kind != kind || (PAGE << b.order) < round64k(bytes) as usize {
            breach(format_args!(
                "{what}: {address:#x}+{bytes:#x} does not match the block handed out there ({:?}, {:#x} bytes); \
                 nothing is given back",
                b.kind,
                PAGE << b.order
            ));
            return None;
        }
        self.blocks.remove(&page);
        self.give(page, b.order as usize, b.committed);
        self.counted = self.counted.saturating_sub(round64k(bytes));
        // The buffers whose memory lies in it have their pieces released, and the
        // ray-tracing structures named in it end.
        crate::pieces::released(address, PAGE << b.order);
        crate::rt::released(address, PAGE << b.order);
        Some(b)
    }

    fn index(&mut self, page: u32, s: Small, on: bool) {
        let run = if s.used == u16::MAX { 0 } else { longest_free(s.used).1 } as usize;
        if run == 0 {
            return;
        }
        let set = &mut self.runs[usize::from(s.gpu)][run];
        if on {
            set.insert(page);
        } else {
            set.remove(&page);
        }
    }

    fn set_small(&mut self, page: u32, s: Small) {
        if let Some(old) = self.small.insert(page, s) {
            self.index(page, old, false);
        }
        self.index(page, s, true);
    }

    /// `n` slots (1 to 16) in a small page of the class, from an existing
    /// page if one has them; a new page adds 64 KiB to the title's count,
    /// unless it stands at the budget.
    fn slots(&mut self, t: &Locked, n: u32, gpu: bool) -> Option<usize> {
        if n <= 15 {
            let found = (n as usize..=16)
                .filter_map(|run| self.runs[usize::from(gpu)][run].first().copied())
                .min();
            if let Some(page) = found {
                let mut s = self.small[&page];
                let slot = first_fit(s.used, n).expect("a page indexed by its longest free run has it");
                s.used |= (((1u32 << n) - 1) as u16) << slot;
                self.set_small(page, s);
                return Some(self.address(page) + slot as usize * SLOT);
            }
        }
        if t.used() >= t.budget() && !t.lend(PAGE as u64) {
            add(REFUSED_BUDGET, 1);
            return None;
        }
        self.settle();
        let Some(page) = self.buddy.take(0) else {
            add(REFUSED_ROOM, 1);
            return None;
        };
        if !self.commit(page, 1) {
            self.buddy.give(page, 0);
            add(REFUSED_ROOM, 1);
            return None;
        }
        t.set_used(t.used() + PAGE as u64);
        self.counted += PAGE as u64;
        self.set_small(page, Small { gpu, used: ((1u32 << n) - 1) as u16 });
        add(SMALL_PAGES, 1);
        Some(self.address(page))
    }

    /// Gives back `n` slots from `address` (the title's
    /// `xmem_pager_free_small`): a page handed out as a one-page block
    /// becomes a small page first, all of its slots handed out; a small page
    /// emptied goes back, and takes 64 KiB from the title's count. Returns the
    /// resulting contiguous free slot run on the touched small-page class.
    fn unslot(&mut self, t: &Locked, address: usize, n: u32, what: &str) -> FreedSlots {
        let Some(page) = self.page_of(address) else {
            breach(format_args!("{what}: {address:#x} is outside the arena; nothing is given back"));
            return FreedSlots::default();
        };
        let slot = ((address - self.address(page)) / SLOT) as u32;
        if n == 0 || slot + n > 16 || address % SLOT != 0 {
            breach(format_args!(
                "{what}: {n} slots from {address:#x} do not lie in one small page; nothing is given back"
            ));
            return FreedSlots::default();
        }
        if !self.small.contains_key(&page) {
            match self.blocks.get(&page) {
                Some(b) if b.order == 0 => {
                    let gpu = b.kind == Kind::Gpu;
                    self.blocks.remove(&page);
                    // Its 64 KiB stay counted, as the small page's.
                    self.set_small(page, Small { gpu, used: u16::MAX });
                    add(MADE_SMALL, 1);
                }
                _ => {
                    breach(format_args!(
                        "{what}: {n} slots from {address:#x}, a page that is no small page; nothing is given back"
                    ));
                    return FreedSlots::default();
                }
            }
        }
        let mut s = self.small[&page];
        let mask = (((1u32 << n) - 1) as u16) << slot;
        if s.used & mask != mask {
            breach(format_args!(
                "{what}: {n} slots from {address:#x}, of which some were not handed out (page {:#06x}); nothing is \
                 given back",
                s.used
            ));
            return FreedSlots::default();
        }
        s.used &= !mask;
        // The buffers whose memory lies in the slots have their pieces
        // released, and the ray-tracing structures named in them end.
        crate::pieces::released(address, (n as usize) << 12);
        crate::rt::released(address, (n as usize) << 12);
        if s.used != 0 {
            self.set_small(page, s);
            return FreedSlots::single(s.gpu, longest_free(s.used).1);
        }
        self.index(page, self.small[&page], false);
        self.small.remove(&page);
        self.give(page, 0, 1);
        t.set_used(t.used().wrapping_sub(PAGE as u64));
        self.counted = self.counted.saturating_sub(PAGE as u64);
        add(SMALL_EMPTIED, 1);
        // The title's pager unmaps it for both processors.
        let at = self.address(page);
        crate::texevents::unmapped(at, PAGE);
        FreedSlots::single(s.gpu, MAX_REUSABLE_SLOTS as u32)
    }
}

/// A chunk of a resource map, 24 bytes from +16: `{source, destination,
/// size}`; the virtual chunks first.
///
/// # Safety
/// `map` is a live resource map with at least `i + 1` chunks.
unsafe fn chunk(map: *mut u8, i: usize) -> *mut u64 {
    // SAFETY: by the contract.
    unsafe { map.add(16 + 24 * i).cast::<u64>() }
}

/// Maximum contiguous slot run that can fit inside an already-charged small
/// page. A 16-slot request (`61441` bytes) always needs a fresh 64 KiB page
/// and therefore waits on [`BUDGET_FREE`] rather than slot releases.
const MAX_REUSABLE_SLOTS: usize = 15;
const REFUSAL_KINDS: usize = 1 + 2 * MAX_REUSABLE_SLOTS;

/// Largest contiguous free slot run left in a small page touched by
/// [`free_map`], split by CPU (`gpu = false`) and GPU (`gpu = true`) class.
#[derive(Clone, Copy, Default)]
struct FreedSlots {
    cpu_run: u32,
    gpu_run: u32,
}

impl FreedSlots {
    fn single(gpu: bool, run: u32) -> Self {
        if gpu {
            Self { cpu_run: 0, gpu_run: run }
        } else {
            Self { cpu_run: run, gpu_run: 0 }
        }
    }

    fn merge(&mut self, other: Self) {
        self.cpu_run = self.cpu_run.max(other.cpu_run);
        self.gpu_run = self.gpu_run.max(other.gpu_run);
    }
}

/// Generation and condvar family woken by [`free_map`] after releasing the
/// title's pager lock. Keeping separate signals for budget headroom and
/// per-class/per-run small-page slot availability stops unrelated slot churn
/// from waking or resetting budget-refused or other-class retries.
struct FreeSignal<const N: usize> {
    generations: [AtomicU64; N],
    waiters: [AtomicUsize; N],
    wait: (Mutex<u64>, Condvar),
}

impl<const N: usize> FreeSignal<N> {
    const fn new() -> Self {
        Self {
            generations: [const { AtomicU64::new(0) }; N],
            waiters: [const { AtomicUsize::new(0) }; N],
            wait: (Mutex::new(0), Condvar::new()),
        }
    }

    fn epoch(&self, idx: usize) -> u64 {
        self.generations[idx].load(Ordering::Acquire)
    }

    fn notify_up_to(&self, count: usize) {
        let limit = count.min(N);
        if limit == 0 {
            return;
        }
        let mut last = 0u64;
        for g in &self.generations[..limit] {
            last = g.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        }
        if self.waiters[..limit].iter().any(|w| w.load(Ordering::SeqCst) != 0) {
            let mut guard = self.wait.0.lock().unwrap_or_else(|e| e.into_inner());
            *guard = last;
            self.wait.1.notify_all();
        }
    }

    /// Waits up to `backoff` for the generation at `idx` to move past `epoch`,
    /// calling `on_enter_wait` on the way into the wait, and reports which
    /// happened via [`WaitEnd`]. A generation that has already moved at entry
    /// is [`WaitEnd::Freed`] without waiting at all.
    fn wait_timeout_with_hook(
        &self,
        idx: usize,
        epoch: u64,
        backoff: Duration,
        on_enter_wait: impl FnOnce(),
    ) -> WaitEnd {
        let guard = self.wait.0.lock().unwrap_or_else(|e| e.into_inner());
        let waiter = WaiterGuard::enter(&self.waiters[idx]);
        if self.generations[idx].load(Ordering::SeqCst) == epoch {
            on_enter_wait();
            let (guard, timed_out) = self
                .wait
                .1
                .wait_timeout_while(guard, backoff, |_| self.generations[idx].load(Ordering::Acquire) == epoch)
                .unwrap_or_else(|e| e.into_inner());
            drop(waiter);
            drop(guard);
            if timed_out.timed_out() {
                WaitEnd::Timeout
            } else {
                // Untimed-out means the loop saw the predicate false, i.e.
                // the generation moved. (See [`WaitEnd`] for why this alone
                // does not prove a *prompt* wake.)
                debug_assert_ne!(self.generations[idx].load(Ordering::Acquire), epoch);
                WaitEnd::Freed
            }
        } else {
            drop(waiter);
            drop(guard);
            WaitEnd::Freed
        }
    }
}

/// Bumped only when [`free_map`] lowers `g_mem_stream_pool_used` (charged
/// pool bytes returned); used by budget-refused allocations, whole-block
/// refusals, and 16-slot requests that always require a new 64 KiB page.
static BUDGET_FREE: FreeSignal<1> = FreeSignal::new();
/// Bumped per contiguous slot run `1..=15` when a CPU small page releases
/// slots (up to its resulting longest free run) or when budget headroom is
/// freed (all runs `1..=15`, since a new small page can now be allocated).
static CPU_SLOT_FREE: FreeSignal<MAX_REUSABLE_SLOTS> = FreeSignal::new();
/// Same as [`CPU_SLOT_FREE`] for GPU small pages.
static GPU_SLOT_FREE: FreeSignal<MAX_REUSABLE_SLOTS> = FreeSignal::new();

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RefusalKind {
    Budget,
    CpuSlots(u32),
    GpuSlots(u32),
}

impl RefusalKind {
    fn for_failed_chunk(size: u64, gpu: bool) -> Self {
        if size >= BIG {
            return Self::Budget;
        }
        let slots = slots_for(size);
        if slots > MAX_REUSABLE_SLOTS as u32 {
            return Self::Budget;
        }
        if gpu { Self::GpuSlots(slots) } else { Self::CpuSlots(slots) }
    }

    fn slot_index(n: u32) -> usize {
        (n as usize).saturating_sub(1).min(MAX_REUSABLE_SLOTS - 1)
    }

    fn spin_index(self) -> usize {
        match self {
            Self::Budget => 0,
            Self::CpuSlots(n) => 1 + Self::slot_index(n),
            Self::GpuSlots(n) => 1 + MAX_REUSABLE_SLOTS + Self::slot_index(n),
        }
    }

    fn epoch(self) -> u64 {
        match self {
            Self::Budget => BUDGET_FREE.epoch(0),
            Self::CpuSlots(n) => CPU_SLOT_FREE.epoch(Self::slot_index(n)),
            Self::GpuSlots(n) => GPU_SLOT_FREE.epoch(Self::slot_index(n)),
        }
    }

    fn wait_timeout_with_hook(self, epoch: u64, backoff: Duration, on_enter_wait: impl FnOnce()) -> WaitEnd {
        match self {
            Self::Budget => BUDGET_FREE.wait_timeout_with_hook(0, epoch, backoff, on_enter_wait),
            Self::CpuSlots(n) => {
                CPU_SLOT_FREE.wait_timeout_with_hook(Self::slot_index(n), epoch, backoff, on_enter_wait)
            }
            Self::GpuSlots(n) => {
                GPU_SLOT_FREE.wait_timeout_with_hook(Self::slot_index(n), epoch, backoff, on_enter_wait)
            }
        }
    }
}

/// Consecutive refusals on one thread without a matching [`free_map`] signal
/// before parking; short bursts (e.g. probing candidate LOD/mip sizes) return
/// immediately with zero wait.
const REFUSAL_SPIN_THRESHOLD: u32 = 16;
/// Upper bound on a single refusal park if no matching [`free_map`] arrives sooner.
const REFUSAL_BACKOFF: Duration = Duration::from_millis(1);

fn notify_freed(freed_budget: bool, freed_slots: FreedSlots) {
    if freed_budget {
        BUDGET_FREE.notify_up_to(1);
        CPU_SLOT_FREE.notify_up_to(MAX_REUSABLE_SLOTS);
        GPU_SLOT_FREE.notify_up_to(MAX_REUSABLE_SLOTS);
    } else {
        CPU_SLOT_FREE.notify_up_to(freed_slots.cpu_run as usize);
        GPU_SLOT_FREE.notify_up_to(freed_slots.gpu_run as usize);
    }
}

#[derive(Clone, Copy, Default)]
struct RefusalSpin {
    epoch: u64,
    streak: u32,
}

thread_local! {
    static REFUSAL_SPIN: std::cell::RefCell<[RefusalSpin; REFUSAL_KINDS]> = const {
        std::cell::RefCell::new([RefusalSpin { epoch: 0, streak: 0 }; REFUSAL_KINDS])
    };
    static REFUSAL_SPIN_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn reset_refusal_spin() {
    if REFUSAL_SPIN_ACTIVE.replace(false) {
        REFUSAL_SPIN.with(|cell| {
            for spin in cell.borrow_mut().iter_mut() {
                spin.streak = 0;
            }
        });
    }
}

/// Moves this thread's streak for `kind` onto the current generation without
/// restoring the burst budget, but only across the caller's own advance.
/// `gen_before` is the generation before this thread's rollback wake: when it
/// still equals the streak's epoch, the only bump is the wake the thread's own
/// undo just raised, and letting that bump reset the streak would leave a tight
/// refusal loop spinning without ever parking. When a free advanced the
/// generation before the wake (`gen_before` past the streak's epoch), that free
/// is progress the streak owes a reset for, so the spin is left untouched and
/// the backoff that follows restores the burst budget. A free concurrent with
/// the wake is absorbed and the streak survives one more burst — the
/// conservative direction for a throttle.
fn rebase_refusal_spin(kind: RefusalKind, gen_before: u64) {
    let epoch = kind.epoch();
    REFUSAL_SPIN.with(|cell| {
        let mut spins = cell.borrow_mut();
        let spin = &mut spins[kind.spin_index()];
        if spin.epoch == gen_before {
            spin.epoch = epoch;
        }
    });
}

struct WaiterGuard<'a>(&'a AtomicUsize);

impl<'a> WaiterGuard<'a> {
    fn enter(waiters: &'a AtomicUsize) -> Self {
        waiters.fetch_add(1, Ordering::SeqCst);
        Self(waiters)
    }
}

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// Throttles tight title streaming spin-loops that hammer [`alloc_map`] after
/// the pool budget or arena room is exhausted (`g_xmem_pager_lock` contention
/// and core burn). Must be called AFTER dropping [`Locked`] and [`state()`].
/// Wakes immediately when [`free_map`] advances the matching signal.
fn backoff_refusal_with_hook(kind: RefusalKind, backoff: Duration, on_enter_wait: impl FnOnce()) -> WaitEnd {
    if backoff.is_zero() {
        // No wait was taken, so nothing could have been freed for it.
        return WaitEnd::Timeout;
    }
    let epoch = kind.epoch();
    let idx = kind.spin_index();
    let should_wait = REFUSAL_SPIN.with(|cell| {
        let mut spins = cell.borrow_mut();
        let spin = &mut spins[idx];
        if spin.streak == 0 || spin.epoch != epoch {
            spin.epoch = epoch;
            spin.streak = 1;
            false
        } else {
            spin.streak = spin.streak.saturating_add(1);
            spin.streak > REFUSAL_SPIN_THRESHOLD
        }
    });
    REFUSAL_SPIN_ACTIVE.set(true);
    if !should_wait {
        // Still in the fast burst: nothing was waited for, so nothing was
        // freed for it.
        return WaitEnd::Timeout;
    }
    kind.wait_timeout_with_hook(epoch, backoff, on_enter_wait)
}

/// [`backoff_refusal_with_hook`] without the hook, reporting how the wait ended.
fn backoff_refusal_with(kind: RefusalKind, backoff: Duration) -> WaitEnd {
    backoff_refusal_with_hook(kind, backoff, || {})
}

/// LNX-xsp: LARP_PAGER_THROTTLE=0 turns the refusal backoff off (the old spin).
fn throttle_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_PAGER_THROTTLE").map_or(true, |v| v.trim() != "0"))
}

fn backoff_refusal(kind: RefusalKind) {
    if throttle_on() {
        backoff_refusal_with(kind, REFUSAL_BACKOFF);
    }
}

/// In place of `xmem_pager_alloc_resource_map(cmds, map)`: every chunk of
/// the map gets its memory (the destination of each written in the map,
/// the map's base the first chunk's), or none does. True if they did.
///
/// # Safety
/// `map` is the title's resource map (`virtual_count` at +0,
/// `physical_count` at +1, the base at +8, the chunks from +16), alive and
/// the caller's for the call.
pub unsafe fn alloc_map(map: *mut u8) -> bool {
    let t = Locked::take();
    // SAFETY: the map's header and chunks, by the contract.
    let (virtuals, physicals) = unsafe { (usize::from(map.read()), usize::from(map.add(1).read())) };
    let count = virtuals + physicals;
    // SAFETY: as above.
    let size = |i: usize| unsafe { chunk(map, i).add(2).read_unaligned() };
    // The title's estimate before any hand-out: blocks by their 64 KiB, the
    // slots of the small chunks (4 KiB each, summed in 32 bits) by the 64
    // KiB pages they would fill together.
    let (mut slots, mut blocks) = (0u32, 0u64);
    for i in 0..count {
        let s = size(i);
        if s.wrapping_add(4095) < 0x10000 {
            slots = slots.wrapping_add((s.wrapping_add(4095) & 0xF000) as u32);
        } else {
            blocks = blocks.wrapping_add(round64k(s));
        }
    }
    let total = blocks.wrapping_add(u64::from(slots.wrapping_add(0xFFFF) & 0xFFFF_0000));
    t.repay();
    if t.used().wrapping_add(total) > t.budget() && !t.lend(total) {
        t.starve();
        add(REFUSED_BUDGET, 1);
        drop(t);
        backoff_refusal(RefusalKind::Budget);
        return false;
    }
    let mut g = state();
    let Some(st) = g.as_mut() else {
        breach(format_args!("a resource map's hand-out before the arena was opened; it is refused"));
        return false;
    };
    let mut done = 0;
    for i in 0..count {
        let s = size(i);
        let gpu = i >= virtuals;
        let at = if s < BIG {
            st.slots(&t, slots_for(s), gpu)
        } else {
            st.block(round64k(s), if gpu { Kind::Gpu } else { Kind::Cpu })
        };
        let Some(at) = at else { break };
        // SAFETY: as above.
        unsafe { chunk(map, i).add(1).write_unaligned(at as u64) };
        done += 1;
    }
    if done < count {
        let refusal_kind = RefusalKind::for_failed_chunk(size(done), done >= virtuals);
        // What was handed out goes back, the last first; the title's count
        // keeps only what its small pages did.
        let used_before = t.used();
        let mut freed_slots = FreedSlots::default();
        for i in (0..done).rev() {
            let s = size(i);
            // SAFETY: as above.
            let at = unsafe { chunk(map, i).add(1).read_unaligned() } as usize;
            if s < BIG {
                freed_slots.merge(st.unslot(&t, at, slots_for(s), "a refused map's hand-out back"));
            } else {
                // A block handed out in this call was never charged to the
                // title's count (that happens only on success, below), so
                // giving it back changes no used-based signal: the delta
                // below, not this, decides the budget wake.
                let kind = if i >= virtuals { Kind::Gpu } else { Kind::Cpu };
                let _ = st.unblock(at, round64k(s), kind, "a refused map's hand-out back");
            }
        }
        let freed_budget = t.used() < used_before;
        add(REFUSED_MAPS, 1);
        drop(g);
        drop(t);
        // Rolling back can return charged bytes (a temporary small page
        // emptied on the way back) and slot runs a parked waiter can now
        // use. Wake exactly as `free_map` does for what actually came
        // back, or those waiters sleep out their backoff despite room
        // now existing.
        // The generation before this thread's own wake, so the rebase below
        // can tell the wake's bump from a free that advanced it earlier.
        let gen_before_wake = refusal_kind.epoch();
        notify_freed(freed_budget, freed_slots);
        // The wake above is this thread's own undo, not external progress:
        // rebase so the rollback does not restore its own burst budget, but
        // only across the wake's own advance. A free that advanced the
        // generation before the wake is progress the streak owes a reset for;
        // leaving the spin untouched lets the backoff below restore it.
        rebase_refusal_spin(refusal_kind, gen_before_wake);
        backoff_refusal(refusal_kind);
        return false;
    }
    for i in 0..count {
        let s = size(i);
        let gpu = i >= virtuals;
        if s >= BIG {
            t.set_used(t.used().wrapping_add(round64k(s)));
            add(if gpu { BLOCKS_GPU } else { BLOCKS_CPU }, 1);
        } else {
            add(if gpu { SLOTS_GPU } else { SLOTS_CPU }, 1);
        }
    }
    t.peak();
    // SAFETY: as above; the title's map takes its first chunk's address as
    // its base (whatever +24 holds when the map is empty).
    unsafe { map.add(8).cast::<u64>().write_unaligned(map.add(24).cast::<u64>().read_unaligned()) };
    drop(g);
    drop(t);
    reset_refusal_spin();
    true
}

/// The slots of a small chunk of `size` bytes; a chunk of no bytes takes
/// one, so that its address is its own.
fn slots_for(size: u64) -> u32 {
    (size.wrapping_add(4095) >> 12).clamp(1, 16) as u32
}

/// In place of `xmem_pager_free_resource_map(cmds, map)`: the map's chunks
/// go back, but with a page count at +2 (`small_pages`) the last virtual
/// chunk keeps its first `small_pages` slots (as a small page), and the
/// title's loop then walks one chunk fewer from the first.
///
/// # Safety
/// As [`alloc_map`].
pub unsafe fn free_map(map: *mut u8) {
    let t = Locked::take();
    // SAFETY: the map's header, by the contract.
    let (mut virtuals, physicals, kept) =
        unsafe { (usize::from(map.read()), usize::from(map.add(1).read()), map.add(2).cast::<u16>().read_unaligned()) };
    // SAFETY: the map's chunks.
    let field = |i: usize, f: usize| unsafe { chunk(map, i).add(f).read_unaligned() };
    let mut g = state();
    let Some(st) = g.as_mut() else {
        breach(format_args!("a resource map's release before the arena was opened; nothing is given back"));
        return;
    };
    let used_before = t.used();
    let mut freed_slots = FreedSlots::default();
    // The first physical chunk, as the header says.
    let first_physical = virtuals;
    if kept != 0 && virtuals != 0 {
        let i = virtuals - 1;
        let (at, size) = (field(i, 1) as usize, field(i, 2));
        freed_slots.merge(trim(st, &t, at, size, kept));
        virtuals -= 1;
    } else if kept != 0 {
        breach(format_args!("a map with a page count and no virtual chunk; the count is not read"));
    }
    if kept != 0 && physicals != 0 {
        breach(format_args!(
            "a map with a page count and {physicals} physical chunks: the title's release walks its chunks from the \
             first to one before the last, as here"
        ));
    }
    for i in 0..virtuals + physicals {
        let (at, size) = (field(i, 1) as usize, field(i, 2));
        let gpu = i >= first_physical;
        if size < BIG {
            freed_slots.merge(st.unslot(&t, at, slots_for(size), "a map's small chunk"));
            add(if gpu { FREED_SLOTS_GPU } else { FREED_SLOTS_CPU }, 1);
            continue;
        }
        let bytes = round64k(size);
        if st.unblock(at, bytes, if gpu { Kind::Gpu } else { Kind::Cpu }, "a map's chunk").is_none() {
            continue;
        }
        t.set_used(t.used().wrapping_sub(bytes));
        add(if gpu { FREED_GPU } else { FREED_CPU }, 1);
        if gpu {
            crate::texevents::unmapped(at, bytes as usize);
        }
    }
    t.repay();
    let freed_budget = t.used() < used_before;
    drop(g);
    drop(t);
    notify_freed(freed_budget, freed_slots);
}

/// The budget a hand-out of `asked` raises the pool's to in the pause: it
/// and [`LOAN_STEP`] more, at most `ceiling`, never under `budget`; `None`
/// past `ceiling`. Multiples of 64 KiB.
fn loan(used: u64, asked: u64, budget: u64, ceiling: u64) -> Option<u64> {
    let need = used.checked_add(asked)?;
    (need <= ceiling).then(|| (need.saturating_add(LOAN_STEP).min(ceiling).max(budget)) & !0xFFFF)
}

/// The most one pause lends up to: the title's `own`, no further past
/// `budget` than the card's `room` or [`EMERGENCY_PAUSE_LOAN`].
fn loan_ceiling(budget: u64, own: u64, room: u64) -> u64 {
    own.min(budget.saturating_add(room.max(EMERGENCY_PAUSE_LOAN))).max(budget) & !0xFFFF
}

/// The most a budget lowered by the launch or by following the card may be
/// lent up to (the title's own); 0: the budget is the title's own.
fn loan_limit(lowered: u64, own: u64, follow: u64, base: u64) -> u64 {
    if lowered != 0 {
        own
    } else if follow != 0 && follow < base {
        base
    } else {
        0
    }
}

/// What a loan is repaid down to; 0: nothing was lowered.
fn repay_to(lowered: u64, follow: u64) -> u64 {
    if follow != 0 { follow } else { lowered }
}

/// The budget after the pause: down to the use or the `lowered` one, never up.
fn repaid(budget: u64, lowered: u64, used: u64) -> u64 {
    budget.min(lowered.max(used.saturating_add(0xFFFF) & !0xFFFF))
}

/// The trim of the chunk at `at`, `size` bytes, to its first `kept` slots
/// (the title's release of a map with a page count): the 64 KiB pages past
/// the kept slots' go back (and leave the title's count), and the kept
/// slots' last page becomes a small page whose slots past them go back.
/// Returns any resulting free slot run on the touched small-page class.
fn trim(st: &mut State, t: &Locked, at: usize, size: u64, kept: u16) -> FreedSlots {
    add(TRIMS, 1);
    let keep = (u64::from(kept) << 12).wrapping_add(0xFFFF) & 0x1FFF_0000;
    let gone = (size.wrapping_add(4095) & !0xFFFF).wrapping_sub(keep);
    if size >= BIG {
        let Some(page) = st.page_of(at).filter(|&p| st.address(p) == at) else {
            breach(format_args!("a trim of {at:#x}+{size:#x}, which is no block; nothing is given back"));
            return FreedSlots::default();
        };
        let Some(b) = st.blocks.get(&page).copied() else {
            breach(format_args!("a trim of {at:#x}+{size:#x}, which is no block; nothing is given back"));
            return FreedSlots::default();
        };
        if b.order != 0 || gone != 0 {
            // The title's trim writer trims chunks of at most 64 KiB, which
            // are one page.
            breach(format_args!(
                "a trim of {at:#x}+{size:#x} to {kept} slots, a block of {} pages: not a shape the title makes; the \
                 chunk is kept whole",
                1u32 << b.order
            ));
            return FreedSlots::default();
        }
        if kept & 0xF != 0 {
            return st.unslot(t, at + (usize::from(kept) << 12), 16 - u32::from(kept & 0xF), "a trim");
        }
        return FreedSlots::default();
    }
    // A chunk of slots: the slots past the kept ones go back. Under 61441
    // bytes the title's own arithmetic would also give back a range of
    // pages that is not there (its 64 KiB rounding of the size is 0 and of
    // the kept slots is not).
    if gone != 0 {
        breach(format_args!(
            "a trim of the small chunk {at:#x}+{size:#x} to {kept} slots, which the title's release would mishandle; \
             its slots past those go back"
        ));
    }
    let n = slots_for(size);
    if u32::from(kept) < n {
        return st.unslot(t, at + (usize::from(kept) << 12), n - u32::from(kept), "a trim of a small chunk");
    }
    FreedSlots::default()
}

/// Something the allocator was asked that does not match what it holds:
/// said loudly (the first [`SAID`] of them), counted for the report.
fn breach(what: std::fmt::Arguments) {
    const SAID: u64 = 64;
    let n = BREACHES.fetch_add(1, Relaxed);
    if n < SAID {
        tracing::error!("streamed memory: {what} (an invariant of the allocator broken; {} so far)", n + 1);
    } else if n == SAID {
        tracing::error!("streamed memory: further broken invariants are counted in the report only");
    }
}

// Per-frame counts.
const BLOCKS_CPU: usize = 0;
const BLOCKS_GPU: usize = 1;
const SLOTS_CPU: usize = 2;
const SLOTS_GPU: usize = 3;
const FREED_CPU: usize = 5;
const FREED_GPU: usize = 6;
const FREED_SLOTS_CPU: usize = 7;
const FREED_SLOTS_GPU: usize = 8;
const SMALL_PAGES: usize = 10;
const SMALL_EMPTIED: usize = 11;
const MADE_SMALL: usize = 12;
const TRIMS: usize = 13;
const REFUSED_BUDGET: usize = 14;
const REFUSED_MAPS: usize = 15;
const REFUSED_ROOM: usize = 16;
const RESTED: usize = 21;
const COMMITS: usize = 22;
const DECOMMITS: usize = 23;
/// Nanoseconds in the system's commits and decommits.
const SYSTEM_NS: usize = 24;
/// Asks whether a storage read writes a block ([`State::written`]), and
/// the nanoseconds in them.
const IN_FLIGHT_ASKS: usize = 25;
const IN_FLIGHT_NS: usize = 26;
const COUNTS: usize = 27;

static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static BREACHES: AtomicU64 = AtomicU64::new(0);
/// Bytes of the arena committed now.
static COMMITTED: AtomicU64 = AtomicU64::new(0);

/// For `crate::ramacct` (`LARP_RAM_ACCOUNT`): the arena's start and length,
/// its bytes committed now, and the title's used and budget counters (read
/// without its lock, as figures). `None` before [`open`]. Atomics and two
/// reads of the title's image only: no lock.
pub(crate) fn ram_figures() -> Option<[u64; 5]> {
    let len = ARENA[1].load(Relaxed);
    if len == 0 {
        return None;
    }
    let t = TITLE.get()?;
    // SAFETY: the title's counters, eight bytes each in its image.
    let (used, budget) =
        unsafe { ((t.used as *const u64).read_volatile(), (t.budget as *const u64).read_volatile()) };
    Some([ARENA[0].load(Relaxed) as u64, len as u64, COMMITTED.load(Relaxed), used, budget])
}

fn add(i: usize, n: u64) {
    FRAME[i].fetch_add(n, Relaxed);
}

/// The allocator's frame line, in every build, beside the line of changes
/// of title memory's mapping (`crate::host`).
pub(crate) fn line(frames: f64) {
    if ARENA[1].load(Relaxed) == 0 {
        return;
    }
    // The registry walk and the allocator's lock below are only for this
    // debug line (ported from the newer source tree): not taken when the
    // line would not be written.
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    let c: [f64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed) as f64 / frames);
    let (counted, resting) = state().as_ref().map_or((0, 0), |s| (s.counted, s.resting.len()));
    let t = title();
    // SAFETY: the title's counters, eight bytes each in its image; read
    // without its lock, for the log.
    let (used, budget) =
        unsafe { ((t.used as *const u64).read_volatile(), (t.budget as *const u64).read_volatile()) };
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let (textures, texture_bytes, texture_pages) =
        crate::texevents::placed_in(ARENA[0].load(Relaxed) as u64, ARENA[1].load(Relaxed) as u64);
    tracing::debug!(
        "streamed memory per frame (the layer's allocator): handed out {:.1} CPU blocks, {:.1} GPU blocks, {:.1} CPU \
         slot runs, {:.1} GPU slot runs ({:.1} new small pages); given back {:.1} CPU blocks, {:.1} GPU blocks, \
         {:.1} CPU slot runs, {:.1} GPU slot runs ({:.1} small pages emptied, {:.2} trims, {:.2} blocks made small \
         pages); refused {:.2} for the budget, {:.2} maps undone, {:.2} for room in the arena; blocks given back \
         under a read {:.2} (resting now {}); now in use {:.1} MB by its count, {:.1} MB by the title's \
         (g_mem_stream_pool_used, budget {:.1} MB), arena committed {:.1} MB ({:.1} commits and {:.1} decommits a \
         frame, {:.3} ms in them); {:.1} asks whether a storage read writes a block, {:.3} ms in them; \
         textures placed in it now {} of \
         {:.1} MB, {:.1} MB of that on pages that hold nothing else; loaded textures' pages given up to the system \
         since the start {:.1} MB; broken invariants since the start {}",
        c[BLOCKS_CPU],
        c[BLOCKS_GPU],
        c[SLOTS_CPU],
        c[SLOTS_GPU],
        c[SMALL_PAGES],
        c[FREED_CPU],
        c[FREED_GPU],
        c[FREED_SLOTS_CPU],
        c[FREED_SLOTS_GPU],
        c[SMALL_EMPTIED],
        c[TRIMS],
        c[MADE_SMALL],
        c[REFUSED_BUDGET],
        c[REFUSED_MAPS],
        c[REFUSED_ROOM],
        c[RESTED],
        resting,
        mb(counted),
        mb(used),
        mb(budget),
        mb(COMMITTED.load(Relaxed)),
        c[COMMITS],
        c[DECOMMITS],
        c[SYSTEM_NS] / 1e6,
        c[IN_FLIGHT_ASKS],
        c[IN_FLIGHT_NS] / 1e6,
        textures,
        mb(texture_bytes),
        mb(texture_pages),
        mb(crate::mips::given_up_bytes()),
        BREACHES.load(Relaxed),
    );
}

#[cfg(test)]
mod follow_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn budgets_step_down_at_the_budget_and_back_with_room() {
        let (none, over, room) = (Duration::ZERO, FOLLOW_OVER, BACK_BEFORE.held);
        let follow_step = |s, over, room| follow_step(s, over, room, BACK_BEFORE.held);
        assert_eq!(follow_step(16, none, none), 16);
        assert_eq!(follow_step(16, over - Duration::from_millis(1), none), 16);
        assert_eq!(follow_step(16, over, none), 15);
        assert_eq!(follow_step(FOLLOW_LEAST, over, none), FOLLOW_LEAST);
        assert_eq!(follow_step(12, none, room), 13);
        assert_eq!(follow_step(16, none, room), 16);
        // At the budget wins over room (both cannot hold, but the order is fixed).
        assert_eq!(follow_step(12, over, room), 11);
    }

    #[test]
    fn lowered_budgets_come_back_with_two_steps_free() {
        const MB: u64 = 1 << 20;
        assert_eq!(back(3977 * MB, 6884 * MB, false), BACK_BEFORE);
        assert_eq!(back(3977 * MB, 16 << 30, false), BACK_BEFORE);
        // The 8 GB card of the logs; a 12 GB card; a larger pool; bounds.
        assert_eq!(back(3977 * MB, 6884 * MB, true), Back { spare: 512 * MB, held: BACK_BEFORE.held });
        assert_eq!(back(3977 * MB, BACK_LARGE, true).held, BACK_LARGE_HELD);
        assert_eq!(back(3977 * MB, BACK_LARGE - 1, true).held, BACK_BEFORE.held);
        assert_eq!(back(8192 * MB, 16 << 30, true).spare, 1024 * MB);
        assert_eq!(back(u64::MAX, 32 << 30, true).spare, BACK_BEFORE.spare);
        assert_eq!(follow_step(8, Duration::ZERO, BACK_LARGE_HELD, BACK_LARGE_HELD), 9);
        assert_eq!(follow_step(8, FOLLOW_OVER, BACK_LARGE_HELD, BACK_LARGE_HELD), 8);
    }

    /// The use after a step back, with all it may take, stays under the
    /// target, and so under the line where [`follow`] steps down.
    #[test]
    fn a_step_back_never_brings_a_step_down() {
        const MB: u64 = 1 << 20;
        for budget in (4096..=32768).step_by(256).map(|mb| mb * MB) {
            for pool in (1024..=16384).step_by(512).map(|mb| mb * MB) {
                for target in [budget - (budget / 16).max(256 * MB), budget / 100 * 98] {
                    let under = target.min(follow_line(budget));
                    let used = under - back(pool, budget, true).spare;
                    assert!(used + pool / 16 < under, "{budget} {pool}");
                }
            }
        }
    }

    #[test]
    fn budgets_are_64k_multiples_within_the_base() {
        let base = (4096 << 20) + 0x1_0000;
        assert_eq!(follow_budget(base, 16), base);
        for s in FOLLOW_LEAST..=16 {
            let b = follow_budget(base, s);
            assert_eq!(b & 0xFFFF, 0);
            assert!(b <= base && b >= base / 2 - 0x1_0000);
        }
        // The pool's budget stays over the use, and never over the base.
        assert_eq!(follow_pool(base, 8, 0), follow_budget(base, 8));
        let used = 3000 << 20;
        let p = follow_pool(base, 8, used);
        assert!(p >= used + FOLLOW_POOL_ROOM && p & 0xFFFF == 0 && p <= base);
        assert_eq!(follow_pool(base, 8, base), base);
    }
}

#[cfg(test)]
mod loan_tests {
    use super::*;
    const MB: u64 = 1 << 20;

    #[test]
    fn a_budget_that_followed_the_card_down_lends_too() {
        let (own, lowered, followed) = (3977 * MB, 3600 * MB, 2400 * MB);
        // The title's own budget: nothing is lent.
        assert_eq!(loan_limit(0, 0, 0, own), 0);
        // Followed all the way back up: the title's own again.
        assert_eq!(loan_limit(0, 0, own, own), 0);
        // Lowered by the launch, by following the card, or both.
        assert_eq!(loan_limit(lowered, own, 0, lowered), own);
        assert_eq!(loan_limit(0, 0, followed, own), own);
        assert_eq!(loan_limit(lowered, own, followed, lowered), own);
    }

    #[test]
    fn a_loan_is_repaid_down_to_what_the_budget_was_lowered_to() {
        assert_eq!(repay_to(0, 0), 0);
        assert_eq!(repay_to(3600 * MB, 0), 3600 * MB);
        assert_eq!(repay_to(3600 * MB, 2400 * MB), 2400 * MB);
        assert_eq!(repay_to(0, 2400 * MB), 2400 * MB);
    }

    #[test]
    fn a_loan_is_the_need_and_a_step_within_the_ceiling() {
        assert_eq!(loan(1000 * MB, MB, 1000 * MB, 2000 * MB), Some(1065 * MB));
        assert_eq!(loan(1990 * MB, MB, 1000 * MB, 2000 * MB), Some(2000 * MB));
        assert_eq!(loan(1999 * MB, 2 * MB, 1000 * MB, 2000 * MB), None);
        assert_eq!(loan(u64::MAX, 1, 1000 * MB, 2000 * MB), None);
        // Never under the budget, always 64 KiB aligned.
        assert_eq!(loan(10 * MB, 1, 1000 * MB, 2000 * MB), Some(1000 * MB));
        assert_eq!(loan(1000 * MB + 1, 1, 0, u64::MAX).unwrap() & 0xFFFF, 0);
    }

    #[test]
    fn the_ceiling_is_the_titles_own_less_what_the_card_lacks() {
        assert_eq!(loan_ceiling(1000 * MB, 4000 * MB, 0), 1000 * MB + EMERGENCY_PAUSE_LOAN);
        assert_eq!(loan_ceiling(1000 * MB, 4000 * MB, 1000 * MB), 2000 * MB);
        assert_eq!(loan_ceiling(1000 * MB, 4000 * MB, u64::MAX), 4000 * MB);
        assert_eq!(loan_ceiling(3000 * MB, 2000 * MB, 0), 3000 * MB);
    }

    #[test]
    fn a_repaid_budget_falls_with_the_use_and_never_rises() {
        assert_eq!(repaid(1500 * MB, 1000 * MB, 500 * MB), 1000 * MB);
        assert_eq!(repaid(1500 * MB, 1000 * MB, 1200 * MB + 1), 1200 * MB + 0x10000);
        assert_eq!(repaid(900 * MB, 1000 * MB, 1200 * MB), 900 * MB);
    }
}
