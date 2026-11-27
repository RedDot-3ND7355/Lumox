//! First-run welcome, from the Welcome mockup: a full-window black overlay
//! with a drifting violet glow, a rim-lit card that slides between five
//! steps, a liquid stepper, and Back / continue pills.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::bookmarks::{Bookmarks, Source};
use crate::pages::{self, MUTED, PAGE_TEXT};
use crate::settings::Settings;
use crate::ui::{draw_beam, draw_glow, lerp_color, motion_scale, semibold, with_alpha, PALETTES};

const STEPS: [(&str, &str, &str); 5] = [
    (
        "Welcome to Lumox",
        "Chromium-class browsing, rebuilt in Rust and rendered by Servo. Takes about a minute to set up.",
        "Get started",
    ),
    (
        "Bring your stuff over",
        "Import bookmarks from the browser you use now. History and passwords come in a later build.",
        "Import and continue",
    ),
    (
        "Pick your glow",
        "Choose the rim colours for tabs, the address bar and focused controls. You can change this later in Settings › Appearance.",
        "Continue",
    ),
    (
        "Built in, no store needed",
        "These come with the browser. You can change them any time on the Extensions page.",
        "Continue",
    ),
    (
        "You're all set",
        "Lumox can't make itself your default browser yet (that needs the installer). You can set it in Windows Settings › Default apps.",
        "Start browsing",
    ),
];

const IMPORTS: [(&str, &str); 4] = [
    ("Chrome", "Bookmarks from your default profile"),
    ("Edge", "Bookmarks from your default profile"),
    ("Firefox", "Coming in a later build"),
    ("Start fresh", "Don't import anything"),
];

pub struct Welcome {
    step: usize,
    /// Direction of the last step change, for the slide-in.
    dir: f32,
    changed_at: f64,
    import: usize,
    message: Option<String>,
}

impl Default for Welcome {
    fn default() -> Self {
        Self {
            step: 0,
            dir: 1.0,
            changed_at: 0.0,
            import: if Source::Chrome.is_available() {
                0
            } else if Source::Edge.is_available() {
                1
            } else {
                3
            },
            message: None,
        }
    }
}

impl Welcome {
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Draw the welcome over `screen`. Returns true once it is finished.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        settings: &mut Settings,
        bookmarks: &mut Bookmarks,
    ) -> bool {
        let mut done = false;
        let time = ctx.input(|i| i.time);
        egui::Area::new(Id::new("lumox_welcome"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (full, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(full);
                painter.rect_filled(full, CornerRadius::ZERO, Color32::BLACK);
                // Drifting violet glow behind the card.
                let drift = ((time as f32) * 0.6 * motion_scale()).sin();
                let glow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 200,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(124, 58, 237, 70),
                };
                painter.add(glow.as_shape(
                    Rect::from_center_size(
                        pos2(
                            full.center().x + drift * 30.0,
                            full.top() + 120.0 - drift * 20.0,
                        ),
                        vec2(620.0 + drift * 60.0, 220.0),
                    ),
                    110u8,
                ));

                let card = Rect::from_center_size(
                    full.center(),
                    vec2(
                        720.0_f32.min(full.width() - 48.0),
                        520.0_f32.min(full.height() - 48.0),
                    ),
                );
                let t = time as f32;
                draw_glow(&painter, card, 28.0, t);
                painter.rect_filled(card, CornerRadius::same(28), Color32::from_rgb(10, 10, 13));
                painter.rect_stroke(
                    card,
                    CornerRadius::same(28),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                    StrokeKind::Inside,
                );
                draw_beam(&painter, card, 28.0, t, 0.8);

                // Step content slides and fades in from the direction we moved.
                let age = ((time - self.changed_at) as f32 / (0.45 * motion_scale().max(0.01)))
                    .clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - age).powi(3);
                let dx = (1.0 - ease) * 40.0 * self.dir;
                let alpha = ease;
                let inner = card.shrink2(vec2(44.0, 40.0)).translate(vec2(dx, 0.0));
                let fade = |c: Color32| with_alpha(c, (c.a() as f32 * alpha) as u8);

                let (heading, sub, cta) = STEPS[self.step];
                painter.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    format!("STEP {} OF 5", self.step + 1),
                    FontId::monospace(11.0),
                    fade(MUTED),
                );
                painter.text(
                    pos2(inner.left(), inner.top() + 26.0),
                    Align2::LEFT_TOP,
                    heading,
                    FontId::new(32.0, semibold()),
                    fade(PAGE_TEXT),
                );
                let galley = painter.layout(
                    sub.to_string(),
                    FontId::proportional(15.0),
                    fade(Color32::from_rgb(161, 161, 170)),
                    inner.width(),
                );
                let sub_h = galley.size().y;
                painter.galley(
                    pos2(inner.left(), inner.top() + 76.0),
                    galley,
                    Color32::WHITE,
                );
                let body = Rect::from_min_max(
                    pos2(inner.left(), inner.top() + 96.0 + sub_h),
                    pos2(inner.right(), card.bottom() - 110.0),
                );

                match self.step {
                    0 => {
                        // The Beam L mark, big and glowing.
                        let c = body.center();
                        let r = Rect::from_center_size(c, Vec2::splat(120.0));
                        draw_glow(&painter, r, 34.0, t);
                        painter.rect_filled(
                            r,
                            CornerRadius::same(34),
                            Color32::from_rgb(12, 12, 16),
                        );
                        draw_beam(&painter, r, 34.0, t, 1.4);
                        let s = Stroke::new(9.0_f32, fade(Color32::WHITE));
                        painter.line(
                            vec![
                                pos2(c.x - 18.0, c.y - 32.0),
                                pos2(c.x - 18.0, c.y + 28.0),
                                pos2(c.x + 26.0, c.y + 28.0),
                            ],
                            s,
                        );
                    }
                    1 => {
                        let w = (body.width() - 14.0) / 2.0;
                        for (i, (name, desc)) in IMPORTS.iter().enumerate() {
                            let rect = Rect::from_min_size(
                                pos2(
                                    body.left() + (i % 2) as f32 * (w + 14.0),
                                    body.top() + (i / 2) as f32 * 96.0,
                                ),
                                vec2(w, 84.0),
                            );
                            let enabled = match i {
                                0 => Source::Chrome.is_available(),
                                1 => Source::Edge.is_available(),
                                2 => false,
                                _ => true,
                            };
                            let desc = if enabled || i == 2 {
                                desc.to_string()
                            } else {
                                "Not found on this PC".to_string()
                            };
                            if option_card(
                                ui,
                                &painter,
                                rect,
                                ("lumox_wel_imp", i),
                                name,
                                &desc,
                                self.import == i,
                                enabled,
                                Color32::from_rgb(139, 92, 246),
                                alpha,
                            ) {
                                self.import = i;
                            }
                        }
                        if let Some(msg) = &self.message {
                            painter.text(
                                pos2(body.left(), body.top() + 196.0),
                                Align2::LEFT_TOP,
                                msg,
                                FontId::proportional(13.0),
                                fade(Color32::from_rgb(52, 211, 153)),
                            );
                        }
                    }
                    2 => {
                        let w = (body.width() - 3.0 * 14.0) / 4.0;
                        for (i, (name, colors)) in PALETTES.iter().enumerate() {
                            let rect = Rect::from_min_size(
                                pos2(body.left() + i as f32 * (w + 14.0), body.top()),
                                vec2(w, 150.0),
                            );
                            let selected = settings.palette as usize == i;
                            if option_card(
                                ui,
                                &painter,
                                rect,
                                ("lumox_wel_rim", i),
                                name,
                                "",
                                selected,
                                true,
                                colors[0],
                                alpha,
                            ) {
                                settings.palette = i as u8;
                            }
                            ring(
                                &painter,
                                pos2(rect.center().x, rect.top() + 58.0),
                                28.0,
                                colors,
                                alpha,
                            );
                        }
                    }
                    3 => {
                        let rows: [(&str, &str, Option<&mut bool>); 5] = [
                            (
                                "Ad and tracker blocker",
                                "EasyList and EasyPrivacy filters",
                                Some(&mut settings.block_ads),
                            ),
                            (
                                "Crypto-mining protection",
                                "Stops scripts that mine with your CPU",
                                Some(&mut settings.block_miners),
                            ),
                            (
                                "Tab freezer",
                                "Unload idle background tabs to save memory",
                                Some(&mut settings.auto_freeze),
                            ),
                            (
                                "Pop-up blocker and smooth scroll",
                                "Coming in a later build",
                                None,
                            ),
                            (
                                "Neon controls",
                                "Liquid-glass controls on unstyled pages · coming later",
                                None,
                            ),
                        ];
                        for (i, (name, desc, value)) in rows.into_iter().enumerate() {
                            let row = Rect::from_min_size(
                                pos2(body.left(), body.top() + i as f32 * 52.0),
                                vec2(body.width(), 46.0),
                            );
                            painter.text(
                                pos2(row.left(), row.top() + 4.0),
                                Align2::LEFT_TOP,
                                name,
                                FontId::proportional(14.5),
                                fade(PAGE_TEXT),
                            );
                            painter.text(
                                pos2(row.left(), row.top() + 24.0),
                                Align2::LEFT_TOP,
                                desc,
                                FontId::proportional(12.5),
                                fade(MUTED),
                            );
                            let tg = Rect::from_min_size(
                                pos2(row.right() - 44.0, row.top() + 8.0),
                                vec2(44.0, 26.0),
                            );
                            match value {
                                Some(v) => {
                                    if crate::extensions_page::toggle(
                                        ui,
                                        tg,
                                        &format!("lumox_wel_tg{i}"),
                                        *v,
                                    )
                                    .clicked()
                                    {
                                        *v = !*v;
                                    }
                                }
                                None => {
                                    painter.text(
                                        tg.right_center(),
                                        Align2::RIGHT_CENTER,
                                        "SOON",
                                        FontId::monospace(11.0),
                                        fade(MUTED),
                                    );
                                }
                            }
                        }
                    }
                    _ => {
                        let c = body.center();
                        let r = 44.0;
                        draw_glow(
                            &painter,
                            Rect::from_center_size(c, Vec2::splat(r * 2.0)),
                            r,
                            t,
                        );
                        painter.circle_filled(c, r, Color32::from_rgb(12, 12, 16));
                        painter.circle_stroke(
                            c,
                            r,
                            Stroke::new(1.5_f32, fade(Color32::from_rgb(52, 211, 153))),
                        );
                        painter.line(
                            vec![
                                pos2(c.x - 16.0, c.y + 1.0),
                                pos2(c.x - 4.0, c.y + 13.0),
                                pos2(c.x + 18.0, c.y - 12.0),
                            ],
                            Stroke::new(4.0_f32, fade(Color32::from_rgb(52, 211, 153))),
                        );
                    }
                }

                // Stepper: five dots; the current one stretches into a glowing pill.
                let stepper_y = card.bottom() - 46.0;
                let mut x = card.left() + 44.0;
                for i in 0..5 {
                    let w = ui.ctx().animate_value_with_time(
                        Id::new(("lumox_wel_dot", i)),
                        if i == self.step { 28.0 } else { 8.0 },
                        0.4,
                    );
                    let dot = Rect::from_min_size(pos2(x, stepper_y - 4.0), vec2(w, 8.0));
                    let color = if i <= self.step {
                        crate::ui::spectrum_at(i as f32 / 5.0)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 40)
                    };
                    if i == self.step {
                        let g = egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 14,
                            spread: 0,
                            color: with_alpha(color, 150),
                        };
                        painter.add(g.as_shape(dot, 4u8));
                    }
                    painter.rect_filled(dot, CornerRadius::same(4), color);
                    x += w + 8.0;
                }

                // Buttons.
                let cta_w = 22.0 + cta.len() as f32 * 8.6;
                let cta_rect = Rect::from_min_size(
                    pos2(card.right() - 44.0 - cta_w, stepper_y - 24.0),
                    vec2(cta_w, 48.0),
                );
                let back_rect = Rect::from_min_size(
                    pos2(cta_rect.left() - 12.0 - 96.0, cta_rect.top()),
                    vec2(96.0, 48.0),
                );
                if self.step > 0
                    && pages::ghost_pill(ui, back_rect, "lumox_wel_back", "Back", true).clicked()
                {
                    self.go(-1, time);
                }
                if pages::white_pill(ui, cta_rect, "lumox_wel_cta", cta).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    if self.step == 1 {
                        let source = match self.import {
                            0 => Some(Source::Chrome),
                            1 => Some(Source::Edge),
                            _ => None,
                        };
                        if let Some(source) = source {
                            self.message = Some(match bookmarks.import(source) {
                                Ok(n) => format!("Imported {n} bookmarks from {}", source.name()),
                                Err(e) => e,
                            });
                        }
                    }
                    if self.step == 4 {
                        settings.welcome_done = true;
                        done = true;
                    } else {
                        self.go(1, time);
                    }
                }
                // Skip link.
                let skip = Rect::from_min_size(
                    pos2(card.right() - 80.0, card.top() + 28.0),
                    vec2(48.0, 20.0),
                );
                let skip_r = ui.interact(skip, Id::new("lumox_wel_skip"), Sense::click());
                painter.text(
                    skip.right_center(),
                    Align2::RIGHT_CENTER,
                    "Skip",
                    FontId::proportional(13.0),
                    if skip_r.hovered() { PAGE_TEXT } else { MUTED },
                );
                if skip_r.clicked() {
                    settings.welcome_done = true;
                    done = true;
                }
            });
        ctx.request_repaint();
        done
    }

    fn go(&mut self, d: i32, time: f64) {
        let n = (self.step as i32 + d).clamp(0, 4) as usize;
        if n != self.step {
            self.step = n;
            self.dir = d as f32;
            self.changed_at = time;
        }
    }
}

/// A selectable card: tinted fill, coloured border and glow when chosen, lifts on hover.
#[allow(clippy::too_many_arguments)]
fn option_card(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: (&str, usize),
    name: &str,
    desc: &str,
    selected: bool,
    enabled: bool,
    color: Color32,
    alpha: f32,
) -> bool {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let lift = ui.ctx().animate_bool_with_time(
        Id::new(id).with("lift"),
        response.hovered() && enabled,
        0.3,
    );
    let sel = ui
        .ctx()
        .animate_bool_with_time(Id::new(id).with("sel"), selected, 0.35);
    let rect = rect.translate(vec2(0.0, -3.0 * lift));
    let a = |c: Color32| {
        with_alpha(
            c,
            (c.a() as f32 * alpha * if enabled { 1.0 } else { 0.45 }) as u8,
        )
    };
    if sel > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 30,
            spread: 0,
            color: a(with_alpha(color, (70.0 * sel) as u8)),
        };
        painter.add(g.as_shape(rect, 20u8));
    }
    let fill = lerp_color(
        Color32::from_rgb(10, 10, 14),
        lerp_color(Color32::from_rgb(10, 10, 14), color, 0.1),
        sel,
    );
    painter.rect_filled(rect, CornerRadius::same(20), a(fill));
    let border = lerp_color(
        Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        color,
        sel,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(20),
        Stroke::new(1.2_f32, a(border)),
        StrokeKind::Inside,
    );
    let text_y = if desc.is_empty() {
        rect.bottom() - 30.0
    } else {
        rect.top() + 20.0
    };
    painter.text(
        pos2(rect.left() + 20.0, text_y),
        Align2::LEFT_TOP,
        name,
        FontId::new(15.0, semibold()),
        a(PAGE_TEXT),
    );
    if !desc.is_empty() {
        painter.text(
            pos2(rect.left() + 20.0, rect.top() + 44.0),
            Align2::LEFT_TOP,
            desc,
            FontId::proportional(12.5),
            a(MUTED),
        );
    }
    enabled && response.clicked()
}

/// A colour ring blending through a palette.
fn ring(painter: &egui::Painter, c: Pos2, r: f32, colors: &[Color32; 4], alpha: f32) {
    let steps = 60;
    for k in 0..steps {
        let a0 = std::f32::consts::TAU * k as f32 / steps as f32;
        let a1 = std::f32::consts::TAU * (k + 1) as f32 / steps as f32;
        let t = k as f32 / steps as f32 * 3.0;
        let i = (t.floor() as usize).min(2);
        let col = lerp_color(colors[i], colors[i + 1], t - i as f32);
        let col = with_alpha(col, (255.0 * alpha) as u8);
        painter.line_segment(
            [
                pos2(c.x + r * a0.cos(), c.y + r * a0.sin()),
                pos2(c.x + r * a1.cos(), c.y + r * a1.sin()),
            ],
            Stroke::new(6.0_f32, col),
        );
    }
}
