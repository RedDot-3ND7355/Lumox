//! The Lumox password manager window: liquid-glass overlay with liquid tabs,
//! a login list, a beam-rimmed detail panel, and add / edit / delete.

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Id, Key, Layout, Order, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};

use crate::ui::{draw_beam, draw_glow, spectrum_at, truncate, with_alpha, TEXT, TEXT_DIM};
use crate::vault::{generate_password, Health, Login, Vault};

const TABS: [&str; 3] = ["All", "Weak", "Reused"];
const WEAK: Color32 = Color32::from_rgb(251, 113, 133);
const REUSED: Color32 = Color32::from_rgb(251, 191, 36);
const GOOD: Color32 = Color32::from_rgb(52, 211, 153);

#[derive(Default)]
struct Editor {
    /// `None` when adding a new login.
    index: Option<usize>,
    site: String,
    username: String,
    password: String,
    show_password: bool,
}

#[derive(Default)]
pub struct PasswordManager {
    open: bool,
    tab: usize,
    selected: Option<usize>,
    search: String,
    reveal: bool,
    editor: Option<Editor>,
    confirm_delete: bool,
}

impl PasswordManager {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.reveal = false;
        self.editor = None;
        self.confirm_delete = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.reveal = false;
        self.editor = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, screen: Rect, vault: &mut Vault) {
        if !self.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.editor.is_some() {
                self.editor = None;
            } else {
                self.close();
                return;
            }
        }
        let time = ctx.input(|i| i.time) as f32;
        let appear = ctx.animate_bool_with_time(Id::new("lumox_pw_open"), true, 0.3);

        let size = vec2(
            (screen.width() - 80.0).min(1100.0),
            (screen.height() - 80.0).min(700.0),
        );
        let rect = Rect::from_center_size(screen.center() + vec2(0.0, 12.0 * (1.0 - appear)), size);

        ctx.move_to_top(egui::LayerId::new(
            Order::Foreground,
            Id::new("lumox_pw_window"),
        ));
        egui::Area::new(Id::new("lumox_pw_window"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                // Dim the page behind the window, with drifting colour like the download manager.
                let backdrop = ui.painter().with_clip_rect(screen);
                backdrop.rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(3, 2, 8, (190.0 * appear) as u8),
                );
                for (k, color) in [
                    Color32::from_rgb(14, 116, 144),
                    Color32::from_rgb(109, 40, 217),
                    Color32::from_rgb(190, 24, 93),
                ]
                .iter()
                .enumerate()
                {
                    let phase = time * 0.25 + k as f32 * 2.1;
                    let c = pos2(
                        screen.center().x + (k as f32 - 1.0) * 380.0 + phase.sin() * 40.0,
                        screen.center().y + (phase * 0.8).cos() * 60.0,
                    );
                    for (r, a) in [(320.0_f32, 10.0_f32), (240.0, 14.0), (160.0, 18.0)] {
                        backdrop.circle_filled(c, r, with_alpha(*color, (a * appear) as u8));
                    }
                }

                let (frame, _) = ui.allocate_exact_size(rect.size(), Sense::click());
                let painter = ui.painter().clone();
                glass(&painter, frame, 26.0);

                let inner = frame.shrink(24.0);
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 12.0);
                    self.header(ui, vault);
                    self.tabs(ui, vault, time);
                    let body = ui.available_rect_before_wrap();
                    let list_rect =
                        Rect::from_min_max(body.min, pos2(body.right() - 400.0, body.bottom()));
                    let detail_rect =
                        Rect::from_min_max(pos2(body.right() - 380.0, body.top()), body.max);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect), |ui| {
                        self.list(ui, vault)
                    });
                    self.detail(ui, &painter, detail_rect, vault, time);
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, vault: &mut Vault) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Passwords")
                    .size(24.0)
                    .family(crate::ui::semibold())
                    .color(TEXT),
            );
            ui.add_space(6.0);
            let (badge, color) = if vault.is_encrypted_on_disk() {
                ("🔒 Vault encrypted with your Windows account", GOOD)
            } else {
                ("Session only · not saved to disk", REUSED)
            };
            egui::Frame::default()
                .fill(with_alpha(color, 26))
                .stroke(Stroke::new(1.0_f32, with_alpha(color, 90)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.label(RichText::new(badge).size(12.0).color(color));
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("×").size(16.0))
                            .frame(false)
                            .min_size(Vec2::splat(34.0)),
                    )
                    .on_hover_text("Close (Esc)")
                    .clicked()
                {
                    self.close();
                }
                if pill(ui, "+ Add", true).clicked() {
                    self.editor = Some(Editor::default());
                    self.confirm_delete = false;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search passwords")
                        .desired_width(220.0),
                );
            });
        });
        if let Some(problem) = &vault.problem {
            ui.label(RichText::new(problem).size(12.5).color(REUSED));
        }
    }

    /// Liquid tabs: a fast blob and a slow blob that stretch between tabs.
    fn tabs(&mut self, ui: &mut egui::Ui, vault: &Vault, _time: f32) {
        let health = vault.health();
        let counts = [
            health.len(),
            health.iter().filter(|h| **h == Health::Weak).count(),
            health.iter().filter(|h| **h == Health::Reused).count(),
        ];
        let tab_w = 124.0;
        let (rect, _) =
            ui.allocate_exact_size(vec2(tab_w * TABS.len() as f32 + 8.0, 46.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            CornerRadius::same(23),
            Color32::from_rgba_unmultiplied(0, 0, 0, 70),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(23),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
            StrokeKind::Inside,
        );

        let target = rect.left() + 4.0 + self.tab as f32 * tab_w;
        let head = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_pw_tab_head"), target, 0.2);
        let tail = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_pw_tab_tail"), target, 0.55);
        let left = head.min(tail);
        let right = head.max(tail) + tab_w - 4.0;
        let squeeze = ((head - tail).abs() * 0.04).min(6.0);
        let blob = Rect::from_min_max(
            pos2(left, rect.top() + 4.0 + squeeze),
            pos2(right, rect.bottom() - 4.0 - squeeze),
        );
        painter.rect_filled(
            blob.expand(3.0),
            CornerRadius::same(22),
            Color32::from_rgba_unmultiplied(233, 231, 255, 40),
        );
        painter.rect_filled(
            blob,
            CornerRadius::same(19),
            Color32::from_rgb(233, 231, 255),
        );

        for (i, name) in TABS.iter().enumerate() {
            let tab_rect = Rect::from_min_size(
                pos2(rect.left() + 4.0 + i as f32 * tab_w, rect.top()),
                vec2(tab_w - 4.0, rect.height()),
            );
            let response = ui.interact(tab_rect, Id::new(("lumox_pw_tab", i)), Sense::click());
            let color = if self.tab == i {
                Color32::from_rgb(11, 10, 20)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 190)
            };
            ui.painter().text(
                tab_rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{name}  {}", counts[i]),
                FontId::proportional(13.5),
                color,
            );
            if response.clicked() {
                self.tab = i;
            }
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, vault: &Vault) {
        let health = vault.health();
        let query = self.search.to_lowercase();
        let visible: Vec<usize> = (0..vault.logins().len())
            .filter(|&i| match self.tab {
                1 => health[i] == Health::Weak,
                2 => health[i] == Health::Reused,
                _ => true,
            })
            .filter(|&i| {
                let l = &vault.logins()[i];
                query.is_empty()
                    || l.site.to_lowercase().contains(&query)
                    || l.username.to_lowercase().contains(&query)
            })
            .collect();

        if vault.logins().is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No saved passwords yet").size(18.0).color(TEXT));
                ui.label(RichText::new("Use “+ Add” to save your first login. Saving from sign-in forms comes later.").size(13.0).color(TEXT_DIM));
            });
            return;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for i in visible {
                    let login = &vault.logins()[i];
                    let selected = self.selected == Some(i);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                    let painter = ui.painter();
                    let lift = if response.hovered() { -2.0 } else { 0.0 };
                    let row = rect.translate(vec2(0.0, lift)).shrink2(vec2(0.0, 3.0));
                    if selected {
                        painter.rect_filled(
                            row.expand(3.0),
                            CornerRadius::same(19),
                            with_alpha(Color32::from_rgb(139, 92, 246), 45),
                        );
                    }
                    painter.rect_filled(
                        row,
                        CornerRadius::same(16),
                        Color32::from_rgba_unmultiplied(
                            255,
                            255,
                            255,
                            if response.hovered() { 22 } else { 14 },
                        ),
                    );
                    let border = if selected {
                        Color32::from_rgb(139, 92, 246)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                    };
                    painter.rect_stroke(
                        row,
                        CornerRadius::same(16),
                        Stroke::new(1.0_f32, border),
                        StrokeKind::Inside,
                    );

                    let tile_color = site_color(&login.site);
                    let tile = Rect::from_center_size(
                        pos2(row.left() + 32.0, row.center().y),
                        Vec2::splat(38.0),
                    );
                    painter.rect_filled(
                        tile.expand(3.0),
                        CornerRadius::same(14),
                        with_alpha(tile_color, 40),
                    );
                    painter.rect_filled(tile, CornerRadius::same(12), with_alpha(tile_color, 60));
                    painter.rect_stroke(
                        tile,
                        CornerRadius::same(12),
                        Stroke::new(1.0_f32, with_alpha(tile_color, 160)),
                        StrokeKind::Inside,
                    );
                    let letter = login
                        .site
                        .chars()
                        .next()
                        .unwrap_or('?')
                        .to_uppercase()
                        .to_string();
                    painter.text(
                        tile.center(),
                        egui::Align2::CENTER_CENTER,
                        letter,
                        FontId::proportional(15.0),
                        Color32::WHITE,
                    );

                    painter.text(
                        pos2(row.left() + 62.0, row.center().y - 9.0),
                        egui::Align2::LEFT_CENTER,
                        truncate(&login.site, 40),
                        FontId::proportional(14.5),
                        TEXT,
                    );
                    painter.text(
                        pos2(row.left() + 62.0, row.center().y + 10.0),
                        egui::Align2::LEFT_CENTER,
                        truncate(&login.username, 44),
                        FontId::proportional(12.5),
                        TEXT_DIM,
                    );

                    let (tag, color) = match health[i] {
                        Health::Weak => ("Weak", WEAK),
                        Health::Reused => ("Reused", REUSED),
                        Health::Ok => ("", GOOD),
                    };
                    if !tag.is_empty() {
                        let tag_rect = Rect::from_center_size(
                            pos2(row.right() - 46.0, row.center().y),
                            vec2(66.0, 24.0),
                        );
                        painter.rect_filled(
                            tag_rect,
                            CornerRadius::same(12),
                            with_alpha(color, 32),
                        );
                        painter.rect_stroke(
                            tag_rect,
                            CornerRadius::same(12),
                            Stroke::new(1.0_f32, with_alpha(color, 110)),
                            StrokeKind::Inside,
                        );
                        painter.text(
                            tag_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            tag,
                            FontId::monospace(11.5),
                            color,
                        );
                    }
                    if response.clicked() {
                        self.selected = Some(i);
                        self.reveal = false;
                        self.editor = None;
                        self.confirm_delete = false;
                    }
                }
            });
    }

    fn detail(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        vault: &mut Vault,
        time: f32,
    ) {
        draw_glow(painter, rect, 24.0, time);
        painter.rect_filled(
            rect,
            CornerRadius::same(24),
            Color32::from_rgba_unmultiplied(11, 10, 18, 230),
        );
        draw_beam(painter, rect, 24.0, time, 1.0);

        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
            if let Some(editor) = &mut self.editor {
                let title = if editor.index.is_some() {
                    "Edit login"
                } else {
                    "Add login"
                };
                ui.label(
                    RichText::new(title)
                        .size(18.0)
                        .family(crate::ui::semibold())
                        .color(TEXT),
                );
                field_label(ui, "Site");
                ui.add(
                    egui::TextEdit::singleline(&mut editor.site)
                        .hint_text("example.com")
                        .desired_width(f32::INFINITY),
                );
                field_label(ui, "Username");
                ui.add(
                    egui::TextEdit::singleline(&mut editor.username).desired_width(f32::INFINITY),
                );
                field_label(ui, "Password");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.password)
                            .password(!editor.show_password)
                            .desired_width(ui.available_width() - 110.0),
                    );
                    if ui
                        .small_button(if editor.show_password { "Hide" } else { "Show" })
                        .clicked()
                    {
                        editor.show_password = !editor.show_password;
                    }
                    if ui
                        .small_button("Generate")
                        .on_hover_text("Create a strong random password")
                        .clicked()
                    {
                        editor.password = generate_password();
                        editor.show_password = true;
                    }
                });
                if !editor.password.is_empty() {
                    let (text, color) = if crate::vault::is_weak(&editor.password) {
                        ("Weak password", WEAK)
                    } else {
                        ("Strong password", GOOD)
                    };
                    ui.label(RichText::new(text).size(12.0).color(color));
                }
                ui.add_space(8.0);
                let valid = !editor.site.trim().is_empty() && !editor.password.is_empty();
                let mut save = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    save = pill(ui, "Save", valid).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
                if save {
                    let login = Login {
                        site: clean_site(&editor.site),
                        username: editor.username.trim().to_string(),
                        password: editor.password.clone(),
                    };
                    match editor.index {
                        Some(index) => vault.update(index, login),
                        None => vault.add(login),
                    }
                    self.editor = None;
                    self.selected = None;
                } else if cancel {
                    self.editor = None;
                }
                return;
            }

            let Some(index) = self.selected.filter(|i| *i < vault.logins().len()) else {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Pick a login").size(16.0).color(TEXT));
                    ui.label(
                        RichText::new("Its details show up here.")
                            .size(12.5)
                            .color(TEXT_DIM),
                    );
                });
                return;
            };
            let login = vault.logins()[index].clone();
            let health = vault.health()[index];

            ui.label(
                RichText::new(&login.site)
                    .size(18.0)
                    .family(crate::ui::semibold())
                    .color(TEXT),
            );
            field_label(ui, "Username");
            ui.horizontal(|ui| {
                ui.label(RichText::new(&login.username).size(14.0).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(login.username.clone());
                    }
                });
            });
            field_label(ui, "Password");
            ui.horizontal(|ui| {
                let shown = if self.reveal {
                    login.password.clone()
                } else {
                    "•".repeat(12)
                };
                ui.label(RichText::new(shown).size(14.0).monospace().color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(login.password.clone());
                    }
                    if ui
                        .small_button(if self.reveal { "Hide" } else { "Show" })
                        .clicked()
                    {
                        self.reveal = !self.reveal;
                    }
                });
            });

            let warning = match health {
                Health::Weak => Some((
                    "This password is easy to guess. Change it on the site.",
                    WEAK,
                )),
                Health::Reused => Some((
                    "Used on more than one site. If one leaks, the others are at risk.",
                    REUSED,
                )),
                Health::Ok => None,
            };
            if let Some((text, color)) = warning {
                egui::Frame::default()
                    .fill(with_alpha(color, 26))
                    .stroke(Stroke::new(1.0_f32, with_alpha(color, 90)))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(text).size(12.5).color(color));
                    });
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if pill(ui, "Edit", true).clicked() {
                    self.editor = Some(Editor {
                        index: Some(index),
                        site: login.site.clone(),
                        username: login.username.clone(),
                        password: login.password.clone(),
                        show_password: false,
                    });
                }
                if self.confirm_delete {
                    if ui
                        .button(RichText::new("Really delete").color(WEAK))
                        .clicked()
                    {
                        vault.remove(index);
                        self.selected = None;
                        self.confirm_delete = false;
                    }
                    if ui.button("Keep").clicked() {
                        self.confirm_delete = false;
                    }
                } else if ui.button(RichText::new("Delete").color(WEAK)).clicked() {
                    self.confirm_delete = true;
                }
            });
        });
    }
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .monospace()
            .color(TEXT_DIM),
    );
}

/// A rounded button with the travelling beam.
pub(crate) fn pill(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let width = 24.0 + label.chars().count() as f32 * 8.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(84.0), 36.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    painter.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(10, 10, 13));
    if enabled {
        draw_beam(
            painter,
            rect,
            18.0,
            time,
            if response.hovered() { 2.2 } else { 1.0 },
        );
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        if enabled { TEXT } else { TEXT_DIM },
    );
    response
}

pub(crate) fn glass(painter: &egui::Painter, rect: Rect, radius: f32) {
    let corner = CornerRadius::same(radius as u8);
    let shadow = egui::epaint::Shadow {
        offset: [0, 16],
        blur: 60,
        spread: 0,
        color: Color32::from_black_alpha(190),
    };
    painter.add(shadow.as_shape(rect, corner));
    painter.rect_filled(
        rect,
        corner,
        Color32::from_rgba_unmultiplied(15, 13, 26, crate::ui::glass_alpha()),
    );
    painter.line_segment(
        [
            pos2(rect.left() + radius, rect.top() + 1.0),
            pos2(rect.right() - radius, rect.top() + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
    );
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
        StrokeKind::Inside,
    );
}

/// A stable neon colour per site, for its letter tile.
fn site_color(site: &str) -> Color32 {
    let hash = site
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    spectrum_at((hash % 1000) as f32 / 1000.0)
}

/// "https://www.github.com/login" → "github.com"
fn clean_site(input: &str) -> String {
    let text = input.trim();
    let host = url::Url::parse(text)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| text.split('/').next().unwrap_or(text).to_string());
    host.trim_start_matches("www.").to_lowercase()
}
