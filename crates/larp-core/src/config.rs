//! Where the user's files live: each from its environment variable, else
//! the default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`LARP_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`LARP_CACHE_DIR`). Always outside the
    /// repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep, persistent local storage
    /// (`LARP_DATA_DIR`). Never inside the cache, which may be deleted at
    /// any time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let env_path = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let cache_dir = env_path("LARP_CACHE_DIR").map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path("LARP_DATA_DIR").map_or_else(default_data_dir, Ok)?;
        Ok(Config { game_dir: env_path("LARP_GAME_DIR"), cache_dir, data_dir })
    }

    /// Returns `<cache>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn cache_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.cache_dir, sub)
    }

    /// Returns `<data>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn data_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.data_dir, sub)
    }
}

fn subdir(root: &Path, sub: &str) -> Result<PathBuf> {
    let dir = root.join(sub);
    ensure_outside_repo(&dir)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// Where saves and settings live without `LARP_DATA_DIR`: `%APPDATA%/GimzzyLarp/data`, the folder
/// the launch scripts name (elsewhere [`default_dir`]).
fn default_data_dir() -> Result<PathBuf> {
    let old = default_dir("data");
    let Some(roaming) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) else {
        return old;
    };
    let new = PathBuf::from(roaming).join("GimzzyLarp").join("data");
    Ok(match old {
        Ok(old) => adopt(&old, new),
        Err(_) => new,
    })
}

/// `new`, with the saves of `old` (where builds up to V4.5.1 kept them without a launch script)
/// copied there if it does not exist yet. `old` is left as it is, and is used if the copy fails.
fn adopt(old: &Path, new: PathBuf) -> PathBuf {
    if new.exists() || !old.is_dir() {
        return new;
    }
    let part = new.with_file_name("data.copying");
    // (a copy a stopped start left half done)
    let _ = std::fs::remove_dir_all(&part);
    match copy_tree(old, &part).and_then(|()| std::fs::rename(&part, &new)) {
        Ok(()) => {
            eprintln!("saves: copied from {} to {}", old.display(), new.display());
            new
        }
        Err(e) => {
            eprintln!("saves: not copied to {} ({e}); still using {}", new.display(), old.display());
            old.to_path_buf()
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// `%LOCALAPPDATA%/larp/<name>` (elsewhere the XDG or home cache).
fn default_dir(name: &str) -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("cannot determine a user directory; set LARP_CACHE_DIR and LARP_DATA_DIR")?;
    Ok(base.join("larp").join(name))
}

#[cfg(test)]
mod save_folder_tests {
    use super::adopt;

    #[test]
    fn old_saves_are_copied_once_and_never_over_new_ones() {
        let root = std::env::temp_dir().join(format!("larp-saves-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old, new) = (root.join("larp/data"), root.join("GimzzyLarp/data"));
        // Nothing to copy: the new folder is named all the same.
        assert_eq!(adopt(&old, new.clone()), new);
        assert!(!new.exists());
        std::fs::create_dir_all(old.join("title/storage")).unwrap();
        std::fs::write(old.join("title/storage/save"), b"old").unwrap();
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        assert_eq!(adopt(&old, new.clone()), new);
        assert_eq!(std::fs::read(new.join("title/storage/save")).unwrap(), b"old");
        assert!(old.join("title/storage/save").exists());
        // A new folder that is there stays as it is.
        std::fs::write(new.join("title/storage/save"), b"newer").unwrap();
        assert_eq!(adopt(&old, new.clone()), new);
        assert_eq!(std::fs::read(new.join("title/storage/save")).unwrap(), b"newer");
        let _ = std::fs::remove_dir_all(&root);
    }
}
