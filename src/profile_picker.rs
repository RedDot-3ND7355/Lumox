//! "When Lumox starts: Ask me": a card over the first window listing every
//! profile. Picking one opens it (and closes this window, unless it's the
//! main profile, which this window already is).

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, Sense, Stroke};

use crate::ui::{draw_beam, semibold, with_alpha, TEXT, TEXT_DIM};

const TILE: f32 = 132.0;
const GAP: f32 = 14.0;
const RADIUS: f32 = 22.0;

/// Draw the picker over `area`; returns the chosen profile's folder ("" = main).
pub fn show(ctx: &egui::Context, area: Rect) -> Option<String> {
    let book = crate::storage::profile_book();
    let all = book.all();
    let per_row = all.len().clamp(1, 4);
    let rows = all.len().div_ceil(per_row);
    let width = per_row as f32 * TILE + (per_row as f32 - 1.0) * GAP + 64.0;
    let height = 118.0 + rows as f32 * (TILE + GAP) + 24.0;
    let rect = Rect::from_center_size(area.center(), vec2(width.max(420.0), height));
    let time = ctx.input(|i| i.time) as f32;

    let veil = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::new("lumox_profile_pick"),
    ));
    veil.rect_filled(
        area,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(5, 5, 7, 235),
    );

    let mut picked = None;
    egui::Area::new(Id::new("lumox_profile_pick"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let _ = ui.allocate_exact_size(rect.size(), Sense::click());
            let painter = ui.painter().clone();
            if !crate::neon::glass(&painter, rect, RADIUS) {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(RADIUS as u8),
                    Color32::from_rgb(20, 16, 32),
                );
            }
            crate::ui::gradient_rect(
                &painter,
                rect,
                RADIUS,
                160.0,
                &[
                    Color32::from_rgba_unmultiplied(29, 23, 48, 226),
                    Color32::from_rgba_unmultiplied(14, 13, 22, 234),
                ],
            );
            draw_beam(&painter, rect, RADIUS, time, 1.0);
            painter.text(
                pos2(rect.center().x, rect.top() + 40.0),
                Align2::CENTER_CENTER,
                "Who's browsing?",
                FontId::new(22.0, semibold()),
                TEXT,
            );
            painter.text(
                pos2(rect.center().x, rect.top() + 70.0),
                Align2::CENTER_CENTER,
                "Pick a profile. Change this in Settings › You and sync.",
                FontId::proportional(13.0),
                TEXT_DIM,
            );
            let grid_w = per_row as f32 * TILE + (per_row as f32 - 1.0) * GAP;
            let left = rect.center().x - grid_w / 2.0;
            for (i, p) in all.iter().enumerate() {
                let (r, c) = (i / per_row, i % per_row);
                let tile = Rect::from_min_size(
                    pos2(
                        left + c as f32 * (TILE + GAP),
                        rect.top() + 104.0 + r as f32 * (TILE + GAP),
                    ),
                    vec2(TILE, TILE),
                );
                let resp = ui.interact(
                    tile,
                    Id::new(("lumox_pick_prof", p.dir.as_str())),
                    Sense::click(),
                );
                let (cr, cg, cb) = p.rgb();
                let color = Color32::from_rgb(cr, cg, cb);
                let hover = ui
                    .ctx()
                    .animate_bool_with_time(resp.id, resp.hovered(), 0.2);
                painter.rect_filled(
                    tile,
                    CornerRadius::same(18),
                    Color32::from_rgba_unmultiplied(255, 255, 255, (6.0 + 10.0 * hover) as u8),
                );
                painter.rect_stroke(
                    tile,
                    CornerRadius::same(18),
                    Stroke::new(1.0_f32, with_alpha(color, (40.0 + 120.0 * hover) as u8)),
                    egui::StrokeKind::Inside,
                );
                let av = Rect::from_center_size(
                    pos2(tile.center().x, tile.top() + 50.0),
                    vec2(56.0, 56.0),
                );
                if hover > 0.01 {
                    painter.circle_filled(
                        av.center(),
                        36.0,
                        with_alpha(color, (40.0 * hover) as u8),
                    );
                }
                painter.rect_filled(av, CornerRadius::same(17), with_alpha(color, 36));
                painter.rect_stroke(
                    av,
                    CornerRadius::same(17),
                    Stroke::new(1.0_f32, with_alpha(color, 160)),
                    egui::StrokeKind::Inside,
                );
                let label = p.label();
                painter.text(
                    av.center(),
                    Align2::CENTER_CENTER,
                    label
                        .chars()
                        .next()
                        .map(|ch| ch.to_uppercase().to_string())
                        .unwrap_or_default(),
                    FontId::new(22.0, semibold()),
                    color,
                );
                painter.text(
                    pos2(tile.center().x, tile.bottom() - 34.0),
                    Align2::CENTER_CENTER,
                    crate::ui::truncate(&label, 16),
                    FontId::new(14.0, semibold()),
                    TEXT,
                );
                painter.text(
                    pos2(tile.center().x, tile.bottom() - 16.0),
                    Align2::CENTER_CENTER,
                    if p.is_main() {
                        "main profile"
                    } else {
                        "profile"
                    },
                    FontId::monospace(10.5),
                    TEXT_DIM,
                );
                if resp.clicked() {
                    picked = Some(p.dir.clone());
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                picked = Some(String::new());
            }
        });
    if picked.is_none() {
        ctx.request_repaint();
    }
    picked
}
