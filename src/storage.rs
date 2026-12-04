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

/// Profile colours (Settings › You and sync), as RGB.
pub const PROFILE_COLORS: [(u8, u8, u8); 8] = [
    (139, 92, 246),
    (34, 211, 238),
    (236, 72, 153),
    (245, 158, 11),
    (52, 211, 153),
    (96, 165, 250),
    (248, 113, 113),
    (228, 228, 231),
];

/// One profile: its folder under `profiles\` (empty for the main profile),
/// the name shown, and its colour.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub struct ProfileInfo {
    pub dir: String,
    pub name: String,
    /// Index into PROFILE_COLORS (None: picked from the name).
    pub color: Option<u8>,
    /// Seconds since 1970 when a window of it last opened.
    pub last_used: u64,
}

impl ProfileInfo {
    pub fn is_main(&self) -> bool {
        self.dir.is_empty()
    }

    pub fn color_index(&self) -> usize {
        match self.color {
            Some(c) => c as usize % PROFILE_COLORS.len(),
            None => {
                let h = self
                    .dir
                    .bytes()
                    .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                h as usize % PROFILE_COLORS.len()
            }
        }
    }

    pub fn rgb(&self) -> (u8, u8, u8) {
        PROFILE_COLORS[self.color_index()]
    }

    /// The name to show (the main profile defaults to the Windows user name).
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        if self.is_main() {
            std::env::var("USERNAME").unwrap_or_else(|_| "You".into())
        } else {
            self.dir.clone()
        }
    }
}

/// `profiles.json` in the root folder: every profile, and which opens first.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProfileBook {
    pub main: ProfileInfo,
    pub profiles: Vec<ProfileInfo>,
    /// When Lumox starts (no --profile): 0 main, 1 last used, 2 ask.
    pub start: u8,
    /// Folder of the profile used last ("" = main).
    pub last: String,
}

impl ProfileBook {
    /// The main profile first, then the others.
    pub fn all(&self) -> Vec<ProfileInfo> {
        let mut out = vec![self.main.clone()];
        out.extend(self.profiles.iter().cloned());
        out
    }

    pub fn get(&self, dir: &str) -> Option<&ProfileInfo> {
        if dir.is_empty() {
            return Some(&self.main);
        }
        self.profiles.iter().find(|p| p.dir == dir)
    }

    pub fn get_mut(&mut self, dir: &str) -> Option<&mut ProfileInfo> {
        if dir.is_empty() {
            return Some(&mut self.main);
        }
        self.profiles.iter_mut().find(|p| p.dir == dir)
    }
}

pub fn profile_book() -> ProfileBook {
    let Some(bytes) = root_dir().and_then(|d| std::fs::read(d.join("profiles.json")).ok()) else {
        return ProfileBook::default();
    };
    if let Ok(book) = serde_json::from_slice::<ProfileBook>(&bytes) {
        return book;
    }
    // Older Lumox: just a list of names (each also its folder).
    let names: Vec<String> = serde_json::from_slice(&bytes).unwrap_or_default();
    ProfileBook {
        profiles: names
            .into_iter()
            .map(|n| ProfileInfo {
                dir: n.clone(),
                name: n,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

pub fn save_profile_book(book: &ProfileBook) {
    if let Some(d) = root_dir() {
        let _ = std::fs::create_dir_all(&d);
        let tmp = d.join(format!("profiles.json.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, serde_json::to_vec_pretty(book).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, d.join("profiles.json"));
        }
    }
}

/// This window's profile (the main one for private windows; None for guests).
pub fn current_profile() -> Option<ProfileInfo> {
    if mode() == Mode::Guest {
        return None;
    }
    let dir = profile().unwrap_or_default();
    profile_book().get(&dir).cloned().or_else(|| {
        Some(ProfileInfo {
            dir: dir.clone(),
            name: dir,
            ..Default::default()
        })
    })
}

static LOOK: std::sync::Mutex<Option<(String, (u8, u8, u8))>> = std::sync::Mutex::new(None);

/// This window's profile name and colour, for the toolbar's profile button
/// (cached: call `refresh_look` after changing them).
pub fn look() -> (String, (u8, u8, u8)) {
    if let Some(l) = LOOK.lock().ok().and_then(|l| l.clone()) {
        return l;
    }
    refresh_look();
    LOOK.lock()
        .ok()
        .and_then(|l| l.clone())
        .unwrap_or_else(|| ("You".into(), PROFILE_COLORS[7]))
}

pub fn refresh_look() {
    let l = match current_profile() {
        Some(p) => (p.label(), p.rgb()),
        None => ("Guest".into(), PROFILE_COLORS[7]),
    };
    if let Ok(mut slot) = LOOK.lock() {
        *slot = Some(l);
    }
}

/// Other profiles' folder names (everything but the main profile).
pub fn profiles() -> Vec<String> {
    profile_book().profiles.into_iter().map(|p| p.dir).collect()
}

/// A profile name that's fine as a folder name too.
pub fn clean_profile_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .collect::<String>()
        .trim()
        .trim_end_matches('.')
        .to_string()
}

/// Make a profile; returns its folder name (unique, made from the name).
pub fn add_profile(name: &str) -> String {
    add_profile_with(name, None)
}

pub fn add_profile_with(name: &str, color: Option<u8>) -> String {
    let mut book = profile_book();
    let base = clean_profile_name(name);
    let base = if base.is_empty() {
        "Profile".to_string()
    } else {
        base
    };
    let taken = |d: &str| {
        book.profiles.iter().any(|p| p.dir.eq_ignore_ascii_case(d))
            || root_dir().is_some_and(|r| r.join("profiles").join(d).exists())
    };
    let mut dir = base.clone();
    let mut n = 2;
    while taken(&dir) {
        dir = format!("{base} {n}");
        n += 1;
    }
    book.profiles.push(ProfileInfo {
        dir: dir.clone(),
        name: name.trim().to_string(),
        color,
        last_used: 0,
    });
    save_profile_book(&book);
    dir
}

/// The data folder of a profile ("" = main).
pub fn profile_folder(dir: &str) -> Option<PathBuf> {
    if dir.is_empty() {
        root_dir()
    } else {
        root_dir().map(|r| r.join("profiles").join(dir))
    }
}

/// Delete a profile and everything in it. Fails (and keeps it listed) if its
/// files are in use, i.e. a window of it is open.
pub fn delete_profile(dir: &str) -> Result<(), String> {
    if dir.is_empty() || dir.contains(['/', '\\']) || dir.contains("..") {
        return Err("That profile can't be deleted".into());
    }
    if let Some(folder) = profile_folder(dir) {
        if folder.exists() {
            std::fs::remove_dir_all(&folder)
                .map_err(|e| format!("Close its windows first, then try again ({e})"))?;
        }
    }
    let mut book = profile_book();
    book.profiles.retain(|p| p.dir != dir);
    if book.last == dir {
        book.last.clear();
    }
    save_profile_book(&book);
    Ok(())
}

/// Note that this window's profile was just used (for "Last used").
pub fn mark_profile_used() {
    if mode() != Mode::Normal {
        return;
    }
    let dir = profile().unwrap_or_default();
    let mut book = profile_book();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(p) = book.get_mut(&dir) {
        p.last_used = now;
    } else if !dir.is_empty() {
        // Made by an older Lumox, or by hand: list it.
        book.profiles.push(ProfileInfo {
            dir: dir.clone(),
            name: dir.clone(),
            last_used: now,
            ..Default::default()
        });
    }
    book.last = dir;
    save_profile_book(&book);
}

/// Total size of a folder (for the main profile, not counting the other
/// profiles stored inside it).
pub fn folder_size(path: &std::path::Path, skip_profiles: bool) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 200_000 {
                return total;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if skip_profiles && dir == path && entry.file_name() == "profiles" {
                    continue;
                }
                stack.push(entry.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// Put a "Lumox – <name>" shortcut on the desktop that opens this profile.
pub fn desktop_shortcut(dir: &str, name: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let label: String = format!("Lumox - {name}")
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let args = if dir.is_empty() {
        String::new()
    } else {
        format!("--profile \"{dir}\"")
    };
    // PowerShell single-quoted strings: double any single quote.
    let q = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$d=[Environment]::GetFolderPath('Desktop');$s=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $d '{}.lnk'));$s.TargetPath='{}';$s.Arguments='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
        q(&label),
        q(&exe.to_string_lossy()),
        q(&args),
        q(&exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()),
        q(&exe.to_string_lossy()),
    );
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let status = cmd.status().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Windows couldn't make the shortcut".into())
    }
}

/// Open another Lumox window as its own process.
pub fn launch(args: &[&str]) {
    launch_keyed(args, None);
}

/// Open a new window; `key`: this unlocked profile's key, handed over on
/// the new window's standard input so it doesn't ask for the PIN again.
pub fn launch_keyed(args: &[&str], key: Option<[u8; 32]>) {
    let Some(key) = key else {
        launch_plain(args);
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        launch_plain(args);
        return;
    };
    let child = std::process::Command::new(exe)
        .args(args)
        .arg("--key-stdin")
        .stdin(std::process::Stdio::piped())
        .spawn();
    match child {
        Ok(mut child) => {
            if let Some(mut input) = child.stdin.take() {
                let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
                let _ = std::io::Write::write_all(&mut input, format!("{hex}\n").as_bytes());
            }
        }
        Err(e) => warn!("Couldn't open a new window: {e}"),
    }
}

fn launch_plain(args: &[&str]) {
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

/// Files that say what you did (history, bookmarks, open tabs, downloads,
/// the site lists from settings). With a profile PIN they're encrypted with
/// the profile key (see `vault::seal`); without one they stay plain JSON.
const PROTECTED: [&str; 6] = [
    "history.json",
    "bookmarks.json",
    "session.json",
    "session_meta.json",
    "downloads.json",
    "private.json",
];

fn protected(name: &str) -> bool {
    PROTECTED.contains(&name)
}

/// The profile is locked: protected files are neither read nor written.
static LOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_locked(on: bool) {
    LOCKED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_locked() -> bool {
    LOCKED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Delete `name` from the data folder.
pub fn remove(name: &str) {
    if let Some(dir) = data_dir() {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

fn looks_like_json(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_none_or(|b| matches!(b, b'{' | b'[' | b'"'))
}

/// The JSON in a file as read: plain, or decrypted. `None`: encrypted and
/// can't be opened now (locked, or another window's newer key), which is
/// not the same as broken.
fn decode(name: &str, raw: Vec<u8>) -> Option<Vec<u8>> {
    if !protected(name) || looks_like_json(&raw) {
        return Some(raw);
    }
    match crate::vault::unseal(&raw) {
        Ok(plain) => Some(plain),
        Err(e) => {
            warn!("{name} is encrypted and can't be opened now ({e})");
            None
        }
    }
}

/// What to write for `name`: plain JSON, or encrypted with the profile key
/// when it has a PIN. `None`: don't write (it has a PIN but this window
/// doesn't hold its key).
fn encode(name: &str, json: Vec<u8>) -> Option<Vec<u8>> {
    if !protected(name) {
        return Some(json);
    }
    match crate::profile_lock::key_state() {
        crate::profile_lock::KeyState::NoPin => Some(json),
        crate::profile_lock::KeyState::Current(_) => crate::vault::seal(&json).ok(),
        crate::profile_lock::KeyState::Missing => None,
    }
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
    if protected(name) && is_locked() {
        return None;
    }
    let theirs: serde_json::Value =
        serde_json::from_slice(&decode(name, std::fs::read(&path).ok()?)?).ok()?;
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
    if protected(name) && is_locked() {
        return None;
    }
    let path = data_dir()?.join(name);
    let bytes = decode(name, std::fs::read(&path).ok()?)?;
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
    if protected(name) && is_locked() {
        return;
    }
    let result = std::fs::create_dir_all(&dir)
        .and_then(|_| serde_json::to_vec_pretty(value).map_err(std::io::Error::other))
        .and_then(|bytes| {
            let path = dir.join(name);
            // Unique per process: two Lumox windows may save at once.
            let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
            let Some(out) = encode(name, bytes.clone()) else {
                warn!("Not saving {name}: the profile's PIN key isn't open in this window");
                return Ok(());
            };
            std::fs::write(&tmp, &out)?;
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
