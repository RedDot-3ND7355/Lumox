// Testing phase: release builds keep a console window so errors and logs are visible.
// Before public releases, add back:
// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Lumox — a Chromium-class browser built in Rust on the Servo engine.
//!
//! Structure (mirrors Servo's servoshell, simplified):
//!   * `WindowRenderingContext`    – the OpenGL surface of the OS window.
//!   * `OffscreenRenderingContext` – where Servo draws web pages.
//!   * `ui::Chrome` (egui)         – draws the tab strip, toolbar and liquid sidebar,
//!                                   then blits the active page into the space left over.
//!
//!     cargo run --release -- https://example.com

mod app_menu;
mod bookmarks;
mod bookmarks_page;
mod download_page;
mod downloads;
mod extensions_page;
mod filter_lists;
mod history;
mod history_window;
mod keyutils;
mod newtab;
mod page_scripts;
mod pages;
mod passwords;
mod popovers;
mod settings;
mod settings_page;
mod shields;
mod sidebar;
mod smooth_scroll;
mod storage;
mod system;
mod ui;
mod vault;
mod welcome;

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use euclid::{Point2D, Rect, Scale};
use servo::{
    CreateNewWebViewRequest, DevicePixel, EventLoopWaker, InputEvent, LoadStatus,
    MouseButton as ServoMouseButton, MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent,
    MouseMoveEvent, OffscreenRenderingContext, RenderingContext, Servo, ServoBuilder, StorageType,
    WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder, WebViewDelegate, WheelDelta,
    WheelEvent, WheelMode, WindowRenderingContext,
};
use tracing::{info, warn};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use crate::bookmarks::Bookmarks;
use crate::downloads::Downloads;
use crate::history::History;
use crate::keyutils::keyboard_event_from_winit;
use crate::pages::PageKind;
use crate::popovers::SiteSummary;
use crate::settings::{Settings, Stats};
use crate::shields::{Blocked, Shields};
use crate::ui::{Chrome, Command, TabInfo};
use crate::vault::Vault;

// Ask Windows to run Lumox on the discrete (NVIDIA/AMD) GPU, which also
// silences surfman's "could not find the GPU selection symbols" warning.
surfman::declare_surfman!();

/// Pixels scrolled per mouse-wheel "line" (same as servoshell).
const LINE_HEIGHT: f32 = 76.0;
const LINE_WIDTH: f32 = 76.0;
/// How often the cleaner's counters and the freezer rules are refreshed.
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(5);

fn main() -> Result<(), Box<dyn Error>> {
    // Servo's networking needs a TLS crypto provider installed first.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Failed to install crypto provider");

    let start_url = std::env::args()
        .nth(1)
        .map(|arg| newtab::resolve_input(&arg))
        .unwrap_or_else(newtab::new_tab_url);

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("Failed to create event loop");
    let mut app = App::Initial {
        waker: Waker(event_loop.create_proxy()),
        start_url,
    };
    Ok(event_loop.run_app(&mut app)?)
}

// ── Tabs ─────────────────────────────────────────────────────────────────────

/// A browser tab. When the tab freezer unloads it, `webview` is `None` and the
/// tab keeps only its address and title until it is opened again.
struct Tab {
    webview: Option<WebView>,
    url: Option<Url>,
    title: String,
    /// When this tab was last the active one.
    last_active: Instant,
    /// Stable id for this tab's favicon texture.
    key: u64,
}

static NEXT_TAB_KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Tab {
    fn live(webview: WebView) -> Self {
        Self {
            webview: Some(webview),
            url: None,
            title: "New Tab".into(),
            last_active: Instant::now(),
            key: NEXT_TAB_KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    fn is_frozen(&self) -> bool {
        self.webview.is_none()
    }

    /// Copy the page's current address and title, so a frozen tab can show and reload them.
    fn refresh(&mut self) {
        if let Some(webview) = &self.webview {
            if let Some(url) = webview.url() {
                self.url = Some(url);
            }
            self.title = tab_title(webview);
        }
    }
}

// ── The browser ──────────────────────────────────────────────────────────────

struct Lumox {
    window: Window,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    page_context: Rc<OffscreenRenderingContext>,
    chrome: RefCell<Chrome>,
    tabs: RefCell<Vec<Tab>>,
    active: Cell<usize>,
    settings: RefCell<Settings>,
    stats: RefCell<Stats>,
    shields: Shields,
    vault: RefCell<Vault>,
    history: RefCell<History>,
    bookmarks: RefCell<Bookmarks>,
    downloads: RefCell<Downloads>,
    /// Scripts Servo injects into pages (pop-up blocker, neon controls).
    content: Rc<servo::UserContentManager>,
    user_scripts: RefCell<Vec<Rc<servo::UserScript>>>,
    /// The settings the built-in extensions were last set up for.
    synced: RefCell<Option<Settings>>,
    smooth: RefCell<smooth_scroll::SmoothScroll>,
    /// Where the last smoothed wheel turn happened (device px in the page).
    smooth_point: Cell<Point2D<f32, DevicePixel>>,
    /// An optional filter list is still downloading; check again later.
    lists_pending: Cell<bool>,
    /// Last live-metrics sample: when, and Lumox's CPU seconds at that time.
    last_metrics: Cell<Option<(Instant, f64)>>,
    /// CPU cap currently applied (None = none), to notice changes.
    applied_cpu_cap: Cell<Option<Option<u32>>>,
    /// The settings as last written to disk, to notice changes.
    saved_settings: RefCell<Settings>,
    /// Handle to ourselves, used when a tab must be (re)created from `&self` code.
    me: RefCell<Weak<Lumox>>,
    /// Last mouse position, relative to the top-left of the web page, in device pixels.
    mouse_in_page: Cell<Point2D<f32, DevicePixel>>,
    /// Last mouse position in logical pixels from the window's top-left.
    mouse_logical: Cell<Option<(f32, f32)>>,
    modifiers: Cell<ModifiersState>,
    inner_size: Cell<winit::dpi::PhysicalSize<u32>>,
    last_housekeeping: Cell<Instant>,
    applied_low_priority: Cell<bool>,
}

impl Lumox {
    fn active_webview(&self) -> Option<WebView> {
        self.tabs
            .borrow()
            .get(self.active.get())
            .and_then(|tab| tab.webview.clone())
    }

    fn scale(&self) -> Scale<f32, servo::DeviceIndependentPixel, DevicePixel> {
        Scale::new(self.window.scale_factor() as f32)
    }

    fn new_webview(&self, url: Url) -> WebView {
        let delegate: Rc<dyn WebViewDelegate> = self
            .me
            .borrow()
            .upgrade()
            .expect("Lumox is alive while it creates tabs");
        let webview = WebViewBuilder::new(&self.servo, self.page_context.clone())
            .url(url)
            .hidpi_scale_factor(self.scale())
            .delegate(delegate)
            .user_content_manager(self.content.clone())
            .build();
        let zoom = self.settings.borrow().default_zoom;
        if zoom != 100 {
            webview.set_page_zoom(zoom as f32 / 100.0);
        }
        webview
    }

    fn open_tab(&self, url: Url) {
        let webview = self.new_webview(url);
        self.add_and_activate(webview);
    }

    fn add_and_activate(&self, webview: WebView) {
        let index = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.push(Tab::live(webview));
            tabs.len() - 1
        };
        self.activate(index);
    }

    fn activate(&self, index: usize) {
        let len = self.tabs.borrow().len();
        if len == 0 {
            return;
        }
        let index = index.min(len - 1);
        let previous = self.active.get();

        // Wake a frozen tab by loading its saved address again.
        let wake_url = {
            let tabs = self.tabs.borrow();
            let tab = &tabs[index];
            tab.is_frozen()
                .then(|| tab.url.clone().unwrap_or_else(newtab::new_tab_url))
        };
        if let Some(url) = wake_url {
            let webview = self.new_webview(url);
            self.tabs.borrow_mut()[index].webview = Some(webview);
            info!("Woke tab {index}");
        }

        let now = Instant::now();
        let mut tabs = self.tabs.borrow_mut();
        if let Some(tab) = tabs.get_mut(previous) {
            tab.last_active = now;
        }
        tabs[index].last_active = now;
        self.active.set(index);
        for (i, tab) in tabs.iter().enumerate() {
            let Some(webview) = &tab.webview else {
                continue;
            };
            if i == index {
                webview.show();
                webview.set_focused(true);
            } else {
                webview.set_focused(false);
                webview.hide(); // hidden tabs are throttled by Servo
            }
        }
        drop(tabs);
        self.window.request_redraw();
    }

    fn close_tab(&self, index: usize) {
        let now_empty = {
            let mut tabs = self.tabs.borrow_mut();
            if index < tabs.len() {
                tabs.remove(index); // dropping the last handle closes the WebView
            }
            tabs.is_empty()
        };
        if now_empty {
            self.open_tab(newtab::new_tab_url());
        } else {
            let active = self.active.get();
            let next = if index < active || active >= self.tabs.borrow().len() {
                active.saturating_sub(1)
            } else {
                active
            };
            // The old active index may now point at a different tab: re-activate properly.
            self.active.set(usize::MAX);
            self.activate(next);
        }
    }

    /// Reload a frozen tab in the background (it stays hidden).
    fn wake(&self, index: usize) {
        let url = {
            let tabs = self.tabs.borrow();
            match tabs.get(index) {
                Some(tab) if tab.is_frozen() => tab.url.clone().unwrap_or_else(newtab::new_tab_url),
                _ => return,
            }
        };
        let webview = self.new_webview(url);
        if index != self.active.get() {
            webview.hide();
            webview.set_focused(false);
        }
        let mut tabs = self.tabs.borrow_mut();
        tabs[index].webview = Some(webview);
        tabs[index].last_active = Instant::now();
        info!("Woke tab {index} in the background");
    }

    /// Unload a background tab, keeping its address and title.
    fn freeze(&self, index: usize) {
        if index == self.active.get() {
            return;
        }
        let mut tabs = self.tabs.borrow_mut();
        if let Some(tab) = tabs.get_mut(index) {
            if !tab.is_frozen() {
                tab.refresh();
                tab.webview = None; // drops the page and frees its memory
                info!("Froze tab {index}: {}", tab.title);
            }
        }
    }

    /// Live readings for Sidebar › Control (every second), and the limiters.
    fn metrics(&self) {
        let now = Instant::now();
        let cpu = system::cpu_seconds();
        if let Some((at, before)) = self.last_metrics.get() {
            let dt = now.duration_since(at).as_secs_f64();
            if dt < 1.0 {
                return;
            }
            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1) as f64;
            let mut stats = self.stats.borrow_mut();
            stats.cpu_pct = (((cpu - before) / dt / cores) * 100.0).clamp(0.0, 100.0) as f32;
            stats.ram_bytes = system::memory_bytes();
            stats.net_bps = self.downloads.borrow().speed();
            stats.history_count = self.history.borrow().visits().len();
            stats.finished_downloads = self.downloads.borrow().finished_count();
        }
        self.last_metrics.set(Some((now, cpu)));

        let (cap, net) = {
            let s = self.settings.borrow();
            (
                s.cpu_limit.then_some(s.cpu_limit_pct),
                s.net_limit.then_some(s.net_limit_mbps),
            )
        };
        if self.applied_cpu_cap.get() != Some(cap) {
            system::set_cpu_cap(cap);
            self.applied_cpu_cap.set(Some(cap));
        }
        downloads::set_speed_limit(net.map(|m| m as u64 * 1_000_000).unwrap_or(0));
    }

    /// Periodic work: freezer rules, cleaner counters, CPU priority.
    fn housekeeping(&self) {
        self.metrics();
        let now = Instant::now();
        if now.duration_since(self.last_housekeeping.get()) < HOUSEKEEPING_INTERVAL {
            return;
        }
        self.last_housekeeping.set(now);

        let (auto_freeze, idle, limit, low_priority) = {
            let s = self.settings.borrow();
            (
                s.auto_freeze,
                Duration::from_secs(s.freeze_after_minutes as u64 * 60),
                s.tab_limit_enabled.then_some(s.tab_limit.max(1) as usize),
                s.low_cpu_priority,
            )
        };
        let active = self.active.get();

        // Idle rule.
        if auto_freeze {
            let idle_tabs: Vec<usize> = self
                .tabs
                .borrow()
                .iter()
                .enumerate()
                .filter(|(i, t)| {
                    *i != active && !t.is_frozen() && now.duration_since(t.last_active) >= idle
                })
                .map(|(i, _)| i)
                .collect();
            for i in idle_tabs {
                self.freeze(i);
            }
        }

        // RAM saver: keep at most `limit` tabs loaded, freezing the least recently used.
        if let Some(limit) = limit {
            loop {
                let candidate = {
                    let tabs = self.tabs.borrow();
                    let loaded = tabs.iter().filter(|t| !t.is_frozen()).count();
                    if loaded <= limit {
                        None
                    } else {
                        tabs.iter()
                            .enumerate()
                            .filter(|(i, t)| *i != active && !t.is_frozen())
                            .min_by_key(|(_, t)| t.last_active)
                            .map(|(i, _)| i)
                    }
                };
                match candidate {
                    Some(i) => self.freeze(i),
                    None => break,
                }
            }
        }

        // Save settings that changed, and new history.
        {
            let settings = self.settings.borrow();
            let mut saved = self.saved_settings.borrow_mut();
            if *settings != *saved {
                settings.save();
                *saved = settings.clone();
            }
        }
        self.history.borrow_mut().save_if_dirty();
        self.bookmarks.borrow_mut().save_if_dirty();
        self.downloads.borrow_mut().save_if_dirty();
        self.save_session();
        // Picks up filter lists that finished downloading.
        if self.lists_pending.get() {
            self.sync_extensions(true);
        }

        // RAM limiter: over the limit, freeze the least recently used background tab.
        let ram_cap = {
            let s = self.settings.borrow();
            s.ram_limit.then_some(s.ram_limit_mb as u64 * 1024 * 1024)
        };
        if let Some(cap) = ram_cap {
            if system::memory_bytes() > cap {
                let candidate = {
                    let tabs = self.tabs.borrow();
                    tabs.iter()
                        .enumerate()
                        .filter(|(i, t)| *i != self.active.get() && !t.is_frozen())
                        .min_by_key(|(_, t)| t.last_active)
                        .map(|(i, _)| i)
                };
                if let Some(i) = candidate {
                    info!("RAM limiter: over {} MB", cap / 1024 / 1024);
                    self.freeze(i);
                }
            }
        }

        // CPU limiter.
        if low_priority != self.applied_low_priority.get() {
            system::set_low_priority(low_priority);
            self.applied_low_priority.set(low_priority);
        }

        // Cleaner counters.
        let cache_entries = self.servo.network_manager().cache_entries().len();
        let sites = self
            .servo
            .site_data_manager()
            .site_data(StorageType::all())
            .len();
        let mut stats = self.stats.borrow_mut();
        stats.http_cache_entries = cache_entries;
        stats.sites_with_data = sites;
    }

    fn clean(&self, cache: bool, cookies: bool, site_storage: bool, history: bool) {
        let mut done = Vec::new();
        if history {
            let mut h = self.history.borrow_mut();
            h.clear();
            h.save_if_dirty();
            done.push("history");
        }
        if cache {
            self.servo.network_manager().clear_cache();
            done.push("cache");
        }
        if cookies {
            self.servo.site_data_manager().clear_cookies(None);
            done.push("cookies");
        }
        if site_storage {
            let manager = self.servo.site_data_manager();
            let sites: Vec<String> = manager
                .site_data(StorageType::Local | StorageType::Session)
                .iter()
                .map(|site| site.name())
                .collect();
            let names: Vec<&str> = sites.iter().map(String::as_str).collect();
            manager.clear_site_data(&names, StorageType::Local | StorageType::Session);
            done.push("site storage");
        }
        let mut stats = self.stats.borrow_mut();
        stats.last_clean = Some(format!("Cleared {} ✓", done.join(", ")));
        stats.http_cache_entries = self.servo.network_manager().cache_entries().len();
        stats.sites_with_data = self
            .servo
            .site_data_manager()
            .site_data(StorageType::all())
            .len();
    }

    /// Set up the built-in extensions for the current settings: user scripts
    /// (pop-up blocker, neon controls) and the ad-block lists. `force`
    /// re-checks filter lists that may have finished downloading.
    fn sync_extensions(&self, force: bool) {
        let settings = self.settings.borrow().clone();
        let previous = self.synced.borrow().clone();
        if !force && previous.as_ref() == Some(&settings) {
            return;
        }
        // Page scripts (apply to pages loaded from now on).
        let scripts_changed = previous
            .as_ref()
            .is_none_or(|p| page_scripts::signature(p) != page_scripts::signature(&settings));
        if scripts_changed {
            let mut current = self.user_scripts.borrow_mut();
            for script in current.drain(..) {
                self.content.remove_script(script);
            }
            for source in page_scripts::scripts(&settings) {
                let script = Rc::new(servo::UserScript::new(source, None));
                self.content.add_script(script.clone());
                current.push(script);
            }
        }
        // Ad-block lists.
        use filter_lists::{Status, ACCEPTABLE_ADS, ANNOYANCES};
        let pending = Cell::new(false);
        let optional = |on: bool, list| {
            if !on {
                filter_lists::retry(list);
                return None;
            }
            match filter_lists::ensure(list) {
                Status::Ready => filter_lists::cached(list),
                Status::Fetching => {
                    pending.set(true);
                    None
                }
                Status::Failed(_) => None,
            }
        };
        self.shields.set_lists(shields::ListChoice {
            easylist: settings.list_easylist,
            easyprivacy: settings.list_easyprivacy,
            annoyances: optional(settings.list_annoyances, ANNOYANCES),
            acceptable_ads: optional(settings.list_acceptable_ads, ACCEPTABLE_ADS),
            custom: filter_lists::custom(),
        });
        self.lists_pending.set(pending.get());
        *self.synced.borrow_mut() = Some(settings);
    }

    /// Remember open tabs for "Continue where you left off".
    fn save_session(&self) {
        let urls: Vec<String> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|t| t.url.as_ref())
            .filter(|u| !newtab::is_new_tab(u))
            .map(|u| u.to_string())
            .collect();
        storage::save_json("session.json", &urls);
    }

    /// Save everything before Lumox closes (and clear site data if asked to).
    fn shutdown(&self) {
        for tab in self.tabs.borrow_mut().iter_mut() {
            tab.refresh();
        }
        self.save_session();
        self.settings.borrow().save();
        self.history.borrow_mut().save_if_dirty();
        self.bookmarks.borrow_mut().save_if_dirty();
        self.downloads.borrow_mut().save_if_dirty();
        if self.settings.borrow().clear_on_exit {
            self.clean(false, true, true, false);
        }
    }

    /// The favicon key of the tab showing this web view.
    fn tab_key(&self, webview: &WebView) -> Option<u64> {
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.webview.as_ref() == Some(webview))
            .map(|t| t.key)
    }

    /// Address and title of the active tab, unless it is the new-tab page.
    fn current_page(&self) -> Option<(String, String)> {
        let webview = self.active_webview()?;
        let url = webview.url()?;
        if newtab::is_new_tab(&url) || !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        Some((url.to_string(), tab_title(&webview)))
    }

    /// What the active site has stored, for the site-info popover.
    fn site_summary(&self, cleared: bool) -> Option<SiteSummary> {
        let url = self.active_webview()?.url()?;
        let host = url.host_str()?.to_string();
        let bare = host.trim_start_matches("www.").to_string();
        let site = self
            .servo
            .site_data_manager()
            .site_data(StorageType::all())
            .into_iter()
            .find(|s| {
                let name = s.name();
                host == name || host.ends_with(&format!(".{name}")) || name.ends_with(&bare)
            });
        let types = site
            .as_ref()
            .map(|s| s.storage_types())
            .unwrap_or(StorageType::empty());
        Some(SiteSummary {
            secure: url.scheme() == "https",
            site: site.map(|s| s.name()).or_else(|| Some(bare.clone())),
            cookies: types.contains(StorageType::Cookies),
            local_storage: types.contains(StorageType::Local),
            session_storage: types.contains(StorageType::Session),
            cleared,
            host,
        })
    }

    /// Lay out the chrome, paint everything, then act on what the user clicked.
    fn redraw(&self) {
        self.housekeeping();
        self.sync_extensions(false);
        // Smooth scrolling: send this frame's share of the wheel animation.
        let step = self.smooth.borrow_mut().tick();
        if let Some((x, y)) = step {
            if let Some(webview) = self.active_webview() {
                webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x,
                        y,
                        z: 0.0,
                        mode: WheelMode::DeltaPixel,
                    },
                    self.smooth_point.get().into(),
                )));
            }
        }
        if self.smooth.borrow().is_active() {
            self.window.request_redraw();
        }

        let tab_infos: Vec<TabInfo> = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.iter_mut()
                .map(|tab| {
                    tab.refresh();
                    TabInfo {
                        title: tab.title.clone(),
                        loading: tab.webview.as_ref().is_some_and(|w| {
                            matches!(
                                w.load_status(),
                                LoadStatus::Started | LoadStatus::HeadParsed
                            )
                        }),
                        frozen: tab.is_frozen(),
                        host: tab
                            .url
                            .as_ref()
                            .filter(|u| !newtab::is_new_tab(u))
                            .and_then(|u| u.host_str().map(str::to_string)),
                        key: tab.key,
                    }
                })
                .collect()
        };
        let active = self.active_webview();

        let commands = {
            let mut chrome = self.chrome.borrow_mut();
            let mut settings = self.settings.borrow_mut();
            self.stats.borrow_mut().active_downloads = self.downloads.borrow().active_count();
            let stats = self.stats.borrow();
            let mut vault = self.vault.borrow_mut();
            let mut history = self.history.borrow_mut();
            let mut bookmarks = self.bookmarks.borrow_mut();
            let mut downloads = self.downloads.borrow_mut();
            downloads.set_folder(&settings.download_dir);
            downloads.tick();
            // Appearance and search settings take effect immediately.
            ui::apply_theme(settings.palette, settings.glow, settings.motion);
            newtab::set_engine(settings.search_engine);
            ui::set_glass(settings.glass_blur);
            let page_url = self.current_page();
            if let Some(webview) = &active {
                let location = match webview.url() {
                    Some(url) if newtab::is_new_tab(&url) => String::new(),
                    Some(url) => url.to_string(),
                    None => String::new(),
                };
                chrome.set_location(&location);
            }
            let commands = chrome.update(
                &self.window,
                &tab_infos,
                self.active.get(),
                active.as_ref(),
                active.as_ref().is_some_and(|w| w.can_go_back()),
                active.as_ref().is_some_and(|w| w.can_go_forward()),
                active
                    .as_ref()
                    .map(|w| w.load_status())
                    .unwrap_or(LoadStatus::Complete),
                &mut settings,
                &stats,
                &mut vault,
                &mut history,
                &mut bookmarks,
                &mut downloads,
                page_url.as_ref().map(|(u, _)| u.as_str()),
                active
                    .as_ref()
                    .map(|w| ui::page_cursor(w.cursor()))
                    .unwrap_or(egui::CursorIcon::Default),
            );
            chrome.paint(&self.window);
            if chrome.wants_repaint() {
                self.window.request_redraw();
            }
            commands
        };

        for command in commands {
            self.run(command);
        }
    }

    fn run(&self, command: Command) {
        match command {
            Command::NewTab => {
                self.open_tab(newtab::new_tab_url());
                self.chrome.borrow_mut().focus_location();
            }
            Command::CloseTab(index) => self.close_tab(index),
            Command::ActivateTab(index) => self.activate(index),
            Command::Back => {
                if let Some(w) = self.active_webview() {
                    w.go_back(1);
                }
            }
            Command::Forward => {
                if let Some(w) = self.active_webview() {
                    w.go_forward(1);
                }
            }
            Command::Reload => {
                if let Some(w) = self.active_webview() {
                    w.reload();
                }
            }
            Command::Go(text) => {
                if let Some(w) = self.active_webview() {
                    w.load(newtab::resolve_input(&text));
                    w.set_focused(true);
                }
                self.chrome.borrow().surrender_focus();
            }
            Command::FreezeTab(index) => self.freeze(index),
            Command::OpenPasswords => self.chrome.borrow_mut().open_passwords(),
            Command::OpenHistory => self.chrome.borrow_mut().open_history(),
            Command::Exit => {
                self.shutdown();
                std::process::exit(0);
            }
            Command::OpenPage(kind) => self.chrome.borrow_mut().open_page(kind),
            Command::ToggleBookmark => {
                if let Some((url, title)) = self.current_page() {
                    let mut bookmarks = self.bookmarks.borrow_mut();
                    let mut chrome = self.chrome.borrow_mut();
                    if bookmarks.contains(&url) {
                        // Already saved: show the editor instead of silently removing it.
                        let saved = bookmarks
                            .folders
                            .iter()
                            .flat_map(|f| f.items.iter())
                            .find(|b| b.url == url)
                            .map(|b| b.title.clone())
                            .unwrap_or(title);
                        let time = chrome.time();
                        chrome.show_bookmark_added(url, saved, time);
                    } else {
                        bookmarks.toggle(&url, &title);
                        let time = chrome.time();
                        chrome.show_bookmark_added(url, title, time);
                    }
                }
            }
            Command::OpenSiteInfo => {
                if let Some(summary) = self.site_summary(false) {
                    let mut chrome = self.chrome.borrow_mut();
                    let time = chrome.time();
                    chrome.show_site_info(summary, time);
                }
            }
            Command::ClearSite(site) => {
                self.servo
                    .site_data_manager()
                    .clear_site_data(&[site.as_str()], StorageType::all());
                if let Some(summary) = self.site_summary(true) {
                    self.chrome.borrow_mut().update_site_info(summary);
                }
            }
            Command::OpenUrl(url) => self.open_tab(newtab::resolve_input(&url)),
            Command::Clean {
                cache,
                cookies,
                site_storage,
                history,
                downloads,
            } => {
                if downloads {
                    self.downloads.borrow_mut().clear_completed();
                }
                self.clean(cache, cookies, site_storage, history);
            }
            Command::WakeTab(index) => self.wake(index),
            Command::CloseOverlays => self.chrome.borrow_mut().close_overlays(),
            Command::OpenSettings(section) => {
                let mut chrome = self.chrome.borrow_mut();
                chrome.open_settings_section(section);
            }
        }
        self.window.request_redraw();
    }

    /// Browser shortcuts that are never sent to the page. Returns true if handled.
    fn handle_shortcut(&self, event: &KeyEvent) -> bool {
        if event.state != ElementState::Pressed || !self.modifiers.get().control_key() {
            return false;
        }
        let Key::Character(ref c) = event.logical_key else {
            return false;
        };
        match c.to_lowercase().as_str() {
            "t" => self.run(Command::NewTab),
            "w" => self.run(Command::CloseTab(self.active.get())),
            "l" => self.chrome.borrow_mut().focus_location(),
            "r" => self.run(Command::Reload),
            "h" => self.run(Command::OpenHistory),
            "d" => self.run(Command::ToggleBookmark),
            "j" => self.run(Command::OpenPage(PageKind::Downloads)),
            "o" if self.modifiers.get().shift_key() => {
                self.run(Command::OpenPage(PageKind::Bookmarks))
            }
            _ => return false,
        }
        self.window.request_redraw();
        true
    }

    fn mouse_over_chrome(&self) -> bool {
        match self.mouse_logical.get() {
            Some((x, y)) => self.chrome.borrow().is_chrome_at(x, y),
            None => true,
        }
    }

    fn handle_mouse_move(&self, webview: &WebView, position: PhysicalPosition<f64>) {
        let scale = self.window.scale_factor() as f32;
        let (ox, oy) = self.chrome.borrow().content_origin();
        let point = Point2D::new(
            position.x as f32 - ox * scale,
            position.y as f32 - oy * scale,
        );
        let previous = self.mouse_in_page.replace(point);

        let page: Rect<f32, DevicePixel> = webview.size().into();
        if !page.contains(point) || self.mouse_over_chrome() {
            if page.contains(previous) {
                webview.notify_input_event(InputEvent::MouseLeftViewport(
                    MouseLeftViewportEvent::default(),
                ));
            }
            return;
        }
        webview.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(point.into())));
    }

    fn handle_mouse_button(&self, webview: &WebView, button: MouseButton, state: ElementState) {
        let point = self.mouse_in_page.get();
        let page: Rect<f32, DevicePixel> = webview.size().into();
        if !page.contains(point) {
            return;
        }
        let button = match button {
            MouseButton::Left => ServoMouseButton::Primary,
            MouseButton::Right => ServoMouseButton::Secondary,
            MouseButton::Middle => ServoMouseButton::Auxiliary,
            MouseButton::Back => ServoMouseButton::Back,
            MouseButton::Forward => ServoMouseButton::Forward,
            MouseButton::Other(value) => ServoMouseButton::Other(value),
        };
        let action = match state {
            ElementState::Pressed => MouseButtonAction::Down,
            ElementState::Released => MouseButtonAction::Up,
        };
        webview.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
            action,
            button,
            point.into(),
        )));
    }

    fn handle_window_event(&self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        // Resize the window surface first so the redraw below uses the right size.
        if let WindowEvent::Resized(size) = event {
            if self.inner_size.get() != size {
                self.inner_size.set(size);
                self.window_context.resize(size);
                self.window.request_redraw();
            }
        }

        match &event {
            WindowEvent::CloseRequested => {
                self.shutdown();
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers.set(modifiers.state()),
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.scale_factor();
                self.mouse_logical.set(Some((
                    (position.x / scale) as f32,
                    (position.y / scale) as f32,
                )));
            }
            WindowEvent::KeyboardInput { event, .. } if self.handle_shortcut(event) => return,
            _ => {}
        }

        // Decide whether egui (the chrome) or the web page gets this event.
        let to_page = match &event {
            WindowEvent::MouseWheel { .. } | WindowEvent::MouseInput { .. } => {
                let over_page = !self.mouse_over_chrome();
                if over_page {
                    let mut chrome = self.chrome.borrow_mut();
                    chrome.surrender_focus();
                    if matches!(
                        event,
                        WindowEvent::MouseInput {
                            state: ElementState::Pressed,
                            ..
                        }
                    ) {
                        chrome.close_sidebar_panel(); // click outside closes the sidebar panel
                    }
                }
                over_page
            }
            WindowEvent::KeyboardInput { .. } => !self.chrome.borrow().has_keyboard_focus(),
            _ => {
                let response = self
                    .chrome
                    .borrow_mut()
                    .on_window_event(&self.window, &event);
                if response.repaint {
                    self.window.request_redraw();
                }
                // egui sees every CursorMoved (for hover effects); the page gets it too.
                matches!(event, WindowEvent::CursorMoved { .. })
                    || !response.consumed && !matches!(event, WindowEvent::CursorMoved { .. })
            }
        };
        if !to_page {
            if matches!(
                event,
                WindowEvent::MouseWheel { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::KeyboardInput { .. }
            ) {
                let response = self
                    .chrome
                    .borrow_mut()
                    .on_window_event(&self.window, &event);
                if response.repaint {
                    self.window.request_redraw();
                }
            }
            return;
        }

        let Some(webview) = self.active_webview() else {
            return;
        };
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let keyboard_event = keyboard_event_from_winit(&event, self.modifiers.get());
                webview.notify_input_event(InputEvent::Keyboard(keyboard_event));
            }
            WindowEvent::CursorMoved { position, .. } => self.handle_mouse_move(&webview, position),
            WindowEvent::CursorLeft { .. } => {
                let page: Rect<f32, DevicePixel> = webview.size().into();
                if page.contains(self.mouse_in_page.get()) {
                    webview.notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Back, ElementState::Pressed) => self.run(Command::Back),
                (MouseButton::Forward, ElementState::Pressed) => self.run(Command::Forward),
                _ => self.handle_mouse_button(&webview, button, state),
            },
            WindowEvent::MouseWheel { delta, .. } => {
                // Smooth scrolling for mouse wheels (touchpads send pixel deltas).
                let smooth = {
                    let s = self.settings.borrow();
                    s.smooth_scroll
                        .then_some((s.smooth_step as f64, s.smooth_time, s.smooth_accel))
                };
                if let (Some((step, time, accel)), MouseScrollDelta::LineDelta(dx, dy)) =
                    (smooth, delta)
                {
                    self.smooth_point.set(self.mouse_in_page.get());
                    self.smooth
                        .borrow_mut()
                        .add(dx as f64, dy as f64, step, time, accel);
                    self.window.request_redraw();
                    return;
                }
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        ((dx * LINE_WIDTH) as f64, (dy * LINE_HEIGHT) as f64)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y),
                };
                webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x,
                        y,
                        z: 0.0,
                        mode: WheelMode::DeltaPixel,
                    },
                    self.mouse_in_page.get().into(),
                )));
            }
            _ => {}
        }
    }
}

/// Convert Servo's favicon image to an egui image (from servoshell's gui.rs).
fn favicon_to_egui(image: &servo::Image) -> egui::ColorImage {
    let size = [image.width as usize, image.height as usize];
    let data = image.data();
    match image.format {
        servo::PixelFormat::K8 => egui::ColorImage::from_gray(size, data),
        servo::PixelFormat::KA8 => {
            let rgba: Vec<u8> = data
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect();
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
        servo::PixelFormat::RGB8 => egui::ColorImage::from_rgb(size, data),
        servo::PixelFormat::RGBA8 => egui::ColorImage::from_rgba_unmultiplied(size, data),
        servo::PixelFormat::BGRA8 => {
            let rgba: Vec<u8> = data
                .chunks_exact(4)
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect();
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
    }
}

fn tab_title(webview: &WebView) -> String {
    if let Some(title) = webview.page_title().filter(|t| !t.trim().is_empty()) {
        return title;
    }
    match webview.url() {
        Some(url) if newtab::is_new_tab(&url) => "New Tab".into(),
        Some(url) => url.host_str().unwrap_or(url.as_str()).to_string(),
        None => "New Tab".into(),
    }
}

/// Servo calls these when pages change. We mostly redraw; `redraw` reads fresh state.
impl WebViewDelegate for Lumox {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }
    fn notify_url_changed(&self, _: WebView, _: Url) {
        self.window.request_redraw();
    }
    fn notify_page_title_changed(&self, _: WebView, _: Option<String>) {
        self.window.request_redraw();
    }
    fn notify_cursor_changed(&self, _webview: WebView, _cursor: servo::Cursor) {
        // The chrome applies the page's cursor on the next frame.
        self.window.request_redraw();
    }
    fn notify_favicon_changed(&self, webview: WebView) {
        let image = webview.favicon().map(|image| favicon_to_egui(&image));
        if let Some(key) = self.tab_key(&webview) {
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.set_favicon(key, image);
            }
        }
        self.window.request_redraw();
    }
    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        // A new page starts without the old page's icon; letter tile until it sends one.
        if matches!(status, LoadStatus::Started) {
            if let Some(key) = self.tab_key(&webview) {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.set_favicon(key, None);
                }
            }
        }
        if matches!(status, LoadStatus::Complete) {
            if let Some(url) = webview.url() {
                let title = webview.page_title().unwrap_or_default();
                self.history.borrow_mut().record(url.as_str(), &title);
            }
        }
        self.window.request_redraw();
    }
    fn notify_history_changed(&self, _: WebView, _: Vec<Url>, _: usize) {
        self.window.request_redraw();
    }
    /// target="_blank" links and window.open(): open in a new tab.
    fn request_create_new(&self, parent: WebView, request: CreateNewWebViewRequest) {
        let webview = request
            .builder(self.page_context.clone())
            .hidpi_scale_factor(self.scale())
            .delegate(parent.delegate())
            .user_content_manager(self.content.clone())
            .build();
        self.add_and_activate(webview);
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        warn!("A tab crashed: {reason}");
    }

    /// Shields: every network request passes through here before it is made.
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let request = load.request();
        if request.is_for_main_frame {
            // Links to files are downloaded by Lumox instead of shown.
            if downloads::is_download(request.url.as_url()) {
                let url = request.url.as_str().to_string();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                self.downloads.borrow_mut().start(&url);
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    let time = chrome.time();
                    chrome.show_downloads_popover(time);
                }
                self.window.request_redraw();
            }
            return; // never block navigating to a page the user asked for
        }
        let (block_ads, block_miners) = {
            let s = self.settings.borrow();
            (s.block_ads, s.block_miners)
        };
        let url = request.url.as_str().to_string();
        let page = webview
            .url()
            .map(|u| u.to_string())
            .or_else(|| {
                request
                    .referrer_url
                    .as_ref()
                    .map(|u| u.as_str().to_string())
            })
            .unwrap_or_default();
        let destination = format!("{:?}", request.destination);

        if let Some(kind) = self
            .shields
            .check(&url, &page, &destination, block_ads, block_miners)
        {
            {
                let mut stats = self.stats.borrow_mut();
                match kind {
                    Blocked::Ad => stats.blocked_ads += 1,
                    Blocked::Miner => stats.blocked_miners += 1,
                }
            }
            let response = WebResourceResponse::new(request.url.as_url().clone());
            load.intercept(response).cancel();
        }
        // Returning without intercepting lets the request continue normally.
    }
}

// ── winit glue ───────────────────────────────────────────────────────────────

enum App {
    Initial { waker: Waker, start_url: Url },
    Running(Rc<Lumox>),
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let App::Initial { waker, start_url } = self else {
            return;
        };

        let attributes = Window::default_attributes()
            .with_theme(Some(winit::window::Theme::Dark))
            .with_title("Lumox")
            // Lumox draws its own title-bar buttons in the tab strip (like the mockup).
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            .with_min_inner_size(LogicalSize::new(560.0, 360.0))
            .with_visible(false); // shown once the chrome is ready
                                  // Windows 11: black title bar and a violet hairline border, to match Lumox.
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::{Color, CornerPreference, WindowAttributesExtWindows};
            attributes
                .with_undecorated_shadow(true)
                .with_corner_preference(CornerPreference::Round)
                .with_title_background_color(Some(Color::from_rgb(0, 0, 0)))
                .with_title_text_color(Color::from_rgb(228, 228, 235))
                .with_border_color(Some(Color::from_rgb(52, 38, 96)))
        };
        let window = event_loop
            .create_window(attributes)
            .expect("Failed to create window");

        let display_handle = event_loop.display_handle().expect("No display handle");
        let window_handle = window.window_handle().expect("No window handle");
        let inner_size = window.inner_size();
        let window_context = Rc::new(
            WindowRenderingContext::new(display_handle, window_handle, inner_size)
                .expect("Could not create a rendering context for the window"),
        );
        window_context
            .make_current()
            .expect("Could not make the window rendering context current");
        let page_context = Rc::new(window_context.offscreen_context(inner_size));

        let chrome = Chrome::new(&window, event_loop, page_context.clone());

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let settings = Settings::load();
        let content = Rc::new(servo::UserContentManager::new(&servo));
        let lumox = Rc::new(Lumox {
            window,
            servo,
            window_context,
            page_context,
            chrome: RefCell::new(chrome),
            tabs: RefCell::new(Vec::new()),
            active: Cell::new(0),
            settings: RefCell::new(settings.clone()),
            saved_settings: RefCell::new(settings),
            history: RefCell::new(History::load()),
            bookmarks: RefCell::new(Bookmarks::load()),
            downloads: RefCell::new(Downloads::load()),
            content,
            user_scripts: RefCell::new(Vec::new()),
            synced: RefCell::new(None),
            smooth: RefCell::new(smooth_scroll::SmoothScroll::default()),
            smooth_point: Cell::new(Point2D::zero()),
            lists_pending: Cell::new(false),
            last_metrics: Cell::new(None),
            applied_cpu_cap: Cell::new(None),
            stats: RefCell::new(Stats::default()),
            shields: Shields::new(),
            vault: RefCell::new(Vault::load()),
            me: RefCell::new(Weak::new()),
            mouse_in_page: Cell::new(Point2D::zero()),
            mouse_logical: Cell::new(None),
            modifiers: Cell::new(ModifiersState::empty()),
            inner_size: Cell::new(inner_size),
            last_housekeeping: Cell::new(Instant::now()),
            applied_low_priority: Cell::new(false),
        });
        *lumox.me.borrow_mut() = Rc::downgrade(&lumox);
        lumox.sync_extensions(true);
        // On startup: an address given on the command line, else Settings › On startup.
        let explicit = std::env::args().nth(1).is_some();
        let (startup, startup_url) = {
            let s = lumox.settings.borrow();
            (s.startup, s.startup_url.clone())
        };
        let restored: Vec<String> = if explicit {
            Vec::new()
        } else {
            match startup {
                1 => storage::load_json::<Vec<String>>("session.json").unwrap_or_default(),
                2 if !startup_url.trim().is_empty() => vec![startup_url],
                _ => Vec::new(),
            }
        };
        if restored.is_empty() {
            lumox.open_tab(start_url.clone());
        } else {
            for url in restored {
                lumox.open_tab(newtab::resolve_input(&url));
            }
            lumox.activate(0);
        }

        *self = App::Running(lumox);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: WakerEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
            lumox.handle_window_event(event_loop, event);
        }
    }
}

/// Lets Servo's background threads wake winit's event loop.
#[derive(Clone)]
struct Waker(EventLoopProxy<WakerEvent>);

#[derive(Debug)]
struct WakerEvent;

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if let Err(error) = self.0.send_event(WakerEvent) {
            warn!(?error, "Failed to wake event loop");
        }
    }
}
