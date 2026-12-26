//! `LNX_RAM_REPORT` (on unless `0`): who holds the RAM, one block a minute
//! and one at exit.
//!
//! `LARP_RAM_ACCOUNT` splits the committed memory; this also says how much
//! of each part is in RAM, and tells the Rust heap (mimalloc) from the
//! system heap (the graphics driver and the D3D12 runtime allocate there,
//! compiled pipelines above all), which that line has as one unnamed sum.
//!
//! How: a thread of its own at the lowest priority goes over the address
//! space with `VirtualQuery` and sorts each private allocation by owner
//! ([`Owner`]). What is in RAM is an estimate: one page in every
//! [`STEP`] bytes is asked about (`QueryWorkingSetEx`), in small batches
//! with pauses between. Inside the Rust heap and the PC's D3D12 memory the
//! parts come from counters the layer keeps anyway. Nothing is on a frame's
//! path; report only.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Memory::{
    GetProcessHeaps, MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_WRITECOMBINE,
};
use windows_sys::Win32::System::ProcessStatus::{K32QueryWorkingSetEx, PSAPI_WORKING_SET_EX_INFORMATION};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::hostmem::{Place, Pool};
use crate::memman::Kind;
use crate::ramacct::{inside, lowest, process, query, system, title_ranges};

const EVERY: Duration = Duration::from_secs(60);
const MB: u64 = 1 << 20;
/// One page in this many bytes is asked whether it is in RAM.
const STEP: usize = 64 << 10;
/// Pages asked about in one call.
const BATCH: usize = 256;
/// `VirtualQuery` calls between two pauses.
const SLICE: u32 = 64;
const PAUSE: Duration = Duration::from_micros(500);

/// The switch, read once.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch_on("LARP_RAM_REPORT"))
}

/// Bytes a cache of another crate holds in the Rust heap, by name
/// ([`owner`]).
static OWNERS: Mutex<Vec<(&'static str, &'static AtomicI64)>> = Mutex::new(Vec::new());

/// Names `bytes`, a count its owner keeps, as a part of the Rust heap.
/// Called once by the owner.
pub fn owner(name: &'static str, bytes: &'static AtomicI64) {
    OWNERS.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
}

/// Starts the thread once, if the switch is on (`crate::ramacct::second`,
/// which runs once).
pub(crate) fn start() {
    if !on() {
        return;
    }
    START.get_or_init(Instant::now);
    crate::stall::on_exit(at_exit);
    let _ = std::thread::Builder::new().name("lnx-ram-report".into()).spawn(|| {
        lowest();
        loop {
            std::thread::sleep(EVERY);
            let pass = pass();
            say(&pass, "");
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(pass);
        }
    });
}

static START: OnceLock<Instant> = OnceLock::new();
static LAST: Mutex<Option<Pass>> = Mutex::new(None);

/// At exit: the counters read again, the address space as of the last block.
fn at_exit() {
    if let Ok(last) = LAST.try_lock()
        && let Some(pass) = last.as_ref()
    {
        say(pass, ", at exit (the split by owner is the last minute's)");
    }
}

/// Whom an allocation belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
enum Owner {
    /// The title's write-combined heap.
    TitleWc = 0,
    /// The title's streaming arena.
    TitleArena,
    /// The title's other reservations.
    TitleRest,
    /// The Rust allocator's (mimalloc): the layer's own, and the title's
    /// default allocations.
    Rust,
    /// The system's heaps: the graphics driver, the D3D12 runtime, other
    /// libraries.
    SystemHeap,
    /// Write-combined memory outside the title's: D3D12 memory, upload
    /// memory in the PC and what stands behind the card's own.
    D3d,
    /// Other private allocations of 16 MiB and up (read-back and shared
    /// D3D12 heaps are of these) and under.
    Large,
    Small,
    /// Files mapped, the driver's shader cache apart.
    DriverCache,
    Mapped,
    /// Programs and libraries.
    Image,
}
const OWNER_COUNT: usize = Owner::Image as usize + 1;

/// Committed bytes, and of them in RAM (estimated).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Held {
    committed: u64,
    resident: u64,
}

/// What one pass found.
struct Pass {
    owners: [Held; OWNER_COUNT],
    regions: u32,
    wall_ms: f64,
    longest_step_us: u64,
}

/// One allocation while a pass sorts it.
#[derive(Clone, Copy)]
struct Alloc {
    base: usize,
    kind: u32,
    wc: bool,
    /// A page of it is the Rust allocator's.
    rust: bool,
    held: Held,
}

/// The pauses of a pass, and its longest stretch between two.
struct Pace {
    n: u32,
    since: Instant,
    longest: Duration,
}

impl Pace {
    fn step(&mut self) {
        self.n += 1;
        if self.n.is_multiple_of(SLICE) {
            self.pause();
        }
    }

    fn pause(&mut self) {
        self.longest = self.longest.max(self.since.elapsed());
        std::thread::sleep(PAUSE);
        self.since = Instant::now();
    }
}

/// The pages of a region that are asked about: each address with the bytes
/// it stands for, one page in every [`STEP`] and at least one. Not the same
/// page of each: allocators touch the first of a slice first.
fn samples(base: usize, len: usize) -> impl Iterator<Item = (usize, usize)> {
    const PAGE: usize = 4096;
    (0..len).step_by(STEP).enumerate().map(move |(i, at)| {
        let stands_for = STEP.min(len - at);
        let page = (i * 7) % stands_for.div_ceil(PAGE);
        (base + at + page * PAGE, stands_for)
    })
}

/// Pages waiting to be asked about: address, allocation, bytes stood for.
#[derive(Default)]
struct Asked(Vec<(usize, usize, usize)>);

impl Asked {
    fn ask(&mut self, allocs: &mut [Alloc]) {
        let mut pages = [PSAPI_WORKING_SET_EX_INFORMATION::default(); BATCH];
        for (p, a) in pages.iter_mut().zip(&self.0) {
            p.VirtualAddress = a.0 as *mut _;
        }
        let bytes = self.0.len() * size_of::<PSAPI_WORKING_SET_EX_INFORMATION>();
        // SAFETY: our own process; the first `bytes` of a live array, at most
        // all of it (at most BATCH are ever waiting). An address gone since
        // is answered as not in RAM.
        let ok = unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), pages.as_mut_ptr().cast(), bytes as u32) } != 0;
        if ok {
            for (p, &(_, alloc, weight)) in pages.iter().zip(&self.0) {
                // SAFETY: plain bits; the lowest says the page is in RAM.
                if unsafe { p.VirtualAttributes.Flags } & 1 != 0 {
                    allocs[alloc].held.resident += weight as u64;
                }
            }
        }
        self.0.clear();
    }
}

unsafe extern "C" {
    /// mimalloc's own test, a lock-free lookup in its page map (linked with
    /// the `mimalloc` crate).
    fn mi_is_in_heap_region(p: *const std::ffi::c_void) -> bool;
}

/// The process's heaps, by handle.
fn heaps() -> Vec<usize> {
    let mut list = vec![std::ptr::null_mut(); 1024];
    // SAFETY: a buffer of that many handles.
    let n = unsafe { GetProcessHeaps(list.len() as u32, list.as_mut_ptr()) } as usize;
    list.truncate(if n > list.len() { 0 } else { n });
    list.into_iter().map(|h| h as usize).collect()
}

/// Whether the allocation at `base` is a segment of one of `heaps`, by the
/// segment's header (its mark at +0x10, its heap at +0x28). Read through the
/// system, so an allocation freed meanwhile is a plain "no".
fn heap_segment(base: usize, heaps: &[usize]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    if heaps.contains(&base) {
        return true;
    }
    let mut head = [0u64; 6];
    let mut got = 0;
    // SAFETY: a buffer of that size; a bad address makes the call fail.
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), base as *const _, head.as_mut_ptr().cast(), size_of_val(&head), &mut got)
    };
    ok != 0 && got == size_of_val(&head) && head[2] as u32 == 0xffee_ffee && heaps.contains(&(head[5] as usize))
}

/// Whether the file mapped at `base` is the driver's shader cache.
fn driver_cache(base: usize) -> bool {
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    let mut name = [0u16; 1024];
    // SAFETY: our own process; `name` holds that many characters.
    let n = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), base as *const _, name.as_mut_ptr(), name.len() as u32) };
    n > 0 && crate::drivercache::is_driver_cache(&String::from_utf16_lossy(&name[..n as usize]))
}

/// One pass over the address space.
fn pass() -> Pass {
    let started = Instant::now();
    let mut pace = Pace { n: 0, since: started, longest: Duration::ZERO };
    let wc = crate::wcdemand::ram_figures().map(|w| (w[0] as usize, w[1] as usize));
    let arena = crate::pager::ram_figures().map(|a| (a[0] as usize, (a[0] + a[1]) as usize));
    let title = title_ranges(wc, arena);
    let mut allocs: Vec<Alloc> = Vec::with_capacity(4096);
    let mut index: HashMap<usize, usize> = HashMap::with_capacity(4096);
    let mut asked = Asked(Vec::with_capacity(BATCH));
    let (mut at, mut regions) = (0usize, 0u32);
    while let Some(m) = query(at) {
        pace.step();
        regions += 1;
        let base = m.BaseAddress as usize;
        let Some(end) = base.checked_add(m.RegionSize).filter(|&e| e > at) else { break };
        at = end;
        if m.State != MEM_COMMIT {
            continue;
        }
        let alloc = *index.entry(m.AllocationBase as usize).or_insert_with(|| {
            allocs.push(Alloc {
                base: m.AllocationBase as usize,
                kind: m.Type,
                wc: false,
                rust: false,
                held: Held::default(),
            });
            allocs.len() - 1
        });
        let a = &mut allocs[alloc];
        a.held.committed += m.RegionSize as u64;
        a.wc |= m.Protect & PAGE_WRITECOMBINE != 0;
        if m.Type == MEM_PRIVATE && !a.rust {
            a.rust = rust_owns(&m);
        }
        if m.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0 {
            continue;
        }
        for (page, stands_for) in samples(base, m.RegionSize) {
            asked.0.push((page, alloc, stands_for));
            if asked.0.len() == BATCH {
                asked.ask(&mut allocs);
                pace.pause();
            }
        }
    }
    asked.ask(&mut allocs);
    let heaps = heaps();
    let mut owners = [Held::default(); OWNER_COUNT];
    for a in &allocs {
        pace.step();
        let o = &mut owners[owner_of(a, &title, wc, arena, &heaps) as usize];
        o.committed += a.held.committed;
        o.resident += a.held.resident;
    }
    Pass {
        owners,
        regions,
        wall_ms: started.elapsed().as_secs_f64() * 1e3,
        longest_step_us: pace.longest.max(pace.since.elapsed()).as_micros() as u64,
    }
}

/// Whether the Rust allocator has the region's middle page (an arena begins
/// with pages of its own bookkeeping, which it does not claim).
fn rust_owns(m: &MEMORY_BASIC_INFORMATION) -> bool {
    let middle = m.BaseAddress as usize + m.RegionSize / 2;
    // SAFETY: a lookup by address; the address is not read.
    unsafe { mi_is_in_heap_region(middle as *const _) }
}

fn owner_of(
    a: &Alloc,
    title: &[(usize, usize)],
    wc: Option<(usize, usize)>,
    arena: Option<(usize, usize)>,
    heaps: &[usize],
) -> Owner {
    let within = |r: Option<(usize, usize)>| r.is_some_and(|(b, e)| b <= a.base && a.base < e);
    if within(wc) {
        Owner::TitleWc
    } else if within(arena) {
        Owner::TitleArena
    } else if a.kind == MEM_IMAGE {
        Owner::Image
    } else if inside(title, a.base) {
        Owner::TitleRest
    } else if a.kind == MEM_MAPPED {
        if a.held.committed >= MB && driver_cache(a.base) { Owner::DriverCache } else { Owner::Mapped }
    } else if a.wc {
        Owner::D3d
    } else if a.rust {
        Owner::Rust
    } else if heap_segment(a.base, heaps) {
        Owner::SystemHeap
    } else if a.held.committed >= 16 * MB {
        Owner::Large
    } else {
        Owner::Small
    }
}

/// `whole` less `parts`, not under 0.
fn less(whole: u64, parts: u64) -> u64 {
    whole.saturating_sub(parts)
}

/// Named parts as "a 12, b 3" in MB, largest first, those under 1 MB left out.
fn list(mut parts: Vec<(&'static str, u64)>) -> String {
    parts.retain(|p| p.1 >= MB);
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    if parts.is_empty() {
        return "none".to_owned();
    }
    parts.iter().map(|(name, bytes)| format!("{name} {}", bytes / MB)).collect::<Vec<_>>().join(", ")
}

fn say(pass: &Pass, when: &str) {
    tracing::info!("{}", block(pass, when));
}

fn block(pass: &Pass, when: &str) -> String {
    let [private, working_set, ..] = process();
    let [free, commit, limit] = system();
    let of = |o: Owner| pass.owners[o as usize];
    let sum = |parts: &[Owner]| {
        parts.iter().fold(Held::default(), |s, &o| Held {
            committed: s.committed + of(o).committed,
            resident: s.resident + of(o).resident,
        })
    };
    let mb = |h: Held| format!("{:>6} / {:>6}", h.committed / MB, h.resident / MB);

    // The Rust heap's parts by the layer's counters.
    let [containers, translations, packed] = if crate::memman::slots() {
        let [c, d] = [Kind::Container, Kind::Dxil].map(crate::shaderpack::held);
        [c[0], d[0], c[1] + d[1]]
    } else {
        let k = crate::pipeline::kept();
        [k[1], k[3], 0]
    };
    let snapshots = crate::shadow::ram_figures()[9];
    let mut rust = vec![
        ("title's default allocations", crate::ramacct::title_default_bytes()),
        ("shader containers", containers),
        ("translated shaders", translations),
        ("both compressed", packed),
        ("snapshots of title memory", snapshots),
    ];
    rust.extend(
        OWNERS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(n, b)| (*n, b.load(Relaxed).max(0) as u64)),
    );
    let rust_named = rust.iter().map(|p| p.1).sum();
    let rust_rest = less(of(Owner::Rust).resident, rust_named);

    // The D3D12 memory in the PC by the layer's pools.
    let account = crate::hostmem::now();
    let d3d = account.largest(Place::Pc).into_iter().map(|(p, b): (Pool, u64)| (p.name(), b)).collect();
    let d3d_idle = account.free[Place::Pc as usize];
    let ([card, card_budget], shared) = crate::host::host()
        .and_then(|h| h.video_memory_groups())
        .map_or(([0; 2], 0), |[own, pc]| ([own[1], own[0]], pc[1]));

    let [for_draws, compute, quad, quad_asked] = crate::pipeline::kept_pipelines();
    let unknown = sum(&[Owner::Large, Owner::Small]);
    format!(
        "RAM report (LNX_RAM_REPORT){when}, minute {:.0}; MB, committed / in RAM (by sampling):\n  \
         {} title's own memory: write-combined heap {}, streaming arena {}, other {}\n  \
         {} Rust heap: {}; not named {}\n    \
         shaders kept compressed (LNX_SHADER_PACK): {}\n    \
         given back to the system (LNX_HEAP_TIDY): {}\n  \
         {} system heap (graphics driver, D3D12 runtime): {} host pipelines kept, {compute} compute, {for_draws} graphics, \
         of these {quad} quad mask variants, {quad_asked} of them drawn with\n  \
         {} D3D12 memory (committed also counts the card's own): in the PC {}; idle in the layer's heaps there {}\n  \
         {} programs and libraries\n  \
         {} mapped files: driver shader cache {}, other {}\n  \
         {} unexplained: allocations of 16 MB and up {} (read-back heaps are here), smaller {}\n  \
         {:>6} / {:>6} the whole process (private / working set)\n  \
         card: own memory {} of a budget of {}, PC memory shared with it {}; PC: free RAM {}, commit {} of {}; \
         {} regions in {:.0} ms, longest step {} us",
        START.get().map_or(0.0, |s| s.elapsed().as_secs_f64() / 60.0),
        mb(sum(&[Owner::TitleWc, Owner::TitleArena, Owner::TitleRest])),
        mb(of(Owner::TitleWc)).replace(' ', ""),
        mb(of(Owner::TitleArena)).replace(' ', ""),
        mb(of(Owner::TitleRest)).replace(' ', ""),
        mb(of(Owner::Rust)),
        list(rust),
        rust_rest / MB,
        crate::shaderpack::text(),
        crate::heaptidy::text(),
        mb(of(Owner::SystemHeap)),
        for_draws + compute,
        mb(of(Owner::D3d)),
        list(d3d),
        d3d_idle / MB,
        mb(of(Owner::Image)),
        mb(sum(&[Owner::DriverCache, Owner::Mapped])),
        mb(of(Owner::DriverCache)).replace(' ', ""),
        mb(of(Owner::Mapped)).replace(' ', ""),
        mb(unknown),
        mb(of(Owner::Large)).replace(' ', ""),
        mb(of(Owner::Small)).replace(' ', ""),
        private / MB,
        working_set / MB,
        card / MB,
        card_budget / MB,
        shared / MB,
        free / MB,
        commit / MB,
        limit / MB,
        pass.regions,
        pass.wall_ms,
        pass.longest_step_us,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_stand_for_every_byte_once() {
        for len in [4096, STEP, STEP + 4096, 10 * STEP + 8192] {
            let all: Vec<_> = samples(0x10_0000, len).collect();
            assert_eq!(all.iter().map(|s| s.1).sum::<usize>(), len);
            assert!(all.iter().all(|s| s.0 >= 0x10_0000 && s.0 < 0x10_0000 + len));
        }
    }

    #[test]
    fn small_parts_are_left_out_and_the_largest_is_first() {
        assert_eq!(list(vec![("a", 5), ("b", 2 * MB), ("c", 9 * MB)]), "c 9, b 2");
        assert_eq!(list(vec![("a", 5)]), "none");
    }

    /// A real pass over this process: a block of the system heap, one of the
    /// Rust allocator and an untouched allocation are each found where they
    /// belong.
    #[test]
    fn a_pass_tells_the_heaps_apart_and_ram_from_commit() {
        use windows_sys::Win32::System::Memory::{
            GetProcessHeap, HEAP_ZERO_MEMORY, HeapAlloc, HeapFree, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
            VirtualAlloc, VirtualFree,
        };
        const BLOCK: usize = 256 << 10;
        const N: usize = 256; // 64 MB, in blocks that stay in the heaps' segments
        // SAFETY: plain allocations, given back below.
        unsafe {
            let system: Vec<_> = (0..N).map(|_| HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, BLOCK)).collect();
            for &b in &system {
                b.cast::<u8>().write_bytes(1, BLOCK);
            }
            let rust: Vec<Vec<u8>> = (0..N).map(|_| vec![1u8; BLOCK]).collect();
            let bare = VirtualAlloc(std::ptr::null(), 64 << 20, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
            let pass = pass();
            let of = |o: Owner| pass.owners[o as usize];
            let most = 60 * MB;
            assert!(of(Owner::SystemHeap).resident >= most, "system heap {:?}", of(Owner::SystemHeap));
            #[cfg(not(feature = "diagnostics"))]
            assert!(of(Owner::Rust).resident >= most, "Rust heap {:?}", of(Owner::Rust));
            assert!(of(Owner::Large).committed >= 64 * MB, "bare {:?}", of(Owner::Large));
            assert!(of(Owner::Large).committed - of(Owner::Large).resident >= most, "untouched pages are not in RAM");
            let text = block(&pass, "");
            println!("{text}");
            assert_eq!(text.lines().count(), 12);
            VirtualFree(bare, 0, MEM_RELEASE);
            for b in system {
                HeapFree(GetProcessHeap(), 0, b);
            }
            drop(rust);
        }
    }
}
