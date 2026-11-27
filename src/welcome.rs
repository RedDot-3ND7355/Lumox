//! First-run welcome, built from the Welcome mockup: an all-black window with
//! a drifting violet/cyan haze, the liquid stepper at the top, a centred
//! column (step label, big heading, sub-text, the step's choices) and Back /
//! a spinning-rim continue pill. Each step slides in from the side it came from.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::bookmarks::{Bookmarks, Source};
use crate::settings::Settings;
use crate::ui::{
    conic_rim, gradient_at, lerp_color, motion_scale, semibold, with_alpha, PALETTES, RIM,
};

const STEPS: [(&str, &str, &str); 5] = [
    ("Welcome to Lumox", "Chromium-class browsing, rebuilt in Rust and rendered by Servo. Takes about a minute to set up.", "Get started"),
    ("Bring your stuff over", "Import bookmarks from the browser you use now. Passwords can be imported from a .csv in the password manager.", "Import and continue"),
    ("Pick your glow", "Choose the rim colours for tabs, the address bar and focused controls. You can change this later in Appearance.", "Continue"),
    ("Built in, no store needed", "These come with the browser. Neon controls stays off unless you want it.", "Continue"),
    ("You're all set", "Lumox can't make itself the default browser yet (that needs the installer), so set it in Windows Settings › Default apps.", "Start browsing"),
];

/// Import choices, in the mockup's order.
const IMPORTS: [(&str, &str); 4] = [
    ("Chrome", "Bookmarks from your profile"),
    ("Firefox", "Bookmarks from your profile"),
    ("Edge", "Bookmarks from your profile"),
    ("Start fresh", "Skip importing"),
];

const HEADING: Color32 = Color32::from_rgb(250, 250, 250);
const SUB: Color32 = Color32::from_rgb(161, 161, 170);
const DIM: Color32 = Color32::from_rgb(139, 139, 149);
const STEPPER: Color32 = Color32::from_rgb(196, 181, 253);
const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);
/// One drift cycle of the background haze is 16 s.
const HAZE_RATE: f32 = std::f32::consts::TAU / 16.0;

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
            changed_at: f64::NEG_INFINITY,
            import: if Source::Chrome.is_available() {
                0
            } else if Source::Edge.is_available() {
                2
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
        let t = time as f32;
        egui::Area::new(Id::new("lumox_welcome"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (full, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(full);
                painter.rect_filled(full, CornerRadius::ZERO, Color32::BLACK);
                haze(&painter, full, t);

                // ── Liquid stepper ──────────────────────────────────────────
                let stepper = Rect::from_min_size(
                    pos2(full.center().x - 140.0, full.top() + 56.0),
                    vec2(280.0, 14.0),
                );
                self.stepper(ui, &painter, stepper);

                // ── The step's column ───────────────────────────────────────
                let compact = full.height() < 760.0;
                let heading_size = if compact { 40.0 } else { 54.0 };
                let gap = if compact { 22.0 } else { 30.0 };
                let width = (full.width() - 64.0).min(900.0);
                let (heading, sub, cta) = STEPS[self.step];
                let sub_galley = {
                    let mut job = egui::text::LayoutJob::simple(
                        sub.to_string(),
                        FontId::proportional(17.0),
                        SUB,
                        width.min(600.0),
                    );
                    job.halign = egui::Align::Center;
                    painter.layout_job(job)
                };
                let body_h = match self.step {
                    1 => 84.0,
                    2 => 124.0,
                    3 => 3.0 * 72.0 + 2.0 * 14.0,
                    _ => 0.0,
                };
                let mut total = 14.0
                    + gap
                    + heading_size * 1.05
                    + gap
                    + sub_galley.size().y
                    + gap
                    + 10.0
                    + 48.0;
                if body_h > 0.0 {
                    total += body_h + gap;
                }
                let space =
                    Rect::from_min_max(pos2(full.left(), stepper.bottom() + 24.0), full.max);
                let top = (space.center().y - total / 2.0).max(space.top());

                // Slide + fade in (0.7 s), from the side we moved towards.
                let dur = 0.7 * motion_scale().max(0.01) as f64;
                let p = (((time - self.changed_at) / dur) as f32).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - p).powi(3);
                let dx = 60.0 * self.dir * (1.0 - ease);
                let col = Rect::from_min_size(
                    pos2(full.center().x - width / 2.0 + dx, top),
                    vec2(width, total),
                );

                ui.scope(|ui| {
                    ui.set_opacity(ease);
                    let painter = ui.painter().with_clip_rect(full);
                    let cx = col.center().x;
                    let mut y = col.top();
                    painter.text(
                        pos2(cx, y + 7.0),
                        Align2::CENTER_CENTER,
                        spaced(&format!("STEP {} OF 5", self.step + 1)),
                        FontId::monospace(12.0),
                        DIM,
                    );
                    y += 14.0 + gap;
                    painter.text(
                        pos2(cx, y + heading_size * 0.525),
                        Align2::CENTER_CENTER,
                        heading,
                        FontId::new(heading_size, semibold()),
                        HEADING,
                    );
                    y += heading_size * 1.05 + gap;
                    let sub_h = sub_galley.size().y;
                    painter.galley(pos2(cx, y), sub_galley, SUB);
                    y += sub_h + gap;

                    if body_h > 0.0 {
                        let body = Rect::from_min_size(pos2(col.left(), y), vec2(width, body_h));
                        match self.step {
                            1 => self.imports(ui, body),
                            2 => rims(ui, body, settings),
                            _ => builtins(ui, body, settings),
                        }
                        if self.step == 1 {
                            if let Some(msg) = &self.message {
                                painter.text(
                                    pos2(cx, body.bottom() + 8.0),
                                    Align2::CENTER_TOP,
                                    msg,
                                    FontId::proportional(13.0),
                                    Color32::from_rgb(52, 211, 153),
                                );
                            }
                        }
                        y += body_h + gap;
                    }
                    y += 10.0;

                    // Buttons: Back (ghost) + the rim pill.
                    let cta_text = painter.layout_no_wrap(
                        cta.to_string(),
                        FontId::new(15.0, semibold()),
                        Color32::WHITE,
                    );
                    let cta_w = cta_text.size().x + 68.0;
                    let back_w = 96.0;
                    let row_w = cta_w + if self.step > 0 { back_w + 12.0 } else { 0.0 };
                    let mut x = cx - row_w / 2.0;
                    if self.step > 0 {
                        let back = Rect::from_min_size(pos2(x, y), vec2(back_w, 48.0));
                        if ghost(ui, back, "Back").clicked() {
                            self.go(-1, time);
                        }
                        x += back_w + 12.0;
                    }
                    let cta_rect = Rect::from_min_size(pos2(x, y), vec2(cta_w, 48.0));
                    let r = ui.interact(cta_rect, Id::new("lumox_wel_cta"), Sense::click());
                    conic_rim(&painter, cta_rect, 24.0, &RIM, t);
                    let inner = cta_rect.shrink(1.5);
                    painter.rect_filled(
                        inner,
                        CornerRadius::same(23),
                        if r.hovered() {
                            Color32::from_rgb(20, 20, 26)
                        } else {
                            Color32::from_rgb(10, 10, 13)
                        },
                    );
                    painter.galley(
                        inner.center() - cta_text.size() / 2.0,
                        cta_text,
                        Color32::WHITE,
                    );
                    if r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if self.step == 1 {
                            let source = match self.import {
                                0 => Some(Source::Chrome),
                                1 => Some(Source::Firefox),
                                2 => Some(Source::Edge),
                                _ => None,
                            };
                            if let Some(source) = source {
                                self.message = Some(match bookmarks.import(source) {
                                    Ok(n) => {
                                        format!("Imported {n} bookmarks from {}", source.name())
                                    }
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
                });

                // Skip, quietly in the corner.
                let skip = Rect::from_min_size(
                    pos2(full.right() - 80.0, full.top() + 50.0),
                    vec2(48.0, 24.0),
                );
                let skip_r = ui.interact(skip, Id::new("lumox_wel_skip"), Sense::click());
                painter.text(
                    skip.right_center(),
                    Align2::RIGHT_CENTER,
                    "Skip",
                    FontId::proportional(13.0),
                    if skip_r.hovered() {
                        HEADING
                    } else {
                        Color32::from_rgb(82, 82, 91)
                    },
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

    /// Five dots with a lilac bead that springs to the current step; a second,
    /// slower bead trails it and the two stay joined like the mockup's goo filter.
    fn stepper(&self, ui: &egui::Ui, painter: &egui::Painter, rect: Rect) {
        for i in 0..5 {
            let c = pos2(rect.left() + i as f32 * 64.0 + 12.0, rect.top() + 7.0);
            let color = if i <= self.step {
                STEPPER
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 51)
            };
            painter.circle_filled(c, 4.0, color);
        }
        let target = self.step as f32 * 64.0;
        let speed = motion_scale().max(0.01);
        let fast = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_wel_bead"), target, 0.5 * speed);
        let slow =
            ui.ctx()
                .animate_value_with_time(Id::new("lumox_wel_bead2"), target, 1.0 * speed);
        let big = Rect::from_min_size(pos2(rect.left() + fast, rect.top()), vec2(24.0, 14.0));
        let small = Rect::from_min_size(
            pos2(rect.left() + slow + 4.0, rect.top() + 2.0),
            vec2(16.0, 10.0),
        );
        let bridge = Rect::from_min_max(
            pos2(big.left().min(small.left()), rect.top() + 3.0),
            pos2(big.right().max(small.right()), rect.top() + 11.0),
        );
        painter.rect_filled(bridge, CornerRadius::same(4), STEPPER);
        painter.rect_filled(small, CornerRadius::same(5), STEPPER);
        painter.rect_filled(big, CornerRadius::same(7), STEPPER);
    }

    fn imports(&mut self, ui: &mut egui::Ui, body: Rect) {
        let w = (body.width() - 3.0 * 14.0) / 4.0;
        for (i, (name, desc)) in IMPORTS.iter().enumerate() {
            let rect = Rect::from_min_size(
                pos2(body.left() + i as f32 * (w + 14.0), body.top()),
                vec2(w, 84.0),
            );
            let enabled = match i {
                0 => Source::Chrome.is_available(),
                1 => Source::Firefox.is_available(),
                2 => Source::Edge.is_available(),
                _ => true,
            };
            let desc: &str = if enabled {
                desc
            } else {
                "Not found on this PC"
            };
            let r = opt(
                ui,
                rect,
                ("lumox_wel_imp", i),
                self.import == i,
                enabled,
                VIOLET,
            );
            let painter = ui.painter();
            let a = if enabled { 255 } else { 110 };
            painter.text(
                pos2(r.left() + 20.0, r.top() + 20.0),
                Align2::LEFT_TOP,
                *name,
                FontId::new(16.0, semibold()),
                with_alpha(Color32::from_rgb(244, 244, 245), a),
            );
            painter.text(
                pos2(r.left() + 20.0, r.top() + 49.0),
                Align2::LEFT_TOP,
                desc,
                FontId::proportional(12.5),
                with_alpha(DIM, a),
            );
            if enabled
                && ui
                    .interact(rect, Id::new(("lumox_wel_imp", i)), Sense::click())
                    .clicked()
            {
                self.import = i;
            }
        }
    }
}

/// The background haze: an ellipse of violet fading to cyan, drifting slowly.
fn haze(painter: &egui::Painter, full: Rect, t: f32) {
    let phase = (t * HAZE_RATE * motion_scale()).sin() * 0.5 + 0.5;
    let center = pos2(
        full.center().x + phase * 36.0,
        full.top() + 370.0 - phase * 20.0,
    );
    let scale = 1.0 + 0.12 * phase;
    for (size, blur, color) in [
        (
            vec2(760.0, 300.0),
            200u8,
            Color32::from_rgba_unmultiplied(8, 145, 178, 26),
        ),
        (
            vec2(520.0, 200.0),
            160u8,
            Color32::from_rgba_unmultiplied(124, 58, 237, 52),
        ),
    ] {
        let s = egui::epaint::Shadow {
            offset: [0, 0],
            blur,
            spread: 0,
            color,
        };
        painter.add(s.as_shape(Rect::from_center_size(center, size * scale * 0.6), 120u8));
    }
}

/// Letter-spaced uppercase label (CSS letter-spacing .18em).
fn spaced(text: &str) -> String {
    text.chars()
        .flat_map(|c| [c, '\u{2009}'])
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// A choice card (`.opt`): tinted fill, coloured border and glow when chosen,
/// lifts 3 px on hover. Returns the card's (lifted) rect for the caller to fill.
fn opt(
    ui: &mut egui::Ui,
    rect: Rect,
    id: (&str, usize),
    selected: bool,
    enabled: bool,
    color: Color32,
) -> Rect {
    let hovered = enabled && ui.rect_contains_pointer(rect);
    let lift = ui
        .ctx()
        .animate_bool_with_time(Id::new(id).with("lift"), hovered, 0.5);
    let sel = ui
        .ctx()
        .animate_bool_with_time(Id::new(id).with("sel"), selected, 0.5);
    let rect = rect.translate(vec2(0.0, -3.0 * crate::sidebar::back_out(lift)));
    let painter = ui.painter();
    if sel > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 30,
            spread: 0,
            color: with_alpha(color, (68.0 * sel) as u8),
        };
        painter.add(g.as_shape(rect, 20u8));
    }
    let base = Color32::from_rgb(10, 10, 14);
    painter.rect_filled(
        rect,
        CornerRadius::same(20),
        lerp_color(base, lerp_color(base, color, 0.1), sel),
    );
    let border = lerp_color(
        Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        color,
        sel,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(20),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    rect
}

fn rims(ui: &mut egui::Ui, body: Rect, settings: &mut Settings) {
    let w = (body.width() - 3.0 * 14.0) / 4.0;
    // Tint colour of each choice, from the mockup.
    let tints = [
        VIOLET,
        Color32::from_rgb(34, 211, 238),
        Color32::from_rgb(244, 63, 94),
        Color32::from_rgb(228, 228, 231),
    ];
    for (i, (name, colors)) in PALETTES.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(body.left() + i as f32 * (w + 14.0), body.top()),
            vec2(w, 124.0),
        );
        let selected = settings.palette as usize == i;
        let r = opt(ui, rect, ("lumox_wel_rim", i), selected, true, tints[i]);
        let painter = ui.painter();
        let c = pos2(r.center().x, r.top() + 48.0);
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 24,
            spread: 0,
            color: with_alpha(tints[i], 136),
        };
        painter.add(g.as_shape(Rect::from_center_size(c, Vec2::splat(56.0)), 28u8));
        let stops: Vec<Color32> = if i == 0 {
            RIM.to_vec()
        } else {
            colors.to_vec()
        };
        conic_disc(painter, c, 28.0, &stops);
        painter.text(
            pos2(c.x, r.bottom() - 32.0),
            Align2::CENTER_TOP,
            *name,
            FontId::new(15.0, semibold()),
            Color32::from_rgb(244, 244, 245),
        );
        if ui
            .interact(rect, Id::new(("lumox_wel_rim", i)), Sense::click())
            .clicked()
        {
            settings.palette = i as u8;
        }
    }
}

/// A disc filled with a conic gradient starting at the top.
fn conic_disc(painter: &egui::Painter, c: Pos2, r: f32, stops: &[Color32]) {
    const N: u32 = 72;
    let mut mesh = egui::Mesh::default();
    for k in 0..N {
        let f0 = k as f32 / N as f32;
        let f1 = (k + 1) as f32 / N as f32;
        let mid = gradient_at(stops, (f0 + f1) / 2.0);
        let at = |f: f32| {
            let a = f * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        };
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(c, mid);
        mesh.colored_vertex(at(f0), gradient_at(stops, f0));
        mesh.colored_vertex(at(f1), gradient_at(stops, f1));
        mesh.add_triangle(base, base + 1, base + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn builtins(ui: &mut egui::Ui, body: Rect, settings: &mut Settings) {
    let w = (body.width() - 14.0) / 2.0;
    let items: [(&str, &str, Option<u8>); 6] = [
        (
            "Ad and tracker blocking",
            "EasyList and EasyPrivacy filters",
            Some(0),
        ),
        (
            "Crypto-mining protection",
            "Stops scripts that mine with your CPU",
            Some(1),
        ),
        ("Tab freezer", "Unloads idle background tabs", Some(2)),
        (
            "Pop-up blocking",
            "Stops windows you didn't ask for",
            Some(3),
        ),
        (
            "Smooth scrolling",
            "Eased, inertial page scrolling",
            Some(4),
        ),
        ("Neon controls", "Restyles plain, unstyled pages", Some(5)),
    ];
    for (i, (name, desc, key)) in items.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(
                body.left() + (i % 2) as f32 * (w + 14.0),
                body.top() + (i / 2) as f32 * 86.0,
            ),
            vec2(w, 72.0),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(10, 10, 14));
        painter.rect_stroke(
            rect,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
            StrokeKind::Inside,
        );
        let a = if key.is_some() { 255 } else { 120 };
        painter.text(
            pos2(rect.left() + 20.0, rect.top() + 18.0),
            Align2::LEFT_TOP,
            name,
            FontId::new(15.0, semibold()),
            with_alpha(HEADING, a),
        );
        painter.text(
            pos2(rect.left() + 20.0, rect.top() + 39.0),
            Align2::LEFT_TOP,
            desc,
            FontId::proportional(12.5),
            with_alpha(DIM, a),
        );
        let tg = Rect::from_center_size(
            pos2(rect.right() - 20.0 - 22.0, rect.center().y),
            vec2(44.0, 26.0),
        );
        let id = format!("lumox_wel_tg{i}");
        match key {
            Some(k) => {
                let value = match k {
                    0 => &mut settings.block_ads,
                    1 => &mut settings.block_miners,
                    2 => &mut settings.auto_freeze,
                    3 => &mut settings.block_popups,
                    4 => &mut settings.smooth_scroll,
                    _ => &mut settings.neon_controls,
                };
                if crate::extensions_page::toggle(ui, tg, &id, *value).clicked() {
                    *value = !*value;
                }
            }
            None => {
                ui.scope(|ui| {
                    ui.multiply_opacity(0.4);
                    let _ = crate::extensions_page::toggle(ui, tg, &id, false);
                });
            }
        }
    }
}

/// The mockup's `.ghost` pill: 48 px, faint fill and border, grey text.
fn ghost(ui: &mut egui::Ui, rect: Rect, label: &str) -> egui::Response {
    let r = ui.interact(rect, Id::new(("lumox_wel_ghost", label)), Sense::click());
    let painter = ui.painter();
    let fill = if r.hovered() { 22 } else { 13 };
    painter.rect_filled(
        rect,
        CornerRadius::same(24),
        Color32::from_rgba_unmultiplied(255, 255, 255, fill),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(24),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        Color32::from_rgb(212, 212, 216),
    );
    r
}
