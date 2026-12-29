//! `LARP_DRIVER_CACHE_TRIM=report|1|<seconds>`: the graphics driver's
//! shader cache files, mapped into the process, kept out of its working set
//! (R2 of RESEARCH-RAM-28GB-6DEC.md; ported from the newer source tree's
//! module of this name, with a report mode, counters and a re-check of each
//! view before each piece).
//!
//! The driver maps its disk cache of compiled shaders whole into the
//! process (a file under `...\NVIDIA\DXCache\`), and the pages it has read
//! stay in the process's working set: in the newer tree's run, views of 8
//! and 2 GB with 6.9 GB of them in memory of a working set of 17.5 GB, while
//! the PC had under 1 GB available. They are pages of a file, shared, so no
//! private column shows them. The driver reads most of its file at the
//! start and afterwards only the entries of the pipelines it makes.
//!
//! So each view is taken out of the working set once, at the first look
//! that finds it. A thread of its own looks [`LOOKS`] times, the switch's
//! seconds apart (60 for `report` and `1`), then ends. `VirtualUnlock` on
//! memory that is not locked takes the pages out of the working set: clean
//! file pages go to the standby list, still in RAM and counted available;
//! a later read is a soft fault (or a read of the file if the system reused
//! the page). Pieces of [`PIECE`] bytes with a 2 ms pause between, so other
//! threads' page faults do not wait on the working set's lock for long.
//!
//! - `report`: each look finds the views and measures how much of them is
//!   in the working set (`QueryWorkingSetEx` in pieces); nothing is taken out.
//! - `1` (or a number of seconds of 2 and up): as `report`, and each new
//!   view is taken out; the next looks measure what came back.
//!
//! Counters (a line a look and one at exit): views, mapped MB, resident MB
//! before and after, MB taken out (released), MB of released views back in
//! the working set at the next look (the driver reading entries again:
//! expected small, not zero); MUST BE ZERO: pieces not taken out because the
//! range was no longer that view when its turn came (a view the driver let
//! go between the look and the trim: nothing of it is touched then).
//!
//! Cost: none with the switch unset. On: a thread that wakes [`LOOKS`]
//! times; each look one `VirtualQuery` walk of the address space and one
//! `QueryWorkingSetEx` per 64 MiB of the views (printed in ms).
//!
//! `LNX_DRIVER_CACHE_WARM=1` (off unless set), [`warm`]: in some runs one
//! pipeline takes the driver 1.4 to 9.6 s, and others beside it wait too; in
//! the one such run with a RAM report the file (16 GB) was mapped from then
//! on, 9.9 GB of it read. Mostly that falls in the menu, but in 3 runs of
//! 58 it stopped play (1.4, 3.7 and 6.7 s). With the switch a thread of
//! its own compiles one tiny program no cache can know while the menu's
//! pipelines are made, to have the driver map the file then, and takes its
//! pages out of the working set again.
//!
//! Off as it is not proven: a program with a small cache of its own maps
//! nothing for such a compile (the test below), and 5 small compiles in the
//! runs of 24 December did not map the game's file either. The line it logs
//! says whether the file is mapped after. If it is, each start reads
//! gigabytes that most runs never need.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Looks for views, then the thread ends.
const LOOKS: u32 = 5;
const PIECE: usize = 64 << 20;
const PAGE: usize = 4096;

/// Seconds between looks and whether views are taken out; `None` off.
fn switch() -> Option<(u64, bool)> {
    let v = std::env::var("LARP_DRIVER_CACHE_TRIM").ok()?;
    match v.trim() {
        "report" => Some((60, false)),
        "1" => Some((60, true)),
        s => s.parse::<u64>().ok().filter(|&n| n >= 2).map(|n| (n, true)),
    }
}

/// Views at the last look, their mapped bytes, their resident bytes at the
/// last look (after any trim), bytes taken out since the start, bytes of
/// released views back in the working set at later looks, pieces skipped
/// as the range was no longer that view (must be 0).
static FIG: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOOKED: AtomicU64 = AtomicU64::new(0);

/// For `crate::ramacct`: views, mapped bytes, resident at the last look,
/// taken out since the start, back since; `None` before a look.
pub(crate) fn figures() -> Option<[u64; 5]> {
    (LOOKED.load(Relaxed) > 0).then(|| std::array::from_fn(|i| FIG[i].load(Relaxed)))
}

/// Whether a mapped file is the driver's shader cache, by its path as the
/// system gives it (`\Device\HarddiskVolumeN\...\NVIDIA\DXCache\x.nvph`).
pub(crate) fn is_driver_cache(path: &str) -> bool {
    path.to_ascii_lowercase().contains("\\nvidia\\dxcache\\")
}

/// Starts the thread once, if the switch asks (`crate::ramacct::second`).
pub(crate) fn start() {
    let Some((every, trim)) = switch() else { return };
    tracing::info!(
        "LARP_DRIVER_CACHE_TRIM: the driver's shader cache views {} ({LOOKS} looks {every} s apart)",
        if trim { "taken out of the working set once each" } else { "measured, not taken out (report)" }
    );
    crate::stall::on_exit(at_exit);
    let _ = std::thread::Builder::new().name("larp driver cache".into()).spawn(move || run(every, trim));
}

fn run(every: u64, trim: bool) {
    let mut done: Vec<(usize, usize)> = Vec::new();
    for look in 1..=LOOKS {
        std::thread::sleep(Duration::from_secs(every));
        if trim {
            let_pipelines_finish();
        }
        let t0 = Instant::now();
        let views = find();
        let mapped: u64 = views.iter().map(|v| v.1 as u64).sum();
        // What came back in views taken out at earlier looks (still mapped).
        let back: u64 = done.iter().filter(|d| views.contains(d)).map(|&(b, l)| resident(b, l)).sum();
        FIG[4].fetch_add(back, Relaxed);
        let fresh: Vec<(usize, usize)> = views.iter().filter(|v| !done.iter().any(|d| d.0 == v.0)).copied().collect();
        let before: u64 = fresh.iter().map(|&(b, l)| resident(b, l)).sum();
        let ws_before = crate::ramacct::process()[1];
        let mut after = before;
        let mut skipped = 0;
        if trim && !fresh.is_empty() {
            for &(base, len) in &fresh {
                skipped += take_out_paced(base, len, let_pipelines_finish);
            }
            after = fresh.iter().map(|&(b, l)| resident(b, l)).sum();
            done.extend(fresh.iter().copied());
            FIG[3].fetch_add(before.saturating_sub(after), Relaxed);
            FIG[5].fetch_add(skipped, Relaxed);
        }
        let ws_after = crate::ramacct::process()[1];
        // Every view is either new at this look or taken out earlier.
        let all_resident = back + after;
        FIG[0].store(views.len() as u64, Relaxed);
        FIG[1].store(mapped, Relaxed);
        FIG[2].store(all_resident, Relaxed);
        LOOKED.store(u64::from(look), Relaxed);
        let mb = |b: u64| b >> 20;
        tracing::info!(
            "driver shader cache (LARP_DRIVER_CACHE_TRIM), look {look} of {LOOKS}: {} views of {} MB mapped; new views {} \
             with {} MB in the working set{}; views taken out earlier back in the working set {} MB; working set {} -> \
             {} MB; pieces skipped as the range was no longer that view {} (must be 0); {} ms",
            views.len(),
            mb(mapped),
            fresh.len(),
            mb(before),
            if trim && !fresh.is_empty() {
                format!(", {} MB after taking them out ({} MB released)", mb(after), mb(before.saturating_sub(after)))
            } else if trim {
                String::new()
            } else {
                " (report: left in)".to_owned()
            },
            mb(back),
            mb(ws_before),
            mb(ws_after),
            skipped,
            t0.elapsed().as_millis(),
        );
    }
}

fn at_exit() {
    if LOOKED.load(Relaxed) == 0 {
        return;
    }
    let f: [u64; 6] = std::array::from_fn(|i| FIG[i].load(Relaxed));
    tracing::info!(
        "driver shader cache (LARP_DRIVER_CACHE_TRIM) at exit: {} looks; {} views of {} MB mapped at the last; released \
         since the start {} MB; back in the working set at later looks {} MB; pieces skipped as the range was no longer \
         that view {} (must be 0)",
        LOOKED.load(Relaxed),
        f[0],
        f[1] >> 20,
        f[3] >> 20,
        f[4] >> 20,
        f[5],
    );
}

/// Off unless the switch is `1`.
fn warm_asked(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| v.trim() == "1")
}

/// The least PC memory available for [`warm`] to have gigabytes of file read.
const WARM_ROOM: u64 = 4 << 30;
/// A view this large is the driver's store itself: its files of an index for
/// one program have 64 KiB.
const STORE_VIEW: usize = 64 << 20;

/// Whether the driver's store is among `views`.
fn store_mapped(views: &[(usize, usize)]) -> bool {
    views.iter().any(|v| v.1 >= STORE_VIEW)
}

/// `LNX_DRIVER_CACHE_WARM=1`: asks the driver to map its cache now, once, on a
/// thread of its own (see the module's text). Called when the listed
/// pipelines are queued, with the title held at its menu; nothing waits for
/// it, and a failure is only said.
pub(crate) fn warm() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !warm_asked(std::env::var("LARP_DRIVER_CACHE_WARM").ok().as_deref()) {
            return;
        }
        let spawned = std::thread::Builder::new().name("lnx driver cache warm".into()).spawn(|| {
            let Some(host) = crate::host::host() else { return };
            if crate::vendor::vendor() != crate::vendor::NVIDIA || crate::host::on_wine() {
                return;
            }
            let room = crate::host::available_physical_ram().unwrap_or(0);
            if room < WARM_ROOM {
                tracing::info!(
                    available_mb = room >> 20,
                    "driver shader cache (LNX_DRIVER_CACHE_WARM): not mapped ahead, too little PC memory is available"
                );
                return;
            }
            warm_now(&host.device);
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "driver shader cache (LNX_DRIVER_CACHE_WARM): no thread to map it ahead");
        }
    });
}

/// Compiles a program the driver has not seen unless its store is mapped
/// already, then takes the store's pages out of the working set. The
/// compile's time, if there was one.
fn warm_now(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Option<Duration> {
    let before = store_mapped(&find());
    let mut took = None;
    if !before {
        let began = Instant::now();
        let compiled = compile_unknown(device);
        took = Some(began.elapsed());
        if let Err(e) = compiled {
            tracing::warn!(error = %e, "driver shader cache (LNX_DRIVER_CACHE_WARM): the program was not compiled");
            return took;
        }
    }
    let views: Vec<(usize, usize)> = find().into_iter().filter(|v| v.1 >= STORE_VIEW).collect();
    let mut in_ram = [0u64; 2];
    for &(base, len) in &views {
        in_ram[0] += resident(base, len);
        take_out(base, len);
        in_ram[1] += resident(base, len);
    }
    tracing::info!(
        mapped_already = before,
        mapped_now = !views.is_empty(),
        compile_ms = took.map_or(0, |t| t.as_millis() as u64),
        views = views.len(),
        mapped_mb = views.iter().map(|v| v.1 as u64).sum::<u64>() >> 20,
        in_working_set_mb = in_ram[0] >> 20,
        left_in_it_mb = in_ram[1] >> 20,
        "driver shader cache (LNX_DRIVER_CACHE_WARM): asked to be mapped before play (mapped_now=false: the driver did not)"
    );
    took
}

/// Compiles a compute program no cache holds (it writes the time it was
/// made at) and lets it go; it is never run.
fn compile_unknown(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_ROOT_PARAMETER_TYPE_UAV, D3D12_SHADER_BYTECODE, ID3D12PipelineState,
    };
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_nanos() as u64);
    let source = format!(
        "RWByteAddressBuffer to : register(u0); [numthreads(1, 1, 1)] void main() {{ to.Store2(0, uint2({}u, {}u)); }}",
        now as u32,
        (now >> 32) as u32,
    );
    let code = crate::host::compile(&source, windows::core::s!("main"), windows::core::s!("cs_5_1"))?;
    let root = crate::host::root_signature_from_params(
        device,
        &[crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0)],
    )?;
    let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: std::mem::ManuallyDrop::new(Some(root)),
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    // SAFETY: the description's root signature and bytecode live through the call.
    let made = unsafe { device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) };
    // SAFETY: dropped once, not used after.
    unsafe { std::mem::ManuallyDrop::drop(&mut desc.pRootSignature) };
    made.map(drop)
}

fn query(at: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

/// The views of the driver's shader cache in the process: base and length.
pub(crate) fn find() -> Vec<(usize, usize)> {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut views = Vec::new();
    let mut at = 0usize;
    let mut name = [0u16; 1024];
    while let Some(m) = query(at) {
        let base = m.BaseAddress as usize;
        // One entry per view: its first region (a view's regions share its allocation base).
        if m.Type == MEM_MAPPED && m.AllocationBase as usize == base {
            // SAFETY: our own process; `name` holds that many characters.
            let n = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), base as *const _, name.as_mut_ptr(), name.len() as u32) };
            if n > 0 && is_driver_cache(&String::from_utf16_lossy(&name[..n as usize])) {
                views.push((base, view_len(base)));
            }
        }
        match base.checked_add(m.RegionSize) {
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    views
}

/// The length of the view at `base`: its regions while they share it as
/// their allocation base.
fn view_len(base: usize) -> usize {
    let mut at = base;
    while let Some(m) = query(at) {
        if m.AllocationBase as usize != base {
            break;
        }
        at = m.BaseAddress as usize + m.RegionSize;
    }
    at - base
}

/// Whether `at` still lies in a mapped view whose allocation base is `base`.
fn still_view(base: usize, at: usize) -> bool {
    query(at).is_some_and(|m| {
        m.Type == windows_sys::Win32::System::Memory::MEM_MAPPED && m.AllocationBase as usize == base
    })
}

/// Bytes of `[base, base + len)` in the working set, by `QueryWorkingSetEx`
/// a piece at a time with a 1 ms pause between.
pub(crate) fn resident(base: usize, len: usize) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut q: Vec<[usize; 2]> = Vec::with_capacity(PIECE / PAGE);
    let mut pages = 0u64;
    let mut at = base;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        q.clear();
        q.extend((0..n / PAGE).map(|i| [at + i * PAGE, 0]));
        // SAFETY: our own process; `q` holds that many entries of two words
        // (address, attributes), as the call's structure is laid out.
        if unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), q.as_mut_ptr().cast(), (q.len() * 16) as u32) } != 0 {
            pages += q.iter().filter(|e| e[1] & 1 != 0).count() as u64;
        }
        at += n;
        std::thread::sleep(Duration::from_millis(1));
    }
    pages * PAGE as u64
}

/// Naps for as long as `busy` says.
fn wait_while(mut busy: impl FnMut() -> bool, mut nap: impl FnMut()) {
    while busy() {
        nap();
    }
}

/// Waits while pipelines are being made or queued: the driver reads its cache
/// then, and taking pages from under it stalls that (after larp-more-better's
/// same guard, GPL-3.0-or-later).
fn let_pipelines_finish() {
    wait_while(
        || {
            let [_, _, making, queued] = crate::pipeline::host_counts();
            making + queued > 0
        },
        || std::thread::sleep(Duration::from_millis(500)),
    );
}

/// Takes `[base, base + len)` out of the working set, [`PIECE`] bytes at a
/// time with 2 ms between, each piece only while the range is still that
/// view. Returns the pieces skipped (must be 0).
pub(crate) fn take_out(base: usize, len: usize) -> u64 {
    take_out_paced(base, len, || ())
}

/// [`take_out`], with `pace` called before each piece.
fn take_out_paced(base: usize, len: usize, mut pace: impl FnMut()) -> u64 {
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    let mut at = base;
    let mut skipped = 0;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        pace();
        if !still_view(base, at) {
            skipped += (base + len - at).div_ceil(PIECE) as u64;
            break;
        }
        // SAFETY: a view of the process's own, checked just above; on memory
        // that is not locked the call fails with ERROR_NOT_LOCKED and has
        // taken the pages out of the working set.
        unsafe { VirtualUnlock(at as *const _, n) };
        at += n;
        std::thread::sleep(Duration::from_millis(2));
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_driver_cache() {
        assert!(is_driver_cache(r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DXCache\408da91c99a368bd.nvph"));
        assert!(is_driver_cache(r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DxCache\0002a91c.nvph"));
        assert!(!is_driver_cache(r"\Device\HarddiskVolume3\Users\x\AppData\Local\D3DSCache\31ef\a.dxcache-shm"));
    }

    #[test]
    fn the_warm_is_off_unless_asked() {
        assert!(warm_asked(Some("1")) && warm_asked(Some(" 1 ")));
        assert!(!warm_asked(None) && !warm_asked(Some("")) && !warm_asked(Some("0")));
    }

    #[test]
    fn only_the_store_counts_as_mapped() {
        assert!(!store_mapped(&[]));
        assert!(!store_mapped(&[(0x1000, 64 << 10), (0x9000, 4096)]));
        assert!(store_mapped(&[(0x1000, 64 << 10), (0x100_0000, 256 << 20)]));
    }

    /// The first program unknown to the driver against the ones after it. The
    /// driver seems to keep a file per program, so this sees the test's own small
    /// one, not the game's.
    #[test]
    #[ignore = "needs an NVIDIA card; prints times"]
    fn unknown_programs_and_the_map() {
        let device = &crate::host::host().expect("a device").device;
        eprintln!("mapped before: {:?}", find());
        let first = warm_now(device);
        eprintln!("first compile {first:?}, mapped after: {:?}", find());
        for _ in 0..3 {
            let began = Instant::now();
            compile_unknown(device).expect("compiled");
            let took = began.elapsed();
            let back: u64 = find().iter().map(|&(b, l)| resident(b, l)).sum();
            eprintln!("next compile {took:?}, back in the working set {} MB", back >> 20);
        }
    }

    #[test]
    fn it_waits_for_as_long_as_pipelines_are_made() {
        let (mut left, mut naps) = (3, 0);
        wait_while(
            || {
                left -= 1;
                left >= 0
            },
            || naps += 1,
        );
        assert_eq!(naps, 3);
    }

    #[test]
    fn each_piece_of_a_view_is_paced() {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile};
        let len = PIECE + PAGE;
        // SAFETY: a pagefile-backed section of our own, mapped, then unmapped.
        unsafe {
            let section = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, len as u32, std::ptr::null());
            let view = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, len);
            assert!(!view.Value.is_null());
            let mut paced = 0;
            assert_eq!(take_out_paced(view.Value as usize, len, || paced += 1), 0);
            assert_eq!(paced, 2);
            UnmapViewOfFile(view);
            CloseHandle(section);
        }
    }
}
