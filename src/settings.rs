//! User-adjustable switches for the sidebar features, plus live counters shown in it.
//!
//! Saved as `settings.json` in the Lumox data folder whenever they change.

use serde::{Deserialize, Serialize};

const FILE: &str = "settings.json";
/// With a profile PIN: the settings below, encrypted (see `storage`).
const PRIVATE_FILE: &str = "private.json";
/// Settings that name sites (or say what you do on them).
const PRIVATE_FIELDS: [&str; 11] = [
    "site_permissions",
    "never_freeze",
    "shields_off_sites",
    "dark_off_sites",
    "zapped",
    "shortcuts",
    "site_zoom",
    "custom_engines",
    "external_allowed",
    "user_scripts",
    "startup_url",
];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Ad and tracker blocking (EasyList + EasyPrivacy).
    pub block_ads: bool,
    /// Crypto-mining protection (NoCoin list).
    pub block_miners: bool,

    /// Deep-freeze background tabs that have been idle for a while.
    pub auto_freeze: bool,
    pub freeze_after_minutes: u32,

    /// RAM saver: keep at most this many tabs loaded; the least recently used
    /// background tabs are frozen beyond that.
    pub tab_limit_enabled: bool,
    pub tab_limit: u32,

    /// CPU limiter: run Lumox at below-normal process priority.
    pub low_cpu_priority: bool,

    /// Keep the sidebar open instead of auto-hiding it.
    pub sidebar_pinned: bool,

    /// Rim colours: 0 Spectrum, 1 Aurora, 2 Sunset, 3 Mono.
    pub palette: u8,
    /// How strong the neon glow is, 0.0–1.5.
    pub glow: f32,
    /// 0 Fluid, 1 Reduced, 2 Off.
    pub motion: u8,
    /// 0 DuckDuckGo, 1 Google, 2 Bing, 3 Brave Search.
    pub search_engine: u8,
    /// The first-run welcome has been completed.
    pub welcome_done: bool,

    // ── Built-in extensions ──
    /// Optional filter lists, fetched on first use: Fanboy's Annoyances, Acceptable Ads.
    pub list_annoyances: bool,
    pub list_acceptable_ads: bool,
    /// EasyList and EasyPrivacy can be switched off individually.
    pub list_easylist: bool,
    pub list_easyprivacy: bool,
    pub block_popups: bool,
    /// 0 Standard (pop-ups need a click), 1 Strict (no script pop-ups at all).
    pub popup_level: u8,
    pub smooth_scroll: bool,
    /// SmoothScroll-style defaults: 100 px step, 400 ms, acceleration on.
    pub smooth_step: u32,
    pub smooth_time: u32,
    pub smooth_accel: bool,
    /// Restyle unstyled pages' controls (off by default).
    pub neon_controls: bool,

    // ── Appearance ──
    /// Frosting on menus and pop-ups, 0–48 (only changes how see-through glass is).
    pub glass_blur: u32,

    // ── Startup, downloads, accessibility, privacy ──
    /// 0 New tab page, 1 Continue where you left off, 2 Open a specific page.
    pub startup: u8,
    pub startup_url: String,
    /// Where downloads are saved; empty = the Windows Downloads folder.
    pub download_dir: String,
    /// Default page zoom for new tabs, percent.
    pub default_zoom: u32,
    /// Clear cookies and site data when Lumox closes.
    pub clear_on_exit: bool,
    /// Bumped whenever custom filters are saved, so the ad engine rebuilds.
    pub custom_filters_rev: u32,

    // ── Sidebar › Control (GX-style limiters) ──
    /// RAM limiter: freeze background tabs while Lumox uses more than this.
    pub ram_limit: bool,
    pub ram_limit_mb: u32,
    /// CPU limiter: hard cap on Lumox's share of the processor (Windows job object).
    pub cpu_limit: bool,
    pub cpu_limit_pct: u32,
    /// Network limiter: cap on download speed, in MB/s.
    pub net_limit: bool,
    pub net_limit_mbps: u32,
    /// Built-in extensions pinned to the sidebar ("ads", "miner", "popups", "smooth", "neon").
    pub pinned_ext: Vec<String>,
    /// Remembered permission answers: (site, feature, allowed).
    pub site_permissions: Vec<(String, String, bool)>,
    /// Tabs in a column on the left (the Vertical Tabs mockup).
    pub vertical_tabs: bool,
    /// 0 Black, 1 Midnight, 2 Graphite.
    pub theme: u8,
    /// Ask where to save each download.
    pub ask_download: bool,
    /// Ask the search engine for suggestions while typing.
    pub search_suggestions: bool,
    /// Offer to save passwords from sign-in forms, and fill them in.
    pub offer_passwords: bool,
    pub autofill: bool,
    /// Keep cookies between restarts, encrypted (cookies.vault).
    pub cookie_vault: bool,
    /// Efficiency mode: no animations, tabs freeze after 5 minutes, low priority.
    pub efficiency: bool,
    /// Sites whose tabs never freeze (comma-separated hosts).
    pub never_freeze: String,
    /// Turn Efficiency mode on automatically while a laptop is unplugged.
    pub battery_saver: bool,
    /// Freeze background tabs early when Windows is running low on memory.
    pub memory_pressure: bool,
    /// Save Lumox's and Servo's error logs (lumox.log, servo.log) so testers
    /// can send them in. Takes effect the next time Lumox starts.
    pub error_log: bool,
    /// Sites with Shields turned off (DevTools › Privacy & Security).
    pub shields_off_sites: Vec<String>,
    /// Built-in: dark mode for every site, and sites it leaves alone.
    pub dark_mode: bool,
    pub dark_off_sites: String,
    /// Shields: dismiss cookie banners (rejecting where possible).
    pub block_cookie_banners: bool,
    /// Shields: strip tracking parameters and redirect wrappers from links.
    pub clean_links: bool,
    /// Built-in: element zapper; hidden elements per site (host, selector).
    pub zapper: bool,
    pub zapped: Vec<(String, String)>,
    /// The new-tab page's shortcut tiles (at most 12).
    pub shortcuts: Vec<Shortcut>,
    /// Zoom remembered per site: (host, percent).
    pub site_zoom: Vec<(String, u32)>,
    /// Search engines added by the user, used by address-bar keywords.
    pub custom_engines: Vec<SearchEngine>,
    /// Look for a new Lumox release at startup.
    pub check_updates: bool,
    /// A release the user chose to skip ("v0.14.0").
    pub skipped_version: String,
    /// Link schemes (mailto, steam…) opened in their app without asking.
    pub external_allowed: Vec<String>,
    /// Tab switch animation: 0 Off, 1 Fade, 2 Fade with the logo.
    pub tab_transition: u8,
    /// Built-in: user scripts (Greasemonkey / Tampermonkey style).
    pub user_scripts_on: bool,
    pub user_scripts: Vec<UserScriptEntry>,
    /// Built-in: the neon eyedropper; recently picked colours (#rrggbb).
    pub color_picker: bool,
    pub picked_colors: Vec<String>,
    /// Spaces: separate sets of tabs, each with a name and a colour.
    pub spaces: Vec<Space>,
    /// Saved sessions (Command palette › Save snapshot).
    pub snapshots: Vec<Snapshot>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UserScriptEntry {
    pub name: String,
    /// Match patterns, comma or newline separated: `*://*.example.com/*`, `example.com`.
    pub matches: String,
    pub code: String,
    pub enabled: bool,
    /// Run when the document is ready instead of at start.
    pub run_at_end: bool,
    /// Where it was installed from (empty for scripts written or imported from a file).
    pub source: String,
}

/// A search engine the user added: `w cats` in the address bar searches it.
#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SearchEngine {
    pub name: String,
    pub keyword: String,
    /// Search address with `%s` where the words go.
    pub url: String,
}

/// A new-tab shortcut tile.
#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Shortcut {
    pub name: String,
    pub url: String,
    /// The glow colour, `#rrggbb`.
    pub color: String,
    /// The site's icon as a `data:` URL; empty while unknown, "none" if the
    /// site has none (the tile then shows its letter).
    pub icon: String,
}

impl Shortcut {
    pub const MAX: usize = 12;

    pub fn defaults() -> Vec<Shortcut> {
        [
            ("GitHub", "https://github.com", "#a78bfa"),
            ("docs.rs", "https://docs.rs", "#f59e0b"),
            ("crates.io", "https://crates.io", "#34d399"),
            ("Servo", "https://servo.org", "#22d3ee"),
            ("Rust Blog", "https://blog.rust-lang.org", "#fb7185"),
            ("Wikipedia", "https://www.wikipedia.org", "#e4e4e7"),
        ]
        .into_iter()
        .map(|(name, url, color)| Shortcut {
            name: name.into(),
            url: url.into(),
            color: color.into(),
            icon: String::new(),
        })
        .collect()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Space {
    pub name: String,
    /// Index into the space colours (see ui::SPACE_COLORS).
    pub color: u8,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Snapshot {
    pub name: String,
    /// When it was taken (local time text).
    pub taken: String,
    /// (address, space index, pinned).
    pub tabs: Vec<(String, usize, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            block_ads: true,
            block_miners: true,
            auto_freeze: true,
            freeze_after_minutes: 10,
            tab_limit_enabled: false,
            tab_limit: 8,
            low_cpu_priority: false,
            sidebar_pinned: false,
            palette: 0,
            glow: 1.0,
            motion: 0,
            search_engine: 0,
            welcome_done: false,
            list_annoyances: false,
            list_acceptable_ads: false,
            list_easylist: true,
            list_easyprivacy: true,
            block_popups: true,
            popup_level: 0,
            smooth_scroll: true,
            smooth_step: 100,
            smooth_time: 400,
            smooth_accel: true,
            neon_controls: false,
            glass_blur: 26,
            startup: 0,
            startup_url: String::new(),
            download_dir: String::new(),
            default_zoom: 100,
            clear_on_exit: false,
            custom_filters_rev: 0,
            ram_limit: false,
            ram_limit_mb: 3072,
            cpu_limit: false,
            cpu_limit_pct: 50,
            net_limit: false,
            net_limit_mbps: 10,
            pinned_ext: vec!["ads".into()],
            site_permissions: Vec::new(),
            vertical_tabs: false,
            theme: 0,
            ask_download: false,
            search_suggestions: true,
            offer_passwords: true,
            autofill: true,
            cookie_vault: true,
            efficiency: false,
            never_freeze: String::new(),
            battery_saver: true,
            memory_pressure: true,
            error_log: false,
            shields_off_sites: Vec::new(),
            dark_mode: false,
            dark_off_sites: String::new(),
            block_cookie_banners: true,
            clean_links: true,
            zapper: true,
            zapped: Vec::new(),
            shortcuts: Shortcut::defaults(),
            site_zoom: Vec::new(),
            custom_engines: Vec::new(),
            check_updates: true,
            skipped_version: String::new(),
            tab_transition: 2,
            external_allowed: vec!["mailto".into(), "tel".into(), "sms".into(), "callto".into()],
            user_scripts_on: true,
            user_scripts: Vec::new(),
            color_picker: true,
            picked_colors: Vec::new(),
            spaces: vec![Space {
                name: "Personal".into(),
                color: 0,
            }],
            snapshots: Vec::new(),
        }
    }
}

impl Settings {
    /// Motion as applied: Efficiency mode turns animations off.
    /// Efficiency mode, switched on by hand or by Battery saver.
    pub fn efficient(&self) -> bool {
        self.efficiency || (self.battery_saver && crate::system::on_battery())
    }

    pub fn effective_motion(&self) -> u8 {
        if self.efficient() {
            2
        } else {
            self.motion
        }
    }

    /// The saved settings, or the defaults on first run.
    pub fn load() -> Self {
        let mut s: Self = crate::storage::load_json(FILE).unwrap_or_default();
        s.load_private();
        s
    }

    /// With a profile PIN, the settings that name sites live encrypted in
    /// `private.json`: read them in (once the profile is unlocked).
    pub fn load_private(&mut self) {
        let Some(serde_json::Value::Object(private)) =
            crate::storage::load_json::<serde_json::Value>(PRIVATE_FILE)
        else {
            return;
        };
        self.set_fields(private);
    }

    /// Forget the site lists (the profile locked).
    pub fn clear_private(&mut self) {
        let Ok(serde_json::Value::Object(defaults)) = serde_json::to_value(Self::default()) else {
            return;
        };
        let fields = defaults
            .into_iter()
            .filter(|(k, _)| PRIVATE_FIELDS.contains(&k.as_str()))
            .collect();
        self.set_fields(fields);
    }

    fn set_fields(&mut self, fields: serde_json::Map<String, serde_json::Value>) {
        let Ok(serde_json::Value::Object(mut all)) = serde_json::to_value(&*self) else {
            return;
        };
        for (k, v) in fields {
            if PRIVATE_FIELDS.contains(&k.as_str()) {
                all.insert(k, v);
            }
        }
        if let Ok(s) = serde_json::from_value(serde_json::Value::Object(all)) {
            *self = s;
        }
    }

    /// Save, keeping changes another Lumox window made meanwhile (they're
    /// merged into `self` too). With a PIN, the site lists go to the
    /// encrypted `private.json` instead of `settings.json`.
    pub fn save(&mut self) {
        if let Some(merged) = crate::storage::merge_disk(FILE, &*self) {
            *self = merged;
        }
        let pin = crate::storage::data_dir().is_some_and(|d| crate::profile_lock::has_pin_in(&d));
        if !pin {
            crate::storage::save_json(FILE, self);
            if !crate::storage::is_locked() {
                crate::storage::remove(PRIVATE_FILE);
            }
            return;
        }
        let Ok(serde_json::Value::Object(mut open)) = serde_json::to_value(&*self) else {
            return;
        };
        let mut private = serde_json::Map::new();
        for k in PRIVATE_FIELDS {
            if let Some(v) = open.remove(k) {
                private.insert(k.to_string(), v);
            }
        }
        // Locked: the site lists in memory are empty; leave the file alone.
        if !crate::storage::is_locked() {
            let mut private = serde_json::Value::Object(private);
            if let Some(merged) = crate::storage::merge_disk(PRIVATE_FILE, &private) {
                private = merged;
                if let serde_json::Value::Object(m) = private.clone() {
                    self.set_fields(m);
                }
            }
            crate::storage::save_json(PRIVATE_FILE, &private);
        }
        crate::storage::save_json(FILE, &serde_json::Value::Object(open));
    }
}

/// Numbers the sidebar displays. Updated by the browser, read by the UI.
#[derive(Default)]
pub struct Stats {
    pub blocked_ads: u64,
    pub blocked_miners: u64,
    pub http_cache_entries: usize,
    pub sites_with_data: usize,
    pub last_clean: Option<String>,
    pub active_downloads: usize,
    pub blocked_popups: u64,
    /// Lumox's memory use (working set), bytes.
    pub ram_bytes: u64,
    /// Lumox's CPU use, percent of the whole machine.
    pub cpu_pct: f32,
    /// Current download speed, bytes per second.
    pub net_bps: f64,
    pub history_count: usize,
    pub finished_downloads: usize,
    pub cookie_banners: u64,
    pub cleaned_links: u64,
}
