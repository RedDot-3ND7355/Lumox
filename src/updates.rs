//! Update check: the newest Lumox release on GitHub (pre-releases included,
//! since every build is published as one), its installer downloaded to the
//! temp folder and run when the user says "Update now".

use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/RedDot-3ND7355/Lumox/releases?per_page=15";
const UA: &str = "Lumox-updater";

/// A newer release: (version without the "v", installer download address).
pub type Offer = (String, String);

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into()
}

/// "0.13.1" → [0, 13, 1]; anything unparsable sorts lowest.
fn parse(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

pub fn newer(candidate: &str, current: &str) -> bool {
    parse(candidate) > parse(current)
}

/// The newest release above `current`, if any.
pub fn check(current: &str) -> Result<Option<Offer>, String> {
    let body = agent(15)
        .get(RELEASES)
        .header("User-Agent", UA)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let releases: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut best: Option<Offer> = None;
    for release in releases.as_array().into_iter().flatten() {
        if release["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some(tag) = release["tag_name"].as_str() else {
            continue;
        };
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        if !newer(&version, current) || best.as_ref().is_some_and(|(b, _)| !newer(&version, b)) {
            continue;
        }
        let asset = release["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| {
                a["name"]
                    .as_str()
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with("setup.exe"))
            })
            .and_then(|a| a["browser_download_url"].as_str());
        if let Some(url) = asset {
            best = Some((version, url.to_string()));
        }
    }
    Ok(best)
}

/// Download the installer into the temp folder.
pub fn download(url: &str, version: &str) -> Result<std::path::PathBuf, String> {
    let bytes = agent(600)
        .get(url)
        .header("User-Agent", UA)
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .with_config()
        .limit(1024 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("The download isn't a Windows program".into());
    }
    let path = std::env::temp_dir().join(format!("LumoxSetup-{version}.exe"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}
