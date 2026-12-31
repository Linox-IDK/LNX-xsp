//! The package's folder, and where its start script keeps things. The
//! script is read rather than its paths repeated here, so that the launcher
//! edits the files the game will read.

use crate::disk;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};

fn find<'a>(pattern: &str, text: &'a str) -> Option<&'a str> {
    Regex::new(pattern).unwrap().captures(text)?.get(1).map(|m| m.as_str())
}

/// Every `'...'` of `text`, or every match of `pattern`'s group.
fn all(pattern: &str, text: &str) -> Vec<String> {
    Regex::new(pattern).unwrap().captures_iter(text).map(|c| c[1].to_owned()).collect()
}

/// What `bin\launch.ps1` says.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// Saves, settings and logs.
    pub home: PathBuf,
    /// The file that names the shader cache's folder.
    pub cache_pick: PathBuf,
    /// options.ini's frame rate wins over settings.ini's at every start.
    pub rate_from_options: bool,
    /// The frame rates it takes; any other in options.ini stops the start.
    pub rates: Vec<String>,
    /// The keys of options.ini it reads.
    pub options: Vec<String>,
    /// It has `-Safe` (starts without the extra switches).
    pub safe: bool,
}

impl Script {
    pub fn read(text: &str, appdata: &Path) -> Script {
        // Blood reads it (`blood/script.blood`); the patterns below without the DLL.
        let Some(said) = crate::blood::read_script(text) else { return Script::read_in_rust(text, appdata) };
        let path = |(plain, under): (Option<String>, Option<String>)| {
            // Written with Windows' separator, whatever reads it.
            plain.map(PathBuf::from).or_else(|| under.map(|p| appdata.join(p.replace('\\', std::path::MAIN_SEPARATOR_STR))))
        };
        let home = path(said.home).unwrap_or_else(|| appdata.join("GimzzyLarp"));
        Script {
            cache_pick: path(said.pick).unwrap_or_else(|| home.join("cache-dir.txt")),
            home,
            rate_from_options: said.rate_from_options,
            rates: said.rates,
            options: said.options,
            safe: said.safe,
        }
    }

    pub(crate) fn read_in_rust(text: &str, appdata: &Path) -> Script {
        // `$name = 'D:\folder'`, or `Join-Path $env:APPDATA 'folder'`.
        let path = |name: &str| {
            find(&format!(r"(?m)^\s*\${name}\s*=\s*'([^']+)'"), text).map(PathBuf::from).or_else(|| {
                // Written with Windows' separator, whatever reads it.
                find(&format!(r"(?m)^\s*\${name}\s*=\s*Join-Path\s+\$env:APPDATA\s+'([^']+)'"), text)
                    .map(|p| appdata.join(p.replace('\\', std::path::MAIN_SEPARATOR_STR)))
            })
        };
        let home = path("home_").unwrap_or_else(|| appdata.join("GimzzyLarp"));
        Script {
            cache_pick: path("pick").unwrap_or_else(|| home.join("cache-dir.txt")),
            home,
            rate_from_options: text.contains("$env:LARP_FRAME_RATE = $opt["),
            rates: find(r"\$opt\['frame_rate'\]\s+-notin\s+([^)]*)\)", text).map(|l| all(r"'([^']*)'", l)).unwrap_or_default(),
            options: find(r"(?m)^\s*\$opt\s*=\s*@\{([^}]*)\}", text).map(|l| all(r"(\w+)\s*=", l)).unwrap_or_default(),
            safe: text.contains("[switch]$Safe"),
        }
    }
}

/// The game as its own config names it: the executable and the title's ID.
pub fn game_config(xml: &str) -> Option<(String, String)> {
    // Blood says (`blood/`); the Rust below without the DLL.
    crate::blood::game_config(xml).unwrap_or_else(|| game_config_in_rust(xml))
}

pub(crate) fn game_config_in_rust(xml: &str) -> Option<(String, String)> {
    let exe = find(r#"<Executable\b[^>]*?\bName\s*=\s*"([^"/\\:]+)""#, xml)?;
    let id = find(r"<TitleId>\s*([0-9A-Fa-f]{8})\s*</TitleId>", xml)?;
    Some((exe.to_owned(), id.to_ascii_uppercase()))
}

/// The file of `dir` called `name` in any case, as Windows would find it.
fn named(dir: &Path, name: &str) -> PathBuf {
    let plain = dir.join(name);
    if plain.exists() {
        return plain;
    }
    let other = fs::read_dir(dir).ok().and_then(|all| all.flatten().find(|e| e.file_name().eq_ignore_ascii_case(name)));
    other.map_or(plain, |e| e.path())
}

/// A one-line file's path.
fn named_path(file: &Path) -> Option<String> {
    let text = disk::read(file).ok()?;
    let text = String::from_utf8_lossy(&text);
    let line = text.trim_start_matches('\u{FEFF}').lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// The package: the folder with `bin\launch.ps1`.
#[derive(Debug, Clone)]
pub struct Install {
    pub root: PathBuf,
    pub script: Script,
}

impl Install {
    pub fn open(root: &Path, appdata: &Path) -> Result<Install, String> {
        let file = root.join("bin").join("launch.ps1");
        let text = disk::read(&file).map_err(|_| format!("no bin\\launch.ps1 in {}", root.display()))?;
        Ok(Install { root: root.to_owned(), script: Script::read(&String::from_utf8_lossy(&text), appdata) })
    }

    /// The game's folder, if game-dir.txt names one.
    pub fn game_dir(&self) -> Option<PathBuf> {
        named_path(&self.root.join("game-dir.txt")).map(PathBuf::from)
    }

    /// The game's executable and title ID, or why it cannot start.
    pub fn game(&self) -> Result<(PathBuf, String), String> {
        Self::check_game_dir(&self.game_dir().ok_or("no game folder chosen yet")?)
    }

    /// The game in `dir`, or why there is none.
    pub fn check_game_dir(dir: &Path) -> Result<(PathBuf, String), String> {
        let xml = disk::read(named(dir, "MicrosoftGame.config"))
            .map_err(|_| format!("{} is not the game's folder: it has no MicrosoftGame.config", dir.display()))?;
        let (exe, id) = game_config(&String::from_utf8_lossy(&xml)).ok_or("MicrosoftGame.config names no game")?;
        let exe = dir.join(exe);
        if !exe.is_file() {
            return Err(format!("the game's program is missing: {}", exe.display()));
        }
        Ok((exe, id))
    }

    pub fn data(&self) -> PathBuf {
        self.script.home.join("data")
    }

    /// The settings file of the game, there yet or not.
    pub fn settings_file(&self) -> Option<PathBuf> {
        if let Ok((_, id)) = self.game() {
            return Some(self.data().join(id).join("settings.ini"));
        }
        // No game to ask: the one there is, if it is the only one.
        let mut there = fs::read_dir(self.data()).ok()?.flatten().map(|e| e.path().join("settings.ini")).filter(|f| f.is_file());
        there.next().filter(|_| there.next().is_none())
    }

    /// Why settings cannot be saved yet, if so: the first start copies an
    /// older version's saves in only while there is no data folder.
    pub fn settings_blocked(&self) -> Option<String> {
        (!self.data().exists() && self.root.join("data").exists())
            .then(|| "start the game once first: that brings your older saves over, then settings can be saved here".into())
    }

    /// The shader cache's folder, if it was chosen and its drive is there.
    pub fn cache(&self) -> Option<PathBuf> {
        let named = named_path(&self.script.cache_pick)?;
        if named == "default" {
            return Some(self.root.join("cache"));
        }
        let path = PathBuf::from(named);
        path.ancestors().last().is_some_and(Path::is_dir).then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OURS: &str = r#"
$pick = Join-Path $env:APPDATA 'Layer\cache-dir.txt'
$opt = @{ frame_rate = '60'; stream_budget = 'default'; detailed_log = 'off' }
param([switch]$Intro, [switch]$Safe)
if ($opt['frame_rate'] -notin '30', '40', '60') {
$home_ = Join-Path $env:APPDATA 'Layer'
"#;
    #[cfg(windows)]
    const TEST: &str = r#"
$pick = 'X:\t\appdata\cache-dir.txt'
$opt = @{ frame_rate = '60'; keyboard = 'on' }
if ($FrameRate -notin '1') {
if ($opt['frame_rate'] -notin '30', '40', '60', '90') {
$home_ = 'X:\t\appdata'
$env:LARP_FRAME_RATE = $opt['frame_rate']
"#;

    #[cfg(windows)]
    #[test]
    fn the_script_says_where_things_are() {
        let s = Script::read(OURS, Path::new(r"C:\A"));
        assert_eq!(s.home, Path::new(r"C:\A\Layer"));
        assert_eq!(s.cache_pick, Path::new(r"C:\A\Layer\cache-dir.txt"));
        assert_eq!(s.options, ["frame_rate", "stream_budget", "detailed_log"]);
        assert!(s.safe && !s.rate_from_options);
        let t = Script::read(TEST, Path::new(r"C:\A"));
        assert_eq!(t.home, Path::new(r"X:\t\appdata"));
        assert_eq!(t.rates, ["30", "40", "60", "90"]);
        assert!(t.rate_from_options && !t.safe);
    }

    /// The script of this source tree, so that a change there that the launcher would misread shows.
    #[test]
    fn the_script_shipped_with_this_source_is_understood() {
        let s = Script::read(include_str!("../../bin/launch.ps1"), Path::new(r"C:\A"));
        assert!(s.home.starts_with(r"C:\A") && s.home != Path::new(r"C:\A"));
        assert_eq!(s.cache_pick, s.home.join("cache-dir.txt"));
        assert_eq!(s.rates, ["30", "40", "60"]);
        assert!(s.options.iter().any(|o| o == "stream_budget"));
        assert!(s.safe);
    }

    const CONFIG: &str = r#"<Game><TitleId>0A1B2C3D</TitleId><ExecutableList>
        <Executable Id="A" Name="title.exe"/></ExecutableList></Game>"#;

    #[test]
    fn the_games_config_names_its_executable() {
        assert_eq!(game_config(CONFIG), Some(("title.exe".into(), "0A1B2C3D".into())));
        assert_eq!(game_config("<Game/>"), None);
        assert_eq!(game_config(&CONFIG.replace("0A1B2C3D", "..\\..")), None);
        assert_eq!(game_config(&CONFIG.replace("title.exe", "..\\x.exe")), None);
    }

    fn package() -> (tempfile::TempDir, Install) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("pkg");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join(r"bin/launch.ps1"), OURS).unwrap();
        let i = Install::open(&root, &dir.path().join("roaming")).unwrap();
        (dir, i)
    }

    #[test]
    fn a_folder_without_the_start_script_is_not_a_package() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Install::open(dir.path(), dir.path()).is_err());
    }

    #[test]
    fn the_settings_file_is_found_by_the_games_id() {
        let (dir, i) = package();
        assert!(i.game().is_err());
        let game = dir.path().join("game");
        fs::create_dir_all(&game).unwrap();
        assert!(Install::check_game_dir(&game).is_err());
        fs::write(game.join("MicrosoftGame.Config"), CONFIG).unwrap();
        assert!(Install::check_game_dir(&game).is_err(), "no executable");
        fs::write(game.join("title.exe"), "").unwrap();
        fs::write(i.root.join("game-dir.txt"), format!("\u{FEFF}{}\r\n", game.display())).unwrap();
        assert_eq!(i.game().unwrap(), (game.join("title.exe"), "0A1B2C3D".into()));
        assert_eq!(i.settings_file().unwrap(), i.data().join(r"0A1B2C3D/settings.ini"));
    }

    #[test]
    fn saves_of_an_older_version_hold_back_a_first_settings_file() {
        let (_dir, i) = package();
        assert_eq!(i.settings_blocked(), None);
        fs::create_dir_all(i.root.join("data")).unwrap();
        assert!(i.settings_blocked().is_some());
        fs::create_dir_all(i.data()).unwrap();
        assert_eq!(i.settings_blocked(), None);
    }

    #[test]
    fn the_cache_is_where_the_script_would_look() {
        let (dir, i) = package();
        assert_eq!(i.cache(), None);
        fs::create_dir_all(&i.script.home).unwrap();
        fs::write(&i.script.cache_pick, "default\r\n").unwrap();
        assert_eq!(i.cache().unwrap(), i.root.join("cache"));
        let other = dir.path().join("elsewhere");
        fs::write(&i.script.cache_pick, other.display().to_string()).unwrap();
        assert_eq!(i.cache().unwrap(), other);
    }
}
