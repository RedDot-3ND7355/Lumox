//! Where Lumox keeps its files, and small JSON load/save helpers.
//!
//! Windows: `%LOCALAPPDATA%\Lumox`. Elsewhere: `$XDG_DATA_HOME/lumox` or `~/.local/share/lumox`.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use tracing::warn;

pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Lumox"));
    }
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(base).join("lumox"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/lumox"))
}

/// Read `name` from the data folder. Missing or unreadable files give `None`.
pub fn load_json<T: DeserializeOwned>(name: &str) -> Option<T> {
    let path = data_dir()?.join(name);
    let bytes = std::fs::read(&path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            warn!("Ignoring unreadable {}: {error}", path.display());
            None
        }
    }
}

/// Write `value` to `name` in the data folder (via a temp file, so a crash
/// never leaves a half-written file).
pub fn save_json<T: Serialize>(name: &str, value: &T) {
    let Some(dir) = data_dir() else { return };
    let result = std::fs::create_dir_all(&dir)
        .and_then(|_| serde_json::to_vec_pretty(value).map_err(std::io::Error::other))
        .and_then(|bytes| {
            let path = dir.join(name);
            let tmp = dir.join(format!("{name}.tmp"));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path)
        });
    if let Err(error) = result {
        warn!("Could not save {name}: {error}");
    }
}
