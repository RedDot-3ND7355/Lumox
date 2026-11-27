//! The neon eyedropper: pick any colour on the page. A glass loupe with a
//! spectrum rim magnifies the pixels under the pointer; a click picks the
//! centre pixel and shows it on a glass card with HEX, RGB and HSL to copy,
//! plus the recently picked colours.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};

use crate::ui::{conic_rim, semibold, with_alpha, TEXT, TEXT_DIM};

const HALO: [Color32; 7] = [
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(139, 92, 246),
];

pub struct Eyedropper {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    picked: Option<(Color32, Pos2)>,
    copied: Option<(String, f64)>,
    pub rect: Rect,
}

pub enum EyedropperOut {
    Open,
    Closed,
    /// A colour was picked (#rrggbb), to remember.
    Picked(String),
}

impl Eyedropper {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
            picked: None,
            copied: None,
            rect: Rect::NOTHING,
        }
    }

    fn pixel(&self, x: i64, y: i64) -> Color32 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return Color32::BLACK;
        }
        let i = (y as usize * self.width + x as usize) * 4;
        Color32::from_rgb(self.rgba[i], self.rgba[i + 1], self.rgba[i + 2])
    }

    pub fn show(&mut self, ctx: &egui::Context, content: Rect, recent: &[String]) -> EyedropperOut {
        let mut out = EyedropperOut::Open;
        self.rect = content;
        let scale = self.width as f32 / content.width().max(1.0);
        let time = ctx.input(|i| i.time) as f32;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return EyedropperOut::Closed;
        }
        egui::Area::new(Id::new("lumox_eyedropper"))
            .order(egui::Order::Foreground)
            .fixed_pos(content.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(content.size(), Sense::click());
                let painter = ui.painter().clone();
                match self.picked {
                    None => {
                        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                        painter.rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(20));
                        let Some(p) = ui
                            .input(|i| i.pointer.hover_pos())
                            .filter(|p| r.contains(*p))
                        else {
                            return;
                        };
                        let px = ((p.x - r.left()) * scale) as i64;
                        let py = ((p.y - r.top()) * scale) as i64;
                        let centre = self.pixel(px, py);
                        // The loupe: 11×11 pixels, 10 px each, in a rounded glass frame.
                        const N: i64 = 11;
                        const CELL: f32 = 10.0;
                        let size = N as f32 * CELL;
                        let mut at = p + vec2(24.0, 24.0);
                        if at.x + size + 20.0 > r.right() {
                            at.x = p.x - 24.0 - size;
                        }
                        if at.y + size + 60.0 > r.bottom() {
                            at.y = p.y - 24.0 - size - 40.0;
                        }
                        let loupe = Rect::from_min_size(at, vec2(size, size));
                        let frame = loupe.expand(6.0);
                        let glow = egui::epaint::Shadow {
                            offset: [0, 10],
                            blur: 30,
                            spread: 0,
                            color: Color32::from_black_alpha(160),
                        };
                        painter.add(glow.as_shape(frame, 20u8));
                        painter.rect_filled(
                            frame,
                            CornerRadius::same(20),
                            Color32::from_rgb(12, 12, 16),
                        );
                        let cells = painter.with_clip_rect(loupe);
                        for dy in 0..N {
                            for dx in 0..N {
                                let c = self.pixel(px + dx - N / 2, py + dy - N / 2);
                                let cell = Rect::from_min_size(
                                    loupe.min + vec2(dx as f32 * CELL, dy as f32 * CELL),
                                    vec2(CELL, CELL),
                                );
                                cells.rect_filled(cell, CornerRadius::ZERO, c);
                            }
                        }
                        let mid = Rect::from_min_size(
                            loupe.min + vec2((N / 2) as f32 * CELL, (N / 2) as f32 * CELL),
                            vec2(CELL, CELL),
                        );
                        painter.rect_stroke(
                            mid,
                            CornerRadius::same(2),
                            Stroke::new(2.0_f32, Color32::WHITE),
                            StrokeKind::Outside,
                        );
                        conic_rim(&painter, frame, 20.0, &HALO, time);
                        // Hex chip under the loupe.
                        let chip = Rect::from_min_size(
                            pos2(frame.left(), frame.bottom() + 8.0),
                            vec2(frame.width(), 30.0),
                        );
                        painter.rect_filled(
                            chip,
                            CornerRadius::same(15),
                            Color32::from_rgb(18, 17, 26),
                        );
                        painter.circle_filled(
                            pos2(chip.left() + 16.0, chip.center().y),
                            7.0,
                            centre,
                        );
                        painter.text(
                            pos2(chip.left() + 30.0, chip.center().y),
                            Align2::LEFT_CENTER,
                            hex(centre),
                            FontId::monospace(12.5),
                            TEXT,
                        );
                        ui.ctx().request_repaint();
                        if resp.clicked() {
                            self.picked = Some((centre, p));
                            out = EyedropperOut::Picked(hex(centre));
                        }
                    }
                    Some((color, at)) => {
                        if resp.clicked() {
                            out = EyedropperOut::Closed;
                        }
                        let card = Rect::from_min_size(
                            pos2(
                                (at.x - 160.0).clamp(r.left() + 16.0, r.right() - 336.0),
                                (at.y + 20.0).min(r.bottom() - 330.0),
                            ),
                            vec2(320.0, 310.0),
                        );
                        let card_resp =
                            ui.interact(card, Id::new("lumox_eyedrop_card"), Sense::click());
                        let _ = card_resp;
                        let haze = egui::epaint::Shadow {
                            offset: [0, 14],
                            blur: 44,
                            spread: 0,
                            color: with_alpha(color, 90),
                        };
                        painter.add(haze.as_shape(card, 24u8));
                        crate::passwords::glass(&painter, card, 24.0);
                        conic_rim(&painter, card, 24.0, &HALO, time);
                        let inner = card.shrink(20.0);
                        let swatch = Rect::from_min_size(inner.min, vec2(inner.width(), 70.0));
                        let g = egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 26,
                            spread: 0,
                            color: with_alpha(color, 150),
                        };
                        painter.add(g.as_shape(swatch, 16u8));
                        painter.rect_filled(swatch, CornerRadius::same(16), color);
                        let (h, s, l) = hsl(color);
                        let rows = [
                            ("HEX", hex(color)),
                            (
                                "RGB",
                                format!("rgb({}, {}, {})", color.r(), color.g(), color.b()),
                            ),
                            ("HSL", format!("hsl({h}, {s}%, {l}%)")),
                        ];
                        let now = ui.input(|i| i.time);
                        for (k, (label, value)) in rows.iter().enumerate() {
                            let row = Rect::from_min_size(
                                pos2(inner.left(), swatch.bottom() + 14.0 + k as f32 * 38.0),
                                vec2(inner.width(), 32.0),
                            );
                            painter.text(
                                pos2(row.left(), row.center().y),
                                Align2::LEFT_CENTER,
                                *label,
                                FontId::monospace(10.5),
                                Color32::from_rgb(139, 139, 149),
                            );
                            painter.text(
                                pos2(row.left() + 44.0, row.center().y),
                                Align2::LEFT_CENTER,
                                value,
                                FontId::monospace(13.0),
                                TEXT,
                            );
                            let copy = Rect::from_min_size(
                                pos2(row.right() - 64.0, row.top()),
                                vec2(64.0, 30.0),
                            );
                            let done = self
                                .copied
                                .as_ref()
                                .is_some_and(|(v, t)| v == value && now - t < 1.5);
                            if crate::download_page::act(
                                ui,
                                copy,
                                ("lumox_eyedrop_copy", k),
                                if done { "Copied" } else { "Copy" },
                                true,
                            ) {
                                crate::page_controls::set_clipboard(value);
                                self.copied = Some((value.clone(), now));
                            }
                        }
                        // Recent colours.
                        let ry = swatch.bottom() + 14.0 + 3.0 * 38.0 + 8.0;
                        painter.text(
                            pos2(inner.left(), ry + 10.0),
                            Align2::LEFT_CENTER,
                            "RECENT",
                            FontId::monospace(10.5),
                            Color32::from_rgb(139, 139, 149),
                        );
                        for (k, c) in recent.iter().take(8).enumerate() {
                            let Some(col) = parse_hex(c) else { continue };
                            let dot = Rect::from_center_size(
                                pos2(inner.left() + 70.0 + k as f32 * 26.0, ry + 10.0),
                                vec2(20.0, 20.0),
                            );
                            let d = ui.interact(
                                dot,
                                Id::new(("lumox_eyedrop_recent", k)),
                                Sense::click(),
                            );
                            painter.circle_filled(
                                dot.center(),
                                if d.hovered() { 10.0 } else { 9.0 },
                                col,
                            );
                            painter.circle_stroke(
                                dot.center(),
                                9.5,
                                Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 40),
                                ),
                            );
                            if d.clicked() {
                                self.picked = Some((col, at));
                            }
                        }
                        let again = Rect::from_min_size(
                            pos2(inner.left(), inner.bottom() - 34.0),
                            vec2(120.0, 34.0),
                        );
                        let done = Rect::from_min_size(
                            pos2(inner.right() - 90.0, inner.bottom() - 34.0),
                            vec2(90.0, 34.0),
                        );
                        if crate::download_page::act(
                            ui,
                            again,
                            "lumox_eyedrop_again",
                            "Pick again",
                            true,
                        ) {
                            self.picked = None;
                        }
                        if crate::pages::white_pill(ui, done, "lumox_eyedrop_done", "Done")
                            .clicked()
                        {
                            out = EyedropperOut::Closed;
                        }
                        painter.text(
                            pos2(card.center().x, card.top() - 1.0),
                            Align2::CENTER_BOTTOM,
                            "",
                            FontId::new(1.0, semibold()),
                            TEXT_DIM,
                        );
                    }
                }
                crate::ui::mark_popup(ui);
            });
        out
    }
}

pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn hsl(c: Color32) -> (u32, u32, u32) {
    let (r, g, b) = (
        c.r() as f32 / 255.0,
        c.g() as f32 / 255.0,
        c.b() as f32 / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0, 0, (l * 100.0).round() as u32);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (
        h.round() as u32 % 360,
        (s * 100.0).round() as u32,
        (l * 100.0).round() as u32,
    )
}
