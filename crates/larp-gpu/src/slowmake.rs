//! `LNX_SLOW_MAKE` (on unless `0`; report only): the heaps and resources
//! whose making took 20 ms or more.
//!
//! Making a heap on a card at its budget can take as long as the system
//! needs to move something else out, and the thread that asked waits. The
//! stutter recorder (`crate::stutters`) says that a frame waited for memory;
//! this says for what: what was made, how large, in which thread, at which
//! frame of the title, and which line of the layer asked. One line a slow
//! make as it ends, at most [`LINES`] in [`WINDOW_S`] seconds (the rest are
//! counted), and the totals at exit.
//!
//! `LARP_HOST_STALL=report` (`crate::hoststall`) says more about buffers
//! (processor time, page faults, releases) and costs more; it knows nothing
//! of textures. This covers both and stays on.
//!
//! It places no hook in the title and changes no call: two clock reads and
//! two additions around each make (`what_it_costs`). Not covered: what the
//! driver, DLSS, FSR and the title's DLLs make by themselves, and the layer's
//! own measuring tools.

use std::panic::Location;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// From this on a make is slow.
const SLOW_NS: u64 = 20_000_000;
/// Lines in each stretch of [`WINDOW_S`] seconds at most.
const LINES: u64 = 20;
const WINDOW_S: u64 = 5;

/// What is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum What {
    /// `crate::texheap`: a streamed or placed texture, with the heap it may need.
    HeapTexture,
    /// `crate::resource`: the host copy of a texture object of the title's.
    TitleTexture,
    /// The same, placed in the alias pool's heap.
    PoolTexture,
    /// `crate::placedrt`: a render target and the heap of its own.
    Target,
    /// `crate::resource`: the colour twin of a depth texture.
    DepthTwin,
    /// `crate::poolheap`: a heap of the alias pool.
    PoolHeap,
    /// `crate::heaps`: a heap of placed buffers.
    BufferHeap,
    PlacedBuffer,
    /// `crate::copyslab`: a standing heap and the pieces in it.
    SlabHeap,
    /// `Host::uav_buffer_in_heap`: a heap for one buffer.
    OwnHeap,
    CardBuffer,
    MappedCardBuffer,
    PcBuffer,
    /// Mapping a new buffer in the PC's memory.
    PcBufferMap,
    UploadBuffer,
    ReadBackBuffer,
    RayTracing,
    Reserved,
    /// Textures and buffers of frame generation, frame warp, neural rendering.
    FrameGen,
    /// Sharpening and the post effects.
    Effects,
}

const WHATS: usize = What::Effects as usize + 1;
const NAMES: [&str; WHATS] = [
    "streamed or placed texture",
    "title texture",
    "title texture in the alias pool",
    "render target with its own heap",
    "colour twin of a depth texture",
    "alias pool heap",
    "heap for buffers",
    "buffer placed in a heap",
    "standing heap for copies",
    "heap of one buffer",
    "card buffer",
    "card buffer the CPU maps",
    "PC-memory buffer",
    "map of a PC-memory buffer",
    "upload buffer",
    "read-back buffer",
    "ray tracing buffer",
    "reserved buffer",
    "frame generation resource",
    "effects texture",
];

/// Makes, their ns, the slow ones, their ns, the longest.
struct Tally([AtomicU64; 5]);

impl Tally {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 5])
    }

    /// Whether it was a slow one.
    #[inline]
    fn add(&self, ns: u64) -> bool {
        let [n, all, slow, slow_all, longest] = &self.0;
        n.fetch_add(1, Relaxed);
        all.fetch_add(ns, Relaxed);
        if ns < SLOW_NS {
            return false;
        }
        slow.fetch_add(1, Relaxed);
        slow_all.fetch_add(ns, Relaxed);
        longest.fetch_max(ns, Relaxed);
        true
    }

    fn read(&self) -> [u64; 5] {
        std::array::from_fn(|i| self.0[i].load(Relaxed))
    }
}

static TALLIES: [Tally; WHATS] = [const { Tally::new() }; WHATS];
/// The slow ones in threads a frame waits for: how many, ns.
static IN_FRAMES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Lines said: the stretch of time in the high bits, the count in the low 16.
struct Quota(AtomicU64);

impl Quota {
    fn take(&self, second: u64) -> bool {
        let window = second / WINDOW_S + 1;
        self.0
            .fetch_update(Relaxed, Relaxed, |v| match (v >> 16 == window, v & 0xffff) {
                (true, said) if said >= LINES => None,
                (true, _) => Some(v + 1),
                (false, _) => Some(window << 16 | 1),
            })
            .is_ok()
    }
}

static QUOTA: Quota = Quota(AtomicU64::new(0));
static UNSAID: AtomicU64 = AtomicU64::new(0);

/// When the switch was first asked for; `None` with the switch off.
#[inline]
fn since() -> Option<Instant> {
    static ON: OnceLock<Option<Instant>> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch_on("LNX_SLOW_MAKE");
        tracing::info!(on, "slow makes: heaps and resources that take 20 ms or more to make are said (LNX_SLOW_MAKE=0 turns it off)");
        on.then(|| {
            crate::stall::on_exit(at_exit);
            Instant::now()
        })
    })
}

/// A make under way; ends when dropped.
pub(crate) struct Making {
    what: What,
    bytes: u64,
    frame: u64,
    began: Instant,
    at: &'static Location<'static>,
    /// A heap made in it: its ns and bytes.
    heap: Option<(u64, u64)>,
}

/// `what` of `bytes` (0: not known) begins to be made, for the caller of the
/// function this is called in, if that is `#[track_caller]`.
#[inline]
#[track_caller]
pub(crate) fn begin(what: What, bytes: u64) -> Option<Making> {
    since()?;
    let at = Location::caller();
    Some(Making { what, bytes, frame: crate::frame::current(), began: Instant::now(), at, heap: None })
}

/// As [`begin`], with the texture's own size, for what has none of its own.
#[inline]
#[track_caller]
pub(crate) fn texture(what: What, desc: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC) -> Option<Making> {
    begin(what, texels(desc.Width, desc.Height, desc.DepthOrArraySize).saturating_mul(bytes_of(desc.Format.0)))
}

fn texels(width: u64, height: u32, depth: u16) -> u64 {
    width.saturating_mul(u64::from(height)).saturating_mul(u64::from(depth.max(1)))
}

/// Bytes of a texel, near enough for a line in the log: the DXGI formats by
/// their ranges (block-compressed ones: 1; BC1 and BC4 take half of it).
fn bytes_of(format: i32) -> u64 {
    match format {
        1..=4 => 16,
        5..=8 => 12,
        9..=22 => 8,
        48..=59 => 2,
        60..=66 | 70..=84 | 94..=99 => 1,
        _ => 4,
    }
}

impl Making {
    /// What was asked for is known only now: the piece's `bytes`, and the
    /// heap made for it (its ns and bytes; none: 0, 0).
    #[inline]
    pub(crate) fn took(&mut self, bytes: u64, heap: [u64; 2]) {
        self.bytes = bytes;
        self.heap = Some((heap[0], heap[1]));
    }
}

impl Drop for Making {
    #[inline]
    fn drop(&mut self) {
        let ns = self.began.elapsed().as_nanos() as u64;
        if TALLIES[self.what as usize].add(ns) {
            say(self, ns);
        }
    }
}

/// `file.rs:line`.
fn place(at: &Location) -> String {
    format!("{}:{}", at.file().rsplit(['/', '\\']).next().unwrap_or("?"), at.line())
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1048576.0
}

/// The line of a slow make, but for its thread and the card.
fn words(m: &Making, ns: u64) -> String {
    let size = if m.bytes == 0 { "size not known".to_owned() } else { format!("{:.2} MB", mb(m.bytes)) };
    let heap = match m.heap {
        Some((_, 0)) => "; no heap was made in it".to_owned(),
        Some((heap_ns, bytes)) => format!("; {:.1} ms of it making a heap of {:.0} MB", heap_ns as f64 / 1e6, mb(bytes)),
        None => String::new(),
    };
    format!("{} ({size}) took {:.1} ms{heap}; asked at {} in frame {}", NAMES[m.what as usize], ns as f64 / 1e6, place(m.at), m.frame)
}

/// Asks nothing of the system or the host device: a make may be the host's
/// own, inside its making, or under a lock.
#[cold]
#[inline(never)]
fn say(m: &Making, ns: u64) {
    let in_frame = crate::stutters::makes_frames();
    if in_frame {
        IN_FRAMES[0].fetch_add(1, Relaxed);
        IN_FRAMES[1].fetch_add(ns, Relaxed);
    }
    let second = since().map_or(0, |at| at.elapsed().as_secs());
    if !QUOTA.take(second) {
        UNSAID.fetch_add(1, Relaxed);
        return;
    }
    let thread = std::thread::current();
    let [budget, used] = crate::stutters::card();
    // SAFETY: a plain query of the calling thread.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    tracing::info!(
        "slow make (LNX_SLOW_MAKE): {}; thread {id} {} ({}); the card at the last look: {} of {} MB",
        words(m, ns),
        thread.name().unwrap_or("of the title's"),
        if in_frame { "frames wait for it" } else { "no frame waits for it directly" },
        used >> 20,
        budget >> 20,
    );
}

/// The totals of `tallies`, the slowest kind first.
fn totals(tallies: &[[u64; 5]; WHATS], in_frames: [u64; 2], unsaid: u64) -> String {
    let ms = |ns: u64| ns as f64 / 1e6;
    let sum = |i: usize| tallies.iter().map(|t| t[i]).sum::<u64>();
    let mut slow: Vec<_> = tallies.iter().zip(NAMES).filter(|(t, _)| t[2] > 0).collect();
    slow.sort_by_key(|(t, _)| std::cmp::Reverse(t[3]));
    let kinds: Vec<String> = slow
        .iter()
        .map(|(t, name)| format!("{name} {} ({:.0} ms, longest {:.0}; of {} made)", t[2], ms(t[3]), ms(t[4]), t[0]))
        .collect();
    format!(
        "{} of {} makes took 20 ms or more, {:.0} ms of {:.0} ms in all; {} of them ({:.0} ms) in threads frames wait for; \
         by kind: {}{}",
        sum(2),
        sum(0),
        ms(sum(3)),
        ms(sum(1)),
        in_frames[0],
        ms(in_frames[1]),
        if kinds.is_empty() { "none".to_owned() } else { kinds.join(", ") },
        if unsaid > 0 { format!("; {unsaid} had no line of their own") } else { String::new() },
    )
}

fn at_exit() {
    let tallies = std::array::from_fn(|i| TALLIES[i].read());
    let in_frames = std::array::from_fn(|i| IN_FRAMES[i].load(Relaxed));
    tracing::info!("slow makes (LNX_SLOW_MAKE) at exit: {}", totals(&tallies, in_frames, UNSAID.load(Relaxed)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_makes_are_slow() {
        let t = Tally::new();
        assert!(!t.add(SLOW_NS - 1));
        assert!(t.add(SLOW_NS) && t.add(3 * SLOW_NS));
        assert_eq!(t.read(), [3, 5 * SLOW_NS - 1, 2, 4 * SLOW_NS, 3 * SLOW_NS]);
    }

    #[test]
    fn lines_are_held_to_the_quota_of_their_window() {
        let q = Quota(AtomicU64::new(0));
        assert_eq!((0..100).filter(|_| q.take(0)).count() as u64, LINES);
        assert!(!q.take(WINDOW_S - 1));
        assert_eq!((0..100).filter(|_| q.take(WINDOW_S)).count() as u64, LINES);
        assert!(q.take(1_000_000));
    }

    /// The place is the caller's of the function that makes, through every
    /// function that passes it on.
    #[test]
    fn the_line_says_what_how_large_and_who_asked() {
        #[track_caller]
        fn making() -> Making {
            begin(What::HeapTexture, 0).expect("on unless its variable is 0")
        }
        let (mut m, line) = (making(), line!());
        m.frame = 77;
        assert_eq!(
            words(&m, 25_000_000),
            format!("streamed or placed texture (size not known) took 25.0 ms; asked at slowmake.rs:{line} in frame 77")
        );
        m.took(3 << 19, [0, 0]);
        assert!(words(&m, 25_000_000).contains("(1.50 MB) took 25.0 ms; no heap was made in it; asked"));
        m.took(3 << 19, [21_000_000, 32 << 20]);
        assert!(words(&m, 25_000_000).contains("; 21.0 ms of it making a heap of 32 MB; asked"));
    }

    #[test]
    fn totals_say_the_slowest_kind_first() {
        let mut t = [[0; 5]; WHATS];
        assert!(totals(&t, [0, 0], 0).ends_with("by kind: none"));
        t[What::BufferHeap as usize] = [10, 90_000_000, 2, 50_000_000, 30_000_000];
        t[What::HeapTexture as usize] = [1000, 400_000_000, 3, 100_000_000, 60_000_000];
        t[What::Reserved as usize] = [5, 1_000_000, 0, 0, 0];
        assert_eq!(
            totals(&t, [1, 60_000_000], 4),
            "5 of 1015 makes took 20 ms or more, 150 ms of 491 ms in all; 1 of them (60 ms) in threads frames wait for; by \
             kind: streamed or placed texture 3 (100 ms, longest 60; of 1000 made), heap for buffers 2 (50 ms, longest 30; \
             of 10 made); 4 had no line of their own"
        );
    }

    #[test]
    fn a_slow_make_is_said_and_counted() {
        let before = TALLIES[What::Effects as usize].read();
        let mut m = begin(What::Effects, 1).unwrap();
        m.began = Instant::now().checked_sub(std::time::Duration::from_millis(30)).unwrap();
        drop(m);
        let after = TALLIES[What::Effects as usize].read();
        assert_eq!((after[0], after[2]), (before[0] + 1, before[2] + 1));
        assert!(after[4] >= 30_000_000);
        at_exit();
    }

    /// `cargo test --release -p larp-gpu --lib slowmake -- --ignored --nocapture`
    #[test]
    #[ignore = "says what a make's timing costs"]
    fn what_it_costs() {
        const N: u32 = 1_000_000;
        let from = Instant::now();
        for _ in 0..N {
            drop(std::hint::black_box(begin(What::PlacedBuffer, 1)));
        }
        println!("a make timed: {:.0} ns", from.elapsed().as_nanos() as f64 / f64::from(N));
    }
}
