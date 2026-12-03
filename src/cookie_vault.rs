//! The cookie vault: each profile's cookies, saved encrypted between runs
//! (`cookies.vault` in its folder), so you stay signed in to sites when
//! Lumox restarts. Servo keeps cookies in memory only; Lumox reads them out
//! through Servo's site data manager every few minutes, when it closes and
//! when the profile locks, and puts them back when the profile opens.
//!
//! The file is encrypted with the Windows account (DPAPI), like the
//! password vault. Private and guest windows never save one.

use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use servo::{CookieSource, Servo, StorageType};
use url::Url;

use crate::storage;

#[derive(Serialize, Deserialize)]
struct Saved {
    /// The host the cookie was read from (its own domain when it has none).
    host: String,
    /// The cookie as a Set-Cookie value (name=value; Path=/; Secure; …).
    cookie: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct VaultFile {
    v: u32,
    cookies: Vec<Saved>,
}

fn path() -> Option<PathBuf> {
    storage::data_dir().map(|d| d.join("cookies.vault"))
}

/// May this window keep a cookie vault?
pub fn allowed() -> bool {
    storage::mode() == storage::Mode::Normal
}

/// Every cookie Servo holds. Servo can only be asked per address, so this
/// asks each site with cookies (and `www.`), plus `hosts` (open tabs and
/// history) under those sites. Cookies set for one path of a site only
/// (`Path=/app`) can be missed.
fn collect(servo: &Servo, hosts: &[String]) -> Vec<Saved> {
    let manager = servo.site_data_manager();
    let sites: Vec<String> = manager
        .site_data(StorageType::Cookies)
        .iter()
        .map(|s| s.name())
        .collect();
    let mut ask: Vec<String> = Vec::new();
    let mut seen_host = HashSet::new();
    let mut add = |h: String| {
        if !h.is_empty() && seen_host.insert(h.clone()) {
            ask.push(h);
        }
    };
    for site in &sites {
        add(site.clone());
        add(format!("www.{site}"));
    }
    for h in hosts {
        let h = h.to_ascii_lowercase();
        if sites
            .iter()
            .any(|s| h == *s || h.ends_with(&format!(".{s}")))
        {
            add(h);
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for host in ask {
        let Ok(url) = Url::parse(&format!("https://{host}/")) else {
            continue;
        };
        for cookie in manager.cookies_for_url(url, CookieSource::HTTP) {
            let key = (
                cookie.name().to_string(),
                cookie
                    .domain()
                    .unwrap_or(&host)
                    .trim_start_matches('.')
                    .to_string(),
                cookie.path().unwrap_or("/").to_string(),
            );
            if seen.insert(key) {
                out.push(Saved {
                    host: host.clone(),
                    cookie: cookie.to_string(),
                });
            }
        }
    }
    out
}

/// Save the profile's cookies. Returns how many were saved.
pub fn save(servo: &Servo, hosts: &[String]) -> Result<usize, String> {
    if !allowed() {
        return Ok(0);
    }
    let Some(path) = path() else {
        return Err("No profile folder".into());
    };
    let file = VaultFile {
        v: 1,
        cookies: collect(servo, hosts),
    };
    let count = file.cookies.len();
    let plain = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    let sealed = crate::vault::protect::encrypt(&plain)?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension(format!("vault.{}.tmp", std::process::id()));
    std::fs::write(&tmp, sealed).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(count)
}

/// Put the saved cookies back into Servo. Returns how many.
pub fn restore(servo: &Servo) -> usize {
    if !allowed() {
        return 0;
    }
    let Some(sealed) = path().and_then(|p| std::fs::read(p).ok()) else {
        return 0;
    };
    let Ok(plain) = crate::vault::protect::decrypt(&sealed) else {
        tracing::warn!("The cookie vault couldn't be decrypted (another Windows account?)");
        return 0;
    };
    let Ok(file) = serde_json::from_slice::<VaultFile>(&plain) else {
        return 0;
    };
    let manager = servo.site_data_manager();
    let mut count = 0;
    for saved in file.cookies {
        let Ok(cookie) = cookie::Cookie::parse(saved.cookie) else {
            continue;
        };
        let cookie = cookie.into_owned();
        let host = cookie
            .domain()
            .map(|d| d.trim_start_matches('.').to_string())
            .unwrap_or(saved.host);
        let path = cookie.path().unwrap_or("/").to_string();
        let path = if path.starts_with('/') {
            path
        } else {
            "/".into()
        };
        let Ok(url) = Url::parse(&format!("https://{host}{path}")) else {
            continue;
        };
        manager.set_cookie_for_url(url, cookie, None);
        count += 1;
    }
    count
}

/// Forget the saved cookies (Sign out everywhere, or the vault turned off).
pub fn delete() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
}
