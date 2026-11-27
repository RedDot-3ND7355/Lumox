//! The Lumox History page, built from the History mockup: a centred column on
//! black with a violet glow, a beam-rimmed search capsule, segmented pills,
//! one rounded card per calendar day, and checkbox rows with a glass action
//! bar for deleting several entries at once.

use std::collections::HashSet;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Order, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};

use crate::history::{day_label, local_time, now_secs, History};
use crate::ui::{
    draw_beam, draw_glow, semibold, spectrum_at, truncate, with_alpha, Command, TEXT, TEXT_DIM,
};

const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);
const CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const PINK: Color32 = Color32::from_rgb(236, 72, 153);
const CARD: Color32 = Color32::from_rgb(8, 8, 11);
const FAINT: Color32 = Color32::from_rgb(113, 113, 122);

/// What the history page asks the chrome to do besides its own commands.
#[derive(Default)]
pub struct HistoryOutput {
    /// "Clear browsing data" pill: open the sidebar Cleaner.
    pub open_cleaner: bool,
}

#[derive(Default)]
pub struct HistoryWindow {
    open: bool,
    search: String,
    /// Selected visits, by (time, url), so selections survive list changes.
    selected: HashSet<(u64, String)>,
}

impl HistoryWindow {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.selected.clear();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.selected.clear();
    }

    /// Draw the page over `area` (the space below the toolbar).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        history: &mut History,
        commands: &mut Vec<Command>,
    ) -> HistoryOutput {
        let mut output = HistoryOutput::default();
        if !self.open {
            return output;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.selected.is_empty() {
                self.close();
                return output;
            }
            self.selected.clear();
        }
        let time = ctx.input(|i| i.time) as f32;

        egui::Area::new(Id::new("lumox_history_page"))
            .order(Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                let (page, _) = ui.allocate_exact_size(area.size(), Sense::click());
                let painter = ui.painter().with_clip_rect(page);
                painter.rect_filled(page, CornerRadius::ZERO, Color32::BLACK);
                // Violet glow hanging from the top, like the mockup's radial gradient.
                let glow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 160,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(124, 58, 237, 60),
                };
                painter.add(glow.as_shape(
                    Rect::from_center_size(
                        pos2(page.center().x, page.top() - 60.0),
                        vec2(700.0, 160.0),
                    ),
                    80u8,
                ));

                let width = (page.width() - 48.0).min(900.0);
                let column = Rect::from_min_size(
                    pos2(page.center().x - width / 2.0, page.top() + 32.0),
                    vec2(width, page.height() - 40.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 22.0);
                    self.header(ui, time);
                    if self.pills(ui) {
                        output.open_cleaner = true;
                    }
                    self.action_bar(ui, history, time);
                    self.days(ui, history, commands);
                });
            });
        output
    }

    /// "History" + the beam-rimmed search capsule + a quiet close button.
    fn header(&mut self, ui: &mut egui::Ui, time: f32) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.text(
            pos2(row.left(), row.center().y),
            Align2::LEFT_CENTER,
            "History",
            FontId::new(26.0, semibold()),
            Color32::from_rgb(250, 250, 250),
        );

        let close_rect =
            Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), Vec2::splat(34.0));
        let close = ui
            .interact(close_rect, Id::new("lumox_history_close"), Sense::click())
            .on_hover_text("Close (Esc)");
        if close.hovered() {
            painter.rect_filled(
                close_rect,
                CornerRadius::same(12),
                Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            );
        }
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(18.0),
            if close.hovered() { TEXT } else { TEXT_DIM },
        );
        if close.clicked() {
            self.close();
        }

        let search = Rect::from_min_max(
            pos2(row.left() + 124.0, row.top()),
            pos2(close_rect.left() - 12.0, row.bottom()),
        );
        let id = Id::new("lumox_history_search");
        if ui.ctx().memory(|m| m.has_focus(id)) {
            draw_glow(&painter, search, 21.0, time);
        }
        painter.rect_filled(
            search,
            CornerRadius::same(21),
            Color32::from_rgb(10, 10, 13),
        );
        draw_beam(&painter, search, 21.0, time, 1.0);
        // Magnifier.
        let m = pos2(search.left() + 24.0, search.center().y - 1.0);
        painter.circle_stroke(
            m,
            5.5,
            Stroke::new(1.8_f32, Color32::from_rgb(161, 161, 170)),
        );
        painter.line_segment(
            [pos2(m.x + 4.2, m.y + 4.2), pos2(m.x + 8.0, m.y + 8.0)],
            Stroke::new(1.8_f32, Color32::from_rgb(161, 161, 170)),
        );

        let field = Rect::from_min_max(
            pos2(search.left() + 44.0, search.top() + 8.0),
            pos2(search.right() - 16.0, search.bottom() - 8.0),
        );
        ui.scope(|ui| {
            let v = ui.visuals_mut();
            v.extreme_bg_color = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = Stroke::NONE;
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.active.bg_stroke = Stroke::NONE;
            v.selection.stroke = Stroke::NONE;
            ui.put(
                field,
                egui::TextEdit::singleline(&mut self.search)
                    .id(id)
                    .hint_text("Search history")
                    .font(FontId::proportional(14.0))
                    .desired_width(field.width()),
            );
        });
    }

    /// Segmented pills. Returns true when "Clear browsing data" was clicked.
    fn pills(&mut self, ui: &mut egui::Ui) -> bool {
        const PILLS: [(&str, bool); 4] = [
            ("List", true),
            ("By group", false),
            ("Tabs from other devices", false),
            ("Clear browsing data", true),
        ];
        let font = FontId::proportional(13.0);
        let widths: Vec<f32> = PILLS
            .iter()
            .map(|(label, _)| {
                ui.painter()
                    .layout_no_wrap(label.to_string(), font.clone(), TEXT)
                    .size()
                    .x
                    + 32.0
            })
            .collect();
        let total = widths.iter().sum::<f32>() + 8.0 + 6.0 * (PILLS.len() - 1) as f32;
        let (bar, _) = ui.allocate_exact_size(vec2(total, 44.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(
            bar,
            CornerRadius::same(22),
            Color32::from_rgba_unmultiplied(255, 255, 255, 13),
        );

        let mut x = bar.left() + 4.0;
        let mut clear = false;
        for (i, ((label, enabled), w)) in PILLS.iter().zip(widths).enumerate() {
            let pill = Rect::from_min_size(pos2(x, bar.top() + 4.0), vec2(w, 36.0));
            x += w + 6.0;
            let response = ui.interact(
                pill,
                Id::new(("lumox_history_pill", i)),
                if *enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let response = if *enabled {
                response
            } else {
                response.on_hover_text("Coming soon")
            };
            let color = if i == 0 {
                painter.rect_filled(
                    pill,
                    CornerRadius::same(18),
                    Color32::from_rgb(250, 250, 250),
                );
                Color32::BLACK
            } else if *enabled && response.hovered() {
                painter.rect_filled(
                    pill,
                    CornerRadius::same(18),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                );
                TEXT
            } else if *enabled {
                Color32::from_rgb(161, 161, 170)
            } else {
                Color32::from_rgb(90, 90, 98)
            };
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                *label,
                font.clone(),
                color,
            );
            if i == 3 && response.clicked() {
                clear = true;
            }
        }
        clear
    }

    /// Glass bar with "N items selected · Cancel · Delete", shown while rows are ticked.
    fn action_bar(&mut self, ui: &mut egui::Ui, history: &mut History, time: f32) {
        let show = ui.ctx().animate_bool_with_time(
            Id::new("lumox_history_bar"),
            !self.selected.is_empty(),
            0.25,
        );
        if show <= 0.01 {
            return;
        }
        let (bar, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 58.0 * show), Sense::hover());
        let bar = Rect::from_min_size(bar.min, vec2(bar.width(), 58.0));
        let painter = ui.painter().clone();
        let a = |v: f32| (v * show) as u8;
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 40,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, a(60.0)),
        };
        painter.add(glow.as_shape(bar, 18u8));
        painter.rect_filled(
            bar,
            CornerRadius::same(18),
            Color32::from_rgba_unmultiplied(28, 24, 44, a(245.0)),
        );
        painter.line_segment(
            [
                pos2(bar.left() + 18.0, bar.top() + 1.0),
                pos2(bar.right() - 18.0, bar.top() + 1.0),
            ],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(255, 255, 255, a(85.0)),
            ),
        );
        painter.rect_stroke(
            bar,
            CornerRadius::same(18),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(255, 255, 255, a(38.0)),
            ),
            StrokeKind::Inside,
        );

        let n = self.selected.len();
        let label = if n == 1 {
            "1 item selected".to_string()
        } else {
            format!("{n} items selected")
        };
        painter.text(
            pos2(bar.left() + 20.0, bar.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, a(255.0)),
        );

        // Delete (pink → violet glow) and Cancel pills, right-aligned.
        let delete = Rect::from_min_size(
            pos2(bar.right() - 10.0 - 88.0, bar.center().y - 18.0),
            vec2(88.0, 36.0),
        );
        let cancel = Rect::from_min_size(
            pos2(delete.left() - 10.0 - 88.0, delete.top()),
            vec2(88.0, 36.0),
        );
        let cancel_r = ui.interact(cancel, Id::new("lumox_history_cancel"), Sense::click());
        painter.rect_filled(
            cancel,
            CornerRadius::same(18),
            Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                if cancel_r.hovered() { 30 } else { 16 },
            ),
        );
        painter.rect_stroke(
            cancel,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
            StrokeKind::Inside,
        );
        painter.text(
            cancel.center(),
            Align2::CENTER_CENTER,
            "Cancel",
            FontId::proportional(13.0),
            TEXT,
        );

        let delete_r = ui.interact(delete, Id::new("lumox_history_delete"), Sense::click());
        let pulse = 0.8 + 0.2 * (time * 3.0).sin();
        let delete_glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 22,
            spread: 0,
            color: with_alpha(PINK, (110.0 * pulse) as u8),
        };
        painter.add(delete_glow.as_shape(delete, 18u8));
        // Two halves fake the pink→violet gradient of the mockup button.
        painter.rect_filled(delete, CornerRadius::same(18), PINK);
        painter.rect_filled(
            Rect::from_min_max(pos2(delete.center().x, delete.top()), delete.max),
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 18,
                se: 18,
            },
            Color32::from_rgb(168, 85, 247),
        );
        painter.text(
            delete.center(),
            Align2::CENTER_CENTER,
            "Delete",
            FontId::new(13.0, semibold()),
            Color32::WHITE,
        );

        if cancel_r.clicked() {
            self.selected.clear();
        }
        if delete_r.clicked() {
            let indices: Vec<usize> = history
                .visits()
                .iter()
                .enumerate()
                .filter(|(_, v)| self.selected.contains(&(v.time, v.url.clone())))
                .map(|(i, _)| i)
                .collect();
            history.remove_many(&indices);
            self.selected.clear();
        }
    }

    /// One rounded card per calendar day, newest first.
    fn days(&mut self, ui: &mut egui::Ui, history: &History, commands: &mut Vec<Command>) {
        let query = self.search.to_lowercase();
        let today = local_time(now_secs()).day;
        let visible: Vec<usize> = history
            .visits()
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                query.is_empty()
                    || v.title.to_lowercase().contains(&query)
                    || v.url.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        if visible.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                let (title, sub) = if history.visits().is_empty() {
                    ("Nothing here yet", "Pages you visit will show up here.")
                } else {
                    ("No matches", "Try a different word.")
                };
                ui.label(RichText::new(title).size(18.0).color(TEXT));
                ui.label(RichText::new(sub).size(13.0).color(TEXT_DIM));
            });
            return;
        }

        // Split into days.
        let mut groups: Vec<(i64, String, Vec<usize>)> = Vec::new();
        for i in visible {
            let t = local_time(history.visits()[i].time);
            match groups.last_mut() {
                Some((day, _, rows)) if *day == t.day => rows.push(i),
                _ => groups.push((t.day, day_label(&t, today), vec![i])),
            }
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 22.0);
                for (_, label, rows) in groups {
                    egui::Frame::default()
                        .fill(CARD)
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                        ))
                        .corner_radius(CornerRadius::same(20))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(label.to_uppercase())
                                        .size(11.0)
                                        .monospace()
                                        .color(Color32::from_rgb(139, 139, 149)),
                                );
                            });
                            ui.add_space(8.0);
                            for i in rows {
                                self.row(ui, history, i, commands);
                            }
                        });
                }
                ui.add_space(20.0);
            });
    }

    /// One visit: checkbox · time · favicon square · title · domain.
    fn row(&mut self, ui: &mut egui::Ui, history: &History, i: usize, commands: &mut Vec<Command>) {
        let visit = &history.visits()[i];
        let key = (visit.time, visit.url.clone());
        let selected = self.selected.contains(&key);

        let (row, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
        let painter = ui.painter().clone();
        if selected {
            painter.rect_filled(
                row,
                CornerRadius::same(12),
                Color32::from_rgba_unmultiplied(139, 92, 246, 22),
            );
        } else if response.hovered() {
            painter.rect_filled(
                row,
                CornerRadius::same(12),
                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            );
        }

        // Checkbox.
        let cb = Rect::from_center_size(pos2(row.left() + 24.0, row.center().y), Vec2::splat(20.0));
        let cb_r = ui.interact(
            cb.expand(6.0),
            Id::new(("lumox_history_cb", i)),
            Sense::click(),
        );
        let t = ui.ctx().animate_bool_with_time(cb_r.id, selected, 0.2);
        if t > 0.01 {
            let glow = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 12,
                spread: 0,
                color: with_alpha(VIOLET, (150.0 * t) as u8),
            };
            painter.add(glow.as_shape(cb, 6u8));
            painter.rect_filled(
                cb,
                CornerRadius::same(6),
                with_alpha(VIOLET, (255.0 * t) as u8),
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(cb.center().x, cb.top()), cb.max),
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 6,
                    se: 6,
                },
                with_alpha(CYAN, (200.0 * t) as u8),
            );
            let c = cb.center();
            painter.line(
                vec![
                    pos2(c.x - 5.0, c.y),
                    pos2(c.x - 1.5, c.y + 4.0),
                    pos2(c.x + 5.0, c.y - 4.0),
                ],
                Stroke::new(2.4_f32, with_alpha(Color32::WHITE, (255.0 * t) as u8)),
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

        // Time, favicon square, title, domain.
        let lt = local_time(visit.time);
        painter.text(
            pos2(row.left() + 48.0, row.center().y),
            Align2::LEFT_CENTER,
            format!("{:02}:{:02}", lt.hour, lt.minute),
            FontId::monospace(12.0),
            FAINT,
        );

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
        let color = spectrum_at((hash % 1000) as f32 / 1000.0);
        let icon =
            Rect::from_center_size(pos2(row.left() + 126.0, row.center().y), Vec2::splat(20.0));
        painter.rect_filled(icon, CornerRadius::same(6), color);
        let letter = host
            .chars()
            .next()
            .unwrap_or('•')
            .to_uppercase()
            .to_string();
        painter.text(
            icon.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::new(11.0, semibold()),
            Color32::BLACK,
        );

        let domain_galley = painter.layout_no_wrap(host.clone(), FontId::proportional(13.0), FAINT);
        let domain_w = domain_galley.size().x;
        painter.galley(
            pos2(
                row.right() - 14.0 - domain_w,
                row.center().y - domain_galley.size().y / 2.0,
            ),
            domain_galley,
            FAINT,
        );

        let title = if visit.title.trim().is_empty() {
            host.clone()
        } else {
            visit.title.clone()
        };
        let max_chars = (((row.width() - 160.0 - domain_w - 30.0) / 7.5).max(10.0)) as usize;
        painter.text(
            pos2(row.left() + 148.0, row.center().y),
            Align2::LEFT_CENTER,
            truncate(&title, max_chars),
            FontId::proportional(14.0),
            Color32::from_rgb(244, 244, 245),
        );

        if cb_r.clicked() {
            if selected {
                self.selected.remove(&key);
            } else {
                self.selected.insert(key);
            }
        } else if response.clicked() {
            if self.selected.is_empty() {
                commands.push(Command::OpenUrl(visit.url.clone()));
                self.close();
            } else {
                // While selecting, clicking a row toggles it like Chrome does.
                if selected {
                    self.selected.remove(&key);
                } else {
                    self.selected.insert(key);
                }
            }
        }
    }
}
