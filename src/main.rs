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
mod auth;
mod bookmarks;
mod bookmarks_page;
mod certview;
mod cookie_vault;
mod crash_log;
mod devtools;
mod download_page;
mod downloads;
mod extensions_page;
mod extra_pages;
mod eyedropper;
mod filter_lists;
mod geolocation;
mod history;
mod history_window;
mod hls;
mod keyutils;
mod lock_screen;
mod neon;
mod newtab;
mod page_controls;
mod page_scripts;
mod pages;
mod palette;
mod passwords;
mod pdf_viewer;
mod popovers;
mod print;
mod profile_lock;
mod profile_picker;
mod settings;
mod settings_page;
mod shields;
mod sidebar;
mod smooth_scroll;
mod storage;
mod suggest;
mod system;
mod tabs;
mod toast;
mod transition;
mod ui;
mod updates;
mod userscripts;
mod vault;
mod wallet;
mod welcome;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::error::Error;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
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
/// How long a woken tab may keep the old frame (under the switch veil) while
/// its page loads, so it appears styled instead of as bare text.
const WAKE_HOLD_MS: u64 = 3000;
/// How often the cleaner's counters and the freezer rules are refreshed.
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(5);

/// "When Lumox starts: Ask me": show the profile picker in the first window.
static ASK_PROFILE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// An address was given on the command line (skip restoring the last session).
static EXPLICIT_ADDRESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Started by "Restart Lumox": bring the last session's tabs back.
static RESTORE_SESSION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn main() -> Result<(), Box<dyn Error>> {
    crash_log::install();
    // Servo's networking needs a TLS crypto provider installed first.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Failed to install crypto provider");

    // GStreamer looks for its plugins next to lumox.exe only. Servo loads its
    // own list from there, but extra decoders Lumox ships (AV1 via dav1d,
    // hardware decoding via d3d11) must be found by GStreamer's own scan, and
    // a GStreamer installed elsewhere on the PC must not be mixed in.
    #[cfg(windows)]
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        if std::env::var_os("GST_PLUGIN_PATH").is_none() {
            std::env::set_var("GST_PLUGIN_PATH", &dir);
        }
        if std::env::var_os("GST_PLUGIN_SYSTEM_PATH_1_0").is_none() {
            std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &dir);
        }
        // Cameras: this GStreamer's Media Foundation provider doesn't list
        // them, so the (deprecated but working) ksvideosrc stays the source.
        // GStreamer's HLS/DASH downloads (souphttpsrc) need GIO's TLS module.
        // GIO loads every DLL in its module folder, so give it a folder of
        // its own (in local app data; Program Files isn't writable).
        let module = dir.join("gioopenssl.dll");
        if module.exists() && std::env::var_os("GIO_MODULE_DIR").is_none() {
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                let target = std::path::PathBuf::from(base)
                    .join("Lumox")
                    .join("gio-modules");
                let copy = target.join("gioopenssl.dll");
                let same = std::fs::metadata(&copy)
                    .ok()
                    .zip(std::fs::metadata(&module).ok())
                    .is_some_and(|(a, b)| a.len() == b.len());
                let ready = same
                    || (std::fs::create_dir_all(&target).is_ok()
                        && std::fs::copy(&module, &copy).is_ok());
                if ready {
                    std::env::set_var("GIO_MODULE_DIR", &target);
                }
            }
        }
    }

    // Servo logs every request the ad blocker cancels as an error; keep the
    // console for real problems.
    if std::env::var_os("RUST_LOG").is_none() {
        std::env::set_var("RUST_LOG", QUIET_LOG);
    }

    // lumox [--private | --guest] [--profile NAME | --main] [address]
    let mut mode = storage::Mode::Normal;
    let mut profile = None;
    let mut chosen = false;
    let mut address = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--private" => mode = storage::Mode::Private,
            "--guest" => mode = storage::Mode::Guest,
            "--profile" => {
                profile = args
                    .next()
                    .filter(|p| !p.is_empty() && !p.contains(['/', '\\']) && !p.contains(".."));
                chosen = true;
            }
            "--main" => chosen = true,
            "--restore" => RESTORE_SESSION.store(true, std::sync::atomic::Ordering::Relaxed),
            "--key-stdin" => profile_lock::read_handed_key(),
            _ if address.is_none() => address = Some(arg),
            _ => {}
        }
    }
    // No profile asked for: Settings › You and sync › When Lumox starts.
    if !chosen && mode == storage::Mode::Normal {
        let book = storage::profile_book();
        match book.start {
            1 if !book.last.is_empty() && book.get(&book.last).is_some() => {
                profile = Some(book.last.clone());
            }
            2 if !book.profiles.is_empty() && address.is_none() => {
                ASK_PROFILE.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            _ => {}
        }
    }
    storage::init(mode, profile);
    // Guest folders are deleted when the window closes: their notes go to
    // the main folder.
    crash_log::use_folder(if mode == storage::Mode::Guest {
        storage::root_dir()
    } else {
        storage::data_dir()
    });
    storage::mark_profile_used();
    newtab::set_mode(mode);
    newtab::set_shortcuts(&Settings::load().shortcuts);
    start_log(mode);
    let explicit_address = address.is_some();
    let start_url = address
        .map(|arg| newtab::resolve_input(&arg))
        .unwrap_or_else(newtab::new_tab_url);
    EXPLICIT_ADDRESS.store(explicit_address, std::sync::atomic::Ordering::Relaxed);

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("Failed to create event loop");
    let mut app = App::Initial {
        waker: Waker(event_loop.create_proxy()),
        start_url,
    };
    Ok(event_loop.run_app(&mut app)?)
}

/// Open a window of the profile in `dir` ("" = main). A window of this
/// same, unlocked profile gets its key, so it doesn't ask for the PIN again.
fn launch_profile(args: &[&str], dir: &str) {
    let here = storage::profile().unwrap_or_default();
    let key = (storage::mode() != storage::Mode::Guest && dir == here)
        .then(vault::profile_key)
        .flatten();
    storage::launch_keyed(args, key);
}

/// The key of a Ctrl shortcut, lowercased. On Windows, Ctrl changes what
/// the key "types" (control characters), and non-Latin layouts type other
/// letters, so fall back to the key's position (like Chrome does).
fn shortcut_char(event: &KeyEvent) -> Option<char> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    if let Key::Character(text) = &event.logical_key {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() || matches!(c, '=' | '+' | '-') {
                return Some(c);
            }
        }
    }
    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };
    let letters = [
        (KeyCode::KeyA, 'a'),
        (KeyCode::KeyB, 'b'),
        (KeyCode::KeyC, 'c'),
        (KeyCode::KeyD, 'd'),
        (KeyCode::KeyE, 'e'),
        (KeyCode::KeyF, 'f'),
        (KeyCode::KeyG, 'g'),
        (KeyCode::KeyH, 'h'),
        (KeyCode::KeyI, 'i'),
        (KeyCode::KeyJ, 'j'),
        (KeyCode::KeyK, 'k'),
        (KeyCode::KeyL, 'l'),
        (KeyCode::KeyM, 'm'),
        (KeyCode::KeyN, 'n'),
        (KeyCode::KeyO, 'o'),
        (KeyCode::KeyP, 'p'),
        (KeyCode::KeyQ, 'q'),
        (KeyCode::KeyR, 'r'),
        (KeyCode::KeyS, 's'),
        (KeyCode::KeyT, 't'),
        (KeyCode::KeyU, 'u'),
        (KeyCode::KeyV, 'v'),
        (KeyCode::KeyW, 'w'),
        (KeyCode::KeyX, 'x'),
        (KeyCode::KeyY, 'y'),
        (KeyCode::KeyZ, 'z'),
        (KeyCode::Digit0, '0'),
        (KeyCode::Digit1, '1'),
        (KeyCode::Digit2, '2'),
        (KeyCode::Digit3, '3'),
        (KeyCode::Digit4, '4'),
        (KeyCode::Digit5, '5'),
        (KeyCode::Digit6, '6'),
        (KeyCode::Digit7, '7'),
        (KeyCode::Digit8, '8'),
        (KeyCode::Digit9, '9'),
        (KeyCode::Equal, '='),
        (KeyCode::Minus, '-'),
        (KeyCode::NumpadAdd, '+'),
        (KeyCode::NumpadSubtract, '-'),
        (KeyCode::Numpad0, '0'),
    ];
    letters.iter().find(|(k, _)| *k == code).map(|&(_, c)| c)
}

/// Servo's log filter by default: real problems only (the ad blocker's
/// cancelled requests would otherwise flood it as errors).
const QUIET_LOG: &str = "error,servo=warn,servo_media=warn,servo_media_gstreamer=warn,\
    script::dom::html::scripting::htmlscriptelement=off,\
    script::scripting::script_module=off,script::dom::bindings::error=off";

/// With Error logging on: every warning, including networking (pages that
/// fail with "client error (SendRequest)" and the like).
const DIAGNOSTIC_LOG: &str = "warn,\
    script::dom::html::scripting::htmlscriptelement=off,\
    script::scripting::script_module=off,script::dom::bindings::error=off";

/// Diagnostics (Settings › About › Error logging, off by default, or the
/// LUMOX_LOG variable): Lumox's log goes to `lumox.log` and Servo's (its
/// standard error output) to `servo.log` in the data folder; the previous
/// run's logs are kept as `*.old.log`. Private windows write nothing, since
/// the logs name the pages visited.
fn start_log(mode: storage::Mode) {
    if mode == storage::Mode::Private {
        return;
    }
    if !Settings::load().error_log && std::env::var_os("LUMOX_LOG").is_none() {
        return;
    }
    let Some(dir) = storage::data_dir() else {
        return;
    };
    if std::env::var("RUST_LOG").as_deref() == Ok(QUIET_LOG) {
        std::env::set_var("RUST_LOG", DIAGNOSTIC_LOG);
    }
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("lumox.log");
    let _ = std::fs::rename(&path, dir.join("lumox.old.log"));
    let Ok(file) = std::fs::File::create(&path) else {
        return;
    };
    let filter = std::env::var("LUMOX_LOG").unwrap_or_else(|_| {
        format!(
            "{},lumox=info",
            std::env::var("RUST_LOG").unwrap_or_else(|_| "error".into())
        )
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
        .with_writer(std::sync::Mutex::new(file))
        .with_ansi(false)
        .with_thread_names(true)
        .try_init();
    info!("Lumox {} log started", env!("CARGO_PKG_VERSION"));

    // GStreamer (video, audio, Web Audio): its warnings and errors go to
    // gst.log, plus the audio sink, player and clock details.
    if std::env::var_os("GST_DEBUG").is_none() {
        let gst_log = dir.join("gst.log");
        let _ = std::fs::rename(&gst_log, dir.join("gst.old.log"));
        std::env::set_var(
            "GST_DEBUG",
            "2,wasapi*:4,audiobasesink:4,basesink:3,playbin*:3,servo*:4",
        );
        std::env::set_var("GST_DEBUG_FILE", &gst_log);
        std::env::set_var("GST_DEBUG_NO_COLOR", "1");
    }

    // Servo logs with the `log` crate to standard error (`setup_logging`).
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
        let servo_log = dir.join("servo.log");
        let _ = std::fs::rename(&servo_log, dir.join("servo.old.log"));
        if let Ok(file) = std::fs::File::create(&servo_log) {
            let handle = file.into_raw_handle();
            // SAFETY: the handle stays open for the rest of the process.
            unsafe {
                SetStdHandle(STD_ERROR_HANDLE, handle as _);
            }
        }
    }
}

/// What DevTools keeps for one tab: its console messages and network log.
#[derive(Default)]
struct TabDev {
    console: Vec<devtools::ConsoleEntry>,
    network: Vec<devtools::NetEntry>,
    started: Option<Instant>,
    /// (DOMContentLoaded, load) in ms.
    timing: Option<(f64, f64)>,
}

/// Answers from the page for DevTools (filled by evaluate_javascript callbacks).
enum DevResult {
    Tree(String),
    Details(String),
    Applied(String),
    Run(String),
    Timing(u64, String),
    Picked(String),
    /// Text for the clipboard (Copy element / selector).
    Copy(String),
    Storage(String),
}

/// Map Servo's request destination to the Network tab's types.
fn net_kind(destination: &str, main_frame: bool) -> &'static str {
    if main_frame {
        return "doc";
    }
    match destination {
        "Document" | "IFrame" | "Frame" => "doc",
        "Style" | "Xslt" => "css",
        "Script" | "Worker" | "SharedWorker" | "ServiceWorker" | "AudioWorklet"
        | "PaintWorklet" | "Json" => "js",
        "Image" => "img",
        "Font" => "font",
        "Audio" | "Video" | "Track" => "media",
        "None" => "fetch",
        _ => "other",
    }
}

/// Middle-click autoscroll: the page scrolls toward the pointer, faster the
/// further it is from where the wheel was clicked.
#[derive(Clone, Copy)]
struct AutoScroll {
    /// Where the wheel was pressed (device px in the page).
    anchor: Point2D<f32, DevicePixel>,
    /// Last scroll step.
    last: Instant,
    /// The pointer left the dead zone while the wheel was held: releasing the
    /// wheel ends it (drag style). Otherwise it stays on until the next click.
    dragged: bool,
    /// The wheel is still held down.
    held: bool,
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
    /// When the current page started loading (cleared when it completes).
    load_started: Option<Instant>,
    /// Pinned tabs sit first in the strip, icon only.
    pinned: bool,
    /// The space this tab belongs to.
    space: usize,
}

/// The space on screen; new tabs join it.
static ACTIVE_SPACE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn active_space() -> usize {
    ACTIVE_SPACE.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy)]
struct SplitState {
    key: u64,
    ratio: f32,
    focus_right: bool,
}

/// The site a tab is on (for grouping).
fn tab_host(tab: &Tab) -> Option<String> {
    tab.webview
        .as_ref()
        .and_then(|w| w.url())
        .or_else(|| tab.url.clone())
        .filter(|u| !newtab::is_new_tab(u))
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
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
            load_started: None,
            pinned: false,
            space: active_space(),
        }
    }

    /// A tab that isn't loaded yet (it loads when activated).
    fn frozen(url: Url) -> Self {
        let title = if newtab::is_new_tab(&url) {
            "New Tab".to_string()
        } else {
            url.host_str().unwrap_or(url.as_str()).to_string()
        };
        Self {
            webview: None,
            url: Some(url),
            title,
            last_active: Instant::now(),
            key: NEXT_TAB_KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            load_started: None,
            pinned: false,
            space: active_space(),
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
    /// Pickers, dialogs and menus pages asked for, and permission prompts.
    controls: RefCell<page_controls::PageControls>,
    /// Wakes the event loop from other threads (file dialogs).
    waker: Waker,
    /// Split view: which tab is in the right pane, the divider, which pane has focus.
    split: Cell<Option<SplitState>>,
    split_ctx: RefCell<Option<Rc<OffscreenRenderingContext>>>,
    /// Smooth scrolling goes to the right pane (split view).
    smooth_right: Cell<bool>,
    /// When the next frame for the chrome's ambient animations (beams) is due.
    next_ambient: Cell<Option<std::time::Instant>>,
    /// Class/id lists pages sent back for generic element hiding: (page, JSON).
    cosmetic_queue: Rc<RefCell<Vec<(WebView, String, String)>>>,
    /// Recently closed tabs, newest last (Ctrl+Shift+T).
    closed: RefCell<Vec<Url>>,
    /// The tab list last written to session.json.
    saved_session: RefCell<Vec<String>>,
    /// Last known scroll position of loaded tabs (by tab key).
    scroll_memory: Rc<RefCell<HashMap<u64, (f64, f64)>>>,
    /// Frozen tabs' scroll positions, put back when the page loads again.
    restore_scroll: RefCell<HashMap<u64, (f64, f64)>>,
    /// Page weight per tab key, for the tab tooltip.
    tab_usage: Rc<RefCell<HashMap<u64, ui::TabUsage>>>,
    /// A page screenshot for the eyedropper: (width, height, RGBA).
    color_shot: Rc<RefCell<Option<(usize, usize, Vec<u8>)>>>,
    /// The frame (its origin) whose card or sign-in field was reported last;
    /// None: the top page's.
    fill_target: RefCell<Option<String>>,
    /// Windows Hello's answer for a card fill: (card index, result).
    hello_result: Arc<Mutex<Option<(usize, system::Hello)>>>,
    /// Find in page: the answer from the page ("3/12").
    find_result: Rc<RefCell<Option<String>>>,
    /// Sign-in forms that were submitted: (page, JSON with site/user/pass).
    pw_queue: Rc<RefCell<Vec<(WebView, String)>>>,
    window_focused: Cell<bool>,
    /// The page capture for print preview, filled in by Servo.
    print_shot: Rc<RefCell<Option<servo::RgbaImage>>>,
    /// Scripts Servo injects into pages (pop-up blocker, neon controls).
    content: Rc<servo::UserContentManager>,
    user_scripts: RefCell<Vec<Rc<servo::UserScript>>>,
    /// The settings the built-in extensions were last set up for.
    synced: RefCell<Option<Settings>>,
    /// The settings Lumox started with (for "restart to apply").
    startup_settings: Settings,
    /// Which restart-only settings the last toast was about ("" = none).
    restart_offered: RefCell<String>,
    /// DevTools: per-tab console and network logs (by tab key), page answers,
    /// and downloaded source files.
    dev_logs: RefCell<HashMap<u64, TabDev>>,
    dev_results: Rc<RefCell<Vec<DevResult>>>,
    dev_sources: Arc<Mutex<Vec<(String, Result<String, String>)>>>,
    /// New-tab shortcuts: icon lookups finished on worker threads, the pages
    /// waiting for them (by host), icons found this session (by host), and
    /// tab actions to run on the next frame.
    shortcut_icons: Arc<Mutex<Vec<(String, Result<Option<String>, String>)>>>,
    shortcut_pages: RefCell<Vec<(WebView, String)>>,
    shortcut_icon_cache: RefCell<HashMap<String, String>>,
    shortcut_cmds: RefCell<Vec<Command>>,
    /// A page waiting for HTTP sign-in details (dropping it cancels).
    auth_pending: RefCell<Option<(WebView, servo::AuthenticationRequest)>>,
    /// HLS playlists Lumox is fetching for media elements (see hls.rs):
    /// the held loads by id, and finished fetches from worker threads.
    /// (Servo doesn't export the intercepted-load type by name, so each held
    /// load waits inside the closure that completes it.)
    hls_loads: RefCell<HashMap<u64, Box<dyn FnOnce(Result<Vec<u8>, String>)>>>,
    hls_done: Arc<Mutex<Vec<(u64, Result<Vec<u8>, String>)>>>,
    hls_next: Cell<u64>,
    /// Update check result from its thread (true = the user asked), and the
    /// release the toast is offering.
    update_result: Arc<Mutex<Option<(bool, Result<Option<updates::Offer>, String>)>>>,
    update_offer: RefCell<Option<updates::Offer>>,
    /// An app link (steam:…) waiting for "Open app".
    pending_app: RefCell<Option<String>>,
    /// User scripts downloaded after a click on a .user.js link.
    script_fetch: Arc<Mutex<Vec<Result<settings::UserScriptEntry, String>>>>,
    /// Certificates read for the viewer, by (host, port), with when.
    cert_cache: RefCell<HashMap<(String, u16), (Instant, certview::CertState)>>,
    /// Certificates read on worker threads, waiting to go into the cache.
    cert_done: Arc<Mutex<Vec<(String, u16, Result<certview::CertReport, String>)>>>,
    /// The one waiting for "Install" on its toast.
    pending_script: RefCell<Option<settings::UserScriptEntry>>,
    /// Toasts raised from callbacks, shown on the next frame.
    toast_queue: Rc<RefCell<Vec<toast::Toast>>>,
    last_screenshot: Rc<RefCell<Option<std::path::PathBuf>>>,
    /// Tabs (by key) in reader mode, with the address it was turned on for.
    reader_on: Rc<RefCell<HashMap<u64, String>>>,
    /// Tabs (by key) showing the certificate-error page, with its address.
    cert_errors: RefCell<HashMap<u64, String>>,
    /// Last site and zoom seen per tab, to remember zoom per site.
    zoom_seen: RefCell<HashMap<u64, (String, f32, String)>>,
    /// The screenshot area picker is open (only then may a page say "shot:").
    shot_armed: Cell<bool>,
    /// Just switched to this tab (key, when): keep showing the previous
    /// frame until its first new frame is ready, so there's no white flash.
    /// (A woken frozen tab waits for its page to load, up to 3 s.)
    switch_hold: Cell<Option<(u64, Instant, bool)>>,
    /// A frozen tab loaded early because the pointer rested on it:
    /// (tab key, when, its saved scroll spot). Sleeps again if not opened.
    prewoken: Cell<Option<(u64, Instant, Option<(f64, f64)>)>>,
    /// Page sources fetched for "View page source".
    source_done: Arc<Mutex<Vec<(String, Result<String, String>)>>>,
    /// Real positions for navigator.geolocation (Windows Location).
    geo: Rc<geolocation::LumoxGeolocation>,
    smooth: RefCell<smooth_scroll::SmoothScroll>,
    /// Where the last smoothed wheel turn happened (device px in the page).
    smooth_point: Cell<Point2D<f32, DevicePixel>>,
    /// An optional filter list is still downloading; check again later.
    lists_pending: Cell<bool>,
    /// Last live-metrics sample: when, and Lumox's CPU seconds at that time.
    last_metrics: Cell<Option<(Instant, f64)>>,
    /// When the cookie vault was last saved.
    cookie_saved_at: Cell<Instant>,
    /// The profile is locked (PIN): tabs unloaded, vaults closed.
    locked: Cell<bool>,
    /// The last lock signal from this profile's windows this one has seen.
    lock_seen: Cell<u64>,
    /// Keyboard or mouse input last came (for "Lock after").
    last_input: Cell<Instant>,
    /// Started locked: the start address and whether the last run crashed,
    /// for opening the first tabs once unlocked.
    deferred_start: RefCell<Option<(Url, bool)>>,
    /// Got back in with a recovery password or code: the key, until a new
    /// PIN is chosen.
    recovered_key: Cell<Option<[u8; 32]>>,
    /// Recent memory readings for the memory guard (commit size, bytes).
    mem_samples: RefCell<std::collections::VecDeque<(Instant, u64)>>,
    /// When the memory guard last stopped a page.
    mem_guard_at: Cell<Option<Instant>>,
    /// CPU cap currently applied (None = none), to notice changes.
    applied_cpu_cap: Cell<Option<Option<u32>>>,
    /// The settings as last written to disk, to notice changes.
    saved_settings: RefCell<Settings>,
    /// Handle to ourselves, used when a tab must be (re)created from `&self` code.
    me: RefCell<Weak<Lumox>>,
    /// Last mouse position, relative to the top-left of the web page, in device pixels.
    mouse_in_page: Cell<Point2D<f32, DevicePixel>>,
    /// Mouse buttons pressed on the page and not yet released: while any is
    /// down the page keeps the mouse (drags, sliders, drag-to-fit captchas),
    /// even over the chrome or outside the page.
    page_buttons: Cell<u8>,
    /// A page is fullscreen (Fullscreen API), and whether the window was
    /// already fullscreen (F11) before it, so leaving puts it back as it was.
    page_fullscreen: Cell<Option<bool>>,
    /// The link under the mouse (Servo reports it as status text), for
    /// middle-click and Ctrl+click "open in new tab".
    hovered_link: RefCell<Option<Url>>,
    /// A Ctrl+click opened a link in a tab: its release isn't the page's.
    swallow_left_release: Cell<bool>,
    /// Middle-click autoscroll (like Chrome), while it's on.
    autoscroll: Cell<Option<AutoScroll>>,
    /// Tabs opened in the background from the current tab since it was
    /// activated: the next one goes after them (like Chrome).
    background_opened: Cell<usize>,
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
        self.new_webview_in(url, self.page_context.clone())
    }

    /// A web view that draws into `context` (the main one, or split view's second pane).
    fn new_webview_in(&self, url: Url, context: Rc<OffscreenRenderingContext>) -> WebView {
        let delegate: Rc<dyn WebViewDelegate> = self
            .me
            .borrow()
            .upgrade()
            .expect("Lumox is alive while it creates tabs");
        let webview = WebViewBuilder::new(&self.servo, context)
            .url(url)
            .hidpi_scale_factor(self.scale())
            .delegate(delegate)
            .user_content_manager(self.content.clone())
            .geolocation_delegate(self.geo.clone())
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
        if index != previous {
            self.exit_page_fullscreen();
            self.background_opened.set(0);
            self.stop_autoscroll();
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.devtools.page_changed();
            }
            *self.hovered_link.borrow_mut() = None;
        }
        // Switching to the tab that's in split view's right pane ends split view.
        // The tab in split view's other pane: focus that pane (split stays).
        if self.split_key() == Some(self.tabs.borrow()[index].key) {
            // Only while the left pane's tab still exists; otherwise (it was
            // just closed or moved away) end split view and show this tab.
            if previous < len && previous != index {
                self.run(Command::FocusPane(true));
                return;
            }
            self.close_split();
        }

        // Wake a frozen tab by loading its saved address again.
        let wake_url = {
            let tabs = self.tabs.borrow();
            let tab = &tabs[index];
            tab.is_frozen()
                .then(|| tab.url.clone().unwrap_or_else(newtab::new_tab_url))
        };
        // A tab pre-woken by hovering that hasn't finished loading counts as woken.
        let prewoke = {
            let tabs = self.tabs.borrow();
            let tab = &tabs[index];
            let was = self.prewoken.get().is_some_and(|(k, _, _)| k == tab.key);
            if was {
                self.prewoken.set(None);
            }
            was && tab
                .webview
                .as_ref()
                .is_some_and(|w| !matches!(w.load_status(), LoadStatus::Complete))
        };
        let woke = wake_url.is_some() || prewoke;
        if let Some(url) = wake_url {
            let webview = self.new_webview(url);
            self.tabs.borrow_mut()[index].webview = Some(webview);
            info!("Woke tab {index}");
        }

        let now = Instant::now();
        let split_key = self.split_key();
        let mut tabs = self.tabs.borrow_mut();
        if let Some(tab) = tabs.get_mut(previous) {
            tab.last_active = now;
        }
        tabs[index].last_active = now;
        ACTIVE_SPACE.store(tabs[index].space, std::sync::atomic::Ordering::Relaxed);
        info!(
            "Switch tab {previous} -> {index}: {}",
            tabs[index].url.as_ref().map(|u| u.as_str()).unwrap_or("")
        );
        if index != previous {
            self.switch_hold.set(Some((tabs[index].key, now, woke)));
            // A real switch (not the first tab at startup): the veil.
            if previous < tabs.len() || previous == usize::MAX {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.begin_tab_transition();
                }
            }
        }
        self.active.set(index);
        for (i, tab) in tabs.iter().enumerate() {
            let Some(webview) = &tab.webview else {
                continue;
            };
            if i == index {
                webview.show();
                webview.set_focused(true);
            } else if Some(tab.key) == split_key {
                webview.show(); // split view's right pane stays visible
            } else {
                webview.set_focused(false);
                webview.hide(); // hidden tabs are throttled by Servo
            }
        }
        drop(tabs);
        self.window.request_redraw();
    }

    /// Drop everything kept per tab once it's closed.
    fn forget_tab(&self, key: u64) {
        self.dev_logs.borrow_mut().remove(&key);
        self.zoom_seen.borrow_mut().remove(&key);
        self.tab_usage.borrow_mut().remove(&key);
        self.scroll_memory.borrow_mut().remove(&key);
        self.restore_scroll.borrow_mut().remove(&key);
        self.reader_on.borrow_mut().remove(&key);
        self.cert_errors.borrow_mut().remove(&key);
    }

    fn close_tab(&self, index: usize) {
        let active_key = self.tabs.borrow().get(self.active.get()).map(|t| t.key);
        let closing_active = self.tabs.borrow().get(index).map(|t| t.key) == active_key;
        let now_empty = {
            let mut tabs = self.tabs.borrow_mut();
            if index < tabs.len() {
                let tab = tabs.remove(index); // dropping the last handle closes the WebView
                self.forget_tab(tab.key);
                let url = tab
                    .webview
                    .as_ref()
                    .and_then(|w| w.url())
                    .or_else(|| tab.url.clone())
                    .filter(|u| !newtab::is_new_tab(u));
                if let Some(url) = url {
                    let mut closed = self.closed.borrow_mut();
                    closed.push(url);
                    if closed.len() > 25 {
                        closed.remove(0);
                    }
                }
            }
            tabs.is_empty()
        };
        let space = active_space();
        let space_empty = !self.tabs.borrow().iter().any(|t| t.space == space);
        if now_empty || space_empty {
            self.open_tab(newtab::new_tab_url());
        } else if !closing_active {
            // A background tab closed: the active tab stays as it is (no
            // leaving fullscreen, no DevTools reset); only its index moves.
            let split_gone = self
                .split_key()
                .is_some_and(|k| !self.tabs.borrow().iter().any(|t| t.key == k));
            if split_gone {
                self.split.set(None);
            }
            let still = {
                let tabs = self.tabs.borrow();
                active_key.and_then(|k| tabs.iter().position(|t| t.key == k))
            };
            match still {
                Some(i) => self.active.set(i),
                None => {
                    self.active.set(usize::MAX);
                    self.activate(0);
                }
            }
        } else {
            let active = self.active.get();
            let next = if index < active || active >= self.tabs.borrow().len() {
                active.saturating_sub(1)
            } else {
                active
            };
            // Stay in this space: the nearest tab of it.
            let next = {
                let tabs = self.tabs.borrow();
                (0..tabs.len())
                    .filter(|&i| tabs[i].space == space)
                    .min_by_key(|&i| (i as i64 - next as i64).abs())
                    .unwrap_or(next)
            };
            // The old active index may now point at a different tab: re-activate properly.
            self.active.set(usize::MAX);
            self.activate(next);
        }
    }

    /// Print preview: capture the visible page and show the Print sheet.
    fn open_print(&self) {
        let Some(webview) = self.focused_webview() else {
            return;
        };
        let title = tab_title(&webview);
        let url = webview.url().map(|u| u.to_string()).unwrap_or_default();
        self.chrome.borrow_mut().open_print(title, url);
        let slot = self.print_shot.clone();
        *slot.borrow_mut() = None;
        let waker = self.window_waker();
        webview.take_screenshot(None, move |result| {
            match result {
                Ok(image) => *slot.borrow_mut() = Some(image),
                Err(e) => warn!("Print preview capture failed: {e:?}"),
            }
            waker();
        });
    }

    // ── Split view ───────────────────────────────────────────────────────

    fn split_key(&self) -> Option<u64> {
        self.split.get().map(|s| s.key)
    }

    /// The second rendering surface, made the first time split view is used.
    fn split_context(&self) -> Rc<OffscreenRenderingContext> {
        self.split_ctx
            .borrow_mut()
            .get_or_insert_with(|| {
                Rc::new(self.window_context.offscreen_context(self.inner_size.get()))
            })
            .clone()
    }

    /// Show tab `index` in the right pane beside the active tab.
    /// Element hiding: inject CSS that hides ad slots (so blocked ads don't
    /// leave empty boxes). Site rules go in as soon as the head is parsed; once
    /// the page is complete its classes and ids are matched against the lists.
    fn apply_cosmetic(&self, webview: &WebView, complete: bool) {
        if !self.settings.borrow().block_ads {
            return;
        }
        let Some(url) = webview.url() else { return };
        if !matches!(url.scheme(), "http" | "https") {
            return;
        }
        let (selectors, generic, _) = self.shields.cosmetic_for_url(url.as_str());
        if !complete {
            inject_css(webview, &shields::hide_css(&selectors));
            return;
        }
        if !generic {
            return;
        }
        let queue = self.cosmetic_queue.clone();
        let page = webview.clone();
        let page_url = url.to_string();
        webview.evaluate_javascript(
            COLLECT_CLASSES_JS,
            move |result: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                if let Ok(servo::JSValue::String(json)) = result {
                    queue.borrow_mut().push((page, page_url, json));
                }
            },
        );
    }

    /// Sign-in forms that were sent: offer to save or update the password.
    fn drain_passwords(&self) {
        let items: Vec<_> = self.pw_queue.borrow_mut().drain(..).collect();
        for (_, json) in items {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else {
                continue;
            };
            let get = |k: &str| v.get(k).and_then(|s| s.as_str()).unwrap_or("").to_string();
            let site = get("site").trim_start_matches("www.").to_string();
            let (user, pass) = (get("user"), get("pass"));
            if site.is_empty() || pass.is_empty() {
                continue;
            }
            let (known, update) = {
                let vault = self.vault.borrow();
                let same = vault
                    .logins()
                    .iter()
                    .find(|l| l.site == site && l.username == user);
                (same.is_some_and(|l| l.password == pass), same.is_some())
            };
            if known {
                continue;
            }
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                let time = chrome.time();
                chrome.offer_password(site, user, pass, update, time);
            }
            self.window.request_redraw();
        }
    }

    /// Fill a saved login into the page's sign-in form (https only).
    fn autofill(&self, webview: &WebView) {
        // A new page: fields reported from an old page's frames are gone.
        *self.fill_target.borrow_mut() = None;
        // Saved cards: watch for checkout fields getting focus.
        if self.settings.borrow().autofill
            && storage::mode() != storage::Mode::Guest
            && !self.vault.borrow().cards().is_empty()
            && webview.url().is_some_and(|u| u.scheme() == "https")
        {
            webview.evaluate_javascript(CARD_WATCH_JS, |_| {});
        }
        // Logins exist for this site: watch the page for sign-in fields, now
        // and whenever new ones appear (pop-ups, two-step sign-ins).
        if !self.logins_for(webview).is_empty() {
            webview.evaluate_javascript(AUTOFILL_WATCH_JS, |_| {});
        }
    }

    /// Saved logins for the page's site (https only, Autofill on).
    fn logins_for(&self, webview: &WebView) -> Vec<(String, String)> {
        if !self.settings.borrow().autofill || storage::mode() == storage::Mode::Guest {
            return Vec::new();
        }
        // A sign-in field in a frame: that frame's site's logins.
        let target = self.fill_target.borrow().clone();
        let Some(url) = target
            .as_deref()
            .and_then(|o| Url::parse(o).ok())
            .or_else(|| webview.url())
        else {
            return Vec::new();
        };
        if url.scheme() != "https" {
            return Vec::new();
        }
        let Some(host) = url
            .host_str()
            .map(|h| h.trim_start_matches("www.").to_string())
        else {
            return Vec::new();
        };
        self.vault
            .borrow()
            .logins()
            .iter()
            .filter(|l| host == l.site || host.ends_with(&format!(".{}", l.site)))
            .map(|l| (l.username.clone(), l.password.clone()))
            .collect()
    }

    /// Show a space: its most recently used tab, or a new tab if it has none.
    fn switch_space(&self, space: usize) {
        ACTIVE_SPACE.store(space, std::sync::atomic::Ordering::Relaxed);
        let target = {
            let tabs = self.tabs.borrow();
            (0..tabs.len())
                .filter(|&i| tabs[i].space == space)
                .max_by_key(|&i| tabs[i].last_active)
        };
        match target {
            Some(i) => {
                self.active.set(usize::MAX);
                self.activate(i);
            }
            None => self.open_tab(newtab::new_tab_url()),
        }
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.set_active_space(space);
        }
        self.save_session();
    }

    /// Verified: fill saved card `index` into the page and close the picker.
    fn fill_card(&self, index: usize) {
        let card = self.vault.borrow().cards().get(index).cloned();
        if let (Some(card), Some(webview)) = (card, self.focused_webview()) {
            let args = [
                serde_json::to_string(&card.name).unwrap_or_default(),
                serde_json::to_string(&card.number).unwrap_or_default(),
                serde_json::to_string(&format!("{:02}", card.exp_month)).unwrap_or_default(),
                serde_json::to_string(&card.exp_year.to_string()).unwrap_or_default(),
            ];
            match self.fill_target.borrow().clone() {
                Some(origin) => self.deliver_to_frame(
                    &webview,
                    &origin,
                    serde_json::json!({
                        "__lumoxFill": "card",
                        "n": card.name,
                        "num": card.number,
                        "m": format!("{:02}", card.exp_month),
                        "y": card.exp_year.to_string(),
                    }),
                ),
                None => webview
                    .evaluate_javascript(format!("{CARD_FILL_JS}({})", args.join(",")), |_| {}),
            }
        }
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.close_cards();
        }
        self.window.request_redraw();
    }

    /// Windows Hello answered (see Command::CardHello).
    fn drain_hello(&self) {
        let answer = self.hello_result.lock().ok().and_then(|mut s| s.take());
        let Some((index, answer)) = answer else {
            return;
        };
        match answer {
            system::Hello::Verified => self.fill_card(index),
            system::Hello::Failed => self.chrome.borrow_mut().card_need_pin(Some(
                "Windows Hello didn't confirm. Use your Lumox PIN.".into(),
            )),
            system::Hello::Unavailable => self.chrome.borrow_mut().card_need_pin(None),
        }
    }

    /// Fill one login into the page's sign-in form.
    fn fill_login(&self, webview: &WebView, user: &str, pass: &str) {
        let (u, p) = (
            serde_json::to_string(user).unwrap_or_default(),
            serde_json::to_string(pass).unwrap_or_default(),
        );
        if let Some(origin) = self.fill_target.borrow().clone() {
            self.deliver_to_frame(
                webview,
                &origin,
                serde_json::json!({ "__lumoxFill": "login", "u": user, "p": pass }),
            );
            return;
        }
        webview.evaluate_javascript(format!("{AUTOFILL_JS}({u},{p})"), |_| {});
    }

    /// The page found an empty sign-in field (see AUTOFILL_WATCH_JS): fill the
    /// only login, or offer a picker when there are several.
    /// Is `site` (as a page reported it) the page's own site?
    fn own_site(webview: &WebView, site: &str) -> bool {
        let page = webview
            .url()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .unwrap_or_default();
        let site = site.to_ascii_lowercase();
        !page.is_empty()
            && (page == site
                || page.ends_with(&format!(".{site}"))
                || site.ends_with(&format!(".{page}")))
    }

    /// A sign-in form was sent: offer to save (or update) the login.
    fn captured_login(&self, webview: &WebView, json: &str) {
        if !self.settings.borrow().offer_passwords || storage::mode() != storage::Mode::Normal {
            return;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let (site, pass) = (get("s"), get("p"));
        if pass.is_empty() || !Self::own_site(webview, &site) {
            return;
        }
        let json = serde_json::json!({ "site": site, "user": get("u"), "pass": pass }).to_string();
        self.pw_queue.borrow_mut().push((webview.clone(), json));
        self.window.request_redraw();
    }

    /// A checkout form was sent with a card that isn't saved: offer to save
    /// it (never the security code, which the page never reports).
    fn captured_card(&self, webview: &WebView, json: &str) {
        if !self.settings.borrow().offer_passwords || storage::mode() != storage::Mode::Normal {
            return;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        let get = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        if !Self::own_site(webview, &get("s"))
            || webview.url().is_none_or(|u| u.scheme() != "https")
        {
            return;
        }
        let number: String = get("num").chars().filter(|c| c.is_ascii_digit()).collect();
        if !vault::card_number_ok(&number)
            || self
                .vault
                .borrow()
                .cards()
                .iter()
                .any(|c| c.number == number)
        {
            return;
        }
        let month = get("m").trim_start_matches('0').parse::<u8>().unwrap_or(0);
        let year = match get("y").parse::<u16>().unwrap_or(0) {
            y if y < 100 => 2000 + y,
            y => y,
        };
        if !(1..=12).contains(&month) || !(2000..=2100).contains(&year) {
            return;
        }
        let card = vault::Card {
            name: get("n"),
            number,
            exp_month: month,
            exp_year: year,
            nickname: String::new(),
        };
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            let time = chrome.time();
            chrome.offer_card_save(card, time);
        }
        self.window.request_redraw();
    }

    /// Where a reported card or sign-in field is, and which frame it's in.
    /// A field in a frame (`frame=1`) gives its frame's origin: Lumox will
    /// only send details to that origin, and only when it may have them (a
    /// payment provider or the page's own site for cards; logins are looked
    /// up for that origin). Its position is relative to the frame, so the
    /// picker opens at the pointer instead. None: ignore the report.
    fn reported_field(
        &self,
        webview: &WebView,
        pairs: &HashMap<String, String>,
        card: bool,
    ) -> Option<egui::Rect> {
        let num = |k: &str| {
            pairs
                .get(k)
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        if pairs.get("frame").map(String::as_str) != Some("1") {
            *self.fill_target.borrow_mut() = None;
            return Some(egui::Rect::from_min_size(
                egui::pos2(num("x"), num("y")),
                egui::vec2(num("w"), num("h")),
            ));
        }
        let origin = Url::parse(pairs.get("origin")?).ok()?;
        if origin.scheme() != "https" {
            return None;
        }
        let host = origin.host_str()?.to_ascii_lowercase();
        let page_host = webview.url()?.host_str()?.to_ascii_lowercase();
        if card && !payment_frame_ok(&host, &page_host) {
            info!("Card field in a frame from {host} on {page_host}: not a known payment provider");
            return None;
        }
        let origin = origin.origin().ascii_serialization();
        *self.fill_target.borrow_mut() = Some(origin);
        let (px, py) = self.chrome.try_borrow().ok()?.pointer_in_page()?;
        Some(egui::Rect::from_min_size(
            egui::pos2(px - 40.0, py - 14.0),
            egui::vec2(260.0, 28.0),
        ))
    }

    /// Send fill details to the frame that reported the field, and only to
    /// frames of its origin (the browser enforces postMessage's target).
    fn deliver_to_frame(&self, webview: &WebView, origin: &str, message: serde_json::Value) {
        let origin = serde_json::to_string(origin).unwrap_or_default();
        let message = message.to_string();
        webview.evaluate_javascript(
            format!(
                "(function(o,m){{function walk(w){{for(var i=0;i<w.length;i++){{var f=w[i];\
try{{f.postMessage(m,o);}}catch(e){{}}try{{walk(f);}}catch(e){{}}}}walk(window);}})({origin},{message})"
            ),
            |_| {},
        );
    }

    fn sign_in_field(&self, webview: &WebView, field: egui::Rect) {
        let logins = self.logins_for(webview);
        match logins.len() {
            0 => {}
            1 => self.fill_login(webview, &logins[0].0, &logins[0].1),
            _ => {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    let users = logins.into_iter().map(|(u, _)| u).collect();
                    chrome.offer_logins(users, field);
                }
                self.window.request_redraw();
            }
        }
    }

    /// Hide generic ad elements the pages reported (see `apply_cosmetic`).
    fn drain_cosmetic(&self) {
        let items: Vec<_> = self.cosmetic_queue.borrow_mut().drain(..).collect();
        for (webview, url, json) in items {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
                continue;
            };
            let list = |k: &str| -> Vec<String> {
                value
                    .get(k)
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (_, _, exceptions) = self.shields.cosmetic_for_url(&url);
            let selectors = self
                .shields
                .cosmetic_for_classes(&list("c"), &list("i"), &exceptions);
            if !selectors.is_empty() {
                inject_css(&webview, &shields::hide_css(&selectors));
            }
        }
    }

    /// Note where the visible page(s) are scrolled to (for hibernation).
    /// Hidden tabs can't scroll, so their last reading stays right, and
    /// their pages aren't woken just to ask.
    fn remember_scroll(&self) {
        let active = self.active.get();
        let split_key = self.split.get().map(|s| s.key);
        for (i, tab) in self.tabs.borrow().iter().enumerate() {
            if i != active && Some(tab.key) != split_key {
                continue;
            }
            let Some(webview) = tab.webview.as_ref() else {
                continue;
            };
            // Only ask pages that have finished loading.
            if tab.load_started.is_some() || webview.url().is_none_or(|u| newtab::is_new_tab(&u)) {
                continue;
            }
            let memory = self.scroll_memory.clone();
            let key = tab.key;
            webview.evaluate_javascript(
                "scrollX + ',' + scrollY",
                move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                    if let Ok(servo::JSValue::String(s)) = r {
                        let mut parts = s.split(',').filter_map(|v| v.parse::<f64>().ok());
                        if let (Some(x), Some(y)) = (parts.next(), parts.next()) {
                            if x > 0.0 || y > 0.0 {
                                memory.borrow_mut().insert(key, (x, y));
                            } else {
                                memory.borrow_mut().remove(&key);
                            }
                        }
                    }
                },
            );
        }
    }

    /// A frozen tab's page finished loading again: scroll back to where it was.
    fn restore_scroll_for(&self, webview: &WebView) {
        let key = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.webview.as_ref().is_some_and(|w| w.id() == webview.id()))
            .map(|t| t.key);
        let Some(key) = key else { return };
        let Some((x, y)) = self.restore_scroll.borrow_mut().remove(&key) else {
            return;
        };
        webview.evaluate_javascript(format!("scrollTo({x},{y})"), |_| {});
    }

    /// Reorder: move the tab at `from` so it ends up at index `to`.
    fn move_tab(&self, from: usize, to: usize) {
        let active_key = self.tabs.borrow().get(self.active.get()).map(|t| t.key);
        {
            let mut tabs = self.tabs.borrow_mut();
            if from >= tabs.len() {
                return;
            }
            let tab = tabs.remove(from);
            let to = to.min(tabs.len());
            tabs.insert(to, tab);
        }
        self.restore_active(active_key);
    }

    /// After reordering, keep the same tab active.
    fn restore_active(&self, key: Option<u64>) {
        if let Some(key) = key {
            if let Some(i) = self.tabs.borrow().iter().position(|t| t.key == key) {
                self.active.set(i);
            }
        }
        self.save_session();
        self.window.request_redraw();
    }

    /// Start a download, asking where to save it first when Settings say so.
    fn begin_download(&self, url: &str) {
        let target = if self.settings.borrow().ask_download {
            match rfd::FileDialog::new()
                .set_title("Save as")
                .set_file_name(Downloads::suggested_name(url))
                .set_directory(self.downloads.borrow().folder())
                .save_file()
            {
                Some(path) => Some(path),
                None => return,
            }
        } else {
            None
        };
        self.downloads.borrow_mut().start_to(url, target);
    }

    fn open_split(&self, index: usize) {
        if index == self.active.get() {
            return;
        }
        self.close_split();
        let context = self.split_context();
        let (key, url) = {
            let tabs = self.tabs.borrow();
            let Some(tab) = tabs.get(index) else { return };
            let url = tab
                .webview
                .as_ref()
                .and_then(|w| w.url())
                .or_else(|| tab.url.clone())
                .unwrap_or_else(newtab::new_tab_url);
            (tab.key, url)
        };
        // The pane draws into its own surface, so its page is loaded again there.
        let webview = self.new_webview_in(url, context);
        webview.show();
        self.tabs.borrow_mut()[index].webview = Some(webview);
        self.split.set(Some(SplitState {
            key,
            ratio: 0.5,
            focus_right: true,
        }));
        self.window.request_redraw();
    }

    /// Leave split view; the right tab goes back to being a normal (hidden) tab.
    fn close_split(&self) {
        let Some(state) = self.split.take() else {
            return;
        };
        let url = {
            let tabs = self.tabs.borrow();
            tabs.iter().find(|t| t.key == state.key).and_then(|t| {
                t.webview
                    .as_ref()
                    .and_then(|w| w.url())
                    .or_else(|| t.url.clone())
            })
        };
        if let Some(url) = url {
            let webview = self.new_webview(url);
            webview.hide();
            if let Some(tab) = self
                .tabs
                .borrow_mut()
                .iter_mut()
                .find(|t| t.key == state.key)
            {
                tab.webview = Some(webview);
            }
        }
        if let Some(w) = self.active_webview() {
            w.set_focused(true);
        }
        self.window.request_redraw();
    }

    /// The right pane's web view, while split view is on.
    fn split_webview(&self) -> Option<WebView> {
        let key = self.split_key()?;
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.key == key)
            .and_then(|t| t.webview.clone())
    }

    /// Where keys and toolbar actions go: the focused pane in split view.
    fn focused_webview(&self) -> Option<WebView> {
        match self.split.get() {
            Some(s) if s.focus_right => self.split_webview().or_else(|| self.active_webview()),
            _ => self.active_webview(),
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

    /// The pointer rests on a frozen tab: load it in the background so it's
    /// (partly) ready when clicked. Only one at a time: the previous one, if it
    /// was never opened, goes back to sleep.
    fn prewake(&self, key: u64) {
        let frozen = self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.key == key && t.is_frozen());
        if !frozen || self.prewoken.get().is_some_and(|(k, _, _)| k == key) {
            return;
        }
        self.refreeze_prewoken(Duration::ZERO);
        let index = {
            let tabs = self.tabs.borrow();
            match tabs.iter().position(|t| t.key == key) {
                Some(i) if tabs[i].is_frozen() && i != self.active.get() => i,
                _ => return,
            }
        };
        let scroll = self.restore_scroll.borrow().get(&key).copied();
        self.wake(index);
        self.prewoken.set(Some((key, Instant::now(), scroll)));
    }

    /// Put a tab that was only pre-woken (never opened) back to sleep once
    /// it's been waiting longer than `after`.
    fn refreeze_prewoken(&self, after: Duration) {
        let Some((key, at, scroll)) = self.prewoken.get() else {
            return;
        };
        if at.elapsed() < after {
            return;
        }
        self.prewoken.set(None);
        let split_key = self.split.get().map(|s| s.key);
        let index = self.tabs.borrow().iter().position(|t| t.key == key);
        let Some(i) = index else { return };
        if i == self.active.get() || Some(key) == split_key {
            return;
        }
        // Back exactly as it was frozen: same title, address and scroll spot.
        self.tabs.borrow_mut()[i].webview = None;
        self.scroll_memory.borrow_mut().remove(&key);
        if let Some(pos) = scroll {
            self.restore_scroll.borrow_mut().insert(key, pos);
        }
        info!("Tab {i} back to sleep (pre-woken, not opened)");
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
                // Hibernate: reopen at the same spot later.
                if let Some(pos) = self.scroll_memory.borrow_mut().remove(&tab.key) {
                    self.restore_scroll.borrow_mut().insert(tab.key, pos);
                }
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
        self.memory_guard(now);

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

    /// A page that eats memory without end (GitHub's home page decoding a
    /// dozen 4K videos at once) takes all of Lumox down when an allocation
    /// fails. Over 2.5 GB, and up by 1 GB in the last 30 s: stop the active
    /// tab's page (its memory is freed) and show the crash page instead.
    fn memory_guard(&self, now: Instant) {
        const LIMIT: u64 = 2560 * 1024 * 1024;
        const GROWTH: u64 = 1024 * 1024 * 1024;
        let bytes = system::commit_bytes();
        if bytes == 0 {
            return;
        }
        let low = {
            let mut samples = self.mem_samples.borrow_mut();
            samples.push_back((now, bytes));
            while samples
                .front()
                .is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_secs(30))
            {
                samples.pop_front();
            }
            samples.iter().map(|(_, b)| *b).min().unwrap_or(bytes)
        };
        if bytes < LIMIT || bytes.saturating_sub(low) < GROWTH {
            return;
        }
        if self
            .mem_guard_at
            .get()
            .is_some_and(|at| now.duration_since(at) < Duration::from_secs(20))
        {
            return;
        }
        self.mem_guard_at.set(Some(now));
        self.mem_samples.borrow_mut().clear();
        let index = self.active.get();
        let original = {
            let tabs = self.tabs.borrow();
            let Some(tab) = tabs.get(index) else { return };
            let Some(url) = tab.webview.as_ref().and_then(|w| w.url()) else {
                return;
            };
            if !matches!(url.scheme(), "http" | "https" | "file") {
                return;
            }
            url.to_string()
        };
        let gb = bytes as f64 / 1_073_741_824.0;
        warn!("Memory guard: {gb:.1} GB and climbing fast, stopping {original}");
        let reason = format!(
            "This page used too much memory ({gb:.1} GB and climbing), so Lumox stopped it before it could take the other tabs down with it."
        );
        let page = self.new_webview(extra_pages::crash_page(&original, &reason));
        // Dropping the old page frees what it held.
        self.tabs.borrow_mut()[index].webview = Some(page);
        self.active.set(usize::MAX);
        self.activate(index);
        self.window.request_redraw();
    }

    /// Periodic work: freezer rules, cleaner counters, CPU priority.
    fn housekeeping(&self) {
        self.metrics();
        let now = Instant::now();
        if now.duration_since(self.last_housekeeping.get()) < HOUSEKEEPING_INTERVAL {
            return;
        }
        self.last_housekeeping.set(now);
        self.check_lock();
        // The cookie vault, every 5 minutes (a crash loses at most that).
        if self.cookie_saved_at.get().elapsed() > Duration::from_secs(300) {
            self.save_cookie_vault();
        }
        // A tab pre-woken by hovering but never opened goes back to sleep.
        self.refreeze_prewoken(Duration::from_secs(20));
        system::refresh_power();
        self.remember_scroll();

        let (auto_freeze, idle, limit, low_priority, never) = {
            let s = self.settings.borrow();
            let minutes = if s.efficient() {
                s.freeze_after_minutes.min(5)
            } else {
                s.freeze_after_minutes
            };
            let never: Vec<String> = s
                .never_freeze
                .split([',', ' ', ';'])
                .map(|h| h.trim().trim_start_matches("www.").to_lowercase())
                .filter(|h| !h.is_empty())
                .collect();
            (
                s.auto_freeze || s.efficient(),
                Duration::from_secs(minutes as u64 * 60),
                s.tab_limit_enabled.then_some(s.tab_limit.max(1) as usize),
                s.low_cpu_priority || s.efficient(),
                never,
            )
        };
        // Tabs that stay awake: pinned, the other half of split view, and sites
        // on the "Never freeze" list.
        let split_key = self.split.get().map(|s| s.key);
        let awake = |t: &Tab| {
            t.pinned
                || Some(t.key) == split_key
                || tab_host(t).is_some_and(|h| {
                    let h = h.to_lowercase();
                    never
                        .iter()
                        .any(|n| h == *n || h.ends_with(&format!(".{n}")))
                })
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
                    *i != active
                        && !t.is_frozen()
                        && !awake(t)
                        && now.duration_since(t.last_active) >= idle
                })
                .map(|(i, _)| i)
                .collect();
            for i in idle_tabs {
                self.freeze(i);
            }
        }

        // Windows is low on memory: freeze the least recently used background
        // tab (one per check, so it eases off as soon as there's room).
        if self.settings.borrow().memory_pressure && system::memory_load_percent() >= 85 {
            let candidate = self
                .tabs
                .borrow()
                .iter()
                .enumerate()
                .filter(|(i, t)| {
                    *i != active
                        && !t.is_frozen()
                        && !awake(t)
                        && now.duration_since(t.last_active) >= Duration::from_secs(30)
                })
                .min_by_key(|(_, t)| t.last_active)
                .map(|(i, _)| i);
            if let Some(i) = candidate {
                info!("Windows is low on memory: freezing tab {i}");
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
                            .filter(|(i, t)| *i != active && !t.is_frozen() && !awake(t))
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
            let mut settings = self.settings.borrow_mut();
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
                        .filter(|(i, t)| *i != self.active.get() && !t.is_frozen() && !awake(t))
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
        // Keep the session file fresh, so a crash can restore the tabs.
        self.save_session();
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
    // ── DevTools ─────────────────────────────────────────────────────────

    /// Shields switched off for this page's site (DevTools › Privacy).
    fn shields_off_for(&self, page: &str) -> bool {
        let host = devtools::host_of(page);
        if host.is_empty() {
            return false;
        }
        let bare = host.trim_start_matches("www.");
        self.settings
            .borrow()
            .shields_off_sites
            .iter()
            .any(|s| s == bare || host.ends_with(&format!(".{s}")))
    }

    /// Messages Lumox's page scripts send through the console.
    fn dev_signal(&self, webview: &WebView, signal: &str) {
        // A sign-in or checkout form was sent (see page_scripts' capture).
        if let Some(json) = signal.strip_prefix("pw:") {
            self.captured_login(webview, json);
            return;
        }
        if let Some(json) = signal.strip_prefix("card:") {
            self.captured_card(webview, json);
            return;
        }
        if let Some(json) = signal.strip_prefix("shot:") {
            // Only the area picker Lumox opened may take a screenshot.
            if !self.shot_armed.replace(false) {
                return;
            }
            if let Ok(v) = serde_json::from_str::<Vec<f32>>(json) {
                if v.len() == 5 {
                    let dpr = v[4].max(0.1);
                    let area = [v[0] * dpr, v[1] * dpr, v[2] * dpr, v[3] * dpr];
                    self.capture(webview, Some(area));
                }
            }
            return;
        }
        if signal == "certerror" {
            if let (Some(key), Some(url)) = (self.tab_key(webview), webview.url()) {
                self.cert_errors.borrow_mut().insert(key, url.to_string());
            }
            self.window.request_redraw();
            return;
        }
        if signal == "reader:off" {
            if let Some(key) = self.tab_key(webview) {
                self.reader_on.borrow_mut().remove(&key);
            }
            self.window.request_redraw();
            return;
        }
        if let Some(id) = signal.strip_prefix("pick:") {
            if let Ok(id) = id.trim().parse::<u32>() {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.devtools.on_picked(id);
                }
                self.window.request_redraw();
            }
        } else if let Some(json) = signal.strip_prefix("err:") {
            if let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(json)
            {
                let message = v
                    .first()
                    .and_then(|x| x.as_str())
                    .unwrap_or("Error")
                    .to_string();
                let file = v.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let line = v.get(2).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let source = (!file.is_empty() && line > 0).then_some((file, line));
                // Servo may have logged the same error already (without a link):
                // keep just ours.
                if let Some(key) = self.tab_key(webview) {
                    if let Some(log) = self.dev_logs.borrow_mut().get_mut(&key) {
                        let dup = log.console.iter().rposition(|e| {
                            e.level == devtools::Level::Error
                                && e.source.is_none()
                                && e.message.contains(&message)
                        });
                        if let Some(i) = dup {
                            log.console.remove(i);
                        }
                    }
                }
                self.dev_console(
                    webview,
                    devtools::ConsoleEntry {
                        level: devtools::Level::Error,
                        message,
                        source,
                    },
                );
            }
        } else if let Some(rest) = signal.strip_prefix("perm:") {
            self.media_permission(webview, rest);
        }
    }

    /// A page asked for the camera and/or microphone (getUserMedia, gated by
    /// Lumox's page script): ask once per site, like other permissions.
    fn media_permission(&self, webview: &WebView, request: &str) {
        let mut parts = request.splitn(2, ':');
        let Some(id) = parts.next().and_then(|i| i.parse::<u64>().ok()) else {
            return;
        };
        let features: Vec<String> = parts
            .next()
            .unwrap_or("")
            .split(',')
            .filter(|f| matches!(*f, "camera" | "microphone"))
            .map(str::to_string)
            .collect();
        if features.is_empty() {
            return;
        }
        let site = webview
            .url()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "This page".into());
        let remembered: Vec<Option<bool>> = {
            let s = self.settings.borrow();
            features
                .iter()
                .map(|f| {
                    s.site_permissions
                        .iter()
                        .find(|(st, ft, _)| *st == site && ft == f)
                        .map(|(_, _, a)| *a)
                })
                .collect()
        };
        if remembered.iter().any(|r| *r == Some(false)) {
            page_controls::answer_page_permission(webview, id, false);
        } else if remembered.iter().all(|r| *r == Some(true)) {
            page_controls::answer_page_permission(webview, id, true);
        } else {
            let feature = if features.iter().any(|f| f == "camera") {
                servo::PermissionFeature::Camera
            } else {
                servo::PermissionFeature::Microphone
            };
            self.controls
                .borrow_mut()
                .permissions
                .push(page_controls::PermissionPrompt {
                    answer: page_controls::PermissionAnswer::Page {
                        webview: webview.clone(),
                        id,
                        features,
                    },
                    site,
                    feature,
                });
            self.window.request_redraw();
        }
    }

    /// A tab started loading a new page: a fresh log (unless "Keep on reload").
    fn dev_navigated(&self, webview: &WebView, url: &str) {
        let Some(key) = self.tab_key(webview) else {
            return;
        };
        let keep = self
            .chrome
            .try_borrow()
            .map(|c| c.devtools.preserve_log())
            .unwrap_or(false);
        {
            let mut logs = self.dev_logs.borrow_mut();
            let log = logs.entry(key).or_default();
            if !keep {
                log.console.clear();
                log.network.clear();
            }
            log.started = Some(Instant::now());
            log.timing = None;
            log.network.push(devtools::NetEntry {
                url: url.to_string(),
                kind: "doc",
                start_ms: 0.0,
                blocked: None,
                status: None,
                size: None,
                duration_ms: None,
                initiator: Some("Navigation".into()),
            });
        }
        if self.active_webview().as_ref() == Some(webview) {
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.devtools.page_changed();
            }
        }
    }

    /// A request a page made (blocked or not), for the Network tab.
    fn dev_request(
        &self,
        webview: &WebView,
        url: &str,
        kind: &'static str,
        blocked: Option<&'static str>,
    ) {
        let Some(key) = self.tab_key(webview) else {
            return;
        };
        let mut logs = self.dev_logs.borrow_mut();
        let log = logs.entry(key).or_default();
        let started = *log.started.get_or_insert_with(Instant::now);
        if log.network.len() >= 3000 {
            log.network.remove(0);
        }
        log.network.push(devtools::NetEntry {
            url: url.to_string(),
            kind,
            start_ms: started.elapsed().as_secs_f64() * 1000.0,
            blocked,
            status: None,
            size: None,
            duration_ms: None,
            initiator: None,
        });
    }

    fn dev_console(&self, webview: &WebView, entry: devtools::ConsoleEntry) {
        let Some(key) = self.tab_key(webview) else {
            return;
        };
        let mut logs = self.dev_logs.borrow_mut();
        let log = logs.entry(key).or_default();
        if log.console.len() >= 2000 {
            log.console.remove(0);
        }
        log.console.push(entry);
        drop(logs);
        if self.chrome.try_borrow().is_ok_and(|c| c.devtools.open) {
            self.window.request_redraw();
        }
    }

    /// Evaluate a DevTools script in the active page; its string answer goes
    /// to `make`.
    fn dev_eval(&self, script: String, make: impl FnOnce(String) -> DevResult + 'static) {
        let Some(webview) = self.active_webview() else {
            return;
        };
        let results = self.dev_results.clone();
        let waker = self.window_waker();
        webview.evaluate_javascript(
            script,
            move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                if let Ok(servo::JSValue::String(s)) = r {
                    results.borrow_mut().push(make(s));
                    waker();
                }
            },
        );
    }

    /// Run what the DevTools panel asked for.
    fn dev_action(&self, action: devtools::DevAction) {
        use devtools::DevAction as A;
        match action {
            A::Snapshot => self.dev_eval(devtools::tree_js(), DevResult::Tree),
            A::Highlight(id) => {
                self.dev_eval(
                    devtools::highlight_js(id),
                    |_| DevResult::Run(String::new()),
                )
            }
            A::Inspect(id) => self.dev_eval(devtools::inspect_js(id), DevResult::Details),
            A::Pick(on) => self.dev_eval(devtools::pick_js(on), |_| DevResult::Run(String::new())),
            A::ApplyHtml(id, html) => {
                self.dev_eval(devtools::apply_html_js(id, &html), DevResult::Applied)
            }
            A::Run(code) => {
                if let Some(w) = self.active_webview() {
                    self.dev_console(
                        &w,
                        devtools::ConsoleEntry {
                            level: devtools::Level::Input,
                            message: code.clone(),
                            source: None,
                        },
                    );
                }
                self.dev_eval(devtools::run_js(&code), DevResult::Run);
            }
            A::ClearConsole => {
                if let Some(key) = self.tabs.borrow().get(self.active.get()).map(|t| t.key) {
                    if let Some(log) = self.dev_logs.borrow_mut().get_mut(&key) {
                        log.console.clear();
                    }
                }
            }
            A::ClearNetwork => {
                if let Some(key) = self.tabs.borrow().get(self.active.get()).map(|t| t.key) {
                    if let Some(log) = self.dev_logs.borrow_mut().get_mut(&key) {
                        log.network.clear();
                    }
                }
            }
            A::SetPreserveLog(_) => {}
            A::FetchSource(url) => {
                let out = self.dev_sources.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    let result = (|| -> Result<String, String> {
                        let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
                        if parsed.scheme() == "file" {
                            let path = parsed
                                .to_file_path()
                                .map_err(|_| "Bad file address".to_string())?;
                            return std::fs::read_to_string(path).map_err(|e| e.to_string());
                        }
                        if parsed.scheme() == "data" {
                            return devtools::decode_data_url(&url)
                                .ok_or_else(|| "This inline page couldn't be read".to_string());
                        }
                        if !matches!(parsed.scheme(), "http" | "https") {
                            return Err("Only web and file addresses can be shown".into());
                        }
                        let agent: ureq::Agent = ureq::Agent::config_builder()
                            .timeout_global(Some(Duration::from_secs(20)))
                            .build()
                            .into();
                        let bytes = agent
                            .get(&url)
                            .header(
                                "User-Agent",
                                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Lumox Servo/0.9",
                            )
                            .call()
                            .map_err(|e| e.to_string())?
                            .into_body()
                            .with_config()
                            .limit(8 * 1024 * 1024)
                            .read_to_vec()
                            .map_err(|e| e.to_string())?;
                        Ok(String::from_utf8_lossy(&bytes).into_owned())
                    })();
                    if let Ok(mut q) = out.lock() {
                        q.push((url, result));
                    }
                    waker();
                });
            }
            A::RefreshTiming => {
                if let Some(key) = self.tabs.borrow().get(self.active.get()).map(|t| t.key) {
                    self.dev_eval(devtools::TIMING_JS.to_string(), move |s| {
                        DevResult::Timing(key, s)
                    });
                }
            }
            A::RefreshStorage => {
                self.dev_eval(devtools::STORAGE_JS.to_string(), DevResult::Storage)
            }
            A::ClearSiteData => {
                if let Some(summary) = self.site_summary(false) {
                    if let Some(site) = summary.site.clone() {
                        self.servo
                            .site_data_manager()
                            .clear_site_data(&[site.as_str()], StorageType::all());
                    }
                }
            }
            A::SetShields(on) => {
                if let Some((url, _)) = self.current_page() {
                    let host = devtools::host_of(&url)
                        .trim_start_matches("www.")
                        .to_string();
                    if !host.is_empty() {
                        let mut s = self.settings.borrow_mut();
                        s.shields_off_sites.retain(|h| *h != host);
                        if !on {
                            s.shields_off_sites.push(host);
                        }
                    }
                }
            }
            A::SetPermission(feature, allow) => {
                if let Some(host) = self
                    .active_webview()
                    .and_then(|w| w.url())
                    .and_then(|u| u.host_str().map(str::to_string))
                {
                    let mut s = self.settings.borrow_mut();
                    s.site_permissions
                        .retain(|(site, f, _)| !(*site == host && *f == feature));
                    if let Some(allow) = allow {
                        s.site_permissions.push((host, feature, allow));
                    }
                }
            }
            A::InspectContext => {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    let now = chrome.time();
                    chrome.devtools.open_for_inspect(now);
                }
                self.dev_eval(devtools::inspect_at_js(), DevResult::Picked);
            }
            A::CopyHtml(id) => self.dev_eval(devtools::copy_html_js(id), DevResult::Copy),
            A::CopySelector(id) => self.dev_eval(devtools::selector_js(id), DevResult::Copy),
            A::DeleteNode(id) => {
                self.dev_eval(devtools::delete_js(id), |_| DevResult::Run(String::new()))
            }
            A::OpenUrl(url) => self.run(Command::OpenUrl(url)),
            A::Close => {}
        }
        self.window.request_redraw();
    }

    /// Hand DevTools its data and the page's answers (each frame it's open).
    fn dev_sync(&self) {
        let results: Vec<DevResult> = self.dev_results.borrow_mut().drain(..).collect();
        let sources: Vec<(String, Result<String, String>)> = self
            .dev_sources
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        let Ok(mut chrome) = self.chrome.try_borrow_mut() else {
            return;
        };
        for (url, text) in sources {
            chrome.devtools.on_source(url, text);
        }
        let active = self.active_webview();
        for r in results {
            match r {
                DevResult::Tree(s) => chrome.devtools.on_tree(&s),
                DevResult::Details(s) => chrome.devtools.on_details(&s),
                DevResult::Applied(s) => chrome.devtools.on_applied(&s),
                DevResult::Run(s) if !s.is_empty() => {
                    if let Some(w) = &active {
                        let (level, message) = match s.split_at(1) {
                            ("1", rest) => (devtools::Level::Error, rest.to_string()),
                            (_, rest) => (devtools::Level::Output, rest.to_string()),
                        };
                        drop(chrome);
                        self.dev_console(
                            w,
                            devtools::ConsoleEntry {
                                level,
                                message,
                                source: None,
                            },
                        );
                        chrome = match self.chrome.try_borrow_mut() {
                            Ok(c) => c,
                            Err(_) => return,
                        };
                    }
                }
                DevResult::Run(_) => {}
                DevResult::Timing(key, s) => self.dev_merge_timing(key, &s),
                DevResult::Copy(s) => {
                    if !s.is_empty() {
                        if let Ok(mut clip) = arboard::Clipboard::new() {
                            let _ = clip.set_text(s);
                        }
                    }
                }
                DevResult::Picked(s) => {
                    if let Ok(id) = s.trim().parse::<u32>() {
                        chrome.devtools.on_picked(id);
                    }
                }
                DevResult::Storage(s) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                        let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
                        chrome.devtools.on_storage(devtools::Storage {
                            cookies: n("cookies"),
                            local: n("local"),
                            local_bytes: n("localBytes"),
                            session: n("session"),
                        });
                    }
                }
            }
        }
        if !chrome.devtools.open {
            return;
        }
        let (key, url) = {
            let tabs = self.tabs.borrow();
            let tab = tabs.get(self.active.get());
            (
                tab.map(|t| t.key),
                active
                    .as_ref()
                    .and_then(|w| w.url())
                    .map(|u| u.to_string())
                    .unwrap_or_default(),
            )
        };
        let host = devtools::host_of(&url);
        let logs = self.dev_logs.borrow();
        let log = key.and_then(|k| logs.get(&k));
        let permissions = {
            let s = self.settings.borrow();
            s.site_permissions
                .iter()
                .filter(|(site, _, _)| *site == host)
                .map(|(_, f, a)| (f.clone(), *a))
                .collect()
        };
        let shields_on = self.settings.borrow().block_ads && !self.shields_off_for(&url);
        let cert_error = self
            .active_webview()
            .is_some_and(|w| self.cert_error_for(&w));
        chrome.devtools.set_data(devtools::DevData {
            cert_error,
            page_url: url,
            host: host.trim_start_matches("www.").to_string(),
            console: log.map(|l| l.console.clone()).unwrap_or_default(),
            network: log.map(|l| l.network.clone()).unwrap_or_default(),
            permissions,
            shields_on,
            page_timing: log.and_then(|l| l.timing),
        });
    }

    /// Fold the page's Resource Timing records into the network log.
    fn dev_merge_timing(&self, key: u64, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        let mut logs = self.dev_logs.borrow_mut();
        let Some(log) = logs.get_mut(&key) else {
            return;
        };
        if let Some(rows) = v.get("r").and_then(|r| r.as_array()) {
            for row in rows {
                let Some(row) = row.as_array() else { continue };
                let name = row.first().and_then(|x| x.as_str()).unwrap_or("");
                let initiator = row.get(1).and_then(|x| x.as_str()).unwrap_or("");
                let start = row.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let duration = row.get(3).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let size = row.get(4).and_then(|x| x.as_u64()).unwrap_or(0);
                let status = row.get(5).and_then(|x| x.as_u64()).unwrap_or(0) as u16;
                if let Some(e) = log
                    .network
                    .iter_mut()
                    .rev()
                    .find(|e| e.url == name && e.blocked.is_none())
                {
                    e.start_ms = start;
                    e.duration_ms = Some(duration);
                    if size > 0 {
                        e.size = Some(size);
                    }
                    if status > 0 {
                        e.status = Some(status);
                    }
                    if !initiator.is_empty() {
                        if matches!(initiator, "fetch" | "xmlhttprequest" | "beacon") {
                            e.kind = "fetch";
                        }
                        e.initiator = Some(initiator.to_string());
                    }
                }
            }
        }
        if let Some(n) = v.get("n").and_then(|n| n.as_array()) {
            let f = |i: usize| n.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0);
            log.timing = Some((f(0), f(1)));
            if let Some(doc) = log
                .network
                .iter_mut()
                .find(|e| e.kind == "doc" && e.start_ms == 0.0)
            {
                doc.duration_ms = Some(f(4));
                if f(2) > 0.0 {
                    doc.size = Some(f(2) as u64);
                }
                if f(3) > 0.0 {
                    doc.status = Some(f(3) as u16);
                }
            }
        }
    }

    /// Settings that only take effect at startup: offer a restart (once per
    /// change), and take the offer back if the setting is put back.
    fn check_restart_needed(&self, settings: &Settings) {
        let pending: Vec<&str> = [(
            "Error logging",
            settings.error_log != self.startup_settings.error_log,
        )]
        .into_iter()
        .filter(|(_, changed)| *changed)
        .map(|(name, _)| name)
        .collect();
        let key = pending.join(", ");
        if *self.restart_offered.borrow() == key {
            return;
        }
        *self.restart_offered.borrow_mut() = key.clone();
        let Ok(mut chrome) = self.chrome.try_borrow_mut() else {
            return;
        };
        if pending.is_empty() {
            chrome.dismiss_toast(toast::ToastAction::Restart);
        } else {
            chrome.show_toast(toast::Toast::new(
                "Restart to apply",
                format!(
                    "{key} changes the next time Lumox opens. Your tabs come back after the restart."
                ),
                toast::ToastAction::Restart,
            ));
        }
    }

    /// Restart Lumox in the same mode and profile, bringing the tabs back.
    fn restart(&self) {
        crash_log::note("Restart chosen (settings toast)");
        self.shutdown();
        let mut args: Vec<String> = Vec::new();
        match storage::mode() {
            storage::Mode::Private => args.push("--private".into()),
            storage::Mode::Guest => args.push("--guest".into()),
            storage::Mode::Normal => args.push("--restore".into()),
        }
        if let Some(name) = storage::profile() {
            args.push("--profile".into());
            args.push(name);
        } else {
            args.push("--main".into());
        }
        // An unlocked profile comes back unlocked.
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        storage::launch_keyed(&args, vault::profile_key());
        std::process::exit(0);
    }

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
            let sources = page_scripts::scripts(&settings);
            for source in &sources {
                let script = Rc::new(servo::UserScript::new(source.clone(), None));
                self.content.add_script(script.clone());
                current.push(script);
            }
            drop(current);
            if let Some(prev) = previous.as_ref() {
                // Live: scripts just turned on run in the pages already open
                // (each guards against running twice).
                let before = page_scripts::scripts(prev);
                let added: Vec<&String> = sources.iter().filter(|s| !before.contains(s)).collect();
                if !added.is_empty() {
                    for tab in self.tabs.borrow().iter() {
                        if let Some(webview) = &tab.webview {
                            for source in &added {
                                webview.evaluate_javascript(source.as_str(), |_| {});
                            }
                        }
                    }
                }
                // Turned off: open pages keep the old script until they reload.
                if page_scripts::needs_reload(prev, &settings) {
                    if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                        chrome.show_toast(toast::Toast::new(
                            "Reload pages to finish",
                            "New pages already use the change. Pages that are open keep the old behaviour until they reload.",
                            toast::ToastAction::ReloadTabs,
                        ));
                    }
                }
            }
        }
        // Default zoom applies to open pages too.
        if let Some(prev) = previous.as_ref() {
            if prev.default_zoom != settings.default_zoom {
                let zoom = settings.default_zoom.clamp(25, 500) as f32 / 100.0;
                for tab in self.tabs.borrow().iter() {
                    if let Some(webview) = &tab.webview {
                        webview.set_page_zoom(zoom);
                    }
                }
            }
        }
        self.check_restart_needed(&settings);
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
        if storage::mode() != storage::Mode::Normal {
            return;
        }
        let kept: Vec<(String, usize, bool)> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|t| t.url.as_ref().map(|u| (u, t.space, t.pinned)))
            .filter(|(u, _, _)| !newtab::is_new_tab(u))
            .map(|(u, s, p)| (u.to_string(), s, p))
            .collect();
        let urls: Vec<String> = kept.iter().map(|k| k.0.clone()).collect();
        let meta: Vec<(usize, bool)> = kept.iter().map(|k| (k.1, k.2)).collect();
        let marker = format!("{meta:?}");
        let mut with_meta = urls.clone();
        with_meta.push(marker);
        if *self.saved_session.borrow() == with_meta {
            return;
        }
        storage::save_json("session.json", &urls);
        storage::save_json("session_meta.json", &meta);
        let urls = with_meta;
        *self.saved_session.borrow_mut() = urls;
    }

    /// Save everything before Lumox closes (and clear site data if asked to).
    /// Save the cookie vault now (or delete it if it's turned off).
    fn save_cookie_vault(&self) {
        // Locked: Servo holds no cookies of this profile (and the vault's key
        // is gone); the vault on disk is already up to date.
        if self.locked.get() {
            return;
        }
        let (on, clear) = {
            let s = self.settings.borrow();
            (s.cookie_vault, s.clear_on_exit)
        };
        if !on || clear {
            cookie_vault::delete();
            return;
        }
        // Hosts under the sites with cookies: open tabs and recent history.
        let mut hosts: Vec<String> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|t| {
                t.webview
                    .as_ref()
                    .and_then(|w| w.url())
                    .or_else(|| t.url.clone())
                    .and_then(|u| u.host_str().map(str::to_string))
            })
            .collect();
        hosts.extend(
            self.history
                .borrow()
                .visits()
                .iter()
                .rev()
                .take(3000)
                .filter_map(|v| Url::parse(&v.url).ok()?.host_str().map(str::to_string)),
        );
        hosts.sort();
        hosts.dedup();
        match cookie_vault::save(&self.servo, &hosts) {
            Ok(n) => info!("Cookie vault: saved {n} cookies"),
            Err(e) => warn!("Cookie vault: couldn't save ({e})"),
        }
        self.cookie_saved_at.set(Instant::now());
    }

    /// The first tabs: an address given on the command line, the last
    /// session after a crash, else Settings › On startup.
    fn open_start_tabs(&self, start_url: Url, crashed: bool) {
        let explicit = EXPLICIT_ADDRESS.load(std::sync::atomic::Ordering::Relaxed)
            || storage::mode() != storage::Mode::Normal;
        let (startup, startup_url) = {
            let s = self.settings.borrow();
            (s.startup, s.startup_url.clone())
        };
        let restored: Vec<String> = if explicit {
            Vec::new()
        } else if crashed {
            info!("Lumox didn't close cleanly: restoring the last session");
            storage::load_json::<Vec<String>>("session.json").unwrap_or_default()
        } else {
            match startup {
                1 => storage::load_json::<Vec<String>>("session.json").unwrap_or_default(),
                2 if !startup_url.trim().is_empty() => vec![startup_url],
                _ => Vec::new(),
            }
        };
        if restored.is_empty() {
            self.open_tab(start_url);
            return;
        }
        // Spaces and pins come back with the tabs.
        let meta: Vec<(usize, bool)> = storage::load_json("session_meta.json").unwrap_or_default();
        let spaces = self.settings.borrow().spaces.len().max(1);
        for (k, url) in restored.iter().enumerate() {
            self.open_tab(newtab::resolve_input(url));
            if let Some(&(space, pinned)) = meta.get(k) {
                if let Some(tab) = self.tabs.borrow_mut().last_mut() {
                    tab.space = space.min(spaces - 1);
                    tab.pinned = pinned;
                }
            }
        }
        self.activate(0);
    }

    /// The lock screen for this profile.
    fn lock_screen(&self, lock: &profile_lock::LockFile) -> lock_screen::LockScreen {
        let (name, (r, g, b)) = storage::look();
        let here = storage::profile().unwrap_or_default();
        let others = storage::profile_book()
            .all()
            .into_iter()
            .filter(|p| p.dir != here)
            .map(|p| {
                let locked =
                    storage::profile_folder(&p.dir).is_some_and(|d| profile_lock::has_pin_in(&d));
                let (r, g, b) = p.rgb();
                (
                    p.dir.clone(),
                    p.label(),
                    egui::Color32::from_rgb(r, g, b),
                    locked,
                )
            })
            .collect();
        lock_screen::LockScreen::new(
            name,
            egui::Color32::from_rgb(r, g, b),
            lock.has_recovery(),
            lock.has_totp(),
            others,
        )
    }

    /// Lock the profile: save the cookie vault, unload every tab, forget
    /// cookies and the profile key, and show the lock screen. Without a PIN,
    /// open Settings to set one.
    fn lock_profile(&self) {
        if self.locked.get() || storage::mode() == storage::Mode::Guest {
            return;
        }
        let lock = profile_lock::LockFile::load();
        if !lock.has_pin() {
            self.chrome.borrow_mut().open_pin_setup();
            self.window.request_redraw();
            return;
        }
        info!("Locking the profile");
        self.save_cookie_vault();
        self.exit_page_fullscreen();
        self.stop_autoscroll();
        if self.split.get().is_some() {
            self.close_split();
        }
        self.prewoken.set(None);
        self.switch_hold.set(None);
        for tab in self.tabs.borrow_mut().iter_mut() {
            tab.refresh();
        }
        self.save_session();
        // Everything that says what was done in this profile is written now
        // (encrypted) and forgotten until the PIN is entered.
        self.history.borrow_mut().save_if_dirty();
        self.bookmarks.borrow_mut().save_if_dirty();
        self.downloads.borrow_mut().save_if_dirty();
        self.settings.borrow_mut().save();
        storage::set_locked(true);
        *self.history.borrow_mut() = History::load();
        *self.bookmarks.borrow_mut() = Bookmarks::load();
        {
            let mut settings = self.settings.borrow_mut();
            settings.clear_private();
            newtab::set_shortcuts(&settings.shortcuts);
            *self.saved_settings.borrow_mut() = settings.clone();
        }
        self.closed.borrow_mut().clear();
        {
            let mut tabs = self.tabs.borrow_mut();
            for tab in tabs.iter_mut() {
                if let Some(pos) = self.scroll_memory.borrow_mut().remove(&tab.key) {
                    self.restore_scroll.borrow_mut().insert(tab.key, pos);
                }
                tab.webview = None; // the page and what it held are freed
            }
        }
        // Nothing may keep a page (or what it asked) alive behind the lock.
        *self.auth_pending.borrow_mut() = None;
        *self.hovered_link.borrow_mut() = None;
        *self.controls.borrow_mut() = page_controls::PageControls::default();
        self.pw_queue.borrow_mut().clear();
        self.shortcut_pages.borrow_mut().clear();
        self.cosmetic_queue.borrow_mut().clear();
        let (on, clear) = {
            let s = self.settings.borrow();
            (s.cookie_vault, s.clear_on_exit)
        };
        // The cookies are in the vault: forget them until the PIN is entered.
        // (Without the vault they'd be lost, so they stay in memory.)
        if on && !clear && storage::mode() == storage::Mode::Normal {
            self.servo.site_data_manager().clear_cookies(None);
        }
        vault::set_profile_key(None);
        *self.vault.borrow_mut() = Vault::locked();
        self.recovered_key.set(None);
        self.lock_seen.set(profile_lock::LockFile::signal_lock());
        self.locked.set(true);
        let screen = self.lock_screen(&lock);
        self.chrome.borrow_mut().show_lock(screen);
        self.window.request_redraw();
    }

    /// The PIN (or a way back in) was right: open the vaults and the tabs.
    fn unlock_profile(&self, key: [u8; 32]) {
        info!("Unlocked the profile");
        vault::set_profile_key(Some(key));
        storage::set_locked(false);
        *self.vault.borrow_mut() = Vault::load();
        *self.history.borrow_mut() = History::load();
        *self.bookmarks.borrow_mut() = Bookmarks::load();
        {
            let mut settings = self.settings.borrow_mut();
            settings.load_private();
            newtab::set_shortcuts(&settings.shortcuts);
            *self.saved_settings.borrow_mut() = settings.clone();
        }
        let deferred = self.deferred_start.borrow_mut().take();
        if deferred.is_some() {
            // Started locked: the downloads list couldn't be read until now.
            *self.downloads.borrow_mut() = Downloads::load();
        } else {
            // Anything that finished while locked wasn't saved yet.
            self.downloads.borrow_mut().touch();
        }
        self.sync_extensions(true);
        let (on, clear) = {
            let s = self.settings.borrow();
            (s.cookie_vault, s.clear_on_exit)
        };
        if on && !clear {
            let n = cookie_vault::restore(&self.servo);
            info!("Cookie vault: restored {n} cookies");
        }
        self.cookie_saved_at.set(Instant::now());
        self.last_input.set(Instant::now());
        self.lock_seen.set(profile_lock::LockFile::load().locked_at);
        self.recovered_key.set(None);
        self.locked.set(false);
        self.chrome.borrow_mut().lock = None;
        let len = self.tabs.borrow().len();
        if let Some((start_url, crashed)) = deferred {
            // The placeholder tab makes way for the real first tabs.
            self.tabs.borrow_mut().clear();
            self.active.set(0);
            self.open_start_tabs(start_url, crashed);
        } else if len == 0 {
            self.open_tab(newtab::new_tab_url());
        } else {
            let index = self.active.get().min(len - 1);
            self.active.set(usize::MAX);
            self.activate(index);
        }
        self.window.request_redraw();
    }

    /// What the lock screen asked: check it (slowly: Argon2id) and say how it went.
    fn lock_answer(&self, answer: lock_screen::LockOut) {
        use lock_screen::LockOut;
        let mut lock = profile_lock::LockFile::load();
        let result = match answer {
            LockOut::Pin(pin) => match lock.unlock_pin(&pin) {
                Some(key) => {
                    self.unlock_profile(key);
                    return;
                }
                None => None,
            },
            LockOut::Recovery(password) => lock.unlock_recovery(&password),
            LockOut::Code(code) => lock.unlock_totp(&code),
            LockOut::NewPin(pin) => {
                if let Some(key) = self.recovered_key.get() {
                    if !lock.change_pin(&key, &pin) {
                        warn!("Couldn't save the new PIN");
                    }
                    self.unlock_profile(key);
                }
                return;
            }
            LockOut::OpenProfile(dir) => {
                // Switch: open the other profile, close this locked window
                // (its tabs come back the next time it's opened).
                self.run(Command::OpenProfile(dir));
                self.run(Command::Exit);
                return;
            }
        };
        let mut chrome = self.chrome.borrow_mut();
        let now = chrome.time();
        if let Some(screen) = chrome.lock.as_mut() {
            match result {
                Some(key) => {
                    self.recovered_key.set(Some(key));
                    screen.recovered();
                }
                None => screen.wrong(now, lock.fails(), lock.wait_left()),
            }
        }
        self.window.request_redraw();
    }

    /// Every few seconds: lock when another window of this profile locked,
    /// or after "Lock after" without input.
    fn check_lock(&self) {
        if self.locked.get() || storage::mode() == storage::Mode::Guest {
            return;
        }
        let lock = profile_lock::LockFile::load();
        let key = vault::profile_key();
        if !lock.has_pin() {
            // Another window turned the PIN off: save without the key.
            if key.is_some() {
                vault::set_profile_key(None);
                self.reseal_vaults();
            }
            return;
        }
        // Another window turned the PIN on (or set it up again): this one
        // doesn't have the new key, so it locks and asks for it.
        let current = key.is_some_and(|k| lock.check_key(&k));
        let idle = lock.idle_minutes as u64 * 60;
        if !current
            || lock.locked_at > self.lock_seen.get()
            || (idle > 0 && self.last_input.get().elapsed() >= Duration::from_secs(idle))
        {
            self.lock_profile();
        }
    }

    /// The PIN was turned on or off: write both vaults again, with or
    /// without the profile key.
    fn reseal_vaults(&self) {
        self.vault.borrow_mut().reseal();
        self.save_cookie_vault();
        // History, bookmarks, tabs, downloads and the site lists too.
        self.history.borrow_mut().touch();
        self.history.borrow_mut().save_if_dirty();
        self.bookmarks.borrow_mut().touch();
        self.bookmarks.borrow_mut().save_if_dirty();
        self.downloads.borrow_mut().touch();
        self.downloads.borrow_mut().save_if_dirty();
        self.saved_session.borrow_mut().clear();
        self.save_session();
        self.settings.borrow_mut().save();
        self.lock_seen.set(profile_lock::LockFile::load().locked_at);
        self.last_input.set(Instant::now());
    }

    fn shutdown(&self) {
        for tab in self.tabs.borrow_mut().iter_mut() {
            tab.refresh();
        }
        self.save_session();
        // Closed on the lock screen after a crash: the tabs weren't brought
        // back yet, so the next start still restores them.
        let crash_pending = self
            .deferred_start
            .borrow()
            .as_ref()
            .is_some_and(|(_, crashed)| *crashed);
        if let Some(dir) = storage::data_dir().filter(|_| !crash_pending) {
            let _ = std::fs::remove_file(dir.join("running"));
        }
        self.settings.borrow_mut().save();
        self.history.borrow_mut().save_if_dirty();
        self.bookmarks.borrow_mut().save_if_dirty();
        self.downloads.borrow_mut().save_if_dirty();
        self.save_cookie_vault();
        if self.settings.borrow().clear_on_exit || storage::mode() != storage::Mode::Normal {
            self.clean(false, true, true, false);
        }
        if storage::mode() == storage::Mode::Guest {
            if let Some(dir) = storage::data_dir() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    /// A callback other threads can use to wake the event loop.
    fn window_waker(&self) -> impl Fn() + Send + 'static {
        let waker = self.waker.clone();
        move || {
            UI_WAKE.store(true, std::sync::atomic::Ordering::Relaxed);
            waker.wake()
        }
    }

    /// The active tab's load status for the spinner. Some pages never fire
    /// their load event (a request that never ends); after 12 s the spinner stops.
    fn effective_status(&self) -> LoadStatus {
        let tabs = self.tabs.borrow();
        let Some(tab) = tabs.get(self.active.get()) else {
            return LoadStatus::Complete;
        };
        let Some(webview) = &tab.webview else {
            return LoadStatus::Complete;
        };
        let status = webview.load_status();
        let stale = tab
            .load_started
            .is_none_or(|t| t.elapsed() > Duration::from_secs(12));
        if status != LoadStatus::Complete && stale {
            LoadStatus::Complete
        } else {
            status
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

    /// A message from the new-tab page's shortcut tiles.
    fn shortcut_request(&self, webview: &WebView, path: &str, pairs: &HashMap<String, String>) {
        let get = |k: &str| pairs.get(k).map(String::as_str).unwrap_or("");
        let web_url = |s: &str| {
            Url::parse(s)
                .ok()
                .filter(|u| matches!(u.scheme(), "http" | "https"))
        };
        match path {
            "/sc-save" => {
                #[derive(serde::Deserialize)]
                struct Incoming {
                    name: String,
                    url: String,
                    color: String,
                }
                let Ok(items) = serde_json::from_str::<Vec<Incoming>>(get("data")) else {
                    return;
                };
                let cache = self.shortcut_icon_cache.borrow();
                let mut s = self.settings.borrow_mut();
                let old = std::mem::take(&mut s.shortcuts);
                s.shortcuts = items
                    .into_iter()
                    .filter_map(|i| {
                        let url = web_url(&i.url)?.to_string();
                        let host = shortcut_host(&url);
                        let icon = cache
                            .get(&host)
                            .cloned()
                            .or_else(|| {
                                old.iter()
                                    .find(|o| shortcut_host(&o.url) == host)
                                    .map(|o| o.icon.clone())
                            })
                            .unwrap_or_default();
                        let color = if i.color.len() == 7
                            && i.color.starts_with('#')
                            && i.color[1..].chars().all(|c| c.is_ascii_hexdigit())
                        {
                            i.color
                        } else {
                            "#a78bfa".into()
                        };
                        Some(settings::Shortcut {
                            name: i.name.chars().take(60).collect(),
                            url,
                            color,
                            icon,
                        })
                    })
                    .take(settings::Shortcut::MAX)
                    .collect();
                newtab::set_shortcuts(&s.shortcuts);
            }
            "/sc-open" => {
                let Some(url) = web_url(get("url")) else {
                    return;
                };
                let command = match get("how") {
                    "split" => Command::SplitWithUrl(url.to_string()),
                    "private" => {
                        match storage::profile() {
                            Some(p) => {
                                launch_profile(&["--private", "--profile", &p, url.as_str()], &p)
                            }
                            None => launch_profile(&["--private", "--main", url.as_str()], ""),
                        }
                        return;
                    }
                    _ => Command::OpenUrl(url.to_string()),
                };
                self.shortcut_cmds.borrow_mut().push(command);
                self.window.request_redraw();
            }
            "/sc-copy" => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(get("text").to_string());
                }
            }
            "/sc-icon" => {
                let Some(url) = web_url(get("url")) else {
                    return;
                };
                let host = shortcut_host(url.as_str());
                self.shortcut_pages
                    .borrow_mut()
                    .push((webview.clone(), host.clone()));
                if let Some(icon) = self.shortcut_icon_cache.borrow().get(&host).cloned() {
                    if let Ok(mut q) = self.shortcut_icons.lock() {
                        let found = (icon != "none").then_some(icon);
                        q.push((url.to_string(), Ok(found)));
                    }
                    self.window.request_redraw();
                    return;
                }
                let out = self.shortcut_icons.clone();
                let waker = self.window_waker();
                let page = url.to_string();
                std::thread::spawn(move || {
                    let result = newtab::fetch_icon(&page);
                    if let Ok(mut q) = out.lock() {
                        q.push((page, result));
                    }
                    waker();
                });
            }
            _ => {}
        }
    }

    /// Complete HLS playlist loads whose fetch has finished.
    fn hls_sync(&self) {
        let done: Vec<(u64, Result<Vec<u8>, String>)> = self
            .hls_done
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        for (id, result) in done {
            let complete = self.hls_loads.borrow_mut().remove(&id);
            if let Some(complete) = complete {
                complete(result);
            }
        }
    }

    /// Run shortcut actions and hand finished icon lookups to the pages.
    fn shortcut_sync(&self) {
        let commands: Vec<Command> = self.shortcut_cmds.borrow_mut().drain(..).collect();
        for command in commands {
            self.run(command);
        }
        let found: Vec<(String, Result<Option<String>, String>)> = self
            .shortcut_icons
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        if found.is_empty() {
            return;
        }
        let mut changed = false;
        for (url, result) in found {
            let host = shortcut_host(&url);
            // "" = couldn't reach the site (try again later), "none" = no icon.
            let icon = match result {
                Ok(Some(data)) => data,
                Ok(None) => "none".to_string(),
                Err(e) => {
                    info!("Shortcut icon for {host}: {e}");
                    String::new()
                }
            };
            if !icon.is_empty() {
                self.shortcut_icon_cache
                    .borrow_mut()
                    .insert(host.clone(), icon.clone());
                let mut s = self.settings.borrow_mut();
                for sc in s
                    .shortcuts
                    .iter_mut()
                    .filter(|sc| shortcut_host(&sc.url) == host)
                {
                    if sc.icon != icon {
                        sc.icon = icon.clone();
                        changed = true;
                    }
                }
            }
            let pages: Vec<WebView> = {
                let mut waiting = self.shortcut_pages.borrow_mut();
                let (hit, keep): (Vec<_>, Vec<_>) =
                    waiting.drain(..).partition(|(_, h)| *h == host);
                *waiting = keep;
                hit.into_iter().map(|(w, _)| w).collect()
            };
            let js = format!(
                "window.__lumoxShortcutIcon&&window.__lumoxShortcutIcon({},{})",
                serde_json::to_string(&url).unwrap_or_default(),
                serde_json::to_string(&icon).unwrap_or_default()
            );
            for page in pages {
                page.evaluate_javascript(
                    js.clone(),
                    |_: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {},
                );
            }
        }
        if changed {
            newtab::set_shortcuts(&self.settings.borrow().shortcuts);
        }
    }

    /// Capture the page (or an area of it, in device pixels): save a PNG in
    /// Pictures\Lumox Screenshots and copy it to the clipboard.
    fn capture(&self, webview: &WebView, area: Option<[f32; 4]>) {
        let toasts = self.toast_queue.clone();
        let last = self.last_screenshot.clone();
        let waker = self.window_waker();
        webview.take_screenshot(None, move |result| {
            let image = match result {
                Ok(image) => image,
                Err(e) => {
                    warn!("Screenshot failed: {e:?}");
                    return;
                }
            };
            let (w, h) = (image.width(), image.height());
            if w == 0 || h == 0 {
                return;
            }
            let raw = image.into_raw();
            let (x0, y0, cw, ch) = match area {
                Some([x, y, aw, ah]) => {
                    let x0 = (x.max(0.0) as u32).min(w.saturating_sub(1));
                    let y0 = (y.max(0.0) as u32).min(h.saturating_sub(1));
                    let cw = (aw.round() as u32).clamp(1, w - x0);
                    let ch = (ah.round() as u32).clamp(1, h - y0);
                    (x0, y0, cw, ch)
                }
                None => (0, 0, w, h),
            };
            let mut pixels = Vec::with_capacity((cw * ch * 4) as usize);
            for row in y0..y0 + ch {
                let start = ((row * w + x0) * 4) as usize;
                pixels.extend_from_slice(&raw[start..start + (cw * 4) as usize]);
            }
            let saved = save_screenshot(&pixels, cw, ch);
            let copied = arboard::Clipboard::new()
                .and_then(|mut c| {
                    c.set_image(arboard::ImageData {
                        width: cw as usize,
                        height: ch as usize,
                        bytes: std::borrow::Cow::Borrowed(&pixels),
                    })
                })
                .is_ok();
            let (title, body, action) = match &saved {
                Ok(path) => (
                    "Screenshot saved",
                    format!(
                        "{}{} · {cw} × {ch}",
                        path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                        if copied {
                            " · copied to the clipboard"
                        } else {
                            ""
                        }
                    ),
                    toast::ToastAction::ShowScreenshot,
                ),
                Err(e) => (
                    "Screenshot couldn't be saved",
                    if copied {
                        format!("It's on the clipboard. ({e})")
                    } else {
                        e.clone()
                    },
                    toast::ToastAction::Info,
                ),
            };
            if let Ok(path) = saved {
                *last.borrow_mut() = Some(path);
            }
            toasts
                .borrow_mut()
                .push(toast::Toast::new(title, body, action));
            waker();
        });
    }

    /// Is this tab showing Servo's certificate-error page for its address?
    fn cert_error_for(&self, webview: &WebView) -> bool {
        let Some(key) = self.tab_key(webview) else {
            return false;
        };
        let now = webview.url().map(|u| u.to_string());
        let mut errors = self.cert_errors.borrow_mut();
        let on = errors
            .get(&key)
            .is_some_and(|u| now.as_deref() == Some(u.as_str()));
        if !on {
            errors.remove(&key);
        }
        on || webview.url().is_some_and(|u| self.cert_known_bad(&u))
    }

    /// Lumox's own read of the site's certificate (see `certview`) found it
    /// expired, not yet valid or for another name, even if Servo didn't say
    /// so (it sometimes shows only a plain connection error).
    fn cert_known_bad(&self, url: &Url) -> bool {
        if url.scheme() != "https" {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        let key = (host.to_string(), url.port().unwrap_or(443));
        match self.cert_cache.borrow().get(&key) {
            Some((_, certview::CertState::Ready(rep))) => {
                certview::verdict(rep, false).0 != "Valid"
            }
            _ => false,
        }
    }

    /// Updates, page sources, queued toasts, reader mode and per-site zoom (each frame).
    fn extras_sync(&self) {
        // Certificates read for the viewer.
        let certs: Vec<_> = self
            .cert_done
            .lock()
            .map(|mut v| v.drain(..).collect())
            .unwrap_or_default();
        if !certs.is_empty() {
            {
                let mut cache = self.cert_cache.borrow_mut();
                for (host, port, result) in certs {
                    let state = match result {
                        Ok(r) => certview::CertState::Ready(Arc::new(r)),
                        Err(e) => certview::CertState::Failed(e),
                    };
                    cache.insert((host, port), (Instant::now(), state));
                }
            }
            self.refresh_site_popover();
        }

        // User scripts fetched after a click on a .user.js link.
        let fetched: Vec<_> = self
            .script_fetch
            .lock()
            .map(|mut v| v.drain(..).collect())
            .unwrap_or_default();
        for result in fetched {
            match result {
                Ok(entry) => {
                    let host = url::Url::parse(&entry.source)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_string))
                        .unwrap_or_default();
                    let runs = if entry.matches.trim().is_empty() {
                        "every site".to_string()
                    } else {
                        let mut list: Vec<&str> = entry.matches.split(", ").take(3).collect();
                        if entry.matches.split(", ").count() > 3 {
                            list.push("…");
                        }
                        list.join(", ")
                    };
                    let update = self.settings.borrow().user_scripts.iter().any(|s| {
                        (!entry.source.is_empty() && s.source == entry.source)
                            || s.name == entry.name
                    });
                    self.toast_queue.borrow_mut().push(toast::Toast::new(
                        format!(
                            "{} user script “{}”?",
                            if update { "Update" } else { "Install" },
                            entry.name
                        ),
                        format!(
                            "From {host}. Runs on: {runs}. It can read and change everything on those sites, so only install scripts you trust."
                        ),
                        toast::ToastAction::InstallScript,
                    ));
                    *self.pending_script.borrow_mut() = Some(entry);
                }
                Err(e) => self.toast_queue.borrow_mut().push(toast::Toast::new(
                    "Couldn't get that user script",
                    e,
                    toast::ToastAction::Info,
                )),
            }
        }

        // Update check.
        let update = self.update_result.lock().ok().and_then(|mut s| s.take());
        if let Some((manual, result)) = update {
            let skipped = self.settings.borrow().skipped_version.clone();
            match result {
                Ok(Some((version, url))) if manual || version != skipped => {
                    self.toast_queue.borrow_mut().push(toast::Toast::new(
                        format!("Lumox {version} is available"),
                        format!(
                            "You have {}. Lumox closes while the installer runs.",
                            env!("CARGO_PKG_VERSION")
                        ),
                        toast::ToastAction::InstallUpdate,
                    ));
                    *self.update_offer.borrow_mut() = Some((version, url));
                }
                Ok(_) if manual => self.toast_queue.borrow_mut().push(toast::Toast::new(
                    "Lumox is up to date",
                    format!(
                        "You have the newest version, {}.",
                        env!("CARGO_PKG_VERSION")
                    ),
                    toast::ToastAction::Info,
                )),
                Err(e) if manual => self.toast_queue.borrow_mut().push(toast::Toast::new(
                    "Couldn't check for updates",
                    e,
                    toast::ToastAction::Info,
                )),
                Err(e) => info!("Update check failed: {e}"),
                Ok(_) => {}
            }
        }
        if UPDATE_EXIT.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.shortcut_cmds.borrow_mut().push(Command::Exit);
        }
        // Page sources.
        let sources: Vec<(String, Result<String, String>)> = self
            .source_done
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        for (url, result) in sources {
            match result {
                Ok(text) => self.open_tab(extra_pages::source_page(&url, &text)),
                Err(e) => self.toast_queue.borrow_mut().push(toast::Toast::new(
                    "Couldn't load the page source",
                    e,
                    toast::ToastAction::Info,
                )),
            }
        }
        // Toasts raised elsewhere.
        let queued: Vec<toast::Toast> = self.toast_queue.borrow_mut().drain(..).collect();
        if let Some(t) = queued.into_iter().last() {
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.show_toast(t);
            }
        }
        // Reader badge and per-site zoom for the active page.
        let Some(webview) = self.focused_webview() else {
            return;
        };
        let Some(key) = self.tab_key(&webview) else {
            return;
        };
        let url = webview.url();
        let reader = {
            let mut readers = self.reader_on.borrow_mut();
            let on = readers
                .get(&key)
                .is_some_and(|u| url.as_ref().is_some_and(|now| now.as_str() == u));
            if !on {
                readers.remove(&key);
            }
            on
        };
        let host = url
            .as_ref()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_string())
            });
        let default = self.settings.borrow().default_zoom;
        let mut badge = None;
        if let Some(host) = host {
            let zoom = webview.page_zoom();
            // A woken or re-split tab gets a new WebView at the default zoom:
            // treat that like a new site, not as the user zooming.
            let view = format!("{:?}", webview.id());
            let seen = self.zoom_seen.borrow().get(&key).cloned();
            match seen {
                Some((h, z, v)) if h == host && v == view => {
                    if (z - zoom).abs() > 0.005 {
                        // The user zoomed: remember it for the site.
                        let pct = (zoom * 100.0).round() as u32;
                        let mut s = self.settings.borrow_mut();
                        s.site_zoom.retain(|(x, _)| *x != host);
                        if pct != default {
                            s.site_zoom.push((host.clone(), pct));
                        }
                        self.zoom_seen
                            .borrow_mut()
                            .insert(key, (host.clone(), zoom, view.clone()));
                    }
                }
                _ => {
                    // A new site in this tab: its remembered zoom (or the default).
                    let pct = self
                        .settings
                        .borrow()
                        .site_zoom
                        .iter()
                        .find(|(x, _)| *x == host)
                        .map(|(_, p)| *p)
                        .unwrap_or(default);
                    let z = pct as f32 / 100.0;
                    if (zoom - z).abs() > 0.005 {
                        webview.set_page_zoom(z);
                    }
                    self.zoom_seen
                        .borrow_mut()
                        .insert(key, (host.clone(), z, view.clone()));
                }
            }
            let now = (webview.page_zoom() * 100.0).round() as u32;
            if now != default {
                badge = Some(now);
            }
        }
        let cert_error = self.cert_error_for(&webview);
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.reader_active = reader;
            chrome.zoom_badge = badge;
            chrome.cert_error = cert_error;
        }
    }

    /// Redraw the open site-info popover with fresh permissions.
    fn refresh_site_popover(&self) {
        if let Some(summary) = self.site_summary(false) {
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.update_site_info(summary);
            }
        }
    }

    /// The site's certificate for the viewer: from the cache, or start reading
    /// it (on a worker thread) and say it's loading.
    fn certificate_for(&self, host: &str, port: u16) -> certview::CertState {
        let key = (host.to_string(), port);
        if let Some((at, state)) = self.cert_cache.borrow().get(&key) {
            let fresh = match state {
                certview::CertState::Loading => at.elapsed() < Duration::from_secs(30),
                certview::CertState::Failed(_) => at.elapsed() < Duration::from_secs(20),
                certview::CertState::Ready(_) => at.elapsed() < Duration::from_secs(600),
            };
            if fresh {
                return state.clone();
            }
        }
        self.cert_cache
            .borrow_mut()
            .insert(key, (Instant::now(), certview::CertState::Loading));
        let out = self.cert_done.clone();
        let waker = self.window_waker();
        let host = host.to_string();
        std::thread::spawn(move || {
            let result = certview::fetch(&host, port);
            if let Ok(mut v) = out.lock() {
                v.push((host, port, result));
            }
            waker();
        });
        certview::CertState::Loading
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
        let cert_error = self
            .active_webview()
            .is_some_and(|w| self.cert_error_for(&w));
        let https = url.scheme() == "https";
        let cert = https.then(|| self.certificate_for(&host, url.port().unwrap_or(443)));
        Some(SiteSummary {
            https,
            cert,
            secure: url.scheme() == "https" && !cert_error,
            cert_error,
            site: site.map(|s| s.name()).or_else(|| Some(bare.clone())),
            cookies: types.contains(StorageType::Cookies),
            local_storage: types.contains(StorageType::Local),
            session_storage: types.contains(StorageType::Session),
            cleared,
            permissions: self
                .settings
                .borrow()
                .site_permissions
                .iter()
                .filter(|(s, _, _)| *s == host)
                .map(|(_, f, a)| (f.clone(), *a))
                .collect(),
            host,
        })
    }

    /// Lay out the chrome, paint everything, then act on what the user clicked.
    fn redraw(&self) {
        self.housekeeping();
        self.drain_cosmetic();
        self.drain_passwords();
        self.drain_hello();
        self.sync_extensions(false);
        // Smooth scrolling: send this frame's share of the wheel animation.
        let step = self.smooth.borrow_mut().tick();
        if let Some((x, y)) = step {
            let target = if self.smooth_right.get() && self.split.get().is_some() {
                self.split_webview()
            } else {
                self.active_webview()
            };
            if let Some(webview) = target {
                webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x,
                        y,
                        z: 0.0,
                        mode: WheelMode::DeltaPixel,
                    },
                    self.smooth_point.get().into(),
                    crate::keyutils::keyboard_modifiers_from_winit_modifiers(self.modifiers.get()),
                )));
            }
        }
        if self.smooth.borrow().is_active() {
            self.window.request_redraw();
        }
        self.tick_autoscroll();
        self.dev_sync();
        self.shortcut_sync();
        self.hls_sync();
        self.extras_sync();
        self.geo.poll();

        let split_key_now = self.split_key();
        let active_key_now = self.tabs.borrow().get(self.active.get()).map(|t| t.key);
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
                        pinned: tab.pinned,
                        space: tab.space,
                        visible: tab.space == active_space(),
                        usage: self.tab_usage.borrow().get(&tab.key).copied(),
                        split: Some(tab.key) == split_key_now,
                        url: tab
                            .webview
                            .as_ref()
                            .and_then(|w| w.url())
                            .or_else(|| tab.url.clone())
                            .filter(|u| !newtab::is_new_tab(u))
                            .map(|u| u.to_string())
                            .unwrap_or_default(),
                        idle_secs: if Some(tab.key) == active_key_now {
                            0
                        } else {
                            tab.last_active.elapsed().as_secs()
                        },
                    }
                })
                .collect()
        };
        let active = self.active_webview();
        // Keep split view consistent (its tab may have been closed or frozen).
        if self.split.get().is_some() && self.split_webview().is_none() {
            self.split.set(None);
        }
        let focused = self.focused_webview();
        if let Some(image) = self.print_shot.borrow_mut().take() {
            self.chrome.borrow_mut().set_print_image(image);
        }
        let split_view = match (self.split.get(), self.split_webview()) {
            (Some(st), Some(webview)) => Some(ui::SplitView {
                webview,
                context: self.split_context(),
                ratio: st.ratio,
                focus_right: st.focus_right,
            }),
            _ => None,
        };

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
            ui::apply_theme(settings.palette, settings.glow, settings.effective_motion());
            newtab::set_motion(settings.effective_motion());
            newtab::set_engine(settings.search_engine);
            newtab::set_custom_engines(&settings.custom_engines);
            chrome.tab_search.closed = self
                .closed
                .borrow()
                .iter()
                .rev()
                .take(5)
                .map(|u| u.to_string())
                .collect();
            ui::set_glass(settings.glass_blur);
            ui::set_glass_on(!settings.efficient());
            ui::set_theme(settings.theme);
            let page_url = self.current_page();
            if let Some(webview) = &focused {
                let location = match webview.url() {
                    Some(url) if newtab::is_new_tab(&url) => String::new(),
                    Some(url) => extra_pages::display_url(&url).unwrap_or_else(|| url.to_string()),
                    None => String::new(),
                };
                chrome.set_location(&location);
            }
            if let Some(result) = self.find_result.borrow_mut().take() {
                chrome.set_find_result(result);
            }
            if let Some((w, h, rgba)) = self.color_shot.borrow_mut().take() {
                chrome.open_eyedropper(w, h, rgba);
            }
            chrome.set_active_space(active_space());
            // Hold the old frame briefly after a tab switch (no white flash);
            // never longer than 350 ms, in case no new frame comes.
            let loaded = active
                .as_ref()
                .is_some_and(|w| matches!(w.load_status(), LoadStatus::Complete));
            if let Some((_, _, true)) = self.switch_hold.get() {
                if loaded {
                    self.switch_hold.set(None);
                }
            }
            chrome.hold_page_frame = match self.switch_hold.get() {
                Some((_, at, woke))
                    if at.elapsed()
                        < Duration::from_millis(if woke { WAKE_HOLD_MS } else { 350 }) =>
                {
                    self.window.request_redraw();
                    true
                }
                Some(_) => {
                    self.switch_hold.set(None);
                    false
                }
                None => false,
            };
            let commands = chrome.update(
                &self.window,
                &tab_infos,
                self.active.get(),
                active.as_ref(),
                focused.as_ref().is_some_and(|w| w.can_go_back()),
                focused.as_ref().is_some_and(|w| w.can_go_forward()),
                self.effective_status(),
                &mut settings,
                &stats,
                &mut vault,
                &mut history,
                &mut bookmarks,
                &mut downloads,
                &mut self.controls.borrow_mut(),
                page_url.as_ref().map(|(u, _)| u.as_str()),
                active
                    .as_ref()
                    .map(|w| ui::page_cursor(w.cursor()))
                    .unwrap_or(egui::CursorIcon::Default),
                split_view,
            );
            chrome.paint(&self.window);
            if chrome.wants_repaint() {
                self.window.request_redraw();
                self.next_ambient.set(None);
            } else if !self.window.is_minimized().unwrap_or(false) {
                // Nothing urgent: keep the beams turning at a gentle frame rate
                // (30 fps while focused, 8 fps in the background).
                // Animations off: nothing moves, so no frames until something changes.
                // (`settings` is still borrowed here: read it, don't borrow again.)
                let motion = settings.effective_motion();
                let fps = match (motion, self.window_focused.get()) {
                    (2, _) => 0.0,
                    (1, true) => 15.0,
                    (1, false) => 4.0,
                    (_, true) => 30.0,
                    (_, false) => 8.0,
                };
                self.next_ambient.set((fps > 0.0).then(|| {
                    std::time::Instant::now() + std::time::Duration::from_secs_f64(1.0 / fps)
                }));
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
                if let Some(w) = self.focused_webview() {
                    w.go_back(1);
                }
            }
            Command::Forward => {
                if let Some(w) = self.focused_webview() {
                    w.go_forward(1);
                }
            }
            Command::Reload => {
                if let Some(w) = self.focused_webview() {
                    w.reload();
                }
                if let Ok(chrome) = self.chrome.try_borrow() {
                    chrome.kick_reload();
                }
                self.window.request_redraw();
            }
            Command::Go(text) => {
                if let Some(w) = self.focused_webview() {
                    w.load(newtab::resolve_input(&text));
                    w.set_focused(true);
                }
                self.chrome.borrow().surrender_focus();
            }
            Command::FreezeTab(index) => self.freeze(index),
            Command::OpenPasswords => self.chrome.borrow_mut().open_passwords(),
            Command::OpenHistory => self.chrome.borrow_mut().open_history(),
            Command::Restart => self.restart(),
            Command::Dev(action) => self.dev_action(action),
            Command::ReloadAllTabs => {
                for tab in self.tabs.borrow().iter() {
                    if let Some(webview) = &tab.webview {
                        webview.reload();
                    }
                }
            }
            Command::Exit => {
                crash_log::note("Exit chosen (close button or menu)");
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
            Command::SplitTab(index) => self.open_split(index),
            Command::MoveTab(from, to) => self.move_tab(from, to),
            Command::LockProfile => self.lock_profile(),
            Command::LockAnswer(answer) => self.lock_answer(answer),
            Command::ResealVaults => self.reseal_vaults(),
            Command::SignOutEverywhere => {
                self.clean(false, true, false, false);
                cookie_vault::delete();
                self.toast_queue.borrow_mut().push(toast::Toast::new(
                    "Signed out everywhere",
                    "This profile's cookies were cleared and the saved ones deleted.",
                    toast::ToastAction::Info,
                ));
            }
            Command::SaveCard(card) => {
                let mut vault = self.vault.borrow_mut();
                if !vault.cards().iter().any(|c| c.number == card.number) {
                    vault.add_card(card);
                }
            }
            Command::SavePassword(site, username, password) => {
                let mut vault = self.vault.borrow_mut();
                let existing = vault
                    .logins()
                    .iter()
                    .position(|l| l.site == site && l.username == username);
                let login = vault::Login {
                    site,
                    username,
                    password,
                };
                match existing {
                    Some(i) => vault.update(i, login),
                    None => vault.add(login),
                }
            }
            Command::OpenPalette => self.chrome.borrow_mut().open_palette(),
            Command::FreezeAll => {
                let count = self.tabs.borrow().len();
                for i in 0..count {
                    let keep = {
                        let tabs = self.tabs.borrow();
                        tabs[i].pinned || Some(tabs[i].key) == self.split.get().map(|s| s.key)
                    };
                    if !keep {
                        self.freeze(i);
                    }
                }
            }
            Command::ToggleDark => {
                let mut s = self.settings.borrow_mut();
                s.dark_mode = !s.dark_mode;
                drop(s);
                self.sync_extensions(false);
                if let Some(w) = self.focused_webview() {
                    w.reload();
                }
            }
            Command::Zap => {
                if let Some(w) = self.focused_webview() {
                    w.evaluate_javascript(ZAPPER_JS, |_| {});
                }
            }
            Command::PickColor => {
                if let Some(webview) = self.focused_webview() {
                    let slot = self.color_shot.clone();
                    let waker = self.window_waker();
                    webview.take_screenshot(None, move |result| {
                        if let Ok(image) = result {
                            let (w, h) = (image.width() as usize, image.height() as usize);
                            *slot.borrow_mut() = Some((w, h, image.into_raw()));
                        }
                        waker();
                    });
                }
            }
            Command::RememberColor(hex) => {
                let mut s = self.settings.borrow_mut();
                s.picked_colors.retain(|c| *c != hex);
                s.picked_colors.insert(0, hex);
                s.picked_colors.truncate(12);
            }
            Command::SwitchSpace(space) => self.switch_space(space),
            Command::NewSpace(name) => {
                let index = {
                    let mut s = self.settings.borrow_mut();
                    let color = (s.spaces.len() % ui::SPACE_COLORS.len()) as u8;
                    let name = if name.trim().is_empty() {
                        format!("Space {}", s.spaces.len() + 1)
                    } else {
                        name.trim().to_string()
                    };
                    s.spaces.push(settings::Space { name, color });
                    s.spaces.len() - 1
                };
                self.switch_space(index);
            }
            Command::DeleteSpace(space) => {
                let count = self.settings.borrow().spaces.len();
                if count > 1 && space < count {
                    self.settings.borrow_mut().spaces.remove(space);
                    for tab in self.tabs.borrow_mut().iter_mut() {
                        if tab.space == space {
                            tab.space = 0;
                        } else if tab.space > space {
                            tab.space -= 1;
                        }
                    }
                    self.switch_space(0);
                }
            }
            Command::MoveTabToSpace(index, space) => {
                let moved_active = index == self.active.get();
                if let Some(tab) = self.tabs.borrow_mut().get_mut(index) {
                    tab.space = space;
                }
                if moved_active {
                    // Stay in this space: show another of its tabs.
                    let current = active_space();
                    self.switch_space(current);
                }
                self.save_session();
            }
            Command::SaveSnapshot(name) => {
                let tabs: Vec<(String, usize, bool)> = self
                    .tabs
                    .borrow()
                    .iter()
                    .filter_map(|t| {
                        t.webview
                            .as_ref()
                            .and_then(|w| w.url())
                            .or_else(|| t.url.clone())
                            .filter(|u| !newtab::is_new_tab(u))
                            .map(|u| (u.to_string(), t.space, t.pinned))
                    })
                    .collect();
                let taken = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs().to_string())
                    .unwrap_or_default();
                self.settings
                    .borrow_mut()
                    .snapshots
                    .push(settings::Snapshot { name, taken, tabs });
            }
            Command::RestoreSnapshot(i) => {
                let snap = self.settings.borrow().snapshots.get(i).cloned();
                if let Some(snap) = snap {
                    // The snapshot opens in a space of its own.
                    let space = {
                        let mut s = self.settings.borrow_mut();
                        let color = (s.spaces.len() % ui::SPACE_COLORS.len()) as u8;
                        s.spaces.push(settings::Space {
                            name: snap.name.clone(),
                            color,
                        });
                        s.spaces.len() - 1
                    };
                    ACTIVE_SPACE.store(space, std::sync::atomic::Ordering::Relaxed);
                    for (url, _, pinned) in &snap.tabs {
                        self.open_tab(newtab::resolve_input(url));
                        if let Some(tab) = self.tabs.borrow_mut().last_mut() {
                            tab.pinned = *pinned;
                            tab.space = space;
                        }
                    }
                    if snap.tabs.is_empty() {
                        self.open_tab(newtab::new_tab_url());
                    }
                }
            }
            Command::DeleteSnapshot(i) => {
                let mut s = self.settings.borrow_mut();
                if i < s.snapshots.len() {
                    s.snapshots.remove(i);
                }
            }
            Command::TabUsage(key) => {
                let webview = self
                    .tabs
                    .borrow()
                    .iter()
                    .find(|t| t.key == key && t.load_started.is_none())
                    .and_then(|t| t.webview.clone());
                if let Some(webview) = webview {
                    let usage = self.tab_usage.clone();
                    webview.evaluate_javascript(
                        TAB_USAGE_JS,
                        move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                            if let Ok(servo::JSValue::String(s)) = r {
                                let n: Vec<u64> =
                                    s.split(',').map(|v| v.parse().unwrap_or(0)).collect();
                                if n.len() == 4 {
                                    usage.borrow_mut().insert(
                                        key,
                                        ui::TabUsage {
                                            elements: n[0],
                                            bytes: n[1],
                                            scripts: n[2],
                                            images: n[3],
                                        },
                                    );
                                }
                            }
                        },
                    );
                }
            }
            Command::CardHello(index) => {
                let result = self.hello_result.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    let answer = system::windows_hello("Lumox wants to fill a saved card");
                    if let Ok(mut slot) = result.lock() {
                        *slot = Some((index, answer));
                    }
                    waker();
                });
            }
            Command::CardPin(index, pin) => {
                if self.vault.borrow().check_pin(&pin) {
                    self.fill_card(index);
                } else {
                    self.chrome.borrow_mut().card_pin_wrong();
                }
            }
            Command::CardSetPin(index, pin) => {
                self.vault.borrow_mut().set_pin(&pin);
                self.fill_card(index);
            }
            Command::FillLogin(user) => {
                if let Some(webview) = self.focused_webview() {
                    let pass = self
                        .logins_for(&webview)
                        .into_iter()
                        .find(|(u, _)| *u == user)
                        .map(|(_, p)| p);
                    if let Some(pass) = pass {
                        self.fill_login(&webview, &user, &pass);
                    }
                }
            }
            Command::ReopenClosed => {
                let url = self.closed.borrow_mut().pop();
                if let Some(url) = url {
                    self.open_tab(url);
                }
            }
            Command::OpenFind => self.chrome.borrow_mut().open_find(),
            Command::FindNext(query, dir) => {
                if let Some(webview) = self.focused_webview() {
                    let q = serde_json::to_string(&query).unwrap_or_else(|_| "\"\"".into());
                    let result = self.find_result.clone();
                    let waker = self.window_waker();
                    webview.evaluate_javascript(
                        format!("{FIND_JS}({q},{dir})"),
                        move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                            if let Ok(servo::JSValue::String(s)) = r {
                                *result.borrow_mut() = Some(s);
                                waker();
                            }
                        },
                    );
                }
            }
            Command::CloseFind => {
                if let Some(webview) = self.focused_webview() {
                    webview.evaluate_javascript(format!("{FIND_JS}(\"\",0)"), |_| {});
                }
            }
            Command::TogglePin(index) => {
                let pinned = {
                    let mut tabs = self.tabs.borrow_mut();
                    let Some(tab) = tabs.get_mut(index) else {
                        return;
                    };
                    tab.pinned = !tab.pinned;
                    tab.pinned
                };
                // Pinned tabs go to the end of the pinned group; unpinned to the start of the rest.
                let first_unpinned = self
                    .tabs
                    .borrow()
                    .iter()
                    .enumerate()
                    .filter(|(i, t)| *i != index && t.pinned)
                    .count();
                let _ = pinned;
                self.move_tab(index, first_unpinned);
            }
            Command::GroupSite(index) => {
                let host = {
                    let tabs = self.tabs.borrow();
                    tabs.get(index).and_then(|t| tab_host(t))
                };
                let Some(host) = host else { return };
                let active_key = self.tabs.borrow().get(self.active.get()).map(|t| t.key);
                {
                    let mut tabs = self.tabs.borrow_mut();
                    let anchor_key = tabs[index].key;
                    let (same, rest): (Vec<Tab>, Vec<Tab>) =
                        std::mem::take(&mut *tabs).into_iter().partition(|t| {
                            t.key != anchor_key && tab_host(t).as_deref() == Some(host.as_str())
                        });
                    let mut rest = rest;
                    let at = rest.iter().position(|t| t.key == anchor_key).unwrap_or(0) + 1;
                    for (k, t) in same.into_iter().enumerate() {
                        rest.insert(at + k, t);
                    }
                    *tabs = rest;
                }
                self.restore_active(active_key);
            }
            Command::ToggleSplit => {
                if self.split.get().is_some() {
                    self.close_split();
                } else {
                    // The nearest other tab in this space (the strip only shows those).
                    let active = self.active.get();
                    let space = active_space();
                    let other = {
                        let tabs = self.tabs.borrow();
                        let ok = |i: usize| i != active && tabs[i].space == space;
                        (active + 1..tabs.len())
                            .find(|&i| ok(i))
                            .or_else(|| (0..active.min(tabs.len())).rev().find(|&i| ok(i)))
                    };
                    if let Some(other) = other {
                        self.open_split(other);
                    } else {
                        self.run(Command::SplitWithUrl(newtab::new_tab_url().to_string()));
                    }
                }
            }
            Command::SplitWithUrl(url) => {
                // A tab with just its address: open_split makes its one web
                // view in the split pane's surface (no second, hidden load).
                let tab = Tab {
                    webview: None,
                    url: Some(newtab::resolve_input(&url)),
                    title: "New Tab".into(),
                    last_active: Instant::now(),
                    key: NEXT_TAB_KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                    load_started: None,
                    pinned: false,
                    space: active_space(),
                };
                let index = {
                    let mut tabs = self.tabs.borrow_mut();
                    let at = (self.active.get() + 1).min(tabs.len());
                    tabs.insert(at, tab);
                    at
                };
                if index <= self.active.get() {
                    self.active.set(self.active.get() + 1);
                }
                self.open_split(index);
            }
            Command::SplitRatio(ratio) => {
                if let Some(mut st) = self.split.get() {
                    st.ratio = ratio;
                    self.split.set(Some(st));
                }
            }
            Command::CloseSplit => self.close_split(),
            Command::FocusPane(right) => {
                if let Some(mut st) = self.split.get() {
                    st.focus_right = right;
                    self.split.set(Some(st));
                    if let Some(w) = self.active_webview() {
                        w.set_focused(!right);
                    }
                    if let Some(w) = self.split_webview() {
                        w.set_focused(right);
                    }
                }
            }
            Command::NewTabAt(at) => {
                let webview = self.new_webview(newtab::new_tab_url());
                let index = {
                    let mut tabs = self.tabs.borrow_mut();
                    let at = at.min(tabs.len());
                    tabs.insert(at, Tab::live(webview));
                    at
                };
                if index <= self.active.get() {
                    self.active.set(self.active.get() + 1);
                }
                self.activate(index);
                self.chrome.borrow_mut().focus_location();
            }
            Command::ReloadTab(index) => {
                let webview = self
                    .tabs
                    .borrow()
                    .get(index)
                    .and_then(|t| t.webview.clone());
                match webview {
                    Some(w) => w.reload(),
                    None => self.wake(index),
                }
            }
            Command::DuplicateTab(index) => {
                let url = self.tabs.borrow().get(index).and_then(|t| {
                    t.webview
                        .as_ref()
                        .and_then(|w| w.url())
                        .or_else(|| t.url.clone())
                });
                if let Some(url) = url {
                    let webview = self.new_webview(url);
                    let at = {
                        let mut tabs = self.tabs.borrow_mut();
                        let at = (index + 1).min(tabs.len());
                        tabs.insert(at, Tab::live(webview));
                        at
                    };
                    if at <= self.active.get() {
                        self.active.set(self.active.get() + 1);
                    }
                    self.activate(at);
                }
            }
            // Both only touch tabs in the current space (the ones the strip
            // shows), and closed tabs can come back with Ctrl+Shift+T.
            Command::CloseOthers(index) | Command::CloseRight(index) => {
                let right_only = matches!(command, Command::CloseRight(_));
                let space = active_space();
                let (keep, active_key) = {
                    let tabs = self.tabs.borrow();
                    (
                        tabs.get(index).map(|t| t.key),
                        tabs.get(self.active.get()).map(|t| t.key),
                    )
                };
                let Some(keep) = keep else { return };
                self.close_split();
                let doomed: Vec<u64> = self
                    .tabs
                    .borrow()
                    .iter()
                    .enumerate()
                    .filter(|(i, t)| {
                        t.space == space
                            && t.key != keep
                            && !t.pinned
                            && (!right_only || *i > index)
                    })
                    .map(|(_, t)| t.key)
                    .collect();
                if doomed.is_empty() {
                    return;
                }
                {
                    let mut tabs = self.tabs.borrow_mut();
                    let mut closed = self.closed.borrow_mut();
                    for t in tabs.iter().filter(|t| doomed.contains(&t.key)) {
                        let url = t
                            .webview
                            .as_ref()
                            .and_then(|w| w.url())
                            .or_else(|| t.url.clone())
                            .filter(|u| !newtab::is_new_tab(u));
                        if let Some(url) = url {
                            closed.push(url);
                        }
                    }
                    let excess = closed.len().saturating_sub(25);
                    closed.drain(..excess);
                    tabs.retain(|t| !doomed.contains(&t.key));
                }
                for key in &doomed {
                    self.forget_tab(*key);
                }
                let still = {
                    let tabs = self.tabs.borrow();
                    active_key
                        .and_then(|k| tabs.iter().position(|t| t.key == k))
                        .or_else(|| tabs.iter().position(|t| t.key == keep))
                        .unwrap_or(0)
                };
                self.active.set(usize::MAX);
                self.activate(still);
            }
            Command::OpenProfile(dir) => {
                if dir.is_empty() {
                    launch_profile(&["--main"], "");
                } else {
                    launch_profile(&["--profile", &dir], &dir);
                }
            }
            Command::NewWindow(kind) => match kind.as_str() {
                // A private window of this profile (its bookmarks, its PIN).
                "private" => match storage::profile() {
                    Some(p) => launch_profile(&["--private", "--profile", &p], &p),
                    None => launch_profile(&["--private", "--main"], ""),
                },
                "guest" => storage::launch(&["--guest"]),
                "main" => launch_profile(&["--main"], ""),
                "" => match storage::profile() {
                    Some(p) => launch_profile(&["--profile", &p], &p),
                    None => launch_profile(&["--main"], ""),
                },
                name => launch_profile(&["--profile", name], name),
            },
            Command::OpenPrint => self.open_print(),
            Command::PrintFile(url) => {
                std::thread::spawn(move || {
                    let path = std::env::temp_dir()
                        .join(format!("lumox-print-{}.pdf", std::process::id()));
                    let bytes = match url::Url::parse(&url) {
                        Ok(u) if u.scheme() == "file" => {
                            u.to_file_path().ok().and_then(|p| std::fs::read(p).ok())
                        }
                        _ => ureq::get(&url).call().ok().and_then(|r| {
                            let mut b = Vec::new();
                            std::io::Read::read_to_end(&mut r.into_body().into_reader(), &mut b)
                                .ok()
                                .map(|_| b)
                        }),
                    };
                    if let Some(bytes) = bytes {
                        if std::fs::write(&path, bytes).is_ok() {
                            print::print_file(&path);
                        }
                    }
                });
            }
            Command::AuthAnswer(outcome) => {
                let pending = self.auth_pending.borrow_mut().take();
                if let (
                    Some((_webview, request)),
                    auth::AuthOutcome::SignIn(user, pass, remember),
                ) = (pending, outcome)
                {
                    if remember && storage::mode() != storage::Mode::Guest {
                        let site = request
                            .url()
                            .host_str()
                            .unwrap_or("")
                            .trim_start_matches("www.")
                            .to_string();
                        if !site.is_empty() {
                            self.vault.borrow_mut().add(vault::Login {
                                site,
                                username: user.clone(),
                                password: pass.clone(),
                            });
                        }
                    }
                    request.authenticate(user, pass);
                }
                // Cancel: the request is dropped, and Servo shows the page's 401.
            }
            Command::CheckUpdates(manual) => {
                let out = self.update_result.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    let result = updates::check(env!("CARGO_PKG_VERSION"));
                    if let Ok(mut slot) = out.lock() {
                        *slot = Some((manual, result));
                    }
                    waker();
                });
            }
            Command::InstallUpdate => {
                let Some((version, url)) = self.update_offer.borrow_mut().take() else {
                    return;
                };
                self.toast_queue.borrow_mut().push(toast::Toast::new(
                    format!("Downloading Lumox {version}…"),
                    "The installer opens when it's ready, and Lumox closes so it can update.",
                    toast::ToastAction::Info,
                ));
                let out = self.update_result.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    match updates::download(&url, &version) {
                        Ok(path) => {
                            if std::process::Command::new(&path).spawn().is_ok() {
                                // Close Lumox so the installer can replace it.
                                UPDATE_EXIT.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                        Err(e) => {
                            if let Ok(mut slot) = out.lock() {
                                *slot = Some((true, Err(format!("Download failed: {e}"))));
                            }
                        }
                    }
                    waker();
                });
            }
            Command::RetryCertificate => {
                if let Some(url) = self.active_webview().and_then(|w| w.url()) {
                    if let Some(host) = url.host_str() {
                        self.cert_cache
                            .borrow_mut()
                            .remove(&(host.to_string(), url.port().unwrap_or(443)));
                    }
                }
                self.refresh_site_popover();
            }
            Command::InstallPendingScript => {
                if let Some(entry) = self.pending_script.borrow_mut().take() {
                    let name = entry.name.clone();
                    {
                        let mut s = self.settings.borrow_mut();
                        userscripts::add(&mut s.user_scripts, entry);
                        s.user_scripts_on = true;
                    }
                    self.toast_queue.borrow_mut().push(toast::Toast::new(
                        format!("Installed “{name}”"),
                        "It runs on matching pages from their next load. Manage it in Settings › User scripts.",
                        toast::ToastAction::Info,
                    ));
                }
            }
            Command::OpenPendingApp => {
                if let Some(url) = self.pending_app.borrow_mut().take() {
                    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
                    {
                        let mut s = self.settings.borrow_mut();
                        if !scheme.is_empty() && !s.external_allowed.contains(&scheme) {
                            s.external_allowed.push(scheme);
                        }
                    }
                    open_with_windows(&url);
                }
            }
            Command::ToggleReader => {
                let Some(webview) = self.focused_webview() else {
                    return;
                };
                let key = self.tab_key(&webview);
                let url = webview.url().map(|u| u.to_string()).unwrap_or_default();
                let readers = self.reader_on.clone();
                let toasts = self.toast_queue.clone();
                let waker = self.window_waker();
                webview.evaluate_javascript(
                    extra_pages::READER_JS,
                    move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                        let state = match r {
                            Ok(servo::JSValue::String(s)) => s,
                            _ => String::new(),
                        };
                        if let Some(key) = key {
                            match state.as_str() {
                                "on" => {
                                    readers.borrow_mut().insert(key, url);
                                }
                                "none" => {
                                    readers.borrow_mut().remove(&key);
                                    toasts.borrow_mut().push(toast::Toast::new(
                                        "No article on this page",
                                        "Reader mode works on pages with a main article, like news stories and blog posts.",
                                        toast::ToastAction::Info,
                                    ));
                                }
                                _ => {
                                    readers.borrow_mut().remove(&key);
                                }
                            }
                        }
                        waker();
                    },
                );
            }
            Command::ViewSource => {
                let Some(url) = self.focused_webview().and_then(|w| w.url()) else {
                    return;
                };
                let url = match extra_pages::crashed_url(&url) {
                    Some(original) => original,
                    None if matches!(url.scheme(), "http" | "https") => url.to_string(),
                    None => return,
                };
                let out = self.source_done.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    let result = (|| -> Result<String, String> {
                        let agent: ureq::Agent = ureq::Agent::config_builder()
                            .timeout_global(Some(Duration::from_secs(20)))
                            .build()
                            .into();
                        let bytes = agent
                            .get(&url)
                            .header(
                                "User-Agent",
                                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Lumox Servo/0.9",
                            )
                            .call()
                            .map_err(|e| e.to_string())?
                            .into_body()
                            .with_config()
                            .limit(8 * 1024 * 1024)
                            .read_to_vec()
                            .map_err(|e| e.to_string())?;
                        Ok(String::from_utf8_lossy(&bytes).into_owned())
                    })();
                    if let Ok(mut q) = out.lock() {
                        q.push((url, result));
                    }
                    waker();
                });
            }
            Command::Screenshot(area) => {
                let Some(webview) = self.focused_webview() else {
                    return;
                };
                if area {
                    self.shot_armed.set(true);
                    webview.evaluate_javascript(extra_pages::SHOT_PICKER_JS, |_| {});
                } else {
                    self.capture(&webview, None);
                }
            }
            Command::ShowScreenshot => {
                if let Some(path) = self.last_screenshot.borrow().clone() {
                    let mut explorer = std::process::Command::new("explorer");
                    // Explorer wants `/select,"C:\path with spaces"` exactly as written.
                    #[cfg(windows)]
                    std::os::windows::process::CommandExt::raw_arg(
                        &mut explorer,
                        format!("/select,\"{}\"", path.display()),
                    );
                    #[cfg(not(windows))]
                    explorer.arg(&path);
                    let _ = explorer.spawn();
                }
            }
            Command::ResetZoom => {
                if let Some(webview) = self.focused_webview() {
                    let host = webview
                        .url()
                        .and_then(|u| {
                            u.host_str()
                                .map(|h| h.trim_start_matches("www.").to_string())
                        })
                        .unwrap_or_default();
                    self.settings
                        .borrow_mut()
                        .site_zoom
                        .retain(|(h, _)| *h != host);
                    let zoom = self.settings.borrow().default_zoom as f32 / 100.0;
                    webview.set_page_zoom(zoom);
                }
            }
            Command::ReopenUrl(url) => {
                if let Ok(parsed) = Url::parse(&url) {
                    self.closed.borrow_mut().retain(|u| *u != parsed);
                    self.open_tab(parsed);
                }
            }
            Command::ToggleTabSearch => {
                let mut chrome = self.chrome.borrow_mut();
                let now = chrome.time();
                chrome.tab_search.toggle(now);
            }
            Command::CloseTabKey(key) => {
                let index = self.tabs.borrow().iter().position(|t| t.key == key);
                if let Some(index) = index {
                    self.close_tab(index);
                }
            }
            Command::PrewakeTab(key) => self.prewake(key),
            Command::FocusTabKey(key) => {
                let index = self.tabs.borrow().iter().position(|t| t.key == key);
                if let Some(index) = index {
                    self.activate(index);
                }
            }
            Command::ForgetPermission(site, feature) => {
                self.settings
                    .borrow_mut()
                    .site_permissions
                    .retain(|(a, b, _)| !(*a == site && *b == feature));
                self.refresh_site_popover();
            }
            Command::RememberPermission(site, feature, allow) => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.site_permissions
                        .retain(|(a, b, _)| !(*a == site && *b == feature));
                    s.site_permissions.push((site, feature, allow));
                }
                self.refresh_site_popover();
            }
            Command::Download(url) => {
                self.begin_download(&url);
                let mut chrome = self.chrome.borrow_mut();
                let time = chrome.time();
                chrome.show_downloads_popover(time);
            }
            Command::OpenSettings(section) => {
                let mut chrome = self.chrome.borrow_mut();
                chrome.open_settings_section(section);
            }
        }
        self.window.request_redraw();
    }

    /// Browser shortcuts that are never sent to the page. Returns true if handled.
    fn handle_shortcut(&self, event: &KeyEvent) -> bool {
        use winit::keyboard::NamedKey;
        if event.state != ElementState::Pressed {
            return false;
        }
        let m = self.modifiers.get();
        let (ctrl, shift, alt) = (m.control_key(), m.shift_key(), m.alt_key());
        let repeat = event.repeat;

        // Function and navigation keys.
        if let Key::Named(named) = &event.logical_key {
            // Esc (or F11) leaves a page's fullscreen, before the page sees it.
            if self.page_fullscreen.get().is_some()
                && matches!(named, NamedKey::Escape | NamedKey::F11)
            {
                if !repeat {
                    self.exit_page_fullscreen();
                }
                return true;
            }
            match named {
                NamedKey::F5 | NamedKey::BrowserRefresh if !repeat => self.run(Command::Reload),
                NamedKey::F6 if !repeat => self.chrome.borrow_mut().focus_location(),
                NamedKey::F9 if !repeat => self.run(Command::ToggleReader),
                NamedKey::F11 if !repeat => self.toggle_fullscreen(),
                NamedKey::F12 if !repeat => {
                    let mut chrome = self.chrome.borrow_mut();
                    let now = chrome.time();
                    chrome.devtools.toggle(now);
                }
                NamedKey::BrowserBack => self.run(Command::Back),
                NamedKey::BrowserForward => self.run(Command::Forward),
                NamedKey::ArrowLeft if alt && !ctrl && !shift => self.run(Command::Back),
                NamedKey::ArrowRight if alt && !ctrl && !shift => self.run(Command::Forward),
                NamedKey::Tab if ctrl && !alt => self.cycle_tab(if shift { -1 } else { 1 }),
                NamedKey::PageDown if ctrl && !alt && !shift => self.cycle_tab(1),
                NamedKey::PageUp if ctrl && !alt && !shift => self.cycle_tab(-1),
                _ => return false,
            }
            self.window.request_redraw();
            return true;
        }

        // Ctrl + a letter, digit or zoom key. Ctrl+Alt is AltGr on Windows
        // (it types characters like @ and €), so it's left alone.
        if !ctrl || alt {
            return false;
        }
        let Some(c) = shortcut_char(event) else {
            return false;
        };
        match c {
            '=' | '+' => self.zoom_by(Some(1)),
            '-' => self.zoom_by(Some(-1)),
            '0' => self.zoom_by(None),
            '1'..='8' if !repeat => self.activate_nth(c as usize - '1' as usize),
            '9' if !repeat => self.activate_nth(usize::MAX),
            _ if repeat => return false,
            'i' if shift => {
                let mut chrome = self.chrome.borrow_mut();
                let now = chrome.time();
                chrome.devtools.toggle(now);
            }
            'c' if shift => {
                let mut chrome = self.chrome.borrow_mut();
                let now = chrome.time();
                chrome.devtools.start_picking(now);
            }
            't' if shift => self.run(Command::ReopenClosed),
            't' => self.run(Command::NewTab),
            'w' => self.run(Command::CloseTab(self.active.get())),
            'l' if shift => self.run(Command::LockProfile),
            'l' | 'e' => self.chrome.borrow_mut().focus_location(),
            'r' => self.run(Command::Reload),
            'h' => self.run(Command::OpenHistory),
            'd' => self.run(Command::ToggleBookmark),
            'j' => self.run(Command::OpenPage(PageKind::Downloads)),
            'o' if shift => self.run(Command::OpenPage(PageKind::Bookmarks)),
            'n' if shift => self.run(Command::NewWindow("private".into())),
            'n' => self.run(Command::NewWindow(String::new())),
            'p' => self.run(Command::OpenPrint),
            'f' => self.run(Command::OpenFind),
            'k' => self.run(Command::OpenPalette),
            's' if shift => self.run(Command::ToggleSplit),
            'x' if shift => self.run(Command::Screenshot(true)),
            'a' if shift => self.run(Command::ToggleTabSearch),
            'u' if !shift => self.run(Command::ViewSource),
            _ => return false,
        }
        self.window.request_redraw();
        true
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab: the next or previous tab in this space.
    fn cycle_tab(&self, delta: i64) {
        let space = active_space();
        let order: Vec<usize> = {
            let tabs = self.tabs.borrow();
            (0..tabs.len())
                .filter(|&i| tabs[i].space == space)
                .collect()
        };
        if order.len() < 2 {
            return;
        }
        let pos = order
            .iter()
            .position(|&i| i == self.active.get())
            .unwrap_or(0) as i64;
        let n = order.len() as i64;
        self.activate(order[(pos + delta).rem_euclid(n) as usize]);
    }

    /// Ctrl+1…8: that tab of this space; Ctrl+9 (`usize::MAX`): the last one.
    fn activate_nth(&self, nth: usize) {
        let space = active_space();
        let order: Vec<usize> = {
            let tabs = self.tabs.borrow();
            (0..tabs.len())
                .filter(|&i| tabs[i].space == space)
                .collect()
        };
        let target = if nth == usize::MAX {
            order.last()
        } else {
            order.get(nth)
        };
        if let Some(&i) = target {
            self.activate(i);
        }
    }

    /// Ctrl +/-: zoom the page in steps like Chrome's; Ctrl+0 (`None`): back to
    /// the default zoom.
    fn zoom_by(&self, step: Option<i32>) {
        const STEPS: [f32; 15] = [
            0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
        ];
        let Some(webview) = self.focused_webview() else {
            return;
        };
        let zoom = match step {
            None => self.settings.borrow().default_zoom as f32 / 100.0,
            Some(dir) => {
                let now = webview.page_zoom();
                let next = if dir > 0 {
                    STEPS.iter().copied().find(|&z| z > now + 0.001)
                } else {
                    STEPS.iter().rev().copied().find(|&z| z < now - 0.001)
                };
                match next {
                    Some(z) => z,
                    None => return,
                }
            }
        };
        webview.set_page_zoom(zoom);
    }

    /// Open a link in a new tab next to the current one, without switching to
    /// it (middle-click, Ctrl+click). Ctrl+Shift+click switches to it.
    fn open_link_in_tab(&self, url: Url, switch: bool) {
        let webview = self.new_webview(url);
        let index = {
            let mut tabs = self.tabs.borrow_mut();
            let at = (self.active.get() + 1 + self.background_opened.get()).min(tabs.len());
            tabs.insert(at, Tab::live(webview.clone()));
            at
        };
        if switch {
            self.activate(index);
        } else {
            webview.hide();
            webview.set_focused(false);
            self.background_opened.set(self.background_opened.get() + 1);
            if let Some(w) = self.active_webview() {
                w.set_focused(true);
            }
        }
        self.window.request_redraw();
    }

    /// The link under the mouse, if it's one Lumox can open in a tab.
    fn link_under_mouse(&self) -> Option<Url> {
        self.hovered_link
            .borrow()
            .clone()
            .filter(|u| matches!(u.scheme(), "http" | "https" | "file"))
    }

    fn stop_autoscroll(&self) {
        if self.autoscroll.take().is_some() {
            if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                chrome.set_autoscroll(None);
            }
            self.window.request_redraw();
        }
    }

    /// One autoscroll step (each frame while it's on).
    fn tick_autoscroll(&self) {
        let Some(mut state) = self.autoscroll.get() else {
            return;
        };
        let Some(webview) = self.active_webview() else {
            self.stop_autoscroll();
            return;
        };
        let now = Instant::now();
        let dt = now.duration_since(state.last).as_secs_f32().min(0.05);
        state.last = now;
        let scale = self.window.scale_factor() as f32;
        let dead = 12.0 * scale;
        let pointer = self.mouse_in_page.get();
        let speed = |d: f32| {
            let past = (d.abs() - dead).max(0.0) / scale;
            // Logical px per second: gentle near the anchor, quick far away.
            d.signum() * (past * 6.0 + past * past * 0.04) * scale
        };
        let (dx, dy) = (
            speed(pointer.x - state.anchor.x),
            speed(pointer.y - state.anchor.y),
        );
        if state.held && (dx != 0.0 || dy != 0.0) {
            state.dragged = true;
        }
        self.autoscroll.set(Some(state));
        if dx != 0.0 || dy != 0.0 {
            webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                WheelDelta {
                    x: -(dx * dt) as f64,
                    y: -(dy * dt) as f64,
                    z: 0.0,
                    mode: WheelMode::DeltaPixel,
                },
                state.anchor.into(),
                servo::Modifiers::empty(),
            )));
        }
        self.window.request_redraw();
    }

    /// Ask the page to leave fullscreen and put the browser back right away
    /// (Servo confirms with `notify_fullscreen_state_changed`).
    fn exit_page_fullscreen(&self) {
        if self.page_fullscreen.get().is_none() {
            return;
        }
        for tab in self.tabs.borrow().iter() {
            if let Some(webview) = &tab.webview {
                webview.exit_fullscreen();
            }
        }
        self.set_page_fullscreen(false);
    }

    fn set_page_fullscreen(&self, on: bool) {
        match (on, self.page_fullscreen.get()) {
            (true, None) => {
                let was = self.window.fullscreen().is_some();
                self.page_fullscreen.set(Some(was));
                if !was {
                    let monitor = self.window.current_monitor();
                    self.window
                        .set_fullscreen(Some(winit::window::Fullscreen::Borderless(monitor)));
                }
            }
            (false, Some(was)) => {
                self.page_fullscreen.set(None);
                if !was {
                    self.window.set_fullscreen(None);
                }
            }
            _ => return,
        }
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.set_page_fullscreen(on);
        }
        self.window.request_redraw();
    }

    fn toggle_fullscreen(&self) {
        let full = self.window.fullscreen().is_none();
        self.window.set_fullscreen(if full {
            Some(winit::window::Fullscreen::Borderless(None))
        } else {
            None
        });
    }

    fn mouse_over_chrome(&self) -> bool {
        match self.mouse_logical.get() {
            Some((x, y)) => self.chrome.borrow().is_chrome_at(x, y),
            None => true,
        }
    }

    fn handle_mouse_move(
        &self,
        webview: &WebView,
        position: PhysicalPosition<f64>,
        origin: (f32, f32),
    ) {
        let scale = self.window.scale_factor() as f32;
        let (ox, oy) = origin;
        let point = Point2D::new(
            position.x as f32 - ox * scale,
            position.y as f32 - oy * scale,
        );
        let page: Rect<f32, DevicePixel> = webview.size().into();
        if self.page_buttons.get() > 0 {
            // Dragging: keep the page informed, pinned to its edges.
            let size = webview.size();
            let pinned = Point2D::new(
                point.x.clamp(0.0, (size.width - 1.0).max(0.0)),
                point.y.clamp(0.0, (size.height - 1.0).max(0.0)),
            );
            self.mouse_in_page.set(pinned);
            webview.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(pinned.into())));
            return;
        }
        let previous = self.mouse_in_page.replace(point);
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
        let captured = self.page_buttons.get() > 0;
        if !page.contains(point) && !(captured && state == ElementState::Released) {
            return;
        }
        self.page_buttons.set(match state {
            ElementState::Pressed => self.page_buttons.get().saturating_add(1),
            ElementState::Released => self.page_buttons.get().saturating_sub(1),
        });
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
                crash_log::note("Window closed by Windows (CloseRequested)");
                self.shutdown();
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers.set(modifiers.state()),
            WindowEvent::Focused(focused) => {
                self.window_focused.set(*focused);
                // Keys let go while another window had focus never send a
                // release here: don't leave Ctrl/Shift/Alt "stuck".
                if !*focused {
                    self.modifiers.set(ModifiersState::empty());
                    self.page_buttons.set(0);
                    self.stop_autoscroll();
                }
                self.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.scale_factor();
                self.mouse_logical.set(Some((
                    (position.x / scale) as f32,
                    (position.y / scale) as f32,
                )));
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && self.autoscroll.get().is_some() =>
            {
                self.stop_autoscroll();
                return;
            }
            WindowEvent::MouseWheel { .. } if self.autoscroll.get().is_some() => {
                self.stop_autoscroll();
                return;
            }
            // Autoscroll: any press ends it (and is used up, wherever it is),
            // and letting go of the wheel after moving ends it too.
            WindowEvent::MouseInput { state, button, .. } if self.autoscroll.get().is_some() => {
                if let Some(mut auto) = self.autoscroll.get() {
                    match (button, state) {
                        (MouseButton::Middle, ElementState::Released) => {
                            auto.held = false;
                            if auto.dragged {
                                self.stop_autoscroll();
                            } else {
                                self.autoscroll.set(Some(auto));
                            }
                        }
                        (_, ElementState::Pressed) => self.stop_autoscroll(),
                        _ => {}
                    }
                }
                return;
            }
            _ if self.locked.get() => {}
            WindowEvent::KeyboardInput { event, .. } if self.handle_shortcut(event) => return,
            _ => {}
        }
        if matches!(
            event,
            WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. }
        ) {
            self.last_input.set(Instant::now());
        }
        // Locked: only the lock screen gets input.
        if self.locked.get() {
            let response = self
                .chrome
                .borrow_mut()
                .on_window_event(&self.window, &event);
            if response.repaint {
                self.window.request_redraw();
            }
            return;
        }

        // Decide whether egui (the chrome) or the web page gets this event.
        let to_page = match &event {
            // A drag that started on the page ends on the page, wherever the
            // mouse is let go.
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } if self.page_buttons.get() > 0 => true,
            WindowEvent::MouseWheel { .. } | WindowEvent::MouseInput { .. } => {
                let over_page = !self.mouse_over_chrome();
                if over_page {
                    self.chrome.borrow_mut().surrender_focus();
                }
                // A click on the page (anywhere outside the floating UI) closes popovers,
                // menus, right-click menus and panels, even while some overlay keeps the
                // whole window routed to the chrome.
                if matches!(
                    event,
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        ..
                    }
                ) {
                    if let Some((x, y)) = self.mouse_logical.get() {
                        if self
                            .chrome
                            .borrow_mut()
                            .press_outside_floating(x, y, over_page)
                        {
                            // Nothing on the page may change, so repaint the chrome ourselves.
                            self.window.request_redraw();
                        }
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

        // Split view: the pane under the pointer gets mouse input, the focused
        // pane gets keys.
        let pane = self
            .mouse_logical
            .get()
            .and_then(|(x, y)| self.chrome.borrow().pane_at(x, y));
        let (pointer_webview, origin) = match pane {
            Some((true, origin)) => (self.split_webview(), origin),
            Some((false, origin)) => (self.active_webview(), origin),
            None => (self.active_webview(), self.chrome.borrow().content_origin()),
        };
        if let (
            Some((right, _)),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            },
        ) = (pane, &event)
        {
            if self.split.get().is_some_and(|s| s.focus_right != right) {
                self.run(Command::FocusPane(right));
            }
        }
        if let Some(right) = pane.map(|(r, _)| r) {
            self.smooth_right.set(right);
        }
        let webview = match &event {
            WindowEvent::KeyboardInput { .. } => self.focused_webview(),
            _ => pointer_webview,
        };
        let Some(webview) = webview else {
            return;
        };
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let keyboard_event = keyboard_event_from_winit(&event, self.modifiers.get());
                webview.notify_input_event(InputEvent::Keyboard(keyboard_event));
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.handle_mouse_move(&webview, position, origin)
            }
            WindowEvent::CursorLeft { .. } if self.page_buttons.get() > 0 => {}
            WindowEvent::CursorLeft { .. } => {
                let page: Rect<f32, DevicePixel> = webview.size().into();
                if page.contains(self.mouse_in_page.get()) {
                    webview.notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let ctrl = self.modifiers.get().control_key();
                let shift = self.modifiers.get().shift_key();
                match (button, state) {
                    (MouseButton::Back, ElementState::Pressed) => self.run(Command::Back),
                    (MouseButton::Forward, ElementState::Pressed) => self.run(Command::Forward),
                    // Middle-click a link: new background tab. Elsewhere: autoscroll.
                    (MouseButton::Middle, ElementState::Pressed) => {
                        if let Some(url) = self.link_under_mouse() {
                            self.open_link_in_tab(url, shift);
                        } else {
                            let anchor = self.mouse_in_page.get();
                            self.autoscroll.set(Some(AutoScroll {
                                anchor,
                                last: Instant::now(),
                                dragged: false,
                                held: true,
                            }));
                            let origin = self.chrome.borrow().content_origin();
                            let scale = self.window.scale_factor() as f32;
                            self.chrome.borrow_mut().set_autoscroll(Some(egui::pos2(
                                origin.0 + anchor.x / scale,
                                origin.1 + anchor.y / scale,
                            )));
                            self.window.request_redraw();
                        }
                    }
                    (MouseButton::Middle, ElementState::Released) => {}
                    // Ctrl+click a link: new background tab (Ctrl+Shift: switch to it).
                    (MouseButton::Left, ElementState::Pressed)
                        if ctrl && self.link_under_mouse().is_some() =>
                    {
                        if let Some(url) = self.link_under_mouse() {
                            self.open_link_in_tab(url, shift);
                        }
                        self.swallow_left_release.set(true);
                    }
                    (MouseButton::Left, ElementState::Released)
                        if self.swallow_left_release.replace(false) => {}
                    _ => self.handle_mouse_button(&webview, button, state),
                }
            }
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
                    crate::keyutils::keyboard_modifiers_from_winit_modifiers(self.modifiers.get()),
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
    /// A page entered or left fullscreen (a video's fullscreen button, a game):
    /// make the window fullscreen and show only the page, like other browsers.
    fn notify_fullscreen_state_changed(&self, webview: WebView, is_fullscreen: bool) {
        if is_fullscreen && self.active_webview().as_ref() != Some(&webview) {
            return; // a background tab or split view's other pane: stay as we are
        }
        self.set_page_fullscreen(is_fullscreen);
    }
    /// Page console messages (console.log & co) for DevTools, plus Lumox's
    /// own messages from page scripts (picked elements, uncaught errors,
    /// camera / microphone requests).
    fn show_console_message(
        &self,
        webview: WebView,
        level: servo::ConsoleLogLevel,
        message: String,
    ) {
        if let Some(rest) = message.strip_prefix("__lumox_dt__:") {
            self.dev_signal(&webview, rest);
            return;
        }
        let level = match level {
            servo::ConsoleLogLevel::Warn => devtools::Level::Warn,
            servo::ConsoleLogLevel::Error => devtools::Level::Error,
            servo::ConsoleLogLevel::Info => devtools::Level::Info,
            servo::ConsoleLogLevel::Debug | servo::ConsoleLogLevel::Trace => devtools::Level::Debug,
            _ => devtools::Level::Log,
        };
        // Our error reporter already logged this one, with a link to its line.
        if level == devtools::Level::Error {
            if let Some(key) = self.tab_key(&webview) {
                let dup = self.dev_logs.borrow().get(&key).is_some_and(|l| {
                    l.console.iter().rev().take(5).any(|e| {
                        e.level == devtools::Level::Error
                            && e.source.is_some()
                            && message.contains(&e.message)
                    })
                });
                if dup {
                    return;
                }
            }
        }
        self.dev_console(
            &webview,
            devtools::ConsoleEntry {
                level,
                message,
                source: None,
            },
        );
    }

    /// Servo reports the link under the mouse as status text.
    fn notify_status_text_changed(&self, webview: WebView, status: Option<String>) {
        if self.active_webview().as_ref() != Some(&webview)
            && self.split_webview().as_ref() != Some(&webview)
        {
            return;
        }
        *self.hovered_link.borrow_mut() = status.and_then(|s| Url::parse(s.trim()).ok());
    }
    fn notify_new_frame_ready(&self, webview: WebView) {
        // The tab we just switched to has its first frame: show it.
        if let (Some((key, _, woke)), Some(this)) = (self.switch_hold.get(), self.tab_key(&webview))
        {
            // A woken tab's first frames are a blank page: wait for the load.
            let ready = !woke || matches!(webview.load_status(), LoadStatus::Complete);
            if key == this && ready {
                self.switch_hold.set(None);
            }
        }
        self.window.request_redraw();
    }
    fn notify_url_changed(&self, _: WebView, _: Url) {
        self.window.request_redraw();
    }
    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        // Servo's certificate-error page: restyle it (the script checks the
        // page is really Servo's before touching it).
        match title.as_deref().map(str::trim) {
            Some("Certificate error") => {
                webview.evaluate_javascript(page_scripts::CERT_PAGE.to_string(), |_| {});
            }
            // Servo's plain network error page.
            Some("Error loading page") => {
                webview.evaluate_javascript(page_scripts::NET_ERROR_PAGE.to_string(), |_| {});
            }
            _ => {}
        }
        self.window.request_redraw();
    }
    /// Dropdowns, pickers, alert/confirm/prompt and the page's right-click menu.
    fn show_embedder_control(&self, webview: WebView, control: servo::EmbedderControl) {
        use page_controls::{page_rect, PageControl};
        use servo::EmbedderControl as E;
        let id = control.id();
        let now = self.chrome.try_borrow().map(|c| c.time()).unwrap_or(0.0);
        let item = match control {
            E::SelectElement(ctrl) => {
                let p = ctrl.position();
                PageControl::Select {
                    at: page_rect(p.min.x, p.min.y, p.max.x, p.max.y),
                    ctrl,
                }
            }
            E::ColorPicker(picker) => {
                let p = picker.position();
                let hex = picker
                    .current_color()
                    .map(|c| format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue))
                    .unwrap_or_else(|| "#8b5cf6".into());
                PageControl::Color {
                    at: page_rect(p.min.x, p.min.y, p.max.x, p.max.y),
                    picker,
                    hex,
                }
            }
            E::FilePicker(picker) => {
                let result = std::sync::Arc::new(std::sync::Mutex::new(None));
                let exts: Vec<String> = picker
                    .filter_patterns()
                    .iter()
                    .map(|f| f.0.clone())
                    .collect();
                let multiple = picker.allow_select_multiple();
                // `<input type=file webkitdirectory>`: pick one folder (Servo 0.9).
                let folder = picker.select_directory();
                let slot = result.clone();
                let waker = self.window_waker();
                std::thread::spawn(move || {
                    let mut dialog = rfd::FileDialog::new();
                    if !exts.is_empty() {
                        dialog = dialog.add_filter("Allowed files", &exts);
                    }
                    let picked = if folder {
                        dialog.pick_folder().map(|p| vec![p])
                    } else if multiple {
                        dialog.pick_files()
                    } else {
                        dialog.pick_file().map(|p| vec![p])
                    };
                    *slot.lock().unwrap() = Some(picked);
                    waker();
                });
                PageControl::File { picker, result }
            }
            E::SimpleDialog(dialog) => {
                let origin = webview
                    .url()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| "This page".into());
                let text = match &dialog {
                    servo::SimpleDialog::Prompt(p) => p.current_value().to_string(),
                    _ => String::new(),
                };
                PageControl::Dialog {
                    dialog,
                    origin,
                    text,
                }
            }
            E::ContextMenu(menu) => {
                let p = menu.position();
                PageControl::Context {
                    at: page_rect(p.min.x, p.min.y, p.max.x, p.max.y),
                    menu,
                    page_url: webview.url().map(|u| u.to_string()),
                }
            }
            E::InputMethod(_) => return,
            // `title="…"` on page elements (Servo 0.9): a liquid-glass tip by the pointer.
            E::Tooltip(tip) => {
                self.controls.borrow_mut().set_tooltip(id, tip.text, now);
                self.window.request_redraw();
                return;
            }
        };
        self.controls.borrow_mut().add(id, item, now);
        self.window.request_redraw();
    }

    fn hide_embedder_control(&self, _webview: WebView, id: servo::EmbedderControlId) {
        self.controls.borrow_mut().hide(id);
        self.window.request_redraw();
    }

    /// Camera, location, notifications…: ask once per site and remember.
    fn request_permission(&self, webview: WebView, request: servo::PermissionRequest) {
        let site = webview
            .url()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "This page".into());
        let feature = request.feature();
        let name = page_controls::feature_name(feature);
        let remembered = self
            .settings
            .borrow()
            .site_permissions
            .iter()
            .find(|(s, f, _)| *s == site && f == name)
            .map(|(_, _, allow)| *allow);
        match remembered {
            Some(true) => request.allow(),
            Some(false) => request.deny(),
            None => {
                self.controls
                    .borrow_mut()
                    .permissions
                    .push(page_controls::PermissionPrompt {
                        answer: page_controls::PermissionAnswer::Servo(request),
                        site,
                        feature,
                    });
                self.window.request_redraw();
            }
        }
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
        info!(
            "Load {status:?}: {}",
            webview.url().map(|u| u.to_string()).unwrap_or_default()
        );
        {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(tab) = tabs
                .iter_mut()
                .find(|t| t.webview.as_ref() == Some(&webview))
            {
                tab.load_started = match status {
                    LoadStatus::Complete => None,
                    LoadStatus::Started => Some(Instant::now()),
                    _ => tab.load_started.or(Some(Instant::now())),
                };
            }
        }
        // Servo's certificate-error page may not get the user scripts: run the
        // restyle again once an https page has loaded (it does nothing on
        // other pages, or if it already ran).
        if matches!(status, LoadStatus::Complete)
            && webview.url().is_some_and(|u| u.scheme() == "https")
        {
            webview.evaluate_javascript(page_scripts::CERT_PAGE.to_string(), |_| {});
            // Read the certificate in the background too (cached per host), so
            // the padlock turns red for a bad one Servo only reported as a
            // connection error.
            if let Some(u) = webview.url() {
                if let Some(host) = u.host_str() {
                    let _ = self.certificate_for(host, u.port().unwrap_or(443));
                }
            }
        }
        // A new page starts without the old page's icon; letter tile until it sends one.
        if matches!(status, LoadStatus::Started) {
            if let Some(key) = self.tab_key(&webview) {
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.set_favicon(key, None);
                }
            }
        }
        if matches!(status, LoadStatus::HeadParsed | LoadStatus::Complete) {
            self.apply_cosmetic(&webview, matches!(status, LoadStatus::Complete));
        }
        if matches!(status, LoadStatus::Complete) {
            self.autofill(&webview);
            self.restore_scroll_for(&webview);
        }
        if matches!(status, LoadStatus::Complete) && storage::mode() == storage::Mode::Normal {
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
            .geolocation_delegate(self.geo.clone())
            .build();
        self.add_and_activate(webview);
    }
    /// A page behind HTTP authentication: ask for a username and password.
    fn request_authentication(&self, webview: WebView, request: servo::AuthenticationRequest) {
        let url = request.url().clone();
        let host = url.host_str().unwrap_or("this site").to_string();
        let bare = host.trim_start_matches("www.").to_string();
        let saved: Vec<(String, String)> = if storage::mode() == storage::Mode::Guest {
            Vec::new()
        } else {
            self.vault
                .borrow()
                .logins()
                .iter()
                .filter(|l| bare == l.site || bare.ends_with(&format!(".{}", l.site)))
                .map(|l| (l.username.clone(), l.password.clone()))
                .collect()
        };
        let prompt = auth::AuthPrompt::new(
            if request.for_proxy() {
                format!("Proxy for {host}")
            } else {
                host
            },
            request.for_proxy(),
            url.scheme() == "https",
            saved,
        );
        // A newer request replaces an older one (which is then cancelled).
        *self.auth_pending.borrow_mut() = Some((webview, request));
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.auth = Some(prompt);
        }
        self.window.request_redraw();
    }

    /// The Notification API: show the site's message as a neon toast.
    fn show_notification(&self, webview: WebView, notification: servo::Notification) {
        let site = webview
            .url()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_string())
            })
            .unwrap_or_default();
        let title = if notification.title.trim().is_empty() {
            site.clone()
        } else {
            notification.title.clone()
        };
        let mut body = notification.body.trim().to_string();
        if body.chars().count() > 160 {
            body = body.chars().take(157).collect::<String>() + "…";
        }
        let body = if body.is_empty() {
            site
        } else {
            format!("{site} · {body}")
        };
        let action = match self.tab_key(&webview) {
            Some(key) => toast::ToastAction::Open(key),
            None => toast::ToastAction::Info,
        };
        if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
            chrome.show_toast(toast::Toast::new(title, body, action));
        }
        if !self.window.has_focus() {
            self.window
                .request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
        self.window.request_redraw();
    }

    /// window.close() from the page: close its tab (on the next frame).
    fn notify_closed(&self, webview: WebView) {
        // By key: the index may change before the next frame runs it.
        if let Some(key) = self.tab_key(&webview) {
            self.shortcut_cmds
                .borrow_mut()
                .push(Command::CloseTabKey(key));
            self.window.request_redraw();
        }
    }

    /// A page crashed: show Lumox's crash page (Reload / Go back) in its tab.
    fn notify_crashed(&self, webview: WebView, reason: String, _: Option<String>) {
        warn!("A tab crashed: {reason}");
        let original = webview
            .url()
            .map(|u| extra_pages::crashed_url(&u).unwrap_or_else(|| u.to_string()))
            .unwrap_or_default();
        let on_page = Url::parse(&original)
            .map(|u| matches!(u.scheme(), "http" | "https" | "file"))
            .unwrap_or(false);
        if !on_page {
            return;
        }
        webview.load(extra_pages::crash_page(&original, &reason));
        self.window.request_redraw();
    }

    /// Links for other apps (mailto:, steam:, zoommtg:…) go to Windows.
    fn request_navigation(&self, _webview: WebView, request: servo::NavigationRequest) {
        let scheme = request.url.scheme().to_ascii_lowercase();
        let web = matches!(
            scheme.as_str(),
            "http"
                | "https"
                | "data"
                | "blob"
                | "about"
                | "file"
                | "javascript"
                | "ws"
                | "wss"
                | "servo"
                | "resource"
                | "chrome"
        );
        // A link to a user script (Greasy Fork's "Install"): offer to install
        // it, as a script manager would, instead of showing its source.
        if userscripts::is_script_url(&request.url) {
            let address = request.url.to_string();
            request.deny();
            let out = self.script_fetch.clone();
            let waker = self.window_waker();
            std::thread::spawn(move || {
                let result = userscripts::fetch(&address);
                if let Ok(mut v) = out.lock() {
                    v.push(result);
                }
                waker();
            });
            return;
        }
        if web {
            request.allow();
            return;
        }
        let url = request.url.to_string();
        request.deny();
        // Never hand script-ish or local schemes to the shell.
        if matches!(
            scheme.as_str(),
            "vbscript" | "ms-msdt" | "search-ms" | "ms-officecmd" | "shell"
        ) || url.len() > 2048
        {
            warn!("Blocked a {scheme}: link");
            return;
        }
        if self.settings.borrow().external_allowed.contains(&scheme) {
            open_with_windows(&url);
            return;
        }
        *self.pending_app.borrow_mut() = Some(url);
        self.toast_queue.borrow_mut().push(toast::Toast::new(
            format!("Open this {scheme}: link in its app?"),
            format!(
                "The page wants to open an app on your computer. Lumox will remember your answer for {scheme}: links (Settings › System)."
            ),
            toast::ToastAction::OpenApp,
        ));
        self.window.request_redraw();
    }

    /// Shields: every network request passes through here before it is made.
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let request = load.request();
        // The new-tab search box talking to Lumox (see newtab::SUGGEST_JS).
        if request.url.as_url().host_str() == Some("lumox.internal") {
            // A sign-in form was sent: read the login from the page.
            if request.url.as_url().path() == "/cookie" {
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                self.stats.borrow_mut().cookie_banners += 1;
                return;
            }
            if request.url.as_url().path() == "/zap" {
                let pairs: std::collections::HashMap<String, String> =
                    request.url.as_url().query_pairs().into_owned().collect();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                if let (Some(host), Some(sel)) = (pairs.get("host"), pairs.get("sel")) {
                    if !host.is_empty() && !sel.is_empty() && sel.len() < 400 {
                        let entry = (host.clone(), sel.clone());
                        let mut s = self.settings.borrow_mut();
                        if !s.zapped.contains(&entry) {
                            s.zapped.push(entry);
                        }
                    }
                }
                return;
            }
            if request.url.as_url().path() == "/ccfield" {
                let pairs: std::collections::HashMap<String, String> =
                    request.url.as_url().query_pairs().into_owned().collect();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                let Some(field) = self.reported_field(&webview, &pairs, true) else {
                    return;
                };
                let (faces, has_pin) = {
                    let vault = self.vault.borrow();
                    (
                        vault
                            .cards()
                            .iter()
                            .enumerate()
                            .map(|(i, c)| (i, wallet::CardFace::of(c)))
                            .collect::<Vec<_>>(),
                        vault.has_pin(),
                    )
                };
                if !faces.is_empty() {
                    if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                        chrome.offer_cards(faces, field, has_pin);
                    }
                    self.window.request_redraw();
                }
                return;
            }
            if request.url.as_url().path() == "/pwfield" {
                let pairs: std::collections::HashMap<String, String> =
                    request.url.as_url().query_pairs().into_owned().collect();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                let Some(field) = self.reported_field(&webview, &pairs, false) else {
                    return;
                };
                self.sign_in_field(&webview, field);
                return;
            }
            if request.url.as_url().path() == "/pw" {
                let pairs: HashMap<String, String> =
                    request.url.as_url().query_pairs().into_owned().collect();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                if let (Some(site), Some(pass)) = (pairs.get("s"), pairs.get("p")) {
                    // Only for the page's own site (a page can't offer to save
                    // a login for another one).
                    let page_host = webview
                        .url()
                        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
                        .unwrap_or_default();
                    let site_l = site.to_ascii_lowercase();
                    let related = !page_host.is_empty()
                        && (page_host == site_l
                            || page_host.ends_with(&format!(".{site_l}"))
                            || site_l.ends_with(&format!(".{page_host}")));
                    if related && !pass.is_empty() {
                        let json = serde_json::json!({
                            "site": site,
                            "user": pairs.get("u").cloned().unwrap_or_default(),
                            "pass": pass,
                        })
                        .to_string();
                        self.pw_queue.borrow_mut().push((webview.clone(), json));
                        self.window.request_redraw();
                    }
                    return;
                }
                let queue = self.pw_queue.clone();
                let page = webview.clone();
                webview.evaluate_javascript(
                    "(function(){var p=window.__lumoxPending||'';window.__lumoxPending='';return p;})()",
                    move |r: Result<servo::JSValue, servo::JavaScriptEvaluationError>| {
                        if let Ok(servo::JSValue::String(json)) = r {
                            if !json.is_empty() {
                                queue.borrow_mut().push((page, json));
                            }
                        }
                    },
                );
                return;
            }
            let from_new_tab = webview.url().is_some_and(|u| newtab::is_new_tab(&u));
            // The new-tab shortcut tiles (only the new-tab page may change them).
            if request.url.as_url().path().starts_with("/sc-") {
                let path = request.url.as_url().path().to_string();
                let pairs: HashMap<String, String> =
                    request.url.as_url().query_pairs().into_owned().collect();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                if from_new_tab {
                    self.shortcut_request(&webview, &path, &pairs);
                }
                return;
            }
            let pairs: std::collections::HashMap<String, String> =
                request.url.as_url().query_pairs().into_owned().collect();
            let response = WebResourceResponse::new(request.url.as_url().clone());
            load.intercept(response).cancel();
            if from_new_tab {
                let num = |k: &str| {
                    pairs
                        .get(k)
                        .and_then(|v| v.parse::<f32>().ok())
                        .unwrap_or(0.0)
                };
                let rect = egui::Rect::from_min_size(
                    egui::pos2(num("x"), num("y")),
                    egui::vec2(num("w"), num("h")),
                );
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.page_suggest_event(
                        pairs.get("ev").map(String::as_str).unwrap_or(""),
                        pairs.get("q").map(String::as_str).unwrap_or(""),
                        rect,
                    );
                }
                self.window.request_redraw();
            }
            return;
        }
        if request.is_for_main_frame {
            info!("Navigate: {}", request.url.as_str());
            self.dev_navigated(&webview, request.url.as_str());
            // Shields › tracking links: go to the clean address instead.
            if self.settings.borrow().clean_links {
                if let Some(clean) = shields::clean_url(request.url.as_url()) {
                    let response = WebResourceResponse::new(request.url.as_url().clone());
                    load.intercept(response).cancel();
                    self.stats.borrow_mut().cleaned_links += 1;
                    webview.load(clean);
                    return;
                }
            }
            // PDFs open in Lumox's own viewer.
            let path = request.url.as_url().path().to_ascii_lowercase();
            if path.ends_with(".pdf") && matches!(request.url.scheme(), "http" | "https" | "file") {
                let url = request.url.as_str().to_string();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                let viewer = pdf_viewer::PdfViewer::open(&url, self.window_waker());
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    chrome.open_pdf(viewer);
                }
                self.window.request_redraw();
                return;
            }
            // Links to files are downloaded by Lumox instead of shown.
            if downloads::is_download(request.url.as_url()) {
                let url = request.url.as_str().to_string();
                let response = WebResourceResponse::new(request.url.as_url().clone());
                load.intercept(response).cancel();
                self.begin_download(&url);
                if let Ok(mut chrome) = self.chrome.try_borrow_mut() {
                    let time = chrome.time();
                    chrome.show_downloads_popover(time);
                }
                self.window.request_redraw();
            }
            return; // never block navigating to a page the user asked for
        }
        // <video src="….m3u8">: hand GStreamer a playlist with full addresses.
        if hls::is_media_playlist(
            request.url.as_url(),
            request.method.as_str(),
            &format!("{:?}", request.destination),
        ) {
            let url = request.url.as_url().clone();
            let headers: Vec<(String, String)> = request
                .headers
                .iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "host" | "content-length" | "accept-encoding" | "range"
                    )
                })
                .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
                .collect();
            let id = self.hls_next.get();
            self.hls_next.set(id + 1);
            let mut held = load.intercept(WebResourceResponse::new(url.clone()));
            let complete: Box<dyn FnOnce(Result<Vec<u8>, String>)> =
                Box::new(move |result| match result {
                    Ok(body) => {
                        held.send_body_data(body);
                        held.finish();
                    }
                    Err(e) => {
                        warn!("HLS playlist couldn't be loaded: {e}");
                        held.cancel();
                    }
                });
            self.hls_loads.borrow_mut().insert(id, complete);
            let done = self.hls_done.clone();
            let waker = self.window_waker();
            std::thread::spawn(move || {
                let result = hls::fetch(&url, &headers);
                if let Ok(mut q) = done.lock() {
                    q.push((id, result));
                }
                waker();
            });
            return;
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
        if destination == "Style" {
            info!("Stylesheet request: {url} (page {page})");
        }

        let shields_off = self.shields_off_for(&page);
        let verdict = if shields_off {
            None
        } else {
            self.shields
                .check(&url, &page, &destination, block_ads, block_miners)
        };
        self.dev_request(
            &webview,
            &url,
            net_kind(&destination, false),
            verdict.as_ref().map(|k| match k {
                Blocked::Ad => "ad",
                Blocked::Miner => "miner",
            }),
        );
        if let Some(kind) = verdict {
            {
                let mut stats = self.stats.borrow_mut();
                match kind {
                    Blocked::Ad => stats.blocked_ads += 1,
                    Blocked::Miner => stats.blocked_miners += 1,
                }
            }
            info!("Blocked {destination} {url} (page {page})");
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
            // Small enough for a half-screen window on a 1366×768 laptop,
            // big enough for the toolbar, tabs and panels to stay usable.
            .with_min_inner_size(LogicalSize::new(860.0, 560.0))
            .with_visible(false); // shown once the chrome is ready
                                  // Windows 11: black title bar and a violet hairline border, to match Lumox.
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::{
                Color, CornerPreference, IconExtWindows, WindowAttributesExtWindows,
            };
            // The Lumox icon embedded in lumox.exe (resource 1, see build.rs).
            let icon = winit::window::Icon::from_resource(1, None).ok();
            attributes
                .with_window_icon(icon.clone())
                .with_taskbar_icon(icon)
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

        let mut chrome = Chrome::new(&window, event_loop, page_context.clone());
        {
            let waker = waker.clone();
            chrome.suggest.set_waker(move || {
                UI_WAKE.store(true, std::sync::atomic::Ordering::Relaxed);
                waker.wake()
            });
        }

        // Turn on the newer web-platform features servoshell calls "experimental":
        // many real sites need them to lay out and work properly.
        let mut preferences = servo::Preferences::default();
        for pref in [
            "dom_async_clipboard_enabled",
            "dom_exec_command_enabled",
            "dom_geolocation_enabled",
            "dom_webrtc_enabled",
            "dom_fontface_enabled",
            "dom_indexeddb_enabled",
            "dom_intersection_observer_enabled",
            "dom_notification_enabled",
            "dom_offscreen_canvas_enabled",
            "dom_permissions_enabled",
            "dom_storage_manager_api_enabled",
            "dom_webgl2_enabled",
            "layout_css_backdrop_filter_enabled",
            "layout_css_columns_enabled",
            "layout_css_container_queries_enabled",
            "layout_css_ellipse_corners_enabled",
            "layout_css_font_variations_enabled",
        ] {
            preferences.set_value(pref, servo::PrefValue::Bool(true));
        }
        let servo = ServoBuilder::default()
            .preferences(preferences)
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let mut settings = Settings::load();
        // A profile with a PIN starts locked, unless the window that opened
        // this one handed over the key.
        let lock_file = profile_lock::LockFile::load();
        let lock_seen = lock_file.locked_at;
        let start_locked = lock_file.has_pin()
            && storage::mode() != storage::Mode::Guest
            && match profile_lock::take_handed_key() {
                Some(key) if lock_file.check_key(&key) => {
                    vault::set_profile_key(Some(key));
                    false
                }
                _ => true,
            };
        // Locked: history, bookmarks, tabs and the site lists stay encrypted
        // on disk until the PIN is entered.
        storage::set_locked(start_locked);
        if !start_locked {
            settings.load_private();
            newtab::set_shortcuts(&settings.shortcuts);
        }
        // Signed in where you left off: the profile's saved cookies.
        if settings.cookie_vault && !settings.clear_on_exit && !start_locked {
            let n = cookie_vault::restore(&servo);
            info!("Cookie vault: restored {n} cookies");
        }
        let startup_settings = settings.clone();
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
            controls: RefCell::new(page_controls::PageControls::default()),
            waker: waker.clone(),
            split: Cell::new(None),
            split_ctx: RefCell::new(None),
            smooth_right: Cell::new(false),
            next_ambient: Cell::new(None),
            cosmetic_queue: Rc::new(RefCell::new(Vec::new())),
            closed: RefCell::new(Vec::new()),
            saved_session: RefCell::new(Vec::new()),
            find_result: Rc::new(RefCell::new(None)),
            hello_result: Arc::new(Mutex::new(None)),
            fill_target: RefCell::new(None),
            tab_usage: Rc::new(RefCell::new(HashMap::new())),
            color_shot: Rc::new(RefCell::new(None)),
            scroll_memory: Rc::new(RefCell::new(HashMap::new())),
            restore_scroll: RefCell::new(HashMap::new()),
            pw_queue: Rc::new(RefCell::new(Vec::new())),
            window_focused: Cell::new(true),
            print_shot: Rc::new(RefCell::new(None)),
            content,
            user_scripts: RefCell::new(Vec::new()),
            synced: RefCell::new(None),
            startup_settings,
            restart_offered: RefCell::new(String::new()),
            dev_logs: RefCell::new(HashMap::new()),
            dev_results: Rc::new(RefCell::new(Vec::new())),
            dev_sources: Arc::new(Mutex::new(Vec::new())),
            shortcut_icons: Arc::new(Mutex::new(Vec::new())),
            shortcut_pages: RefCell::new(Vec::new()),
            shortcut_icon_cache: RefCell::new(HashMap::new()),
            shortcut_cmds: RefCell::new(Vec::new()),
            auth_pending: RefCell::new(None),
            hls_loads: RefCell::new(HashMap::new()),
            hls_done: Arc::new(Mutex::new(Vec::new())),
            hls_next: Cell::new(0),
            update_result: Arc::new(Mutex::new(None)),
            update_offer: RefCell::new(None),
            pending_app: RefCell::new(None),
            script_fetch: Arc::new(Mutex::new(Vec::new())),
            cert_cache: RefCell::new(HashMap::new()),
            cert_done: Arc::new(Mutex::new(Vec::new())),
            pending_script: RefCell::new(None),
            toast_queue: Rc::new(RefCell::new(Vec::new())),
            last_screenshot: Rc::new(RefCell::new(None)),
            reader_on: Rc::new(RefCell::new(HashMap::new())),
            zoom_seen: RefCell::new(HashMap::new()),
            cert_errors: RefCell::new(HashMap::new()),
            source_done: Arc::new(Mutex::new(Vec::new())),
            shot_armed: Cell::new(false),
            switch_hold: Cell::new(None),
            prewoken: Cell::new(None),
            geo: Rc::new(geolocation::LumoxGeolocation::new(Box::new({
                let waker = Mutex::new(waker.clone());
                move || {
                    UI_WAKE.store(true, std::sync::atomic::Ordering::Relaxed);
                    if let Ok(w) = waker.lock() {
                        w.wake();
                    }
                }
            }))),
            smooth: RefCell::new(smooth_scroll::SmoothScroll::default()),
            smooth_point: Cell::new(Point2D::zero()),
            lists_pending: Cell::new(false),
            last_metrics: Cell::new(None),
            mem_samples: RefCell::new(std::collections::VecDeque::new()),
            cookie_saved_at: Cell::new(Instant::now()),
            locked: Cell::new(start_locked),
            lock_seen: Cell::new(lock_seen),
            last_input: Cell::new(Instant::now()),
            recovered_key: Cell::new(None),
            deferred_start: RefCell::new(None),
            mem_guard_at: Cell::new(None),
            applied_cpu_cap: Cell::new(None),
            stats: RefCell::new(Stats::default()),
            shields: Shields::new(),
            vault: RefCell::new(if start_locked {
                Vault::locked()
            } else {
                Vault::load()
            }),
            me: RefCell::new(Weak::new()),
            mouse_in_page: Cell::new(Point2D::zero()),
            page_buttons: Cell::new(0),
            page_fullscreen: Cell::new(None),
            hovered_link: RefCell::new(None),
            swallow_left_release: Cell::new(false),
            autoscroll: Cell::new(None),
            background_opened: Cell::new(0),
            mouse_logical: Cell::new(None),
            modifiers: Cell::new(ModifiersState::empty()),
            inner_size: Cell::new(inner_size),
            last_housekeeping: Cell::new(Instant::now()),
            applied_low_priority: Cell::new(false),
        });
        *lumox.me.borrow_mut() = Rc::downgrade(&lumox);
        lumox.sync_extensions(true);
        // Lumox didn't close cleanly last time: bring the tabs back.
        let marker = storage::data_dir().map(|d| d.join("running"));
        let crashed = storage::mode() == storage::Mode::Normal
            && (marker.as_ref().is_some_and(|m| m.exists())
                || RESTORE_SESSION.load(std::sync::atomic::Ordering::Relaxed));
        if let (Some(m), storage::Mode::Normal) = (&marker, storage::mode()) {
            let _ = std::fs::write(m, b"1");
        }
        if start_locked {
            // Locked: the last session is encrypted, so which tabs open is
            // decided once the PIN is entered.
            *lumox.deferred_start.borrow_mut() = Some((start_url.clone(), crashed));
            lumox
                .tabs
                .borrow_mut()
                .push(Tab::frozen(newtab::new_tab_url()));
            lumox.active.set(0);
            let screen = lumox.lock_screen(&lock_file);
            lumox.chrome.borrow_mut().show_lock(screen);
        } else {
            lumox.open_start_tabs(start_url.clone(), crashed);
        }
        if lumox.settings.borrow().check_updates && storage::mode() == storage::Mode::Normal {
            lumox.run(Command::CheckUpdates(false));
        }
        if ASK_PROFILE.swap(false, std::sync::atomic::Ordering::Relaxed) {
            lumox.chrome.borrow_mut().profile_picker = true;
        }

        *self = App::Running(lumox);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: WakerEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
            // Servo asks for frames itself; only Lumox's own threads (PDF pages,
            // suggestions, file dialogs) need the chrome redrawn here.
            if UI_WAKE.swap(false, std::sync::atomic::Ordering::Relaxed) {
                lumox.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        use winit::event_loop::ControlFlow;
        let App::Running(lumox) = self else { return };
        // Freezing, battery and memory checks run even while nothing is redrawn.
        lumox.housekeeping();
        let housekeeping_due = lumox.last_housekeeping.get() + HOUSEKEEPING_INTERVAL;
        match lumox.next_ambient.get() {
            Some(due) if std::time::Instant::now() >= due => {
                lumox.next_ambient.set(None);
                lumox.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Some(due) => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(due.min(housekeeping_due)))
            }
            None => event_loop.set_control_flow(ControlFlow::WaitUntil(housekeeping_due)),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
            lumox.handle_window_event(event_loop, event);
        }
    }
}

/// Fill a sign-in form: `(username, password)`, with a violet ring on each
/// filled field. Fields the user already typed in are left alone. A step
/// that only asks for the username (two-step sign-ins) gets just that.
pub(crate) const AUTOFILL_JS: &str = r#"(function(u,p){
function ring(el){el.style.boxShadow='0 0 0 2px #8b5cf6, 0 0 14px #8b5cf688';}
function setv(el,v){var pr=el.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:el.tagName==='SELECT'?HTMLSelectElement.prototype:HTMLInputElement.prototype;
var d=Object.getOwnPropertyDescriptor(pr,'value');if(d&&d.set)d.set.call(el,v);else el.value=v;}
function put(el,v){setv(el,v);el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));ring(el);}
function shown(el){var r=el.getBoundingClientRect();return r.width>0&&r.height>0;}
var pw=[].slice.call(document.querySelectorAll('input[type=password]')).filter(shown)[0];
var inputs=[].slice.call(document.querySelectorAll('input')).filter(shown);
var user=null;
if(pw){for(var i=inputs.indexOf(pw)-1;i>=0;i--){var t=(inputs[i].type||'text').toLowerCase();
if(t==='text'||t==='email'||t==='tel'){user=inputs[i];break;}}}
else{user=document.querySelector('input[autocomplete~=username],input[type=email],input[name*=user i],input[name*=login i],input[id*=user i],input[id*=email i]');
if(user&&!shown(user))user=null;}
if(user&&!user.value&&u)put(user,u);
if(pw&&!pw.value)put(pw,p);})"#;

/// The page's weight for the tab tooltip: elements, bytes downloaded,
/// scripts, images.
const TAB_USAGE_JS: &str = r#"(function(){var b=0;try{performance.getEntriesByType('resource').forEach(function(e){b+=e.transferSize||e.encodedBodySize||0;});
var n=performance.getEntriesByType('navigation')[0];if(n)b+=n.transferSize||n.encodedBodySize||0;}catch(e){}
return document.getElementsByTagName('*').length+','+Math.round(b)+','+document.scripts.length+','+document.images.length;})()"#;

/// The element zapper: a neon outline follows the pointer; a click hides the
/// element and tells Lumox its selector (kept per site); Esc cancels.
const ZAPPER_JS: &str = r#"(function(){if(window.__lumoxZap)return;window.__lumoxZap=1;
var box=document.createElement('div');box.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;border-radius:8px;border:2px solid #f43f5e;box-shadow:0 0 0 4000px #00000040,0 0 22px #f43f5e;background:#f43f5e22;transition:all .12s ease;left:0;top:0;width:0;height:0';
var tip=document.createElement('div');tip.style.cssText='position:fixed;z-index:2147483647;pointer-events:none;font:600 12px Inter,Segoe UI,sans-serif;color:#fff;background:#18131f;border:1px solid #f43f5e88;border-radius:999px;padding:7px 14px;box-shadow:0 0 16px #f43f5e66';
tip.textContent='Click to hide this element · Esc to cancel';document.documentElement.appendChild(box);document.documentElement.appendChild(tip);var cur=null;
function ok(s){return /^[A-Za-z][\w-]*$/.test(s);}
function sel(el){if(el.id&&ok(el.id))return '#'+el.id;var parts=[];while(el&&el.nodeType===1&&el!==document.body&&el!==document.documentElement&&parts.length<5){var p=el.tagName.toLowerCase();
if(el.id&&ok(el.id)){parts.unshift('#'+el.id);break;}var cls=[].slice.call(el.classList).filter(ok).slice(0,2);if(cls.length)p+='.'+cls.join('.');
var par=el.parentElement;if(par){var same=[].filter.call(par.children,function(c){return c.tagName===el.tagName;});if(same.length>1)p+=':nth-of-type('+(same.indexOf(el)+1)+')';}
parts.unshift(p);el=par;}return parts.join(' > ');}
function move(e){var el=e.target;if(el===box||el===tip)return;cur=el;var r=el.getBoundingClientRect();
box.style.left=r.left+'px';box.style.top=r.top+'px';box.style.width=r.width+'px';box.style.height=r.height+'px';
tip.style.left=Math.min(e.clientX+16,innerWidth-300)+'px';tip.style.top=Math.min(e.clientY+20,innerHeight-40)+'px';}
function stop(){document.removeEventListener('mousemove',move,true);document.removeEventListener('click',click,true);document.removeEventListener('keydown',key,true);box.remove();tip.remove();window.__lumoxZap=0;}
function click(e){e.preventDefault();e.stopPropagation();if(!cur)return;var s=sel(cur);cur.style.setProperty('display','none','important');stop();
new Image().src='https://lumox.internal/zap?host='+encodeURIComponent(location.hostname.replace(/^www\./,''))+'&sel='+encodeURIComponent(s)+'&t='+Date.now();}
function key(e){if(e.key==='Escape'){e.preventDefault();stop();}}
document.addEventListener('mousemove',move,true);document.addEventListener('click',click,true);document.addEventListener('keydown',key,true);})()"#;

/// Payment providers whose card-field frames Lumox may fill.
const PAYMENT_HOSTS: &[&str] = &[
    "stripe.com",
    "braintreegateway.com",
    "braintree-api.com",
    "adyen.com",
    "adyenpayments.com",
    "paypal.com",
    "shopifycs.com",
    "shopify.com",
    "squareup.com",
    "squarecdn.com",
    "checkout.com",
    "recurly.com",
    "chargebee.com",
    "worldpay.com",
    "authorize.net",
    "mollie.com",
    "klarna.com",
    "paddle.com",
    "razorpay.com",
    "2checkout.com",
    "bluesnap.com",
    "globalpay.com",
    "cybersource.com",
];

/// May a card be filled into a frame from `frame_host` on a page at
/// `page_host`? The page's own site (and its subdomains), or a known
/// payment provider.
fn payment_frame_ok(frame_host: &str, page_host: &str) -> bool {
    let under = |host: &str, domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    let site = |h: &str| {
        let parts: Vec<&str> = h.trim_start_matches("www.").split('.').collect();
        parts[parts.len().saturating_sub(2)..].join(".")
    };
    PAYMENT_HOSTS.iter().any(|d| under(frame_host, d)) || site(frame_host) == site(page_host)
}

/// Tells Lumox when an empty card-number field (or a card-name field next to
/// one) gets focus on a checkout page, and where it is.
const CARD_WATCH_JS: &str = r#"(function(){if(window.__lumoxCards)return;window.__lumoxCards=1;
var SEL='[autocomplete=cc-number],[autocomplete=cc-name],[name*=cardnumber i],[name*=card_number i],[name*=ccnumber i],[id*=cardnumber i],[id*=card-number i],[name*=cardholder i]';
document.addEventListener('focusin',function(e){var f=e.target;if(!f||!f.matches||!f.matches(SEL)||f.value)return;window.__lumoxCardField=f;
var r=f.getBoundingClientRect();new Image().src='https://lumox.internal/ccfield?x='+r.left+'&y='+r.top+'&w='+r.width+'&h='+r.height+'&t='+Date.now();},true);})()"#;

/// Fill a checkout form with a card: `(name, number, "MM", "YYYY")`. Handles one
/// expiry field ("MM / YY") or month and year fields/menus. Never the CVC.
pub(crate) const CARD_FILL_JS: &str = r#"(function(n,num,m,y){
function setv(el,v){var pr=el.tagName==='SELECT'?HTMLSelectElement.prototype:HTMLInputElement.prototype;
var d=Object.getOwnPropertyDescriptor(pr,'value');if(d&&d.set)d.set.call(el,v);else el.value=v;}
function put(el,v){if(!el||el.value&&el.tagName!=='SELECT')return;
if(el.tagName==='SELECT'){for(var i=0;i<el.options.length;i++){var o=el.options[i];
if(o.value==v||o.text.trim()==v||parseInt(o.value,10)==parseInt(v,10)||parseInt(o.text,10)==parseInt(v,10)){setv(el,o.value);break;}}}
else setv(el,v);
el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));
el.style.boxShadow='0 0 0 2px #8b5cf6, 0 0 14px #8b5cf688';}
var cf=window.__lumoxCardField,root=(cf&&cf.isConnected&&cf.form)||document;
function q(s){return root.querySelector(s);}
put(q('[autocomplete=cc-name],[name*=cardholder i],[name*=ccname i],[id*=cardholder i],[name*=nameoncard i]'),n);
put(q('[autocomplete=cc-number],[name*=cardnumber i],[name*=card_number i],[name*=card-number i],[name*=ccnumber i],[id*=cardnumber i],[id*=card-number i],[data-fieldtype=encryptedCardNumber]'),num);
var exp=q('[autocomplete=cc-exp],[name*=expiry i]:not([name*=month i]):not([name*=year i]),[name*=exp-date i],[name=expiration],[id*=expiry i],[data-fieldtype=encryptedExpiryDate]');
if(exp&&exp.tagName!=='SELECT'){put(exp,m+' / '+y.slice(-2));}
else{put(q('[autocomplete=cc-exp-month],[name*=month i],[id*=month i]'),m);
var ye=q('[autocomplete=cc-exp-year],[name*=year i],[id*=year i]');
if(ye){var two=ye.maxLength===2||(ye.tagName==='SELECT'&&ye.options.length&&ye.options[ye.options.length-1].text.trim().length===2);put(ye,two?y.slice(-2):y);}}
})"#;

/// Watches the page for empty sign-in fields (also ones added later) and
/// tells Lumox where they are, so it can fill them or offer a login picker.
const AUTOFILL_WATCH_JS: &str = r#"(function(){if(window.__lumoxWatch)return;window.__lumoxWatch=1;var last=null;
function shown(el){var r=el.getBoundingClientRect();return r.width>0&&r.height>0;}
function check(){var f=[].slice.call(document.querySelectorAll('input[type=password]')).filter(shown)[0]||
[].slice.call(document.querySelectorAll('input[autocomplete~=username],input[type=email],input[name*=user i],input[name*=login i]')).filter(shown)[0];
if(!f||f.value||f===last)return;last=f;var r=f.getBoundingClientRect();
new Image().src='https://lumox.internal/pwfield?x='+r.left+'&y='+r.top+'&w='+r.width+'&h='+r.height+'&t='+Date.now();}
var timer=0;new MutationObserver(function(){clearTimeout(timer);timer=setTimeout(check,250);}).observe(document.documentElement,{childList:true,subtree:true,attributes:true,attributeFilter:['style','class','hidden']});
check();})()"#;

/// Find in page: `(query, dir)` highlights every match in neon, moves the
/// current one by `dir` (0 = first) and returns "current/total".
const FIND_JS: &str = r#"(function(q,dir){var st=window.__lumoxFind||(window.__lumoxFind={q:null,m:[],i:-1});
if(st.q!==q){st.m.forEach(function(m){var p=m.parentNode;if(p){p.replaceChild(document.createTextNode(m.textContent),m);p.normalize();}});
st.m=[];st.i=-1;st.q=q;
if(q&&document.body){var w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT,null),nodes=[],n;
while((n=w.nextNode())){var t=n.parentNode&&n.parentNode.nodeName;if(t==='SCRIPT'||t==='STYLE'||t==='NOSCRIPT'||t==='TEXTAREA')continue;nodes.push(n);}
var lq=q.toLowerCase();
nodes.forEach(function(node){var text=node.nodeValue,lt=text.toLowerCase(),idx=lt.indexOf(lq);if(idx<0)return;
var f=document.createDocumentFragment(),last=0;
while(idx>=0){f.appendChild(document.createTextNode(text.slice(last,idx)));var m=document.createElement('mark');m.className='__lumox_find';
m.textContent=text.slice(idx,idx+q.length);f.appendChild(m);st.m.push(m);last=idx+q.length;idx=lt.indexOf(lq,last);}
f.appendChild(document.createTextNode(text.slice(last)));node.parentNode.replaceChild(f,node);});}
if(!document.getElementById('__lumox_find_css')&&document.head){var s=document.createElement('style');s.id='__lumox_find_css';
s.textContent='mark.__lumox_find{background:#8b5cf64d;color:inherit;border-radius:3px;box-shadow:0 0 0 1px #8b5cf699}mark.__lumox_find.cur{background:#22d3ee;color:#000;box-shadow:0 0 14px #22d3ee}';
document.head.appendChild(s);}}
if(st.m.length){if(st.i>=0&&st.m[st.i])st.m[st.i].className='__lumox_find';
st.i=dir===0?0:((st.i+dir)%st.m.length+st.m.length)%st.m.length;var c=st.m[st.i];c.className='__lumox_find cur';c.scrollIntoView({block:'center'});}
return (st.m.length?st.i+1:0)+'/'+st.m.length;})"#;

/// Returns the page's class names and ids, for generic element hiding.
const COLLECT_CLASSES_JS: &str = "(function(){var c={},i={};\
document.querySelectorAll('[class],[id]').forEach(function(e){if(e.id)i[e.id]=1;\
if(typeof e.className==='string')e.className.split(/\\s+/).forEach(function(k){if(k)c[k]=1;});});\
return JSON.stringify({c:Object.keys(c).slice(0,4000),i:Object.keys(i).slice(0,4000)});})()";

/// Add CSS to a page in Lumox's own style element.
fn inject_css(webview: &WebView, css: &str) {
    if css.is_empty() {
        return;
    }
    let text = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".into());
    let script = format!(
        "(function(css){{var s=document.getElementById('__lumox_hide');\
if(!s){{s=document.createElement('style');s.id='__lumox_hide';\
(document.head||document.documentElement).appendChild(s);}}s.textContent+=css;}})({text})"
    );
    webview.evaluate_javascript(script, |_| {});
}

/// Set by Lumox's own background work that needs the chrome redrawn.
static UI_WAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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

/// A shortcut's site, for matching icons: lower-case host without "www.".
fn shortcut_host(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
        })
        .unwrap_or_default()
}

/// Set by the updater thread once the installer is running: close Lumox.
static UPDATE_EXIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hand a link for another app (mailto:, steam:…) to Windows.
fn open_with_windows(url: &str) {
    #[cfg(windows)]
    {
        // `explorer <url>` opens the registered app without a console window.
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
    #[cfg(not(windows))]
    let _ = url;
}

/// Save RGBA pixels as a PNG in Pictures\Lumox Screenshots.
fn save_screenshot(pixels: &[u8], width: u32, height: u32) -> Result<std::path::PathBuf, String> {
    let base = std::env::var_os("USERPROFILE")
        .map(|p| std::path::PathBuf::from(p).join("Pictures"))
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let folder = base.join("Lumox Screenshots");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let t = history::local_time(secs);
    let mut path = folder.join(format!(
        "Lumox {:04}-{:02}-{:02} {:02}.{:02}.{:02}.png",
        t.year,
        t.month,
        t.day_of_month,
        t.hour,
        t.minute,
        secs % 60
    ));
    let mut n = 2;
    while path.exists() {
        path.set_file_name(format!(
            "Lumox {:04}-{:02}-{:02} {:02}.{:02}.{:02} ({n}).png",
            t.year,
            t.month,
            t.day_of_month,
            t.hour,
            t.minute,
            secs % 60
        ));
        n += 1;
    }
    let image = image::RgbaImage::from_raw(width, height, pixels.to_vec())
        .ok_or_else(|| "The capture was empty".to_string())?;
    image
        .save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(path)
}
