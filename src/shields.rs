//! Built-in ad/tracker blocking and crypto-mining protection, powered by Brave's
//! `adblock` engine and filter lists bundled in `filters/`:
//!   * EasyList + EasyPrivacy (easylist.to; GPL-3.0-or-later OR CC-BY-SA-3.0)
//!   * NoCoin (MIT, github.com/hoshsadiq/adblock-nocoin-list)

use std::cell::RefCell;
use std::time::Instant;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use tracing::info;

const EASYLIST: &str = include_str!("../filters/easylist.txt");
const EASYPRIVACY: &str = include_str!("../filters/easyprivacy.txt");
const NOCOIN: &str = include_str!("../filters/nocoin.txt");

/// Which shield stopped a request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blocked {
    Ad,
    Miner,
}

/// Which ad-block lists are in use (Settings › Built-in extensions).
#[derive(Clone, PartialEq, Default)]
pub struct ListChoice {
    pub easylist: bool,
    pub easyprivacy: bool,
    /// Text of the optional lists, when switched on and fetched.
    pub annoyances: Option<String>,
    pub acceptable_ads: Option<String>,
    pub custom: String,
}

pub struct Shields {
    ads: RefCell<Engine>,
    miners: Engine,
    choice: RefCell<ListChoice>,
}

impl Shields {
    pub fn new() -> Self {
        let started = Instant::now();
        let choice = ListChoice {
            easylist: true,
            easyprivacy: true,
            ..Default::default()
        };
        let ads = build_ads(&choice);
        let miners = engine_from(&[NOCOIN]);
        info!("Shields ready in {:?}", started.elapsed());
        Self {
            ads: RefCell::new(ads),
            miners,
            choice: RefCell::new(choice),
        }
    }

    /// Rebuild the ad engine if the chosen lists changed.
    pub fn set_lists(&self, choice: ListChoice) {
        if *self.choice.borrow() == choice {
            return;
        }
        let started = Instant::now();
        *self.ads.borrow_mut() = build_ads(&choice);
        info!("Ad filters rebuilt in {:?}", started.elapsed());
        *self.choice.borrow_mut() = choice;
    }

    /// Decide whether a sub-resource request should be blocked.
    ///
    /// `destination` is Servo's request destination printed with `{:?}`
    /// (e.g. "Script", "Image"); `page_url` is the page that made the request.
    pub fn check(
        &self,
        url: &str,
        page_url: &str,
        destination: &str,
        block_ads: bool,
        block_miners: bool,
    ) -> Option<Blocked> {
        if !block_ads && !block_miners {
            return None;
        }
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ws")) {
            return None;
        }
        let request_type = request_type(destination, url);
        let Ok(request) = Request::new(url, page_url, request_type, "") else {
            return None;
        };
        // Miner check first so mining scripts are counted as miners, not ads.
        if block_miners && blocks(&self.miners, &request) {
            return Some(Blocked::Miner);
        }
        if block_ads && blocks(&self.ads.borrow(), &request) {
            return Some(Blocked::Ad);
        }
        None
    }
}

/// Element hiding ("cosmetic filtering"): the CSS that hides ad slots on a page,
/// so blocked ads don't leave empty banners behind.
impl Shields {
    /// Selectors for this page from the lists' `##` rules (site-specific and
    /// generic), plus whether generic class/id hiding is allowed, plus exceptions.
    pub fn cosmetic_for_url(
        &self,
        url: &str,
    ) -> (Vec<String>, bool, std::collections::HashSet<String>) {
        let resources = self.ads.borrow().url_cosmetic_resources(url);
        let mut selectors: Vec<String> = resources.hide_selectors.into_iter().collect();
        selectors.extend(BUILTIN_HIDE.iter().map(|s| s.to_string()));
        (selectors, !resources.generichide, resources.exceptions)
    }

    /// Generic selectors matching the classes and ids present on the page.
    pub fn cosmetic_for_classes(
        &self,
        classes: &[String],
        ids: &[String],
        exceptions: &std::collections::HashSet<String>,
    ) -> Vec<String> {
        self.ads
            .borrow()
            .hidden_class_id_selectors(classes, ids, exceptions)
    }
}

/// Common ad slots, hidden even before the lists answer.
const BUILTIN_HIDE: [&str; 6] = [
    "ins.adsbygoogle",
    "[id^=\"google_ads_iframe\"]",
    "[id^=\"div-gpt-ad\"]",
    "iframe[src*=\"doubleclick.net\"]",
    "iframe[src*=\"googlesyndication.com\"]",
    "[data-ad-slot]",
];

/// One `<style>` worth of rules that hide `selectors` (in chunks, so one bad
/// selector only voids its own chunk).
pub fn hide_css(selectors: &[String]) -> String {
    let mut css = String::new();
    for chunk in selectors.chunks(40) {
        css.push_str(&chunk.join(",\n"));
        css.push_str("{display:none!important}\n");
    }
    css
}

fn build_ads(choice: &ListChoice) -> Engine {
    let mut lists: Vec<&str> = Vec::new();
    if choice.easylist {
        lists.push(EASYLIST);
    }
    if choice.easyprivacy {
        lists.push(EASYPRIVACY);
    }
    if let Some(text) = &choice.annoyances {
        lists.push(text);
    }
    if let Some(text) = &choice.acceptable_ads {
        lists.push(text);
    }
    if !choice.custom.trim().is_empty() {
        lists.push(&choice.custom);
    }
    engine_from(&lists)
}

fn engine_from(lists: &[&str]) -> Engine {
    let mut set = FilterSet::new(false);
    for list in lists {
        set.add_filter_list(list.to_string(), ParseOptions::default());
    }
    Engine::new_with_filter_set(set)
}

fn blocks(engine: &Engine, request: &Request) -> bool {
    let result = engine.check_network_request(request);
    result.filter.is_some() && (result.exception.is_none() || result.important)
}

/// Map Servo's fetch destination to the request types adblock filters use.
fn request_type(destination: &str, url: &str) -> &'static str {
    match destination {
        "Script" | "Worker" | "SharedWorker" | "ServiceWorker" | "AudioWorklet"
        | "PaintWorklet" | "Json" => "script",
        "Image" => "image",
        "Style" | "Xslt" => "stylesheet",
        "Font" => "font",
        "Audio" | "Video" | "Track" => "media",
        "Document" => "document",
        "IFrame" | "Frame" => "subdocument",
        "Object" | "Embed" => "object",
        "Report" => "ping",
        // fetch() and XMLHttpRequest have no destination.
        "None" if url.starts_with("ws") => "websocket",
        "None" => "xmlhttprequest",
        _ => "other",
    }
}

/// Tracking link cleaner: the address without tracking parameters, and with
/// redirect wrappers (Google, Facebook, Reddit, …) unwrapped. None when the
/// address is already clean.
pub fn clean_url(url: &url::Url) -> Option<url::Url> {
    // Redirect wrappers: the real address is in a query parameter.
    let host = url.host_str().unwrap_or("").trim_start_matches("www.");
    let wrapped = match (host, url.path()) {
        ("google.com", "/url") | ("google.ca", "/url") => Some("q"),
        ("l.facebook.com", "/l.php") | ("lm.facebook.com", "/l.php") => Some("u"),
        ("out.reddit.com", _) => Some("url"),
        ("l.instagram.com", _) => Some("u"),
        ("t.umblr.com", "/redirect") => Some("z"),
        ("youtube.com", "/redirect") => Some("q"),
        ("steamcommunity.com", "/linkfilter/") => Some("url"),
        _ => None,
    };
    if let Some(key) = wrapped {
        if let Some(target) = url
            .query_pairs()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| url::Url::parse(&v).ok())
        {
            if matches!(target.scheme(), "http" | "https") {
                return Some(clean_url(&target).unwrap_or(target));
            }
        }
    }
    const EXACT: [&str; 22] = [
        "fbclid",
        "gclid",
        "gclsrc",
        "dclid",
        "gbraid",
        "wbraid",
        "msclkid",
        "mc_eid",
        "mc_cid",
        "igshid",
        "igsh",
        "yclid",
        "_hsenc",
        "_hsmi",
        "mkt_tok",
        "twclid",
        "ttclid",
        "srsltid",
        "oly_enc_id",
        "oly_anon_id",
        "vero_id",
        "_openstat",
    ];
    let is_tracking = |k: &str| {
        let k = k.to_ascii_lowercase();
        k.starts_with("utm_") || k.starts_with("pk_") || EXACT.contains(&k.as_str())
    };
    if !url.query_pairs().any(|(k, _)| is_tracking(&k)) {
        return None;
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_tracking(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut clean = url.clone();
    if kept.is_empty() {
        clean.set_query(None);
    } else {
        clean.query_pairs_mut().clear().extend_pairs(kept);
    }
    Some(clean)
}
