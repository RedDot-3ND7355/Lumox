//! Lumox browser chrome: the tab strip and toolbar, drawn with egui on top of
//! the same OpenGL context Servo renders into.
//!
//! The rendering approach (Servo draws into an offscreen framebuffer, egui draws
//! the chrome and blits that framebuffer into the space left over) follows
//! Servo's own servoshell (ports/servoshell/desktop/gui.rs, MPL-2.0).

use std::f32::consts::TAU;
use std::rc::Rc;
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

use crate::history::History;
use crate::history_window::HistoryWindow;
use crate::passwords::PasswordManager;
use crate::settings::{Settings, Stats};
use crate::sidebar::{Panel as SidePanel, Sidebar};
use crate::vault::Vault;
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
    /// Cleaner: clear the chosen kinds of browsing data.
    Clean {
        cache: bool,
        cookies: bool,
        site_storage: bool,
        history: bool,
    },
}

/// Snapshot of one tab for drawing.
pub struct TabInfo {
    pub title: String,
    pub loading: bool,
    /// Unloaded by the tab freezer.
    pub frozen: bool,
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
    /// Where the web page is drawn, in logical pixels.
    content_rect: Rect,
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
            content_rect: Rect::NOTHING,
        }
    }

    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> EventResponse {
        self.egui.on_window_event(window, event)
    }

    pub fn has_keyboard_focus(&self) -> bool {
        self.egui.egui_ctx.memory(|m| m.focused().is_some())
    }

    pub fn surrender_focus(&self) {
        self.egui.egui_ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    pub fn focus_location(&mut self) {
        self.focus_location_next_frame = true;
    }

    /// Is this point (logical px) on Lumox's UI rather than on the web page?
    pub fn is_chrome_at(&self, x: f32, y: f32) -> bool {
        let p = pos2(x, y);
        self.passwords.is_open()
            || self.history_window.is_open()
            || !self.content_rect.contains(p)
            || self.sidebar.covers(p)
    }

    pub fn open_passwords(&mut self) {
        self.history_window.close();
        self.passwords.open();
    }

    pub fn open_history(&mut self) {
        self.passwords.close();
        self.history_window.open();
    }

    /// Top-left corner of the web page, in logical px.
    pub fn content_origin(&self) -> (f32, f32) {
        (self.content_rect.min.x, self.content_rect.min.y)
    }

    pub fn close_sidebar_panel(&mut self) {
        self.sidebar.close_panel();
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
    ) -> Vec<Command> {
        self.rendering_context
            .make_current()
            .expect("Could not make RenderingContext current");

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
            ..
        } = self;

        egui.run(window, |ctx| {
            // ── Tab strip ────────────────────────────────────────────────────
            let strip = egui::Frame::default().fill(BG).inner_margin(egui::Margin {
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
                        for (index, tab) in tabs.iter().enumerate() {
                            if let Some(cmd) = tab_pill(ui, index, tab, index == active) {
                                commands.push(cmd);
                            }
                        }
                        if icon_button(ui, "+", "New tab").clicked() {
                            commands.push(Command::NewTab);
                        }
                    });
                });

            // ── Toolbar ──────────────────────────────────────────────────────
            let bar = egui::Frame::default().fill(BG).inner_margin(egui::Margin {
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
                            .add_enabled_ui(can_go_back, |ui| icon_button(ui, "⏴", "Back"))
                            .inner
                            .clicked()
                        {
                            *location_dirty = false;
                            commands.push(Command::Back);
                        }
                        if ui
                            .add_enabled_ui(can_go_forward, |ui| icon_button(ui, "⏵", "Forward"))
                            .inner
                            .clicked()
                        {
                            *location_dirty = false;
                            commands.push(Command::Forward);
                        }
                        if icon_button(ui, "↻", "Reload").clicked() {
                            *location_dirty = false;
                            commands.push(Command::Reload);
                        }
                        ui.add_space(8.0);

                        let loading =
                            matches!(load_status, LoadStatus::Started | LoadStatus::HeadParsed);
                        if let Some(cmd) = address_bar(
                            ui,
                            location,
                            location_dirty,
                            focus_location_next_frame,
                            loading,
                        ) {
                            commands.push(cmd);
                        }
                        ui.add_space(6.0);
                        ui.menu_button(egui::RichText::new("•••").size(13.0), |ui| {
                            ui.set_min_width(220.0);
                            if ui.button("New tab              Ctrl+T").clicked() {
                                commands.push(Command::NewTab);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Password manager").clicked() {
                                commands.push(Command::OpenPasswords);
                                ui.close();
                            }
                            if ui.button("History                Ctrl+H").clicked() {
                                commands.push(Command::OpenHistory);
                                ui.close();
                            }
                            if ui.button("Cleaner").clicked() {
                                sidebar.open_panel(SidePanel::Cleaner);
                                ui.close();
                            }
                            if ui.button("Tab freezer").clicked() {
                                sidebar.open_panel(SidePanel::Freezer);
                                ui.close();
                            }
                            if ui.button("Shields").clicked() {
                                sidebar.open_panel(SidePanel::Shields);
                                ui.close();
                            }
                            ui.separator();
                            let pin_label = if settings.sidebar_pinned {
                                "Auto-hide sidebar"
                            } else {
                                "Keep sidebar open"
                            };
                            if ui.button(pin_label).clicked() {
                                settings.sidebar_pinned = !settings.sidebar_pinned;
                                ui.close();
                            }
                        });
                    });
                });
            *toolbar_height = toolbar.response.rect.max.y;

            // ── Sidebar (overlays the page; narrows it when pinned) ──────────
            let below_toolbar = ctx.available_rect_before_wrap();
            let reserved = sidebar.show(
                ctx,
                below_toolbar,
                settings,
                stats,
                tabs,
                active,
                &mut commands,
            );

            // ── Web content ──────────────────────────────────────────────────
            let mut content_rect = below_toolbar;
            content_rect.min.x += reserved;
            *content_rect_out = content_rect;

            // ── Password manager (modal glass window) ────────────────────────
            let screen = Rect::from_min_max(pos2(0.0, 0.0), below_toolbar.max);
            passwords.show(ctx, screen, vault);
            history_window.show(ctx, screen, history, &mut commands);
            let scale = ctx.pixels_per_point();
            if let Some(webview) = active_webview {
                // Size of the page area in device pixels.
                let wanted_width: f32 = content_rect.width() * scale;
                let wanted_height: f32 = content_rect.height() * scale;
                let current = webview.size();
                if (wanted_width - current.width).abs() > 0.5
                    || (wanted_height - current.height).abs() > 0.5
                {
                    webview.resize(winit::dpi::PhysicalSize::new(
                        wanted_width.max(1.0) as u32,
                        wanted_height.max(1.0) as u32,
                    ));
                }
                webview.paint();
            }

            if let Some(render_to_parent) = rendering_context.render_to_parent_callback() {
                ctx.layer_painter(LayerId::background()).add(PaintCallback {
                    rect: content_rect,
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

            // Keep the beams moving.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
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

fn lumox_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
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
    v
}

// ── Widgets ──────────────────────────────────────────────────────────────────

fn icon_button(ui: &mut egui::Ui, glyph: &str, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(glyph).size(16.0))
            .frame(false)
            .min_size(Vec2::splat(34.0)),
    )
    .on_hover_text(label)
}

/// One tab: a rounded pill. The active tab gets the spectrum glow and travelling beam.
fn tab_pill(ui: &mut egui::Ui, index: usize, tab: &TabInfo, active: bool) -> Option<Command> {
    let (rect, response) = ui.allocate_exact_size(vec2(220.0, 38.0), Sense::click());
    let painter = ui.painter_at(rect.expand(16.0));
    let radius = 13.0;
    let time = ui.input(|i| i.time) as f32;

    if active {
        draw_glow(&painter, rect, radius, time);
        painter.rect_filled(rect, CornerRadius::same(radius as u8), SURFACE);
        draw_beam(&painter, rect, radius, time, 1.4);
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(radius as u8), SURFACE_HOVER);
    }

    // Favicon stand-in: a small glowing dot (spinner tint while loading).
    let dot_center = pos2(rect.left() + 18.0, rect.center().y);
    let dot_color = if tab.loading {
        spectrum_at(time * 0.8)
    } else {
        TEXT_DIM
    };
    painter.circle_filled(dot_center, 4.0, dot_color);

    // Title.
    let title_color = if active { TEXT } else { TEXT_DIM };
    let title_rect = Rect::from_min_max(
        pos2(rect.left() + 32.0, rect.top()),
        pos2(rect.right() - 30.0, rect.bottom()),
    );
    let galley = ui.painter().layout(
        truncate(&tab.title, 26),
        FontId::proportional(13.0),
        title_color,
        title_rect.width(),
    );
    painter.galley(
        pos2(title_rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        title_color,
    );

    // Close "×".
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - 16.0, rect.center().y),
        Vec2::splat(20.0),
    );
    let close = ui.interact(
        close_rect,
        Id::new(("lumox_tab_close", index)),
        Sense::click(),
    );
    if close.hovered() {
        painter.circle_filled(
            close_rect.center(),
            10.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        );
    }
    painter.text(
        close_rect.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(15.0),
        TEXT_DIM,
    );

    if close.clicked() {
        Some(Command::CloseTab(index))
    } else if response.clicked() {
        Some(Command::ActivateTab(index))
    } else {
        None
    }
}

/// The capsule address bar with a beam that runs around its edge.
fn address_bar(
    ui: &mut egui::Ui,
    location: &mut String,
    location_dirty: &mut bool,
    focus_next_frame: &mut bool,
    loading: bool,
) -> Option<Command> {
    let height = 42.0;
    let width = ui.available_width() - 48.0; // leave room for the ⋮ menu
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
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

    let inner = rect.shrink2(vec2(18.0, 8.0));
    let mut command = None;
    ui.scope(|ui| {
        // Borderless, transparent text field: the capsule above is the visible frame.
        let visuals = ui.visuals_mut();
        visuals.extreme_bg_color = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.selection.stroke = Stroke::NONE;

        let field = ui.put(
            inner,
            egui::TextEdit::singleline(location)
                .id(id)
                .font(FontId::monospace(13.5))
                .desired_width(inner.width())
                .hint_text("Search or enter address"),
        );

        if field.changed() {
            *location_dirty = true;
        }
        let shortcut = ui.input(|i| {
            i.clone().consume_key(Modifiers::COMMAND, Key::L)
                || i.clone().consume_key(Modifiers::ALT, Key::D)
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
    });
    command
}

// ── Neon effects ─────────────────────────────────────────────────────────────

/// Pick a colour along the cyan → violet → pink spectrum (t wraps every 1.0).
pub(crate) fn spectrum_at(t: f32) -> Color32 {
    let t = t.rem_euclid(1.0) * (SPECTRUM.len() - 1) as f32;
    let i = t.floor() as usize;
    let f = t - i as f32;
    lerp_color(SPECTRUM[i], SPECTRUM[(i + 1).min(SPECTRUM.len() - 1)], f)
}

pub(crate) fn lerp_color(a: Color32, b: Color32, f: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub(crate) fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// A soft, breathing halo of spectrum light around a rounded rect.
pub(crate) fn draw_glow(painter: &egui::Painter, rect: Rect, radius: f32, time: f32) {
    // Real soft shadows (blurred), tinted with the spectrum: a wide haze and a tighter halo.
    let breathe = 0.7 + 0.3 * (time * TAU / 3.2).sin();
    let color = spectrum_at(time * 0.08);
    let corner = CornerRadius::same(radius as u8);
    for (blur, spread, alpha) in [(36u8, 2u8, 70.0_f32), (14, 1, 120.0)] {
        let shadow = egui::epaint::Shadow {
            offset: [0, 0],
            blur,
            spread,
            color: with_alpha(color, (alpha * breathe) as u8),
        };
        painter.add(shadow.as_shape(rect, corner));
    }
}

/// A streak of spectrum light travelling around the edge of a rounded rect,
/// like a conic-gradient border: bright at the head, fading to nothing at the tail.
pub(crate) fn draw_beam(painter: &egui::Painter, rect: Rect, radius: f32, time: f32, speed: f32) {
    // Faint resting rim.
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
        StrokeKind::Inside,
    );
    let edge = rect.shrink(0.75);
    let head = (time * 0.14 * speed).rem_euclid(1.0);
    // The streak covers 30% of the perimeter, drawn as many short overlapping segments.
    const LENGTH: f32 = 0.30;
    const SEGMENTS: usize = 90;
    let mut previous = point_on_rounded_rect(edge, radius, (head - LENGTH).rem_euclid(1.0));
    for k in 1..=SEGMENTS {
        let t = k as f32 / SEGMENTS as f32; // 0 at the tail, 1 at the head
        let s = (head - LENGTH + LENGTH * t).rem_euclid(1.0);
        let p = point_on_rounded_rect(edge, radius, s);
        // cyan → violet → pink along the streak, easing in from the tail.
        let color = spectrum_at(t * 0.66);
        let fade = t * t;
        for (width, alpha) in [(10.0_f32, 18.0_f32), (5.0, 50.0), (2.0, 255.0)] {
            painter.line_segment(
                [previous, p],
                Stroke::new(width, with_alpha(color, (alpha * fade) as u8)),
            );
        }
        previous = p;
    }
    // A soft bloom where the head is.
    let head_point = previous;
    let bloom = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 16,
        spread: 0,
        color: with_alpha(spectrum_at(0.66), 120),
    };
    painter.add(bloom.as_shape(Rect::from_center_size(head_point, Vec2::splat(6.0)), 3u8));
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
