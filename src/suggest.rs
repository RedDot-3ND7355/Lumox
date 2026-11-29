//! Suggestions while typing in the address bar or the new-tab search box:
//! matching bookmarks and history, plus the search engine's own suggestions
//! (fetched in the background), in a liquid-glass dropdown with a neon rim
//! and a springing highlight.

use std::sync::{Arc, Mutex};

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, Sense, Stroke};

use crate::bookmarks::Bookmarks;
use crate::history::History;
use crate::tabs::spring_value;
use crate::ui::{draw_beam, truncate, with_alpha, TEXT, TEXT_DIM};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Type the address itself / search for the text as typed.
    Typed,
    Bookmark,
    History,
    Search,
}

#[derive(Clone)]
pub struct Item {
    pub kind: Kind,
    /// Main line: page title or search phrase.
    pub title: String,
    /// What gets opened (a URL, or text to search for).
    pub target: String,
    /// Second line (the URL for pages).
    pub detail: String,
}

/// Where the dropdown hangs from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    AddressBar,
    /// The search box inside the new-tab page.
    Page,
}

type Remote = Arc<Mutex<Option<(String, Vec<String>)>>>;

pub struct Suggest {
    pub source: Source,
    pub open: bool,
    query: String,
    items: Vec<Item>,
    pub selected: Option<usize>,
    pub anchor: Rect,
    remote: Remote,
    requested: String,
    /// Which engine answer the list includes (so newer answers get folded in).
    folded: String,
    /// Bumped for every request; an answer that isn't the newest is dropped,
    /// so a slow answer for "yo" can't overwrite the one for "you".
    generation: Arc<std::sync::atomic::AtomicU64>,
    /// (query, time) of the next remote request, debounced.
    pending: Option<(String, f64)>,
    waker: Option<Arc<Mutex<Box<dyn Fn() + Send>>>>,
    opened_at: f64,
}

impl Default for Suggest {
    fn default() -> Self {
        Self {
            source: Source::AddressBar,
            open: false,
            query: String::new(),
            items: Vec::new(),
            selected: None,
            anchor: Rect::NOTHING,
            remote: Arc::new(Mutex::new(None)),
            requested: String::new(),
            folded: String::new(),
            generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            pending: None,
            waker: None,
            opened_at: 0.0,
        }
    }
}

/// Engine suggestion endpoints (OpenSearch JSON: `["q", ["a", "b"]]`), in
/// the order of `newtab::ENGINES`.
const ENDPOINTS: [&str; 4] = [
    "https://duckduckgo.com/ac/?type=list&q=",
    "https://suggestqueries.google.com/complete/search?client=firefox&q=",
    "https://api.bing.com/osjson.aspx?query=",
    "https://search.brave.com/api/suggest?q=",
];

impl Suggest {
    pub fn set_waker(&mut self, waker: impl Fn() + Send + 'static) {
        self.waker = Some(Arc::new(Mutex::new(Box::new(waker))));
    }

    pub fn close(&mut self) {
        self.open = false;
        self.selected = None;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The text changed: rebuild local matches and (soon) ask the engine.
    pub fn set_query(
        &mut self,
        source: Source,
        query: &str,
        time: f64,
        bookmarks: &Bookmarks,
        history: &History,
        remote: bool,
    ) {
        let q = query.trim().to_string();
        if !self.open || self.source != source {
            self.opened_at = time;
        }
        self.source = source;
        if q.is_empty() {
            self.query.clear();
            self.items.clear();
            self.close();
            return;
        }
        self.open = true;
        if q == self.query {
            return;
        }
        self.query = q.clone();
        self.selected = None;
        self.rebuild(bookmarks, history);
        if remote && q.chars().count() >= 1 {
            self.pending = Some((q, time + 0.15));
        }
    }

    fn rebuild(&mut self, bookmarks: &Bookmarks, history: &History) {
        let q = self.query.to_lowercase();
        let mut items = vec![Item {
            kind: Kind::Typed,
            title: self.query.clone(),
            target: self.query.clone(),
            detail: if looks_like_url(&self.query) {
                "Open address".into()
            } else {
                "Search".into()
            },
        }];
        let mut seen: Vec<String> = Vec::new();
        let matches = |title: &str, url: &str| {
            title.to_lowercase().contains(&q) || strip(url).to_lowercase().contains(&q)
        };
        for folder in &bookmarks.folders {
            for b in &folder.items {
                if items.len() >= 4 {
                    break;
                }
                if matches(&b.title, &b.url) && !seen.contains(&b.url) {
                    seen.push(b.url.clone());
                    items.push(Item {
                        kind: Kind::Bookmark,
                        title: if b.title.is_empty() {
                            strip(&b.url).to_string()
                        } else {
                            b.title.clone()
                        },
                        target: b.url.clone(),
                        detail: strip(&b.url).to_string(),
                    });
                }
            }
        }
        for v in history.visits() {
            if items.len() >= 6 {
                break;
            }
            if matches(&v.title, &v.url) && !seen.contains(&v.url) {
                seen.push(v.url.clone());
                items.push(Item {
                    kind: Kind::History,
                    title: if v.title.is_empty() {
                        strip(&v.url).to_string()
                    } else {
                        v.title.clone()
                    },
                    target: v.url.clone(),
                    detail: strip(&v.url).to_string(),
                });
            }
        }
        // Keep engine suggestions that still match what's typed.
        self.folded.clear();
        if let Ok(guard) = self.remote.lock() {
            if let Some((rq, list)) = guard.as_ref() {
                self.folded = rq.clone();
                if q.starts_with(&rq.to_lowercase()) || rq.to_lowercase().starts_with(&q) {
                    for s in list.iter().filter(|s| s.to_lowercase().starts_with(&q)) {
                        if items.len() >= 10 {
                            break;
                        }
                        if !s.eq_ignore_ascii_case(&self.query) {
                            items.push(Item {
                                kind: Kind::Search,
                                title: s.clone(),
                                target: s.clone(),
                                detail: String::new(),
                            });
                        }
                    }
                }
            }
        }
        self.items = items;
        if let Some(s) = self.selected {
            if s >= self.items.len() {
                self.selected = None;
            }
        }
    }

    fn fetch(&mut self, query: String, engine: usize) {
        // Already answered (a failed request is asked again).
        let answered = self
            .remote
            .lock()
            .ok()
            .is_some_and(|g| g.as_ref().is_some_and(|(q, _)| *q == query));
        if self.requested == query && answered {
            return;
        }
        self.requested = query.clone();
        let remote = self.remote.clone();
        let waker = self.waker.clone();
        use std::sync::atomic::Ordering;
        let generation = self.generation.clone();
        let mine = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let url = format!(
            "{}{}",
            ENDPOINTS[engine.min(ENDPOINTS.len() - 1)],
            encode(&query)
        );
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(4)))
                .build()
                .into();
            let Ok(response) = agent
                .get(&url)
                .header("User-Agent", "Mozilla/5.0 Lumox")
                .call()
            else {
                return;
            };
            // Some engines answer in Latin-1, not UTF-8: decode leniently.
            let Ok(bytes) = response
                .into_body()
                .with_config()
                .limit(1024 * 1024)
                .read_to_vec()
            else {
                return;
            };
            let text = String::from_utf8_lossy(&bytes);
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                return;
            };
            let list: Vec<String> = value
                .get(1)
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .take(8)
                        .collect()
                })
                .unwrap_or_default();
            if generation.load(Ordering::SeqCst) != mine {
                return; // the user has typed on; a newer answer is coming
            }
            if let Ok(mut guard) = remote.lock() {
                *guard = Some((query, list));
            }
            if let Some(w) = waker {
                if let Ok(w) = w.lock() {
                    w();
                }
            }
        });
    }

    /// Arrow keys move the highlight; returns the selected item's title so the
    /// field can show it (like Chrome).
    pub fn step(&mut self, down: bool) -> Option<String> {
        if !self.open || self.items.is_empty() {
            return None;
        }
        let n = self.items.len();
        self.selected = Some(match (self.selected, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        });
        self.selected.map(|i| match self.items[i].kind {
            Kind::Search | Kind::Typed => self.items[i].title.clone(),
            _ => self.items[i].target.clone(),
        })
    }

    /// What Enter should open: the highlighted item, or None for the text as typed.
    pub fn chosen(&self) -> Option<String> {
        self.selected
            .and_then(|i| self.items.get(i))
            .map(|i| i.target.clone())
    }

    /// Draw the dropdown. Returns the target the user clicked.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        engine: usize,
        bookmarks: &Bookmarks,
        history: &History,
    ) -> Option<String> {
        let now = ctx.input(|i| i.time);
        if let Some((q, at)) = self.pending.clone() {
            if now >= at {
                self.pending = None;
                self.fetch(q, engine);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        // Fold in engine results as they arrive.
        let arrived = self
            .remote
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|(q, l)| (q.clone(), l.len())));
        if arrived.is_some_and(|(q, n)| q == self.requested && n > 0 && q != self.folded) {
            self.rebuild(bookmarks, history);
        }
        if !self.open || self.items.is_empty() || !self.anchor.is_positive() {
            return None;
        }
        let p = (((now - self.opened_at) as f32) / 0.3).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - p).powi(3);
        if p < 1.0 {
            ctx.request_repaint();
        }
        const ROW: f32 = 44.0;
        let width = self.anchor.width().max(360.0);
        let height = self.items.len() as f32 * ROW + 16.0;
        let rect = Rect::from_min_size(
            pos2(
                self.anchor.left(),
                self.anchor.bottom() + 8.0 - 8.0 * (1.0 - e),
            ),
            vec2(width, height),
        );
        let mut picked = None;
        let id = Id::new("lumox_suggest");
        egui::Area::new(id)
            .order(Order::Tooltip)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_opacity(e);
                let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                let painter = ui.painter().clone();
                // Neon haze under the glass.
                let haze = egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 40,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(124, 58, 237, 60),
                };
                painter.add(haze.as_shape(r, 20u8));
                crate::passwords::glass(&painter, r, 20.0);
                draw_beam(&painter, r, 20.0, now as f32, 1.0);
                let inner = r.shrink(8.0);
                // Springing highlight under the hovered / selected row.
                let hovered_row = ui
                    .input(|i| i.pointer.hover_pos())
                    .filter(|p| inner.contains(*p))
                    .map(|p| (((p.y - inner.top()) / ROW) as usize).min(self.items.len() - 1));
                let target_row = hovered_row.or(self.selected);
                let shown = ctx.animate_bool_with_time(id.with("hl"), target_row.is_some(), 0.2);
                if let Some(t) = target_row {
                    let y = inner.top() + t as f32 * ROW;
                    let sy = spring_value(ctx, id.with("hl_y"), y, 0.45, y);
                    let hl = Rect::from_min_size(pos2(inner.left(), sy), vec2(inner.width(), ROW));
                    painter.rect_filled(
                        hl,
                        CornerRadius::same(14),
                        Color32::from_rgba_unmultiplied(139, 92, 246, (46.0 * shown) as u8),
                    );
                    painter.rect_stroke(
                        hl,
                        CornerRadius::same(14),
                        Stroke::new(
                            1.0_f32,
                            with_alpha(Color32::from_rgb(167, 139, 250), (90.0 * shown) as u8),
                        ),
                        egui::StrokeKind::Inside,
                    );
                }
                for (k, item) in self.items.iter().enumerate() {
                    let row = Rect::from_min_size(
                        pos2(inner.left(), inner.top() + k as f32 * ROW),
                        vec2(inner.width(), ROW),
                    );
                    let resp = ui.interact(row, id.with(("row", k)), Sense::click());
                    if resp.clicked() {
                        picked = Some(item.target.clone());
                    }
                    let icon = pos2(row.left() + 22.0, row.center().y);
                    let (glyph, color) = match item.kind {
                        Kind::Typed if looks_like_url(&item.target) => {
                            ("↗", Color32::from_rgb(34, 211, 238))
                        }
                        Kind::Typed | Kind::Search => ("⌕", Color32::from_rgb(196, 181, 253)),
                        Kind::Bookmark => ("★", Color32::from_rgb(251, 191, 36)),
                        Kind::History => ("◷", Color32::from_rgb(161, 161, 170)),
                    };
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 10,
                        spread: 0,
                        color: with_alpha(color, 70),
                    };
                    painter.add(g.as_shape(Rect::from_center_size(icon, vec2(12.0, 12.0)), 6u8));
                    painter.text(
                        icon,
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(15.0),
                        color,
                    );
                    let text_x = row.left() + 44.0;
                    let max_chars = ((row.width() - 60.0) / 7.5) as usize;
                    if item.detail.is_empty() {
                        painter.text(
                            pos2(text_x, row.center().y),
                            Align2::LEFT_CENTER,
                            truncate(&item.title, max_chars),
                            FontId::proportional(14.0),
                            TEXT,
                        );
                    } else {
                        painter.text(
                            pos2(text_x, row.center().y - 8.0),
                            Align2::LEFT_CENTER,
                            truncate(&item.title, max_chars),
                            FontId::proportional(14.0),
                            TEXT,
                        );
                        painter.text(
                            pos2(text_x, row.center().y + 10.0),
                            Align2::LEFT_CENTER,
                            truncate(&item.detail, max_chars + 8),
                            FontId::monospace(11.0),
                            TEXT_DIM,
                        );
                    }
                }
            });
        if picked.is_some() {
            self.close();
        }
        picked
    }

    pub fn rect(&self) -> Option<Rect> {
        (self.open && !self.items.is_empty() && self.anchor.is_positive()).then(|| {
            Rect::from_min_size(
                pos2(self.anchor.left(), self.anchor.bottom() + 8.0),
                vec2(
                    self.anchor.width().max(360.0),
                    self.items.len() as f32 * 44.0 + 16.0,
                ),
            )
        })
    }
}

fn looks_like_url(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("http://")
        || t.starts_with("https://")
        || (!t.contains(' ') && (t.contains('.') || t.starts_with("localhost")))
}

fn strip(url: &str) -> &str {
    let u = url
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let u = u.trim_start_matches("www.");
    u.trim_end_matches('/')
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
