//! Optional ad-block filter lists and the user's own filters.
//!
//! EasyList, EasyPrivacy and NoCoin are bundled. Fanboy's Annoyances and the
//! Acceptable Ads allow-list are fetched the first time they're switched on
//! and cached in the data folder (`filters/`). Custom filters are kept in
//! `custom_filters.txt`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tracing::{info, warn};

pub const ANNOYANCES: (&str, &str) = (
    "fanboy-annoyance.txt",
    "https://easylist.to/easylist/fanboy-annoyance.txt",
);
pub const ACCEPTABLE_ADS: (&str, &str) = (
    "exceptionrules.txt",
    "https://easylist-downloads.adblockplus.org/exceptionrules.txt",
);
const CUSTOM: &str = "custom_filters.txt";

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Ready,
    Fetching,
    Failed(String),
}

static FETCHES: Mutex<Option<HashMap<&'static str, Status>>> = Mutex::new(None);

fn dir() -> Option<PathBuf> {
    crate::storage::data_dir().map(|d| d.join("filters"))
}

/// The cached text of an optional list, if it has been fetched.
pub fn cached(list: (&'static str, &'static str)) -> Option<String> {
    std::fs::read_to_string(dir()?.join(list.0)).ok()
}

/// Make sure an optional list is on disk, fetching it in the background.
pub fn ensure(list: (&'static str, &'static str)) -> Status {
    if dir().is_some_and(|d| d.join(list.0).exists()) {
        return Status::Ready;
    }
    let mut guard = FETCHES.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(status) = map.get(list.0) {
        if *status == Status::Fetching {
            return Status::Fetching;
        }
        if let Status::Failed(_) = status {
            // Try again at most every time the user re-enables it (cleared below).
            return status.clone();
        }
    }
    map.insert(list.0, Status::Fetching);
    std::thread::Builder::new()
        .name("lumox-filters".into())
        .spawn(move || {
            let result = fetch(list);
            let mut guard = FETCHES.lock().unwrap();
            let map = guard.get_or_insert_with(HashMap::new);
            match result {
                Ok(()) => {
                    info!("Fetched filter list {}", list.0);
                    map.insert(list.0, Status::Ready);
                }
                Err(e) => {
                    warn!("Couldn't fetch {}: {e}", list.0);
                    map.insert(list.0, Status::Failed(e));
                }
            }
        })
        .ok();
    Status::Fetching
}

/// Forget a failed fetch so the next `ensure` tries again.
pub fn retry(list: (&'static str, &'static str)) {
    if let Some(map) = FETCHES.lock().unwrap().as_mut() {
        if matches!(map.get(list.0), Some(Status::Failed(_))) {
            map.remove(list.0);
        }
    }
}

fn fetch(list: (&'static str, &'static str)) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into();
    let text = agent
        .get(list.1)
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if !text.starts_with('[') && !text.starts_with('!') {
        return Err("Not a filter list".into());
    }
    let dir = dir().ok_or("No data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(list.0), text).map_err(|e| e.to_string())
}

pub fn custom() -> String {
    crate::storage::data_dir()
        .and_then(|d| std::fs::read_to_string(d.join(CUSTOM)).ok())
        .unwrap_or_default()
}

pub fn save_custom(text: &str) {
    if let Some(d) = crate::storage::data_dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(CUSTOM), text);
    }
}
