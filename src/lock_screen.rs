//! The profile lock screen (mockups ProfileLock / LockMenu): the profile's
//! tile in a spinning neon rim, PIN dots and a keypad; "Forgot PIN?" with a
//! recovery password or an authenticator code (never a reset from here);
//! choosing a new PIN after recovering; and "Use another profile".
//!
//! It only draws and collects input. Lumox checks the answers (see
//! `profile_lock`) and tells it how they went.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind,
};

use crate::ui::{semibold, with_alpha, TEXT, TEXT_DIM};

const CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const PINK: Color32 = Color32::from_rgb(236, 72, 153);
const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);
const LINK: Color32 = Color32::from_rgb(167, 139, 250);
const HINT: Color32 = Color32::from_rgb(161, 161, 170);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const RED_TEXT: Color32 = Color32::from_rgb(252, 165, 165);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const FIELD: Color32 = Color32::from_rgb(10, 10, 13);
const WHITE: Color32 = Color32::from_rgb(250, 250, 250);

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Pin,
    Forgot,
    NewPin,
    Others,
    Unlocking,
}

pub struct LockScreen {
    pub name: String,
    pub color: Color32,
    pub has_recovery: bool,
    pub has_totp: bool,
    /// Other profiles: (folder, name, colour, has a PIN).
    pub others: Vec<(String, String, Color32, bool)>,
    mode: Mode,
    pin: String,
    /// 0: recovery password, 1: authenticator code.
    method: usize,
    answer: String,
    new1: String,
    new2: String,
    message: Option<(String, bool)>,
    shake_at: f64,
    /// Seconds to wait after too many wrong tries (and when that was said).
    wait: Option<(u64, f64)>,
    focus: bool,
    /// An answer waiting to go out once "Unlocking…" has been drawn (the
    /// check takes a moment), and when it was given.
    pending: Option<(LockOut, f64)>,
    /// The screen to go back to if the answer is wrong.
    back: Mode,
}

pub enum LockOut {
    Pin(String),
    Recovery(String),
    Code(String),
    NewPin(String),
    OpenProfile(String),
}

impl LockScreen {
    pub fn new(
        name: String,
        color: Color32,
        has_recovery: bool,
        has_totp: bool,
        others: Vec<(String, String, Color32, bool)>,
    ) -> Self {
        Self {
            name,
            color,
            has_recovery,
            has_totp,
            others,
            mode: Mode::Pin,
            pin: String::new(),
            method: if has_recovery { 0 } else { 1 },
            answer: String::new(),
            new1: String::new(),
            new2: String::new(),
            message: None,
            shake_at: -10.0,
            wait: None,
            focus: true,
            pending: None,
            back: Mode::Pin,
        }
    }

    /// The answer was wrong. `wait`: seconds before trying again.
    pub fn wrong(&mut self, now: f64, fails: u32, wait: u64) {
        if self.mode == Mode::Unlocking {
            self.mode = self.back;
        }
        self.pending = None;
        self.shake_at = now;
        self.pin.clear();
        self.answer.clear();
        self.wait = (wait > 0).then_some((wait, now));
        let text = match self.mode {
            Mode::Forgot if self.method == 0 => "That isn't the recovery password".to_string(),
            Mode::Forgot => "That code didn't match. Codes change every 30 seconds".to_string(),
            _ if fails < 5 => format!("Wrong PIN · {} tries before a short wait", 5 - fails),
            _ => "Wrong PIN".to_string(),
        };
        self.message = Some((text, true));
        self.focus = true;
    }

    /// Recovered with a way back in: ask for a new PIN.
    pub fn recovered(&mut self) {
        self.pending = None;
        self.mode = Mode::NewPin;
        self.message = None;
        self.focus = true;
    }

    fn waiting(&self, now: f64) -> u64 {
        match self.wait {
            Some((secs, at)) => secs.saturating_sub((now - at) as u64),
            None => 0,
        }
    }

    /// Draw over `full` (the whole window).
    pub fn show(&mut self, ctx: &egui::Context, full: Rect) -> Option<LockOut> {
        let now = ctx.input(|i| i.time);
        let t = now as f32;
        // "Unlocking…" has been on screen for a moment: let the answer go.
        if self.mode == Mode::Unlocking
            && self.pending.as_ref().is_some_and(|(_, at)| now - at > 0.06)
        {
            if let Some((out, _)) = self.pending.take() {
                return Some(out);
            }
        }
        let mut out = None;
        let wait = self.waiting(now);
        if wait > 0 || self.mode == Mode::Unlocking || now - self.shake_at < 0.5 {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        self.background(ctx, full);

        egui::Area::new(Id::new("lumox_lock"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min)
            .show(ctx, |ui| {
                let _ = ui.allocate_exact_size(full.size(), Sense::hover());
                let p = ui.painter().clone();
                let cx = full.center().x;
                let top = full.top() + 44.0;

                if self.mode == Mode::Unlocking {
                    self.unlocking_view(&p, full, t);
                    return;
                }

                let mut y = top + ((full.height() - 44.0 - 640.0) * 0.5).clamp(12.0, 58.0);
                let tile = Rect::from_min_size(pos2(cx - 52.0, y), vec2(104.0, 104.0));
                self.tile(&p, tile, t);
                y = tile.bottom() + 22.0;
                p.text(
                    pos2(cx, y),
                    Align2::CENTER_TOP,
                    &self.name,
                    FontId::new(24.0, semibold()),
                    WHITE,
                );
                y += 36.0;

                let (hint, color) = if wait > 0 && self.mode == Mode::Pin {
                    (
                        format!("Too many tries. Wait {wait} s, then try again"),
                        AMBER,
                    )
                } else if let (Some((m, _)), Mode::Pin) = (&self.message, self.mode) {
                    (m.clone(), RED_TEXT)
                } else {
                    ("Enter your PIN to open this profile".to_string(), HINT)
                };
                p.text(
                    pos2(cx, y),
                    Align2::CENTER_TOP,
                    hint,
                    FontId::proportional(13.5),
                    color,
                );
                y += 42.0;
                let interactive = self.mode == Mode::Pin;
                out = self.pin_pad(ui, &p, cx, y, wait, now, interactive);

                let dialog = match self.mode {
                    Mode::Forgot => self.forgot(ui, &p, full, wait, now),
                    Mode::NewPin => self.new_pin(ui, &p, full),
                    Mode::Others => self.others(ui, &p, full),
                    _ => None,
                };
                if dialog.is_some() {
                    out = dialog;
                }
            });
        // PIN, recovery password and code are checked slowly: show
        // "Unlocking…" while that happens. A new PIN or another profile go
        // straight out.
        match out {
            Some(o @ (LockOut::Pin(_) | LockOut::Recovery(_) | LockOut::Code(_))) => {
                self.back = self.mode;
                self.pending = Some((o, now));
                self.mode = Mode::Unlocking;
                ctx.request_repaint();
                None
            }
            other => other,
        }
    }

    /// The mockup's two radial glows: the profile's colour behind the tile,
    /// cyan low on the left.
    fn background(&self, ctx: &egui::Context, full: Rect) {
        let p = ctx.layer_painter(egui::LayerId::background());
        p.rect_filled(full, CornerRadius::ZERO, Color32::from_rgb(5, 5, 7));
        // Smooth radial gradients (a mesh, not blurred shadows: shadows
        // much larger than their shape leave streaks).
        let c = pos2(full.center().x, full.top() + full.height() * 0.4);
        radial(&p, c, 700.0 / 2.0, 420.0 / 2.0, with_alpha(self.color, 38));
        radial(
            &p,
            pos2(
                full.left() + full.width() * 0.2,
                full.bottom() + 0.1 * full.height(),
            ),
            900.0 / 2.0,
            500.0 / 2.0,
            with_alpha(CYAN, 18),
        );
    }

    /// The profile tile in its spinning conic rim, with the padlock badge.
    fn tile(&self, p: &egui::Painter, tile: Rect, t: f32) {
        let colors = [self.color, CYAN, PINK, self.color];
        // A 3 px rim: the conic stroke twice, the second slightly inset.
        for k in 0..2 {
            let inset = 1.5 * k as f32;
            crate::ui::conic_rim(p, tile.shrink(inset), 34.0 - inset, &colors, t);
        }
        p.rect_filled(
            tile.shrink(3.0),
            CornerRadius::same(31),
            Color32::from_rgb(11, 10, 16),
        );
        let inner = Rect::from_center_size(tile.center(), vec2(76.0, 76.0));
        glow(p, inner, 24.0, 34, with_alpha(self.color, 102));
        p.rect_filled(inner, CornerRadius::same(24), Color32::from_rgb(11, 10, 16));
        p.rect_filled(inner, CornerRadius::same(24), with_alpha(self.color, 36));
        p.rect_stroke(
            inner,
            CornerRadius::same(24),
            Stroke::new(1.0_f32, self.color),
            StrokeKind::Inside,
        );
        p.text(
            inner.center(),
            Align2::CENTER_CENTER,
            initial(&self.name),
            FontId::new(30.0, semibold()),
            self.color,
        );
        lock_badge(p, tile.right_bottom() + vec2(-11.0, -11.0), 17.0);
    }

    /// The PIN dots over a hidden field for typing, the keypad and the links.
    #[allow(clippy::too_many_arguments)]
    fn pin_pad(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        cx: f32,
        mut y: f32,
        wait: u64,
        now: f64,
        interactive: bool,
    ) -> Option<LockOut> {
        let mut out = None;
        // Dots (shake on a wrong PIN).
        let since = now - self.shake_at;
        let err = since < 0.45;
        let shake = if since < 0.42 {
            let k = (since / 0.42) as f32;
            (k * 30.0).sin() * 10.0 * (1.0 - k)
        } else {
            0.0
        };
        let count = self.pin.len().max(6);
        let w = count as f32 * 26.0;
        let field = Rect::from_center_size(pos2(cx, y + 15.0), vec2(w + 40.0, 30.0));
        if interactive {
            // The field only takes the typing: no caret, selection or
            // focus ring (the dots show what's typed).
            let pin = &mut self.pin;
            let edit = ui
                .scope(|ui| {
                    let v = ui.visuals_mut();
                    v.text_cursor.stroke = Stroke::NONE;
                    v.selection.bg_fill = Color32::TRANSPARENT;
                    v.selection.stroke = Stroke::NONE;
                    v.widgets.focused.bg_stroke = Stroke::NONE;
                    v.widgets.hovered.bg_stroke = Stroke::NONE;
                    v.widgets.active.bg_stroke = Stroke::NONE;
                    v.extreme_bg_color = Color32::TRANSPARENT;
                    ui.put(
                        field,
                        egui::TextEdit::singleline(pin)
                            .id(Id::new("lumox_lock_pin"))
                            .password(true)
                            .frame(egui::Frame::NONE)
                            .text_color(Color32::TRANSPARENT)
                            .desired_width(field.width()),
                    )
                })
                .inner;
            if edit.changed() {
                self.message = None;
            }
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if wait > 0 {
                self.pin.clear();
            }
            self.pin.retain(|c| c.is_ascii_digit());
            self.pin.truncate(8);
        }
        for i in 0..count {
            let on = i < self.pin.len();
            let c = pos2(cx - w / 2.0 + 13.0 + i as f32 * 26.0 + shake, y + 15.0);
            if err {
                p.circle_stroke(c, 6.0, Stroke::new(1.5_f32, RED));
                p.circle_filled(c, 6.0, RED);
            } else if on {
                for (r, a) in [(13.0, 18u8), (11.0, 30), (9.0, 60)] {
                    p.circle_filled(c, r, with_alpha(self.color, a));
                }
                p.circle_filled(c, 7.0, self.color);
            } else {
                p.circle_stroke(c, 6.0, Stroke::new(1.5_f32, Color32::from_white_alpha(58)));
            }
        }
        y += 60.0;

        // Keypad: 68 px keys, 14 px apart.
        let pad_alpha = if wait > 0 { 0.35 } else { 1.0 };
        let ready = self.pin.len() >= 4 && wait == 0;
        for k in 0..12usize {
            let (row, col) = (k / 3, k % 3);
            let kc = pos2(cx + (col as f32 - 1.0) * 82.0, y + 34.0 + row as f32 * 82.0);
            let kr = Rect::from_center_size(kc, vec2(68.0, 68.0));
            let resp = ui.interact(
                kr,
                Id::new(("lumox_lock_key", k)),
                if interactive {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hover = ui.ctx().animate_bool_with_time(
                Id::new(("lumox_lock_key_h", k)),
                interactive && resp.hovered() && wait == 0,
                0.15,
            );
            let pressed = interactive && resp.is_pointer_button_down_on();
            let radius = if pressed { 32.0 } else { 34.0 };
            if hover > 0.01 {
                glow(
                    p,
                    Rect::from_center_size(kc, vec2(60.0, 60.0)),
                    30.0,
                    18,
                    with_alpha(VIOLET, (68.0 * hover) as u8),
                );
            }
            p.circle_filled(
                kc,
                radius,
                Color32::from_white_alpha(((8.0 + 12.0 * hover) * pad_alpha) as u8),
            );
            p.circle_stroke(
                kc,
                radius,
                Stroke::new(
                    1.0_f32,
                    crate::ui::lerp_color(
                        Color32::from_white_alpha((28.0 * pad_alpha) as u8),
                        with_alpha(LINK, 102),
                        hover,
                    ),
                ),
            );
            let digit = if k == 10 { 0 } else { k + 1 };
            match k {
                9 => backspace_icon(p, kc, HINT.gamma_multiply(pad_alpha)),
                11 => go_icon(
                    p,
                    kc,
                    if ready {
                        Color32::from_rgb(103, 232, 249)
                    } else {
                        Color32::from_rgb(82, 82, 91)
                    },
                ),
                _ => {
                    p.text(
                        kc,
                        Align2::CENTER_CENTER,
                        digit.to_string(),
                        FontId::proportional(22.0),
                        TEXT.gamma_multiply(pad_alpha),
                    );
                }
            }
            if resp.clicked() && wait == 0 && interactive {
                match k {
                    9 => {
                        self.pin.pop();
                    }
                    11 => {
                        if ready {
                            out = Some(LockOut::Pin(self.pin.clone()));
                        }
                    }
                    _ => {
                        if self.pin.len() < 8 {
                            self.pin.push_str(&digit.to_string());
                        }
                    }
                }
                self.message = None;
                self.focus = true;
            }
        }
        if interactive && ready && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            out = Some(LockOut::Pin(self.pin.clone()));
        }
        y += 34.0 + 3.0 * 82.0 + 34.0 + 26.0;

        // Links: Use another profile · Forgot PIN?
        let font = FontId::proportional(12.5);
        let labels = ["Use another profile", "Forgot PIN?"];
        let widths: Vec<f32> = labels
            .iter()
            .map(|l| p.layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x)
            .collect();
        let gap = 22.0;
        let dot_w = 4.0;
        let total = widths[0] + widths[1] + 2.0 * gap + dot_w;
        let mut x = cx - total / 2.0;
        for (i, label) in labels.iter().enumerate() {
            let w = widths[i];
            let r = Rect::from_min_size(pos2(x, y), vec2(w, 18.0));
            let resp = ui.interact(
                r,
                Id::new(("lumox_lock_link", i)),
                if interactive {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hovered = interactive && resp.hovered();
            let col = if hovered {
                Color32::from_rgb(221, 214, 254)
            } else {
                LINK
            };
            p.text(
                r.left_center(),
                Align2::LEFT_CENTER,
                *label,
                font.clone(),
                col,
            );
            if hovered {
                p.line_segment(
                    [
                        r.left_bottom() + vec2(0.0, -1.0),
                        r.right_bottom() + vec2(0.0, -1.0),
                    ],
                    Stroke::new(1.0_f32, col),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if interactive && resp.clicked() {
                self.message = None;
                self.mode = if i == 0 { Mode::Others } else { Mode::Forgot };
                self.answer.clear();
                self.focus = true;
            }
            x += w;
            if i == 0 {
                p.text(
                    pos2(x + gap + dot_w / 2.0, r.center().y),
                    Align2::CENTER_CENTER,
                    "·",
                    font.clone(),
                    Color32::from_rgb(63, 63, 70),
                );
                x += 2.0 * gap + dot_w;
            }
        }
        out
    }

    /// "Unlocking Work…" under a spinning two-colour ring.
    fn unlocking_view(&self, p: &egui::Painter, full: Rect, t: f32) {
        let c = pos2(full.center().x, full.center().y - 30.0);
        p.circle_stroke(c, 35.5, Stroke::new(3.0_f32, Color32::from_white_alpha(18)));
        let start = t * std::f32::consts::TAU / 0.8;
        let n = 40;
        for i in 0..n {
            let f0 = i as f32 / n as f32;
            let f1 = (i + 1) as f32 / n as f32;
            let a0 = start + f0 * std::f32::consts::PI;
            let a1 = start + f1 * std::f32::consts::PI;
            p.line_segment(
                [
                    c + vec2(a0.cos(), a0.sin()) * 35.5,
                    c + vec2(a1.cos(), a1.sin()) * 35.5,
                ],
                Stroke::new(3.0_f32, crate::ui::lerp_color(self.color, CYAN, f0)),
            );
        }
        let breathe = 0.55 + 0.45 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 1.2).sin());
        p.text(
            c + vec2(0.0, 58.0),
            Align2::CENTER_TOP,
            format!("Unlocking {}…", self.name),
            FontId::proportional(15.0),
            Color32::from_rgb(228, 228, 231).gamma_multiply(breathe),
        );
        p.text(
            c + vec2(0.0, 84.0),
            Align2::CENTER_TOP,
            "Opening the cookie vault and your saved passwords",
            FontId::proportional(12.5),
            TEXT_DIM,
        );
    }

    /// A dialog over the lock screen: a dimmed backdrop, then the mockup's
    /// dark violet glass card with a coloured edge, glow and drop shadow.
    fn card(p: &egui::Painter, full: Rect, w: f32, h: f32, tone: Color32) -> Rect {
        p.rect_filled(
            Rect::from_min_max(pos2(full.left(), full.top() + 44.0), full.max),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(5, 5, 7, 153),
        );
        let r = Rect::from_center_size(full.center(), vec2(w, h));
        p.add(
            egui::epaint::Shadow {
                offset: [0, 24],
                blur: 60,
                spread: 0,
                color: Color32::from_black_alpha(192),
            }
            .as_shape(r, 22u8),
        );
        glow(p, r, 22.0, 40, with_alpha(tone, 51));
        crate::ui::gradient_rect(
            p,
            r,
            22.0,
            170.0,
            &[
                Color32::from_rgba_unmultiplied(26, 21, 40, 245),
                Color32::from_rgba_unmultiplied(14, 13, 21, 247),
            ],
        );
        p.rect_stroke(
            r,
            CornerRadius::same(22),
            Stroke::new(1.0_f32, with_alpha(tone, 102)),
            StrokeKind::Inside,
        );
        r
    }

    fn forgot(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        full: Rect,
        wait: u64,
        now: f64,
    ) -> Option<LockOut> {
        let mut out = None;
        let none = !self.has_recovery && !self.has_totp;
        let r = Self::card(p, full, 460.0, if none { 200.0 } else { 372.0 }, VIOLET);
        let inner = r.shrink(22.0);
        // Header: key tile, title, line.
        let icon = Rect::from_min_size(inner.min, vec2(40.0, 40.0));
        p.rect_filled(icon, CornerRadius::same(13), with_alpha(self.color, 31));
        p.rect_stroke(
            icon,
            CornerRadius::same(13),
            Stroke::new(1.0_f32, with_alpha(self.color, 102)),
            StrokeKind::Inside,
        );
        key_icon(p, icon.center(), self.color);
        p.text(
            pos2(icon.right() + 12.0, icon.top() + 2.0),
            Align2::LEFT_TOP,
            format!("Get back into “{}”", crate::ui::truncate(&self.name, 22)),
            FontId::new(16.0, semibold()),
            WHITE,
        );
        p.text(
            pos2(icon.right() + 12.0, icon.top() + 24.0),
            Align2::LEFT_TOP,
            "Then choose a new PIN. Nothing in the profile is deleted.",
            FontId::proportional(12.5),
            HINT,
        );
        let mut y = icon.bottom() + 14.0;
        if none {
            p.text(
                pos2(inner.left(), y + 4.0),
                Align2::LEFT_TOP,
                "This profile has no way back in set up, so the PIN can't be reset.",
                FontId::proportional(13.0),
                Color32::from_rgb(252, 211, 77),
            );
        } else {
            // Method tabs (only the ways that are set up).
            let methods: Vec<(usize, &str)> = [(0, "Recovery password"), (1, "Authenticator code")]
                .into_iter()
                .filter(|(m, _)| {
                    if *m == 0 {
                        self.has_recovery
                    } else {
                        self.has_totp
                    }
                })
                .collect();
            let bar = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 38.0));
            p.rect_filled(bar, CornerRadius::same(13), FIELD);
            p.rect_stroke(
                bar,
                CornerRadius::same(13),
                Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
                StrokeKind::Inside,
            );
            let tw = (bar.width() - 6.0) / methods.len() as f32;
            for (k, (m, label)) in methods.iter().enumerate() {
                let tr = Rect::from_min_size(
                    pos2(bar.left() + 3.0 + k as f32 * tw, bar.top() + 3.0),
                    vec2(tw, 32.0),
                );
                let resp = ui.interact(tr, Id::new(("lumox_lock_method", *m)), Sense::click());
                let on = self.method == *m;
                if on {
                    p.rect_filled(tr, CornerRadius::same(10), with_alpha(VIOLET, 51));
                    p.rect_stroke(
                        tr,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, with_alpha(LINK, 136)),
                        StrokeKind::Inside,
                    );
                }
                p.text(
                    tr.center(),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(12.5),
                    if on { WHITE } else { HINT },
                );
                if resp.clicked() {
                    self.method = *m;
                    self.answer.clear();
                    self.message = None;
                    self.focus = true;
                }
            }
            y = bar.bottom() + 14.0;
            let label = if self.method == 0 {
                "Recovery password"
            } else {
                "6-digit code from your authenticator app"
            };
            p.text(
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                label,
                FontId::proportional(12.0),
                HINT,
            );
            y += 20.0;
            let h = if self.method == 0 { 40.0 } else { 44.0 };
            let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), h));
            let err = self.message.is_some() || now - self.shake_at < 0.8;
            let round = CornerRadius::same((h / 2.0) as u8);
            p.rect_filled(field, round, FIELD);
            p.rect_stroke(
                field,
                round,
                Stroke::new(
                    1.0_f32,
                    if err {
                        RED
                    } else {
                        Color32::from_white_alpha(38)
                    },
                ),
                StrokeKind::Inside,
            );
            let method = self.method;
            let edit = ui.put(
                field.shrink2(vec2(16.0, 0.0)),
                egui::TextEdit::singleline(&mut self.answer)
                    .id(Id::new(("lumox_lock_answer", method)))
                    .password(method == 0)
                    .frame(egui::Frame::NONE)
                    .vertical_align(egui::Align::Center)
                    .hint_text(if method == 0 {
                        "The one you chose when you set the PIN"
                    } else {
                        "123 456"
                    })
                    .font(if method == 0 {
                        FontId::proportional(14.0)
                    } else {
                        FontId::monospace(20.0)
                    }),
            );
            if edit.changed() {
                self.message = None;
            }
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if method == 1 {
                self.answer.retain(|c| c.is_ascii_digit());
                self.answer.truncate(6);
            }
            y = field.bottom() + 10.0;
            let msg = if wait > 0 {
                Some((
                    format!("Too many tries. Wait {wait} s, then try again"),
                    AMBER,
                ))
            } else {
                self.message.as_ref().map(|(m, _)| (m.clone(), RED_TEXT))
            };
            if let Some((m, c)) = msg {
                p.text(
                    pos2(inner.left(), y),
                    Align2::LEFT_TOP,
                    m,
                    FontId::proportional(12.0),
                    c,
                );
            }
            y += 24.0;
            let note = p.layout(
                "Wrong answers count toward the same waits as wrong PINs. The profile can't be reset or deleted from this screen.".to_string(),
                FontId::proportional(12.0),
                TEXT_DIM,
                inner.width(),
            );
            p.galley(pos2(inner.left(), y), note, TEXT_DIM);
            let ready = wait == 0
                && if method == 0 {
                    !self.answer.is_empty()
                } else {
                    self.answer.len() == 6
                };
            let go = Rect::from_min_size(
                pos2(inner.right() - 96.0, inner.bottom() - 34.0),
                vec2(96.0, 34.0),
            );
            if (pill(ui, p, go, "lumox_lock_recover", "Unlock", true, ready)
                || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                && ready
            {
                out = Some(if method == 0 {
                    LockOut::Recovery(self.answer.clone())
                } else {
                    LockOut::Code(self.answer.clone())
                });
            }
        }
        let back = Rect::from_min_size(
            pos2(
                inner.right() - if none { 84.0 } else { 188.0 },
                inner.bottom() - 34.0,
            ),
            vec2(84.0, 34.0),
        );
        if pill(ui, p, back, "lumox_lock_back", "Back", false, true)
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.mode = Mode::Pin;
            self.message = None;
            self.focus = true;
        }
        out
    }

    fn new_pin(&mut self, ui: &mut egui::Ui, p: &egui::Painter, full: Rect) -> Option<LockOut> {
        let mut out = None;
        let r = Self::card(p, full, 420.0, 262.0, CYAN);
        let inner = r.shrink(22.0);
        p.text(
            inner.min,
            Align2::LEFT_TOP,
            "Choose a new PIN",
            FontId::new(16.0, semibold()),
            WHITE,
        );
        p.text(
            inner.min + vec2(0.0, 24.0),
            Align2::LEFT_TOP,
            "You're back in. 4 to 8 digits.",
            FontId::proportional(12.5),
            HINT,
        );
        let mut y = inner.top() + 56.0;
        let mismatch = !self.new2.is_empty() && self.new1 != self.new2;
        let mut focus = self.focus;
        for (k, (val, hint)) in [
            (&mut self.new1, "New PIN"),
            (&mut self.new2, "Type it again"),
        ]
        .into_iter()
        .enumerate()
        {
            let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 40.0));
            p.rect_filled(field, CornerRadius::same(20), FIELD);
            let border = if k == 1 && mismatch {
                RED
            } else {
                Color32::from_white_alpha(38)
            };
            p.rect_stroke(
                field,
                CornerRadius::same(20),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
            let edit = ui.put(
                field.shrink2(vec2(16.0, 0.0)),
                egui::TextEdit::singleline(val)
                    .id(Id::new(("lumox_lock_new", k)))
                    .password(true)
                    .hint_text(hint)
                    .frame(egui::Frame::NONE)
                    .vertical_align(egui::Align::Center)
                    .font(FontId::monospace(16.0)),
            );
            if k == 0 && focus {
                edit.request_focus();
                focus = false;
            }
            val.retain(|c| c.is_ascii_digit());
            val.truncate(8);
            y += 50.0;
        }
        self.focus = focus;
        let ready = self.new1.len() >= 4 && self.new1 == self.new2;
        if mismatch {
            p.text(
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                "The two PINs don't match",
                FontId::proportional(12.0),
                RED_TEXT,
            );
        }
        let go = Rect::from_min_size(
            pos2(inner.right() - 136.0, inner.bottom() - 34.0),
            vec2(136.0, 34.0),
        );
        if (pill(ui, p, go, "lumox_lock_newgo", "Save and open", true, ready)
            || ui.input(|i| i.key_pressed(egui::Key::Enter)))
            && ready
        {
            out = Some(LockOut::NewPin(self.new1.clone()));
        }
        out
    }

    fn others(&mut self, ui: &mut egui::Ui, p: &egui::Painter, full: Rect) -> Option<LockOut> {
        let mut out = None;
        let h = 112.0 + self.others.len().max(1) as f32 * 52.0;
        let r = Self::card(p, full, 380.0, h, VIOLET);
        let inner = r.shrink(20.0);
        p.text(
            inner.min,
            Align2::LEFT_TOP,
            "Open another profile",
            FontId::new(16.0, semibold()),
            WHITE,
        );
        let mut y = inner.top() + 34.0;
        if self.others.is_empty() {
            p.text(
                pos2(inner.left(), y + 10.0),
                Align2::LEFT_TOP,
                "There are no other profiles.",
                FontId::proportional(13.0),
                TEXT_DIM,
            );
        }
        for (k, (dir, name, color, locked)) in self.others.iter().enumerate() {
            let row = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 52.0));
            let resp = ui.interact(row, Id::new(("lumox_lock_other", k)), Sense::click());
            let hover = ui.ctx().animate_bool_with_time(
                Id::new(("lumox_lock_other_h", k)),
                resp.hovered(),
                0.15,
            );
            if hover > 0.01 {
                p.rect_filled(
                    row,
                    CornerRadius::same(12),
                    Color32::from_white_alpha((13.0 * hover) as u8),
                );
            }
            let tile = Rect::from_min_size(
                pos2(row.left() + 10.0, row.center().y - 17.0),
                vec2(34.0, 34.0),
            );
            p.rect_filled(tile, CornerRadius::same(11), with_alpha(*color, 36));
            p.rect_stroke(
                tile,
                CornerRadius::same(11),
                Stroke::new(1.0_f32, with_alpha(*color, 136)),
                StrokeKind::Inside,
            );
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                initial(name),
                FontId::new(14.0, semibold()),
                *color,
            );
            p.text(
                pos2(tile.right() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                crate::ui::truncate(name, 28),
                FontId::proportional(14.0),
                TEXT,
            );
            if *locked {
                padlock(p, pos2(row.right() - 20.0, row.center().y), TEXT_DIM, 0.6);
            }
            if resp.clicked() {
                out = Some(LockOut::OpenProfile(dir.clone()));
            }
            y += 52.0;
        }
        let back = Rect::from_min_size(
            pos2(inner.right() - 84.0, inner.bottom() - 34.0),
            vec2(84.0, 34.0),
        );
        if pill(ui, p, back, "lumox_lock_others_back", "Back", false, true)
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.mode = Mode::Pin;
            self.focus = true;
        }
        out
    }
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

/// An elliptical radial gradient: `color` in the middle, fading to nothing
/// at the edge (CSS `radial-gradient(rx ry at c, color, transparent)`).
fn radial(p: &egui::Painter, c: Pos2, rx: f32, ry: f32, color: Color32) {
    let n = 72;
    let rings = 8;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, color);
    for ring in 1..=rings {
        let t = ring as f32 / rings as f32;
        // Eased so the fade has no visible ring edges.
        let fade = (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t);
        let col = color.gamma_multiply(fade);
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(c + vec2(a.cos() * rx * t, a.sin() * ry * t), col);
        }
    }
    let idx = |ring: u32, i: u32| 1 + (ring - 1) * n + (i % n);
    for i in 0..n {
        mesh.add_triangle(0, idx(1, i), idx(1, i + 1));
    }
    for ring in 1..rings as u32 {
        for i in 0..n {
            let (a, b) = (idx(ring, i), idx(ring, i + 1));
            let (c2, d) = (idx(ring + 1, i), idx(ring + 1, i + 1));
            mesh.add_triangle(a, c2, b);
            mesh.add_triangle(b, c2, d);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A soft blurred glow around `rect` (CSS box-shadow 0 0 `blur`).
fn glow(p: &egui::Painter, rect: Rect, radius: f32, blur: u8, color: Color32) {
    if color.a() == 0 {
        return;
    }
    p.add(
        egui::epaint::Shadow {
            offset: [0, 0],
            blur,
            spread: 0,
            color,
        }
        .as_shape(rect, radius.min(255.0) as u8),
    );
}

/// Draw a polyline given in the mockup's 24×24 icon box, centred on `c`.
fn icon_path(p: &egui::Painter, c: Pos2, scale: f32, pts: &[(f32, f32)], stroke: Stroke) {
    let pts: Vec<Pos2> = pts
        .iter()
        .map(|(x, y)| c + vec2((x - 12.0) * scale, (y - 12.0) * scale))
        .collect();
    p.add(egui::Shape::line(pts, stroke));
}

fn backspace_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8_f32, color);
    let k = 22.0 / 24.0;
    icon_path(
        p,
        c,
        k,
        &[
            (9.0, 6.0),
            (20.0, 6.0),
            (20.0, 18.0),
            (9.0, 18.0),
            (3.0, 12.0),
            (9.0, 6.0),
        ],
        s,
    );
    icon_path(p, c, k, &[(12.5, 9.5), (17.5, 14.5)], s);
    icon_path(p, c, k, &[(17.5, 9.5), (12.5, 14.5)], s);
}

fn go_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.0_f32, color);
    let k = 22.0 / 24.0;
    icon_path(p, c, k, &[(5.0, 12.0), (19.0, 12.0)], s);
    icon_path(p, c, k, &[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)], s);
}

fn key_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.0_f32, color);
    let k = 18.0 / 24.0;
    p.circle_stroke(c + vec2(-4.0 * k, 3.0 * k), 4.0 * k, s);
    icon_path(p, c, k, &[(11.0, 12.0), (20.0, 3.0)], s);
    icon_path(p, c, k, &[(17.0, 6.0), (20.0, 9.0)], s);
    icon_path(p, c, k, &[(15.0, 8.0), (17.0, 10.0)], s);
}

/// The mockup's padlock (body 14×10, shackle a 4 px arc), `scale` × 24 px.
fn padlock(p: &egui::Painter, c: Pos2, color: Color32, scale: f32) {
    let s = Stroke::new(2.0_f32 * scale.max(0.75), color);
    let body = Rect::from_min_size(
        c + vec2(-7.0 * scale, -1.0 * scale),
        vec2(14.0 * scale, 10.0 * scale),
    );
    p.rect_stroke(
        body,
        CornerRadius::same((2.0 * scale).round() as u8),
        s,
        StrokeKind::Middle,
    );
    let mut pts = vec![
        c + vec2(-4.0 * scale, -1.0 * scale),
        c + vec2(-4.0 * scale, -4.0 * scale),
    ];
    for i in 0..=12 {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
        pts.push(c + vec2(a.cos() * 4.0 * scale, -4.0 * scale + a.sin() * 4.0 * scale));
    }
    pts.push(c + vec2(4.0 * scale, -1.0 * scale));
    p.add(egui::Shape::line(pts, s));
}

/// The 34 px padlock badge on the tile's corner.
fn lock_badge(p: &egui::Painter, c: Pos2, r: f32) {
    p.circle_filled(c, r, Color32::from_rgb(11, 10, 16));
    p.circle_stroke(c, r, Stroke::new(1.0_f32, Color32::from_white_alpha(36)));
    padlock(
        p,
        c + vec2(0.0, 0.5),
        Color32::from_rgb(228, 228, 231),
        0.62,
    );
}

/// A pill button: `primary` is the violet→indigo→cyan one.
fn pill(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    r: Rect,
    id: &str,
    label: &str,
    primary: bool,
    enabled: bool,
) -> bool {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    let hover = resp.hovered() && enabled;
    let a = if enabled { 1.0 } else { 0.45 };
    let round = CornerRadius::same((r.height() / 2.0) as u8);
    if primary {
        glow(
            p,
            r,
            r.height() / 2.0,
            16,
            with_alpha(VIOLET, (85.0 * a) as u8),
        );
        if hover {
            glow(p, r, r.height() / 2.0, 22, with_alpha(VIOLET, 136));
        }
        crate::ui::gradient_rect(
            p,
            r,
            r.height() / 2.0,
            90.0,
            &[
                VIOLET.gamma_multiply(a),
                Color32::from_rgb(99, 102, 241).gamma_multiply(a),
                CYAN.gamma_multiply(a),
            ],
        );
        if hover {
            p.rect_stroke(
                r,
                round,
                Stroke::new(1.0_f32, Color32::from_rgb(196, 181, 253)),
                StrokeKind::Outside,
            );
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(13.0, semibold()),
            Color32::WHITE.gamma_multiply(a),
        );
    } else {
        p.rect_filled(
            r,
            round,
            Color32::from_white_alpha(if hover { 20 } else { 0 }),
        );
        p.rect_stroke(
            r,
            round,
            Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
            StrokeKind::Inside,
        );
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.0),
            TEXT,
        );
    }
    enabled && resp.clicked()
}
