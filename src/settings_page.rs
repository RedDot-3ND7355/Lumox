//! The Settings page, from the Settings mockup: a left nav with the liquid
//! highlight and section cards of rows (title + description on the left,
//! a control on the right).

use std::f32::consts::TAU;

use egui::{pos2, vec2, Align, Color32, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::newtab::ENGINES;
use crate::pages::{self, MUTED, PAGE_TEXT};
use crate::settings::Settings;
use crate::sidebar::Panel as SidePanel;
use crate::ui::{semibold, PALETTES, TEXT};

const SECTIONS: [&str; 9] = [
    "Appearance",
    "Search engine",
    "Built-in extensions",
    "Performance",
    "Privacy and security",
    "On startup",
    "Downloads",
    "Languages",
    "About",
];

#[derive(Default)]
pub struct SettingsPage {
    section: usize,
    search: String,
}

pub enum SettingsAction {
    OpenPanel(SidePanel),
    ShowWelcome,
}

impl SettingsPage {
    pub fn open_section(&mut self, name: &str) {
        if let Some(i) = SECTIONS.iter().position(|s| *s == name) {
            self.section = i;
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        settings: &mut Settings,
    ) -> (bool, Option<SettingsAction>) {
        let mut close = false;
        let mut action = None;
        pages::page(ctx, "lumox_settings_page", area, |ui, page| {
            let painter = ui.painter().clone();
            let pad = 28.0;
            let top = page.top() + 18.0;
            pages::title(
                &painter,
                pos2(page.left() + pad, top + 21.0),
                "Settings",
                20.0,
            );
            let search = Rect::from_min_size(
                pos2(page.left() + pad + 292.0, top),
                vec2((page.width() - 420.0).clamp(220.0, 560.0), 42.0),
            );
            pages::beam_search(
                ui,
                search,
                "lumox_settings_search",
                &mut self.search,
                "Search settings",
            );
            let close_rect = Rect::from_center_size(
                pos2(page.right() - pad - 14.0, top + 21.0),
                Vec2::splat(32.0),
            );
            let close_r = ui
                .interact(close_rect, Id::new("lumox_settings_close"), Sense::click())
                .on_hover_text("Close (Esc)");
            painter.text(
                close_rect.center(),
                egui::Align2::CENTER_CENTER,
                "×",
                egui::FontId::proportional(18.0),
                if close_r.hovered() { TEXT } else { MUTED },
            );
            if close_r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }

            // Search jumps to the first section whose name matches.
            if !self.search.is_empty() {
                let q = self.search.to_lowercase();
                if let Some(i) = SECTIONS.iter().position(|s| s.to_lowercase().contains(&q)) {
                    self.section = i;
                }
            }

            let nav = Rect::from_min_size(
                pos2(page.left() + pad, top + 72.0),
                vec2(268.0, 42.0 * SECTIONS.len() as f32),
            );
            let items: Vec<(String, String)> = SECTIONS
                .iter()
                .map(|s| (s.to_string(), String::new()))
                .collect();
            if let Some(i) = pages::side_nav(
                ui,
                "lumox_settings_nav",
                nav,
                &items,
                self.section,
                section_icon,
            ) {
                self.section = i;
            }

            let main = Rect::from_min_max(
                pos2(nav.right() + 32.0, top + 66.0),
                pos2(
                    (nav.right() + 32.0 + 860.0).min(page.right() - pad),
                    page.bottom() - 16.0,
                ),
            );
            // Each section fades and slides in from the side it was chosen from.
            let appear = ui.ctx().animate_value_with_time(
                Id::new("lumox_settings_section"),
                self.section as f32,
                0.35,
            );
            let offset = (self.section as f32 - appear).clamp(-1.0, 1.0) * 28.0;
            let main = main.translate(vec2(0.0, offset));
            ui.scope_builder(egui::UiBuilder::new().max_rect(main), |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                ui.label(
                    RichText::new(SECTIONS[self.section])
                        .size(26.0)
                        .family(semibold())
                        .color(PAGE_TEXT),
                );
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(a) = section(ui, self.section, settings) {
                            action = Some(a);
                        }
                    });
            });
        });
        (close, action)
    }
}

fn section(ui: &mut egui::Ui, index: usize, s: &mut Settings) -> Option<SettingsAction> {
    let mut action = None;
    pages::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        match SECTIONS[index] {
            "Appearance" => {
                row(
                    ui,
                    "Theme",
                    "Black blends the browser into the page edges",
                    |ui| {
                        let _ = pages::segmented(
                            ui,
                            "lumox_set_theme",
                            &["Black", "Midnight", "Graphite"],
                            0,
                            &[true, false, false],
                        );
                    },
                );
                row(
                    ui,
                    "Rim colours",
                    "Edge light on tabs, the address bar and focused controls",
                    |ui| {
                        for i in (0..PALETTES.len()).rev() {
                            if swatch(ui, i, s.palette as usize == i).clicked() {
                                s.palette = i as u8;
                            }
                        }
                    },
                );
                row(
                    ui,
                    "Glow intensity",
                    "How far the neon bleeds past each rim",
                    |ui| {
                        let mut pct = (s.glow * 100.0).round() as i32;
                        if ui
                            .add(
                                egui::Slider::new(&mut pct, 0..=150)
                                    .suffix("%")
                                    .trailing_fill(true),
                            )
                            .changed()
                        {
                            s.glow = pct as f32 / 100.0;
                        }
                    },
                );
                row(
                    ui,
                    "Motion",
                    "Fluid uses spring physics; Reduced slows it; Off stops it",
                    |ui| {
                        if let Some(i) = pages::segmented(
                            ui,
                            "lumox_set_motion",
                            &["Fluid", "Reduced", "Off"],
                            s.motion as usize,
                            &[true, true, true],
                        ) {
                            s.motion = i as u8;
                        }
                    },
                );
                row(
                    ui,
                    "Tab layout",
                    "Horizontal strip or a vertical sidebar",
                    |ui| {
                        let _ = pages::segmented(
                            ui,
                            "lumox_set_tabs",
                            &["Horizontal", "Vertical"],
                            0,
                            &[true, false],
                        );
                    },
                );
                last_row(
                    ui,
                    "Keep sidebar open",
                    "Turn off auto-hide for the liquid sidebar",
                    |ui| {
                        let rect = alloc_toggle(ui);
                        if crate::extensions_page::toggle(
                            ui,
                            rect,
                            "lumox_set_pin",
                            s.sidebar_pinned,
                        )
                        .clicked()
                        {
                            s.sidebar_pinned = !s.sidebar_pinned;
                        }
                    },
                );
            }
            "Search engine" => {
                last_row(
                    ui,
                    "Search engine used in the address bar",
                    "Also used by the new-tab search box",
                    |ui| {
                        let names: Vec<&str> = ENGINES.iter().map(|e| e.0).collect();
                        if let Some(i) = pages::segmented(
                            ui,
                            "lumox_set_engine",
                            &names,
                            s.search_engine as usize,
                            &[true; 4],
                        ) {
                            s.search_engine = i as u8;
                        }
                    },
                );
            }
            "Built-in extensions" => {
                switch_row(
                    ui,
                    "Ad and tracker blocking",
                    "EasyList and EasyPrivacy filters",
                    "lumox_set_ads",
                    &mut s.block_ads,
                    false,
                );
                switch_row(
                    ui,
                    "Crypto-mining protection",
                    "Blocks scripts that mine cryptocurrency with your CPU",
                    "lumox_set_miners",
                    &mut s.block_miners,
                    false,
                );
                last_row(
                    ui,
                    "More built-ins",
                    "Pop-up blocker, smooth scroll and neon controls are coming",
                    |ui| {
                        ui.label(
                            RichText::new("COMING SOON")
                                .size(11.0)
                                .monospace()
                                .color(MUTED),
                        );
                    },
                );
            }
            "Performance" => {
                switch_row(
                    ui,
                    "Freeze idle tabs",
                    "Unload background tabs to free memory; they reload when opened",
                    "lumox_set_freeze",
                    &mut s.auto_freeze,
                    false,
                );
                row(
                    ui,
                    "Freeze after",
                    "Minutes a background tab must sit unused",
                    |ui| {
                        ui.add_enabled(
                            s.auto_freeze,
                            egui::Slider::new(&mut s.freeze_after_minutes, 1..=60)
                                .suffix(" min")
                                .trailing_fill(true),
                        );
                    },
                );
                switch_row(
                    ui,
                    "RAM saver",
                    "Keep only a limited number of tabs loaded",
                    "lumox_set_ram",
                    &mut s.tab_limit_enabled,
                    false,
                );
                row(
                    ui,
                    "Loaded tab limit",
                    "Least-used tabs beyond this are frozen",
                    |ui| {
                        ui.add_enabled(
                            s.tab_limit_enabled,
                            egui::Slider::new(&mut s.tab_limit, 2..=30).trailing_fill(true),
                        );
                    },
                );
                switch_row(
                    ui,
                    "CPU limiter",
                    "Run Lumox at lower priority so games and apps come first",
                    "lumox_set_cpu",
                    &mut s.low_cpu_priority,
                    true,
                );
            }
            "Privacy and security" => {
                row(
                    ui,
                    "Clear browsing data",
                    "Cache, cookies, site storage and history",
                    |ui| {
                        if ui.button("Open Cleaner").clicked() {
                            action = Some(SettingsAction::OpenPanel(SidePanel::Cleaner));
                        }
                    },
                );
                last_row(
                    ui,
                    "Shields",
                    "Ad, tracker and crypto-miner blocking counters",
                    |ui| {
                        if ui.button("Open Shields").clicked() {
                            action = Some(SettingsAction::OpenPanel(SidePanel::Shields));
                        }
                    },
                );
            }
            "About" => {
                row(
                    ui,
                    "Lumox",
                    &format!(
                        "Version {} · rendered by Servo 0.8 · built in Rust",
                        env!("CARGO_PKG_VERSION")
                    ),
                    |_| {},
                );
                last_row(ui, "Welcome tour", "See the first-run setup again", |ui| {
                    if ui.button("Show welcome").clicked() {
                        action = Some(SettingsAction::ShowWelcome);
                    }
                });
            }
            other => {
                last_row(ui, other, "This section arrives in a later build", |ui| {
                    ui.label(
                        RichText::new("COMING SOON")
                            .size(11.0)
                            .monospace()
                            .color(MUTED),
                    );
                });
            }
        }
    });
    action
}

/// One settings row: title + description on the left, control on the right, divider below.
fn row(ui: &mut egui::Ui, title: &str, sub: &str, control: impl FnOnce(&mut egui::Ui)) {
    row_inner(ui, title, sub, control);
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [pos2(r.left(), r.top()), pos2(r.right(), r.top())],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
    );
}

fn last_row(ui: &mut egui::Ui, title: &str, sub: &str, control: impl FnOnce(&mut egui::Ui)) {
    row_inner(ui, title, sub, control);
}

fn row_inner(ui: &mut egui::Ui, title: &str, sub: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.set_min_height(48.0);
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() * 0.5).max(240.0));
            ui.label(
                RichText::new(title)
                    .size(14.0)
                    .color(Color32::from_rgb(244, 244, 245)),
            );
            ui.label(
                RichText::new(sub)
                    .size(12.5)
                    .color(Color32::from_rgb(139, 139, 149)),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(8.0);
}

fn switch_row(ui: &mut egui::Ui, title: &str, sub: &str, id: &str, value: &mut bool, last: bool) {
    let body = |ui: &mut egui::Ui| {
        let rect = alloc_toggle(ui);
        if crate::extensions_page::toggle(ui, rect, id, *value).clicked() {
            *value = !*value;
        }
    };
    if last {
        last_row(ui, title, sub, body);
    } else {
        row(ui, title, sub, body);
    }
}

fn alloc_toggle(ui: &mut egui::Ui) -> Rect {
    ui.allocate_exact_size(vec2(44.0, 26.0), Sense::hover()).0
}

/// A round colour swatch for a rim palette, drawn as a little colour wheel.
fn swatch(ui: &mut egui::Ui, index: usize, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
    let response = response.on_hover_text(PALETTES[index].0);
    let painter = ui.painter();
    let c = rect.center();
    let grow = ui
        .ctx()
        .animate_bool_with_time(Id::new(("lumox_swatch", index)), selected, 0.3);
    let r = 18.0 + 2.0 * grow;
    let colors = PALETTES[index].1;
    if grow > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 22,
            spread: 0,
            color: crate::ui::with_alpha(colors[0], (160.0 * grow) as u8),
        };
        painter.add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r as u8));
    }
    // Wedges around the circle blend through the palette.
    let steps = 36;
    for k in 0..steps {
        let a0 = TAU * k as f32 / steps as f32 - TAU / 4.0;
        let a1 = TAU * (k + 1) as f32 / steps as f32 - TAU / 4.0;
        let t = k as f32 / steps as f32 * (colors.len() - 1) as f32;
        let i = t.floor() as usize;
        let color = crate::ui::lerp_color(
            colors[i],
            colors[(i + 1).min(colors.len() - 1)],
            t - i as f32,
        );
        let p = |a: f32| Pos2::new(c.x + r * a.cos(), c.y + r * a.sin());
        painter.add(egui::Shape::convex_polygon(
            vec![c, p(a0), p(a1)],
            color,
            Stroke::NONE,
        ));
    }
    if selected {
        painter.circle_stroke(c, r + 3.0, Stroke::new(2.0_f32, Color32::WHITE));
    }
    response
}

fn section_icon(painter: &egui::Painter, i: usize, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8_f32, color);
    match SECTIONS[i] {
        "Appearance" => {
            painter.circle_stroke(c, 7.0, s);
            painter.circle_filled(pos2(c.x - 2.5, c.y - 2.0), 1.6, color);
            painter.circle_filled(pos2(c.x + 2.5, c.y - 2.0), 1.6, color);
        }
        "Search engine" => {
            painter.circle_stroke(pos2(c.x - 1.0, c.y - 1.0), 5.5, s);
            painter.line_segment([pos2(c.x + 3.0, c.y + 3.0), pos2(c.x + 7.0, c.y + 7.0)], s);
        }
        "Built-in extensions" | "Privacy and security" => {
            painter.add(egui::Shape::closed_line(
                vec![
                    pos2(c.x, c.y - 8.0),
                    pos2(c.x + 7.0, c.y - 5.0),
                    pos2(c.x + 6.0, c.y + 2.0),
                    pos2(c.x, c.y + 8.0),
                    pos2(c.x - 6.0, c.y + 2.0),
                    pos2(c.x - 7.0, c.y - 5.0),
                ],
                s,
            ));
        }
        "Performance" => {
            painter.add(egui::Shape::closed_line(
                vec![
                    pos2(c.x + 1.0, c.y - 8.0),
                    pos2(c.x - 5.0, c.y + 1.0),
                    pos2(c.x, c.y + 1.0),
                    pos2(c.x - 1.0, c.y + 8.0),
                    pos2(c.x + 5.0, c.y - 1.0),
                    pos2(c.x, c.y - 1.0),
                ],
                s,
            ));
        }
        "Downloads" => {
            painter.line_segment([pos2(c.x, c.y - 7.0), pos2(c.x, c.y + 3.0)], s);
            painter.line(
                vec![
                    pos2(c.x - 4.0, c.y - 1.0),
                    pos2(c.x, c.y + 3.0),
                    pos2(c.x + 4.0, c.y - 1.0),
                ],
                s,
            );
            painter.line_segment([pos2(c.x - 6.0, c.y + 7.0), pos2(c.x + 6.0, c.y + 7.0)], s);
        }
        _ => pages::dot_icon(painter, c, color),
    }
}
