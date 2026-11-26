//! Built-in ad/tracker blocking and crypto-mining protection, powered by Brave's
//! `adblock` engine and filter lists bundled in `filters/`:
//!   * EasyList + EasyPrivacy (easylist.to; GPL-3.0-or-later OR CC-BY-SA-3.0)
//!   * NoCoin (MIT, github.com/hoshsadiq/adblock-nocoin-list)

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

pub struct Shields {
    ads: Engine,
    miners: Engine,
}

impl Shields {
    pub fn new() -> Self {
        let started = Instant::now();
        let ads = engine_from(&[EASYLIST, EASYPRIVACY]);
        let miners = engine_from(&[NOCOIN]);
        info!("Shields ready in {:?}", started.elapsed());
        Self { ads, miners }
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
        if block_ads && blocks(&self.ads, &request) {
            return Some(Blocked::Ad);
        }
        None
    }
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
