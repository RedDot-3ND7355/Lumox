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

    /// Remove several visits at once, by their index in `visits()`.
    pub fn remove_many(&mut self, indices: &[usize]) {
        let mut sorted = indices.to_vec();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        sorted.dedup();
        for i in sorted {
            if i < self.visits.len() {
                self.visits.remove(i);
            }
        }
        self.dirty = true;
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

/// Local calendar day and clock time for a timestamp, using the system time zone.
pub struct LocalTime {
    /// Days since 1970-01-01 in local time (for grouping by day).
    pub day: i64,
    pub hour: u32,
    pub minute: u32,
    pub year: i64,
    pub month: u32,
    pub day_of_month: u32,
    /// 0 = Sunday … 6 = Saturday.
    pub weekday: u32,
}

pub fn local_time(utc_secs: u64) -> LocalTime {
    let secs = utc_secs as i64 + utc_offset_secs();
    let day = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day_of_month) = civil_from_days(day);
    LocalTime {
        day,
        hour: (rem / 3600) as u32,
        minute: ((rem % 3600) / 60) as u32,
        year,
        month,
        day_of_month,
        weekday: (day + 4).rem_euclid(7) as u32, // 1970-01-01 was a Thursday
    }
}

/// "Today — Thursday, November 26", "Yesterday — …", or just the date.
pub fn day_label(t: &LocalTime, today: i64) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let date = format!(
        "{}, {} {}",
        DAYS[t.weekday as usize],
        MONTHS[(t.month - 1) as usize],
        t.day_of_month
    );
    match today - t.day {
        0 => format!("Today — {date}"),
        1 => format!("Yesterday — {date}"),
        _ => format!("{date}, {}", t.year),
    }
}

/// Howard Hinnant's days → (year, month, day) for the proleptic Gregorian calendar.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The system's current offset from UTC, in seconds (east positive).
fn utc_offset_secs() -> i64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        // SAFETY: TIME_ZONE_INFORMATION is plain data; Windows fills it in.
        let mut info: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let id = unsafe { GetTimeZoneInformation(&mut info) };
        // Bias is minutes to ADD to local time to get UTC. 2 = daylight time in effect.
        let bias = info.Bias
            + if id == 2 {
                info.DaylightBias
            } else {
                info.StandardBias
            };
        -(bias as i64) * 60
    }
    #[cfg(not(windows))]
    {
        0
    }
}
