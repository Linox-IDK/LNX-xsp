//! This process's own memory, read and written without a fault where a part of it is not there; the game's hash of a name; and a call of one of the
//! handlers its scripts call.

pub(crate) mod mem {
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn ReadProcessMemory(
            process: isize,
            address: usize,
            buffer: *mut u8,
            size: usize,
            read: *mut usize,
        ) -> i32;
        fn WriteProcessMemory(
            process: isize,
            address: usize,
            buffer: *const u8,
            size: usize,
            written: *mut usize,
        ) -> i32;
    }

    /// Fills `out` from `address`; false when any part is not readable.
    pub fn read(address: usize, out: &mut [u8]) -> bool {
        let mut got = 0usize;
        // SAFETY: a read of the own process into a buffer of `out.len()` bytes.
        let ok = unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                address,
                out.as_mut_ptr(),
                out.len(),
                &mut got,
            )
        };
        ok != 0 && got == out.len()
    }

    pub fn read_vec(address: usize, len: usize) -> Option<Vec<u8>> {
        let mut data = vec![0u8; len];
        read(address, &mut data).then_some(data)
    }

    pub fn read_u32(address: usize) -> Option<u32> {
        let mut b = [0u8; 4];
        read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    pub fn read_u64(address: usize) -> Option<u64> {
        let mut b = [0u8; 8];
        read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    /// Writes `data` at `address`; false when any part is not writable.
    pub fn write(address: usize, data: &[u8]) -> bool {
        let mut put = 0usize;
        // SAFETY: a write into the own process from a buffer of `data.len()` bytes.
        let ok = unsafe {
            WriteProcessMemory(
                GetCurrentProcess(),
                address,
                data.as_ptr(),
                data.len(),
                &mut put,
            )
        };
        ok != 0 && put == data.len()
    }
}

/// Jenkins one-at-a-time of the lower-cased name: the title's hash of names (its weather types').
pub fn joaat(name: &str) -> u32 {
    let mut h = 0u32;
    for c in name.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// The most argument slots a native call passes.
const NATIVE_SLOTS: usize = 32;

/// A native's call context as its handler reads it: the argument slots, where the results go, and the
/// argument count (a negative one sends the handler down its error block); room after it for fields some handlers
/// may use. After kylepelham/El1xr's `modmenu/natives.rs` (GPL-3.0).
#[repr(C)]
struct CallContext {
    args: *mut u64,
    ret: *mut u64,
    count: i32,
    rest: [u32; 23],
}

/// Argument or result slots, 16-byte aligned: a vector is four packed floats in two slots, which a handler may move
/// with aligned loads and stores.
#[repr(C, align(16))]
struct Slots([u64; NATIVE_SLOTS]);

/// Calls the native handler at `entry` with `args` (at most [`NATIVE_SLOTS`]); its first four result slots.
///
/// # Safety
/// `entry` is a native handler of the title, called on a title thread with the arguments that
/// native takes.
pub unsafe fn call_native(entry: usize, args: &[u64]) -> [u64; 4] {
    let mut slots = Slots([0; NATIVE_SLOTS]);
    let n = args.len().min(NATIVE_SLOTS);
    slots.0[..n].copy_from_slice(&args[..n]);
    let mut ret = Slots([0; NATIVE_SLOTS]);
    let mut context = CallContext {
        args: slots.0.as_mut_ptr(),
        ret: ret.0.as_mut_ptr(),
        count: n as i32,
        rest: [0; 23],
    };
    // SAFETY: the caller's contract: a handler, which takes one call context.
    let handler: unsafe extern "win64" fn(*mut CallContext) = unsafe { std::mem::transmute(entry) };
    // SAFETY: as above; the context and its slots live through the call.
    unsafe { handler(&mut context) };
    [ret.0[0], ret.0[1], ret.0[2], ret.0[3]]
}
