//! Greasemonkey / Tampermonkey scripts: reading their metadata block, and
//! installing them from an address (Settings › User scripts, or a link to a
//! `.user.js` file such as Greasy Fork's "Install" button).

use std::time::Duration;

use crate::settings::UserScriptEntry;

const UA: &str = "Lumox-userscripts";
/// At most this many `@require` libraries are fetched for one script.
const MAX_REQUIRES: usize = 10;

/// Does this address look like a user script file?
pub fn is_script_url(url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.path().to_ascii_lowercase().ends_with(".user.js")
}

/// Name, @match / @include lines and @run-at from the metadata block; the
/// whole file is the code.
pub fn parse(text: &str) -> UserScriptEntry {
    let mut name = String::new();
    let mut matches = Vec::new();
    let mut run_at_end = true;
    for line in meta_lines(text) {
        match line {
            ("name", value) if name.is_empty() => name = value.to_string(),
            ("match" | "include", value) => matches.push(value.to_string()),
            ("run-at", value) => run_at_end = value != "document-start",
            _ => {}
        }
    }
    UserScriptEntry {
        name: if name.is_empty() {
            "Imported script".into()
        } else {
            name
        },
        matches: matches.join(", "),
        code: text.to_string(),
        enabled: true,
        run_at_end,
        ..Default::default()
    }
}

/// (key, value) for each `// @key value` line of the metadata block.
fn meta_lines(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('/').trim();
        if line.starts_with("==/UserScript==") {
            break;
        }
        let Some(rest) = line.strip_prefix('@') else {
            continue;
        };
        let (key, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        out.push((key, value.trim()));
    }
    out
}

/// Add a script, or replace the one installed from the same address (or with
/// the same name): installing again updates it, keeping it on or off.
pub fn add(scripts: &mut Vec<UserScriptEntry>, mut entry: UserScriptEntry) {
    let same = scripts.iter().position(|s| {
        (!entry.source.is_empty() && s.source == entry.source)
            || (!s.name.is_empty() && s.name == entry.name)
    });
    match same {
        Some(i) => {
            entry.enabled = scripts[i].enabled;
            scripts[i] = entry;
        }
        None => scripts.push(entry),
    }
}

fn get(url: &str, limit: u64) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    agent
        .get(url)
        .header("User-Agent", UA)
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Download a script and the libraries it `@require`s (put in front of its
/// code, the way script managers load them). Runs on a worker thread.
pub fn fetch(address: &str) -> Result<UserScriptEntry, String> {
    let url =
        url::Url::parse(address.trim()).map_err(|_| "That isn't a web address".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http:// and https:// addresses can be installed".into());
    }
    let text = get(url.as_str(), 5 * 1024 * 1024)?;
    let text = text.trim_start_matches('\u{feff}').to_string();
    if !text.contains("==UserScript==") {
        return Err("That address isn't a user script (no ==UserScript== block)".into());
    }
    let mut libraries = String::new();
    let requires: Vec<String> = meta_lines(&text)
        .into_iter()
        .filter(|(k, _)| *k == "require")
        .map(|(_, v)| v.to_string())
        .collect();
    for (n, req) in requires.iter().enumerate() {
        if n >= MAX_REQUIRES {
            return Err(format!(
                "This script needs more than {MAX_REQUIRES} libraries (@require)"
            ));
        }
        let Ok(lib) = url.join(req) else {
            return Err(format!("Bad @require address: {req}"));
        };
        if !matches!(lib.scheme(), "http" | "https") {
            return Err(format!("Can't load @require {req}"));
        }
        let code = get(lib.as_str(), 3 * 1024 * 1024)
            .map_err(|e| format!("Couldn't get the library {lib}: {e}"))?;
        libraries.push_str(&format!("// @require {lib}\n{code}\n;\n"));
    }
    let mut entry = parse(&text);
    if !libraries.is_empty() {
        entry.code = format!("{libraries}{}", entry.code);
    }
    entry.source = url.to_string();
    Ok(entry)
}
