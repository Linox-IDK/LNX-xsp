//! The graphics card, and the upscaler files the package has for it.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Rtx50,
    Rtx40,
    /// 20 and 30: DLSS without its frame generation.
    Rtx,
    /// NVIDIA without DLSS.
    Nvidia,
    Amd,
    Intel,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Card {
    pub name: String,
    pub family: Family,
    pub vram_mb: u64,
    /// The maker's and the card's number, which its driver's entry carries too.
    pub device: Option<(u32, u32)>,
}

impl Family {
    pub fn of(vendor: u32, name: &str) -> Family {
        // Blood says (`blood/card.blood`); the Rust below without the DLL.
        crate::blood::family(vendor, name).unwrap_or_else(|| Family::of_in_rust(vendor, name))
    }

    pub(crate) fn of_in_rust(vendor: u32, name: &str) -> Family {
        match vendor {
            0x10de => match name.split_once("RTX ").map(|(_, model)| model) {
                // Four digits: 5060, 4070. Workstation cards (A4000) count as RTX.
                Some(m) if m.starts_with("50") => Family::Rtx50,
                Some(m) if m.starts_with("40") && m.as_bytes().get(3).is_some_and(u8::is_ascii_digit) => Family::Rtx40,
                Some(_) => Family::Rtx,
                None => Family::Nvidia,
            },
            0x1002 => Family::Amd,
            0x8086 => Family::Intel,
            _ => Family::Unknown,
        }
    }

    pub fn dlss(self) -> bool {
        matches!(self, Family::Rtx50 | Family::Rtx40 | Family::Rtx)
    }

    pub fn dlss_frames(self) -> bool {
        matches!(self, Family::Rtx50 | Family::Rtx40)
    }
}

/// One upscaler file of the package.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Runtime {
    pub kind: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub there: bool,
    pub version: Option<String>,
    /// Why this card does not use it.
    pub unused: Option<&'static str>,
}

pub fn runtimes(bin: &Path, family: Family) -> Vec<Runtime> {
    const FILES: [(&str, &str, &str, &str); 9] = [
        ("DLSS", "Super Resolution", "dlss", "nvngx_dlss.dll"),
        ("DLSS", "Ray Reconstruction", "dlss", "nvngx_dlssd.dll"),
        ("DLSS", "Frame Generation", "dlss", "nvngx_dlssg.dll"),
        ("DLSS", "Neural Rendering", "dlss", "nvngx_dlssnr.dll"),
        ("DLSS", "Frame Warp", "dlss", "nvngx_latewarp.dll"),
        ("FSR", "Loader", "fsr", "amd_fidelityfx_loader_dx12.dll"),
        ("FSR", "Upscaler", "fsr", "amd_fidelityfx_upscaler_dx12.dll"),
        ("FSR", "Frame Generation", "fsr", "amd_fidelityfx_framegeneration_dx12.dll"),
        ("XeSS", "Super Resolution", "xess", "libxess.dll"),
    ];
    FILES
        .iter()
        .map(|&(kind, name, folder, file)| {
            let path = bin.join(folder).join(file);
            let there = path.is_file();
            let unused = crate::blood::unused_reason(kind, file, family, there).unwrap_or_else(|| unused_in_rust(kind, file, family, there));
            Runtime { kind, name, file, there, version: there.then(|| version(&path)).flatten(), unused }
        })
        .collect()
}

/// Why a card does not use one of the package's upscaler files, if it does not.
pub(crate) fn unused_in_rust(kind: &str, file: &str, family: Family, there: bool) -> Option<&'static str> {
    match (file, family) {
        _ if kind == "FSR" => None,
        // Not part of the package: the player adds it, or does without.
        _ if kind == "XeSS" => (!there).then_some("optional, comes with Intel's XeSS SDK"),
        (_, f) if !f.dlss() => Some("needs a GeForce RTX card"),
        ("nvngx_dlssg.dll", f) if !f.dlss_frames() => Some("needs an RTX 40 or 50 card"),
        ("nvngx_dlssnr.dll", f) if f != Family::Rtx50 => Some("needs an RTX 50 card"),
        _ => None,
    }
}

/// Windows' file version record is not read here.
#[cfg(not(windows))]
fn version(_: &Path) -> Option<String> {
    None
}

/// The card NVIDIA's own tool names, where it is there.
#[cfg(not(windows))]
pub fn detect() -> Card {
    let asked = crate::win::quiet(Path::new("nvidia-smi"), &["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"], None);
    let line = asked.ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    match line.lines().next().and_then(|l| l.rsplit_once(',')) {
        Some((name, mb)) => Card { family: Family::of(0x10de, name.trim()), name: name.trim().into(), vram_mb: mb.trim().parse().unwrap_or(0), device: None },
        None => Card { name: String::new(), family: Family::Unknown, vram_mb: 0, device: None },
    }
}

/// A library's file version.
#[cfg(windows)]
fn version(path: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
    use windows::core::{HSTRING, w};
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: the block is as large as asked for, and the record is read while it lives.
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&name, None, size, block.as_mut_ptr().cast()).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(block.as_ptr().cast(), w!("\\"), &mut at, &mut len).as_bool() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (ms, ls) = (v.dwFileVersionMS, v.dwFileVersionLS);
        Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF))
    }
}

/// The card with the most memory of its own, which the game takes too.
#[cfg(windows)]
pub fn detect() -> Card {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    let mut best = Card { name: String::new(), family: Family::Unknown, vram_mb: 0, device: None };
    // SAFETY: plain COM calls on objects held here.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return best };
        for n in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(n) else { break };
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let vram_mb = d.DedicatedVideoMemory as u64 / (1024 * 1024);
            if best.name.is_empty() || vram_mb > best.vram_mb {
                let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                let name = String::from_utf16_lossy(&d.Description[..end]).trim().to_owned();
                best = Card { family: Family::of(d.VendorId, &name), name, vram_mb, device: Some((d.VendorId, d.DeviceId)) };
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_told_apart_by_what_they_can_do() {
        for (vendor, name, family) in [
            (0x10de, "NVIDIA GeForce RTX 5060 Ti", Family::Rtx50),
            (0x10de, "NVIDIA GeForce RTX 4070 Laptop GPU", Family::Rtx40),
            (0x10de, "NVIDIA GeForce RTX 3080", Family::Rtx),
            (0x10de, "NVIDIA RTX A4000", Family::Rtx),
            (0x10de, "NVIDIA GeForce GTX 1660", Family::Nvidia),
            (0x1002, "AMD Radeon RX 7800 XT", Family::Amd),
            (0x8086, "Intel(R) Arc(TM) A770", Family::Intel),
            (0, "", Family::Unknown),
        ] {
            assert_eq!(Family::of(vendor, name), family, "{name}");
        }
    }

    #[test]
    fn files_are_reported_there_missing_or_not_for_this_card() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("dlss")).unwrap();
        std::fs::write(dir.path().join(r"dlss/nvngx_dlss.dll"), "x").unwrap();
        let all = runtimes(dir.path(), Family::Rtx50);
        let find = |f: &str| all.iter().find(|r| r.file == f).unwrap().clone();
        assert!(find("nvngx_dlss.dll").there && find("nvngx_dlss.dll").unused.is_none());
        assert_eq!(find("nvngx_dlss.dll").version, None, "not a real library");
        assert!(find("libxess.dll").unused.is_some_and(|why| why.starts_with("optional")), "not one that is missing");
        assert!(!find("nvngx_dlssg.dll").there);
        let amd = runtimes(dir.path(), Family::Amd);
        assert!(amd.iter().filter(|r| r.kind == "DLSS").all(|r| r.unused.is_some()));
        assert!(amd.iter().filter(|r| r.kind == "FSR").all(|r| r.unused.is_none()));
    }
}
