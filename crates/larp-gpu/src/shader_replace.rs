//! Our own compiled shaders in place of the translator's output, chosen by
//! the title program's hash (the binding contract: `shaders/replace/README.md`).
//!
//! The folder ([`folder`]) is `LARP_SHADER_REPLACE=<folder>` when that is
//! set, else the first that exists of `shader-replace` in the executable's
//! folder (a distribution's layout) and `..\..\shader-replace` from it (the
//! build tree: the executable is `target\<target>\<profile>\lnx.exe`,
//! and the build compiles the replacements into `target\shader-replace`).
//! `larp run` and `translate` stop at their start, with the folders
//! they looked for, when none is found or it cannot be read ([`open`]):
//! the programs the layer runs are those with their replacements.
//!
//! The folder holds `<hash>.<stage>.dxil`: the 16 hex digits the layer
//! prints for a program, and `vertex`, `pixel`, `compute` or `mesh`. Only
//! the code is replaced: the translation still runs (or comes from the
//! shader cache, which therefore never holds a replacement) and its
//! [`HostShader`] is kept, its `dxil` swapped for the file's bytes. So a
//! replacement binds a subset of what the translation binds; that is
//! checked against the container's `PSV0` at the program's first use.
//!
//! The folder is read once per process, at [`open`]; every file is checked
//! then and a file that is not a usable container is refused with one
//! line. A refused file, or a replacement whose bindings the host does not
//! declare, leaves the translation in place.
//!
//! Beside a container, `<hash>.<stage>.views` declares the structure views
//! the replacement traces with ray queries ([`View`]): what the translation
//! of a program in `sites::TABLE` declares when its walk is substituted, for
//! a program whose walk is not. [`apply`] adds them to the translation's
//! interface. A view declared with `positions` also has its top level's
//! instance array and the pool of the triangles' positions (`crate::rt`) and
//! the counters (`u252`) bound, for the replacement's position reads. A
//! `heap` line says the replacement also traces structures it picks from the
//! view heap by index, which the layer shows in their slots (`crate::rt`
//! "heap slots").
//!
//! A program that does not translate has no interface to take. Its
//! replacement comes with `<hash>.<stage>.interface` ([`Interface`]): the
//! interface is made from the console's layout and that file
//! ([`without_translation`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use larp_shader::emit::sites::{RTAS_VIEWS, SLOT_RT_COUNTS, SLOT_RTAS, USER_RTAS, is_rtas_slot};
use larp_shader::emit::{
    HostShader, ROOT_CBV_SPACE, SAMPLER_SPACE, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, StaticSampler, USER_DATA_SPACE,
    USER_GROUP_BASE, UserData,
};
use larp_shader::{Container, DxilProgram, FourCC, HwStage, NativeProgram, ResourceType, RootType, ShaderKind};

/// The stages a replacement can be for, as the layer names them.
const STAGES: [(&str, ShaderKind); 4] = [
    ("vertex", ShaderKind::Vertex),
    ("pixel", ShaderKind::Pixel),
    ("compute", ShaderKind::Compute),
    ("mesh", ShaderKind::Mesh),
];

/// The layer's name of a translated program's stage.
pub fn stage_name(stage: HwStage) -> Option<&'static str> {
    match stage {
        HwStage::Vs => Some("vertex"),
        HwStage::Ps => Some("pixel"),
        HwStage::Cs => Some("compute"),
        HwStage::Ms => Some("mesh"),
        _ => None,
    }
}

/// A resource bound by register, as `PSV0` lists it.
#[derive(Debug, Clone, Copy)]
struct Binding {
    /// PSV resource type: 1 sampler, 2 CBV, 3 to 5 SRV (typed, raw,
    /// structured), 6 to 9 UAV (the same, and structured with a counter).
    kind: u32,
    space: u32,
    lower: u32,
    upper: u32,
    /// Whether the resource is a `RaytracingAccelerationStructure` (DXIL
    /// resource kind 16, in the records of `PSV0` version 1 and later; a raw
    /// SRV by its type).
    structure: bool,
}

/// DXIL's resource kind of a `RaytracingAccelerationStructure`.
const KIND_STRUCTURE: u32 = 16;

/// A structure view a replacement declares: the host top level bound at
/// `t<SLOT_RTAS + k> space1` is the one the title's view names that begins
/// at dword `dword` of the descriptor table at root parameter `slot`, as the
/// translation of a substituted walk declares it (`emit::sites`: root SRV
/// `SLOT_RTAS + k` and a user-data dword of kind `USER_RTAS + k` naming the
/// table and dword, which the shader does not read).
///
/// With `positions` (the word after the dword): also the root UAVs
/// `u<SLOT_INSTANCES + k> space1`, the instance array of that top level,
/// `u<SLOT_POOL> space1`, the pool of the bottom levels' copies of their
/// triangles' positions, and `u<SLOT_RT_COUNTS> space1`, the counters the
/// replacement adds to (`crate::rt::POSITION_COUNTS_AT`), all read only but
/// the counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct View {
    k: u8,
    slot: u8,
    dword: u32,
    positions: bool,
}

impl std::fmt::Display for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (class, what) = match self.kind {
            4 if self.structure => ('t', "ray-tracing structure"),
            1 => ('s', "sampler"),
            2 => ('b', "constant buffer"),
            3 => ('t', "typed SRV"),
            4 => ('t', "raw SRV"),
            5 => ('t', "structured SRV"),
            6 => ('u', "typed UAV"),
            7 => ('u', "raw UAV"),
            8 => ('u', "structured UAV"),
            9 => ('u', "structured UAV with a counter"),
            _ => ('?', "resource of unknown type"),
        };
        write!(f, "{what} {class}{}", self.lower)?;
        if self.upper != self.lower {
            write!(f, "..{}", self.upper)?;
        }
        write!(f, " space{}", self.space)
    }
}

/// A usable file of the folder.
struct File {
    path: PathBuf,
    /// The container, its digest set if the file's did not match.
    bytes: Vec<u8>,
    /// Whether the file's digest was wrong (zero: compiled without
    /// validation) and was set.
    digest_set: bool,
    bindings: Vec<Binding>,
    /// The structure views its `.views` file declares (none without one).
    views: Vec<View>,
    /// Its `.views` file has a `heap` line: it picks structures from the view heap.
    heap: bool,
    /// Its `.interface` file, for a program that does not translate.
    interface: Option<Interface>,
    /// The same program compiled at shader model 6.10 (`6_10` in the folder),
    /// used where the host device runs that model ([`code`]).
    at_6_10: Option<Box<File>>,
    /// The same program in its steadier form (`steady` in the folder), used with
    /// `LNX_STEADY_LIGHT=1` ([`code`]).
    steady: Option<Box<File>>,
}

/// The usable files of the folder, or why the folder was not read.
static FOLDER: OnceLock<Result<HashMap<(String, &'static str), File>, String>> = OnceLock::new();

// Shader model 6.10 (from harp): the folder's `6_10` holds, under the same names, the
// containers that read a hit triangle's corners from the structure. Where the host runs that
// model they are used, and the layer then writes no copies of the positions (`crate::rt`).

/// The folder of the containers compiled at shader model 6.10.
const AT_6_10: &str = "6_10";

/// Whether the host device runs shader model 6.10.
static TRIANGLE_POSITIONS: OnceLock<bool> = OnceLock::new();

/// Whether a replacement in use reads the pool of positions ([`positions_read`]).
static POSITIONS_READ: OnceLock<bool> = OnceLock::new();

/// Said once by the host when its device is made. Before (and in `translate`) the folder's
/// own containers are used.
pub(crate) fn set_triangle_positions(supported: bool) {
    let set = *TRIANGLE_POSITIONS.get_or_init(|| supported);
    let at_6_10 =
        FOLDER.get().and_then(|f| f.as_ref().ok()).map_or(0, |f| f.values().filter(|f| f.at_6_10.is_some()).count());
    tracing::info!(
        supported = set,
        replacements_at_6_10 = at_6_10,
        "host device: shader model 6.10 (triangle corners from the structure)"
    );
}

/// The folder of the containers compiled with `STEADY` defined.
const STEADY: &str = "steady";

/// `LNX_STEADY_LIGHT=1`: the soft light (`34fb51b8a0312e82`) remembers longer on a still view.
/// Off by default: light that changes over a still pixel then settles more slowly too. The finding
/// is DarlingLucia's (GPL-3.0); the weights are ours.
fn steady_light() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| steady_asked(std::env::var("LNX_STEADY_LIGHT").ok().as_deref()))
}

fn steady_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// The container used for a usable file: its steadier form where asked for, its shader model
/// 6.10 compile where the host device runs that model, else its own.
fn code(file: &File) -> &File {
    form(file, steady_light())
}

fn form(file: &File, steady: bool) -> &File {
    if steady && let Some(at) = &file.steady {
        return at;
    }
    match &file.at_6_10 {
        Some(at) if TRIANGLE_POSITIONS.get().copied().unwrap_or(false) => &**at,
        _ => file,
    }
}

/// Whether a replacement in use reads the pool of the triangles' positions: while none does,
/// the layer writes no copies. Asked after the host device is made.
pub(crate) fn positions_read() -> bool {
    *POSITIONS_READ.get_or_init(|| {
        let read = FOLDER
            .get()
            .and_then(|f| f.as_ref().ok())
            .is_none_or(|files| files.values().any(|f| reads_positions(code(f))));
        tracing::info!(read, "shader replacements: the triangles' positions read from the layer's copies");
        read
    })
}

/// Programs replaced; files refused (when the folder was read, or at a
/// program's first use); files whose program does not translate.
static REPLACED: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static UNTRANSLATED: AtomicU64 = AtomicU64::new(0);
/// Programs replaced without a translation (an interface from the layout and the file).
static WITHOUT: AtomicU64 = AtomicU64::new(0);

/// The programs whose replacement in use picks structures from the view heap, by hash.
static HEAP: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// What `<hash>.<stage>.interface` declares, one per line (`#` begins a comment):
/// - `user <index> group-base`: user-data dword `index` is the number of the first thread
///   group in x (`USER_GROUP_BASE`), which a dispatch in parts sets;
/// - `strides`: the root SRV `t<SLOT_STRIDES> space1`, the stride table of the view heap's
///   buffer views, which also has those views made ready for the dispatch;
/// - `sampler <n> <w0> <w1> <w2> <w3> [compare]`: the immediate sampler `s<n> space0`, the
///   console's four sampler words in hex (a comparison sampler with `compare`), `n` from 0
///   without gaps.
///
/// The rest of the interface is the console layout's (see [`without_translation`]).
#[derive(Debug, Clone, Default)]
struct Interface {
    group_base: Option<u32>,
    strides: bool,
    samplers: Vec<([u32; 4], bool)>,
}

/// The replacements taken from VODKA 0.7 (skuza-oss/vodka, GPL-3.0; seen in
/// SHADDER): its compute (clouds, screen-space GI, froxel fog, fluid, radix
/// sort, material masks) and pixel (hair visibility, G-buffer, foliage)
/// programs. `LARP_VODKA_SHADERS=0` leaves them all to the translation.
const VODKA: &[&str] = &[
    "0908c3a85098c08c", "2d0cace65bc05bb2", "2dc364df5d3278b8", "34fb51b8a0312e82",
    "43e24028d4a1faef", "43fc2af1f70920f1", "6539386abadf88c7", "64ea0f3428db6a24",
    "6697dff15287e544", "940c2635dc1312f4", "a25ed0e3d4d521ba", "b1317a69b11072be",
    "f0c91b4d2578f5bf",
    // LNX-xsp: the concrete road, no rings under headlights.
    "d4f7cbbbf181e452",
];

/// Of [`VODKA`], those their authors no longer ship (VODKA issues 16, 31, 63,
/// 109, 663, 675): the translation is used unless `LNX_WITHDRAWN_SHADERS=1`.
///
/// The five pixel programs draw materials (foliage, hair, and in 43e24028 the
/// buildings, props and roads) and read the draw's user data at a row the
/// driver knows. NVIDIA's gives some such programs the values of an earlier
/// draw: objects black, flashing or with another's material. The translation
/// adds a word the host sets to 0 to the row (`larp_shader::emit::USER_ZERO`);
/// these files do not. The compute one is a march of the fog's local lights
/// that left bright blocks in it.
const WITHDRAWN: &[&str] = &[
    "2d0cace65bc05bb2", "43e24028d4a1faef", "43fc2af1f70920f1", "6539386abadf88c7",
    "64ea0f3428db6a24", "6697dff15287e544",
];

/// Whether program `hash`'s replacement is switched off: one of
/// [`WITHDRAWN`] without `LNX_WITHDRAWN_SHADERS=1`, one of [`VODKA`]
/// with `LARP_VODKA_SHADERS=0`, or listed in `LARP_SHADER_SKIP=<hash>,<hash>`.
fn skipped(hash: &str) -> bool {
    static WITHDRAWN_USED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let used = *WITHDRAWN_USED.get_or_init(|| {
        let on = std::env::var("LNX_WITHDRAWN_SHADERS").is_ok_and(|v| v.trim() == "1");
        tracing::info!(on, "shader replacements: the {} their authors withdrew (LNX_WITHDRAWN_SHADERS)", WITHDRAWN.len());
        on
    });
    if withdrawn(hash, used) {
        return true;
    }
    static SKIP: std::sync::OnceLock<(bool, Vec<String>)> = std::sync::OnceLock::new();
    let (vodka_off, list) = SKIP.get_or_init(|| {
        let off = std::env::var("LARP_VODKA_SHADERS").is_ok_and(|v| matches!(v.trim(), "0" | "off"));
        let list = std::env::var("LARP_SHADER_SKIP")
            .map(|v| v.split([',', ' ', ';']).map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty()).collect())
            .unwrap_or_default();
        (off, list)
    });
    (*vodka_off && VODKA.contains(&hash)) || list.iter().any(|h| h == hash)
}

/// Whether `hash` is one of [`WITHDRAWN`] and those are not `used`.
fn withdrawn(hash: &str, used: bool) -> bool {
    !used && WITHDRAWN.contains(&hash)
}

/// The usable file for program `hash` of `stage`.
fn file(hash: &str, stage: &str) -> Option<&'static File> {
    let stage = STAGES.iter().find(|s| s.0 == stage)?.0;
    if skipped(hash) {
        return None;
    }
    files().get(&(hash.to_owned(), stage))
}

/// Whether the folder has a usable replacement for program `hash` of `stage`.
pub fn has(hash: &str, stage: &str) -> bool {
    file(hash, stage).is_some()
}

/// Reads the folder, once. Called at the start of `larp run` and
/// `translate`, before any program is translated; each stops on the error,
/// which names the folders looked for.
pub fn open() -> Result<(), String> {
    FOLDER
        .get_or_init(|| {
            if switched_off() {
                tracing::info!(
                    "shader replacements: off (LARP_SHADER_REPLACE=0), every shader is the translation's"
                );
                return Ok(HashMap::new());
            }
            folder().and_then(|dir| read(&dir))
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

/// `LARP_SHADER_REPLACE=0` (or `off`): no replacement is read and every
/// shader is the translation's, to tell a fault that goes with a
/// replacement from one that does not without moving the folder.
fn switched_off() -> bool {
    std::env::var("LARP_SHADER_REPLACE").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "none"))
}

/// The usable files, read by [`open`] at the start.
fn files() -> &'static HashMap<(String, &'static str), File> {
    FOLDER.get().and_then(|f| f.as_ref().ok()).expect("shader_replace::open succeeded at the start")
}

/// The replacements' folder: `LARP_SHADER_REPLACE` when set (and not
/// [`switched_off`]), else the
/// first that exists of `<executable's folder>\shader-replace` and
/// `<executable's folder>\..\..\shader-replace`. Also what the warm's
/// stamp (`pipeline::make::warm`) reads, so both see the same files.
pub(crate) fn folder() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("LARP_SHADER_REPLACE") {
        return Ok(PathBuf::from(dir));
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("no replacement shaders: the executable's folder is not known ({e})"))?;
    let at = exe.parent().unwrap_or(Path::new("."));
    let looked: Vec<PathBuf> =
        [Some(at), at.parent().and_then(Path::parent)].into_iter().flatten().map(|d| d.join("shader-replace")).collect();
    looked.iter().find(|d| d.is_dir()).cloned().ok_or_else(|| {
        let looked: Vec<String> = looked.iter().map(|d| d.display().to_string()).collect();
        format!(
            "no replacement shaders: none of these folders exists: {} (LARP_SHADER_REPLACE=<folder> names another)",
            looked.join(", ")
        )
    })
}

fn read(dir: &Path) -> Result<HashMap<(String, &'static str), File>, String> {
    let mut files = HashMap::new();
    let mut refused = 0u64;
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("the replacement shaders' folder {} cannot be read: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort();
    let (declarations, paths): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.into_iter().partition(|p| p.extension().is_some_and(|e| e == "views"));
    let (interfaces, paths): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.into_iter().partition(|p| p.extension().is_some_and(|e| e == "interface"));
    for path in paths {
        match load(&path) {
            Ok((key, file)) => {
                files.insert(key, file);
            }
            Err(why) => {
                refused += 1;
                tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
            }
        }
    }
    for path in declarations {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let declared = key(name, ".views").ok_or_else(|| {
            "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.views".to_owned()
        });
        let declared = declared.and_then(|(hash, stage, _)| {
            let key = (hash, stage);
            if !files.contains_key(&key) {
                return Err(format!(
                    "a declaration of structure views with no usable {}.{}.dxil beside it",
                    key.0, key.1
                ));
            }
            let views = views(&path);
            match views {
                Ok((views, heap)) => {
                    let file = files.get_mut(&key).expect("checked above");
                    file.views = views;
                    file.heap = heap;
                    Ok(())
                }
                Err(why) => {
                    // The container was written to trace these views: without them it is not used.
                    let name = files.remove(&key).map(|f| f.path.display().to_string()).unwrap_or_default();
                    Err(format!("{why}; the replacement {name} beside it is not used"))
                }
            }
        });
        if let Err(why) = declared {
            refused += 1;
            tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
        }
    }
    for path in interfaces {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let declared = key(name, ".interface")
            .ok_or_else(|| "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.interface".to_owned())
            .and_then(|(hash, stage, _)| {
                let key = (hash, stage);
                if !files.contains_key(&key) {
                    return Err(format!("an interface with no usable {}.{}.dxil beside it", key.0, key.1));
                }
                let interface = read_interface(&path)?;
                files.get_mut(&key).expect("checked above").interface = Some(interface);
                Ok(())
            });
        if let Err(why) = declared {
            refused += 1;
            tracing::warn!(file = %path.display(), "shader replacement interface refused: {why}");
        }
    }
    // The containers compiled at shader model 6.10, each with the folder's own of its name.
    let at = dir.join(AT_6_10);
    if at.is_dir() {
        let mut paths: Vec<PathBuf> = match std::fs::read_dir(&at) {
            Ok(entries) => entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect(),
            Err(e) => {
                tracing::warn!(folder = %at.display(), "shader replacements at shader model 6.10 not read: {e}");
                Vec::new()
            }
        };
        paths.sort();
        for path in paths {
            let taken = load(&path).and_then(|(key, file)| match files.get_mut(&key) {
                Some(own) => {
                    own.at_6_10 = Some(Box::new(file));
                    Ok(())
                }
                None => Err(format!("no usable {}.{}.dxil in the folder beside it", key.0, key.1)),
            });
            if let Err(why) = taken {
                refused += 1;
                tracing::warn!(
                    file = %path.display(),
                    "shader replacement at shader model 6.10 refused: {why}; the folder's own is used"
                );
            }
        }
    }
    // The steadier forms, each with the folder's own of its name.
    for (key, own) in &mut files {
        let path = dir.join(STEADY).join(format!("{}.{}.dxil", key.0, key.1));
        if !path.is_file() {
            continue;
        }
        match load(&path) {
            Ok((_, file)) => own.steady = Some(Box::new(file)),
            Err(why) => {
                refused += 1;
                tracing::warn!(file = %path.display(), "steadier shader replacement refused: {why}; the folder's own is used");
            }
        }
    }
    if steady_light() {
        tracing::info!(
            usable = files.values().filter(|f| f.steady.is_some()).count(),
            "steadier soft light (LNX_STEADY_LIGHT); 0 usable: `shader-replace\\steady` is not beside the program"
        );
    }
    REFUSED.fetch_add(refused, Relaxed);
    tracing::info!(
        folder = %dir.display(),
        usable = files.len(),
        with_structure_views = files.values().filter(|f| !f.views.is_empty()).count(),
        with_interface = files.values().filter(|f| f.interface.is_some()).count(),
        refused,
        "shader replacements: folder read"
    );
    Ok(files)
}

/// The (hash, stage name, stage) a file of the folder is for, by its name:
/// `<16 lower-case hex digits>.<stage><suffix>`.
fn key(name: &str, suffix: &str) -> Option<(String, &'static str, ShaderKind)> {
    name.strip_suffix(suffix)
        .and_then(|stem| stem.split_once('.'))
        .filter(|(hash, _)| hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .and_then(|(hash, stage)| STAGES.iter().find(|s| s.0 == stage).map(|s| (hash.to_owned(), s.0, s.1)))
}

/// The structure views a `.views` file declares: one per line, `<k> <root
/// parameter> <dword>` (decimal; `#` begins a comment), `k` below
/// `RTAS_VIEWS` and each at most once, the dword a multiple of 8 (a view
/// descriptor is 32 bytes), optionally followed by the word `positions`
/// ([`View`]); and a line `heap` for a replacement that also picks
/// structures from the view heap. Whether it has that line.
fn views(path: &Path) -> Result<(Vec<View>, bool), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?;
    let mut views: Vec<View> = Vec::new();
    let mut heap = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line == "heap" {
            heap = true;
            continue;
        }
        let bad =
            |what: &str| format!("line {}: {what} (a line is `<k> <root parameter> <dword>` [positions])", n + 1);
        let mut words: Vec<&str> = line.split_whitespace().collect();
        let positions = words.len() == 4 && words[3] == "positions";
        if positions {
            words.pop();
        }
        let words: Vec<u32> = words
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad("not three decimal numbers"))?;
        let &[k, slot, dword] = words.as_slice() else {
            return Err(bad("not three numbers"));
        };
        if k >= u32::from(RTAS_VIEWS) {
            return Err(bad(&format!("structure view {k}: there are {RTAS_VIEWS} (t{SLOT_RTAS}..)")));
        }
        let slot = u8::try_from(slot).map_err(|_| bad(&format!("root parameter {slot}")))?;
        if dword % 8 != 0 {
            return Err(bad(&format!("dword {dword} is not the start of a descriptor (a multiple of 8)")));
        }
        if views.iter().any(|v| u32::from(v.k) == k) {
            return Err(bad(&format!("structure view {k} declared twice")));
        }
        views.push(View { k: k as u8, slot, dword, positions });
    }
    if views.is_empty() {
        return Err("it declares no structure view".to_owned());
    }
    Ok((views, heap))
}

/// What an `.interface` file declares ([`Interface`]).
fn read_interface(path: &Path) -> Result<Interface, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?;
    let mut f = Interface::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| format!("line {}: {what}", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["user", index, "group-base"] => {
                let index = index.parse().map_err(|_| bad("not a decimal user-data dword"))?;
                if f.group_base.replace(index).is_some() {
                    return Err(bad("the group base declared twice"));
                }
            }
            ["strides"] => f.strides = true,
            ["sampler", at, w @ ..] if (4..=5).contains(&w.len()) => {
                let at: usize = at.parse().map_err(|_| bad("not a decimal sampler number"))?;
                if at != f.samplers.len() {
                    return Err(bad(&format!("sampler {at} where s{} comes next", f.samplers.len())));
                }
                let compare = match w.get(4) {
                    None => false,
                    Some(&"compare") => true,
                    Some(_) => return Err(bad("the word after the sampler's four is not `compare`")),
                };
                let mut words = [0u32; 4];
                for (k, word) in w[..4].iter().enumerate() {
                    words[k] = u32::from_str_radix(word.trim_start_matches("0x"), 16)
                        .map_err(|_| bad("a sampler word that is not hex"))?;
                }
                f.samplers.push((words, compare));
            }
            _ => {
                return Err(bad(
                    "not `user <index> group-base`, `strides` or `sampler <n> <four hex words> [compare]`",
                ));
            }
        }
    }
    Ok(f)
}

/// A file of the folder: its key (hash, stage) and contents, or why it is
/// refused.
fn load(path: &Path) -> Result<((String, &'static str), File), String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let Some((hash, stage, kind)) = key(name, ".dxil") else {
        return Err(
            "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.dxil (or .views, a declaration)".to_owned()
        );
    };
    let mut bytes = std::fs::read(path).map_err(|e| format!("unreadable: {e}"))?;
    let c = Container::parse(&bytes).map_err(|e| format!("its container does not parse ({e})"))?;
    if c.size != bytes.len() {
        return Err(format!("{} bytes, its container {}", bytes.len(), c.size));
    }
    let part = c.part(FourCC::DXIL).ok_or("a container without a DXIL part")?;
    let program = DxilProgram::parse(part.data).map_err(|e| format!("its DXIL part does not parse: {e}"))?;
    if program.kind != kind {
        return Err(format!("a {:?} program, named {stage}", program.kind));
    }
    if c.part(FourCC::RTS0).is_some() {
        return Err("it has a root signature of its own (RTS0); the host's is made from the translation".to_owned());
    }
    let bindings = bindings(&c)?;
    let digest = larp_shader::emit::container_digest(&bytes);
    let digest_set = bytes[4..20] != digest;
    if digest_set {
        bytes[4..20].copy_from_slice(&digest);
    }
    let file = File {
        path: path.to_owned(),
        bytes,
        digest_set,
        bindings,
        views: Vec::new(),
        heap: false,
        interface: None,
        at_6_10: None,
        steady: None,
    };
    Ok(((hash, stage), file))
}

/// The resources a container binds by register (`PSV0`: the runtime
/// info's size and the info, the resource count, the record size, the
/// records, each starting type, space, lower and upper register, from
/// version 1 (24-byte records) then the resource kind and flags).
fn bindings(c: &Container) -> Result<Vec<Binding>, String> {
    let psv = c.part(FourCC::PSV0).ok_or("no PSV0 part: its bindings cannot be checked")?.data;
    let word = |at: usize| {
        psv.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
            .ok_or_else(|| "a PSV0 part cut short".to_owned())
    };
    let info = word(0)? as usize;
    let count = word(4 + info)? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let stride = word(8 + info)? as usize;
    if stride < 16 {
        return Err(format!("PSV0 resource records of {stride} bytes"));
    }
    (0..count)
        .map(|i| {
            let at = 12 + info + i * stride;
            Ok(Binding {
                kind: word(at)?,
                space: word(at + 4)?,
                lower: word(at + 8)?,
                upper: word(at + 12)?,
                structure: stride >= 24 && word(at + 16)? == KIND_STRUCTURE,
            })
        })
        .collect()
}

/// Whether the host's root signature declares register `register` of
/// binding `b`'s kind for a stage translated as `host`
/// (`pipeline::host::HostPipeline::new`): user data as root constants at
/// `b0 space0`, root views at `b/t/u<root parameter> space1` (SRVs and UAVs
/// are raw views or, the layer's own, root descriptors), immediate samplers
/// at `s<n> space0`. A structure binds only at a host structure's slot
/// (`t<SLOT_RTAS + k>`), and nothing else does.
fn declared(host: &HostShader, b: &Binding, register: u32) -> bool {
    let root = |slots: &[u8]| b.space == ROOT_CBV_SPACE && u8::try_from(register).is_ok_and(|r| slots.contains(&r));
    match b.kind {
        2 => {
            (b.space == USER_DATA_SPACE && register == 0 && host.user_data_dwords() > 0) || root(&host.root_cbvs)
        }
        4 => root(&host.root_srvs) && u8::try_from(register).is_ok_and(is_rtas_slot) == b.structure,
        7 => root(&host.root_uavs),
        1 => b.space == SAMPLER_SPACE && (register as usize) < host.static_samplers.len(),
        _ => false,
    }
}

/// What the host declares for a stage translated as `host`, for the log.
fn interface(host: &HostShader) -> String {
    let slots = |s: &[u8]| s.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    let user = host
        .user_data
        .iter()
        .map(|u| format!("{}:{}/{:?}/{}", u.index, u.slot, u.root, u.dword))
        .collect::<Vec<_>>()
        .join(" ");
    let (structures, raw): (Vec<u8>, Vec<u8>) = host.root_srvs.iter().partition(|&&s| is_rtas_slot(s));
    format!(
        "user data b0 space0 {} dwords [dword:root parameter/type/dword {user}]; root CBVs b space1 [{}]; raw SRVs t \
         space1 [{}]; structures t space1 [{}]; raw UAVs u space1 [{}]; immediate samplers s0..s{} space0",
        host.user_data_dwords(),
        slots(&host.root_cbvs),
        slots(&raw),
        slots(&structures),
        slots(&host.root_uavs),
        host.static_samplers.len() as i64 - 1,
    )
}

/// The declared structure views, for the log: `t<slot>=<root parameter>/<dword>`, and
/// `+positions` for one declared with them.
fn views_text(views: &[View]) -> String {
    if views.is_empty() {
        return "none declared".to_owned();
    }
    let positions = |v: &View| {
        if v.positions {
            format!("+positions(u{},u{})", crate::rt::SLOT_INSTANCES + v.k, crate::rt::SLOT_POOL)
        } else {
            String::new()
        }
    };
    views
        .iter()
        .map(|v| format!("t{}={}/{}{}", SLOT_RTAS + v.k, v.slot, v.dword, positions(v)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a container binds the positions' pool (`u<SLOT_POOL> space1`).
fn reads_positions(file: &File) -> bool {
    file.bindings.iter().any(|b| {
        b.kind == 7 && b.space == ROOT_CBV_SPACE && (b.lower..=b.upper).contains(&u32::from(crate::rt::SLOT_POOL))
    })
}

/// vkd3d-proton's hash of a shader (`vkd3d_shader_hash`, FNV-1 over the
/// bytes): the name of its dumps (`VKD3D_SHADER_DUMP_PATH`).
fn fnv1(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| h.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(b))
}

/// `host` with the structure views `views` declared as the translation of a
/// substituted walk declares them (`emit::sites`): root SRV `SLOT_RTAS + k`,
/// and a user-data dword of kind `USER_RTAS + k` naming the view's table and
/// dword, at the first dword after the translation's last (so the root
/// constants, `user_data_dwords`, cover it). A view the translation already
/// declares must be declared at the same place; why not otherwise.
fn with_views(host: &HostShader, views: &[View], read: bool) -> Result<HostShader, String> {
    let mut with = host.clone();
    for v in views {
        let root = RootType::Other(USER_RTAS + u32::from(v.k));
        if let Some(u) = host.user_data.iter().find(|u| u.root == root) {
            if (u.slot, u.dword) != (v.slot, v.dword) {
                return Err(format!(
                    "it declares structure view {} at root parameter {} dword {}, the translation at root parameter {} \
                     dword {}",
                    v.k, v.slot, v.dword, u.slot, u.dword
                ));
            }
        } else {
            let index = with.user_data.iter().map(|u| u.index + 1).max().unwrap_or(0);
            with.user_data.push(UserData { index, slot: v.slot, root, dword: v.dword });
        }
        let slot = SLOT_RTAS + v.k;
        if !with.root_srvs.contains(&slot) {
            with.root_srvs.push(slot);
        }
        if v.positions && read {
            for slot in [crate::rt::SLOT_INSTANCES + v.k, crate::rt::SLOT_POOL, SLOT_RT_COUNTS] {
                if !with.root_uavs.contains(&slot) {
                    with.root_uavs.push(slot);
                }
            }
        }
    }
    Ok(with)
}

/// Puts the replacement for program `hash` of `stage`, if the folder has a
/// usable one, in place of `host`'s code, with the structure views it
/// declares added to the interface. The file's path when it did.
pub fn apply(hash: &str, stage: &str, host: &mut HostShader) -> Option<&'static Path> {
    let file = file(hash, stage)?;
    let code = code(file);
    let with = match with_views(host, &file.views, reads_positions(code)) {
        Ok(with) => with,
        Err(why) => {
            REFUSED.fetch_add(1, Relaxed);
            tracing::warn!(
                hash,
                stage,
                file = %code.path.display(),
                "shader replacement refused: {why}; the translation is used"
            );
            return None;
        }
    };
    let undeclared = code.bindings.iter().find_map(|b| {
        let unbounded = b.upper < b.lower || b.upper - b.lower >= 256;
        (unbounded || (b.lower..=b.upper).any(|r| !declared(&with, b, r))).then_some(b)
    });
    if let Some(b) = undeclared {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(
            hash,
            stage,
            file = %code.path.display(),
            "shader replacement refused: it binds {b}, which the host does not declare for this program (it \
             declares: {}); the translation is used",
            interface(&with)
        );
        return None;
    }
    *host = with;
    host.dxil = code.bytes.clone();
    // The replacement's own code says how it reads its views: no place is
    // shown an unsigned twin for it (`crate::halves`).
    host.half_views.clear();
    host.half_accesses = 0;
    // And it takes every entry of its tables as a view's slot alone: none
    // is named by its bytes' place for it
    // (`larp_shader::emit::BYTES_IN_HEAP`).
    host.slot_views = host
        .user_data
        .iter()
        .filter(|u| u.root == RootType::Table)
        .map(|u| (u.slot, larp_shader::emit::EVERY_ENTRY))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    // (nor are the translation's meetings its)
    host.lds_meetings = [0; 2];
    host.swap_stops = [0; 2];
    REPLACED.fetch_add(1, Relaxed);
    if file.heap {
        let mut heap = HEAP.lock().unwrap_or_else(|e| e.into_inner());
        if !heap.iter().any(|h| h == hash) {
            heap.push(hash.to_owned());
        }
    }
    tracing::info!(
        hash,
        stage,
        file = %code.path.display(),
        size = code.bytes.len(),
        blake3 = %&blake3::hash(&code.bytes).to_hex()[..16],
        vkd3d_hash = format_args!("{:016x}", fnv1(&code.bytes)),
        digest = if code.digest_set { "set (the file's did not match)" } else { "kept" },
        structure_views = %views_text(&file.views),
        heap_structures = file.heap,
        positions = if reads_positions(code) { "read" } else { "not read" },
        interface = %interface(host),
        "shader replaced"
    );
    Some(&code.path)
}

/// Program `hash` of `stage` does not translate: said if the folder has a
/// replacement for it, which then is not used.
pub fn untranslated(hash: &str, stage: &str) {
    let Some(file) = file(hash, stage) else {
        return;
    };
    if file.interface.is_some() {
        // Its interface from the layout was refused: said there.
        return;
    }
    UNTRANSLATED.fetch_add(1, Relaxed);
    tracing::warn!(
        hash,
        stage,
        file = %file.path.display(),
        "shader replacement not used: the program does not translate, and its binding interface comes from the \
         translation"
    );
}

/// For program `hash` of `stage`, which does not translate, the interface
/// its replacement's `.interface` file asks for, if the folder has both: what
/// [`apply`] then puts the replacement in. Made from the console layout
/// `native`, as the translation binds the same parameters:
/// - user data for each `Constants` and `Table` parameter: dword `d` of the
///   parameter at index `user_data + d` (a parameter's ranges share it);
/// - the table lists `t<SLOT_TABLES>` when a table holds views;
/// - root descriptors (`Descriptor` parameters) as root views `b`, `t` or
///   `u<root parameter> space1` by the kind the used-resource list gives (a
///   root UAV gets no bias dword: the replacement reads it from its start);
/// - what the file adds ([`Interface`]).
///
/// A program with a spilled user-data table is refused (its parameters'
/// dwords are not where the layout says), as is a layout parameter of another
/// kind.
pub fn without_translation(hash: &str, stage: &str, native: &NativeProgram) -> Option<HostShader> {
    let file = file(hash, stage)?;
    let f = file.interface.as_ref()?;
    let refuse = |why: String| {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(hash, stage, file = %file.path.display(), "shader replacement refused: {why}");
        None
    };
    if larp_shader::spill::is_spilled(native) {
        return refuse("the program does not translate and has a spilled user-data table".to_owned());
    }
    let mut host = HostShader {
        stage: native.stage,
        dxil: Vec::new(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        swap_stops: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
    };
    for p in &native.layout {
        match p.root {
            RootType::Constants | RootType::Table => {
                for dword in 0..p.sgprs.max(1) {
                    let index = u32::from(p.user_data) + dword;
                    if !host.user_data.iter().any(|u| u.index == index) {
                        host.user_data.push(UserData { index, slot: p.slot, root: p.root, dword });
                    }
                }
            }
            RootType::Descriptor => {
                let kinds: Vec<ResourceType> =
                    native.used.iter().filter(|u| u.slot == p.slot && u.root == p.root).map(|u| u.kind).collect();
                let list = match kinds.first() {
                    Some(ResourceType::Cbv) => &mut host.root_cbvs,
                    Some(ResourceType::Srv) => &mut host.root_srvs,
                    Some(ResourceType::Uav) => &mut host.root_uavs,
                    _ => return refuse(format!("root descriptor parameter {} is read as {kinds:?}", p.slot)),
                };
                if !list.contains(&p.slot) {
                    list.push(p.slot);
                }
            }
            RootType::ImmediateSampler | RootType::ResourceHeap | RootType::SamplerHeap => {}
            RootType::Other(n) => return refuse(format!("a layout parameter of kind {n}")),
        }
    }
    let views_in_tables =
        native.used.iter().any(|u| u.root == RootType::Table && !matches!(u.kind, ResourceType::Sampler));
    if views_in_tables {
        host.root_srvs.push(SLOT_TABLES);
    }
    if f.strides {
        host.root_srvs.push(SLOT_STRIDES);
    }
    // The bytes each raw buffer view of the heap begins early by, as the
    // translation binds them for a program that reads views from tables or
    // the heap.
    if views_in_tables || f.strides {
        host.root_srvs.push(SLOT_SHIFTS);
    }
    if let Some(index) = f.group_base {
        if host.user_data.iter().any(|u| u.index == index) {
            return refuse(format!("user-data dword {index} is the layout's and the group base's"));
        }
        host.user_data.push(UserData { index, slot: 0, root: RootType::Other(USER_GROUP_BASE), dword: 0 });
    }
    for &(words, compare) in &f.samplers {
        let mut s = StaticSampler::from_words(words);
        if compare {
            s.filter |= 0x80;
        }
        host.samplers.push(words);
        host.static_samplers.push(s);
    }
    host.user_data.sort_by_key(|u| u.index);
    WITHOUT.fetch_add(1, Relaxed);
    tracing::debug!(
        hash,
        stage,
        file = %file.path.display(),
        interface = %interface(&host),
        "shader replacement: the program does not translate, the replacement's interface is made from the console \
         layout and its .interface file"
    );
    Some(host)
}

/// Whether the replacement in use for program `hash` picks structures from
/// the view heap (its `.views` file's `heap` line).
pub fn heap_structures(hash: &str) -> bool {
    HEAP.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|h| h == hash)
}

/// Programs replaced, files refused and files for programs that do not
/// translate (and have no interface of their own), since the start.
pub fn counts() -> [u64; 3] {
    [REPLACED.load(Relaxed), REFUSED.load(Relaxed), UNTRANSLATED.load(Relaxed)]
}

/// The diagnostics report's line.
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let [replaced, refused, untranslated] = counts();
    let without_translation = WITHOUT.load(Relaxed);
    tracing::debug!(
        replaced,
        without_translation,
        refused,
        untranslated,
        "shader replacements since the start: programs replaced, of which without a translation (an interface \
         from the layout), files refused (when the folder was read or at the program's first use), files for \
         programs that do not translate"
    );
}

// Ported by hand from gamingwithhomie/larp#521 (its third commit adds this to a `mod tests`
// this tree does not have).
#[cfg(test)]
mod withdrawn_tests {
    use super::{VODKA, WITHDRAWN, withdrawn};

    #[test]
    fn withdrawn_replacements_are_left_to_the_translation_unless_asked_for() {
        assert!(withdrawn("43e24028d4a1faef", false));
        assert!(!withdrawn("43e24028d4a1faef", true));
        assert!(!withdrawn("d4f7cbbbf181e452", false), "the road, which was mended");
        assert!(WITHDRAWN.iter().all(|h| VODKA.contains(h)));
    }

    /// A material pass drawn with mesh shaders must not read user data at a row the driver knows
    /// (`WITHDRAWN`). The two others read theirs so but are not materials: the final picture's
    /// full-screen pass and the light grid's, both drawn with vertex programs.
    #[test]
    fn a_pixel_replacement_that_reads_plain_user_data_rows_is_withdrawn_or_no_material() {
        const NO_MATERIAL: [&str; 2] = ["7c649c422f6208e4", "c3f65a5eb6b8cbb3"];
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
        let text = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
        let foliage = text(&folder.join("prop_foliage_gbuffer.hlsli"));
        let mut seen = 0;
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Some(hash) = name.strip_suffix(".pixel.hlsl") else { continue };
            seen += 1;
            let mut code = text(&path);
            if code.contains("prop_foliage_gbuffer.hlsli") {
                code += &foliage;
            }
            let plain = code
                .lines()
                .map(|l| l.split("//").next().unwrap_or(""))
                .any(|l| l.contains("ud[2].") || l.contains("ud[2]") && l.contains('='));
            assert!(!plain || withdrawn(hash, false) || NO_MATERIAL.contains(&hash), "{name}");
        }
        assert!(seen >= 8, "{seen}");
    }
}

#[cfg(test)]
mod replacement_guards {
    #[test]
    fn wave_reduction_guards_and_single_thread_tile_writes_stay_intact() {
        let s_07c9 = include_str!("../../../shaders/replace/07c93bfb77fecebb.compute.hlsl");
        assert!(s_07c9.contains("[WaveSize(32)]"));
        assert!(s_07c9.contains("_13674.x | _13674.y"));
        assert!(s_07c9.contains("if (_single_wave)"));
        assert!(s_07c9.contains("_gs_tile_ballot[1u] = 0u;"));
        assert!(s_07c9.contains("if (_single_wave_r)"));
        assert!(s_07c9.contains("if (0u == _150)"));

        let s_002e = include_str!("../../../shaders/replace/002e93a6cc2aa355.compute.hlsl");
        assert!(s_002e.contains("if (0u == gl_LocalInvocationIndex)"));

        let s_1f1f = include_str!("../../../shaders/replace/1f1fbd86759b3da2.compute.hlsl");
        assert!(s_1f1f.contains("tree_sum()"));
        assert!(s_1f1f.contains("sqrt(max(far2, 0.0f))"));
    }

    /// The seven replacements that write or read the lamps' shadow atlases have both bytes from
    /// `lamp_shadow_byte.hlsli`: one that kept the console's own would read the others' wrong.
    #[test]
    fn the_lamp_shadow_atlases_have_one_layout() {
        for (name, text, tracer) in [
            ("07c9", include_str!("../../../shaders/replace/07c93bfb77fecebb.compute.hlsl"), true),
            ("96cc", include_str!("../../../shaders/replace/96ccb14ef981fd85.compute.hlsl"), true),
            ("0e64", include_str!("../../../shaders/replace/0e64f14fae060d04.compute.hlsl"), true),
            ("002e", include_str!("../../../shaders/replace/002e93a6cc2aa355.compute.hlsl"), true),
            ("dbdb", include_str!("../../../shaders/replace/dbdbf36298727135.compute.hlsl"), true),
            ("b1eb", include_str!("../../../shaders/replace/b1eb5db361c10621.compute.hlsl"), false),
            ("c078", include_str!("../../../shaders/replace/c07823591d4c66c0.compute.hlsl"), false),
        ] {
            assert!(text.contains("#include \"lamp_shadow_byte.hlsli\""), "{name}");
            // (the console's code: the age on top of six bits of the root)
            assert!(!text.lines().any(|l| l.contains("<< 6u) | ") && l.contains("63.0f")), "{name} packs");
            let count = |what: &str| text.matches(what).count();
            if tracer {
                assert_eq!(count("lamp_pack("), count("lamp_lit("), "{name}: a store of each for a pixel");
                assert_eq!(count("lamp_history("), count("lamp_history_age("), "{name}");
                assert!(count("lamp_history(") > 0 && count("lamp_lit(") > 0, "{name}");
            } else {
                assert_eq!(count("lamp_lit("), 2, "{name}");
                assert_eq!((count(">> 6u) & 3u"), count(">> 2u)) & 255u")), (0, 9), "{name} unpacks");
            }
        }
    }

    /// The text of every shipped replacement (and what they include), by file name.
    fn shipped() -> Vec<(String, String)> {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
        let mut all = Vec::new();
        for file in std::fs::read_dir(&folder).expect("the replacements' folder") {
            let path = file.expect("a file of the folder").path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name.ends_with(".hlsl") || name.ends_with(".hlsli") {
                all.push((name, std::fs::read_to_string(&path).expect("a replacement's text")));
            }
        }
        assert!(all.len() > 90, "{} files", all.len());
        all
    }

    /// What a ray query says of its committed triangle is read only where it has one. Read of a
    /// miss it is undefined, and AMD's RDNA 4 driver crashes on it, whether or not the program
    /// then uses the value. Every getter must stand in an `if` or behind a `?` that asks.
    #[test]
    fn a_ray_that_misses_is_asked_for_no_triangle() {
        let mut getters = 0;
        for (name, text) in shipped() {
            let lines: Vec<&str> = text.lines().map(|l| l.split("//").next().unwrap()).collect();
            for (at, line) in lines.iter().enumerate() {
                let asks = line.match_indices(".Committed").any(|(i, _)| !line[i..].starts_with(".CommittedStatus"));
                if !asks || line.trim_start().starts_with("#define") {
                    continue;
                }
                getters += 1;
                if line.contains(" ? ") {
                    continue;
                }
                // The `if` whose block this line is in.
                let (mut depth, mut open) = (0i32, at);
                while depth >= 0 && open > 0 {
                    open -= 1;
                    depth += lines[open].matches('}').count() as i32 - lines[open].matches('{').count() as i32;
                }
                let test = [lines[open.saturating_sub(1)], lines[open]].join(" ");
                let flag = |c: &str| {
                    // (a name given the status, or the status' test, just above)
                    lines[open.saturating_sub(60)..open]
                        .iter()
                        .any(|l| l.contains(&format!("{c} = ")) && l.contains(".CommittedStatus()"))
                };
                let asked = test.contains("CommittedStatus() == COMMITTED_TRIANGLE_HIT")
                    || test
                        .split_once("if (")
                        .is_some_and(|(_, c)| flag(c.split([' ', ')']).next().unwrap()));
                assert!(asked, "{name}:{}: {}", at + 1, line.trim());
            }
        }
        assert!(getters > 200, "{getters} getters found");
    }

    /// A light record names the structure its shadow rays go through by a slot of the view heap.
    /// The slot is traced only when the layer marked it as one: AMD's RDNA 2 follows any other
    /// view's bytes as addresses, and the card faults.
    #[test]
    fn only_a_slot_marked_as_a_structure_is_traced() {
        let mark = format!("SHIFT_STRUCTURE = 0x{:x}u;", larp_shader::emit::SHIFT_STRUCTURE);
        let mut picked = 0;
        for (name, text) in shipped() {
            if name == "trace_shadow_rays.hlsli" {
                assert!(text.contains(&mark), "{name} has another mark than {mark}");
            }
            let lines: Vec<&str> = text.lines().collect();
            for (at, line) in lines.iter().enumerate() {
                if line.contains("RaytracingAccelerationStructure ") && line.contains("ResourceDescriptorHeap[") {
                    picked += 1;
                    assert!(lines[at - 2].contains("if (shows_structure("), "{name}:{}", at + 1);
                }
            }
        }
        assert_eq!(picked, 6);
    }

    /// Dwords that lie together are read together: `uint3(b.Load<uint>(_1 * 4 + 0), b.Load<uint>((_1 + 1u)
    /// * 4 + 0), ..)` is one `Load3`.
    #[test]
    fn values_that_lie_together_are_read_at_once() {
        for (name, text) in shipped() {
            for (at, line) in text.lines().enumerate() {
                for n in 2..=4 {
                    for (k, open) in line.match_indices(&format!("uint{n}(")) {
                        let Some((view, rest)) = line[k + open.len()..].split_once(".Load<uint>(") else { continue };
                        let Some((base, _)) = rest.split_once(" * 4") else { continue };
                        let one = |i: usize| match i {
                            0 => format!("{view}.Load<uint>({base} * 4 + 0)"),
                            _ => format!("{view}.Load<uint>(({base} + {i}u) * 4 + 0)"),
                        };
                        let apart = (0..n).map(one).collect::<Vec<_>>().join(", ");
                        // (a base that is not capped may wrap, and stays as it was)
                        let capped = text.lines().any(|l| {
                            l.contains(&format!("uint {base} = min(")) && l.ends_with(") >> 2u;")
                        });
                        let found = line[k + open.len()..].starts_with(&apart);
                        assert!(!(found && capped), "{name}:{}: {}", at + 1, line.trim());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod steady_tests {
    use super::{form, load, read, steady_asked};

    const SOFT_LIGHT: &str = "34fb51b8a0312e82";

    #[test]
    fn the_steady_form_is_off_unless_asked_for() {
        assert!(steady_asked(Some(" 1 ")));
        for value in [None, Some(""), Some("0"), Some("off")] {
            assert!(!steady_asked(value), "{value:?}");
        }
    }

    /// On the build's own output, where there is one: the soft light alone has a steadier form,
    /// other code on the same bindings, and it is used only when asked for.
    #[test]
    fn the_soft_light_alone_has_a_steady_form() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-replace");
        if !dir.join("steady").is_dir() {
            eprintln!("{}: not built, not checked", dir.display());
            return;
        }
        let files = read(&dir).unwrap();
        let with: Vec<&str> = files.iter().filter(|(_, f)| f.steady.is_some()).map(|(k, _)| k.0.as_str()).collect();
        assert_eq!(with, [SOFT_LIGHT]);
        let own = &files[&(SOFT_LIGHT.to_owned(), "compute")];
        let steady = form(own, true);
        assert_eq!(form(own, false).bytes, load(&dir.join(format!("{SOFT_LIGHT}.compute.dxil"))).unwrap().1.bytes);
        assert_ne!(steady.bytes, own.bytes);
        let places = |f: &super::File| -> Vec<[u32; 4]> {
            f.bindings.iter().map(|b| [b.kind, b.space, b.lower, b.upper]).collect()
        };
        assert_eq!(places(steady), places(own));
    }

    /// The weight the steadier form gives a pixel's past, as its source has it: the title's for
    /// up to 8 frames, never less, and of a light that comes and goes every 32 frames at most
    /// half as much is left as with the title's.
    #[test]
    fn the_past_weighs_more_only_on_a_view_that_lasts() {
        let source = include_str!("../../../shaders/replace/34fb51b8a0312e82.compute.hlsl");
        assert!(source.contains("clampedHist = max(clampedHist, 4 * (clampedHist - 6));"));
        let weight = |n: i32| n.max(4 * (n - 6));
        // What a blend of 1 part in n leaves of a wave of 32 frames.
        let left = |n: i32| {
            let a = 1.0 / f64::from(n);
            let turn = std::f64::consts::TAU / 32.0;
            a / (a * a + 2.0 * (1.0 - a) * (1.0 - turn.cos())).sqrt()
        };
        for n in 1..=16 {
            assert!(weight(n) >= n);
            if n <= 8 {
                assert_eq!(weight(n), n);
            }
        }
        assert_eq!((weight(12), weight(16)), (24, 40));
        for n in [12, 16] {
            assert!(left(weight(n)) < 0.55 * left(n), "{n}: {} of {}", left(weight(n)), left(n));
        }
    }
}
