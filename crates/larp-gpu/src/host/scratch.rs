//! Upload memory that lists write into and give back.

use super::*;

/// A chunk of upload memory for lists' scratch data: the buffer, its
/// mapping and its host GPU address.
pub(super) struct Chunk {
    pub(super) buffer: ID3D12Resource,
    pub(super) data: usize,
    pub(super) gpu: u64,
    /// In a GPU upload heap ([`SCRATCH_ON_CARD`]): the card may copy into it
    /// ([`fill_late`]); an upload heap's buffer may only be read.
    pub(super) card: bool,
}

// SAFETY: a D3D12 resource (free-threaded) and its persistent mapping,
// written only by the list that holds the chunk.
unsafe impl Send for Chunk {}

/// Upload chunks handed out front to back: the chunks (each with its
/// bytes), the one in use and the bytes used in it.
#[derive(Default)]
pub(super) struct Scratch {
    pub(super) chunks: Vec<(Chunk, u64)>,
    pub(super) current: usize,
    pub(super) used: u64,
}

// SAFETY: the chunk pointers are persistent mappings of upload buffers.
unsafe impl Send for Scratch {}

impl Drop for Scratch {
    fn drop(&mut self) {
        give_chunks(std::mem::take(&mut self.chunks));
    }
}

pub(super) const SCRATCH_CHUNK: u64 = 4 << 20;

/// A list's first chunk: most
/// lists put a few constants or a rectangle's corners there, and every
/// list that did took 4 MiB of the PC's memory for it.
pub(super) const SCRATCH_FIRST: u64 = 256 << 10;

/// The most bytes of chunks kept while no list holds them.
pub(super) const SPARE_MOST: u64 = 128 << 20;

// Lists share their scratch chunks: a list takes a chunk when it first
// needs one, a small one first, and gives all of them back when it is
// reset or dropped, for the next list ([`SPARE`]). A list that kept every
// chunk it ever took (4 MiB each) for as long as it lived, used or not,
// and the host lists of held submissions, which live for one submission,
// each making theirs anew: some 57 upload buffers of 4 MiB made, zeroed
// and freed per frame of gameplay.

/// The lists' scratch memory (what draws read of constant buffer views
/// filled at submission, root views not on a 256-byte line, made
/// rectangles, replay tables) is in the card's memory, mapped for the CPU
/// to write, where the host has such heaps.
///
/// Upload memory is where vkd3d-proton chooses: in the card's memory
/// through the large BAR, within a budget of a sixteenth of the card, as
/// long as nothing was ever made in a GPU upload heap; from the first such
/// buffer on (the walks' page directory, `crate::memory`, or windows with
/// [`crate::shadow`]'s mapped windows) every upload buffer made is in the
/// PC's memory ("UPLOAD_HEAP memory will not use ReBar memory because the
/// game has allocated memory from the GPU_UPLOAD_HEAP in the past",
/// `libs/vkd3d/memory.c`), and every draw's constants are read over the
/// bus. A buffer asked for in a GPU upload heap is in the card's memory
/// whatever was made before. The CPU only writes scratch memory (fills at
/// submission, tables when recording); nothing reads it back.
///
/// Scratch chunks made in the card's memory, and their bytes.
pub(crate) static SCRATCH_ON_CARD: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// A buffer of `size` bytes for scratch memory: in the card's memory
/// ([`SCRATCH_ON_CARD`]) if the host can, else upload memory.
#[track_caller]
pub(super) fn scratch_buffer(host: &Host, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if let Some(made) = host.card_mapped_buffer(Pool::Bind, size) {
        crate::made::at("card-mapped buffer", size);
        SCRATCH_ON_CARD[0].fetch_add(1, Ordering::Relaxed);
        SCRATCH_ON_CARD[1].fetch_add(size, Ordering::Relaxed);
        return Some(made);
    }
    host.upload_buffer(Pool::Bind, size)
}

/// Things of some sizes that nothing holds now, kept for whoever next asks
/// for one of the same size.
pub(super) struct Spare<T> {
    pub(super) kept: Vec<(T, u64)>,
    pub(super) bytes: u64,
    /// The fewest things of each size kept since the last [`Spare::idle`]:
    /// that many were wanted by nobody in between.
    pub(super) fewest: std::collections::BTreeMap<u64, usize>,
}

/// The things of each size [`Spare::idle`] leaves whatever their use.
pub(super) const IDLE_LEFT: usize = 2;

impl<T> Spare<T> {
    pub(super) const fn new() -> Self {
        Spare { kept: Vec::new(), bytes: 0, fewest: std::collections::BTreeMap::new() }
    }

    /// The things nobody wanted since the last call, taken out, the longest
    /// kept first; all but [`IDLE_LEFT`] of each size.
    pub(super) fn idle(&mut self) -> Vec<(T, u64)> {
        let mut to_go: std::collections::BTreeMap<u64, usize> =
            self.fewest.iter().map(|(&size, &n)| (size, n.saturating_sub(IDLE_LEFT))).collect();
        self.fewest.clear();
        let (mut gone, mut stay) = (Vec::new(), Vec::new());
        for (thing, size) in self.kept.drain(..) {
            match to_go.get_mut(&size) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    self.bytes -= size;
                    gone.push((thing, size));
                }
                _ => {
                    *self.fewest.entry(size).or_default() += 1;
                    stay.push((thing, size));
                }
            }
        }
        self.kept = stay;
        gone
    }

    /// A kept thing of `size` bytes, the one given last.
    pub(super) fn take(&mut self, size: u64) -> Option<T> {
        let at = self.kept.iter().rposition(|(_, s)| *s == size)?;
        self.bytes -= size;
        let thing = self.kept.remove(at).0;
        if let Some(fewest) = self.fewest.get_mut(&size) {
            *fewest = (*fewest).min(self.kept.iter().filter(|(_, s)| *s == size).count());
        }
        Some(thing)
    }

    /// Keeps `thing` (`size` bytes) unless that takes the kept bytes past
    /// `most`: then it comes back.
    pub(super) fn give(&mut self, thing: T, size: u64, most: u64) -> Option<T> {
        if self.bytes + size > most {
            return Some(thing);
        }
        self.bytes += size;
        self.kept.push((thing, size));
        None
    }
}

/// Scratch chunks no list holds.
pub(super) static SPARE: Mutex<Spare<Chunk>> = Mutex::new(Spare::new());

/// A scratch chunk of `size` bytes: one kept ([`SPARE`]) or a new one.
pub(super) fn take_chunk(host: &Host, size: u64) -> Option<Chunk> {
    if let Some(chunk) = SPARE.lock().unwrap_or_else(|e| e.into_inner()).take(size)
    {
        ALIVE[3].fetch_sub(1, Ordering::Relaxed);
        ALIVE[4].fetch_sub(size, Ordering::Relaxed);
        ALIVE[5].fetch_add(1, Ordering::Relaxed);
        return Some(chunk);
    }
    let (buffer, data) = scratch_buffer(host, size)?;
    name(&buffer, || "list scratch".into());
    // SAFETY: a live buffer.
    let gpu = unsafe { buffer.GetGPUVirtualAddress() };
    // SAFETY: as above; a plain query.
    let card = unsafe {
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        buffer.GetHeapProperties(Some(&mut heap), None).is_ok() && heap.Type.0 == 5 // GPU_UPLOAD
    };
    ALIVE[1].fetch_add(1, Ordering::Relaxed);
    ALIVE[2].fetch_add(size, Ordering::Relaxed);
    Some(Chunk {
        buffer,
        data: data as usize,
        gpu,
        card,
    })
}

/// A list is done with `chunks` (it was reset after its submissions ran,
/// or dropped): kept for the next list, or freed past [`SPARE_MOST`] and
/// without the pool.
pub(super) fn give_chunks(chunks: Vec<(Chunk, u64)>) {
    if chunks.is_empty() {
        return;
    }
    let mut freed = Vec::new();
    {
        let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        for (chunk, size) in chunks {
            match spare.give(chunk, size, SPARE_MOST) {
                None => {
                    ALIVE[3].fetch_add(1, Ordering::Relaxed);
                    ALIVE[4].fetch_add(size, Ordering::Relaxed);
                }
                Some(chunk) => {
                    ALIVE[1].fetch_sub(1, Ordering::Relaxed);
                    ALIVE[2].fetch_sub(size, Ordering::Relaxed);
                    freed.push(chunk);
                }
            }
        }
    }
    // Freed outside the lock.
    drop(freed);
}

/// `LNX_SCRATCH_TRIM` (on unless `0`): scratch chunks no list wanted for
/// [`TRIM_EVERY`] go. A burst's stay in the card's memory for the run else.
/// Called often by a worker of ours (`crate::copyslab`), never on a frame's
/// thread.
pub(crate) fn trim_scratch() {
    const TRIM_EVERY: std::time::Duration = std::time::Duration::from_secs(20);
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let on = *ON.get_or_init(|| {
        let on = !std::env::var("LNX_SCRATCH_TRIM").is_ok_and(|v| v.trim() == "0");
        tracing::info!(on, "list scratch: chunks nobody wanted for 20 s go (LNX_SCRATCH_TRIM)");
        on
    });
    if !on {
        return;
    }
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.get_or_insert_with(std::time::Instant::now).elapsed() < TRIM_EVERY {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let gone = SPARE.lock().unwrap_or_else(|e| e.into_inner()).idle();
    if gone.is_empty() {
        return;
    }
    let bytes: u64 = gone.iter().map(|g| g.1).sum();
    let n = gone.len() as u64;
    ALIVE[1].fetch_sub(n, Ordering::Relaxed);
    ALIVE[2].fetch_sub(bytes, Ordering::Relaxed);
    ALIVE[3].fetch_sub(n, Ordering::Relaxed);
    ALIVE[4].fetch_sub(bytes, Ordering::Relaxed);
    tracing::debug!(chunks = n, mb = bytes >> 20, kept_mb = ALIVE[4].load(Ordering::Relaxed) >> 20, "list scratch: idle chunks let go");
    drop(gone);
}

#[cfg(test)]
mod spare_tests {
    use super::{IDLE_LEFT, Spare};

    fn kept(sizes: &[u64]) -> Spare<usize> {
        let mut s = Spare::new();
        for (i, &size) in sizes.iter().enumerate() {
            assert!(s.give(i, size, u64::MAX).is_none());
        }
        // What was kept in this window counts from the next.
        s.idle();
        s
    }

    #[test]
    fn what_nobody_wanted_goes_the_longest_kept_first() {
        let mut s = kept(&[4; 10]);
        // Three were in use at once.
        let used: Vec<usize> = (0..3).map(|_| s.take(4).unwrap()).collect();
        assert_eq!(used, [9, 8, 7]);
        for u in used {
            s.give(u, 4, u64::MAX);
        }
        let gone: Vec<usize> = s.idle().into_iter().map(|g| g.0).collect();
        assert_eq!(gone, (0..7 - IDLE_LEFT).collect::<Vec<_>>());
        assert_eq!(s.bytes, 4 * (3 + IDLE_LEFT) as u64);
    }

    #[test]
    fn what_came_in_since_is_not_idle_yet() {
        let mut s: Spare<usize> = Spare::new();
        for i in 0..10 {
            s.give(i, 4, u64::MAX);
        }
        assert!(s.idle().is_empty());
        assert_eq!(s.idle().len(), 10 - IDLE_LEFT);
    }

    #[test]
    fn each_size_is_counted_apart() {
        let mut s = kept(&[4, 1, 4, 1, 4, 1, 4, 1]);
        for _ in 0..4 {
            let one = s.take(1).unwrap();
            s.give(one, 1, u64::MAX);
        }
        let all: Vec<usize> = (0..4).map(|_| s.take(4).unwrap()).collect();
        for a in all {
            s.give(a, 4, u64::MAX);
        }
        let gone = s.idle();
        assert!(gone.iter().all(|g| g.1 == 1), "every one of size 4 was wanted");
        assert_eq!(gone.len(), 3 - IDLE_LEFT);
    }
}
