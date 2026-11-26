//! Browsing history: pages visited, saved as `history.json` in the Lumox data folder.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const FILE: &str = "history.json";
/// Oldest visits are dropped beyond this many.
const MAX_VISITS: usize = 5000;
/// Revisiting the same page within this many seconds updates the entry instead of adding one.
const MERGE_WINDOW_SECS: u64 = 30 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    /// Seconds since 1970 (UTC).
    pub time: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    /// Newest first.
    visits: Vec<Visit>,
    #[serde(skip)]
    dirty: bool,
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl History {
    pub fn load() -> Self {
        crate::storage::load_json(FILE).unwrap_or_default()
    }

    pub fn visits(&self) -> &[Visit] {
        &self.visits
    }

    /// Record a finished page load. Only http(s) pages are kept.
    pub fn record(&mut self, url: &str, title: &str) {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let now = now_secs();
        if let Some(latest) = self.visits.iter_mut().find(|v| v.url == url) {
            if now.saturating_sub(latest.time) < MERGE_WINDOW_SECS {
                latest.time = now;
                if !title.trim().is_empty() {
                    latest.title = title.to_string();
                }
                self.visits.sort_by(|a, b| b.time.cmp(&a.time));
                self.dirty = true;
                return;
            }
        }
        self.visits.insert(
            0,
            Visit {
                url: url.to_string(),
                title: title.to_string(),
                time: now,
            },
        );
        self.visits.truncate(MAX_VISITS);
        self.dirty = true;
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.visits.len() {
            self.visits.remove(index);
            self.dirty = true;
        }
    }

    pub fn clear(&mut self) {
        self.visits.clear();
        self.dirty = true;
    }

    /// Save if anything changed since the last save.
    pub fn save_if_dirty(&mut self) {
        if self.dirty {
            crate::storage::save_json(FILE, self);
            self.dirty = false;
        }
    }
}

/// "just now", "5 min ago", "3 h ago", "2 days ago"
pub fn ago(time: u64, now: u64) -> String {
    let secs = now.saturating_sub(time);
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// Group label for the history window.
pub fn group(time: u64, now: u64) -> &'static str {
    match now.saturating_sub(time) {
        0..=3599 => "Last hour",
        3600..=86_399 => "Today",
        86_400..=172_799 => "Yesterday",
        172_800..=604_799 => "This week",
        _ => "Older",
    }
}
