//! "Copy my PC info": the few lines a player pastes when asking for help.
//! No names and no paths are in them.

use crate::check;

/// A graphics card and its driver.
pub struct Gpu {
    pub name: String,
    /// Windows' number of the driver.
    pub driver: String,
    pub vram_mb: u64,
}

#[derive(Default)]
pub struct Facts {
    pub version: String,
    /// Windows' `ProductName` and `CurrentBuildNumber`.
    pub product: String,
    pub build: String,
    pub cpu: String,
    pub ram: u64,
    /// What may be committed: RAM and page file together.
    pub commit: u64,
    pub gpus: Vec<Gpu>,
    pub series_s: bool,
    pub size: String,
    pub free_shaders: Option<u64>,
    pub free_game: Option<u64>,
    /// Why the last run ended badly, if it did.
    pub last_run: Option<String>,
}

/// Windows' name as a player knows it: Windows 11 still calls itself 10.
pub fn windows_name(product: &str, build: &str) -> String {
    if product.is_empty() {
        return "Windows".into();
    }
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        return product.replacen("Windows 10", "Windows 11", 1);
    }
    product.into()
}

pub fn text(f: &Facts) -> String {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::pc_text(f).unwrap_or_else(|| text_in_rust(f))
}

pub(crate) fn text_in_rust(f: &Facts) -> String {
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    let mut out = vec![format!("LNX-xsp {}", f.version), windows_name(&f.product, &f.build)];
    if !f.build.is_empty() {
        out[1] += &format!(", build {}", f.build);
    }
    if !f.cpu.trim().is_empty() {
        out.push(format!("CPU: {}", f.cpu.trim()));
    }
    if f.ram > 0 {
        out.push(format!("RAM: {:.1} GB, page file {:.1} GB", gb(f.ram), gb(f.commit.saturating_sub(f.ram))));
    }
    for g in &f.gpus {
        let vram = if g.vram_mb > 0 { format!(", {} GB", (g.vram_mb + 512) / 1024) } else { String::new() };
        let driver = g.name.contains("NVIDIA").then(|| check::nvidia_number(&g.driver)).flatten();
        out.push(format!("GPU: {}{vram}, driver {}", g.name, driver.as_ref().unwrap_or(&g.driver)));
    }
    out.push(format!("Play: Series {}, {}", if f.series_s { "S" } else { "X" }, f.size));
    let free: Vec<String> = [(f.free_shaders, "for shaders"), (f.free_game, "on the game's drive")]
        .into_iter()
        .filter_map(|(bytes, on)| bytes.map(|b| format!("{:.0} GB {on}", gb(b))))
        .collect();
    if !free.is_empty() {
        out.push(format!("Free space: {}", free.join(", ")));
    }
    out.push(format!("Last run: {}", f.last_run.as_deref().unwrap_or("no crash noted")));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(name: &str, driver: &str, vram_mb: u64) -> Gpu {
        Gpu { name: name.into(), driver: driver.into(), vram_mb }
    }

    #[test]
    fn windows_11_is_not_called_10() {
        assert_eq!(windows_name("Windows 10 Pro", "26100"), "Windows 11 Pro");
        assert_eq!(windows_name("Windows 10 Home", "22000"), "Windows 11 Home");
        assert_eq!(windows_name("Windows 10 Pro", "19045"), "Windows 10 Pro");
        assert_eq!(windows_name("", "26100"), "Windows");
    }

    #[test]
    fn the_lines_to_paste() {
        let f = Facts {
            version: "2.1.1".into(),
            product: "Windows 10 Pro".into(),
            build: "26100".into(),
            cpu: "AMD Ryzen 5 9600X 6-Core Processor ".into(),
            ram: 31 << 30,
            commit: 63 << 30,
            gpus: vec![gpu("NVIDIA GeForce RTX 5060 Ti", "32.0.16.1664", 8192), gpu("AMD Radeon(TM) Graphics", "31.0.1.1", 0)],
            series_s: true,
            size: "1920x1080".into(),
            free_shaders: Some(120 << 30),
            free_game: Some(40 << 30),
            last_run: Some("Your PC ran out of memory.".into()),
        };
        assert_eq!(
            text(&f),
            "LNX-xsp 2.1.1\n\
             Windows 11 Pro, build 26100\n\
             CPU: AMD Ryzen 5 9600X 6-Core Processor\n\
             RAM: 31.0 GB, page file 32.0 GB\n\
             GPU: NVIDIA GeForce RTX 5060 Ti, 8 GB, driver 616.64\n\
             GPU: AMD Radeon(TM) Graphics, driver 31.0.1.1\n\
             Play: Series S, 1920x1080\n\
             Free space: 120 GB for shaders, 40 GB on the game's drive\n\
             Last run: Your PC ran out of memory."
        );
    }

    #[test]
    fn what_is_not_known_is_left_out() {
        let f = Facts { version: "2.1.1".into(), series_s: false, size: "2560x1440".into(), ..Facts::default() };
        assert_eq!(text(&f), "LNX-xsp 2.1.1\nWindows\nPlay: Series X, 2560x1440\nLast run: no crash noted");
    }
}
