// GIMZZY - modified build. SPDX-License-Identifier: GPL-3.0-or-later
//! The top of a run's log: which build on what PC, started how. Written for
//! whoever reads the log, person or program: one fact to a line, its name
//! first.

use crate::sticks::Sticks;

/// What the header says of the PC. Empty or 0 where Windows did not say.
#[derive(Debug, Clone, Default)]
pub struct Pc {
    pub windows: String,
    pub processor: String,
    pub threads: usize,
    pub avx2: bool,
    /// Bytes of RAM, of it free now, and what may be committed (RAM and page
    /// file).
    pub ram: u64,
    pub free: u64,
    pub commit: u64,
    pub sticks: Option<Sticks>,
}

/// This PC. All unknown off Windows.
#[cfg(not(windows))]
pub fn pc() -> Pc {
    Pc::default()
}

/// This PC, as Windows and the firmware tell it.
#[cfg(windows)]
pub fn pc() -> Pc {
    use windows_sys::Win32::System::SystemInformation::{GetSystemFirmwareTable, GlobalMemoryStatusEx, MEMORYSTATUSEX, RSMB};

    let now = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let windows = read(now, "CurrentBuildNumber").map_or_else(String::new, |build| {
        // Windows 11 still calls itself 10 everywhere but in this number.
        let name = if build.parse::<u32>().is_ok_and(|b| b >= 22_000) { 11 } else { 10 };
        let release = read(now, "DisplayVersion").map(|v| format!(", {v}")).unwrap_or_default();
        format!("{name} (build {build}{release})")
    });
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the record's size is set in it.
    unsafe { GlobalMemoryStatusEx(&mut memory) };
    // SAFETY: without a buffer the call only says how long the table is.
    let long = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    let mut table = vec![0u8; long as usize];
    // SAFETY: the buffer's own length is passed with it.
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, table.as_mut_ptr(), long) };
    Pc {
        windows,
        processor: read(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default(),
        threads: std::thread::available_parallelism().map_or(0, usize::from),
        avx2: std::arch::is_x86_feature_detected!("avx2"),
        ram: memory.ullTotalPhys,
        free: memory.ullAvailPhys,
        commit: memory.ullTotalPageFile,
        // Windows puts 8 bytes of its own before the table.
        sticks: table.get(8..got.min(long) as usize).and_then(crate::sticks::sticks),
    }
}

/// A text value of `HKEY_LOCAL_MACHINE`, without its ending zero.
#[cfg(windows)]
fn read(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(key), wide(name));
    let mut out = [0u16; 256];
    let mut bytes = size_of_val(&out) as u32;
    // SAFETY: the names end with a zero, and `bytes` is the buffer's size.
    let failed = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), out.as_mut_ptr().cast(), &mut bytes)
    };
    (failed == 0).then(|| String::from_utf16_lossy(&out[..(bytes as usize / 2).saturating_sub(1)]).trim().to_owned())
}

/// The switches someone set for this run, as `NAME=value` by name: not those
/// in `defaulted`, and `LNX_X` once, not also as the `LARP_X` made from it.
/// The IDs of owned add-ons are never written.
pub fn switches(env: &[(String, String)], defaulted: &[String]) -> Vec<String> {
    let value = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    let mut all: Vec<String> = env
        .iter()
        .filter(|(k, v)| {
            let mirrored = k.strip_prefix("LARP_").is_some_and(|rest| value(&format!("LNX_{rest}")) == Some(v));
            (k.starts_with("LARP_") || k.starts_with("LNX_")) && !mirrored && !defaulted.contains(k)
        })
        .map(|(k, v)| format!("{k}={}", if k.ends_with("_OWNED") { "(hidden)" } else { v }))
        .collect();
    all.sort();
    all
}

pub fn header(build: &str, pc: &Pc, command: &[String], set: &[String]) -> String {
    let known = |text: &str| if text.is_empty() { "unknown".to_owned() } else { text.to_owned() };
    let processor = match pc.threads {
        0 => known(&pc.processor),
        n => format!("{}, {n} threads, AVX2 {}", known(&pc.processor), if pc.avx2 { "yes" } else { "NO" }),
    };
    let gb = |bytes: u64| format!("{:.1} GB", bytes as f64 / f64::from(1 << 30));
    let memory = if pc.ram == 0 {
        "unknown".to_owned()
    } else {
        let modules = match pc.sticks {
            Some(s) if s.alone() => " in 1 module (single channel)".to_owned(),
            Some(s) if s.removable => format!(" in {} modules", s.count),
            _ => String::new(),
        };
        format!("{} of RAM{modules}, {} free; {} with the page file", gb(pc.ram), gb(pc.free), gb(pc.commit))
    };
    let command: Vec<String> = command.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect();
    let switches = match set.len() {
        0 => "  switches set by you or the launcher: none".to_owned(),
        n => listed_down(&format!("  switches set by you or the launcher: {n}"), set),
    };
    [
        format!("this run: {build}"),
        format!("  windows   : {}", known(&pc.windows)),
        format!("  processor : {processor}"),
        format!("  memory    : {memory}"),
        format!("  command   : {}", command.join(" ")),
        switches,
        "  how to read: time (UTC), level, thread, part, then \"subject: what happened\". WARN and ERROR are the lines to look at first.".to_owned(),
    ]
    .join("\n")
}

/// `head`, then one item to a line.
fn listed_down(head: &str, items: &[String]) -> String {
    items.iter().fold(head.to_owned(), |out, item| format!("{out}\n    {item}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn only_the_switches_that_were_set_are_listed_and_addons_stay_private() {
        let env = [
            ("LARP_RESOLUTION", "1920x1080"),
            ("LNX_FPS_MODE", "0"),
            ("LARP_FPS_MODE", "0"),
            ("LARP_HEAP_AHEAD", "1"),
            ("LARP_OWNED", "123,456"),
            ("PATH", "x"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()));
        let set = switches(&env, &["LARP_HEAP_AHEAD".to_owned()]);
        assert_eq!(set, ["LARP_OWNED=(hidden)", "LARP_RESOLUTION=1920x1080", "LNX_FPS_MODE=0"]);
    }

    #[test]
    fn the_header_names_the_build_the_pc_and_the_command() {
        let pc = Pc {
            windows: "10.0 build 26100".into(),
            processor: "AMD Ryzen 5 9600X".into(),
            threads: 12,
            avx2: true,
            ram: 32 * GB - GB / 10,
            free: 20 * GB,
            commit: 48 * GB,
            sticks: Some(Sticks { count: 1, removable: true }),
        };
        let command = ["run".to_owned(), r"C:\Games\my game\game.exe".to_owned()];
        let text = header("LNX-xsp 2.1.1, source abc1234", &pc, &command, &["LARP_X=1".to_owned()]);
        for part in [
            "this run: LNX-xsp 2.1.1, source abc1234",
            "windows   : 10.0 build 26100",
            "processor : AMD Ryzen 5 9600X, 12 threads, AVX2 yes",
            "memory    : 31.9 GB of RAM in 1 module (single channel), 20.0 GB free; 48.0 GB with the page file",
            "command   : run \"C:\\Games\\my game\\game.exe\"",
            "switches set by you or the launcher: 1",
            "\n    LARP_X=1",
            "WARN and ERROR",
        ] {
            assert!(text.contains(part), "no {part:?} in:\n{text}");
        }
    }

    #[test]
    fn what_windows_did_not_say_is_called_unknown_not_zero() {
        let text = header("LNX-xsp", &Pc::default(), &[], &[]);
        assert!(text.contains("windows   : unknown") && text.contains("memory    : unknown"), "{text}");
        assert!(!text.contains("0.0 GB") && !text.contains("0 threads"), "{text}");
        assert!(text.contains("switches set by you or the launcher: none"), "{text}");
    }
}
