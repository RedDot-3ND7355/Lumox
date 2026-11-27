//! The Lumox History window: a liquid-glass overlay listing visited pages,
//! grouped by how long ago, with search, reopen and delete.

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Id, Key, Layout, Order, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};

use crate::history::{ago, group, now_secs, History};
use crate::passwords::{glass, pill};
use crate::ui::{spectrum_at, truncate, with_alpha, Command, TEXT, TEXT_DIM};

#[derive(Default)]
pub struct HistoryWindow {
    open: bool,
    search: String,
    confirm_clear: bool,
}

impl HistoryWindow {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.confirm_clear = false;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        history: &mut History,
        commands: &mut Vec<Command>,
    ) {
        if !self.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close();
            return;
        }
        let time = ctx.input(|i| i.time) as f32;
        let appear = ctx.animate_bool_with_time(Id::new("lumox_history_open"), true, 0.3);
        let size = vec2(
            (screen.width() - 80.0).min(900.0),
            (screen.height() - 80.0).min(700.0),
        );
        let rect = Rect::from_center_size(screen.center() + vec2(0.0, 12.0 * (1.0 - appear)), size);

        ctx.move_to_top(egui::LayerId::new(
            Order::Foreground,
            Id::new("lumox_history_window"),
        ));
        egui::Area::new(Id::new("lumox_history_window"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                // Dimmed page with drifting colour behind the glass.
                let backdrop = ui.painter().with_clip_rect(screen);
                backdrop.rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(3, 2, 8, (190.0 * appear) as u8),
                );
                for (k, color) in [
                    Color32::from_rgb(79, 70, 229),
                    Color32::from_rgb(8, 145, 178),
                    Color32::from_rgb(219, 39, 119),
                ]
                .iter()
                .enumerate()
                {
                    let phase = time * 0.22 + k as f32 * 2.3;
                    let c = pos2(
                        screen.center().x + (k as f32 - 1.0) * 360.0 + phase.sin() * 40.0,
                        screen.center().y + (phase * 0.8).cos() * 60.0,
                    );
                    for (r, a) in [(320.0_f32, 10.0_f32), (240.0, 14.0), (160.0, 18.0)] {
                        backdrop.circle_filled(c, r, with_alpha(*color, (a * appear) as u8));
                    }
                }

                let (frame, _) = ui.allocate_exact_size(rect.size(), Sense::click());
                let painter = ui.painter().clone();
                glass(&painter, frame, 26.0);

                ui.scope_builder(egui::UiBuilder::new().max_rect(frame.shrink(24.0)), |ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 12.0);

                    // Header.
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("History")
                                .size(24.0)
                                .family(crate::ui::semibold())
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new(format!("{} pages", history.visits().len()))
                                .size(12.0)
                                .monospace()
                                .color(TEXT_DIM),
                        );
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
                            if self.confirm_clear {
                                if ui.button("Keep").clicked() {
                                    self.confirm_clear = false;
                                }
                                if ui
                                    .button(
                                        RichText::new("Really clear all")
                                            .color(Color32::from_rgb(251, 113, 133)),
                                    )
                                    .clicked()
                                {
                                    history.clear();
                                    self.confirm_clear = false;
                                }
                            } else if pill(ui, "Clear all", !history.visits().is_empty()).clicked()
                            {
                                self.confirm_clear = true;
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .hint_text("Search history")
                                    .desired_width(240.0),
                            );
                        });
                    });

                    if history.visits().is_empty() {
                        ui.add_space(60.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Nothing here yet").size(18.0).color(TEXT));
                            ui.label(
                                RichText::new("Pages you visit will show up here.")
                                    .size(13.0)
                                    .color(TEXT_DIM),
                            );
                        });
                        return;
                    }

                    let now = now_secs();
                    let query = self.search.to_lowercase();
                    let mut remove = None;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut last_group = "";
                            for (i, visit) in history.visits().iter().enumerate() {
                                if !query.is_empty()
                                    && !visit.title.to_lowercase().contains(&query)
                                    && !visit.url.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                let label = group(visit.time, now);
                                if label != last_group {
                                    last_group = label;
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(label.to_uppercase())
                                            .size(11.0)
                                            .monospace()
                                            .color(TEXT_DIM),
                                    );
                                }

                                let (row, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 52.0),
                                    Sense::click(),
                                );
                                let painter = ui.painter();
                                let row = row.shrink2(vec2(0.0, 2.0));
                                let hovered = response.hovered();
                                painter.rect_filled(
                                    row,
                                    CornerRadius::same(14),
                                    Color32::from_rgba_unmultiplied(
                                        255,
                                        255,
                                        255,
                                        if hovered { 22 } else { 10 },
                                    ),
                                );
                                if hovered {
                                    painter.rect_stroke(
                                        row,
                                        CornerRadius::same(14),
                                        Stroke::new(
                                            1.0_f32,
                                            with_alpha(Color32::from_rgb(139, 92, 246), 150),
                                        ),
                                        StrokeKind::Inside,
                                    );
                                }
                                let host = url::Url::parse(&visit.url)
                                    .ok()
                                    .and_then(|u| {
                                        u.host_str()
                                            .map(|h| h.trim_start_matches("www.").to_string())
                                    })
                                    .unwrap_or_default();
                                let hash = host
                                    .bytes()
                                    .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                                let dot = spectrum_at((hash % 1000) as f32 / 1000.0);
                                painter.circle_filled(
                                    pos2(row.left() + 20.0, row.center().y),
                                    6.0,
                                    with_alpha(dot, 60),
                                );
                                painter.circle_filled(
                                    pos2(row.left() + 20.0, row.center().y),
                                    3.5,
                                    dot,
                                );
                                let title = if visit.title.trim().is_empty() {
                                    host.clone()
                                } else {
                                    visit.title.clone()
                                };
                                painter.text(
                                    pos2(row.left() + 40.0, row.center().y - 8.0),
                                    egui::Align2::LEFT_CENTER,
                                    truncate(&title, 70),
                                    FontId::proportional(14.0),
                                    TEXT,
                                );
                                painter.text(
                                    pos2(row.left() + 40.0, row.center().y + 10.0),
                                    egui::Align2::LEFT_CENTER,
                                    host,
                                    FontId::proportional(12.0),
                                    TEXT_DIM,
                                );
                                painter.text(
                                    pos2(row.right() - 50.0, row.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    ago(visit.time, now),
                                    FontId::monospace(11.5),
                                    TEXT_DIM,
                                );

                                let x_rect = Rect::from_center_size(
                                    pos2(row.right() - 22.0, row.center().y),
                                    Vec2::splat(26.0),
                                );
                                let x = ui
                                    .interact(
                                        x_rect,
                                        Id::new(("lumox_history_remove", i)),
                                        Sense::click(),
                                    )
                                    .on_hover_text("Remove from history");
                                if x.hovered() {
                                    ui.painter().circle_filled(
                                        x_rect.center(),
                                        12.0,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                                    );
                                }
                                ui.painter().text(
                                    x_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "×",
                                    FontId::proportional(15.0),
                                    TEXT_DIM,
                                );

                                if x.clicked() {
                                    remove = Some(i);
                                } else if response.clicked() {
                                    commands.push(Command::OpenUrl(visit.url.clone()));
                                    self.open = false;
                                }
                            }
                        });
                    if let Some(i) = remove {
                        history.remove(i);
                    }
                });
            });
    }
}
