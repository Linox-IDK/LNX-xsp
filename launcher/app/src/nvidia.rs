//! The NVIDIA driver setting the game needs, read and written by the
//! package's own script (`bin\nvidia-profile.ps1`). Reading needs nothing;
//! writing needs administrator rights, which Windows asks the player for.

use crate::install::Install;
use crate::win;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// No NVIDIA driver, or an older package without the script.
    None,
    Set,
    Missing,
    Unknown,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Status {
    pub state: State,
    pub why: String,
    /// The player said no to it earlier.
    pub refused: bool,
}

fn script(i: &Install) -> PathBuf {
    i.root.join("bin").join("nvidia-profile.ps1")
}

/// The answer kept from earlier: not asked again at each start after a no.
fn answer(i: &Install) -> PathBuf {
    i.script.home.join("nvidia-asked.txt")
}

pub fn status(i: &Install) -> Status {
    let refused = fs::read_to_string(answer(i)).is_ok_and(|t| t.contains("no"));
    let new = |state, why: &str| Status { state, why: why.trim().into(), refused };
    if !win::system("nvapi64.dll").is_file() || !script(i).is_file() {
        return new(State::None, "");
    }
    let script = script(i).display().to_string();
    match win::quiet(&win::powershell(), &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &script, "-Status"], None) {
        Ok(out) => {
            let why = String::from_utf8_lossy(&out.stdout);
            new(
                match out.status.code() {
                    Some(0) => State::Set,
                    Some(1) => State::Missing,
                    _ => State::Unknown,
                },
                &why,
            )
        }
        Err(e) => new(State::Unknown, &e.to_string()),
    }
}

pub fn remember(i: &Install, yes: bool) -> Result<(), String> {
    let line = format!("answered: {}\r\n", if yes { "yes" } else { "no" });
    fs::create_dir_all(&i.script.home).and_then(|()| fs::write(answer(i), line)).map_err(|e| e.to_string())
}

/// powershell.exe's arguments for the run as administrator.
fn arguments(i: &Install, remove: bool) -> String {
    // A path cannot have a quote in it, so this cannot end early.
    format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\"{}", script(i).display(), if remove { " -Remove" } else { "" })
}

/// Sets the setting, or takes it back out.
pub fn write(i: &Install, remove: bool) -> Result<Status, String> {
    if !script(i).is_file() {
        return Err("bin\\nvidia-profile.ps1 is missing: unpack the package again".into());
    }
    match win::elevated(&win::powershell(), &arguments(i, remove))? {
        None => return Err("nothing was changed: Windows' question was answered with No".into()),
        Some(0) => remember(i, !remove)?,
        Some(3) => return Err("the driver did not keep the setting. In the NVIDIA App, turn off automatic game optimization, then try again".into()),
        Some(code) => return Err(format!("the driver setting could not be changed (error {code})")),
    }
    Ok(status(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_is_remembered_and_the_script_is_named_whole() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a b");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join(r"bin/launch.ps1"), "").unwrap();
        let i = Install::open(&root, dir.path()).unwrap();
        // No script: nothing is run.
        assert_eq!((status(&i).state, status(&i).refused), (State::None, false));
        assert!(write(&i, false).is_err());
        remember(&i, false).unwrap();
        assert!(status(&i).refused);
        remember(&i, true).unwrap();
        assert!(!status(&i).refused);
        #[cfg(windows)]
        assert!(arguments(&i, true).ends_with("a b\\bin\\nvidia-profile.ps1\" -Remove"));
    }
}
