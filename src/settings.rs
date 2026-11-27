//! User-adjustable switches for the sidebar features, plus live counters shown in it.
//!
//! Saved as `settings.json` in the Lumox data folder whenever they change.

use serde::{Deserialize, Serialize};

const FILE: &str = "settings.json";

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
        }
    }
}

impl Settings {
    /// The saved settings, or the defaults on first run.
    pub fn load() -> Self {
        crate::storage::load_json(FILE).unwrap_or_default()
    }

    pub fn save(&self) {
        crate::storage::save_json(FILE, self);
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
}
