//! Where Lumox keeps its files, and small JSON load/save helpers.
//!
//! Windows: `%LOCALAPPDATA%\Lumox`. Elsewhere: `$XDG_DATA_HOME/lumox` or `~/.local/share/lumox`.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use tracing::warn;

/// What kind of window this Lumox process is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    /// Nothing about browsing is saved; bookmarks and downloads are kept.
    Private,
    /// A fresh, empty profile that's thrown away when the window closes.
    Guest,
}

static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
static PROFILE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// Set once at startup from the command line.
pub fn init(mode: Mode, profile: Option<String>) {
    let _ = MODE.set(mode);
    let _ = PROFILE.set(profile);
}

pub fn mode() -> Mode {
    *MODE.get().unwrap_or(&Mode::Normal)
}

pub fn profile() -> Option<String> {
    PROFILE.get().cloned().flatten()
}

/// The folder all profiles live under (the main profile's own folder).
pub fn root_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Lumox"));
    }
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(base).join("lumox"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/lumox"))
}

/// This window's data folder: the main profile, another profile, or a
/// throw-away folder for a guest window.
pub fn data_dir() -> Option<PathBuf> {
    if mode() == Mode::Guest {
        return Some(std::env::temp_dir().join(format!("lumox-guest-{}", std::process::id())));
    }
    if let Some(name) = profile() {
        return root_dir().map(|r| r.join("profiles").join(name));
    }
    root_dir()
}

/// Other profiles the user has made (names), from `profiles.json` in the root folder.
pub fn profiles() -> Vec<String> {
    root_dir()
        .and_then(|d| std::fs::read(d.join("profiles.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn add_profile(name: &str) {
    let mut list = profiles();
    if !list.iter().any(|p| p == name) {
        list.push(name.to_string());
    }
    if let Some(d) = root_dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(
            d.join("profiles.json"),
            serde_json::to_vec_pretty(&list).unwrap_or_default(),
        );
    }
}

/// Open another Lumox window as its own process.
pub fn launch(args: &[&str]) {
    match std::env::current_exe() {
        Ok(exe) => {
            if let Err(e) = std::process::Command::new(exe).args(args).spawn() {
                warn!("Couldn't open a new window: {e}");
            }
        }
        Err(e) => warn!("Couldn't find Lumox's own program file: {e}"),
    }
}

#[allow(dead_code)]
fn legacy_data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Lumox"));
    }
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(base).join("lumox"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/lumox"))
}

/// What this window last read or wrote for each file: its modified time and
/// contents. Several Lumox windows of the same profile share these files;
/// before saving, a window merges in what the others wrote since (see
/// `merge_disk`) instead of writing its older copy over them.
static SEEN: std::sync::Mutex<Option<std::collections::HashMap<String, Seen>>> =
    std::sync::Mutex::new(None);

#[derive(Clone)]
struct Seen {
    modified: Option<std::time::SystemTime>,
    value: serde_json::Value,
}

fn modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn remember(name: &str, modified: Option<std::time::SystemTime>, value: serde_json::Value) {
    if let Ok(mut seen) = SEEN.lock() {
        seen.get_or_insert_with(Default::default)
            .insert(name.to_string(), Seen { modified, value });
    }
}

/// Has another window written `name` since this one last read or wrote it?
/// Then return its version merged with ours: for each top-level field, our
/// value if we changed it, theirs otherwise. `None` when nothing changed.
pub fn merge_disk<T: Serialize + DeserializeOwned>(name: &str, ours: &T) -> Option<T> {
    let path = data_dir()?.join(name);
    let now = modified(&path)?;
    let seen = SEEN.lock().ok()?.as_ref()?.get(name).cloned()?;
    if seen.modified == Some(now) {
        return None;
    }
    let theirs: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    let ours = serde_json::to_value(ours).ok()?;
    let merged = merge3(&seen.value, &ours, &theirs);
    // From now on their version is part of what we've seen.
    remember(name, Some(now), theirs);
    serde_json::from_value(merged).ok()
}

/// Three-way merge of top-level object fields.
pub fn merge3(
    base: &serde_json::Value,
    ours: &serde_json::Value,
    theirs: &serde_json::Value,
) -> serde_json::Value {
    use serde_json::Value;
    let (Value::Object(b), Value::Object(o), Value::Object(t)) = (base, ours, theirs) else {
        return ours.clone();
    };
    let mut out = t.clone();
    for (key, mine) in o {
        if b.get(key) != Some(mine) {
            out.insert(key.clone(), mine.clone());
        }
    }
    Value::Object(out)
}

/// Read `name` from the data folder. Missing or unreadable files give `None`.
pub fn load_json<T: DeserializeOwned>(name: &str) -> Option<T> {
    let path = data_dir()?.join(name);
    let bytes = std::fs::read(&path).ok()?;
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        remember(name, modified(&path), value);
    }
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            // Keep the unreadable file aside so starting fresh can't destroy it.
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = path.with_file_name(format!("{name}.corrupt-{secs}"));
            let _ = std::fs::rename(&path, &backup);
            warn!(
                "Ignoring unreadable {} (kept as {}): {error}",
                path.display(),
                backup.display()
            );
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
            // Unique per process: two Lumox windows may save at once.
            let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
            std::fs::write(&tmp, &bytes)?;
            std::fs::rename(&tmp, &path)?;
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                remember(name, modified(&path), value);
            }
            Ok(())
        });
    if let Err(error) = result {
        warn!("Could not save {name}: {error}");
    }
}
