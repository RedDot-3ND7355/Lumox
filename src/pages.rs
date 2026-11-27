//! Shared pieces for Lumox's full pages (History, Bookmarks, Extensions,
//! Settings): the black page with its violet glow, the beam-rimmed search
//! capsule, segmented pills, white/ghost pill buttons, the liquid side nav,
//! and letter tiles — all taken from the mockups.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::ui::{draw_beam, draw_glow, semibold, spectrum_at, with_alpha, TEXT};

/// Which full page is showing over the web content.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageKind {
    History,
    Bookmarks,
    Extensions,
    Settings,
    Downloads,
}

pub const PAGE_TEXT: Color32 = Color32::from_rgb(250, 250, 250);
pub const CARD: Color32 = Color32::from_rgb(8, 8, 11);
pub const MUTED: Color32 = Color32::from_rgb(113, 113, 122);

/// Draw a page over `area` and give the closure a UI covering it.
pub fn page(ctx: &egui::Context, id: &str, area: Rect, add: impl FnOnce(&mut egui::Ui, Rect)) {
    egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .fixed_pos(area.min)
        .show(ctx, |ui| {
            let (page, _) = ui.allocate_exact_size(area.size(), Sense::click());
            let painter = ui.painter().with_clip_rect(page);
            painter.rect_filled(page, CornerRadius::ZERO, crate::ui::theme_bg());
            let glow = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 160,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(124, 58, 237, 55),
            };
            painter.add(glow.as_shape(
                Rect::from_center_size(
                    pos2(page.center().x, page.top() - 60.0),
                    vec2(700.0, 160.0),
                ),
                80u8,
            ));
            add(ui, page);
        });
}

/// Page title text, Inter SemiBold.
pub fn title(painter: &egui::Painter, pos: Pos2, text: &str, size: f32) {
    painter.text(
        pos,
        Align2::LEFT_CENTER,
        text,
        FontId::new(size, semibold()),
        PAGE_TEXT,
    );
}

/// The capsule search field with the travelling beam (42 px tall).
pub fn beam_search(ui: &mut egui::Ui, rect: Rect, id: &str, text: &mut String, hint: &str) {
    let time = ui.input(|i| i.time) as f32;
    let id = Id::new(id);
    let painter = ui.painter().clone();
    let radius = rect.height() / 2.0;
    if ui.ctx().memory(|m| m.has_focus(id)) {
        draw_glow(&painter, rect, radius, time);
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        Color32::from_rgb(10, 10, 13),
    );
    draw_beam(&painter, rect, radius, time, 1.0);
    let m = pos2(rect.left() + 24.0, rect.center().y - 1.0);
    let grey = Stroke::new(1.8_f32, Color32::from_rgb(161, 161, 170));
    painter.circle_stroke(m, 5.5, grey);
    painter.line_segment(
        [pos2(m.x + 4.2, m.y + 4.2), pos2(m.x + 8.0, m.y + 8.0)],
        grey,
    );

    // One line tall and centred, so text and placeholder sit in the middle.
    let field = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.center().y - 10.0),
        pos2(rect.right() - 16.0, rect.center().y + 10.0),
    );
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_stroke = Stroke::NONE;
        v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
        let r = ui.put(
            field,
            egui::TextEdit::singleline(text)
                .id(id)
                .hint_text(
                    egui::RichText::new(hint)
                        .font(FontId::proportional(14.0))
                        .color(Color32::from_rgb(113, 113, 122)),
                )
                .font(FontId::proportional(14.0))
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center)
                .min_size(field.size())
                .desired_width(field.width()),
        );
        crate::page_controls::text_menu(&r, id, text, false, false);
    });
}

/// Segmented pills (white = selected). `enabled[i] == false` shows "Coming soon".
/// Returns the clicked index.
pub fn segmented(
    ui: &mut egui::Ui,
    id: &str,
    options: &[&str],
    selected: usize,
    enabled: &[bool],
) -> Option<usize> {
    let font = FontId::proportional(13.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap(o.to_string(), font.clone(), TEXT)
                .size()
                .x
                + 32.0
        })
        .collect();
    let total = widths.iter().sum::<f32>() + 8.0 + 4.0 * options.len().saturating_sub(1) as f32;
    let (bar, _) = ui.allocate_exact_size(vec2(total, 40.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        bar,
        CornerRadius::same(20),
        Color32::from_rgba_unmultiplied(255, 255, 255, 13),
    );

    // The white selection slides between options.
    let mut lefts = Vec::with_capacity(options.len());
    let mut x = bar.left() + 4.0;
    for w in &widths {
        lefts.push(x);
        x += w + 4.0;
    }
    let target_x = lefts.get(selected).copied().unwrap_or(bar.left() + 4.0);
    let target_w = widths.get(selected).copied().unwrap_or(0.0);
    let sx = ui
        .ctx()
        .animate_value_with_time(Id::new((id, "x")), target_x, 0.3);
    let sw = ui
        .ctx()
        .animate_value_with_time(Id::new((id, "w")), target_w, 0.3);
    painter.rect_filled(
        Rect::from_min_size(pos2(sx, bar.top() + 4.0), vec2(sw, 32.0)),
        CornerRadius::same(16),
        Color32::from_rgb(250, 250, 250),
    );

    let mut clicked = None;
    for (i, option) in options.iter().enumerate() {
        let on = enabled.get(i).copied().unwrap_or(true);
        let rect = Rect::from_min_size(pos2(lefts[i], bar.top() + 4.0), vec2(widths[i], 32.0));
        let response = ui.interact(
            rect,
            Id::new((id, i)),
            if on { Sense::click() } else { Sense::hover() },
        );
        let response = if on {
            response
        } else {
            response.on_hover_text("Coming soon")
        };
        let color = if i == selected {
            Color32::BLACK
        } else if !on {
            Color32::from_rgb(82, 82, 90)
        } else if response.hovered() {
            TEXT
        } else {
            Color32::from_rgb(161, 161, 170)
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            *option,
            font.clone(),
            color,
        );
        if response.clicked() && i != selected {
            clicked = Some(i);
        }
    }
    clicked
}

/// Solid white pill with a soft white glow (primary action).
pub fn white_pill(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str) -> egui::Response {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let painter = ui.painter();
    let glow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 22,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(
            255,
            255,
            255,
            if response.hovered() { 90 } else { 55 },
        ),
    };
    painter.add(glow.as_shape(rect, (rect.height() / 2.0) as u8));
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        Color32::from_rgb(250, 250, 250),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(13.0, semibold()),
        Color32::BLACK,
    );
    response
}

/// Quiet outlined pill (secondary action). Disabled pills say "Coming soon".
pub fn ghost_pill(
    ui: &mut egui::Ui,
    rect: Rect,
    id: &str,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response
    } else {
        response.on_hover_text("Coming soon")
    };
    let painter = ui.painter();
    let fill = if enabled && response.hovered() {
        30
    } else {
        16
    };
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        Color32::from_rgba_unmultiplied(255, 255, 255, fill),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        if enabled {
            TEXT
        } else {
            Color32::from_rgb(90, 90, 98)
        },
    );
    response
}

/// A left navigation list with the liquid highlight: a fast blob and a slow
/// blob that stretch between items, rimmed by the travelling beam.
/// `items` = (label, trailing text such as a count). Returns the clicked index.
pub fn side_nav(
    ui: &mut egui::Ui,
    id: &str,
    rect: Rect,
    items: &[(String, String)],
    selected: usize,
    icon: impl Fn(&egui::Painter, usize, Pos2, Color32),
) -> Option<usize> {
    let time = ui.input(|i| i.time) as f32;
    let painter = ui.painter().clone();
    // 42 px per row, tighter when the window is short.
    let step = (rect.height() / items.len().max(1) as f32).clamp(30.0, 42.0);
    let row_h = step - 2.0;
    let target = rect.top() + selected as f32 * step;
    let head = ui
        .ctx()
        .animate_value_with_time(Id::new((id, "head")), target, 0.22);
    let tail = ui
        .ctx()
        .animate_value_with_time(Id::new((id, "tail")), target, 0.6);
    let top = head.min(tail);
    let bottom = head.max(tail) + row_h;
    let squeeze = ((head - tail).abs() * 0.05).min(8.0);
    let blob = Rect::from_min_max(
        pos2(rect.left() + squeeze, top),
        pos2(rect.right() - squeeze, bottom),
    );
    painter.rect_filled(blob, CornerRadius::same(14), Color32::from_rgb(36, 28, 61));
    let core = Rect::from_min_size(pos2(rect.left(), head), vec2(rect.width(), row_h));
    draw_beam(&painter, core, 14.0, time, 1.0);

    let mut clicked = None;
    for (i, (label, trailing)) in items.iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(rect.left(), rect.top() + i as f32 * step),
            vec2(rect.width(), row_h),
        );
        let response = ui.interact(row, Id::new((id, "item", i)), Sense::click());
        let active = i == selected;
        let shift = ui.ctx().animate_bool_with_time(
            Id::new((id, "hover", i)),
            response.hovered() && !active,
            0.2,
        ) * 4.0;
        let color = if active {
            Color32::WHITE
        } else if response.hovered() {
            TEXT
        } else {
            Color32::from_rgb(161, 161, 170)
        };
        let icon_color = if active {
            Color32::from_rgb(196, 181, 253)
        } else {
            MUTED
        };
        icon(
            &painter,
            i,
            pos2(row.left() + 24.0 + shift, row.center().y),
            icon_color,
        );
        painter.text(
            pos2(row.left() + 46.0 + shift, row.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
        if !trailing.is_empty() {
            painter.text(
                pos2(row.right() - 14.0, row.center().y),
                Align2::RIGHT_CENTER,
                trailing,
                FontId::monospace(11.0),
                MUTED,
            );
        }
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Rounded square with an initial, in a neon colour picked from `seed`, with a glow.
pub fn letter_tile(painter: &egui::Painter, rect: Rect, seed: &str, letter: &str) {
    let hash = seed
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let color = spectrum_at((hash % 1000) as f32 / 1000.0);
    let r = (rect.width() * 0.3) as u8;
    let glow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 18,
        spread: 0,
        color: with_alpha(color, 90),
    };
    painter.add(glow.as_shape(rect, r));
    painter.rect_filled(rect, CornerRadius::same(r), color);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new(rect.height() * 0.4, semibold()),
        Color32::BLACK,
    );
}

/// Uppercase mono section label, like "BUILT IN · ALWAYS AVAILABLE".
pub fn label(painter: &egui::Painter, pos: Pos2, text: &str) {
    painter.text(
        pos,
        Align2::LEFT_CENTER,
        text.to_uppercase(),
        FontId::monospace(11.0),
        Color32::from_rgb(139, 139, 149),
    );
}

/// A rounded dark card (Frame) used for settings groups and lists.
pub fn card_frame() -> egui::Frame {
    egui::Frame::default()
        .fill(CARD)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        ))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(22, 6))
}

/// Folder outline icon (bookmarks nav).
pub fn folder_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8_f32, color);
    painter.add(egui::Shape::closed_line(
        vec![
            pos2(c.x - 8.0, c.y - 6.0),
            pos2(c.x - 3.0, c.y - 6.0),
            pos2(c.x - 1.0, c.y - 4.0),
            pos2(c.x + 8.0, c.y - 4.0),
            pos2(c.x + 8.0, c.y + 6.0),
            pos2(c.x - 8.0, c.y + 6.0),
        ],
        s,
    ));
}

/// Small dot icon used where a section has no special glyph.
pub fn dot_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    painter.circle_stroke(c, 5.0, Stroke::new(1.8_f32, color));
}

/// The mockups' range slider: a 5 px violet→blue→cyan track and a 20 px
/// glowing white thumb (`box-shadow: 0 0 14px #a5b4fcaa`). Optionally shows
/// the value in monospace after the track (e.g. "100 px"). Returns true when
/// the value changed.
pub fn neon_slider(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    label: Option<String>,
) -> bool {
    let label_w = if label.is_some() { 64.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width + label_w, 26.0), Sense::hover());
    // The track spans the whole width (like the meters above it); the thumb
    // travels inside it.
    let track = Rect::from_min_max(
        pos2(rect.left(), rect.center().y - 2.5),
        pos2(rect.left() + width, rect.center().y + 2.5),
    );
    let travel = track.shrink2(vec2(10.0, 0.0));
    let enabled = ui.is_enabled();
    let hit = Rect::from_min_max(
        pos2(rect.left(), rect.top()),
        pos2(rect.left() + width, rect.bottom()),
    );
    let response = ui.interact(
        hit,
        Id::new(id),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut changed = false;
    if enabled && (response.dragged() || response.clicked() || response.drag_started()) {
        if let Some(p) = response.interact_pointer_pos() {
            let f = ((p.x - travel.left()) / travel.width()).clamp(0.0, 1.0);
            let mut v = min + f * (max - min);
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            let v = v.clamp(min, max);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    let painter = ui.painter();
    let alpha = if enabled { 255 } else { 90 };
    crate::ui::gradient_capsule(
        painter,
        track,
        &[
            with_alpha(Color32::from_rgb(139, 92, 246), alpha),
            with_alpha(Color32::from_rgb(59, 130, 246), alpha),
            with_alpha(Color32::from_rgb(34, 211, 238), alpha),
        ],
    );
    let f = if max > min {
        ((*value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shown = ui
        .ctx()
        .animate_value_with_time(Id::new(id).with("pos"), f, 0.12);
    let c = pos2(travel.left() + travel.width() * shown, track.center().y);
    let grow = ui.ctx().animate_bool_with_time(
        Id::new(id).with("grow"),
        enabled && (response.hovered() || response.dragged()),
        0.25,
    );
    let r = 10.0 * (1.0 + 0.1 * grow);
    if enabled {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 14,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(165, 180, 252, (170.0 + 60.0 * grow) as u8),
        };
        painter.add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r as u8));
    }
    painter.circle_filled(c, r, with_alpha(Color32::from_rgb(244, 244, 245), alpha));
    if let Some(text) = label {
        painter.text(
            pos2(rect.left() + width + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::monospace(12.0),
            with_alpha(Color32::from_rgb(161, 161, 170), alpha),
        );
    }
    changed
}

/// `neon_slider` for whole numbers.
pub fn neon_slider_u32(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut u32,
    min: u32,
    max: u32,
    width: f32,
    suffix: &str,
) -> bool {
    let mut v = *value as f32;
    let label = (!suffix.is_empty()).then(|| format!("{}{}", value, suffix));
    let changed = neon_slider(ui, id, &mut v, min as f32, max as f32, 1.0, width, label);
    if changed {
        *value = v.round() as u32;
    }
    changed
}
