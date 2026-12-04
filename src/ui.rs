//! Lumox browser chrome: the tab strip and toolbar, drawn with egui on top of
//! the same OpenGL context Servo renders into.
//!
//! The rendering approach (Servo draws into an offscreen framebuffer, egui draws
//! the chrome and blits that framebuffer into the space left over) follows
//! Servo's own servoshell (ports/servoshell/desktop/gui.rs, MPL-2.0).

use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, LayerId, Modifiers, PaintCallback,
    Panel, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use egui_glow::{CallbackFn, EguiGlow};
use egui_winit::EventResponse;
use euclid::{Point2D, Rect as ERect, Size2D};

use crate::app_menu::AppMenu;
use crate::bookmarks::Bookmarks;
use crate::bookmarks_page::BookmarksPage;
use crate::download_page::DownloadPage;
use crate::downloads::Downloads;
use crate::extensions_page::{ExtensionsAction, ExtensionsPage};
use crate::history::History;
use crate::history_window::HistoryWindow;
use crate::pages::PageKind;
use crate::passwords::PasswordManager;
use crate::popovers::{Popover, Popovers, SiteSummary};
use crate::settings::{Settings, Stats};
use crate::settings_page::{SettingsAction, SettingsPage};
use crate::sidebar::{Panel as SidePanel, Shortcut, Sidebar};
use crate::vault::Vault;
use crate::welcome::Welcome;
use servo::{LoadStatus, OffscreenRenderingContext, RenderingContext, WebView};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

// ── Lumox palette ────────────────────────────────────────────────────────────
pub(crate) const BG: Color32 = Color32::from_rgb(0, 0, 0);
pub(crate) const SURFACE: Color32 = Color32::from_rgb(13, 13, 18);
pub(crate) const SURFACE_HOVER: Color32 = Color32::from_rgb(20, 20, 26);
pub(crate) const TEXT: Color32 = Color32::from_rgb(244, 244, 245);
pub(crate) const TEXT_DIM: Color32 = Color32::from_rgb(139, 139, 149);
pub(crate) const EDGE: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
/// The spectrum used for beams and glows: cyan → violet → pink → cyan.
pub(crate) const SPECTRUM: [Color32; 4] = [
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(34, 211, 238),
];

/// Things the user asked for in the chrome. Applied by the app after drawing,
/// so the UI never has to hold a mutable borrow of the tab list.
pub enum Command {
    NewTab,
    CloseTab(usize),
    ActivateTab(usize),
    Back,
    Forward,
    Reload,
    Go(String),
    /// Unload a background tab to free memory (it reloads when activated).
    FreezeTab(usize),
    /// Show the password manager window.
    OpenPasswords,
    /// Show the history window.
    OpenHistory,
    /// Open this address in a new tab.
    OpenUrl(String),
    /// Show one of the full pages (Bookmarks, Extensions, Settings).
    OpenPage(PageKind),
    /// Star: bookmark the current page, or remove it.
    ToggleBookmark,
    /// Padlock: show what the site has stored.
    OpenSiteInfo,
    /// Clear cookies and storage for this site (Servo's site name).
    ClearSite(String),
    /// Save everything and quit.
    Exit,
    /// Cleaner: clear the chosen kinds of browsing data.
    Clean {
        cache: bool,
        cookies: bool,
        site_storage: bool,
        history: bool,
        /// Finished and failed entries in the download list (files stay).
        downloads: bool,
    },
    /// Reload a frozen background tab without switching to it.
    WakeTab(usize),
    /// Open Settings at a section ("Built-in extensions", …).
    OpenSettings(&'static str),
    /// Close the password manager and any full page.
    CloseOverlays,
    /// Remember a permission answer: site, feature, allowed.
    RememberPermission(String, String, bool),
    /// Answer to the HTTP sign-in dialog.
    AuthAnswer(crate::auth::AuthOutcome),
    /// Bring the tab with this key to the front (from a site notification).
    FocusTabKey(u64),
    /// Close the tab with this key (the page called window.close()).
    CloseTabKey(u64),
    /// Read the site's certificate again (the viewer's "Try again").
    RetryCertificate,
    /// Install the user script offered on a toast.
    InstallPendingScript,
    /// The pointer rests on this frozen tab: start loading it in the background.
    PrewakeTab(u64),
    /// Reopen this recently closed address (tab dropdown).
    ReopenUrl(String),
    /// Open or close the tab dropdown and its search (Ctrl+Shift+A).
    ToggleTabSearch,
    /// Look for a new release (true: the user asked, so say if there's none).
    CheckUpdates(bool),
    /// Download and run the release the update toast offered.
    InstallUpdate,
    /// Open the app-link (mailto:, steam:…) the toast asked about.
    OpenPendingApp,
    /// Reader mode on/off for the current page.
    ToggleReader,
    /// Open the current page's source in a new tab.
    ViewSource,
    /// Capture the page: false = what's visible, true = drag to choose an area.
    Screenshot(bool),
    /// Show the last screenshot in Explorer.
    ShowScreenshot,
    /// Back to the default zoom for this site.
    ResetZoom,
    /// Forget a site's answer so it asks again.
    ForgetPermission(String, String),
    /// Download this address.
    Download(String),
    /// Open this address in split view beside the current tab.
    SplitWithUrl(String),
    /// Print preview for the current page.
    OpenPrint,
    NewTabAt(usize),
    ReloadTab(usize),
    DuplicateTab(usize),
    SplitTab(usize),
    CloseOthers(usize),
    CloseRight(usize),
    /// Open a new window: "private", "guest", "main", or "" (this profile).
    NewWindow(String),
    /// Open a window of this profile (its folder name; "" = the main profile).
    OpenProfile(String),
    /// Print a file (a PDF) with the system's PDF app.
    PrintFile(String),
    SplitRatio(f32),
    CloseSplit,
    /// Split the active tab with its neighbour (or a new tab), or leave split view.
    ToggleSplit,
    /// Move a tab from one index to another (drag to reorder).
    MoveTab(usize, usize),
    TogglePin(usize),
    /// Bring every tab from this tab's site next to it.
    GroupSite(usize),
    /// Reopen the last closed tab (Ctrl+Shift+T).
    ReopenClosed,
    /// Fill the saved login with this username into the page.
    FillLogin(String),
    /// Card picker: confirm with Windows Hello, then fill card `n`.
    CardHello(usize),
    /// Card picker: check the PIN, then fill card `n`.
    CardPin(usize, String),
    /// Card picker: save a new PIN, then fill card `n`.
    CardSetPin(usize, String),
    /// Save (or update) a login from a sign-in form: site, username, password.
    SavePassword(String, String, String),
    /// Save a card from a checkout form.
    SaveCard(crate::vault::Card),
    /// Clear the profile's cookies and its cookie vault.
    SignOutEverywhere,
    /// Lock this profile (Ctrl+Shift+L, the ⋮ menu, Settings); without a
    /// PIN, open Settings to set one.
    LockProfile,
    /// The lock screen's answer (PIN, recovery, code, new PIN, other profile).
    LockAnswer(crate::lock_screen::LockOut),
    /// The profile key changed (PIN on or off): save both vaults again.
    ResealVaults,
    /// Find in page.
    OpenFind,
    /// (query, direction: 0 = new search from the top, 1 = next, -1 = previous).
    FindNext(String, i32),
    CloseFind,
    /// Command palette (Ctrl+K).
    OpenPalette,
    FreezeAll,
    ToggleDark,
    /// Element zapper: pick an element on the page to hide.
    Zap,
    /// Neon eyedropper.
    PickColor,
    /// Remember a picked colour (#rrggbb).
    RememberColor(String),
    SwitchSpace(usize),
    NewSpace(String),
    DeleteSpace(usize),
    MoveTabToSpace(usize, usize),
    SaveSnapshot(String),
    RestoreSnapshot(usize),
    DeleteSnapshot(usize),
    /// Read a tab's page weight for its tooltip.
    TabUsage(u64),
    /// Split view: send keys and toolbar actions to the right (true) or left pane.
    FocusPane(bool),
    /// Restart Lumox (a setting that applies from the next start), tabs and all.
    Restart,
    /// Something the DevTools panel needs done in the page.
    Dev(crate::devtools::DevAction),
    /// Reload every open page (a built-in extension was turned off).
    ReloadAllTabs,
}

/// Snapshot of one tab for drawing.
pub struct TabInfo {
    pub title: String,
    pub loading: bool,
    /// Unloaded by the tab freezer.
    pub frozen: bool,
    /// The site's host, for the letter tile when there's no favicon.
    pub host: Option<String>,
    /// Key of this tab's favicon texture (see `Chrome::set_favicon`).
    pub key: u64,
    pub pinned: bool,
    /// Which space the tab belongs to, and whether that's the space on screen.
    pub space: usize,
    pub visible: bool,
    /// Page weight readings for the tab tooltip (see Command::TabUsage).
    pub usage: Option<TabUsage>,
    /// Showing in split view's other pane.
    pub split: bool,
    /// The page's address (for tab search) and seconds since it was last used.
    pub url: String,
    pub idle_secs: u64,
}

/// What the tab tooltip shows about a tab's page. Servo runs every tab in one
/// process, so these are the page's own numbers, not a per-tab RAM figure.
#[derive(Clone, Copy, Default)]
pub struct TabUsage {
    pub elements: u64,
    pub bytes: u64,
    pub scripts: u64,
    pub images: u64,
}

/// Colours a space can wear.
pub const SPACE_COLORS: [Color32; 6] = [
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(59, 130, 246),
];

thread_local! {
    /// The spaces' names, for menus drawn without the settings at hand.
    static SPACE_NAMES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn space_names() -> Vec<String> {
    SPACE_NAMES.with(|s| s.borrow().clone())
}

pub(crate) fn set_space_names(names: Vec<String>) {
    SPACE_NAMES.with(|s| *s.borrow_mut() = names);
}

pub(crate) fn space_color(i: u8) -> Color32 {
    SPACE_COLORS[i as usize % SPACE_COLORS.len()]
}

pub struct Chrome {
    rendering_context: Rc<OffscreenRenderingContext>,
    egui: EguiGlow,
    /// Height of the chrome in logical pixels (where the web page starts).
    toolbar_height: f32,
    location: String,
    location_dirty: bool,
    focus_location_next_frame: bool,
    sidebar: Sidebar,
    passwords: PasswordManager,
    history_window: HistoryWindow,
    /// Bookmarks, Extensions or Settings, when one is showing over the page.
    page: Option<PageKind>,
    bookmarks_page: BookmarksPage,
    extensions_page: ExtensionsPage,
    settings_page: SettingsPage,
    download_page: DownloadPage,
    /// Under the toolbar's download button, for the downloads popover.
    downloads_anchor: Pos2,
    welcome: Welcome,
    /// The welcome is showing (first run, or reopened from Settings).
    welcome_open: bool,
    popovers: Popovers,
    app_menu: AppMenu,
    /// Favicon textures by tab key.
    favicons: std::collections::HashMap<u64, egui::TextureHandle>,
    /// Initial shown in the profile button.
    profile_initial: String,
    /// Where popovers hang from: under the padlock and under the star.
    lock_anchor: Pos2,
    star_anchor: Pos2,
    /// Where the web page is drawn, in logical pixels.
    content_rect: Rect,
    /// The whole window in logical pixels, when it can be resized from its edges.
    window_screen: Rect,
    /// A page dropdown, dialog, menu or permission prompt is showing.
    page_control_open: bool,
    vtab_search: String,
    /// Left and right pane while split view is on (logical px).
    split_rects: Option<(Rect, Rect)>,
    print: Option<crate::print::PrintPreview>,
    pdf: Option<crate::pdf_viewer::PdfViewer>,
    /// The suggestion dropdown (address bar or new-tab search box).
    pub suggest: crate::suggest::Suggest,
    /// The new-tab search box sent an event: (event, text, box in page px).
    page_suggest: Vec<(String, String, Rect)>,
    /// Find in page (Ctrl+F): open, text, the page's "3/12", where the bar is.
    find_open: bool,
    find_text: String,
    find_result: String,
    find_rect: Rect,
    find_focus: bool,
    /// Several saved logins for this site: (usernames, field in page coords).
    login_picker: Option<(Vec<String>, Rect)>,
    login_picker_rect: Rect,
    card_picker: Option<crate::wallet::CardPicker>,
    palette: Option<crate::palette::Palette>,
    eyedropper: Option<crate::eyedropper::Eyedropper>,
    /// The space on screen (set by the app each frame).
    active_space: usize,
    /// A page went fullscreen (video, game): only the page is drawn, over the
    /// whole screen, with no tabs, toolbar or sidebar.
    page_fullscreen: bool,
    /// Middle-click autoscroll: where it started (logical px), while it's on.
    autoscroll: Option<Pos2>,
    /// The floating neon toast (restart / reload notices), and where it is.
    toast: Option<crate::toast::Toast>,
    toast_rect: Rect,
    /// The HTTP sign-in dialog, while a page waits for credentials.
    pub auth: Option<crate::auth::AuthPrompt>,
    /// "When Lumox starts: Ask me": the profile picker over the first window.
    pub profile_picker: bool,
    /// The profile is locked: only the lock screen is drawn.
    pub lock: Option<crate::lock_screen::LockScreen>,
    /// Address bar extras for the active page: reader mode on, and its zoom
    /// when it differs from the default.
    pub reader_active: bool,
    pub zoom_badge: Option<u32>,
    /// The active page is the certificate-error page: red, open padlock.
    pub cert_error: bool,
    /// The tab dropdown (tabs that don't fit, search, recently closed).
    pub tab_search: crate::tabs::TabSearch,
    /// Right after a tab switch: don't paint the new tab yet, keep showing
    /// the last frame until the new one is ready (avoids a white flash).
    pub hold_page_frame: bool,
    /// The tab-switch veil (fade, or fade with the spinning logo).
    tab_transition: Option<crate::transition::TabTransition>,
    /// F12: Elements, Console, Sources, Network, Privacy & Security.
    pub devtools: crate::devtools::DevTools,
}

/// The second pane of split view, for drawing.
pub struct SplitView {
    pub webview: WebView,
    pub context: Rc<OffscreenRenderingContext>,
    pub ratio: f32,
    pub focus_right: bool,
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.rendering_context.make_current();
        self.egui.destroy();
    }
}

impl Chrome {
    pub fn new(
        window: &Window,
        event_loop: &ActiveEventLoop,
        rendering_context: Rc<OffscreenRenderingContext>,
    ) -> Self {
        rendering_context
            .make_current()
            .expect("Could not make RenderingContext current");
        crate::neon::init(&rendering_context.glow_gl_api());
        let egui = EguiGlow::new(
            event_loop,
            rendering_context.glow_gl_api(),
            None,
            None,
            false,
        );

        egui.egui_ctx.options_mut(|options| {
            options.zoom_with_keyboard = false;
            options.fallback_theme = egui::Theme::Dark;
        });
        egui.egui_ctx.set_visuals(lumox_visuals());
        egui.egui_ctx.set_fonts(lumox_fonts());
        window.set_visible(true);

        Self {
            rendering_context,
            egui,
            toolbar_height: 0.0,
            location: String::new(),
            location_dirty: false,
            focus_location_next_frame: false,
            sidebar: Sidebar::default(),
            passwords: PasswordManager::default(),
            history_window: HistoryWindow::default(),
            page: None,
            bookmarks_page: BookmarksPage::default(),
            extensions_page: ExtensionsPage::default(),
            settings_page: SettingsPage::default(),
            download_page: DownloadPage::default(),
            downloads_anchor: Pos2::ZERO,
            welcome: Welcome::default(),
            welcome_open: false,
            popovers: Popovers::default(),
            app_menu: AppMenu::default(),
            favicons: Default::default(),
            profile_initial: std::env::var("USERNAME")
                .ok()
                .and_then(|n| n.chars().next())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "L".into()),
            lock_anchor: Pos2::ZERO,
            star_anchor: Pos2::ZERO,
            content_rect: Rect::NOTHING,
            window_screen: Rect::NOTHING,
            page_control_open: false,
            vtab_search: String::new(),
            split_rects: None,
            print: None,
            pdf: None,
            suggest: Default::default(),
            page_suggest: Vec::new(),
            find_open: false,
            find_text: String::new(),
            find_result: String::new(),
            find_rect: Rect::NOTHING,
            find_focus: false,
            login_picker: None,
            login_picker_rect: Rect::NOTHING,
            card_picker: None,
            palette: None,
            eyedropper: None,
            active_space: 0,
            page_fullscreen: false,
            autoscroll: None,
            toast: None,
            toast_rect: Rect::NOTHING,
            auth: None,
            profile_picker: false,
            lock: None,
            reader_active: false,
            zoom_badge: None,
            cert_error: false,
            tab_search: crate::tabs::TabSearch::default(),
            hold_page_frame: false,
            tab_transition: None,
            devtools: Default::default(),
        }
    }

    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> EventResponse {
        self.egui.on_window_event(window, event)
    }

    /// Reload from a shortcut: give the reload button its spin.
    pub fn kick_reload(&self) {
        let ctx = &self.egui.egui_ctx;
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(Id::new("lumox_reload_kick"), now));
    }

    /// Float a toast up (replacing one that's showing).
    pub fn show_toast(&mut self, toast: crate::toast::Toast) {
        self.toast = Some(toast);
    }

    /// Slide away a toast offering this action (its reason went away).
    pub fn dismiss_toast(&mut self, action: crate::toast::ToastAction) {
        let now = self.time();
        if let Some(t) = self.toast.as_mut().filter(|t| t.action == action) {
            t.leave(now);
        }
    }

    /// Middle-click autoscroll started (at this point) or ended.
    pub fn set_autoscroll(&mut self, at: Option<Pos2>) {
        self.autoscroll = at;
    }

    /// A page entered or left fullscreen.
    pub fn set_page_fullscreen(&mut self, on: bool) {
        self.page_fullscreen = on;
        if on {
            self.surrender_focus();
            self.close_floating();
        }
    }

    pub fn has_keyboard_focus(&self) -> bool {
        if self.page_fullscreen {
            return false;
        }
        self.egui.egui_ctx.memory(|m| m.focused().is_some())
            || self.passwords.is_open()
            || self.history_window.is_open()
            || self.page.is_some()
            || self.print.is_some()
            || self.pdf.is_some()
            || self.welcome_open
            || self.app_menu.is_open()
            || self.popovers.is_open()
            || self.card_picker.is_some()
            || self.palette.is_some()
            || self.eyedropper.is_some()
            || self.tab_search.open
    }

    pub fn surrender_focus(&self) {
        self.egui.egui_ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// A tab switch started: fade the page into the veil (see transition.rs).
    pub fn begin_tab_transition(&mut self) {
        let now = self.time();
        crate::transition::begin(&mut self.tab_transition, now);
    }

    pub fn focus_location(&mut self) {
        self.focus_location_next_frame = true;
    }

    /// Is this point (logical px) on Lumox's UI rather than on the web page?
    pub fn is_chrome_at(&self, x: f32, y: f32) -> bool {
        if self.page_fullscreen {
            return false;
        }
        let p = pos2(x, y);
        self.toast_rect.contains(p)
            || self.tab_search.rect.contains(p)
            || self.passwords.is_open()
            || self.print.is_some()
            || self.pdf.is_some()
            || self.page_control_open
            || self.welcome_open
            || self.page.is_some()
            || self.popovers.rect().is_some_and(|r| r.contains(p))
            || self.suggest.rect().is_some_and(|r| r.contains(p))
            || self.find_rect.contains(p)
            || self.login_picker_rect.contains(p)
            || self
                .card_picker
                .as_ref()
                .is_some_and(|c| c.rect.contains(p))
            || self.palette.is_some()
            || self.eyedropper.is_some()
            || self
                .egui
                .egui_ctx
                .data(|d| d.get_temp::<Rect>(Id::new("lumox_popup_rect")))
                .is_some_and(|r| r.expand(8.0).contains(p))
            || self.app_menu.rect().is_some_and(|r| r.contains(p))
            || (self.window_screen.is_positive() && resize_edge(self.window_screen, p).is_some())
            || self.history_window.is_open()
            || !self.content_rect.contains(p)
            || self.sidebar.covers(p)
            || self.split_rects.is_some_and(|(l, r)| {
                self.content_rect.contains(p) && !l.contains(p) && !r.contains(p)
            })
    }

    pub fn open_passwords(&mut self) {
        self.history_window.close();
        self.page = None;
        self.popovers.close();
        self.app_menu.close();
        self.sidebar.close_panel();
        self.passwords.open();
    }

    pub fn open_history(&mut self) {
        self.open_page(PageKind::History);
    }

    /// Show one full page; only one is open at a time.
    pub fn open_page(&mut self, kind: PageKind) {
        self.passwords.close();
        self.popovers.close();
        self.app_menu.close();
        self.sidebar.close_panel();
        if kind == PageKind::History {
            self.page = None;
            self.history_window.open();
            return;
        }
        self.history_window.close();
        if kind == PageKind::Bookmarks && self.page != Some(kind) {
            self.bookmarks_page.on_open();
        }
        self.page = Some(kind);
    }

    pub fn open_settings_section(&mut self, section: &str) {
        self.settings_page.open_section(section);
        self.open_page(PageKind::Settings);
    }

    pub fn open_print(&mut self, title: String, url: String) {
        self.close_overlays();
        self.print = Some(crate::print::PrintPreview::new(title, url));
    }

    pub fn set_print_image(&mut self, image: image::RgbaImage) {
        if let Some(p) = &mut self.print {
            p.set_image(image);
        }
    }

    /// A sign-in form was sent: offer to save (or update) its password.
    /// "Save card?" after a checkout form was sent.
    pub fn offer_card_save(&mut self, card: crate::vault::Card, time: f64) {
        let anchor = pos2(self.star_anchor.x - 340.0, self.star_anchor.y);
        self.popovers.open(Popover::SaveCard(card), anchor, time);
    }

    pub fn offer_password(
        &mut self,
        site: String,
        username: String,
        password: String,
        update: bool,
        time: f64,
    ) {
        let anchor = pos2(self.star_anchor.x - 340.0, self.star_anchor.y);
        self.popovers.open(
            Popover::SavePassword {
                site,
                username,
                password,
                update,
            },
            anchor,
            time,
        );
    }

    /// Ctrl+K.
    pub fn open_palette(&mut self) {
        self.palette = if self.palette.is_some() {
            None
        } else {
            Some(crate::palette::Palette::new(""))
        };
    }

    /// A screenshot of the page arrived: start the eyedropper over it.
    pub fn open_eyedropper(&mut self, width: usize, height: usize, rgba: Vec<u8>) {
        self.eyedropper = Some(crate::eyedropper::Eyedropper::new(width, height, rgba));
    }

    pub fn set_active_space(&mut self, space: usize) {
        self.active_space = space;
    }

    /// A checkout form's card field: offer the saved cards.
    pub fn offer_cards(
        &mut self,
        faces: Vec<(usize, crate::wallet::CardFace)>,
        field: Rect,
        has_pin: bool,
    ) {
        if self.card_picker.as_ref().is_some_and(|p| p.field == field) {
            return;
        }
        self.card_picker = Some(crate::wallet::CardPicker::new(faces, field, has_pin));
    }

    pub fn card_need_pin(&mut self, message: Option<String>) {
        if let Some(p) = self.card_picker.as_mut() {
            p.need_pin(message);
        }
    }

    pub fn card_pin_wrong(&mut self) {
        if let Some(p) = self.card_picker.as_mut() {
            p.pin_wrong();
        }
    }

    pub fn close_cards(&mut self) {
        self.card_picker = None;
    }

    /// The page has an empty sign-in field and several saved logins.
    pub fn offer_logins(&mut self, users: Vec<String>, field: Rect) {
        self.login_picker = Some((users, field));
    }

    /// Ctrl+F: show the find bar (or focus it again).
    pub fn open_find(&mut self) {
        self.find_open = true;
        self.find_focus = true;
    }

    pub fn set_find_result(&mut self, result: String) {
        self.find_result = result;
    }

    /// An event from the new-tab page's search box (see `newtab::SUGGEST_JS`).
    pub fn page_suggest_event(&mut self, ev: &str, text: &str, rect: Rect) {
        self.page_suggest
            .push((ev.to_string(), text.to_string(), rect));
    }

    pub fn open_pdf(&mut self, viewer: crate::pdf_viewer::PdfViewer) {
        self.close_overlays();
        self.pdf = Some(viewer);
    }

    pub fn close_overlays(&mut self) {
        self.passwords.close();
        self.close_pages();
    }

    pub fn close_pages(&mut self) {
        self.page = None;
        self.history_window.close();
    }

    pub fn show_site_info(&mut self, summary: SiteSummary, time: f64) {
        let anchor = pos2(self.lock_anchor.x - 18.0, self.lock_anchor.y);
        self.popovers.open(Popover::SiteInfo(summary), anchor, time);
    }

    pub fn update_site_info(&mut self, summary: SiteSummary) {
        self.popovers.update_site(summary);
    }

    pub fn show_bookmark_added(&mut self, url: String, title: String, time: f64) {
        let anchor = pos2(self.star_anchor.x - 320.0, self.star_anchor.y);
        self.popovers
            .open(Popover::Bookmark { url, title }, anchor, time);
    }

    /// A tab's page sent a new favicon (or `None`: it navigated, forget the old one).
    pub fn set_favicon(&mut self, key: u64, image: Option<egui::ColorImage>) {
        match image {
            Some(image) => {
                let texture = self.egui.egui_ctx.load_texture(
                    format!("lumox-favicon-{key}"),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.favicons.insert(key, texture);
            }
            None => {
                self.favicons.remove(&key);
            }
        }
    }

    /// A download just started: show the downloads popover under its button.
    pub fn show_downloads_popover(&mut self, time: f64) {
        let a = self.downloads_anchor;
        if a != Pos2::ZERO {
            self.popovers
                .open(Popover::Downloads, pos2(a.x - 340.0, a.y), time);
        }
    }

    pub fn close_popover(&mut self) {
        self.popovers.close();
    }

    /// Lock: close everything that shows the profile, then the lock screen.
    pub fn show_lock(&mut self, screen: crate::lock_screen::LockScreen) {
        self.close_overlays();
        self.app_menu.close();
        self.find_open = false;
        self.palette = None;
        self.eyedropper = None;
        self.login_picker = None;
        self.card_picker = None;
        self.auth = None;
        self.print = None;
        self.profile_picker = false;
        self.page_fullscreen = false;
        self.settings_page.forget_secrets();
        self.lock = Some(screen);
    }

    /// Settings › You and sync, with the "Set a PIN" dialog open.
    pub fn open_pin_setup(&mut self) {
        self.page = Some(PageKind::Settings);
        self.settings_page.open_section("You and sync");
        self.settings_page.start_pin_setup();
    }

    pub fn time(&self) -> f64 {
        self.egui.egui_ctx.input(|i| i.time)
    }

    /// The pointer, relative to the web page's top-left (logical px).
    pub fn pointer_in_page(&self) -> Option<(f32, f32)> {
        let p = self.egui.egui_ctx.input(|i| i.pointer.latest_pos())?;
        Some((p.x - self.content_rect.min.x, p.y - self.content_rect.min.y))
    }

    /// Top-left corner of the web page, in logical px.
    pub fn content_origin(&self) -> (f32, f32) {
        (self.content_rect.min.x, self.content_rect.min.y)
    }

    /// In split view: which pane is under this point (true = right) and its top-left.
    pub fn pane_at(&self, x: f32, y: f32) -> Option<(bool, (f32, f32))> {
        let (l, r) = self.split_rects?;
        let p = pos2(x, y);
        if r.contains(p) {
            Some((true, (r.min.x, r.min.y)))
        } else if l.contains(p) {
            Some((false, (l.min.x, l.min.y)))
        } else {
            None
        }
    }

    pub fn close_sidebar_panel(&mut self) {
        self.sidebar.close_panel();
    }

    /// A click landed in the web page: close everything that floats over it
    /// (popovers, the ⋮ menu, suggestions, the sidebar panel).
    pub fn close_floating(&mut self) {
        self.sidebar.close_panel();
        self.popovers.close();
        self.app_menu.close();
        self.suggest.close();
        self.login_picker = None;
        self.card_picker = None;
        let now = self.time();
        self.tab_search.close(now);
    }

    /// A press at this point (logical px): if it's on the page rather than on
    /// anything floating over it, close what floats. Returns true if it did.
    pub fn press_outside_floating(&mut self, x: f32, y: f32, on_page: bool) -> bool {
        let p = pos2(x, y);
        if !self.content_rect.contains(p) {
            return false; // tab strip, toolbar, window edges
        }
        let popup = self
            .egui
            .egui_ctx
            .data(|d| d.get_temp::<Rect>(Id::new("lumox_popup_rect")))
            .is_some_and(|r| r.expand(8.0).contains(p));
        let on_floating = popup
            || self.tab_search.rect.contains(p)
            || self.popovers.rect().is_some_and(|r| r.contains(p))
            || self.suggest.rect().is_some_and(|r| r.contains(p))
            || self.app_menu.rect().is_some_and(|r| r.contains(p))
            || self.find_rect.contains(p)
            || self.login_picker_rect.contains(p)
            || self
                .card_picker
                .as_ref()
                .is_some_and(|c| c.rect.contains(p))
            || self.sidebar.covers(p);
        if on_floating {
            return false;
        }
        self.close_floating();
        // egui's own right-click menus never see presses that went to the page.
        // (Over Lumox's own UI egui sees the press and handles its popups itself.)
        if on_page {
            egui::Popup::close_all(&self.egui.egui_ctx);
        }
        true
    }

    pub fn wants_repaint(&self) -> bool {
        self.egui.egui_ctx.has_requested_repaint()
    }

    /// Keep the address bar in sync with the page, unless the user is typing in it.
    pub fn set_location(&mut self, url: &str) {
        if !self.location_dirty {
            self.location = url.to_string();
        }
    }

    /// Page fullscreen: the active page over the whole window, nothing else.
    fn update_fullscreen(&mut self, window: &Window, active_webview: Option<&WebView>) {
        let hold = self.hold_page_frame;
        let size = window.inner_size();
        let scale = window.scale_factor() as f32;
        let full = Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(size.width as f32 / scale, size.height as f32 / scale),
        );
        let rendering_context = self.rendering_context.clone();
        self.egui.run(window, |ctx| {
            let ppp = ctx.pixels_per_point();
            ctx.layer_painter(LayerId::background()).rect_filled(
                full,
                CornerRadius::ZERO,
                Color32::BLACK,
            );
            if let Some(webview) = active_webview {
                let (w, h) = (full.width() * ppp, full.height() * ppp);
                let current = webview.size();
                if (w - current.width).abs() > 0.5 || (h - current.height).abs() > 0.5 {
                    webview.resize(winit::dpi::PhysicalSize::new(
                        w.max(1.0) as u32,
                        h.max(1.0) as u32,
                    ));
                }
                if !hold {
                    webview.paint();
                }
            }
            if let Some(render_to_parent) = rendering_context.render_to_parent_callback() {
                ctx.layer_painter(LayerId::background()).add(PaintCallback {
                    rect: full,
                    callback: Arc::new(CallbackFn::new(move |info, painter| {
                        let clip = info.viewport_in_pixels();
                        let rect_in_parent = ERect::new(
                            Point2D::new(clip.left_px, clip.from_bottom_px),
                            Size2D::new(clip.width_px, clip.height_px),
                        );
                        render_to_parent(painter.gl(), rect_in_parent)
                    })),
                });
            }
        });
        self.content_rect = full;
        self.split_rects = None;
    }

    /// The profile is locked: the lock screen over the whole window, with
    /// the window's own buttons (and dragging) along the top.
    fn update_locked(&mut self, window: &Window) -> Vec<Command> {
        let mut commands = Vec::new();
        let size = window.inner_size();
        let scale = window.scale_factor() as f32;
        let full = Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(size.width as f32 / scale, size.height as f32 / scale),
        );
        let Self { egui, lock, .. } = self;
        let Some(screen) = lock.as_mut() else {
            return commands;
        };
        egui.run(window, |ctx| {
            if let Some(out) = screen.show(ctx, full) {
                commands.push(Command::LockAnswer(out));
            }
            egui::Area::new(Id::new("lumox_lock_window"))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(44.0);
                        ui.add_space(6.0);
                        // The Lumox logo and name, like the mockup's top bar.
                        lumox_logo(ui);
                        ui.label(
                            egui::RichText::new("Lumox")
                                .size(12.5)
                                .color(Color32::from_rgb(161, 161, 170)),
                        );
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        let controls_w = 3.0 * 36.0 + 2.0 * 4.0 + 12.0;
                        let free = (full.width() - ui.cursor().left() - controls_w).max(0.0);
                        let (_, drag) =
                            ui.allocate_exact_size(vec2(free, 44.0), Sense::click_and_drag());
                        if drag.double_clicked() {
                            window.set_maximized(!window.is_maximized());
                        } else if drag.drag_started() {
                            let _ = window.drag_window();
                        }
                        if window_button(ui, 0, "Minimize").clicked() {
                            window.set_minimized(true);
                        }
                        let max_label = if window.is_maximized() {
                            "Restore"
                        } else {
                            "Maximize"
                        };
                        if window_button(ui, if window.is_maximized() { 2 } else { 1 }, max_label)
                            .clicked()
                        {
                            window.set_maximized(!window.is_maximized());
                        }
                        if window_button(ui, 3, "Close").clicked() {
                            commands.push(Command::Exit);
                        }
                    });
                });
        });
        self.content_rect = Rect::NOTHING;
        self.split_rects = None;
        commands
    }

    /// Lay out the chrome, size and paint the active web view, and collect commands.
    pub fn update(
        &mut self,
        window: &Window,
        tabs: &[TabInfo],
        active: usize,
        active_webview: Option<&WebView>,
        can_go_back: bool,
        can_go_forward: bool,
        load_status: LoadStatus,
        settings: &mut Settings,
        stats: &Stats,
        vault: &mut Vault,
        history: &mut History,
        bookmarks: &mut Bookmarks,
        downloads: &mut Downloads,
        controls: &mut crate::page_controls::PageControls,
        page_url: Option<&str>,
        page_cursor: egui::CursorIcon,
        split: Option<SplitView>,
    ) -> Vec<Command> {
        self.rendering_context
            .make_current()
            .expect("Could not make RenderingContext current");

        if self.lock.is_some() {
            return self.update_locked(window);
        }
        if self.page_fullscreen {
            self.update_fullscreen(window, active_webview);
            return Vec::new();
        }

        let mut commands = Vec::new();
        let Self {
            rendering_context,
            egui,
            toolbar_height,
            location,
            location_dirty,
            focus_location_next_frame,
            sidebar,
            content_rect: content_rect_out,
            passwords,
            history_window,
            page,
            bookmarks_page,
            extensions_page,
            settings_page,
            download_page,
            downloads_anchor: downloads_anchor_out,
            welcome,
            welcome_open,
            popovers,
            lock_anchor,
            star_anchor,
            app_menu,
            favicons,
            profile_initial,
            window_screen,
            page_control_open,
            vtab_search,
            split_rects,
            print,
            pdf,
            suggest,
            page_suggest,
            find_open,
            find_text,
            find_result,
            find_rect,
            find_focus,
            login_picker,
            login_picker_rect,
            card_picker,
            palette,
            eyedropper,
            active_space,
            autoscroll,
            toast,
            toast_rect,
            devtools,
            auth,
            profile_picker,
            reader_active,
            zoom_badge,
            cert_error,
            tab_search,
            hold_page_frame,
            tab_transition,
            ..
        } = self;
        *window_screen = Rect::NOTHING;
        let mut menu_anchor = None;
        let mut profile_anchor: Option<Pos2> = None;
        let mut downloads_anchor = None;
        if !settings.welcome_done {
            *welcome_open = true;
        }
        let bookmarked = page_url.map(|u| bookmarks.contains(u));
        let remote_suggest =
            settings.search_suggestions && crate::storage::mode() != crate::storage::Mode::Guest;

        // Right-click menus report where they are each frame (see `mark_popup`).
        egui.egui_ctx
            .data_mut(|d| d.remove::<Rect>(Id::new("lumox_popup_rect")));
        egui.run(window, |ctx| {
            // ── Tab strip ────────────────────────────────────────────────────
            let strip = egui::Frame::default()
                .fill(theme_bg())
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 10,
                    bottom: 4,
                });
            Panel::top("lumox_tabs")
                .frame(strip)
                .show_inside(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        lumox_logo(ui);
                        set_space_names(settings.spaces.iter().map(|s| s.name.clone()).collect());
                        space_pill(ui, settings, *active_space, tabs, &mut commands);
                        if !settings.vertical_tabs {
                            crate::tabs::horizontal(
                                ui,
                                tabs,
                                active,
                                favicons,
                                &mut commands,
                                tab_search,
                            );
                            if icon_button(ui, Icon::Plus, "New tab").clicked() {
                                commands.push(Command::NewTab);
                            }
                        } else {
                            // Vertical tabs list every tab; nothing overflows.
                            tab_search.hidden.clear();
                            tab_search.reset_anchor();
                            ui.add_space(4.0);
                            crate::ui::brand(ui);
                        }
                        // Empty strip: drag to move the window, double-click to maximize.
                        // The window buttons sit flush right: reserve exactly their
                        // width (plus the Private/Guest badge in those windows).
                        let pill_w = if crate::storage::mode() != crate::storage::Mode::Normal {
                            mode_pill_width(ui) + 6.0 + 2.0 * ui.spacing().item_spacing.x
                        } else {
                            0.0
                        };
                        let controls_w = 3.0 * 36.0 + 2.0 * 4.0 + pill_w;
                        let free = (ui.available_width() - controls_w - 8.0).max(0.0);
                        let (_, drag) =
                            ui.allocate_exact_size(vec2(free, 38.0), Sense::click_and_drag());
                        if drag.double_clicked() {
                            window.set_maximized(!window.is_maximized());
                        } else if drag.drag_started() {
                            let _ = window.drag_window();
                        }
                        // Private / Guest: a badge, only in those windows.
                        if crate::storage::mode() != crate::storage::Mode::Normal {
                            mode_pill(ui, &mut commands);
                            ui.add_space(6.0);
                        }
                        // Window buttons, drawn like the mockup's .ib buttons.
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        if window_button(ui, 0, "Minimize").clicked() {
                            window.set_minimized(true);
                        }
                        let max_label = if window.is_maximized() {
                            "Restore"
                        } else {
                            "Maximize"
                        };
                        if window_button(ui, if window.is_maximized() { 2 } else { 1 }, max_label)
                            .clicked()
                        {
                            window.set_maximized(!window.is_maximized());
                        }
                        if window_button(ui, 3, "Close").clicked() {
                            commands.push(Command::Exit);
                        }
                    });
                });

            // ── Vertical tabs (Settings › Appearance › Tab layout) ───────────
            if settings.vertical_tabs {
                let side = egui::Frame::default()
                    .fill(theme_bg())
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 6,
                        top: 6,
                        bottom: 10,
                    });
                Panel::left("lumox_vtabs")
                    .frame(side)
                    .exact_size(264.0)
                    .resizable(false)
                    .show_inside(ctx, |ui| {
                        crate::tabs::vertical(
                            ui,
                            tabs,
                            active,
                            favicons,
                            vtab_search,
                            &mut commands,
                        );
                    });
            }

            // ── Toolbar ──────────────────────────────────────────────────────
            let bar = egui::Frame::default()
                .fill(theme_bg())
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 6,
                    bottom: 10,
                });
            let toolbar = Panel::top("lumox_toolbar")
                .frame(bar)
                .show_inside(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        if ui
                            .add_enabled_ui(can_go_back, |ui| icon_button(ui, Icon::Back, "Back"))
                            .inner
                            .clicked()
                        {
                            *location_dirty = false;
                            commands.push(Command::Back);
                        }
                        if ui
                            .add_enabled_ui(can_go_forward, |ui| {
                                icon_button(ui, Icon::Forward, "Forward")
                            })
                            .inner
                            .clicked()
                        {
                            *location_dirty = false;
                            commands.push(Command::Forward);
                        }
                        let page_loading =
                            matches!(load_status, LoadStatus::Started | LoadStatus::HeadParsed);
                        ui.data_mut(|d| d.insert_temp(Id::new("lumox_loading"), page_loading));
                        if icon_button(ui, Icon::Reload, "Reload").clicked() {
                            *location_dirty = false;
                            commands.push(Command::Reload);
                        }
                        ui.add_space(8.0);

                        let loading =
                            matches!(load_status, LoadStatus::Started | LoadStatus::HeadParsed);
                        let address_focused = ui.memory(|m| m.has_focus(Id::new("lumox_location")));
                        if address_focused
                            && suggest.open
                            && suggest.source == crate::suggest::Source::AddressBar
                        {
                            for down in [true, false] {
                                let key = if down { Key::ArrowDown } else { Key::ArrowUp };
                                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                                    if let Some(text) = suggest.step(down) {
                                        *location = text;
                                        let n = location.chars().count();
                                        if let Some(mut state) =
                                            TextEditState::load(ui.ctx(), Id::new("lumox_location"))
                                        {
                                            state.cursor.set_char_range(Some(CCursorRange::two(
                                                CCursor::new(n),
                                                CCursor::new(n),
                                            )));
                                            state.store(ui.ctx(), Id::new("lumox_location"));
                                        }
                                    }
                                }
                            }
                        }
                        let before = location.clone();
                        let out = address_bar(
                            ui,
                            location,
                            location_dirty,
                            focus_location_next_frame,
                            loading,
                            bookmarked,
                            *zoom_badge,
                            *reader_active,
                            *cert_error,
                        );
                        if out.reader_clicked {
                            commands.push(Command::ToggleReader);
                        }
                        if out.zoom_clicked {
                            commands.push(Command::ResetZoom);
                        }
                        let now_focused = ui.memory(|m| m.has_focus(Id::new("lumox_location")));
                        if *location != before && *location_dirty {
                            let time = ui.input(|i| i.time);
                            suggest.set_query(
                                crate::suggest::Source::AddressBar,
                                location,
                                time,
                                bookmarks,
                                history,
                                remote_suggest,
                            );
                        }
                        if suggest.source == crate::suggest::Source::AddressBar {
                            suggest.anchor = out.rect;
                            let over = ui
                                .input(|i| i.pointer.hover_pos())
                                .is_some_and(|p| suggest.rect().is_some_and(|r| r.contains(p)));
                            if !now_focused && !over && out.command.is_none() {
                                suggest.close();
                            }
                        }
                        if let Some(cmd) = out.command {
                            // Enter on a highlighted suggestion opens it.
                            let cmd = match (cmd, suggest.chosen()) {
                                (Command::Go(_), Some(target))
                                    if suggest.source == crate::suggest::Source::AddressBar =>
                                {
                                    Command::Go(target)
                                }
                                (cmd, _) => cmd,
                            };
                            if matches!(cmd, Command::Go(_)) {
                                suggest.close();
                            }
                            commands.push(cmd);
                        }
                        *lock_anchor = out.lock_anchor;
                        *star_anchor = out.star_anchor;
                        if out.lock_clicked {
                            commands.push(Command::OpenSiteInfo);
                        }
                        if out.star_clicked {
                            commands.push(Command::ToggleBookmark);
                        }
                        ui.add_space(8.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                        if icon_button(ui, Icon::Shield, "Shields").clicked() {
                            sidebar.open_panel(SidePanel::Shields);
                        }
                        if icon_button(ui, Icon::Extensions, "Extensions").clicked() {
                            commands.push(Command::OpenPage(PageKind::Extensions));
                        }
                        let dl = icon_button(ui, Icon::Downloads, "Downloads");
                        *downloads_anchor_out =
                            pos2(dl.rect.right() + 40.0, dl.rect.bottom() + 10.0);
                        if downloads.active_count() > 0 {
                            let dot = pos2(dl.rect.right() - 9.0, dl.rect.top() + 9.0);
                            ui.painter().circle_filled(
                                dot,
                                5.5,
                                with_alpha(Color32::from_rgb(34, 211, 238), 60),
                            );
                            ui.painter()
                                .circle_filled(dot, 3.0, Color32::from_rgb(34, 211, 238));
                        }
                        if dl.clicked() {
                            downloads_anchor =
                                Some(pos2(dl.rect.right() + 40.0, dl.rect.bottom() + 10.0));
                        }
                        // Profile: the user's initial inside a spinning spectrum rim.
                        ui.add_space(6.0);
                        let (prect, presp) =
                            ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                        let presp = presp.on_hover_text("Profile");
                        let time = ui.input(|i| i.time) as f32;
                        let painter = ui.painter();
                        conic_rim(painter, prect, 17.0, &RIM, time);
                        painter.circle_filled(
                            prect.center(),
                            15.5,
                            if presp.hovered() {
                                Color32::from_rgb(20, 20, 26)
                            } else {
                                Color32::from_rgb(10, 10, 13)
                            },
                        );
                        // The profile's initial, in its colour (Settings › You and sync).
                        let (pname, (pr, pg, pb)) = crate::storage::look();
                        let initial = pname
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| profile_initial.clone());
                        painter.text(
                            prect.center(),
                            Align2::CENTER_CENTER,
                            initial,
                            FontId::new(12.0, semibold()),
                            Color32::from_rgb(pr, pg, pb),
                        );
                        if presp.clicked() {
                            profile_anchor =
                                Some(pos2(prect.right() + 50.0, prect.bottom() + 12.0));
                        }
                        let menu = icon_button(ui, Icon::Menu, "Customize and control Lumox");
                        if menu.clicked() {
                            menu_anchor =
                                Some(pos2(menu.rect.right() + 4.0, menu.rect.bottom() + 10.0));
                        }
                    });
                });
            *toolbar_height = toolbar.response.rect.max.y;

            // Without the Windows frame, resize from the window's edges ourselves.
            if !window.is_maximized() {
                let size = window.inner_size();
                let ppp = ctx.pixels_per_point();
                let screen = Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(size.width as f32 / ppp, size.height as f32 / ppp),
                );
                *window_screen = screen;
                if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                    if let Some((dir, icon)) = resize_edge(screen, pos) {
                        ctx.set_cursor_icon(icon);
                        if ctx.input(|i| i.pointer.primary_pressed()) {
                            let _ = window.drag_resize_window(dir);
                        }
                    }
                }
            }
            let now = ctx.input(|i| i.time);
            if let Some(anchor) = menu_anchor {
                app_menu.toggle(anchor, now);
            }
            if let Some(anchor) = profile_anchor {
                popovers.open(
                    Popover::Profile { adding: None },
                    pos2(anchor.x - 340.0, anchor.y),
                    now,
                );
            }
            if let Some(anchor) = downloads_anchor {
                popovers.open(Popover::Downloads, pos2(anchor.x - 340.0, anchor.y), now);
            }

            // ── Sidebar (overlays the page; narrows it when pinned) ──────────
            let below_toolbar = ctx.available_rect_before_wrap();
            let current = if passwords.is_open() {
                Some(Shortcut::Passwords)
            } else if history_window.is_open() {
                Some(Shortcut::History)
            } else {
                match *page {
                    Some(PageKind::Downloads) => Some(Shortcut::Downloads),
                    Some(PageKind::Bookmarks) => Some(Shortcut::Bookmarks),
                    _ => None,
                }
            };
            let reserved = sidebar.show(
                ctx,
                below_toolbar,
                settings,
                stats,
                tabs,
                active,
                current,
                &mut commands,
            );

            // ── Web content ──────────────────────────────────────────────────
            let mut content_rect = below_toolbar;
            content_rect.min.x += reserved;
            // DevTools takes the bottom (or right) of the page area.
            let (page_area, dev_area) = devtools.split(content_rect);
            let content_rect = page_area;
            *content_rect_out = content_rect;
            if let Some(panel) = dev_area {
                devtools.show(ctx, panel, &mut commands);
            }

            // ── Password manager (modal glass window) ────────────────────────
            // The password manager is a page over the web content, like the mockup.
            let pw = passwords.show(ctx, content_rect, vault);
            if let Some(url) = pw.open_url {
                commands.push(Command::OpenUrl(url));
                passwords.close();
            }
            // History is a page over the web content (the toolbar and sidebar stay usable).
            let history_out = history_window.show(ctx, content_rect, history, &mut commands);
            // Bookmarks / Extensions / Settings pages.
            let mut side_action = None;
            let showing = *page;
            match showing {
                Some(PageKind::Bookmarks) => {
                    if bookmarks_page.show(ctx, content_rect, bookmarks, &mut commands) {
                        *page = None;
                    }
                }
                Some(PageKind::Extensions) => {
                    let (close, action) = extensions_page.show(ctx, content_rect, settings);
                    if close {
                        *page = None;
                    }
                    match action {
                        Some(ExtensionsAction::OpenPanel(p)) => side_action = Some(p),
                        Some(ExtensionsAction::OpenSettings) => {
                            settings_page.open_section("Built-in extensions");
                            *page = Some(PageKind::Settings);
                        }
                        None => {}
                    }
                }
                Some(PageKind::Downloads) => {
                    if download_page.show(ctx, content_rect, downloads) {
                        *page = None;
                    }
                }
                Some(PageKind::Settings) => {
                    let (close, action) = settings_page.show(ctx, content_rect, settings);
                    if close {
                        *page = None;
                    }
                    match action {
                        Some(SettingsAction::OpenPanel(p)) => side_action = Some(p),
                        Some(SettingsAction::ShowWelcome) => {
                            welcome.restart();
                            *welcome_open = true;
                        }
                        Some(SettingsAction::OpenPage(k)) => commands.push(Command::OpenPage(k)),
                        Some(SettingsAction::CheckUpdates) => {
                            commands.push(Command::CheckUpdates(true))
                        }
                        Some(SettingsAction::OpenPasswords) => {
                            commands.push(Command::OpenPasswords)
                        }
                        Some(SettingsAction::OpenProfile(dir)) => {
                            commands.push(Command::OpenProfile(dir))
                        }
                        Some(SettingsAction::NewWindow(kind)) => {
                            commands.push(Command::NewWindow(kind))
                        }
                        Some(SettingsAction::SignOutEverywhere) => {
                            commands.push(Command::SignOutEverywhere)
                        }
                        Some(SettingsAction::LockNow) => commands.push(Command::LockProfile),
                        Some(SettingsAction::ResealVaults) => commands.push(Command::ResealVaults),
                        Some(SettingsAction::OpenLegal(doc)) => {
                            commands.push(Command::OpenUrl(legal_url(doc)))
                        }
                        None => {}
                    }
                }
                _ => {}
            }
            if let Some(p) = side_action {
                sidebar.open_panel(p);
            }
            // Keep the sidebar (rail + panel) above the pages.
            for layer in ["lumox_rail", "lumox_panel_area"] {
                ctx.move_to_top(LayerId::new(egui::Order::Foreground, egui::Id::new(layer)));
            }
            // PDF viewer over the page, print preview over the whole window.
            if let Some(viewer) = pdf.as_mut() {
                if viewer.show(ctx, content_rect, &mut commands) {
                    *pdf = None;
                }
            }
            if let Some(preview) = print.as_mut() {
                let full = Rect::from_min_max(pos2(0.0, 0.0), below_toolbar.max);
                if preview.show(ctx, full) {
                    *print = None;
                }
            }

            // The tab-switch veil over the page while the new tab gets ready.
            let logo = ctx
                .data(|d| d.get_temp::<egui::TextureHandle>(Id::new("lumox_logo_tex")))
                .map(|t| t.id());
            let veil_covering = crate::transition::show(
                ctx,
                content_rect,
                tab_transition,
                *hold_page_frame,
                settings.tab_transition,
                logo,
            );
            // The tab dropdown (▾ +N pill, Ctrl+Shift+A). Drawn before the page's
            // dialogs and the find bar so it takes Enter/Escape first (the
            // Foreground area keeps it on top).
            crate::tabs::search_panel(ctx, tabs, active, favicons, tab_search, &mut commands);
            // Pickers, dialogs and menus the page asked for, and permission prompts.
            for d in controls.show(ctx, content_rect, &mut commands) {
                commands.push(Command::RememberPermission(d.site, d.feature, d.allow));
            }
            if let Some(prompt) = auth.as_mut() {
                if let Some(outcome) = crate::auth::show(ctx, content_rect, prompt) {
                    commands.push(Command::AuthAnswer(outcome));
                    *auth = None;
                }
            }
            if *profile_picker {
                if let Some(dir) = crate::profile_picker::show(ctx, content_rect) {
                    *profile_picker = false;
                    // Another profile: open it, and close this (main) window.
                    if !dir.is_empty() {
                        commands.push(Command::OpenProfile(dir));
                        commands.push(Command::Exit);
                    }
                }
            }
            *page_control_open = controls.blocks_page()
                || !controls.permissions.is_empty()
                || auth.is_some()
                || *profile_picker;
            // Private and guest windows wear a soft coloured rim, like the Private mockup.
            let rim = match crate::storage::mode() {
                crate::storage::Mode::Private => Some(Color32::from_rgb(168, 85, 247)),
                crate::storage::Mode::Guest => Some(Color32::from_rgb(245, 158, 11)),
                crate::storage::Mode::Normal => None,
            };
            if let Some(c) = rim {
                let size = window.inner_size();
                let ppp = ctx.pixels_per_point();
                let screen = Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(size.width as f32 / ppp, size.height as f32 / ppp),
                );
                let painter = ctx.layer_painter(LayerId::new(
                    egui::Order::Foreground,
                    Id::new("lumox_mode_rim"),
                ));
                for k in 0..6 {
                    let a = (60.0 * (1.0 - k as f32 / 6.0)) as u8;
                    painter.rect_stroke(
                        screen.shrink(k as f32 * 2.0),
                        CornerRadius::same(10),
                        Stroke::new(2.0_f32, with_alpha(c, a)),
                        StrokeKind::Inside,
                    );
                }
            }
            // Find in page.
            *find_rect = Rect::NOTHING;
            if *find_open {
                if let Some(r) = find_bar(
                    ctx,
                    content_rect,
                    find_text,
                    find_result,
                    find_focus,
                    &mut commands,
                ) {
                    *find_rect = r;
                } else {
                    *find_open = false;
                    find_text.clear();
                    find_result.clear();
                    commands.push(Command::CloseFind);
                }
            }
            // Neon eyedropper over the page.
            if let Some(dropper) = eyedropper.as_mut() {
                use crate::eyedropper::EyedropperOut;
                match dropper.show(ctx, content_rect, &settings.picked_colors) {
                    EyedropperOut::Open => {}
                    EyedropperOut::Closed => *eyedropper = None,
                    EyedropperOut::Picked(c) => commands.push(Command::RememberColor(c)),
                }
            }
            // Command palette.
            if let Some(p) = palette.as_mut() {
                use crate::palette::PaletteOut;
                let size = window.inner_size();
                let ppp = ctx.pixels_per_point();
                let screen = Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(size.width as f32 / ppp, size.height as f32 / ppp),
                );
                match p.show(
                    ctx,
                    screen,
                    tabs,
                    settings,
                    *active_space,
                    bookmarks,
                    history,
                ) {
                    PaletteOut::Open => {}
                    PaletteOut::Closed => *palette = None,
                    PaletteOut::Run(cmd) => {
                        *palette = None;
                        commands.push(cmd);
                    }
                }
            }
            // Saved cards for a checkout form.
            if let Some(picker) = card_picker.as_mut() {
                use crate::wallet::PickerOut;
                match picker.show(ctx, content_rect.min.to_vec2()) {
                    PickerOut::None => {}
                    PickerOut::Close => *card_picker = None,
                    PickerOut::Hello(i) => commands.push(Command::CardHello(i)),
                    PickerOut::Pin(i, pin) => commands.push(Command::CardPin(i, pin)),
                    PickerOut::SetPin(i, pin) => commands.push(Command::CardSetPin(i, pin)),
                }
            }
            // Which saved login to fill (several for this site).
            *login_picker_rect = Rect::NOTHING;
            if let Some((users, field)) = login_picker.clone() {
                let anchor = field.translate(content_rect.min.to_vec2());
                match login_picker_ui(ctx, anchor, &users) {
                    LoginPick::Open(r) => *login_picker_rect = r,
                    LoginPick::Picked(user) => {
                        commands.push(Command::FillLogin(user));
                        *login_picker = None;
                    }
                    LoginPick::Closed => *login_picker = None,
                }
            }
            // Typing in the new-tab search box (sent over from the page).
            for (ev, text, boxed) in page_suggest.drain(..) {
                use crate::suggest::Source;
                let time = ctx.input(|i| i.time);
                let anchor = boxed.translate(content_rect.min.to_vec2());
                match ev.as_str() {
                    "input" => {
                        suggest.set_query(
                            Source::Page,
                            &text,
                            time,
                            bookmarks,
                            history,
                            remote_suggest,
                        );
                        suggest.anchor = anchor;
                    }
                    "down" | "up" if suggest.source == Source::Page => {
                        suggest.step(ev == "down");
                    }
                    "enter" => {
                        let target = if suggest.source == Source::Page {
                            suggest.chosen()
                        } else {
                            None
                        }
                        .unwrap_or(text);
                        suggest.close();
                        if !target.trim().is_empty() {
                            commands.push(Command::Go(target));
                        }
                    }
                    "esc" | "blur" if suggest.source == Source::Page => suggest.close(),
                    _ => {}
                }
            }
            if let Some(target) =
                suggest.show(ctx, settings.search_engine as usize, bookmarks, history)
            {
                *location_dirty = false;
                commands.push(Command::Go(target));
            }
            // Restart / reload notices float over the page's bottom-right corner.
            *toast_rect = crate::toast::show(ctx, toast, content_rect, &mut commands)
                .unwrap_or(Rect::NOTHING);

            // Popovers hang over everything except the welcome.
            popovers.show(ctx, bookmarks, downloads, &mut commands);
            let menu_out = app_menu.show(
                ctx,
                &mut commands,
                active_webview.map(|w| w.page_zoom()),
                settings.sidebar_pinned,
            );
            if let Some(p) = menu_out.panel {
                sidebar.open_panel(p);
            }
            if let (Some(z), Some(w)) = (menu_out.zoom, active_webview) {
                w.set_page_zoom(z);
            }
            if menu_out.fullscreen {
                let full = window.fullscreen().is_some();
                window.set_fullscreen(if full {
                    None
                } else {
                    Some(winit::window::Fullscreen::Borderless(None))
                });
            }
            if menu_out.toggle_pin {
                settings.sidebar_pinned = !settings.sidebar_pinned;
            }
            if menu_out.downloads {
                commands.push(Command::OpenPage(PageKind::Downloads));
            }
            for layer in ["lumox_app_menu", "lumox_app_menu_tools"] {
                ctx.move_to_top(LayerId::new(egui::Order::Foreground, egui::Id::new(layer)));
            }
            ctx.move_to_top(LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("lumox_popover"),
            ));
            if *welcome_open {
                let full = Rect::from_min_max(pos2(0.0, 0.0), below_toolbar.max);
                if welcome.show(ctx, full, settings, bookmarks) {
                    *welcome_open = false;
                }
                ctx.move_to_top(LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("lumox_welcome"),
                ));
            }
            if history_out.open_cleaner {
                history_window.close();
                sidebar.open_panel(SidePanel::Cleaner);
            }
            // Navigating anywhere leaves the History page.
            if commands.iter().any(|c| {
                matches!(
                    c,
                    Command::Go(_)
                        | Command::ActivateTab(_)
                        | Command::NewTab
                        | Command::Back
                        | Command::Forward
                )
            }) {
                history_window.close();
                *page = None;
                popovers.close();
                *pdf = None;
            }
            let scale = ctx.pixels_per_point();
            // Split view: two panes with a 14 px gap and a glass handle (the
            // Split View mockup). The focused pane gets the travelling beam.
            let (left_rect, right_rect) = match &split {
                Some(sv) => {
                    // The panes sit close together, a thin seam between them.
                    let gap = 4.0;
                    let w = content_rect.width() - gap;
                    // Narrow windows: never let the minimum exceed half the width.
                    let lo = 160f32.min(w / 2.0).max(0.0);
                    let split_x = content_rect.left() + (w * sv.ratio).clamp(lo, (w - lo).max(lo));
                    (
                        Rect::from_min_max(content_rect.min, pos2(split_x, content_rect.bottom())),
                        Some(Rect::from_min_max(
                            pos2(split_x + gap, content_rect.top()),
                            content_rect.max,
                        )),
                    )
                }
                None => (content_rect, None),
            };
            *split_rects = right_rect.map(|r| (left_rect, r));
            // Keep the old page while the new tab gets its frame, and while the
            // switch veil is still fading in over it.
            let hold = *hold_page_frame || veil_covering;
            let fit = |webview: &WebView, r: Rect, hold: bool| {
                let wanted_width: f32 = r.width() * scale;
                let wanted_height: f32 = r.height() * scale;
                let current = webview.size();
                if (wanted_width - current.width).abs() > 0.5
                    || (wanted_height - current.height).abs() > 0.5
                {
                    webview.resize(winit::dpi::PhysicalSize::new(
                        wanted_width.max(1.0) as u32,
                        wanted_height.max(1.0) as u32,
                    ));
                }
                if !hold {
                    webview.paint();
                }
            };
            if let Some(webview) = active_webview {
                fit(webview, left_rect, hold);
            }
            let blit = |context: &Rc<OffscreenRenderingContext>, r: Rect| {
                if let Some(render_to_parent) = context.render_to_parent_callback() {
                    ctx.layer_painter(LayerId::background()).add(PaintCallback {
                        rect: r,
                        callback: Arc::new(CallbackFn::new(move |info, painter| {
                            let clip = info.viewport_in_pixels();
                            let rect_in_parent = ERect::new(
                                Point2D::new(clip.left_px, clip.from_bottom_px),
                                Size2D::new(clip.width_px, clip.height_px),
                            );
                            render_to_parent(painter.gl(), rect_in_parent)
                        })),
                    });
                }
            };
            blit(rendering_context, left_rect);
            if let (Some(sv), Some(right)) = (&split, right_rect) {
                fit(&sv.webview, right, false);
                blit(&sv.context, right);
                // Pane rims and the handle, above the pages.
                let painter = ctx.layer_painter(LayerId::new(
                    egui::Order::Middle,
                    Id::new("lumox_split_rims"),
                ));
                let time = ctx.input(|i| i.time) as f32;
                for (r, focused) in [(left_rect, !sv.focus_right), (right, sv.focus_right)] {
                    // Kept inside each pane (the glow no longer spills out).
                    let inside = painter.with_clip_rect(r);
                    if focused {
                        draw_beam(&inside, r.shrink(1.5), 4.0, time, 1.0);
                    } else {
                        inside.rect_stroke(
                            r.shrink(0.5),
                            CornerRadius::same(4),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                            ),
                            StrokeKind::Outside,
                        );
                    }
                }
                egui::Area::new(Id::new("lumox_split_handle"))
                    .order(egui::Order::Middle)
                    .fixed_pos(pos2(
                        left_rect.right() + 2.0 - 7.0,
                        content_rect.center().y - 60.0,
                    ))
                    .show(ctx, |ui| {
                        let (h, resp) =
                            ui.allocate_exact_size(vec2(14.0, 120.0), Sense::click_and_drag());
                        let resp = resp
                            .on_hover_cursor(egui::CursorIcon::ResizeColumn)
                            .on_hover_text("Drag to resize · double-click to close split view");
                        let p = ui.painter();
                        let shadow = egui::epaint::Shadow {
                            offset: [0, 18],
                            blur: 50,
                            spread: 0,
                            color: Color32::from_black_alpha(176),
                        };
                        p.add(shadow.as_shape(h, 7u8));
                        p.rect_filled(
                            h,
                            CornerRadius::same(7),
                            Color32::from_rgba_unmultiplied(40, 38, 52, 240),
                        );
                        p.rect_stroke(
                            h,
                            CornerRadius::same(7),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                            ),
                            StrokeKind::Inside,
                        );
                        for k in -1..=1 {
                            p.circle_filled(
                                pos2(h.center().x, h.center().y + k as f32 * 8.0),
                                1.5,
                                Color32::WHITE,
                            );
                        }
                        if resp.dragged() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let w = content_rect.width() - 14.0;
                                commands.push(Command::SplitRatio(
                                    ((pos.x - 7.0 - content_rect.left()) / w).clamp(0.15, 0.85),
                                ));
                            }
                        }
                        if resp.double_clicked() {
                            commands.push(Command::CloseSplit);
                        }
                    });
            }

            // Over the web page (not over any of Lumox's own UI), show the
            // cursor the page asked for: hand on links, I-beam on text, etc.
            if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                let over_ui = ctx
                    .layer_id_at(pos)
                    .is_some_and(|l| l.order != egui::Order::Background)
                    || app_menu.rect().is_some_and(|r| r.contains(pos))
                    || popovers.rect().is_some_and(|r| r.contains(pos));
                if content_rect.contains(pos) && !over_ui && page.is_none() && !*welcome_open {
                    ctx.set_cursor_icon(page_cursor);
                }
            }

            // Middle-click autoscroll: a glass disc with arrows where it began.
            if let Some(at) = *autoscroll {
                let painter = ctx.layer_painter(LayerId::new(
                    egui::Order::Foreground,
                    Id::new("lumox_autoscroll"),
                ));
                painter.circle_filled(at, 15.0, Color32::from_rgba_unmultiplied(24, 19, 31, 220));
                painter.circle_stroke(
                    at,
                    15.0,
                    Stroke::new(1.5_f32, Color32::from_rgb(139, 92, 246)),
                );
                painter.circle_filled(at, 2.5, Color32::from_rgb(34, 211, 238));
                let arrow = Color32::from_rgb(228, 228, 231);
                for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                    let dir = vec2(dx, dy);
                    let tip = at + dir * 11.0;
                    let side = vec2(-dy, dx) * 3.5;
                    let base = at + dir * 6.5;
                    painter.add(egui::Shape::convex_polygon(
                        vec![tip, base + side, base - side],
                        arrow,
                        Stroke::NONE,
                    ));
                }
                ctx.set_cursor_icon(egui::CursorIcon::AllScroll);
            }

            // The beams keep moving at an ambient frame rate paced by the app
            // (see `next_ambient` in main.rs) rather than every vsync.
        });

        commands
    }

    /// Draw the last laid-out frame to the window.
    pub fn paint(&mut self, window: &Window) {
        self.rendering_context
            .make_current()
            .expect("Could not make RenderingContext current");
        self.rendering_context
            .parent_context()
            .prepare_for_rendering();
        self.egui.paint(window);
        self.rendering_context.parent_context().present();
    }
}

/// The mockups' fonts, bundled: Inter for interface text (plus a SemiBold
/// family for headings) and JetBrains Mono for addresses and counters.
/// egui's own fonts stay behind them as fallbacks (symbols, emoji).
fn lumox_fonts() -> egui::FontDefinitions {
    use egui::{FontData, FontFamily};
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("Inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(
        "Inter SemiBold",
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    );
    add(
        "JetBrains Mono",
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    );

    let fallbacks_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallbacks_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let with = |first: &str, rest: &[String]| -> Vec<String> {
        std::iter::once(first.to_owned())
            .chain(rest.iter().cloned())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with("Inter", &fallbacks_prop));
    fonts.families.insert(
        FontFamily::Monospace,
        with("JetBrains Mono", &fallbacks_mono),
    );
    fonts
        .families
        .insert(semibold(), with("Inter SemiBold", &fallbacks_prop));

    // Every script: borrow Windows' own fonts as fallbacks (Japanese, Chinese,
    // Korean, Thai, Indic, Ethiopic, symbols, emoji…). Missing files are skipped.
    let windir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into());
    let fonts_dir = windir.join("Fonts");
    let candidates: [(&str, &[&str]); 9] = [
        ("Japanese", &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]),
        ("Chinese (Simplified)", &["msyh.ttc", "simsun.ttc"]),
        ("Chinese (Traditional)", &["msjh.ttc", "mingliub.ttc"]),
        ("Korean", &["malgun.ttf", "gulim.ttc"]),
        ("Thai and Lao", &["LeelawUI.ttf", "leelawad.ttf"]),
        ("Indic", &["Nirmala.ttc", "Nirmala.ttf"]),
        ("African", &["ebrima.ttf"]),
        ("Symbols", &["seguisym.ttf"]),
        ("Emoji", &["seguiemj.ttf"]),
    ];
    let mut extra = Vec::new();
    for (name, files) in candidates {
        if let Some(bytes) = files
            .iter()
            .find_map(|f| std::fs::read(fonts_dir.join(f)).ok())
        {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            extra.push(name.to_owned());
        }
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace, semibold()] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.extend(extra.iter().cloned());
        }
    }
    fonts
}

/// Font family for headings and titles (Inter SemiBold).
pub(crate) fn semibold() -> egui::FontFamily {
    egui::FontFamily::Name("Inter SemiBold".into())
}

fn lumox_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    // Everything clickable in the chrome shows the hand cursor.
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(139, 92, 246, 110);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(196, 181, 253));
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    v.text_cursor.stroke = Stroke::new(2.0_f32, Color32::from_rgb(196, 181, 253));
    // Right-click menus: rounded glass panels like the Menus mockup.
    v.menu_corner_radius = CornerRadius::same(16);
    v.window_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28));
    // Tooltips share this shadow. egui can't blur wider than a shape's
    // smallest side: a 36 px blur under a ~26 px tall tooltip collapsed into
    // two dark lines, so keep it below a tooltip's height.
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    v.widgets.hovered.corner_radius = CornerRadius::same(10);
    v.widgets.inactive.corner_radius = CornerRadius::same(10);
    v.widgets.active.corner_radius = CornerRadius::same(10);
    v
}

// ── Widgets ──────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum Icon {
    Back,
    Forward,
    Reload,
    Plus,
    Shield,
    Extensions,
    Downloads,
    Menu,
    Minimize,
    Maximize,
    Close,
}

/// Points along a cubic Bézier (for SVG `c` commands).
pub(crate) fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, n: usize) -> Vec<Pos2> {
    (1..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            pos2(
                w[0] * p0.x + w[1] * p1.x + w[2] * p2.x + w[3] * p3.x,
                w[0] * p0.y + w[1] * p1.y + w[2] * p2.y + w[3] * p3.y,
            )
        })
        .collect()
}

/// Points along a circular arc from angle `a0` to `a1` (radians, y down).
fn arc(c: Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (1..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

/// A 36×36 toolbar button with a hand-drawn stroke icon (like the mockup's SVGs)
/// and a soft violet glow on hover.
/// The Lumox logo at the start of the tab strip, with a soft neon halo.
fn lumox_logo(ui: &mut egui::Ui) {
    let id = Id::new("lumox_logo_tex");
    let tex = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id));
    let tex = tex.unwrap_or_else(|| {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [64, 64],
            include_bytes!("../assets/lumox-64.rgba"),
        );
        let t = ui
            .ctx()
            .load_texture("lumox_logo", image, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    // As tall as the tabs (38 px), the logo filling most of it.
    let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
    let painter = ui.painter();
    let c = rect.center();
    for k in 0..4 {
        painter.circle_filled(
            c,
            14.0 + 2.5 * k as f32,
            Color32::from_rgba_unmultiplied(139, 92, 246, (24 - 5 * k) as u8),
        );
    }
    painter.image(
        tex.id(),
        Rect::from_center_size(c, vec2(32.0, 32.0)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    resp.on_hover_text("Lumox");
}

/// Minimize (soft violet), maximize / restore (soft cyan) and close (soft
/// red): a translucent tint that glows a little stronger on hover.
/// `kind`: 0 minimize, 1 maximize, 2 restore, 3 close.
fn window_button(ui: &mut egui::Ui, kind: u8, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let response = response.on_hover_text(label);
    let tint = match kind {
        0 => Color32::from_rgb(167, 139, 250),
        1 | 2 => Color32::from_rgb(103, 232, 249),
        _ => Color32::from_rgb(248, 113, 113),
    };
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.25);
    let painter = ui.painter();
    let tinted = |alpha: f32| {
        Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), (alpha * 255.0) as u8)
    };
    if hover > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: tinted(0.30 * hover),
        };
        painter.add(glow.as_shape(rect.shrink(4.0), 10u8));
    }
    painter.rect_filled(
        rect.shrink(3.0),
        CornerRadius::same(10),
        tinted(0.10 + 0.16 * hover),
    );
    painter.rect_stroke(
        rect.shrink(3.0),
        CornerRadius::same(10),
        Stroke::new(1.0_f32, tinted(0.18 + 0.30 * hover)),
        StrokeKind::Inside,
    );
    let ink = lerp_color(tint, Color32::WHITE, 0.25 + 0.5 * hover);
    let st = Stroke::new(1.6_f32, ink);
    let c = rect.center();
    match kind {
        0 => {
            painter.line_segment([c + vec2(-5.0, 0.5), c + vec2(5.0, 0.5)], st);
        }
        1 => {
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(10.0, 10.0)),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
        }
        2 => {
            painter.rect_stroke(
                Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0)),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
            painter.line_segment([c + vec2(-1.5, -4.5), c + vec2(4.5, -4.5)], st);
            painter.line_segment([c + vec2(4.5, -4.5), c + vec2(4.5, 1.5)], st);
        }
        _ => {
            painter.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], st);
            painter.line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], st);
        }
    }
    response
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let response = response.on_hover_text(label);
    let painter = ui.painter();
    let enabled = ui.is_enabled();
    // .ib:hover — faint fill and `box-shadow: 0 0 18px #8b5cf640`, easing in.
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() && enabled,
        0.35,
    );
    if hover > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 18,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, (64.0 * hover) as u8),
        };
        painter.add(glow.as_shape(rect, 12u8));
        painter.rect_filled(
            rect,
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(10, 10, 13, 255),
        );
        painter.rect_filled(
            rect,
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(255, 255, 255, (13.0 * hover) as u8),
        );
    }
    let color = match (icon, enabled, response.hovered()) {
        (_, false, _) => Color32::from_rgb(70, 70, 78),
        (Icon::Shield, true, _) => Color32::from_rgb(34, 211, 238),
        (_, true, true) => Color32::WHITE,
        (_, true, false) => Color32::from_rgb(161, 161, 170),
    };
    let stroke = Stroke::new(1.6_f32, color);
    let c = rect.center();
    // Reload spins: one springy turn when clicked, and keeps turning while the
    // page loads, with a neon glow that follows the spin.
    let mut turn = 0.0_f32;
    if matches!(icon, Icon::Reload) && enabled {
        let now = ui.input(|i| i.time);
        let key = response.id.with("spin");
        if response.clicked() {
            ui.data_mut(|d| d.insert_temp(key, now));
        }
        let loading = ui.data(|d| {
            d.get_temp::<bool>(Id::new("lumox_loading"))
                .unwrap_or(false)
        });
        // Ctrl+R / F5 spin it too (see `Chrome::kick_reload`).
        let kicked = ui.data(|d| d.get_temp::<f64>(Id::new("lumox_reload_kick")));
        let started = match (ui.data(|d| d.get_temp::<f64>(key)), kicked) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let motion = motion_scale();
        let mut energy = 0.0_f32;
        if let Some(t0) = started {
            let p = ((now - t0) as f32 / (0.9 * motion.max(0.01))).clamp(0.0, 1.0);
            if motion > 0.0 {
                // Fluid: fast start, a small overshoot, then settle.
                turn = crate::sidebar::back_out(p);
            }
            energy = 1.0 - p;
            if p < 1.0 {
                ui.ctx().request_repaint();
            }
        }
        if loading && motion > 0.0 {
            turn += ((now as f32) / 0.9 * motion).fract();
            energy = energy.max(0.6);
            ui.ctx().request_repaint();
        }
        if energy > 0.01 {
            let glow = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 16,
                spread: 0,
                color: with_alpha(
                    spectrum_at(now as f32 * 0.5),
                    (110.0 * energy * glow_strength().min(1.0)) as u8,
                ),
            };
            painter.add(glow.as_shape(rect.shrink(8.0), 10u8));
        }
    }
    let (sin, cos) = (turn * TAU).sin_cos();
    // Icons are drawn on a 24-unit grid (like the SVGs), scaled to 18 px,
    // turned about (12, 11) (the reload circle's centre).
    let k = 18.0 / 24.0;
    let p = |x: f32, y: f32| {
        let (dx, dy) = (x - 12.0, y - 11.0);
        let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
        pos2(c.x + rx * k, c.y + (ry - 1.0) * k)
    };
    match icon {
        Icon::Back => {
            painter.line(vec![p(15.0, 6.0), p(9.0, 12.0), p(15.0, 18.0)], stroke);
        }
        Icon::Forward => {
            painter.line(vec![p(9.0, 6.0), p(15.0, 12.0), p(9.0, 18.0)], stroke);
        }
        Icon::Reload => {
            // M20 11a8 8 0 1 0-2.3 5.7 — round from the right, over the top,
            // to the lower right — and the arrow M20 4v7h-7.
            let pts: Vec<Pos2> = (0..=36)
                .map(|i| {
                    let a = -(i as f32 / 36.0) * 315.0_f32.to_radians();
                    p(12.0 + 8.0 * a.cos(), 11.0 + 8.0 * a.sin())
                })
                .collect();
            painter.line(pts, stroke);
            painter.line(vec![p(20.0, 4.0), p(20.0, 11.0), p(13.0, 11.0)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(12.0, 5.0), p(12.0, 19.0)], stroke);
            painter.line_segment([p(5.0, 12.0), p(19.0, 12.0)], stroke);
        }
        Icon::Shield => {
            // M12 3l8 3v6c0 4.5-3.4 8.2-8 9-4.6-.8-8-4.5-8-9V6z
            let mut pts = vec![p(12.0, 3.0), p(20.0, 6.0), p(20.0, 12.0)];
            pts.extend(cubic(
                p(20.0, 12.0),
                p(20.0, 16.5),
                p(16.6, 20.2),
                p(12.0, 21.0),
                14,
            ));
            pts.extend(cubic(
                p(12.0, 21.0),
                p(7.4, 20.2),
                p(4.0, 16.5),
                p(4.0, 12.0),
                14,
            ));
            pts.push(p(4.0, 6.0));
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Extensions => {
            // The mockup's puzzle piece.
            let pi = std::f32::consts::PI;
            let r = 2.0 * k;
            let mut pts = vec![p(9.0, 4.0), p(13.0, 4.0), p(13.0, 7.0)];
            pts.extend(arc(p(15.0, 7.0), r, pi, 0.0, 10));
            pts.extend([p(17.0, 4.0), p(20.0, 4.0), p(20.0, 10.0), p(17.0, 10.0)]);
            pts.extend(arc(p(17.0, 12.0), r, -pi / 2.0, -1.5 * pi, 10));
            pts.extend([
                p(20.0, 14.0),
                p(20.0, 20.0),
                p(4.0, 20.0),
                p(4.0, 14.0),
                p(7.0, 14.0),
            ]);
            pts.extend(arc(p(7.0, 12.0), r, pi / 2.0, -pi / 2.0, 10));
            pts.extend([p(4.0, 10.0), p(4.0, 4.0)]);
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Downloads => {
            painter.line_segment([p(12.0, 4.0), p(12.0, 15.0)], stroke);
            painter.line(vec![p(7.0, 10.0), p(12.0, 15.0), p(17.0, 10.0)], stroke);
            painter.line_segment([p(5.0, 20.0), p(19.0, 20.0)], stroke);
        }
        Icon::Minimize => {
            painter.line_segment([p(5.0, 12.0), p(19.0, 12.0)], stroke);
        }
        Icon::Maximize => {
            // <rect x=5 y=5 w=14 h=14 rx=3/> at 13 px.
            let k2 = 13.0 / 18.0;
            let q = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k * k2, c.y + (y - 12.0) * k * k2);
            painter.rect_stroke(
                Rect::from_min_max(q(5.0, 5.0), q(19.0, 19.0)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Close => {
            let k2 = 14.0 / 18.0;
            let q = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k * k2, c.y + (y - 12.0) * k * k2);
            painter.line_segment([q(6.0, 6.0), q(18.0, 18.0)], stroke);
            painter.line_segment([q(18.0, 6.0), q(6.0, 18.0)], stroke);
        }
        Icon::Menu => {
            for y in [5.0, 12.0, 19.0] {
                painter.circle_filled(p(12.0, y), 1.8 * k, color);
            }
        }
    }
    response
}

/// The Lumox mark and name, shown in the strip when tabs are vertical.
pub(crate) fn brand(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(90.0, 38.0), Sense::hover());
    let painter = ui.painter();
    let c = pos2(r.left() + 12.0, r.center().y);
    // The Beam L: cyan → violet → pink flowing along it, with a soft glow.
    let time = ui.input(|i| i.time) as f32 * motion_scale();
    let path = [
        pos2(c.x - 4.0, c.y - 8.0),
        pos2(c.x - 4.0, c.y + 7.0),
        pos2(c.x + 7.0, c.y + 7.0),
    ];
    let flow = [
        Color32::from_rgb(34, 211, 238),
        Color32::from_rgb(139, 92, 246),
        Color32::from_rgb(236, 72, 153),
        Color32::from_rgb(34, 211, 238),
    ];
    let halo = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 8,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(139, 92, 246, 80),
    };
    painter.add(halo.as_shape(
        Rect::from_min_max(pos2(c.x - 5.0, c.y - 8.0), pos2(c.x + 7.0, c.y + 8.0)),
        CornerRadius::same(3),
    ));
    for w in path.windows(2) {
        const N: usize = 10;
        for k in 0..N {
            let a0 = w[0] + (w[1] - w[0]) * (k as f32 / N as f32);
            let a1 = w[0] + (w[1] - w[0]) * ((k + 1) as f32 / N as f32);
            let m = a0 + (a1 - a0) * 0.5;
            let f =
                (((m.x - path[0].x + m.y - path[0].y) / 30.0) - time / 3.0).rem_euclid(1.0) * 3.0;
            let i = (f.floor() as usize).min(2);
            painter.line_segment(
                [a0, a1],
                Stroke::new(2.4_f32, lerp_color(flow[i], flow[i + 1], f - i as f32)),
            );
        }
    }
    painter.text(
        pos2(r.left() + 30.0, r.center().y),
        Align2::LEFT_CENTER,
        "Lumox",
        FontId::new(14.0, semibold()),
        TEXT,
    );
}

enum LoginPick {
    Open(Rect),
    Picked(String),
    Closed,
}

/// The login picker: a glass list with a neon rim under the sign-in field,
/// a row per saved account and a springing highlight.
fn login_picker_ui(ctx: &egui::Context, field: Rect, users: &[String]) -> LoginPick {
    const ROW: f32 = 46.0;
    let width = field.width().clamp(260.0, 380.0);
    let rect = Rect::from_min_size(
        pos2(field.left(), field.bottom() + 8.0),
        vec2(width, users.len() as f32 * ROW + 48.0),
    );
    let mut result = LoginPick::Open(rect);
    egui::Area::new(Id::new("lumox_login_picker"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let time = ui.input(|i| i.time) as f32;
            let painter = ui.painter().clone();
            let haze = egui::epaint::Shadow {
                offset: [0, 10],
                blur: 36,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(124, 58, 237, 60),
            };
            painter.add(haze.as_shape(r, 18u8));
            crate::passwords::glass(&painter, r, 18.0);
            draw_beam(&painter, r, 18.0, time, 1.0);
            painter.text(
                pos2(r.left() + 18.0, r.top() + 22.0),
                Align2::LEFT_CENTER,
                "SIGN IN AS",
                FontId::monospace(11.0),
                TEXT_DIM,
            );
            let list = Rect::from_min_max(
                pos2(r.left() + 8.0, r.top() + 40.0),
                pos2(r.right() - 8.0, r.bottom() - 8.0),
            );
            let hover = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| list.contains(*p))
                .map(|p| (((p.y - list.top()) / ROW) as usize).min(users.len() - 1));
            if let Some(h) = hover {
                let y = list.top() + h as f32 * ROW;
                let sy = crate::tabs::spring_value(ctx, Id::new("lumox_login_hl"), y, 0.45, y);
                let hl = Rect::from_min_size(pos2(list.left(), sy), vec2(list.width(), ROW));
                painter.rect_filled(
                    hl,
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(139, 92, 246, 46),
                );
            }
            for (k, user) in users.iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(list.left(), list.top() + k as f32 * ROW),
                    vec2(list.width(), ROW),
                );
                let resp = ui.interact(row, Id::new(("lumox_login_row", k)), Sense::click());
                let badge = Rect::from_center_size(
                    pos2(row.left() + 24.0, row.center().y),
                    vec2(28.0, 28.0),
                );
                painter.circle_filled(
                    badge.center(),
                    14.0,
                    with_alpha(spectrum_at(k as f32 * 0.23 % 1.0), 70),
                );
                let initial = user
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "?".into());
                painter.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    initial,
                    FontId::new(13.0, semibold()),
                    TEXT,
                );
                painter.text(
                    pos2(row.left() + 48.0, row.center().y - 7.0),
                    Align2::LEFT_CENTER,
                    truncate(
                        if user.is_empty() {
                            "(no username)"
                        } else {
                            user
                        },
                        34,
                    ),
                    FontId::proportional(14.0),
                    TEXT,
                );
                painter.text(
                    pos2(row.left() + 48.0, row.center().y + 10.0),
                    Align2::LEFT_CENTER,
                    "••••••••",
                    FontId::monospace(11.0),
                    TEXT_DIM,
                );
                if resp.clicked() {
                    result = LoginPick::Picked(user.clone());
                }
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                result = LoginPick::Closed;
            }
            crate::ui::mark_popup(ui);
        });
    result
}

/// The find-in-page bar: a glass capsule with a neon rim at the top right of
/// the page. Returns None when it was closed.
fn find_bar(
    ctx: &egui::Context,
    content: Rect,
    text: &mut String,
    result: &mut String,
    focus: &mut bool,
    commands: &mut Vec<Command>,
) -> Option<Rect> {
    let rect = Rect::from_min_size(
        pos2(content.right() - 400.0, content.top() + 14.0),
        vec2(380.0, 46.0),
    );
    let mut open = true;
    let id = Id::new("lumox_find_field");
    egui::Area::new(Id::new("lumox_find_bar"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let time = ui.input(|i| i.time) as f32;
            let painter = ui.painter().clone();
            crate::passwords::glass(&painter, r, 23.0);
            let focused = ui.memory(|m| m.has_focus(id));
            if focused {
                draw_glow(&painter, r, 23.0, time);
            }
            draw_beam(&painter, r, 23.0, time, 1.0);
            let field = Rect::from_min_max(
                pos2(r.left() + 20.0, r.center().y - 10.0),
                pos2(r.right() - 150.0, r.center().y + 10.0),
            );
            if text.is_empty() {
                painter.text(
                    field.left_center(),
                    Align2::LEFT_CENTER,
                    "Find in page",
                    FontId::proportional(14.0),
                    Color32::from_rgb(113, 113, 122),
                );
            }
            let before = text.clone();
            let resp = crate::page_controls::bare_edit(
                ui,
                field,
                "lumox_find_field",
                text,
                FontId::proportional(14.0),
            );
            if *focus {
                resp.request_focus();
                *focus = false;
            }
            if *text != before {
                commands.push(Command::FindNext(text.clone(), 0));
                if text.is_empty() {
                    result.clear();
                }
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if enter {
                let back = ui.input(|i| i.modifiers.shift);
                commands.push(Command::FindNext(text.clone(), if back { -1 } else { 1 }));
                resp.request_focus();
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                open = false;
            }
            let count = if text.is_empty() {
                String::new()
            } else {
                result.clone()
            };
            let none = count.starts_with("0/");
            painter.text(
                pos2(r.right() - 140.0, r.center().y),
                Align2::LEFT_CENTER,
                &count,
                FontId::monospace(12.0),
                if none {
                    Color32::from_rgb(244, 114, 182)
                } else {
                    Color32::from_rgb(196, 181, 253)
                },
            );
            for (k, (glyph, dir)) in [("↑", -1), ("↓", 1), ("×", 0)].into_iter().enumerate() {
                let b = Rect::from_center_size(
                    pos2(r.right() - 82.0 + k as f32 * 30.0, r.center().y),
                    vec2(28.0, 28.0),
                );
                let br = ui.interact(b, Id::new(("lumox_find_btn", k)), Sense::click());
                if br.hovered() {
                    painter.circle_filled(
                        b.center(),
                        14.0,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                    );
                }
                painter.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(15.0),
                    TEXT,
                );
                if br.clicked() {
                    if dir == 0 {
                        open = false;
                    } else if !text.is_empty() {
                        commands.push(Command::FindNext(text.clone(), dir));
                    }
                }
            }
        });
    open.then_some(rect)
}

/// Call at the end of a right-click menu's contents: the menu's area then
/// counts as chrome, so clicks on it reach egui instead of the web page.
pub fn mark_popup(ui: &egui::Ui) {
    let rect = ui.min_rect();
    let id = Id::new("lumox_popup_rect");
    let merged = ui
        .ctx()
        .data(|d| d.get_temp::<Rect>(id))
        .map_or(rect, |r| r.union(rect));
    ui.ctx().data_mut(|d| d.insert_temp(id, merged));
}

/// "Private" (or "Guest") pill from the Private mockup. In a normal window it's
/// a button that opens a private window.
/// The space switcher at the start of the tab strip: the space's colour as a
/// glowing dot and its name. Click for the list of spaces, renaming, a new
/// space or deleting this one.
fn space_pill(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    active: usize,
    tabs: &[TabInfo],
    commands: &mut Vec<Command>,
) {
    // Only shown once there's more than one space (Ctrl+K › New space…).
    if settings.spaces.len() < 2 {
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("lumox_space_menu"), false));
        return;
    }
    let Some(space) = settings.spaces.get(active).cloned() else {
        return;
    };
    let color = space_color(space.color);
    let label = truncate(&space.name, 14);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.clone(), FontId::new(12.5, semibold()), TEXT)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(vec2(text_w + 40.0, 30.0), Sense::click());
    let painter = ui.painter().clone();
    let lit = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.2);
    painter.rect_filled(
        rect,
        CornerRadius::same(15),
        with_alpha(color, (22.0 + 20.0 * lit) as u8),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(15),
        Stroke::new(1.0_f32, with_alpha(color, 110)),
        StrokeKind::Inside,
    );
    let dot = pos2(rect.left() + 16.0, rect.center().y);
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 10,
        spread: 0,
        color: with_alpha(color, 200),
    };
    painter.add(g.as_shape(Rect::from_center_size(dot, vec2(8.0, 8.0)), 4u8));
    painter.circle_filled(dot, 4.5, color);
    painter.text(
        pos2(dot.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, semibold()),
        TEXT,
    );
    let open_id = Id::new("lumox_space_menu");
    let mut open: bool = ui.ctx().data(|d| d.get_temp(open_id)).unwrap_or(false);
    if resp.clicked() {
        open = !open;
    }
    if open {
        const ROW: f32 = 40.0;
        let n = settings.spaces.len();
        let menu = Rect::from_min_size(
            rect.left_bottom() + vec2(0.0, 8.0),
            vec2(260.0, 70.0 + n as f32 * ROW + 2.0 * ROW + 16.0),
        );
        egui::Area::new(Id::new("lumox_space_menu_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.min)
            .show(ui.ctx(), |ui| {
                let (r, _) = ui.allocate_exact_size(menu.size(), Sense::hover());
                let painter = ui.painter().clone();
                crate::passwords::glass(&painter, r, 18.0);
                draw_beam(&painter, r, 18.0, ui.input(|i| i.time) as f32, 1.0);
                painter.text(
                    pos2(r.left() + 16.0, r.top() + 20.0),
                    Align2::LEFT_CENTER,
                    "THIS SPACE",
                    FontId::monospace(10.5),
                    TEXT_DIM,
                );
                let field = Rect::from_min_size(
                    pos2(r.left() + 12.0, r.top() + 34.0),
                    vec2(r.width() - 24.0, 32.0),
                );
                painter.rect_filled(field, CornerRadius::same(12), Color32::from_black_alpha(80));
                painter.rect_stroke(
                    field,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, with_alpha(color, 90)),
                    StrokeKind::Inside,
                );
                if let Some(s) = settings.spaces.get_mut(active) {
                    crate::page_controls::bare_edit(
                        ui,
                        field.shrink2(vec2(12.0, 7.0)),
                        "lumox_space_name",
                        &mut s.name,
                        FontId::proportional(13.5),
                    );
                }
                let mut y = field.bottom() + 8.0;
                for k in 0..n {
                    let row =
                        Rect::from_min_size(pos2(r.left() + 6.0, y), vec2(r.width() - 12.0, ROW));
                    let rr = ui.interact(row, Id::new(("lumox_space_row", k)), Sense::click());
                    if rr.hovered() || k == active {
                        painter.rect_filled(
                            row,
                            CornerRadius::same(12),
                            Color32::from_rgba_unmultiplied(
                                255,
                                255,
                                255,
                                if k == active { 16 } else { 10 },
                            ),
                        );
                    }
                    let c = space_color(settings.spaces[k].color);
                    painter.circle_filled(pos2(row.left() + 18.0, row.center().y), 5.0, c);
                    painter.text(
                        pos2(row.left() + 34.0, row.center().y),
                        Align2::LEFT_CENTER,
                        truncate(&settings.spaces[k].name, 22),
                        FontId::proportional(13.5),
                        TEXT,
                    );
                    let count = tabs.iter().filter(|t| t.space == k).count();
                    painter.text(
                        pos2(row.right() - 12.0, row.center().y),
                        Align2::RIGHT_CENTER,
                        count.to_string(),
                        FontId::monospace(11.0),
                        TEXT_DIM,
                    );
                    if rr.clicked() && k != active {
                        commands.push(Command::SwitchSpace(k));
                        open = false;
                    }
                    y += ROW;
                }
                let add = Rect::from_min_size(pos2(r.left() + 6.0, y), vec2(r.width() - 12.0, ROW));
                let ar = ui.interact(add, Id::new("lumox_space_add"), Sense::click());
                if ar.hovered() {
                    painter.rect_filled(
                        add,
                        CornerRadius::same(12),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                    );
                }
                painter.text(
                    pos2(add.left() + 12.0, add.center().y),
                    Align2::LEFT_CENTER,
                    "+  New space",
                    FontId::proportional(13.5),
                    Color32::from_rgb(196, 181, 253),
                );
                if ar.clicked() {
                    commands.push(Command::NewSpace(format!("Space {}", n + 1)));
                    open = false;
                }
                let del =
                    Rect::from_min_size(pos2(r.left() + 6.0, y + ROW), vec2(r.width() - 12.0, ROW));
                if n > 1 {
                    let dr = ui.interact(del, Id::new("lumox_space_del"), Sense::click());
                    if dr.hovered() {
                        painter.rect_filled(
                            del,
                            CornerRadius::same(12),
                            Color32::from_rgba_unmultiplied(244, 63, 94, 30),
                        );
                    }
                    painter.text(
                        pos2(del.left() + 12.0, del.center().y),
                        Align2::LEFT_CENTER,
                        "Delete this space (tabs move to the first)",
                        FontId::proportional(12.5),
                        Color32::from_rgb(251, 113, 133),
                    );
                    if dr.clicked() {
                        commands.push(Command::DeleteSpace(active));
                        open = false;
                    }
                }
                crate::ui::mark_popup(ui);
                let outside = ui.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|p| !r.contains(p) && !rect.contains(p))
                });
                if outside {
                    open = false;
                }
            });
    }
    ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
}

/// Width of the Private/Guest badge: 34 px icon + label + 14 px.
fn mode_pill_width(ui: &egui::Ui) -> f32 {
    let label = if crate::storage::mode() == crate::storage::Mode::Guest {
        "Guest"
    } else {
        "Private"
    };
    34.0 + ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(12.5, semibold()), TEXT)
        .size()
        .x
        + 14.0
}

fn mode_pill(ui: &mut egui::Ui, commands: &mut Vec<Command>) {
    let mode = crate::storage::mode();
    let (label, accent, fg) = match mode {
        crate::storage::Mode::Guest => (
            "Guest",
            Color32::from_rgb(245, 158, 11),
            Color32::from_rgb(253, 230, 138),
        ),
        _ => (
            "Private",
            Color32::from_rgb(168, 85, 247),
            Color32::from_rgb(233, 213, 255),
        ),
    };
    // Sized to its label: 34 px for the icon, then the text, then 14 px.
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(12.5, semibold()), fg)
        .size()
        .x;
    let (r, response) = ui.allocate_exact_size(vec2(34.0 + text_w + 14.0, 30.0), Sense::click());
    let normal = mode == crate::storage::Mode::Normal;
    let response = response.on_hover_text(if normal {
        "Open a private window (Ctrl+Shift+N)"
    } else {
        "Nothing from this window is saved"
    });
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("h"), response.hovered() || !normal, 0.3);
    let painter = ui.painter();
    if hover > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 20,
            spread: 0,
            color: with_alpha(accent, (51.0 * hover) as u8),
        };
        painter.add(g.as_shape(r, 16u8));
    }
    painter.rect_filled(
        r,
        CornerRadius::same(15),
        with_alpha(accent, (31.0 * hover.max(0.4)) as u8),
    );
    painter.rect_stroke(
        r,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, with_alpha(accent, (85.0 * hover.max(0.5)) as u8)),
        StrokeKind::Inside,
    );
    // Eye-with-slash (private) or person (guest).
    let c = pos2(r.left() + 20.0, r.center().y);
    let s = Stroke::new(1.5_f32, fg);
    if mode == crate::storage::Mode::Guest {
        painter.circle_stroke(pos2(c.x, c.y - 2.5), 3.0, s);
        painter.line(
            arc(
                pos2(c.x, c.y + 7.0),
                6.0,
                std::f32::consts::PI,
                std::f32::consts::TAU,
                10,
            ),
            s,
        );
    } else {
        let mut eye = cubic(
            pos2(c.x - 7.0, c.y),
            pos2(c.x - 4.0, c.y - 5.0),
            pos2(c.x + 4.0, c.y - 5.0),
            pos2(c.x + 7.0, c.y),
            8,
        );
        eye.insert(0, pos2(c.x - 7.0, c.y));
        eye.extend(cubic(
            pos2(c.x + 7.0, c.y),
            pos2(c.x + 4.0, c.y + 5.0),
            pos2(c.x - 4.0, c.y + 5.0),
            pos2(c.x - 7.0, c.y),
            8,
        ));
        painter.add(egui::Shape::line(eye, s));
        painter.circle_stroke(c, 2.0, s);
        painter.line_segment([pos2(c.x - 6.0, c.y - 6.0), pos2(c.x + 6.0, c.y + 6.0)], s);
    }
    painter.text(
        pos2(r.left() + 34.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, semibold()),
        fg,
    );
    if normal && response.clicked() {
        commands.push(Command::NewWindow("private".into()));
    }
}

/// The capsule address bar with a beam that runs around its edge.
fn address_bar(
    ui: &mut egui::Ui,
    location: &mut String,
    location_dirty: &mut bool,
    focus_next_frame: &mut bool,
    loading: bool,
    bookmarked: Option<bool>,
    zoom_badge: Option<u32>,
    reader_active: bool,
    cert_error: bool,
) -> AddressOut {
    let height = 42.0;
    // Leave room for shield, extensions, downloads, profile and menu.
    let width = (ui.available_width() - 232.0).max(240.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    // Mockup: 16 px padding, a 14 px icon, a 10 px gap, then the text.
    let icon_c = pos2(rect.left() + 23.0, rect.center().y);
    let lock_rect = Rect::from_center_size(icon_c, Vec2::splat(26.0));
    let star_rect = Rect::from_center_size(
        pos2(rect.right() - 24.0, rect.center().y),
        Vec2::splat(28.0),
    );
    let mut out = AddressOut {
        command: None,
        rect,
        lock_clicked: false,
        star_clicked: false,
        lock_anchor: pos2(lock_rect.left(), rect.bottom() + 10.0),
        star_anchor: pos2(star_rect.right(), rect.bottom() + 10.0),
        reader_clicked: false,
        zoom_clicked: false,
    };
    let painter = ui.painter_at(rect.expand(16.0));
    let radius = height / 2.0;
    let time = ui.input(|i| i.time) as f32;
    let id = Id::new("lumox_location");
    let focused = ui.ctx().memory(|m| m.has_focus(id));

    if focused {
        draw_glow(&painter, rect, radius, time);
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        Color32::from_rgb(10, 10, 13),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, EDGE),
        StrokeKind::Inside,
    );
    // Faster beam while a page is loading.
    draw_beam(
        &painter,
        rect,
        radius,
        time,
        if loading { 3.0 } else { 1.0 },
    );

    // Padlock (green on https, amber and open on http) — clickable for site
    // info — or a magnifier while typing and on the new-tab page.
    let on_site =
        (location.starts_with("https://") || location.starts_with("http://")) && !*location_dirty;
    if on_site {
        let r = ui
            .interact(lock_rect, Id::new("lumox_lock"), Sense::click())
            .on_hover_text("View site information");
        if r.hovered() {
            painter.rect_filled(
                lock_rect,
                CornerRadius::same(13),
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            );
        }
        out.lock_clicked = r.clicked();
        let secure = location.starts_with("https://") && !cert_error;
        let color = if cert_error {
            Color32::from_rgb(248, 113, 113)
        } else if secure {
            Color32::from_rgb(52, 211, 153)
        } else {
            Color32::from_rgb(245, 158, 11)
        };
        // <rect x=5 y=11 w=14 h=10 rx=2/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>, 14 px.
        let k = 14.0 / 24.0;
        let q = |x: f32, y: f32| pos2(icon_c.x + (x - 12.0) * k, icon_c.y + (y - 12.0) * k);
        let s = Stroke::new(1.5_f32, color);
        painter.rect_stroke(
            Rect::from_min_max(q(5.0, 11.0), q(19.0, 21.0)),
            CornerRadius::same(2),
            s,
            StrokeKind::Middle,
        );
        let lift = if secure { 0.0 } else { -2.5 };
        let mut shackle = vec![
            q(8.0, 11.0 + if secure { 0.0 } else { -3.0 }),
            q(8.0, 8.0 + lift),
        ];
        shackle.extend(arc(
            q(12.0, 8.0 + lift),
            4.0 * k,
            std::f32::consts::PI,
            2.0 * std::f32::consts::PI,
            12,
        ));
        if secure {
            shackle.push(q(16.0, 11.0));
        }
        painter.add(egui::Shape::line(shackle, s));
    } else {
        let k = 14.0 / 24.0;
        let q = |x: f32, y: f32| pos2(icon_c.x + (x - 12.0) * k, icon_c.y + (y - 12.0) * k);
        let s = Stroke::new(1.5_f32, Color32::from_rgb(113, 113, 122));
        painter.circle_stroke(q(11.0, 11.0), 7.0 * k, s);
        painter.line_segment([q(20.0, 20.0), q(16.5, 16.5)], s);
    }
    // Star: bookmark this page.
    if let Some(saved) = bookmarked {
        let r = ui
            .interact(star_rect, Id::new("lumox_star"), Sense::click())
            .on_hover_text(if saved {
                "Edit bookmark (Ctrl+D)"
            } else {
                "Bookmark this page (Ctrl+D)"
            });
        let gold = Color32::from_rgb(251, 191, 36);
        if r.hovered() {
            painter.rect_filled(
                star_rect,
                CornerRadius::same(14),
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            );
        }
        let outline = if saved {
            gold
        } else if r.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(161, 161, 170)
        };
        if saved {
            let g = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 14,
                spread: 0,
                color: with_alpha(gold, 90),
            };
            painter.add(g.as_shape(star_rect.shrink(8.0), 6u8));
        }
        star(
            &painter,
            star_rect.center(),
            8.0,
            saved.then_some(gold),
            outline,
        );
        out.star_clicked = r.clicked();
    } else {
        // Pages that can't be bookmarked (new tab, typing) still show the star, dimmed.
        ui.interact(star_rect, Id::new("lumox_star"), Sense::hover())
            .on_hover_text("Open a web page to bookmark it");
        star(
            &painter,
            star_rect.center(),
            8.0,
            None,
            Color32::from_rgb(82, 82, 91),
        );
    }
    // Reader mode (book) and the zoom badge, left of the star, on web pages.
    let mut right = 46.0;
    let on_page = (location.starts_with("https://") || location.starts_with("http://"))
        && !*location_dirty
        && !focused;
    if on_page {
        let book = star_rect.translate(vec2(-32.0, 0.0));
        let r = ui
            .interact(book, Id::new("lumox_reader"), Sense::click())
            .on_hover_text(if reader_active {
                "Leave reader mode (F9)"
            } else {
                "Reader mode (F9)"
            });
        let cyan = Color32::from_rgb(103, 232, 249);
        if r.hovered() || reader_active {
            painter.rect_filled(
                book,
                CornerRadius::same(14),
                if reader_active {
                    with_alpha(cyan, 30)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                },
            );
        }
        let ink = if reader_active {
            cyan
        } else if r.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(161, 161, 170)
        };
        // An open book: two pages meeting at the spine.
        let c = book.center();
        let st = Stroke::new(1.5_f32, ink);
        painter.add(egui::Shape::line(
            vec![
                c + vec2(0.0, -4.5),
                c + vec2(-3.0, -6.0),
                c + vec2(-8.0, -6.0),
                c + vec2(-8.0, 5.0),
                c + vec2(-3.0, 5.0),
                c + vec2(0.0, 6.5),
            ],
            st,
        ));
        painter.add(egui::Shape::line(
            vec![
                c + vec2(0.0, -4.5),
                c + vec2(3.0, -6.0),
                c + vec2(8.0, -6.0),
                c + vec2(8.0, 5.0),
                c + vec2(3.0, 5.0),
                c + vec2(0.0, 6.5),
            ],
            st,
        ));
        painter.line_segment([c + vec2(0.0, -4.5), c + vec2(0.0, 6.5)], st);
        out.reader_clicked = r.clicked();
        right += 32.0;
        if let Some(pct) = zoom_badge {
            let label = format!("{pct}%");
            let w = painter
                .layout_no_wrap(label.clone(), FontId::monospace(11.5), Color32::WHITE)
                .size()
                .x
                + 18.0;
            let badge = Rect::from_center_size(
                pos2(book.left() - 6.0 - w / 2.0, rect.center().y),
                vec2(w, 24.0),
            );
            let z = ui
                .interact(badge, Id::new("lumox_zoom_badge"), Sense::click())
                .on_hover_text("Zoom for this site · click to reset");
            let violet = Color32::from_rgb(167, 139, 250);
            painter.rect(
                badge,
                CornerRadius::same(12),
                with_alpha(violet, if z.hovered() { 46 } else { 26 }),
                Stroke::new(1.0_f32, with_alpha(violet, 120)),
                StrokeKind::Inside,
            );
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(11.5),
                Color32::from_rgb(221, 214, 254),
            );
            out.zoom_clicked = z.clicked();
            right += w + 8.0;
        }
    }
    // The text field: exactly one line tall, centred, starting after the icon.
    let inner = Rect::from_min_max(
        pos2(rect.left() + 40.0, rect.center().y - 10.0),
        pos2(rect.right() - right, rect.center().y + 10.0),
    );
    let mut command = None;
    ui.scope(|ui| {
        // Borderless, transparent text field: the capsule above is the visible frame.
        let visuals = ui.visuals_mut();
        visuals.extreme_bg_color = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);

        let field = ui.put(
            inner,
            egui::TextEdit::singleline(location)
                .id(id)
                .font(FontId::monospace(13.0))
                .text_color(Color32::from_rgb(212, 212, 216))
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center)
                .min_size(inner.size())
                .desired_width(inner.width())
                .hint_text(
                    egui::RichText::new("Search or enter address")
                        .font(FontId::monospace(13.0))
                        .color(Color32::from_rgb(113, 113, 122)),
                ),
        );

        if field.changed() {
            *location_dirty = true;
        }
        let shortcut = ui.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND, Key::L) || i.consume_key(Modifiers::ALT, Key::D)
        });
        if shortcut || *focus_next_frame {
            *focus_next_frame = false;
            field.request_focus();
        }
        if field.gained_focus() {
            if let Some(mut state) = TextEditState::load(ui.ctx(), id) {
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(location.chars().count()),
                )));
                state.store(ui.ctx(), id);
            }
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            *location_dirty = false;
            command = Some(Command::Go(location.clone()));
        }
        let before_menu = location.clone();
        let choice = crate::page_controls::text_menu(&field, id, location, true, false);
        // Paste / Cut / Delete from the menu are edits too (or the next frame
        // would put the page address back).
        if *location != before_menu {
            *location_dirty = true;
        }
        match choice {
            crate::page_controls::TextMenuChoice::PasteAndGo => {
                *location_dirty = false;
                command = Some(Command::Go(location.clone()));
            }
            crate::page_controls::TextMenuChoice::None => {}
        }
    });
    out.command = command;
    out
}

struct AddressOut {
    command: Option<Command>,
    rect: Rect,
    lock_clicked: bool,
    star_clicked: bool,
    lock_anchor: Pos2,
    star_anchor: Pos2,
    reader_clicked: bool,
    zoom_clicked: bool,
}

/// A five-pointed star, filled when `fill` is set.
pub(crate) fn star(
    painter: &egui::Painter,
    c: Pos2,
    r: f32,
    fill: Option<Color32>,
    outline: Color32,
) {
    let points: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            pos2(c.x + rr * a.cos(), c.y + rr * a.sin())
        })
        .collect();
    if let Some(fill) = fill {
        // Fill as triangles from the centre (the star isn't convex).
        for i in 0..10 {
            painter.add(egui::Shape::convex_polygon(
                vec![c, points[i], points[(i + 1) % 10]],
                fill,
                Stroke::NONE,
            ));
        }
    }
    painter.add(egui::Shape::closed_line(
        points,
        Stroke::new(1.6_f32, outline),
    ));
}

// ── Neon effects ─────────────────────────────────────────────────────────────

/// Pick a colour along the cyan → violet → pink spectrum (t wraps every 1.0).
// ── Theme (rim colours, glow strength, motion), set from Settings ─────────────

pub(crate) const PALETTES: [(&str, [Color32; 4]); 4] = [
    ("Spectrum", SPECTRUM),
    (
        "Aurora",
        [
            Color32::from_rgb(16, 185, 129),
            Color32::from_rgb(34, 211, 238),
            Color32::from_rgb(99, 102, 241),
            Color32::from_rgb(16, 185, 129),
        ],
    ),
    (
        "Sunset",
        [
            Color32::from_rgb(244, 63, 94),
            Color32::from_rgb(245, 158, 11),
            Color32::from_rgb(236, 72, 153),
            Color32::from_rgb(244, 63, 94),
        ],
    ),
    (
        "Mono",
        [
            Color32::from_rgb(255, 255, 255),
            Color32::from_rgb(113, 113, 122),
            Color32::from_rgb(228, 228, 231),
            Color32::from_rgb(255, 255, 255),
        ],
    ),
];
static PALETTE: AtomicU8 = AtomicU8::new(0);
static GLOW_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0
static MOTION: AtomicU8 = AtomicU8::new(0);

pub(crate) fn apply_theme(palette: u8, glow: f32, motion: u8) {
    PALETTE.store(palette.min(PALETTES.len() as u8 - 1), Ordering::Relaxed);
    GLOW_BITS.store(glow.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    MOTION.store(motion.min(2), Ordering::Relaxed);
}

/// Glow strength multiplier from Settings › Appearance.
static GLASS: AtomicU8 = AtomicU8::new(26);
static THEME: AtomicU8 = AtomicU8::new(0);

/// Settings › Appearance › Theme.
pub(crate) fn set_theme(theme: u8) {
    THEME.store(theme.min(2), Ordering::Relaxed);
}

/// The browser's background: Black, Midnight (deep navy) or Graphite.
pub(crate) fn theme_bg() -> Color32 {
    match THEME.load(Ordering::Relaxed) {
        1 => Color32::from_rgb(5, 8, 20),
        2 => Color32::from_rgb(18, 18, 21),
        _ => BG,
    }
}

/// Settings › Appearance › Glass blur (0–48): how frosted (opaque) glass panels are.
pub(crate) fn set_glass(blur: u32) {
    GLASS.store(blur.min(48) as u8, Ordering::Relaxed);
}

static GLASS_ON: AtomicBool = AtomicBool::new(true);

/// Real frosted glass is off in Efficiency mode (it costs a little GPU).
pub(crate) fn set_glass_on(on: bool) {
    GLASS_ON.store(on, Ordering::Relaxed);
}

/// How far frosted glass blurs what's behind it, in points (0 = no blur).
pub(crate) fn glass_blur_amount() -> f32 {
    if !GLASS_ON.load(Ordering::Relaxed) {
        return 0.0;
    }
    GLASS.load(Ordering::Relaxed) as f32 * 0.8
}

/// Fill opacity for glass panels from the glass-blur setting.
pub(crate) fn glass_alpha() -> u8 {
    (190.0 + GLASS.load(Ordering::Relaxed) as f32 * 1.35).min(255.0) as u8
}

/// The rim colours in use: the chosen palette, or the private (indigo/purple)
/// and guest (amber) looks from their mockups.
pub(crate) fn palette_colors() -> [Color32; 4] {
    match crate::storage::mode() {
        crate::storage::Mode::Private => [
            Color32::from_rgb(99, 102, 241),
            Color32::from_rgb(168, 85, 247),
            Color32::from_rgb(192, 132, 252),
            Color32::from_rgb(99, 102, 241),
        ],
        crate::storage::Mode::Guest => [
            Color32::from_rgb(245, 158, 11),
            Color32::from_rgb(251, 191, 36),
            Color32::from_rgb(253, 230, 138),
            Color32::from_rgb(245, 158, 11),
        ],
        crate::storage::Mode::Normal => PALETTES[PALETTE.load(Ordering::Relaxed) as usize].1,
    }
}

pub(crate) fn glow_strength() -> f32 {
    f32::from_bits(GLOW_BITS.load(Ordering::Relaxed))
}

/// Animation speed multiplier: Fluid 1, Reduced 0.35, Off 0.
pub(crate) fn motion_scale() -> f32 {
    match MOTION.load(Ordering::Relaxed) {
        0 => 1.0,
        1 => 0.35,
        _ => 0.0,
    }
}

pub(crate) fn spectrum_at(t: f32) -> Color32 {
    let colors = palette_colors();
    let t = t.rem_euclid(1.0) * (colors.len() - 1) as f32;
    let i = t.floor() as usize;
    let f = t - i as f32;
    lerp_color(colors[i], colors[(i + 1).min(colors.len() - 1)], f)
}

/// Blend two colours, alpha included. Color32 is premultiplied, so mixing the
/// raw channels fades correctly (a colour → transparent fades its light, rather
/// than passing through opaque black, which drew dark fringes on rims and glass).
pub(crate) fn lerp_color(a: Color32, b: Color32, f: f32) -> Color32 {
    let f = f.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// The same colour at another opacity (works for translucent inputs too).
/// Where a legal document is: the copy installed beside lumox.exe, or the
/// repository's (a build run from source).
fn legal_url(doc: &str) -> String {
    let file = match doc {
        "LICENSE" => "LICENSE.txt",
        "BRAND" => "BRAND.txt",
        "PRIVACY" => "PRIVACY.txt",
        _ => "THIRD-PARTY-NOTICES.txt",
    };
    let local = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(file)))
        .filter(|p| p.exists())
        .and_then(|p| url::Url::from_file_path(p).ok());
    match local {
        Some(u) => u.to_string(),
        None => {
            let name = match doc {
                "LICENSE" => "LICENSE",
                "BRAND" => "BRAND.md",
                "PRIVACY" => "PRIVACY.md",
                _ => "",
            };
            format!("https://github.com/RedDot-3ND7355/Lumox/blob/lumox-step2/{name}")
        }
    }
}

pub(crate) fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// A soft, breathing halo of spectrum light around a rounded rect.
pub(crate) fn draw_glow(painter: &egui::Painter, rect: Rect, radius: f32, time: f32) {
    let time = time * motion_scale();
    let strength = glow_strength();
    if strength <= 0.01 {
        return;
    }
    // Real soft shadows (blurred), tinted with the spectrum: a wide haze and a tighter halo.
    let breathe = 0.7 + 0.3 * (time * TAU / 3.2).sin();
    let color = spectrum_at(time * 0.08);
    let corner = CornerRadius::same(radius as u8);
    for (blur, spread, alpha) in [(36u8, 2u8, 70.0_f32), (14, 1, 120.0)] {
        let shadow = egui::epaint::Shadow {
            offset: [0, 0],
            blur,
            spread,
            color: with_alpha(color, (alpha * breathe * strength).min(255.0) as u8),
        };
        painter.add(shadow.as_shape(rect, corner));
    }
}

/// A streak of spectrum light travelling around the edge of a rounded rect,
/// like a conic-gradient border: bright at the head, fading to nothing at the tail.
pub(crate) fn draw_beam(painter: &egui::Painter, rect: Rect, radius: f32, time: f32, speed: f32) {
    // Motion: Reduced turns the beam slowly, Off holds it still.
    let time = match MOTION.load(Ordering::Relaxed) {
        0 => time,
        1 => time * 0.4,
        _ => 1.5,
    };
    // The mockups' `.beam`: a faint resting rim, plus a conic gradient
    // (transparent → cyan → violet → pink → transparent) turning once every
    // 6 s, with a blurred copy behind it.
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 23)),
        StrokeKind::Inside,
    );
    let colors = palette_colors();
    let (a, b, c) = (colors[0], colors[1], colors[2]);
    let clear = |col: Color32| with_alpha(col, 0);
    let at = move |f: f32| -> Color32 {
        let deg = f * 360.0;
        match deg {
            d if d < 200.0 => Color32::TRANSPARENT,
            d if d < 250.0 => lerp_color(clear(a), a, (d - 200.0) / 50.0),
            d if d < 295.0 => lerp_color(a, b, (d - 250.0) / 45.0),
            d if d < 330.0 => lerp_color(b, c, (d - 295.0) / 35.0),
            d => lerp_color(c, clear(c), (d - 330.0) / 30.0),
        }
    };
    conic_stroke(painter, rect, radius, time * speed, &at);
}

/// Point at fraction `s` (0..1) along the perimeter of a rounded rectangle, clockwise from the top-left.
fn point_on_rounded_rect(rect: Rect, radius: f32, s: f32) -> Pos2 {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let w = rect.width() - 2.0 * r;
    let h = rect.height() - 2.0 * r;
    let arc = TAU * r / 4.0;
    let total = 2.0 * (w + h) + 4.0 * arc;
    let mut d = s * total;
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());

    // Straight edges and quarter arcs, in order around the shape.
    let corner = |cx: f32, cy: f32, start: f32, d: f32| {
        let a = start + (d / arc) * (TAU / 4.0);
        pos2(cx + r * a.cos(), cy + r * a.sin())
    };
    if d < w {
        return pos2(l + r + d, t);
    }
    d -= w;
    if d < arc {
        return corner(rt - r, t + r, -TAU / 4.0, d);
    }
    d -= arc;
    if d < h {
        return pos2(rt, t + r + d);
    }
    d -= h;
    if d < arc {
        return corner(rt - r, b - r, 0.0, d);
    }
    d -= arc;
    if d < w {
        return pos2(rt - r - d, b);
    }
    d -= w;
    if d < arc {
        return corner(l + r, b - r, TAU / 4.0, d);
    }
    d -= arc;
    if d < h {
        return pos2(l, b - r - d);
    }
    d -= h;
    corner(l + r, t + r, TAU / 2.0, d.min(arc))
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_string()
    }
}

/// The mockups' conic rim: violet → blue → cyan → green → amber → pink → violet.
pub(crate) const RIM: [Color32; 7] = [
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(139, 92, 246),
];

/// Colour at `t` (0..1) along a list of gradient stops.
pub(crate) fn gradient_at(colors: &[Color32], t: f32) -> Color32 {
    if colors.len() < 2 {
        return colors.first().copied().unwrap_or(Color32::WHITE);
    }
    let t = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let i = (t.floor() as usize).min(colors.len() - 2);
    lerp_color(colors[i], colors[i + 1], t - i as f32)
}

/// A rounded rect border coloured like a spinning `conic-gradient` (one turn
/// every 6 s), with a breathing blurred copy behind it — the `.rim` class.
pub(crate) fn conic_rim(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    colors: &[Color32],
    time: f32,
) {
    conic_stroke(painter, rect, radius, time, &|f| gradient_at(colors, f));
}

/// Stroke a rounded rect's edge with a colour that depends on the angle from
/// its centre (like CSS `conic-gradient(from <angle>, …)`), turning once every
/// 6 s, plus a soft breathing glow of the same colours — the `::before` blur.
fn conic_stroke(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    time: f32,
    color_at: &dyn Fn(f32) -> Color32,
) {
    let time = time * motion_scale();
    let spin = time / 6.0;
    let breathe = 0.6 + 0.4 * (time * TAU / 3.2).sin().abs();
    let glow = glow_strength() * 0.7;
    // On the GPU when we can: a crisp rim and a real blurred glow.
    if crate::neon::rim(painter, rect, radius, spin, glow * breathe, color_at) {
        return;
    }
    let c = rect.center();
    // About one segment per 5 px of rim, so wide (maximised) bars stay smooth.
    let n = (((rect.width() + rect.height()) * 2.0 / 5.0) as usize).clamp(96, 1200);
    let edge = rect.shrink(0.75);
    let mut prev = point_on_rounded_rect(edge, radius, 0.0);
    for k in 1..=n {
        let p = point_on_rounded_rect(edge, radius, k as f32 / n as f32);
        let mid = pos2((prev.x + p.x) / 2.0, (prev.y + p.y) / 2.0);
        // CSS conic angles start at the top and go clockwise.
        let a = (mid.x - c.x).atan2(-(mid.y - c.y)) / TAU;
        let col = color_at((a - spin).rem_euclid(1.0));
        if col.a() > 0 {
            if glow > 0.01 {
                for (w, alpha) in [(22.0_f32, 0.05_f32), (12.0, 0.11), (6.0, 0.22)] {
                    let f = (alpha * breathe * glow).min(1.0);
                    painter.line_segment([prev, p], Stroke::new(w, col.gamma_multiply(f)));
                }
            }
            painter.line_segment([prev, p], Stroke::new(1.5_f32, col));
        }
        prev = p;
    }
}

/// A capsule filled with a left-to-right gradient (CSS `linear-gradient(90deg, …)`).
pub(crate) fn gradient_capsule(painter: &egui::Painter, rect: Rect, colors: &[Color32]) {
    // On the GPU: a true capsule, anti-aliased, blended like CSS.
    if crate::neon::gradient(painter, rect, rect.height() / 2.0, 90.0, colors) {
        return;
    }
    // Sample densely inside the two round ends (so they stay round even when
    // the capsule is only a few pixels tall) and evenly along the middle.
    let r = rect.height() / 2.0;
    let cy = rect.center().y;
    let w = rect.width().max(0.001);
    let mut xs: Vec<f32> = Vec::new();
    const CAP: usize = 16;
    const MID: usize = 32;
    let cap = r.min(w / 2.0);
    for k in 0..=CAP {
        let a = std::f32::consts::FRAC_PI_2 * k as f32 / CAP as f32;
        xs.push(rect.left() + cap - cap * a.cos());
    }
    for k in 1..MID {
        xs.push(rect.left() + cap + (w - 2.0 * cap) * k as f32 / MID as f32);
    }
    for k in (0..=CAP).rev() {
        let a = std::f32::consts::FRAC_PI_2 * k as f32 / CAP as f32;
        xs.push(rect.right() - cap + cap * a.cos());
    }
    // Meshes have no anti-aliasing: a smooth capsule underneath gives the
    // round ends a clean edge, and the gradient sits just inside it.
    painter.rect_filled(rect, CornerRadius::same(r as u8), gradient_at(colors, 0.5));
    let r = (r - 0.6).max(0.0);
    let cy = rect.center().y;
    let mut mesh = egui::Mesh::default();
    for (k, &x) in xs.iter().enumerate() {
        let d = if x < rect.left() + cap {
            rect.left() + cap - x
        } else if x > rect.right() - cap {
            x - (rect.right() - cap)
        } else {
            0.0
        };
        let half = (r * r - d.min(r) * d.min(r)).max(0.0).sqrt();
        let col = gradient_at(colors, (x - rect.left()) / w);
        mesh.colored_vertex(pos2(x, cy - half), col);
        mesh.colored_vertex(pos2(x, cy + half), col);
        if k > 0 {
            let i = (2 * k) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// A rounded rect filled with a CSS-style `linear-gradient(<angle>deg, …)`.
/// Where a floating panel (menu, popover) goes when the window is too small
/// for it: moved inside `bounds`, then scaled down — drawing and clicks
/// alike — if it still doesn't fit. Identity when it fits as it is.
pub(crate) fn fit_transform(rect: Rect, bounds: Rect) -> egui::emath::TSTransform {
    if !rect.is_positive() || !bounds.is_positive() {
        return egui::emath::TSTransform::IDENTITY;
    }
    let s = (bounds.width() / rect.width())
        .min(bounds.height() / rect.height())
        .clamp(0.45, 1.0);
    let (w, h) = (rect.width() * s, rect.height() * s);
    let x = rect.min.x.min(bounds.right() - w).max(bounds.left());
    let y = rect.min.y.min(bounds.bottom() - h).max(bounds.top());
    egui::emath::TSTransform::new(vec2(x - s * rect.min.x, y - s * rect.min.y), s)
}

/// Apply `fit` to these floating layers (every frame, so it also resets).
pub(crate) fn fit_layers(
    ctx: &egui::Context,
    layers: &[(egui::Order, &str)],
    fit: egui::emath::TSTransform,
) {
    for (order, id) in layers {
        ctx.set_transform_layer(egui::LayerId::new(*order, Id::new(*id)), fit);
    }
}

pub(crate) fn gradient_rect(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    angle_deg: f32,
    colors: &[Color32],
) {
    if crate::neon::gradient(painter, rect, radius, angle_deg, colors) {
        return;
    }
    let a = angle_deg.to_radians();
    // CSS: 0deg points up, 90deg right (y grows downwards here).
    let dir = vec2(a.sin(), -a.cos());
    let len = (rect.width() * a.sin()).abs() + (rect.height() * a.cos()).abs();
    let c = rect.center();
    let color = |p: Pos2| gradient_at(colors, ((p - c).dot(dir) / len.max(0.001)) + 0.5);
    // Meshes aren't anti-aliased: keep the outline half a pixel inside the
    // (anti-aliased) fill and trace every corner closely, so no hard pixels
    // poke out at the rounded corners.
    let outline = rounded_outline(rect.shrink(0.5), (radius - 0.5).max(0.0));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, color(c));
    for (k, p) in outline.iter().enumerate() {
        mesh.colored_vertex(*p, color(*p));
        let next = (k + 1) % outline.len();
        mesh.add_triangle(0, k as u32 + 1, next as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The outline of a rounded rectangle, clockwise from the top-left corner,
/// with each corner traced in small steps.
pub(crate) fn rounded_outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0)
        .max(0.0);
    let steps = ((r / 2.0).ceil() as usize).clamp(1, 24);
    let centres = [
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (
            pos2(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
        ),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (
            pos2(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
        ),
    ];
    let mut out = Vec::with_capacity(4 * (steps + 1));
    for (c, start) in centres {
        for k in 0..=steps {
            let a = start + (k as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
            out.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    out
}

/// The mockups' `.cb` checkbox (20 px, radius 6). Ticked: a 135° violet→cyan
/// gradient, `0 0 12px #8b5cf699` glow and a white tick, with a springy pop.
/// Unticked: a faint white outline.
pub(crate) fn draw_checkbox(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    id: Id,
    on: bool,
) {
    let violet = Color32::from_rgb(139, 92, 246);
    let cyan = Color32::from_rgb(34, 211, 238);
    let t = ctx.animate_bool_with_time(id.with("cb"), on, 0.35);
    let pop = if on {
        1.0 + 0.12 * (t * std::f32::consts::PI).sin()
    } else {
        1.0
    };
    let cb = Rect::from_center_size(rect.center(), rect.size() * pop);
    if t > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 12,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(
                139,
                92,
                246,
                (153.0 * t * glow_strength().min(1.0)) as u8,
            ),
        };
        painter.add(glow.as_shape(cb, 6u8));
        let a = (255.0 * t) as u8;
        gradient_rect(
            painter,
            cb,
            6.0,
            135.0,
            &[with_alpha(violet, a), with_alpha(cyan, a)],
        );
        // <path d="M5 12l5 5 9-10"/> in a 12 px box, stroke 3.5 → about 1.8 px.
        let c = cb.center();
        let k = 0.5 * pop;
        let q = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
        painter.line(
            vec![q(5.0, 12.0), q(10.0, 17.0), q(19.0, 7.0)],
            Stroke::new(1.9_f32, with_alpha(Color32::WHITE, a)),
        );
    }
    if t < 0.99 {
        painter.rect_stroke(
            cb,
            CornerRadius::same(6),
            Stroke::new(
                1.5_f32,
                Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * (1.0 - t)) as u8),
            ),
            StrokeKind::Inside,
        );
    }
}

/// Servo's cursor for the page, as egui's cursor icon.
pub(crate) fn page_cursor(cursor: servo::Cursor) -> egui::CursorIcon {
    use egui::CursorIcon as E;
    use servo::Cursor as C;
    match cursor {
        C::None => E::None,
        C::Default => E::Default,
        C::Pointer => E::PointingHand,
        C::ContextMenu => E::ContextMenu,
        C::Help => E::Help,
        C::Progress => E::Progress,
        C::Wait => E::Wait,
        C::Cell => E::Cell,
        C::Crosshair => E::Crosshair,
        C::Text => E::Text,
        C::VerticalText => E::VerticalText,
        C::Alias => E::Alias,
        C::Copy => E::Copy,
        C::Move => E::Move,
        C::NoDrop => E::NoDrop,
        C::NotAllowed => E::NotAllowed,
        C::Grab => E::Grab,
        C::Grabbing => E::Grabbing,
        C::EResize => E::ResizeEast,
        C::NResize => E::ResizeNorth,
        C::NeResize => E::ResizeNorthEast,
        C::NwResize => E::ResizeNorthWest,
        C::SResize => E::ResizeSouth,
        C::SeResize => E::ResizeSouthEast,
        C::SwResize => E::ResizeSouthWest,
        C::WResize => E::ResizeWest,
        C::EwResize => E::ResizeHorizontal,
        C::NsResize => E::ResizeVertical,
        C::NeswResize => E::ResizeNeSw,
        C::NwseResize => E::ResizeNwSe,
        C::ColResize => E::ResizeColumn,
        C::RowResize => E::ResizeRow,
        C::AllScroll => E::AllScroll,
        C::ZoomIn => E::ZoomIn,
        C::ZoomOut => E::ZoomOut,
    }
}

/// Which window edge (if any) the pointer is on, for resizing a frameless window.
fn resize_edge(
    screen: Rect,
    pos: Pos2,
) -> Option<(winit::window::ResizeDirection, egui::CursorIcon)> {
    use egui::CursorIcon as C;
    use winit::window::ResizeDirection as D;
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 14.0;
    let left = pos.x - screen.left() <= EDGE;
    let right = screen.right() - pos.x <= EDGE;
    let top = pos.y - screen.top() <= EDGE;
    let bottom = screen.bottom() - pos.y <= EDGE;
    let near_left = pos.x - screen.left() <= CORNER;
    let near_right = screen.right() - pos.x <= CORNER;
    let near_top = pos.y - screen.top() <= CORNER;
    let near_bottom = screen.bottom() - pos.y <= CORNER;
    Some(match () {
        _ if (top && near_left) || (left && near_top) => (D::NorthWest, C::ResizeNorthWest),
        _ if (top && near_right) || (right && near_top) => (D::NorthEast, C::ResizeNorthEast),
        _ if (bottom && near_left) || (left && near_bottom) => (D::SouthWest, C::ResizeSouthWest),
        _ if (bottom && near_right) || (right && near_bottom) => (D::SouthEast, C::ResizeSouthEast),
        _ if top => (D::North, C::ResizeNorth),
        _ if bottom => (D::South, C::ResizeSouth),
        _ if left => (D::West, C::ResizeWest),
        _ if right => (D::East, C::ResizeEast),
        _ => return None,
    })
}
