//! Rules for single programs, keyed by hash: what the general forms cannot give a program, and
//! what in its console code justifies the exception. The title is never updated, so a program's
//! code never changes and a rule here is for good. A rule belongs here when only that program
//! needs it; what many programs need is a rule of the translation itself.
//!
//! Three kinds of rule, each with the key available where it is consulted:
//!
//! - Replaced code ([`CODE`]): a stretch of the program's GFX10 code is swapped for other
//!   GFX10 code before the program is decoded (a program may have several such stretches),
//!   on a host of 32-lane waves or on every host as the rule says ([`replace_code`],
//!   consulted from [`crate::native::NativeProgram::patched_code`], which every translation
//!   path builds its IR from). What follows – IR, structurisation, lowering – then treats the
//!   program like any other. The key is the length and FNV-1a of the code, the only bytes
//!   that path holds.
//! - Lowering rules ([`Rules`], [`TABLE`]): what the lowering does differently for the
//!   program ([`rules`], entered in `emit` for every form tried). The key is the first 8
//!   bytes of the BLAKE3 hash of the container's `DXIL` part (the console code and its stage
//!   data): the 16 hex digits whose first 8 the `translate` tool prints as `~code` beside a
//!   container's `#hash`.
//!
//! - Rules by the program's own hash ([`Rule`], [`WHOLE`], [`IDLE_LDS_READS`], and the
//!   lowering lists [`ALIKE`], [`HALF_WAVE_LDS`], [`BATCHED_LANE_READS`], [`COUNTED_VIEWS`],
//!   [`CHOSEN_SAMPLERS`], [`OWN_BARRIERS`], [`ORDERED_VIEWS`], [`EXCHANGED_ADDS`],
//!   [`STRIPPED_GONE`]): a
//!   form chosen for the program in `emit`, or a lowering detail ([`rule`], [`idle_lds_reads`],
//!   [`lowering`], [`stripped_gone`]: the lists' analyses are general, the lists say for which
//!   programs they are on). The key is the hash a program is known by ([`hash`]): the first 16 hex digits of the BLAKE3 of
//!   its container, which the saved shaders, the logs and the crash reports name it with.
//!
//! Containers that differ only around the code share either of the first two keys, so such a
//! rule holds for each of them; a rule of the third kind is for the one container.

use crate::dxbc::{Container, FourCC};
use crate::ir::Reg;

/// A stretch of one program's code replaced by other code.
pub(crate) struct Code {
    /// The key: the length in bytes and the FNV-1a (64-bit) of the program's GFX10 code as
    /// stored, which is what is replaced. (Containers that differ only around the code share a
    /// rule.)
    pub len: usize,
    pub fnv: u64,
    /// The bytes replaced, `from..to`: `words`, then `s_nop` up to `to`.
    pub from: usize,
    pub to: usize,
    pub words: &'static [u32],
    /// Whether the rule holds on every host, or only on one of 32-lane waves (code that has
    /// no form there; a host with the console's waves runs the title's code as it is).
    pub every_host: bool,
}

/// The table.
pub(crate) const CODE: &[Code] = include!("by_hash/code.rs");

/// LDS a program takes that its console header does not give it: what a [`CODE`] entry of the
/// same program needs beyond the console's allocation. The key is the [`CODE`] one (the length
/// and FNV-1a of the code as stored), so the size goes with the code that needs it.
const LDS_BYTES: &[(usize, u64, u32)] = &[
    // CS_TemporalResolve2_Opaque_FrameStatistics: the 192-entry cache of its [`CODE`] entries
    // (12-byte entries at 4..2308, 4-byte ones at 2308..3076, the counter at 0).
    (8512, 0x425f_4f8e_ab8c_7578, 3584),
    // CS_TemporalResolve1_Alpha: the same cache in its [`CODE`] entries.
    (9728, 0x4a91_3b36_d8c4_f41d, 3584),
];

/// The LDS bytes [`LDS_BYTES`] gives the program whose GFX10 code as stored is `code`, if any
/// (with its [`CODE`] entries applied on this host, every one of which this program's are).
pub(crate) fn lds_bytes(code: &[u8]) -> Option<u32> {
    let (len, fnv) = (code.len(), code_key(code));
    LDS_BYTES.iter().find(|e| e.0 == len && e.1 == fnv).map(|e| e.2)
}

/// The replacement of CS_DefragHeap_ComputeRelocations' scan (0xcc..0x5dc), for the two builds
/// of the program in [`CODE`]: see the comment of the first.
const DEFRAG_SCAN: &[u32] = include!("by_hash/defrag_scan.rs");

const S_NOP: u32 = 0xBF80_0000;

/// `LARP_NO_VIGNETTE=1`: entries of [`CODE`]'s kind that leave out the title's vignette (the
/// darkening toward the screen's edges); see the file. Off, they apply to no program, so no
/// translation and no cache key changes ([`rules_for`] digests what [`code_rules`] gives).
/// Ported from the newer public source tree (GPL-3.0-or-later), its `by_hash/no_vignette.rs`.
const NO_VIGNETTE: &[Code] = include!("by_hash/no_vignette.rs");

/// The programs of [`NO_VIGNETTE`], in its order: (name, the hash the program is known by), for
/// the run's line ([`no_vignette_summary`]).
const NO_VIGNETTE_NAMES: [(&str, &str); 12] = [
    ("PS_Composite", "7c649c422f6208e4"),
    ("PS_CompositeDM", "bfd618d6a92d6fbd"),
    ("PS_CompositeNMB", "6318f669e4f17d65"),
    ("PS_CompositeNMBDM", "04162eaed327d750"),
    ("PS_CompositeNoise", "21da915f3071c7a5"),
    ("PS_CompositeNoiseDM", "0d516ef9c316e80e"),
    ("PS_CompositeNMBNoise", "5970ee6dbc47ec61"),
    ("PS_CompositeNMBNoiseDM", "edc1d860ca8cdb6f"),
    ("PS_CompositeMaskedLUTs", "be9c4e3519c1360a"),
    ("PS_CompositeDMMaskedLUTs", "7e423c68e6346a24"),
    ("PS_CompositeNMBMaskedLUTs", "31d25b75128c30a0"),
    ("PS_CompositeNMBDMMaskedLUTs", "7a5b7c591df68abf"),
];

/// Per [`NO_VIGNETTE`] entry: its program was looked up this run (a cache key or a
/// translation), and its code was patched by a translation this run (not served from the cache).
static NO_VIGNETTE_SEEN: [std::sync::atomic::AtomicBool; 12] =
    [const { std::sync::atomic::AtomicBool::new(false) }; 12];
static NO_VIGNETTE_PATCHED: [std::sync::atomic::AtomicBool; 12] =
    [const { std::sync::atomic::AtomicBool::new(false) }; 12];

/// Whether `LARP_NO_VIGNETTE=1` (part of the shader cache's key, `crate::SWITCHES`).
pub fn no_vignette() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_NO_VIGNETTE").is_some_and(|v| v == "1"))
}

/// Notes `rule` for the run's line when it is a [`NO_VIGNETTE`] entry.
fn note_vignette(rule: &Code, patched: bool) {
    use std::sync::atomic::Ordering;
    if let Some(i) = NO_VIGNETTE.iter().position(|c| std::ptr::eq(c, rule)) {
        NO_VIGNETTE_SEEN[i].store(true, Ordering::Relaxed);
        if patched {
            NO_VIGNETTE_PATCHED[i].store(true, Ordering::Relaxed);
        }
    }
}

/// `LARP_NO_VIGNETTE=1`: which listed composite programs this run met (by name and hash; each
/// "translated" when a translation this run patched it, "cached" when only its key was taken,
/// its kept translation patched by an earlier run), and how many listed ones it never met. None
/// with the switch off.
pub fn no_vignette_summary() -> Option<String> {
    use std::sync::atomic::Ordering;
    if !no_vignette() {
        return None;
    }
    let mut met = Vec::new();
    for (i, (name, hash)) in NO_VIGNETTE_NAMES.iter().enumerate() {
        if NO_VIGNETTE_SEEN[i].load(Ordering::Relaxed) {
            let how = if NO_VIGNETTE_PATCHED[i].load(Ordering::Relaxed) { "translated" } else { "cached" };
            met.push(format!("{name} {hash} ({how})"));
        }
    }
    let never = NO_VIGNETTE.len() - met.len();
    Some(format!(
        "no vignette (LARP_NO_VIGNETTE=1): composite programs matched and patched this run {} of {}: [{}]; listed never seen {never}",
        met.len(),
        NO_VIGNETTE.len(),
        met.join(", ")
    ))
}

/// LNX-xsp, from Whiskey 0.1.1 (larpcity/larp PR #2998, GPL-3.0-or-later): a fog tile
/// program's bounds guard. `LARP_FOG_TILE_BOUNDS=0` turns it off.
const FOG_TILE_BOUNDS: &[Code] = include!("by_hash/fog_tile_bounds.rs");
const FOG_TILE_GUARD: &[u32] = include!("by_hash/fog_tile_guard.rs");

fn fog_tile_bounds() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_FOG_TILE_BOUNDS")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false")))
}

/// `LNX_STEADY_GLASS=1`: the reflections in glass keep more of their past
/// (`by_hash/steady_glass.rs`). An entry of [`CODE`]'s kind; off, it applies to no program.
const STEADY_GLASS: &[Code] = include!("by_hash/steady_glass.rs");

fn steady_glass() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| steady_glass_asked(std::env::var("LNX_STEADY_GLASS").ok().as_deref()))
}

fn steady_glass_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// The rules of [`CODE`] (and, switched on, [`NO_VIGNETTE`] and [`STEADY_GLASS`]) for a program's GFX10 code as
/// stored, on this host, in the table's order: a program may have several, each a stretch of
/// its own.
pub(super) fn code_rules(code: &[u8]) -> impl Iterator<Item = &'static Code> {
    let (len, fnv) = (code.len(), code_key(code));
    let opt_in: &[Code] = if no_vignette() { NO_VIGNETTE } else { &[] };
    let fog: &[Code] = if fog_tile_bounds() { FOG_TILE_BOUNDS } else { &[] };
    let glass: &[Code] = if steady_glass() { STEADY_GLASS } else { &[] };
    CODE.iter()
        .chain(opt_in)
        .chain(fog)
        .chain(glass)
        .filter(|r| r.every_host || super::host_uses_wave32())
        .filter(move |r| r.len == len && r.fnv == fnv)
}

/// `code` (a program's GFX10 code as stored) with what [`CODE`] replaces in that program on
/// this host.
pub(crate) fn replace_code(code: &mut [u8]) {
    let rules: Vec<&Code> = code_rules(code).collect();
    for rule in rules {
        note_vignette(rule, true);
        let words = rule.words.iter().copied().chain(std::iter::repeat(S_NOP));
        for (at, word) in (rule.from..rule.to).step_by(4).zip(words) {
            code[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
    }
}

/// The FNV-1a (64-bit) of a program's code as stored: with the code's length, the key of a
/// [`Code`] rule.
pub fn code_key(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// What is overridden for one program. The default overrides nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Rules {
    /// `ds_swizzle_b32` gives 0 for a source lane outside EXEC, as the ISA has it (the
    /// instruction reads `thread_valid[j] ? data[j] : 0`), where every lane of the wave walks
    /// the code and EXEC is each lane's guard. Without the rule a swizzle reads whatever the
    /// source lane's register holds.
    pub swizzle_exec: bool,
    /// Registers whose values coming into a join over one of its edges the console never
    /// reads ([`Unread`]): the lowering takes those edges for dead (`Lower::live_edges`), so a
    /// value without a host form there stops nothing. The entry's comment says why no lane
    /// that comes that way reads them.
    pub unread: &'static [Unread],
}

/// Registers no lane carries to a read over one edge into a join: the join's and the
/// predecessor's block, each by the offset of its first instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unread {
    pub join: usize,
    pub from: usize,
    pub regs: &'static [Reg],
}

/// (code hash, the saved container and the program's name, what is overridden).
const TABLE: &[(u64, &str, Rules)] = include!("by_hash/rules.rs");

/// The key of the program in `c`: see the module notes. None without a `DXIL` part.
fn key(c: &Container) -> Option<u64> {
    let code = c.part(FourCC::DXIL)?.data;
    let hash = blake3::hash(code);
    let mut first = [0u8; 8];
    first.copy_from_slice(&hash.as_bytes()[..8]);
    Some(u64::from_be_bytes(first))
}

/// The rules of the program in `c`.
pub(super) fn rules(c: &Container) -> Rules {
    let Some(key) = key(c) else {
        return Rules::default();
    };
    let Some(row) = TABLE.iter().find(|row| row.0 == key) else {
        return Rules::default();
    };
    row.2
}

thread_local! {
    /// The rules of the program being emitted on this thread ([`enter`]).
    static CURRENT: std::cell::Cell<Rules> =
        const { std::cell::Cell::new(Rules { swizzle_exec: false, unread: &[] }) };
}

/// Restores the rules that held before [`enter`] when dropped.
pub(super) struct Entered(Rules);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

/// Makes `rules` the current ones on this thread until the result is dropped: the lowering
/// reads them ([`current`]) for every form of the program it tries.
pub(super) fn enter(rules: Rules) -> Entered {
    Entered(CURRENT.replace(rules))
}

/// The rules of the program being emitted on this thread; none outside [`enter`].
pub(super) fn current() -> Rules {
    CURRENT.get()
}

thread_local! {
    /// The hash of the program being emitted on this thread ([`enter_hash`]).
    static HASH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Restores the hash that held before [`enter_hash`] when dropped.
pub(super) struct EnteredHash(u64);

impl Drop for EnteredHash {
    fn drop(&mut self) {
        HASH.set(self.0);
    }
}

/// Makes `hash` ([`hash`]) the current program's on this thread until the result is dropped.
pub(super) fn enter_hash(hash: u64) -> EnteredHash {
    EnteredHash(HASH.replace(hash))
}

/// The hash of the program being emitted on this thread; 0 outside [`enter_hash`].
pub(super) fn current_hash() -> u64 {
    HASH.get()
}

/// What is done differently for a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: the program as it is, with the per-lane branches around its cross-lane
    /// code taken by the whole console wave (`widen` in the parent module) and the two host
    /// waves exchanging through group memory – before the forms that leave skips out and
    /// before any approximate form. For a program whose wave is its unit of work (a tile, a probe):
    /// each half-wave on its own would compute half-tile results.
    WaveWide,
    /// A console wave64 compute program on a host of 32-lane waves: before any other form
    /// for such a host, the program as the console runs it with every thread carrying two
    /// console lanes (`lane_pairs` in the parent module). A host wave then is a whole console
    /// wave and gives the wave-wide values itself: no group barrier, no group memory but the
    /// dword the host waves count themselves with. The entry's comment names the wave-wide
    /// values and why each half-wave's own would be wrong.
    LanePairs,
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: before any approximate form, the program as the console runs it. The
    /// per-lane branches around its wave-wide values are taken by the whole console wave
    /// (`widen` in the parent module, on the program with every skip left in), and the two
    /// host waves exchange those values through group memory. The entry's comment names the
    /// wave-wide values and why each half-wave's own would be wrong.
    ///
    /// Unlike [`Rule::WaveWide`] it is tried after the exact forms, with the resources
    /// (waterfall proofs) tracked on the per-lane form of the program and with the lowering's
    /// rules for console branches (`lower::with_console_branches`: lane loops kept whole in
    /// their regions, values made of scalars read without an exchange).
    ConsoleBranches,
    /// A console wave64 compute program whose thread group is one console wave, on a host of
    /// 32-lane waves: the program as it is, with the per-lane branches around its cross-lane
    /// code taken by the whole console wave (`widen` in the parent module) and the two host
    /// waves exchanging through group memory – before the forms that leave skips out and
    /// before any approximate form – and its first-lane reads of values made of scalars alone
    /// given as what each thread's scalars make (`lower::with_made`, `made`), with no
    /// exchange. For a program whose wave is its unit of work: each half-wave on its own would
    /// compute half-wave results.
    ///
    /// Not `emit`'s own wave-wide form, which starts from the program with its skips left
    /// out: there a wave with no lane in EXEC walks into loops the console never enters with
    /// EXEC empty, and a loop left by a VCC test (`s_cbranch_vccz` back while no lane's compare
    /// holds) never ends, since no lane's compare can hold. It runs to the iteration limit
    /// with every group barrier inside it, which is what stood on the card in four runs
    /// (`ptfx_CS_lightAtlas_Sprite`, 0x3898..0x612c, entered with the skip at 0x377c gone).
    WaveWideMade,
    /// A console wave64 compute program on a host of 32-lane waves whose only wave-wide values
    /// are the allocation idiom's (`lower::wave_local` proves it, or the rule does nothing):
    /// before any other form, each host wave as a wave of its own (`lower::with_local_waves`).
    /// Each host wave counts its own lanes and reserves its own slots with its own atomic add:
    /// no group barrier and no group memory but the dword the host waves count themselves with.
    /// For a program whose first form translates, with the two host waves exchanging lane masks
    /// and the reservation's base through group memory, and loses one host wave's slots on a
    /// host: the entry's comment says what was seen.
    LocalWaves,
}

const WHOLE: &[(u64, Rule)] = include!("by_hash/whole.rs");

/// GIMZZY: `LARP_TILED_SHADOWS=pairs` (off unless set): ten tiled shadow programs of MiscCB's kind
/// (`CS_ShadowRenderTiledMisc*`, `...MiscHair*` and `...CascadesAlpha*`: two or four console waves to
/// a group, no LDS, no `s_barrier`, no code that moves values between lanes) as lane pairs
/// ([`Rule::LanePairs`]) instead of their stripped form. Port of larpcity/larp #2586 (d052297,
/// GPL-3.0): there the stripped form stood as 16 x 16-pixel stair steps where their tiles meet the
/// others' (an arm against a deck, the edge of a head) on 32-lane NVIDIA, gone in lane pairs. GIMZZY
/// took the tiled shadows off lane pairs for dark blocks on foliage and clothes (`stripped_gone.rs`),
/// so this is a switch to compare. The six cascade programs keep their form. All ten stay in
/// `STRIPPED_GONE`: should lane pairs refuse one, its stripped form is taken. A program's cache key
/// takes its rule ([`rules_for`]): switching re-translates these ten alone.
const TILED_PAIRS: &[u64] = &[
    0x65de113e23fa4fdd, // CS_ShadowRenderTiledMisc
    0x466ec41d3f9d24c0, // CS_ShadowRenderTiledMiscPPPC
    0x56f3bf2d9388e5a7, // CS_ShadowRenderTiledMiscCBPPPC
    0x31d703207b51549a, // CS_ShadowRenderTiledMiscAlpha
    0x240cb516c1af0bc3, // CS_ShadowRenderTiledMiscHair
    0x1d44a723bdebbf27, // CS_ShadowRenderTiledMiscHairAlpha
    0xb4b0427232707598, // CS_ShadowRenderTiledMiscHairPPPC
    0xabd7a22106898c66, // CS_ShadowRenderTiledMiscHairAlphaPPPC
    0xab5455fc6abb804f, // CS_ShadowRenderTiledCascadesAlpha
    0xd7db57731ada919b, // CS_ShadowRenderTiledCascadesAlphaPPPC
];

/// Whether `LARP_TILED_SHADOWS=pairs` ([`TILED_PAIRS`]).
pub fn tiled_shadow_pairs() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_TILED_SHADOWS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("pairs")))
}

/// Programs whose LDS reads stay inside the group's memory in the lanes outside EXEC
/// (`lower::with_idle_lds_reads`). Each of them runs on a host of 32-lane waves in a form that
/// leaves skips or early-outs out, so that every lane walks to the group barriers its LDS
/// accesses need; the lanes the console keeps out of a region then stand at its `ds_read`s
/// with whatever their address registers last held (the places of each program with its
/// entries).
// The same holds for every program that reads LDS under a guard; the rule is by hash only so
// that the other programs' translations stay as they are.
const IDLE_LDS_READS: &[u64] = include!("by_hash/idle_lds_reads.rs");

/// Whether the program in `c` is one of [`IDLE_LDS_READS`].
pub(super) fn idle_lds_reads(c: &Container) -> bool {
    idle_lds_reads_of(hash(c))
}

fn idle_lds_reads_of(h: u64) -> bool {
    IDLE_LDS_READS.contains(&h)
}

/// Programs that are one console wave per group and keep wave-uniform data in VGPRs: the
/// lowering asks [`super::alike`] what every lane of the console wave holds alike and which
/// blocks the wave reaches together, instead of the plainer `lower::lane_uniform` and
/// `lower::all_lane_blocks`. A first-lane read of a value alike in every lane is then the
/// lane's own value (no exchange), and a branch on such values is one the wave takes
/// together (the two host waves can meet behind it).
const ALIKE: &[u64] = include!("by_hash/alike.rs");

/// Programs whose LDS is read and written in one lane-branch region that only lanes of one
/// half of the console wave enter (`lower::lds_meetings` with the lane's number): one host wave
/// holds all of them, and the halves meet before and after the region.
const HALF_WAVE_LDS: &[u64] = include!("by_hash/half_wave_lds.rs");

/// Programs whose lane reads (`v_readlane_b32` at a lane of the other host wave, in a block
/// every lane runs) that stand together in one block share their two group barriers, one LDS
/// dword each (`Lower::lane_reads`).
const BATCHED_LANE_READS: &[u64] = include!("by_hash/batched_lane_reads.rs");

/// Programs that load a 4-dword buffer view from their table only to read its record count
/// (dword 2) as a number, and use the view for nothing else (`Lower::descriptor_data`): the
/// count is the host view's size over the stride of the program's used-resource entry, as for
/// a view an instruction uses.
const COUNTED_VIEWS: &[u64] = include!("by_hash/counted_views.rs");

/// Programs whose immediate sampler is one of two constants by the branch the wave took
/// (`Lower::chosen_samplers`): each constant gets a static sampler of its own, the sample is made
/// with each at the same place and coordinates, and each channel is taken from the sample of the
/// edge the wave came into the join by. The host has no sampler handle that control flow picks
/// (neither a phi nor a select of handles), so the program does not translate otherwise. What
/// the console code does, and the places of each program: with the entries.
const CHOSEN_SAMPLERS: &[u64] = include!("by_hash/chosen_samplers.rs");

/// Programs of several console waves per group, on a host of 32-lane waves, whose LDS needs no
/// barrier beyond the console's own when each host wave runs as a wave of its own (local waves,
/// `lower::with_local_waves`): between two of the console's `s_barrier`s, every LDS dword that
/// one lane writes and another lane reads is touched only by atomics, or by one lane alone. The
/// two host waves of a console wave then keep every order the program relies on without the
/// group barriers a console wave split in two otherwise gets before its LDS accesses
/// (`lower::lds_meetings`), and the wave-wide values are the allocation idiom's, whose
/// reservation may be an atomic add on a counter in LDS (`lower::wave_local`), shared by the
/// whole group as a buffer counter is by every group. These programs' local waves reserve no
/// exchange dwords. (The host waves' own count, `wave_base`, keeps its barrier in the prologue.)
///
/// The number is the LDS the program's own arrays take, in dwords (the console allocates in
/// 512-byte steps): the dword the host waves count themselves with (`wave_base`) goes after it,
/// inside the 32 KiB a host group may have. Every form of the program gets its LDS cut to that
/// number, so the program must not reach past it: say in the entry what bounds its addresses.
const OWN_BARRIERS: &[(u64, u32)] = include!("by_hash/own_barriers.rs");

/// Pixel programs whose unordered views are all rasterizer ordered on the console (its
/// primitive-ordered section, which waits for the earlier overlapping waves before it reads
/// and writes them): every UAV handle of the program is declared rasterizer ordered
/// (`Shader::heap_handle`). What in the console code shows which views the section orders:
/// with the entries.
const ORDERED_VIEWS: &[u64] = include!("by_hash/ordered_views.rs");

/// Compute programs whose LDS atomic adds (`ds_add_u32`, `ds_add_rtn_u32`) are emitted as a
/// compare-exchange loop on the dword (`lower::Lower::lds_exchanged_add`) instead of an
/// `atomicrmw add`: the same value stored, the same old value returned, for a host driver that
/// refuses the pipeline of the program with the atomic add. What the program adds and what
/// the driver refuses: with the entries.
const EXCHANGED_ADDS: &[u64] = include!("by_hash/exchanged_adds.rs");

/// Programs whose point samples through a rounding immediate sampler move up by half the
/// console's grid step (`lower`, `point_rounds`; from larpcity/larp PR 4426).
const ROUNDED_POINT_SAMPLES: &[u64] = include!("by_hash/rounded_point_samples.rs");

/// The lowering details switched on for one program. The default switches nothing on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Lowering {
    /// [`ALIKE`].
    pub alike: bool,
    /// [`HALF_WAVE_LDS`].
    pub halves: bool,
    /// [`BATCHED_LANE_READS`].
    pub batch: bool,
    /// [`COUNTED_VIEWS`].
    pub counted: bool,
    /// [`CHOSEN_SAMPLERS`].
    pub chosen_samplers: bool,
    /// [`OWN_BARRIERS`]: the dwords of LDS the program's own arrays take.
    pub own_barriers: Option<u32>,
    /// [`ORDERED_VIEWS`].
    pub ordered_views: bool,
    /// [`EXCHANGED_ADDS`].
    pub exchanged_adds: bool,
    /// [`ROUNDED_POINT_SAMPLES`].
    pub rounded_points: bool,
    /// Table view containing a scalar unsigned UAV: user-data index and table dword.
    pub uint_buffer: Option<(u8, u32)>,
}

/// The lowering details of the program in `c`.
pub(super) fn lowering(c: &Container) -> Lowering {
    lowering_of(hash(c))
}

fn lowering_of(h: u64) -> Lowering {
    Lowering {
        alike: ALIKE.contains(&h),
        halves: HALF_WAVE_LDS.contains(&h),
        batch: BATCHED_LANE_READS.contains(&h),
        counted: COUNTED_VIEWS.contains(&h),
        chosen_samplers: CHOSEN_SAMPLERS.contains(&h),
        own_barriers: OWN_BARRIERS.iter().find(|e| e.0 == h).map(|e| e.1),
        ordered_views: ORDERED_VIEWS.contains(&h),
        exchanged_adds: EXCHANGED_ADDS.contains(&h),
        rounded_points: ROUNDED_POINT_SAMPLES.contains(&h),
        // The shadow and raster classifiers access packed tile flags through R32_UINT.
        uint_buffer: matches!(h, 0x9991e29feaa26e3e | 0x67353810417f6c19 | 0x4e9b58cc637d9272)
            .then_some((4, 480)),
    }
}

thread_local! {
    /// The lowering details of the program being emitted on this thread ([`enter_lowering`]).
    static LOWERING: std::cell::Cell<Lowering> =
        const { std::cell::Cell::new(Lowering {
            alike: false,
            halves: false,
            batch: false,
            counted: false,
            chosen_samplers: false,
            own_barriers: None,
            ordered_views: false,
            exchanged_adds: false,
            rounded_points: false,
            uint_buffer: None,
        }) };
}

/// Restores the details that held before [`enter_lowering`] when dropped.
pub(super) struct EnteredLowering(Lowering);

impl Drop for EnteredLowering {
    fn drop(&mut self) {
        LOWERING.set(self.0);
    }
}

/// Makes `l` the current details on this thread until the result is dropped: the lowering
/// reads them ([`current_lowering`]) for every form of the program it tries.
pub(super) fn enter_lowering(l: Lowering) -> EnteredLowering {
    EnteredLowering(LOWERING.replace(l))
}

/// The lowering details of the program being emitted on this thread; none outside
/// [`enter_lowering`].
pub(super) fn current_lowering() -> Lowering {
    LOWERING.get()
}

/// Programs whose stripped forms (`ir::without_early_outs`, `ir::without_skips`, alone or under
/// the wave-wide branches) keep each `s_cbranch_execz` they leave out as a mark, and keep a wave
/// that has no lane left there from what the console does not run behind it (`ir::gone_on`,
/// `lower::Lower::gone`): at an early-out it ends; behind a skip it loads and stores nothing and
/// leaves every loop at its next test. What in the console code asks for it: with the entries.
///
/// Keyed by hash so that no other program reaches the code: CS_ClusterLightsWorldSpace
/// (d3e5b737ea7cc150), whose APPROXIMATE local-waves form also leaves early-outs out, chose
/// another form with it and stays as it was.
pub(super) const STRIPPED_GONE: &[u64] = include!("by_hash/stripped_gone.rs");

/// Clean-up passes held to these bits for these programs (`by_hash/opt_passes.rs`).
const OPT_PASSES: &[(u64, u32)] = include!("by_hash/opt_passes.rs");

/// The clean-up passes [`OPT_PASSES`] holds the program with hash `h` to, if any.
pub(super) fn opt_passes_of(h: u64) -> Option<u32> {
    OPT_PASSES.iter().find(|e| e.0 == h).map(|e| e.1)
}

/// Programs that make the water's state and read it back the next frame, by their code's key
/// ([`code_key`]; `by_hash/water_sim.rs`).
///
/// With `LARP_LEGACY_MUL=near` a legacy multiply loses the console's `0 x anything = 0` where
/// an infinity reaches it through arithmetic or a texture (`lower::non_finite_makers` says so).
/// In a picture that is a pixel for a frame; here it is stored, read back and spread. In the
/// solver a cell run dry has momentum over a depth of 0, an infinity, times that depth again.
/// These programs keep the rule. They are small, and most run a few times a frame.
const WATER_SIM: &[u64] = include!("by_hash/water_sim.rs");

/// How the [`WATER_SIM`] programs are translated: `LARP_WATER_EXACT`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Water {
    /// As every other program (`0`, and every program not named).
    #[default]
    Plain,
    /// With the exact legacy rule (unset or `1`).
    Exact,
    /// With only the first seven clean-up passes too (`2`): to tell a fault of the translation
    /// from one of the data.
    Bare,
}

fn parse_water(value: Option<&str>) -> Water {
    match value.map(str::trim) {
        Some("0") => Water::Plain,
        Some("2") => Water::Bare,
        _ => Water::Exact,
    }
}

/// What applies to the program with this code (as stored).
fn water_of(code: &[u8]) -> Water {
    static MODE: std::sync::OnceLock<Water> = std::sync::OnceLock::new();
    let mode = *MODE.get_or_init(|| parse_water(std::env::var("LARP_WATER_EXACT").ok().as_deref()));
    if mode != Water::Plain && WATER_SIM.contains(&code_key(code)) { mode } else { Water::Plain }
}

thread_local! {
    /// [`water_of`] the program being emitted on this thread ([`enter_water`]).
    static WATER: std::cell::Cell<Water> = const { std::cell::Cell::new(Water::Plain) };
}

/// Restores what held before [`enter_water`] when dropped.
pub(super) struct EnteredWater(Water);

impl Drop for EnteredWater {
    fn drop(&mut self) {
        WATER.set(self.0);
    }
}

/// Makes the program with this code the current one on this thread until the result is dropped.
pub(super) fn enter_water(code: &[u8]) -> EnteredWater {
    EnteredWater(WATER.replace(water_of(code)))
}

/// What applies to the program being emitted on this thread.
pub(super) fn current_water() -> Water {
    WATER.get()
}

/// Programs that multiply by zeros and infinities they did not make themselves: they read them
/// from a texture or a buffer (an empty reflection's weight, an HDR value past the format's
/// range). `LARP_LEGACY_MUL=near` keeps the console's rule (zero times anything is zero) only
/// for an infinity the program itself makes, so in these it lets a NaN through, and a filter
/// that adds up its neighbours and its last frame spreads one to a patch. By hash ([`hash`]).
const LOADED_INFINITIES: &[u64] = include!("by_hash/loaded_infinities.rs");

fn loaded_infinities_of(h: u64, on: bool) -> bool {
    on && LOADED_INFINITIES.binary_search(&h).is_ok()
}

/// Whether the program being emitted is held to the exact rule ([`LOADED_INFINITIES`]).
pub(super) fn current_loaded_infinities() -> bool {
    loaded_infinities_of(current_hash(), reflect_exact())
}

/// `LARP_REFLECT_EXACT` (default on; `0` leaves [`LOADED_INFINITIES`] to `LARP_LEGACY_MUL`), read
/// once.
fn reflect_exact() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_REFLECT_EXACT").ok().is_none_or(|v| v.trim() != "0"))
}

/// Whether the program in `c` is one of [`STRIPPED_GONE`].
pub(super) fn stripped_gone(c: &Container) -> bool {
    stripped_gone_of(hash(c))
}

fn stripped_gone_of(h: u64) -> bool {
    STRIPPED_GONE.contains(&h)
}

/// The tiled shadow programs of [`STRIPPED_GONE`] that the stall guard's cautious test (a
/// region that reads lanes and has a loop) kept from their exact form: each fell to local
/// waves, every half-wave with its own wave-wide values, and drew flat dark 32 px tiles into the
/// lit image when the camera moved. Every loop in the regions it kept ends on a scalar count
/// whatever the lanes hold: four passes (s33 from 4 to 12 by 4), a cascade's records (at most
/// (511 + 31) / 32 = 16, from `s_bfe_u32` of a 9-bit field) and the set bits of a 32-bit mask
/// (at most 32, one taken out each pass). Their stall guard keeps only its first test.
const COUNTED_LOOPS: [u64; 9] = [
    0xbe6ce5d849d51127, // CS_ShadowRenderTiledCascadesCB
    0x922e1d0ee1e19a85, // CS_ShadowRenderTiledCascadesAlphaCB
    0xce79e9eba7ae0348, // CS_ShadowRenderTiledCascadesPPPC
    0x20b78ee12ecdb57d, // CS_ShadowRenderTiledCascadesCBPPPC
    0xd7db57731ada919b, // CS_ShadowRenderTiledCascadesAlphaPPPC
    0xf133e35efed2a48a, // CS_ShadowRenderTiledCascadesAlphaCBPPPC
    0xfa0bd10a35bfef3c, // CS_ShadowRenderTiledMiscAlphaPPPC
    0xb4b0427232707598, // CS_ShadowRenderTiledMiscHairPPPC
    0xabd7a22106898c66, // CS_ShadowRenderTiledMiscHairAlphaPPPC
];

/// Whether the program in `c` is one of [`COUNTED_LOOPS`].
pub(super) fn counted_loops(c: &Container) -> bool {
    COUNTED_LOOPS.contains(&hash(c))
}

/// The hash `c` is known by, as a number (its 16 hex digits).
pub(super) fn hash(c: &Container) -> u64 {
    let h = blake3::hash(c.raw);
    u64::from_be_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"))
}

/// The rule for the program in `c`, if it has one.
pub(super) fn rule(c: &Container) -> Option<Rule> {
    rule_of(hash(c))
}

fn rule_of(h: u64) -> Option<Rule> {
    if tiled_shadow_pairs() && TILED_PAIRS.contains(&h) {
        return Some(Rule::LanePairs);
    }
    WHOLE.iter().find(|e| e.0 == h).map(|e| e.1)
}

// LNX: CS_TemporalResolve2_Water, from Vodka 0.7.1 (TibixDev, iceboerg00/larp-amd #720,
// d13781ef): "bright fringes near water at night". The two five-tap fallback searches omit
// the depth-guided taps' ray-ID check, so a missed ray's unwritten radiance (aliased memory:
// colored dots) is taken. These are byte offsets in this exact program.
// `LARP_WATER_RAY_CHECK=0` turns it off.
const WATER_RESOLVE: u64 = 0x9a33_a94e_2820_9a2f;
const WATER_FALLBACK_LOADS: &[usize] = &[
    0x12244, 0x12294, 0x122d0, 0x12314, 0x1236c,
    0x1246c, 0x124bc, 0x124f8, 0x1253c, 0x12594,
];
// (root table slot, dword in the table), as Lower::table_place returns.
const WATER_RADIANCE: (u8, u32) = (1, 13 * 8);
const WATER_RAY_ID: (u8, u32) = (1, 6 * 8);
// The center and all 85 guided neighbors mask bit 29 before accepting radiance.
pub(super) const WATER_REJECT_BIT: u32 = 1 << 29;

fn water_ray_check_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_WATER_RAY_CHECK").map_or(true, |v| v.trim() != "0"))
}

pub(super) fn water_fallback_load(hash: u64, offset: usize) -> bool {
    hash == WATER_RESOLVE && water_ray_check_on() && WATER_FALLBACK_LOADS.contains(&offset)
}

/// The ray ID's place, only if the same table already supplies its texture view.
pub(super) fn water_ray_view(radiance: Option<(u8, u32)>, user_data: u8, used: &[crate::UsedResource]) -> Option<(u8, u32)> {
    (radiance == Some(WATER_RADIANCE)
        && used.iter().any(|u| {
            u.root == crate::RootType::Table
                && u.kind == crate::ResourceType::Srv
                && u.user_data == user_data
                && (u.slot, u.table_offset_dwords) == WATER_RAY_ID
                && u.dwords == 8
        }))
    .then_some(WATER_RAY_ID)
}

fn feed_water_fallback(f: &mut Feed, hash: u64) -> bool {
    if hash != WATER_RESOLVE || !water_ray_check_on() {
        return false;
    }
    f.u64(11);
    f.u32(WATER_REJECT_BIT);
    for (slot, dword) in [WATER_RADIANCE, WATER_RAY_ID] {
        f.u8(slot);
        f.u32(dword);
    }
    f.list(WATER_FALLBACK_LOADS, |f, &offset| f.usize(offset));
    true
}

/// [`rules_for`] of a program no table names.
pub const NO_RULES: [u8; 32] = [0; 32];

/// The rules by hash that apply to the program in `container`, as one digest of their values
/// (not of their source text, so that a comment or the order of a table's entries changes
/// nothing): what each lookup above gives for it, the same lookups [`super::translate`]
/// consults, and the [`super::sites`] entry ([`super::sites::feed`]), each in a canonical
/// encoding behind a tag of its own; [`NO_RULES`] when none applies. The shader cache keys
/// each translation on it (`larp-gpu` `shader_cache`), and the tables' data files
/// (`by_hash/`, `sites/`) are not among the translator's sources ([`crate::sources`]): an
/// entry edited, added or removed changes the key of the programs it applies to and of no
/// other. What an entry's fields mean is this file's and the lowering's code, which are.
pub fn rules_for(container: &[u8]) -> [u8; 32] {
    let Ok(c) = Container::parse(container) else {
        return NO_RULES;
    };
    let h = hash(&c);
    let mut f = Feed(blake3::Hasher::new());
    let mut any = false;
    // [`CODE`], by the code of the program `translate` builds from
    // (`NativeProgram::patched_code`), on this host
    let program = super::translated_program(&c).ok();
    for rule in program.iter().flat_map(|p| code_rules(&p.code)) {
        note_vignette(rule, false);
        let Code { len, fnv, from, to, words, every_host } = rule;
        f.u64(1);
        f.usize(*len);
        f.u64(*fnv);
        f.usize(*from);
        f.usize(*to);
        f.list(words, |f, &w| f.u32(w));
        f.bool(*every_host);
        any = true;
    }
    // [`TABLE`], by the code's key
    let r = rules(&c);
    if r != Rules::default() {
        let Rules { swizzle_exec, unread } = r;
        f.u64(2);
        f.bool(swizzle_exec);
        f.list(unread, |f, u| {
            let Unread { join, from, regs } = u;
            f.usize(*join);
            f.usize(*from);
            f.list(regs, |f, &r| f.reg(r));
        });
        any = true;
    }
    // [`WHOLE`]
    if let Some(rule) = rule_of(h) {
        f.u64(3);
        f.u64(match rule {
            Rule::WaveWide => 0,
            Rule::LanePairs => 1,
            Rule::ConsoleBranches => 2,
            Rule::WaveWideMade => 3,
            Rule::LocalWaves => 4,
        });
        any = true;
    }
    // the lowering lists
    let l = lowering_of(h);
    if l != Lowering::default() {
        let Lowering {
            alike, halves, batch, counted, chosen_samplers, own_barriers, ordered_views, exchanged_adds, rounded_points, uint_buffer,
        } = l;
        f.u64(4);
        for on in [alike, halves, batch, counted, chosen_samplers] {
            f.bool(on);
        }
        match own_barriers {
            None => f.u64(0),
            Some(dwords) => {
                f.u64(1);
                f.u32(dwords);
            }
        }
        f.bool(ordered_views);
        f.bool(exchanged_adds);
        // Only where set, so every other program keeps its cached translation.
        if rounded_points {
            f.u64(9);
        }
        if let Some((user_data, dword)) = uint_buffer {
            f.u64(8);
            f.u64(u64::from(user_data));
            f.u32(dword);
        }
        any = true;
    }
    if idle_lds_reads_of(h) {
        f.u64(5);
        any = true;
    }
    if stripped_gone_of(h) {
        f.u64(6);
        any = true;
    }
    // [`OPT_PASSES`] (tag 8)
    if let Some(passes) = opt_passes_of(h) {
        f.u64(8);
        f.u32(passes);
        any = true;
    }
    // (tag 7)
    any |= super::sites::feed(h, &mut f);
    any |= feed_water_fallback(&mut f, h);
    // [`OPT_PASSES`] (tag 9)
    if let Some(passes) = opt_passes_of(h) {
        f.u64(9);
        f.u32(passes);
        any = true;
    }
    // [`LOADED_INFINITIES`] (tag 13), where it changes something
    if super::legacy_mul_asked() == super::LegacyMul::Near && loaded_infinities_of(h, reflect_exact()) {
        f.u64(13);
        any = true;
    }
    // [`WATER_SIM`] (tag 12), where it changes something
    match program.as_ref().map(|p| water_of(&p.code)).unwrap_or_default() {
        Water::Bare => {
            f.u64(12);
            f.u64(2);
            any = true;
        }
        Water::Exact if super::legacy_mul_asked() != super::LegacyMul::Exact => {
            f.u64(12);
            f.u64(1);
            any = true;
        }
        _ => {}
    }
    if any { *f.0.finalize().as_bytes() } else { NO_RULES }
}

/// The encoding [`rules_for`] digests: every number as 8 bytes little-endian, a list with its
/// length first, a choice by a number of its own.
pub(super) struct Feed(blake3::Hasher);

impl Feed {
    pub(super) fn u64(&mut self, v: u64) {
        self.0.update(&v.to_le_bytes());
    }

    pub(super) fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }

    pub(super) fn u32(&mut self, v: u32) {
        self.u64(u64::from(v));
    }

    pub(super) fn u8(&mut self, v: u8) {
        self.u64(u64::from(v));
    }

    pub(super) fn bool(&mut self, v: bool) {
        self.u64(u64::from(v));
    }

    pub(super) fn reg(&mut self, r: Reg) {
        match r {
            Reg::S(n) => {
                self.u64(0);
                self.u8(n);
            }
            Reg::Scc => self.u64(1),
            Reg::V(n) => {
                self.u64(2);
                self.u8(n);
            }
        }
    }

    pub(super) fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        self.usize(items.len());
        for item in items {
            each(self, item);
        }
    }
}

#[cfg(test)]
mod no_vignette_tests {
    use super::*;

    /// Each [`NO_VIGNETTE`] entry turns one `s_cmp_eq_u32 s11, 0` into `s_cmp_eq_u32 0, 0`, a
    /// compare that always sets SCC, in a program no [`CODE`] entry touches (the newer source
    /// tree's test, ported with the list).
    #[test]
    fn no_vignette_only_makes_the_strength_test_pass() {
        let decode = |w: u32| {
            let code: Vec<u8> = [w, 0xBF81_0000].iter().flat_map(|w| w.to_le_bytes()).collect();
            crate::gfx10::decode(&code).expect("decodes").remove(0)
        };
        let title = decode(0xBF06_800B); // s_cmp_eq_u32 s11, 0
        assert_eq!(title.name(), Some("s_cmp_eq_u32"));
        for (i, r) in NO_VIGNETTE.iter().enumerate() {
            assert_eq!((r.to - r.from, r.words.len()), (4, 1));
            assert_eq!(r.from % 4, 0);
            assert!(r.to <= r.len);
            let ours = decode(r.words[0]);
            assert_eq!((ours.encoding, ours.opcode), (title.encoding, title.opcode));
            assert_eq!(r.words[0] & 0xFFFF, 0x8080, "both operands the inline constant 0");
            assert!(!CODE.iter().any(|c| (c.len, c.fnv) == (r.len, r.fnv)));
            assert!(!NO_VIGNETTE[..i].iter().any(|c| (c.len, c.fnv) == (r.len, r.fnv)));
        }
        assert_eq!(NO_VIGNETTE.len(), NO_VIGNETTE_NAMES.len());
    }

    /// Each program once per table: of a hash [`TABLE`], [`WHOLE`] or [`OWN_BARRIERS`] names
    /// twice only the first entry would be read, and a list that names one twice holds a copy
    /// meant for another program. ([`CODE`] may hold several stretches of one program's code.)
    /// The tables are grouped by program family, not sorted; lookups and [`rules_for`] do not
    /// depend on the order.
    #[test]
    fn tables_name_each_program_once() {
        let tables: [(&str, Vec<u64>); 15] = [
            ("TABLE", TABLE.iter().map(|e| e.0).collect()),
            ("WHOLE", WHOLE.iter().map(|e| e.0).collect()),
            ("OWN_BARRIERS", OWN_BARRIERS.iter().map(|e| e.0).collect()),
            ("IDLE_LDS_READS", IDLE_LDS_READS.to_vec()),
            ("ALIKE", ALIKE.to_vec()),
            ("HALF_WAVE_LDS", HALF_WAVE_LDS.to_vec()),
            ("BATCHED_LANE_READS", BATCHED_LANE_READS.to_vec()),
            ("COUNTED_VIEWS", COUNTED_VIEWS.to_vec()),
            ("CHOSEN_SAMPLERS", CHOSEN_SAMPLERS.to_vec()),
            ("ORDERED_VIEWS", ORDERED_VIEWS.to_vec()),
            ("EXCHANGED_ADDS", EXCHANGED_ADDS.to_vec()),
            ("ROUNDED_POINT_SAMPLES", ROUNDED_POINT_SAMPLES.to_vec()),
            ("STRIPPED_GONE", STRIPPED_GONE.to_vec()),
            ("OPT_PASSES", OPT_PASSES.iter().map(|e| e.0).collect()),
            ("WATER_SIM", WATER_SIM.to_vec()),
        ];
        for (name, table) in tables {
            let mut seen = std::collections::HashSet::new();
            let twice: Vec<String> = table
                .iter()
                .filter(|&&h| !seen.insert(h))
                .map(|h| format!("{h:016x}"))
                .collect();
            assert!(twice.is_empty(), "{name} names {twice:?} more than once");
        }
    }

    /// A [`WHOLE`] rule is tried before the stripped forms and wins where it translates: a
    /// program [`STRIPPED_GONE`] names must not also have one (the tiled shadow programs left
    /// lane pairs for the stripped form, which ended their dark blocks).
    #[test]
    fn stripped_gone_programs_have_no_whole_rule() {
        let both: Vec<String> = WHOLE
            .iter()
            .filter(|e| STRIPPED_GONE.contains(&e.0))
            .map(|e| format!("{:016x}", e.0))
            .collect();
        assert!(both.is_empty(), "WHOLE and STRIPPED_GONE both name {both:?}");
    }
}

#[cfg(test)]
mod tiled_shadow_tests {
    use super::stripped_gone_of;

    /// The tiled shadow programs that stay in STRIPPED_GONE (gamingwithhomie/larp#432). They keep
    /// the whole stall guard: leaving its cautious half out hung an RTX 4080 (Xid 109). The other six
    /// of the nine (f133e35e, 20b78ee1, ce79e9eb, fa0bd10a, 922e1d0e, be6ce5d8: the cascades) were
    /// taken out in V4.5 as in the WIESZJAK build, which translates them as the default ladder does.
    const SHADOWS: [u64; 3] = [0xd7db57731ada919b, 0xb4b0427232707598, 0xabd7a22106898c66];

    #[test]
    fn every_shadow_program_is_stripped_gone() {
        for h in SHADOWS {
            assert!(stripped_gone_of(h), "{h:#018x}");
        }
    }
}

#[cfg(test)]
mod water_fallback_tests {
    use super::*;

    /// The ten fallback taps of the water resolve, and nothing else, get the ray-ID check.
    #[test]
    fn only_the_water_fallback_taps_are_checked() {
        for &offset in WATER_FALLBACK_LOADS {
            assert!(water_fallback_load(WATER_RESOLVE, offset));
            assert!(!water_fallback_load(WATER_RESOLVE ^ 1, offset));
        }
        assert!(!water_fallback_load(WATER_RESOLVE, 0x112bc)); // depth-guided tap
        assert!(water_ray_view(Some(WATER_RADIANCE), 4, &[]).is_none());
        assert!(water_ray_view(Some(WATER_RAY_ID), 4, &[]).is_none());
    }

    /// `LARP_REFLECT_EXACT`: the named programs keep the legacy rule, and no other.
    #[test]
    fn the_reflection_programs_keep_the_legacy_rule() {
        assert!(LOADED_INFINITIES.is_sorted_by(|a, b| a < b));
        for resolve in [0x4031c6c05fa7ec48, WATER_RESOLVE, 0x1069ceb574bc92ca] {
            assert!(loaded_infinities_of(resolve, true));
            assert!(!loaded_infinities_of(resolve, false), "switched off");
        }
        assert!(!loaded_infinities_of(WATER_RESOLVE ^ 1, true));
        let before = crate::emit::legacy_mul();
        {
            let _hash = enter_hash(LOADED_INFINITIES[0]);
            assert_eq!(crate::emit::legacy_mul_of(crate::emit::LegacyMul::Near), crate::emit::LegacyMul::Exact);
        }
        let _hash = enter_hash(1);
        assert_eq!(crate::emit::legacy_mul_of(crate::emit::LegacyMul::Near), crate::emit::LegacyMul::Near);
        assert_eq!(crate::emit::legacy_mul(), before);
    }

    /// `LARP_WATER_EXACT`: on unless `0`, and only the program being emitted is held to it.
    #[test]
    fn the_water_programs_keep_the_legacy_rule() {
        assert_eq!([None, Some("1"), Some("0"), Some(" 2 ")].map(parse_water), [
            Water::Exact,
            Water::Exact,
            Water::Plain,
            Water::Bare
        ]);
        assert_eq!(water_of(b"no program of the water's"), Water::Plain);
        let before = crate::emit::legacy_mul();
        {
            let _held = EnteredWater(WATER.replace(Water::Bare));
            assert_eq!(crate::emit::legacy_mul(), crate::emit::LegacyMul::Exact);
            assert_eq!(crate::emit::shader_opt() & !127, 0);
        }
        assert_eq!(current_water(), Water::Plain);
        assert_eq!(crate::emit::legacy_mul(), before);
    }
}

#[cfg(test)]
mod steady_glass_tests {
    use super::*;

    #[test]
    fn steady_glass_is_off_unless_asked_for() {
        assert!(steady_glass_asked(Some(" 1 ")));
        for value in [None, Some(""), Some("0"), Some("off")] {
            assert!(!steady_glass_asked(value), "{value:?}");
        }
    }

    fn texts(words: &[u32]) -> Vec<String> {
        let code: Vec<u8> = words.iter().chain(&[0xBF81_0000]).flat_map(|w| w.to_le_bytes()).collect();
        let mut code: Vec<String> = crate::gfx10::decode(&code).expect("decodes").iter().map(|i| i.text(false)).collect();
        assert_eq!(code.pop().as_deref(), Some("s_endpgm"));
        code
    }

    /// The entry fills its stretch, which no entry of the same program in [`CODE`] touches, and
    /// spells what its comment says.
    #[test]
    fn steady_glass_floors_the_spread_and_nothing_else() {
        let [rule] = STEADY_GLASS else { panic!("one entry") };
        assert_eq!(rule.to - rule.from, rule.words.len() * 4);
        let own: Vec<&Code> = CODE.iter().filter(|c| (c.len, c.fnv) == (rule.len, rule.fnv)).collect();
        assert!(!own.is_empty());
        assert!(own.iter().all(|c| c.to <= rule.from || rule.to <= c.from));
        let text = texts(rule.words);
        for (at, want) in [
            (0, "v_mul_legacy_f32 v20, v9, v9"),
            (1, "v_mul_legacy_f32 v20, lit(0xbf700000), v20"),
            (6, "v_fmac_f32 v20, v14, v19"),
            (9, "v_sqrt_f32 v13, v20"),
        ] {
            assert_eq!(text[at], want);
        }
        assert_eq!(text.len(), 14);
    }

    /// With `LARP_CREATED_SHADERS` naming a local `created-shaders.bin`: beside the four changed
    /// instructions the stretch holds the title's own, and no branch lands inside it.
    #[test]
    fn steady_glass_keeps_the_rest_of_the_stretch() {
        let Some(path) = std::env::var_os("LARP_CREATED_SHADERS") else { return };
        let file = std::fs::read(path).unwrap();
        assert_eq!(&file[..8], b"VICPSHD1");
        let [rule] = STEADY_GLASS else { panic!("one entry") };
        let mut at = 8;
        let mut code = None;
        while code.is_none() && at + 4 <= file.len() {
            let len = u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
            let Some(container) = file.get(at + 4..at + 4 + len) else { break };
            at += 4 + len;
            let Some(part) = Container::parse(container).ok().and_then(|c| c.part(FourCC::DXIL).map(|p| p.data.to_vec()))
            else {
                continue;
            };
            code = crate::native_programs(&part)
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.code)
                .find(|c| c.len() == rule.len && code_key(c) == rule.fnv);
        }
        let Some(code) = code else {
            eprintln!("steady glass: the program is not in that file, not checked");
            return;
        };
        let title: Vec<u32> =
            code[rule.from..rule.to].chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        let (title, ours) = (texts(&title), texts(rule.words));
        let gone: Vec<&String> = title.iter().filter(|t| !ours.contains(t)).collect();
        let new: Vec<&String> = ours.iter().filter(|t| !title.contains(t)).collect();
        assert_eq!(gone, ["v_fma_f32 v29, v14, v19, -v20", "v_sqrt_f32 v13, abs(v29)"]);
        assert_eq!(new, [
            "v_mul_legacy_f32 v20, lit(0xbf700000), v20",
            "v_fmac_f32 v20, v14, v19",
            "v_sqrt_f32 v13, v20"
        ]);
        for i in crate::gfx10::decode(&code).unwrap() {
            let text = i.text(false);
            if let Some(to) = text.split("label_").nth(1) {
                let to = usize::from_str_radix(to.trim(), 16).unwrap();
                assert!(to <= rule.from || to >= rule.to, "{text}");
            }
        }
    }
}
