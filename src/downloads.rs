//! Lumox's download engine.
//!
//! Servo (0.9) has no download API, so Lumox recognises links to files (by
//! their extension) before Servo loads them, cancels that load, and fetches
//! the file itself on a background thread. Downloads can be paused and
//! resumed (with an HTTP `Range` request), cancelled and retried. Up to four
//! run at once; the rest wait in a queue. The list is kept in
//! `downloads.json`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

const FILE: &str = "downloads.json";

/// Sidebar › Control › Network limiter: bytes per second for all downloads together (0 = no limit).
static NET_LIMIT: AtomicU64 = AtomicU64::new(0);
/// Bytes downloaded in the current one-second window, shared by all workers.
static NET_WINDOW: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

pub fn set_speed_limit(bytes_per_second: u64) {
    NET_LIMIT.store(bytes_per_second, Ordering::Relaxed);
}

/// Wait as needed so all downloads together stay under the network limit.
fn throttle(bytes: u64) {
    let limit = NET_LIMIT.load(Ordering::Relaxed);
    if limit == 0 {
        return;
    }
    loop {
        let wait = {
            let mut window = NET_WINDOW.lock().unwrap();
            let now = Instant::now();
            let (start, used) = window.get_or_insert((now, 0));
            if now.duration_since(*start) >= Duration::from_secs(1) {
                *start = now;
                *used = 0;
            }
            if *used + bytes <= limit || *used == 0 {
                *used += bytes;
                None
            } else {
                Some(Duration::from_secs(1).saturating_sub(now.duration_since(*start)))
            }
        };
        match wait {
            None => return,
            Some(d) => std::thread::sleep(d.max(Duration::from_millis(5))),
        }
    }
}
pub const PARALLEL: usize = 4;

/// File types Lumox downloads instead of trying to display.
const EXTENSIONS: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "bz2", "zst", "exe", "msi", "msix",
    "appx", "dmg", "pkg", "deb", "rpm", "apk", "iso", "img", "bin", "jar", "torrent", "pdf", "doc",
    "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "epub", "fig", "psd", "ttf", "otf",
    "woff2", "crx", "xpi",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Queued,
    Active,
    Paused,
    Done,
    Failed,
}

/// One download as saved to disk.
#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub url: String,
    pub name: String,
    pub path: PathBuf,
    pub received: u64,
    /// 0 when the server didn't say.
    pub total: u64,
    pub state: State,
    pub error: Option<String>,
    /// Seconds since 1970 when it was started.
    pub started: u64,
    #[serde(skip)]
    pub speed: f64,
}

impl Item {
    pub fn host(&self) -> String {
        url::Url::parse(&self.url)
            .ok()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_string())
            })
            .unwrap_or_default()
    }

    /// Upper-case extension for the file badge ("ZIP", "PDF").
    pub fn ext(&self) -> String {
        Path::new(&self.name)
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_else(|| "FILE".into())
            .chars()
            .take(4)
            .collect()
    }

    pub fn fraction(&self) -> f32 {
        match self.state {
            State::Done => 1.0,
            _ if self.total > 0 => (self.received as f64 / self.total as f64).min(1.0) as f32,
            _ => 0.0,
        }
    }
}

/// Live state shared with a worker thread.
struct Shared {
    received: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
    cancel: AtomicBool,
    /// The file name the worker settled on (it may differ from the URL's).
    path: Mutex<Option<PathBuf>>,
    /// Set by the worker when it ends: Ok(final path) or Err(message).
    result: Mutex<Option<Result<PathBuf, String>>>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Downloads {
    pub items: Vec<Item>,
    #[serde(skip)]
    live: Vec<(u64, Arc<Shared>)>,
    #[serde(skip)]
    last_tick: Option<(Instant, Vec<(u64, u64)>)>,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    folder: PathBuf,
}

/// Should this address be downloaded rather than shown?
pub fn is_download(url: &url::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((_, ext)) => EXTENSIONS.contains(&ext),
        None => false,
    }
}

/// The Windows Downloads folder (or ~/Downloads elsewhere).
pub fn default_folder() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Downloads")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Downloads {
    pub fn load() -> Self {
        let mut d: Downloads = crate::storage::load_json(FILE).unwrap_or_default();
        // Anything that was running when Lumox closed can be resumed.
        for item in &mut d.items {
            if matches!(item.state, State::Active | State::Queued) {
                item.state = State::Paused;
            }
        }
        d
    }

    /// Where new downloads go (from Settings; empty = default).
    pub fn set_folder(&mut self, folder: &str) {
        self.folder = if folder.trim().is_empty() {
            default_folder()
        } else {
            PathBuf::from(folder.trim())
        };
    }

    pub fn folder(&self) -> PathBuf {
        if self.folder.as_os_str().is_empty() {
            default_folder()
        } else {
            self.folder.clone()
        }
    }

    pub fn save_if_dirty(&mut self) {
        if self.dirty {
            if let Some(merged) = crate::storage::merge_disk::<Downloads>(FILE, self) {
                self.items = merged.items;
            }
            crate::storage::save_json(FILE, self);
            self.dirty = false;
        }
    }

    /// Save on the next save (the PIN key changed, or a save was held back
    /// while the profile was locked).
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// Combined speed of everything downloading now, bytes per second.
    pub fn speed(&self) -> f64 {
        self.items
            .iter()
            .filter(|i| i.state == State::Active)
            .map(|i| i.speed)
            .sum()
    }

    pub fn finished_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.state, State::Done | State::Failed))
            .count()
    }

    pub fn active_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.state, State::Active | State::Queued))
            .count()
    }

    /// Start downloading `url` (newest first in the list).
    pub fn start(&mut self, url: &str) {
        self.start_to(url, None);
    }

    /// The file name a download of `url` would get.
    pub fn suggested_name(url: &str) -> String {
        file_name_from_url(url)
    }

    /// Start downloading `url` into `path` (or the download folder when None).
    pub fn start_to(&mut self, url: &str, path: Option<PathBuf>) {
        let id = self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let name = path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| file_name_from_url(url));
        let path = path.unwrap_or_else(|| self.folder().join(&name));
        info!("Download {id}: {url}");
        self.items.insert(
            0,
            Item {
                id,
                url: url.to_string(),
                name: name.clone(),
                path,
                received: 0,
                total: 0,
                state: State::Queued,
                error: None,
                started: now_secs(),
                speed: 0.0,
            },
        );
        self.dirty = true;
        self.pump();
    }

    pub fn pause(&mut self, id: u64) {
        if let Some(pos) = self.live.iter().position(|(i, _)| *i == id) {
            // Paused right away, even if the worker is stuck waiting on a
            // stalled server: it's let go and stops (writing nothing more)
            // as soon as its read returns.
            let (_, shared) = self.live.remove(pos);
            shared.stop.store(true, Ordering::Relaxed);
            if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                item.state = State::Paused;
                item.received = shared.received.load(Ordering::Relaxed);
                if let Some(path) = shared.path.lock().ok().and_then(|p| p.clone()) {
                    item.path = path;
                }
                self.dirty = true;
            }
            self.pump();
        } else if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.state == State::Queued {
                item.state = State::Paused;
            }
        }
    }

    /// Resume a paused download, or retry a failed one (from where it stopped).
    pub fn resume(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if matches!(item.state, State::Paused | State::Failed) {
                item.state = State::Queued;
                item.error = None;
                self.dirty = true;
            }
        }
        self.pump();
    }

    /// Stop and delete the partial file; finished files stay on disk.
    pub fn cancel(&mut self, id: u64) {
        if let Some(pos) = self.live.iter().position(|(i, _)| *i == id) {
            let (_, shared) = self.live.remove(pos);
            shared.cancel.store(true, Ordering::Relaxed);
            shared.stop.store(true, Ordering::Relaxed);
        }
        if let Some(pos) = self.items.iter().position(|i| i.id == id) {
            let item = self.items.remove(pos);
            if item.state != State::Done {
                let _ = std::fs::remove_file(partial_path(&item.path));
            }
        }
        self.dirty = true;
    }

    /// Remove finished and failed entries from the list (files stay on disk).
    pub fn clear_completed(&mut self) {
        self.items
            .retain(|i| !matches!(i.state, State::Done | State::Failed));
        self.dirty = true;
    }

    /// Called every frame: pick up worker progress, finish ended downloads,
    /// work out speeds and start queued ones.
    pub fn tick(&mut self) {
        let mut ended = Vec::new();
        for (id, shared) in &self.live {
            let Some(item) = self.items.iter_mut().find(|i| i.id == *id) else {
                ended.push(*id);
                continue;
            };
            item.received = shared.received.load(Ordering::Relaxed);
            item.total = shared.total.load(Ordering::Relaxed);
            if let Some(path) = shared.path.lock().unwrap().take() {
                item.name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| item.name.clone());
                item.path = path;
                self.dirty = true;
            }
            if let Some(result) = shared.result.lock().unwrap().take() {
                match result {
                    Ok(path) => {
                        item.name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| item.name.clone());
                        item.path = path;
                        item.state = State::Done;
                        if item.total == 0 {
                            item.total = item.received;
                        }
                    }
                    Err(e) if e == "paused" => item.state = State::Paused,
                    Err(e) => {
                        item.state = State::Failed;
                        item.error = Some(e);
                    }
                }
                item.speed = 0.0;
                ended.push(*id);
                self.dirty = true;
            }
        }
        self.live.retain(|(id, _)| !ended.contains(id));

        // Speeds, smoothed over about a second.
        let now = Instant::now();
        let snapshot: Vec<(u64, u64)> = self.items.iter().map(|i| (i.id, i.received)).collect();
        match &self.last_tick {
            Some((at, before)) if now.duration_since(*at) >= Duration::from_millis(500) => {
                let dt = now.duration_since(*at).as_secs_f64();
                for item in &mut self.items {
                    if item.state != State::Active {
                        continue;
                    }
                    let old = before
                        .iter()
                        .find(|(id, _)| *id == item.id)
                        .map(|(_, r)| *r)
                        .unwrap_or(item.received);
                    let now_speed = item.received.saturating_sub(old) as f64 / dt;
                    item.speed = if item.speed == 0.0 {
                        now_speed
                    } else {
                        item.speed * 0.6 + now_speed * 0.4
                    };
                }
                self.last_tick = Some((now, snapshot));
            }
            None => self.last_tick = Some((now, snapshot)),
            _ => {}
        }
        self.pump();
    }

    /// Start queued downloads while fewer than `PARALLEL` are running.
    fn pump(&mut self) {
        while self.live.len() < PARALLEL {
            let Some(item) = self
                .items
                .iter_mut()
                .rev()
                .find(|i| i.state == State::Queued)
            else {
                break;
            };
            item.state = State::Active;
            let shared = Arc::new(Shared {
                received: AtomicU64::new(item.received),
                total: AtomicU64::new(item.total),
                stop: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
                path: Mutex::new(None),
                result: Mutex::new(None),
            });
            let (url, path, from) = (item.url.clone(), item.path.clone(), item.received);
            let worker = shared.clone();
            self.live.push((item.id, shared));
            std::thread::Builder::new()
                .name("lumox-download".into())
                .spawn(move || {
                    let result = fetch(&url, &path, from, &worker);
                    if let Err(e) = &result {
                        if e != "paused" {
                            warn!("Download of {url} failed: {e}");
                        }
                    }
                    *worker.result.lock().unwrap() = Some(result);
                })
                .ok();
        }
    }
}

/// While downloading, data goes to "<name>.lumoxpart" and is renamed at the end.
fn partial_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".lumoxpart");
    PathBuf::from(p)
}

/// Pick "name (1).ext", "name (2).ext", … if the name is taken.
fn unique(path: &Path) -> PathBuf {
    if !path.exists() && !partial_path(path).exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    (1..1000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists() && !partial_path(p).exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// The last path segment, percent-decoded and made safe for Windows.
fn file_name_from_url(url: &str) -> String {
    let raw = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(str::to_string))
        })
        .unwrap_or_default();
    let decoded = percent_decode(&raw);
    let clean = sanitize(&decoded);
    if clean.is_empty() {
        "download".into()
    } else {
        clean
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sanitize(name: &str) -> String {
    let name = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string();
    // CON, NUL, COM1… are devices on Windows, whatever the extension.
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("_{name}")
    } else {
        name
    }
}

/// `filename="…"` from a Content-Disposition header, if any.
fn disposition_name(header: &str) -> Option<String> {
    let lower = header.to_ascii_lowercase();
    if let Some(i) = lower.find("filename*=") {
        let v = &header[i + 10..];
        let v = v.split(';').next()?.trim();
        let v = v.rsplit("''").next()?;
        return Some(sanitize(&percent_decode(v.trim_matches('"'))));
    }
    let i = lower.find("filename=")?;
    let v = header[i + 9..].split(';').next()?.trim().trim_matches('"');
    Some(sanitize(v))
}

/// The worker: fetch `url` into `path` (resuming from `from` bytes).
fn fetch(url: &str, path: &Path, from: u64, shared: &Shared) -> Result<PathBuf, String> {
    // Resume from what's really on disk: the saved count can be older than
    // the part file (or the part file may be gone).
    let from = if from > 0 {
        std::fs::metadata(partial_path(path))
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into();
    let mut request = agent.get(url).header(
        "User-Agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Lumox/0.9 Servo/0.9",
    );
    if from > 0 {
        request = request.header("Range", format!("bytes={from}-"));
    }
    let response = match request.call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(code)) => return Err(format!("Server error {code}")),
        Err(e) => return Err(format!("Network error: {e}")),
    };
    // Only append when the server resumes exactly where the part file ends.
    let resumed = from > 0
        && response.status().as_u16() == 206
        && response
            .headers()
            .get("Content-Range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("bytes "))
            .and_then(|v| v.split('-').next())
            .and_then(|v| v.trim().parse::<u64>().ok())
            == Some(from);
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };

    // Decide the final name on the first request (the server may suggest one).
    let path = if from == 0 {
        let named = header("Content-Disposition")
            .as_deref()
            .and_then(disposition_name)
            .filter(|n| !n.is_empty())
            .map(|n| path.with_file_name(n))
            .unwrap_or_else(|| path.to_path_buf());
        if let Some(dir) = named.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Can't create folder: {e}"))?;
        }
        // Claim the name by creating its part file: two downloads of the
        // same file started together then can't pick the same name.
        let mut claimed = None;
        for _ in 0..50 {
            let candidate = unique(&named);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(partial_path(&candidate))
            {
                Ok(_) => {
                    claimed = Some(candidate);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Can't write file: {e}")),
            }
        }
        claimed.ok_or_else(|| "Couldn't find a free file name".to_string())?
    } else {
        path.to_path_buf()
    };
    *shared.path.lock().unwrap() = Some(path.clone());
    let start = if resumed { from } else { 0 };
    if let Some(len) = header("Content-Length").and_then(|v| v.parse::<u64>().ok()) {
        shared.total.store(start + len, Ordering::Relaxed);
    }
    shared.received.store(start, Ordering::Relaxed);

    let part = partial_path(&path);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(&part)
        .map_err(|e| format!("Can't write file: {e}"))?;
    let mut reader = response.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            drop(file);
            if shared.cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&part);
            }
            return Err("paused".into());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Network error: {e}"))?;
        // Paused or cancelled while the read was waiting: write nothing more
        // (the download may already be resuming into this file).
        if shared.stop.load(Ordering::Relaxed) {
            continue;
        }
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Can't write file: {e}"))?;
        shared.received.fetch_add(n as u64, Ordering::Relaxed);
        throttle(n as u64);
    }
    file.flush().ok();
    drop(file);
    std::fs::rename(&part, &path).map_err(|e| format!("Can't finish file: {e}"))?;
    mark_of_the_web(&path, url);
    Ok(path)
}

/// Tag a download as coming from the internet (the Zone.Identifier stream),
/// so SmartScreen and Office Protected View still check it.
fn mark_of_the_web(path: &Path, url: &str) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let host = url::Url::parse(url)
            .ok()
            .map(|u| format!("{}://{}/", u.scheme(), u.host_str().unwrap_or("")))
            .unwrap_or_default();
        let _ = std::fs::write(
            std::path::PathBuf::from(stream),
            format!("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl={host}\r\nHostUrl={host}\r\n"),
        );
    }
    #[cfg(not(windows))]
    let _ = (path, url);
}

/// Open a finished file with its default app.
pub fn open_file(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Show a file selected in its folder (or just open the folder).
pub fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        if path.is_file() {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(path).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let dir = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

/// "48 MB", "2.4 MB", "820 KB".
pub fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        if b >= 1e7 {
            format!("{:.0} MB", b / 1e6)
        } else {
            format!("{:.1} MB", b / 1e6)
        }
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// "1:05" for seconds left.
pub fn human_time(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "—".into();
    }
    let s = secs.round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
