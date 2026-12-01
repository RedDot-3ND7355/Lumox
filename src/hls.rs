//! HLS playlists for `<video src="….m3u8">`.
//!
//! Servo hands media bytes to GStreamer without the address they came from,
//! so GStreamer's HLS demuxer can't resolve the relative links inside a
//! playlist ("Upstream URI query failed" / "variant stream without uri").
//! Lumox fetches those playlists itself and rewrites every link to a full
//! address before Servo sees them; GStreamer then fetches the variant
//! playlists and segments on its own.

use std::time::Duration;

use url::Url;

/// Is this request a media element loading an HLS playlist?
pub fn is_media_playlist(url: &Url, method: &str, destination: &str) -> bool {
    let path = url.path().to_ascii_lowercase();
    method.eq_ignore_ascii_case("GET")
        && matches!(url.scheme(), "http" | "https")
        && (path.ends_with(".m3u8") || path.ends_with(".m3u"))
        && matches!(destination, "Video" | "Audio" | "Track")
}

/// Fetch a playlist (sending the page's request headers) and make its links absolute.
pub fn fetch(url: &Url, headers: &[(String, String)]) -> Result<Vec<u8>, String> {
    use ureq::ResponseExt;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut request = agent.get(url.as_str());
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let response = request.call().map_err(|e| e.to_string())?;
    // Relative links resolve against where the playlist ended up after redirects.
    let base = Url::parse(&response.get_uri().to_string()).unwrap_or_else(|_| url.clone());
    let bytes = response
        .into_body()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with("#EXTM3U") {
        // Not a playlist after all: pass it through untouched.
        return Ok(bytes);
    }
    Ok(absolutize(text, &base).into_bytes())
}

/// Rewrite link lines and `URI="…"` attributes against `base`.
pub fn absolutize(text: &str, base: &Url) -> String {
    let join = |link: &str| -> String {
        base.join(link.trim())
            .map(|u| u.to_string())
            .unwrap_or_else(|_| link.trim().to_string())
    };
    let mut out = String::with_capacity(text.len() + 256);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if !trimmed.starts_with('#') {
            out.push_str(&join(trimmed));
            out.push('\n');
            continue;
        }
        // Tags such as EXT-X-MEDIA, EXT-X-KEY, EXT-X-MAP carry URI="…".
        let mut rest = trimmed;
        let mut tag = String::with_capacity(trimmed.len());
        while let Some(at) = rest.find("URI=\"") {
            let start = at + 5;
            tag.push_str(&rest[..start]);
            let after = &rest[start..];
            match after.find('"') {
                Some(end) => {
                    tag.push_str(&join(&after[..end]));
                    tag.push('"');
                    rest = &after[end + 1..];
                }
                None => {
                    rest = after;
                    break;
                }
            }
        }
        tag.push_str(rest);
        out.push_str(&tag);
        out.push('\n');
    }
    out
}
