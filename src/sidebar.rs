//! The Lumox liquid sidebar: an auto-hiding neon rail on the left edge with four
//! panels (Control, Cleaner, Tab freezer, Shields).
//!
//! Drawn as egui overlay areas on top of the page. When pinned, the page is
//! narrowed so the rail never covers it.

use std::f32::consts::TAU;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};

use crate::settings::{Settings, Stats};
use crate::ui::{
    draw_beam, draw_glow, spectrum_at, truncate, with_alpha, Command, TabInfo, TEXT, TEXT_DIM,
};

/// Width of the icon rail in logical pixels.
pub const RAIL_WIDTH: f32 = 72.0;
/// Width of the invisible hover strip that reveals the rail when it is hidden.
const EDGE_WIDTH: f32 = 8.0;
const PANEL_WIDTH: f32 = 340.0;
const ICON_SPACING: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Control,
    Cleaner,
    Freezer,
    Shields,
}

const PANELS: [(Panel, &str, Color32); 4] = [
    (Panel::Control, "Control", Color32::from_rgb(34, 211, 238)),
    (Panel::Cleaner, "Cleaner", Color32::from_rgb(232, 121, 249)),
    (
        Panel::Freezer,
        "Tab freezer",
        Color32::from_rgb(125, 211, 252),
    ),
    (Panel::Shields, "Shields", Color32::from_rgb(52, 211, 153)),
];

pub struct Sidebar {
    panel: Option<Panel>,
    /// Screen areas the sidebar covered last frame (logical px), for input routing.
    covered: Vec<Rect>,
    // Cleaner choices.
    clean_cache: bool,
    clean_cookies: bool,
    clean_site_storage: bool,
    clean_history: bool,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            panel: None,
            covered: Vec::new(),
            clean_cache: true,
            clean_cookies: false,
            clean_site_storage: false,
            clean_history: false,
        }
    }
}

impl Sidebar {
    /// Is the pointer (logical px) over any part of the sidebar?
    pub fn covers(&self, pos: Pos2) -> bool {
        self.covered.iter().any(|r| r.contains(pos))
    }

    pub fn close_panel(&mut self) {
        self.panel = None;
    }

    pub fn open_panel(&mut self, panel: Panel) {
        self.panel = Some(panel);
    }

    /// Draw the sidebar. `area` is the region below the toolbar, in logical px.
    /// Returns how much width the page should give up (non-zero only when pinned).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        settings: &mut Settings,
        stats: &Stats,
        tabs: &[TabInfo],
        active: usize,
        commands: &mut Vec<Command>,
    ) -> f32 {
        let time = ctx.input(|i| i.time) as f32;
        let pointer = ctx.pointer_hover_pos();
        let active_downloads = stats.active_downloads;

        // ── Open / auto-hide ────────────────────────────────────────────────
        let edge = Rect::from_min_size(area.min, vec2(EDGE_WIDTH, area.height()));
        let hovering = pointer.is_some_and(|p| edge.contains(p) || self.covers(p));
        let open = settings.sidebar_pinned || self.panel.is_some() || hovering;
        let linear = ctx.animate_bool_with_time(Id::new("lumox_rail_open"), open, 0.38);
        let t = back_out(linear);

        self.covered.clear();
        if !settings.sidebar_pinned {
            self.covered.push(edge);
        }

        // Breathing neon line on the edge while the rail is hidden.
        let fade = (1.0 - linear).clamp(0.0, 1.0);
        if fade > 0.01 {
            let painter =
                ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("lumox_edge")));
            let breathe = 0.6 + 0.4 * (time * TAU / 3.0).sin();
            let h = area.height() * 0.4 * (0.85 + 0.15 * breathe);
            let top = area.center().y - h / 2.0;
            let steps = 64;
            for k in 0..steps {
                let y0 = top + h * k as f32 / steps as f32;
                let y1 = top + h * (k + 1) as f32 / steps as f32;
                let c = spectrum_at(k as f32 / steps as f32 + time * 0.12);
                let x = area.left() + 3.5;
                painter.line_segment(
                    [pos2(x, y0), pos2(x, y1)],
                    Stroke::new(6.0_f32, with_alpha(c, (40.0 * fade * breathe) as u8)),
                );
                painter.line_segment(
                    [pos2(x, y0), pos2(x, y1)],
                    Stroke::new(2.5_f32, with_alpha(c, (230.0 * fade) as u8)),
                );
            }
        }

        if linear <= 0.01 {
            return 0.0;
        }

        // ── Icon rail ───────────────────────────────────────────────────────
        let rail_rect = Rect::from_min_size(
            pos2(
                area.left() + 8.0 - (RAIL_WIDTH + 12.0) * (1.0 - t),
                area.top() + 8.0,
            ),
            vec2(RAIL_WIDTH - 8.0, area.height() - 16.0),
        );
        self.covered.push(rail_rect.expand(4.0));

        egui::Area::new(Id::new("lumox_rail"))
            .order(Order::Foreground)
            .fixed_pos(rail_rect.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(rail_rect.size(), Sense::hover());
                let painter = ui.painter();
                glass(painter, rect, 22.0, linear);

                // Liquid selection blob: a fast head and a slow tail, drawn as one stretched shape.
                let first = rect.top() + 14.0;
                let index = self
                    .panel
                    .and_then(|p| PANELS.iter().position(|(q, _, _)| *q == p));
                let target = first + index.unwrap_or(0) as f32 * ICON_SPACING;
                let head = ctx.animate_value_with_time(Id::new("lumox_blob_head"), target, 0.22);
                let tail = ctx.animate_value_with_time(Id::new("lumox_blob_tail"), target, 0.6);
                let blob_alpha =
                    ctx.animate_bool_with_time(Id::new("lumox_blob_on"), index.is_some(), 0.25);
                if blob_alpha > 0.01 {
                    let color = index.map(|i| PANELS[i].2).unwrap_or(TEXT);
                    let x = rect.center().x;
                    let top = head.min(tail);
                    let bottom = head.max(tail) + 46.0;
                    let stretch = (head - tail).abs();
                    let waist = (46.0 - stretch * 0.25).clamp(30.0, 46.0);
                    let blob = Rect::from_min_max(
                        pos2(x - waist / 2.0, top),
                        pos2(x + waist / 2.0, bottom),
                    );
                    painter.rect_filled(
                        blob,
                        CornerRadius::same(15),
                        with_alpha(Color32::from_rgb(42, 31, 77), (255.0 * blob_alpha) as u8),
                    );
                    let core = Rect::from_center_size(pos2(x, head + 23.0), Vec2::splat(46.0));
                    painter.rect_filled(
                        core,
                        CornerRadius::same(15),
                        with_alpha(Color32::from_rgb(52, 38, 96), (255.0 * blob_alpha) as u8),
                    );
                    for (grow, a) in [(6.0, 18.0), (3.0, 36.0)] {
                        painter.rect_stroke(
                            core.expand(grow),
                            CornerRadius::same((15.0 + grow) as u8),
                            Stroke::new(2.0_f32, with_alpha(color, (a * blob_alpha) as u8)),
                            StrokeKind::Middle,
                        );
                    }
                }

                for (i, (panel, name, color)) in PANELS.iter().enumerate() {
                    let center = pos2(rect.center().x, first + 23.0 + i as f32 * ICON_SPACING);
                    let hit = Rect::from_center_size(center, Vec2::splat(46.0));
                    let response = ui
                        .interact(hit, Id::new(("lumox_rail_icon", i)), Sense::click())
                        .on_hover_text(*name);
                    let selected = self.panel == Some(*panel);
                    let lift = if response.hovered() { 1.12 } else { 1.0 };
                    let stroke_color = if selected {
                        *color
                    } else if response.hovered() {
                        TEXT
                    } else {
                        TEXT_DIM
                    };
                    if selected {
                        for (w, a) in [(7.0_f32, 30u8), (4.0_f32, 70)] {
                            draw_icon(
                                painter,
                                *panel,
                                center,
                                11.0 * lift,
                                Stroke::new(w, with_alpha(*color, a)),
                            );
                        }
                    }
                    draw_icon(
                        painter,
                        *panel,
                        center,
                        11.0 * lift,
                        Stroke::new(1.9_f32, stroke_color),
                    );
                    if response.clicked() {
                        self.panel = if selected { None } else { Some(*panel) };
                    }
                }

                // Password manager shortcut, under the panel icons.
                let key_center = pos2(
                    rect.center().x,
                    first + 23.0 + PANELS.len() as f32 * ICON_SPACING + 14.0,
                );
                painter.line_segment(
                    [
                        pos2(rect.center().x - 14.0, key_center.y - 30.0),
                        pos2(rect.center().x + 14.0, key_center.y - 30.0),
                    ],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                );
                let key = ui
                    .interact(
                        Rect::from_center_size(key_center, Vec2::splat(46.0)),
                        Id::new("lumox_rail_passwords"),
                        Sense::click(),
                    )
                    .on_hover_text("Password manager");
                let key_color = if key.hovered() {
                    Color32::from_rgb(196, 181, 253)
                } else {
                    TEXT_DIM
                };
                if key.hovered() {
                    draw_key(
                        painter,
                        key_center,
                        Stroke::new(6.0_f32, with_alpha(Color32::from_rgb(139, 92, 246), 50)),
                    );
                }
                draw_key(painter, key_center, Stroke::new(1.9_f32, key_color));
                if key.clicked() {
                    commands.push(Command::OpenPasswords);
                }

                // History shortcut, under the key.
                let clock_center = pos2(key_center.x, key_center.y + ICON_SPACING);
                let clock = ui
                    .interact(
                        Rect::from_center_size(clock_center, Vec2::splat(46.0)),
                        Id::new("lumox_rail_history"),
                        Sense::click(),
                    )
                    .on_hover_text("History (Ctrl+H)");
                let clock_color = if clock.hovered() {
                    Color32::from_rgb(196, 181, 253)
                } else {
                    TEXT_DIM
                };
                if clock.hovered() {
                    draw_clock(
                        painter,
                        clock_center,
                        Stroke::new(6.0_f32, with_alpha(Color32::from_rgb(139, 92, 246), 50)),
                    );
                }
                draw_clock(painter, clock_center, Stroke::new(1.9_f32, clock_color));
                if clock.clicked() {
                    commands.push(Command::OpenHistory);
                }

                // Download manager shortcut, under the clock.
                let dl_center = pos2(clock_center.x, clock_center.y + ICON_SPACING);
                let dl = ui
                    .interact(
                        Rect::from_center_size(dl_center, Vec2::splat(46.0)),
                        Id::new("lumox_rail_downloads"),
                        Sense::click(),
                    )
                    .on_hover_text("Downloads (Ctrl+J)");
                let dl_color = if dl.hovered() {
                    Color32::from_rgb(196, 181, 253)
                } else {
                    TEXT_DIM
                };
                if dl.hovered() {
                    draw_download(
                        painter,
                        dl_center,
                        Stroke::new(6.0_f32, with_alpha(Color32::from_rgb(139, 92, 246), 50)),
                    );
                }
                draw_download(painter, dl_center, Stroke::new(1.9_f32, dl_color));
                // A small glowing dot while something is downloading.
                if active_downloads > 0 {
                    let dot = pos2(dl_center.x + 9.0, dl_center.y - 9.0);
                    painter.circle_filled(
                        dot,
                        6.0,
                        with_alpha(Color32::from_rgb(34, 211, 238), 60),
                    );
                    painter.circle_filled(dot, 3.5, Color32::from_rgb(34, 211, 238));
                }
                if dl.clicked() {
                    commands.push(Command::OpenPage(crate::pages::PageKind::Downloads));
                }

                // Pin (auto-hide on/off) at the bottom.
                let pin_center = pos2(rect.center().x, rect.bottom() - 30.0);
                let pin = ui
                    .interact(
                        Rect::from_center_size(pin_center, Vec2::splat(40.0)),
                        Id::new("lumox_pin"),
                        Sense::click(),
                    )
                    .on_hover_text(if settings.sidebar_pinned {
                        "Auto-hide sidebar"
                    } else {
                        "Keep sidebar open"
                    });
                let pin_color = if settings.sidebar_pinned {
                    Color32::from_rgb(196, 181, 253)
                } else {
                    TEXT_DIM
                };
                if settings.sidebar_pinned {
                    painter.circle_filled(
                        pin_center,
                        16.0,
                        with_alpha(Color32::from_rgb(139, 92, 246), 40),
                    );
                }
                draw_pin(painter, pin_center, Stroke::new(1.9_f32, pin_color));
                if pin.clicked() {
                    settings.sidebar_pinned = !settings.sidebar_pinned;
                }
            });

        // ── Panel ───────────────────────────────────────────────────────────
        if let Some(panel) = self.panel {
            let panel_rect = Rect::from_min_size(
                pos2(rail_rect.right() + 12.0, rail_rect.top()),
                vec2(PANEL_WIDTH, rail_rect.height()),
            );
            self.covered.push(panel_rect.expand(6.0));
            let appear =
                ctx.animate_bool_with_time(Id::new(("lumox_panel", panel as u8)), true, 0.3);

            egui::Area::new(Id::new("lumox_panel_area"))
                .order(Order::Foreground)
                .fixed_pos(panel_rect.min - vec2(18.0 * (1.0 - appear), 0.0))
                .show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(panel_rect.size(), Sense::hover());
                    let painter = ui.painter().clone();
                    draw_glow(&painter, rect, 24.0, time);
                    glass(&painter, rect, 24.0, appear);
                    draw_beam(&painter, rect, 24.0, time, 1.0);

                    let inner = rect.shrink(20.0);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        ui.set_width(inner.width());
                        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
                        match panel {
                            Panel::Control => control_panel(ui, settings, tabs),
                            Panel::Cleaner => self.cleaner_panel(ui, stats, commands),
                            Panel::Freezer => freezer_panel(ui, settings, tabs, active, commands),
                            Panel::Shields => shields_panel(ui, settings, stats),
                        }
                    });
                });
        }

        if settings.sidebar_pinned {
            RAIL_WIDTH + 4.0
        } else {
            0.0
        }
    }

    fn cleaner_panel(&mut self, ui: &mut egui::Ui, stats: &Stats, commands: &mut Vec<Command>) {
        heading(ui, "Cleaner", "Clear what you pick");
        let cache_note = format!("{} cached responses", stats.http_cache_entries);
        let sites_note = format!("{} sites with saved data", stats.sites_with_data);
        neon_check(ui, &mut self.clean_cache, "Cache", &cache_note);
        neon_check(
            ui,
            &mut self.clean_cookies,
            "Cookies",
            "Signs you out of most sites",
        );
        neon_check(
            ui,
            &mut self.clean_site_storage,
            "Site storage",
            &sites_note,
        );
        neon_check(
            ui,
            &mut self.clean_history,
            "Browsing history",
            "Every page in the History window",
        );
        ui.add_space(6.0);
        let any =
            self.clean_cache || self.clean_cookies || self.clean_site_storage || self.clean_history;
        if neon_button(ui, "Clean selected", any).clicked() {
            commands.push(Command::Clean {
                cache: self.clean_cache,
                cookies: self.clean_cookies,
                site_storage: self.clean_site_storage,
                history: self.clean_history,
            });
        }
        if let Some(done) = &stats.last_clean {
            ui.label(
                RichText::new(done)
                    .size(12.5)
                    .color(Color32::from_rgb(110, 231, 183)),
            );
        }
        ui.add_space(4.0);
        note(ui, "Download cleanup arrives with the Downloads page.");
    }
}

fn control_panel(ui: &mut egui::Ui, settings: &mut Settings, tabs: &[TabInfo]) {
    heading(ui, "Control", "Limiters");
    let loaded = tabs.iter().filter(|t| !t.frozen).count();

    card(ui, |ui| {
        neon_switch(
            ui,
            &mut settings.tab_limit_enabled,
            "RAM saver",
            "Freeze the least-used tabs beyond a limit",
        );
        ui.add_enabled_ui(settings.tab_limit_enabled, |ui| {
            crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_tablimit",
                &mut settings.tab_limit,
                2,
                30,
                220.0,
                " tabs",
            );
        });
        meter(
            ui,
            loaded as f32 / settings.tab_limit.max(1) as f32,
            Color32::from_rgb(34, 211, 238),
        );
        ui.label(
            RichText::new(format!("{loaded} of {} tabs loaded", tabs.len()))
                .size(12.5)
                .color(TEXT_DIM),
        );
    });
    card(ui, |ui| {
        neon_switch(
            ui,
            &mut settings.low_cpu_priority,
            "CPU limiter",
            "Run Lumox at lower priority so games and apps come first",
        );
    });
    card(ui, |ui| {
        let mut off = false;
        ui.add_enabled_ui(false, |ui| {
            neon_switch(ui, &mut off, "Network limiter", "Coming in a later build");
        });
    });
}

fn freezer_panel(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    tabs: &[TabInfo],
    active: usize,
    commands: &mut Vec<Command>,
) {
    let frozen = tabs.iter().filter(|t| t.frozen).count();
    heading(ui, "Tab freezer", &format!("{frozen} frozen"));
    card(ui, |ui| {
        neon_switch(
            ui,
            &mut settings.auto_freeze,
            "Freeze idle tabs",
            "Unloads background tabs to free memory. They reload when opened.",
        );
        ui.add_enabled_ui(settings.auto_freeze, |ui| {
            crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_freeze",
                &mut settings.freeze_after_minutes,
                1,
                60,
                220.0,
                " min",
            );
        });
    });
    egui::ScrollArea::vertical()
        .max_height(ui.available_height() - 10.0)
        .show(ui, |ui| {
            for (i, tab) in tabs.iter().enumerate() {
                let ice = Color32::from_rgb(125, 211, 252);
                let fill = if tab.frozen {
                    with_alpha(ice, 20)
                } else {
                    Color32::from_rgba_unmultiplied(0, 0, 0, 70)
                };
                let stroke = if tab.frozen {
                    with_alpha(ice, 90)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                };
                egui::Frame::default()
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, stroke))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let state = if i == active {
                                "Active"
                            } else if tab.frozen {
                                "Frozen"
                            } else {
                                "Loaded"
                            };
                            let color = if tab.frozen { ice } else { TEXT };
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(truncate(&tab.title, 28))
                                        .size(13.5)
                                        .color(color),
                                );
                                ui.label(
                                    RichText::new(state).size(11.5).monospace().color(TEXT_DIM),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if i != active {
                                        let label = if tab.frozen { "Wake" } else { "Freeze" };
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new(label).size(12.0))
                                                    .corner_radius(CornerRadius::same(12)),
                                            )
                                            .clicked()
                                        {
                                            commands.push(if tab.frozen {
                                                Command::ActivateTab(i)
                                            } else {
                                                Command::FreezeTab(i)
                                            });
                                        }
                                    }
                                },
                            );
                        });
                    });
            }
        });
}

fn shields_panel(ui: &mut egui::Ui, settings: &mut Settings, stats: &Stats) {
    heading(ui, "Shields", "Built in");
    card(ui, |ui| {
        neon_switch(
            ui,
            &mut settings.block_ads,
            "Ad and tracker blocking",
            "EasyList and EasyPrivacy filters",
        );
        ui.label(
            RichText::new(format!("{} blocked this session", stats.blocked_ads))
                .size(12.5)
                .monospace()
                .color(TEXT_DIM),
        );
    });
    card(ui, |ui| {
        neon_switch(
            ui,
            &mut settings.block_miners,
            "Crypto-mining protection",
            "Stops scripts that mine cryptocurrency with your CPU",
        );
        ui.label(
            RichText::new(format!(
                "{} miners blocked this session",
                stats.blocked_miners
            ))
            .size(12.5)
            .monospace()
            .color(TEXT_DIM),
        );
    });
    note(
        ui,
        "Changes apply to new requests; reload a page to apply them everywhere on it.",
    );
}

// ── Small neon widgets ───────────────────────────────────────────────────────

pub(crate) fn heading(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(20.0)
                .family(crate::ui::semibold())
                .color(TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(sub.to_uppercase())
                    .size(11.0)
                    .monospace()
                    .color(TEXT_DIM),
            );
        });
    });
}

pub(crate) fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 120)),
    );
}

pub(crate) fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(Color32::from_rgba_unmultiplied(0, 0, 0, 80))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        ))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// A glowing on/off switch with a title and a one-line description.
pub(crate) fn neon_switch(ui: &mut egui::Ui, on: &mut bool, title: &str, sub: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 56.0);
            ui.label(
                RichText::new(title)
                    .size(14.5)
                    .family(crate::ui::semibold())
                    .color(TEXT),
            );
            ui.label(RichText::new(sub).size(12.0).color(TEXT_DIM));
        });
        let (rect, response) = ui.allocate_exact_size(vec2(44.0, 26.0), Sense::click());
        if response.clicked() {
            *on = !*on;
        }
        let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.3);
        let painter = ui.painter();
        let enabled = ui.is_enabled();
        let track = if *on && enabled {
            Color32::from_rgb(124, 92, 246)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 40)
        };
        if *on && enabled {
            painter.rect_filled(
                rect.expand(3.0),
                CornerRadius::same(16),
                with_alpha(Color32::from_rgb(139, 92, 246), 50),
            );
        }
        painter.rect_filled(rect, CornerRadius::same(13), track);
        let x = rect.left() + 13.0 + back_out(t) * 18.0;
        painter.circle_filled(pos2(x, rect.center().y), 10.0, Color32::WHITE);
    });
}

pub(crate) fn neon_check(ui: &mut egui::Ui, on: &mut bool, title: &str, sub: &str) {
    let response = ui
        .horizontal(|ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
            crate::ui::draw_checkbox(ui.ctx(), ui.painter(), rect, response.id, *on);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(14.0).color(TEXT));
                ui.label(RichText::new(sub).size(12.0).color(TEXT_DIM));
            });
            response
        })
        .inner;
    if response.clicked() {
        *on = !*on;
    }
}

/// A pill button with a travelling beam around it.
pub(crate) fn neon_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 46.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    painter.rect_filled(rect, CornerRadius::same(23), Color32::from_rgb(10, 10, 13));
    if enabled {
        draw_beam(
            painter,
            rect,
            23.0,
            time,
            if response.hovered() { 2.2 } else { 1.0 },
        );
    }
    let color = if enabled { TEXT } else { TEXT_DIM };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.5),
        color,
    );
    response
}

pub(crate) fn meter(ui: &mut egui::Ui, fraction: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(255, 255, 255, 22),
    );
    let fill = Rect::from_min_size(
        rect.min,
        vec2(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
    );
    painter.rect_filled(
        fill.expand(2.0),
        CornerRadius::same(5),
        with_alpha(color, 40),
    );
    painter.rect_filled(fill, CornerRadius::same(3), color);
}

/// Dark translucent "glass" body with a soft top highlight.
fn glass(painter: &egui::Painter, rect: Rect, radius: f32, opacity: f32) {
    let a = |v: f32| (v * opacity.clamp(0.0, 1.0)) as u8;
    let corner = CornerRadius::same(radius as u8);
    // Soft drop shadow so the panel floats above the page.
    let shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(a(160.0)),
    };
    painter.add(shadow.as_shape(rect, corner));
    // Nearly opaque dark glass, so the page doesn't show through sharply.
    painter.rect_filled(
        rect,
        corner,
        Color32::from_rgba_unmultiplied(12, 11, 20, a(246.0)),
    );
    // Thin light catch along the top edge, and a faint rim.
    painter.line_segment(
        [
            pos2(rect.left() + radius, rect.top() + 1.0),
            pos2(rect.right() - radius, rect.top() + 1.0),
        ],
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, a(55.0)),
        ),
    );
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, a(34.0)),
        ),
        StrokeKind::Inside,
    );
}

/// Overshooting ease for the springy "liquid" feel.
pub(crate) fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

// ── Icons (vector, so they glow cleanly) ─────────────────────────────────────

fn draw_icon(painter: &egui::Painter, panel: Panel, c: Pos2, r: f32, stroke: Stroke) {
    match panel {
        Panel::Control => {
            // Gauge: a 240° arc with a needle.
            let arc: Vec<Pos2> = (0..=24)
                .map(|k| {
                    let a = TAU * (0.375 + 0.75 * k as f32 / 24.0) / 1.0 * 1.0;
                    pos2(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            painter.add(Shape::line(arc, stroke));
            painter.line_segment([c, pos2(c.x + r * 0.55, c.y - r * 0.55)], stroke);
            painter.circle_filled(c, stroke.width * 0.9, stroke.color);
        }
        Panel::Cleaner => {
            // Four-pointed sparkle plus a small one.
            let star = |cx: f32, cy: f32, s: f32| -> Vec<Pos2> {
                (0..8)
                    .map(|k| {
                        let a = TAU * k as f32 / 8.0 - TAU / 4.0;
                        let rr = if k % 2 == 0 { s } else { s * 0.32 };
                        pos2(cx + rr * a.cos(), cy + rr * a.sin())
                    })
                    .collect()
            };
            painter.add(Shape::closed_line(star(c.x - 2.0, c.y + 1.0, r), stroke));
            painter.add(Shape::closed_line(
                star(c.x + r * 0.75, c.y - r * 0.7, r * 0.42),
                stroke,
            ));
        }
        Panel::Freezer => {
            // Snowflake: three crossing lines with little branches.
            for k in 0..3 {
                let a = TAU * k as f32 / 6.0 + TAU / 4.0;
                let d = vec2(a.cos(), a.sin()) * r;
                painter.line_segment([c - d, c + d], stroke);
                for end in [c + d * 0.72, c - d * 0.72] {
                    let n = vec2(-d.y, d.x).normalized() * r * 0.28;
                    let back = (end - c).normalized() * r * 0.25;
                    painter.line_segment([end, end + back + n], stroke);
                    painter.line_segment([end, end + back - n], stroke);
                }
            }
        }
        Panel::Shields => {
            // Shield outline with a check.
            let pts = vec![
                pos2(c.x, c.y - r),
                pos2(c.x + r * 0.85, c.y - r * 0.62),
                pos2(c.x + r * 0.78, c.y + r * 0.15),
                pos2(c.x, c.y + r),
                pos2(c.x - r * 0.78, c.y + r * 0.15),
                pos2(c.x - r * 0.85, c.y - r * 0.62),
            ];
            painter.add(Shape::closed_line(pts, stroke));
            painter.line(
                vec![
                    pos2(c.x - r * 0.35, c.y),
                    pos2(c.x - r * 0.05, c.y + r * 0.3),
                    pos2(c.x + r * 0.4, c.y - r * 0.25),
                ],
                stroke,
            );
        }
    }
}

fn draw_pin(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    let pts = vec![
        pos2(c.x - 5.0, c.y - 9.0),
        pos2(c.x + 5.0, c.y - 9.0),
        pos2(c.x + 4.0, c.y - 1.0),
        pos2(c.x + 8.0, c.y + 2.0),
        pos2(c.x - 8.0, c.y + 2.0),
        pos2(c.x - 4.0, c.y - 1.0),
    ];
    painter.add(Shape::closed_line(pts, stroke));
    painter.line_segment([pos2(c.x, c.y + 2.0), pos2(c.x, c.y + 10.0)], stroke);
}

fn draw_key(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    // Ring on the left, blade with two teeth to the right.
    painter.circle_stroke(pos2(c.x - 5.0, c.y), 5.0, stroke);
    painter.line_segment([pos2(c.x, c.y), pos2(c.x + 10.0, c.y)], stroke);
    painter.line_segment([pos2(c.x + 7.0, c.y), pos2(c.x + 7.0, c.y + 4.0)], stroke);
    painter.line_segment([pos2(c.x + 10.0, c.y), pos2(c.x + 10.0, c.y + 4.0)], stroke);
}

fn draw_download(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    painter.line_segment([pos2(c.x, c.y - 8.0), pos2(c.x, c.y + 3.0)], stroke);
    painter.line(
        vec![
            pos2(c.x - 5.0, c.y - 2.0),
            pos2(c.x, c.y + 3.0),
            pos2(c.x + 5.0, c.y - 2.0),
        ],
        stroke,
    );
    painter.line_segment(
        [pos2(c.x - 7.0, c.y + 8.0), pos2(c.x + 7.0, c.y + 8.0)],
        stroke,
    );
}

fn draw_clock(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    painter.circle_stroke(c, 9.0, stroke);
    painter.line_segment([c, pos2(c.x, c.y - 5.5)], stroke);
    painter.line_segment([c, pos2(c.x + 4.0, c.y + 2.5)], stroke);
}
