//! The profile lock screen (mockups ProfileLock / LockMenu): the profile's
//! tile in a spinning neon ring, PIN dots and a keypad; "Forgot PIN?" with a
//! recovery password or an authenticator code (never a reset from here);
//! choosing a new PIN after recovering; and "Use another profile".
//!
//! It only draws and collects input. Lumox checks the answers (see
//! `profile_lock`) and tells it how they went.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind,
};

use crate::ui::{semibold, with_alpha, TEXT, TEXT_DIM};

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
            shake_at: 0.0,
            wait: None,
            focus: true,
        }
    }

    /// The answer was wrong. `wait`: seconds before trying again.
    pub fn wrong(&mut self, now: f64, fails: u32, wait: u64) {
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
        self.mode = Mode::NewPin;
        self.message = None;
        self.focus = true;
    }

    pub fn unlocking(&mut self) {
        self.mode = Mode::Unlocking;
    }

    fn waiting(&self, now: f64) -> u64 {
        match self.wait {
            Some((secs, at)) => secs.saturating_sub((now - at) as u64),
            None => 0,
        }
    }

    /// Draw over `full` (the whole window).
    pub fn show(&mut self, ctx: &egui::Context, full: Rect) -> Option<LockOut> {
        let mut out = None;
        let now = ctx.input(|i| i.time);
        let t = now as f32;
        let wait = self.waiting(now);
        if wait > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(full, CornerRadius::ZERO, Color32::from_rgb(5, 5, 7));
        // Soft glow in the profile's colour.
        let c = pos2(full.center().x, full.top() + full.height() * 0.4);
        for k in 0..8 {
            painter.circle_filled(
                c,
                120.0 + 46.0 * k as f32,
                with_alpha(self.color, (10 - k) as u8),
            );
        }

        egui::Area::new(Id::new("lumox_lock"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min)
            .show(ctx, |ui| {
                let _ = ui.allocate_exact_size(full.size(), Sense::hover());
                let p = ui.painter().clone();
                let cx = full.center().x;
                let mut y = full.top() + (full.height() - 560.0).max(40.0) * 0.4;

                // Tile in a spinning ring.
                let tile = Rect::from_center_size(pos2(cx, y + 52.0), vec2(104.0, 104.0));
                let n = 64;
                for i in 0..n {
                    let a0 = t * 1.1 + i as f32 / n as f32 * std::f32::consts::TAU;
                    let a1 = t * 1.1 + (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                    let col = crate::ui::spectrum_at(i as f32 / n as f32);
                    p.line_segment(
                        [
                            tile.center() + vec2(a0.cos(), a0.sin()) * 52.0,
                            tile.center() + vec2(a1.cos(), a1.sin()) * 52.0,
                        ],
                        Stroke::new(3.0_f32, col),
                    );
                }
                // (The chrome's ambient frames keep it turning, gently.)
                let inner = Rect::from_center_size(tile.center(), vec2(76.0, 76.0));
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
                    self.name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default(),
                    FontId::new(30.0, semibold()),
                    self.color,
                );
                lock_badge(&p, tile.right_bottom() - vec2(8.0, 8.0));
                y = tile.bottom() + 22.0;
                p.text(
                    pos2(cx, y),
                    Align2::CENTER_TOP,
                    &self.name,
                    FontId::new(24.0, semibold()),
                    TEXT,
                );
                y += 38.0;

                match self.mode {
                    Mode::Unlocking => {
                        p.text(
                            pos2(cx, y + 10.0),
                            Align2::CENTER_TOP,
                            format!("Unlocking {}…", self.name),
                            FontId::proportional(15.0),
                            TEXT,
                        );
                        p.text(
                            pos2(cx, y + 34.0),
                            Align2::CENTER_TOP,
                            "Opening the cookie vault and your saved passwords",
                            FontId::proportional(12.5),
                            TEXT_DIM,
                        );
                    }
                    Mode::Pin => {
                        let (hint, warn) = if wait > 0 {
                            (
                                format!("Too many tries. Wait {wait} s, then try again"),
                                Some(Color32::from_rgb(251, 191, 36)),
                            )
                        } else if let Some((m, _)) = &self.message {
                            (m.clone(), Some(Color32::from_rgb(252, 165, 165)))
                        } else {
                            ("Enter your PIN to open this profile".into(), None)
                        };
                        p.text(
                            pos2(cx, y),
                            Align2::CENTER_TOP,
                            hint,
                            FontId::proportional(13.5),
                            warn.unwrap_or(TEXT_DIM),
                        );
                        y += 40.0;
                        // Dots (shake on a wrong PIN), over a hidden field for typing.
                        let shake = if now - self.shake_at < 0.42 {
                            let k = ((now - self.shake_at) / 0.42) as f32;
                            (k * 30.0).sin() * 10.0 * (1.0 - k)
                        } else {
                            0.0
                        };
                        let count = self.pin.len().max(6);
                        let w = count as f32 * 26.0;
                        let field = Rect::from_center_size(pos2(cx, y + 9.0), vec2(w + 40.0, 34.0));
                        let edit = ui.put(
                            field,
                            egui::TextEdit::singleline(&mut self.pin)
                                .id(Id::new("lumox_lock_pin"))
                                .password(true)
                                .frame(egui::Frame::NONE)
                                .text_color(Color32::TRANSPARENT)
                                .desired_width(field.width()),
                        );
                        if self.focus {
                            edit.request_focus();
                            self.focus = false;
                        }
                        self.pin.retain(|c| c.is_ascii_digit());
                        self.pin.truncate(8);
                        let err = now - self.shake_at < 0.45;
                        for i in 0..count {
                            let on = i < self.pin.len();
                            let cc = pos2(cx - w / 2.0 + 13.0 + i as f32 * 26.0 + shake, y + 9.0);
                            let col = if err {
                                Color32::from_rgb(248, 113, 113)
                            } else {
                                self.color
                            };
                            if on {
                                p.circle_filled(cc, 9.0, with_alpha(col, 60));
                                p.circle_filled(cc, 7.0, col);
                            } else {
                                p.circle_stroke(
                                    cc,
                                    6.0,
                                    Stroke::new(1.5_f32, Color32::from_white_alpha(58)),
                                );
                            }
                        }
                        y += 44.0;
                        // Keypad.
                        let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "→"];
                        for (k, key) in keys.iter().enumerate() {
                            let (r, col) = (k / 3, k % 3);
                            let kc =
                                pos2(cx + (col as f32 - 1.0) * 82.0, y + 34.0 + r as f32 * 82.0);
                            let kr = Rect::from_center_size(kc, vec2(68.0, 68.0));
                            let resp =
                                ui.interact(kr, Id::new(("lumox_lock_key", k)), Sense::click());
                            let hover = resp.hovered() && wait == 0;
                            p.circle_filled(
                                kc,
                                34.0,
                                Color32::from_white_alpha(if hover { 20 } else { 8 }),
                            );
                            p.circle_stroke(
                                kc,
                                34.0,
                                Stroke::new(
                                    1.0_f32,
                                    if hover {
                                        with_alpha(Color32::from_rgb(167, 139, 250), 120)
                                    } else {
                                        Color32::from_white_alpha(28)
                                    },
                                ),
                            );
                            let ink = if *key == "→" {
                                if self.pin.len() >= 4 && wait == 0 {
                                    Color32::from_rgb(103, 232, 249)
                                } else {
                                    Color32::from_rgb(82, 82, 91)
                                }
                            } else if *key == "⌫" {
                                TEXT_DIM
                            } else {
                                TEXT
                            };
                            p.text(
                                kc,
                                Align2::CENTER_CENTER,
                                key,
                                FontId::new(22.0, semibold()),
                                ink,
                            );
                            if resp.clicked() && wait == 0 {
                                match *key {
                                    "⌫" => {
                                        self.pin.pop();
                                    }
                                    "→" => {
                                        if self.pin.len() >= 4 {
                                            out = Some(LockOut::Pin(self.pin.clone()));
                                        }
                                    }
                                    d => {
                                        if self.pin.len() < 8 {
                                            self.pin.push_str(d);
                                        }
                                    }
                                }
                                self.focus = true;
                            }
                        }
                        if wait == 0
                            && self.pin.len() >= 4
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            out = Some(LockOut::Pin(self.pin.clone()));
                        }
                        y += 34.0 + 4.0 * 82.0;
                        // Links.
                        let links = [("Use another profile", 0), ("Forgot PIN?", 1)];
                        let font = FontId::proportional(12.5);
                        let widths: Vec<f32> = links
                            .iter()
                            .map(|(l, _)| {
                                p.layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x
                            })
                            .collect();
                        let total = widths.iter().sum::<f32>() + 40.0;
                        let mut x = cx - total / 2.0;
                        for ((label, which), w) in links.iter().zip(widths) {
                            let r = Rect::from_min_size(pos2(x, y), vec2(w, 18.0));
                            let resp = ui.interact(
                                r,
                                Id::new(("lumox_lock_link", *which)),
                                Sense::click(),
                            );
                            let col = if resp.hovered() {
                                Color32::from_rgb(221, 214, 254)
                            } else {
                                Color32::from_rgb(167, 139, 250)
                            };
                            p.text(
                                r.left_center(),
                                Align2::LEFT_CENTER,
                                *label,
                                font.clone(),
                                col,
                            );
                            if resp.clicked() {
                                self.message = None;
                                self.mode = if *which == 0 {
                                    Mode::Others
                                } else {
                                    Mode::Forgot
                                };
                                self.answer.clear();
                                self.focus = true;
                            }
                            x += w + 40.0;
                        }
                    }
                    Mode::Forgot => {
                        out = self.forgot(ui, &p, full, wait, now);
                    }
                    Mode::NewPin => {
                        out = self.new_pin(ui, &p, full);
                    }
                    Mode::Others => {
                        out = self.others(ui, &p, full);
                    }
                }
            });
        out
    }

    fn card(p: &egui::Painter, full: Rect, w: f32, h: f32, tone: Color32) -> Rect {
        p.rect_filled(
            full,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(5, 5, 7, 150),
        );
        let r = Rect::from_center_size(full.center(), vec2(w, h));
        crate::passwords::glass(p, r, 22.0);
        p.rect_stroke(
            r,
            CornerRadius::same(22),
            Stroke::new(1.0_f32, with_alpha(tone, 110)),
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
        let r = Self::card(p, full, 460.0, 340.0, Color32::from_rgb(139, 92, 246));
        let inner = r.shrink(22.0);
        p.text(
            inner.min,
            Align2::LEFT_TOP,
            format!("Get back into “{}”", crate::ui::truncate(&self.name, 22)),
            FontId::new(16.0, semibold()),
            TEXT,
        );
        p.text(
            inner.min + vec2(0.0, 24.0),
            Align2::LEFT_TOP,
            "Then choose a new PIN. Nothing in the profile is deleted.",
            FontId::proportional(12.5),
            TEXT_DIM,
        );
        let mut y = inner.top() + 56.0;
        if !self.has_recovery && !self.has_totp {
            p.text(
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                "This profile has no way back in set up, so the PIN can't be reset.",
                FontId::proportional(13.0),
                Color32::from_rgb(252, 211, 77),
            );
        } else {
            // Method tabs (only the ones set up are shown).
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
            let tw = inner.width() / methods.len() as f32;
            let bar = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 36.0));
            p.rect_filled(bar, CornerRadius::same(13), Color32::from_rgb(10, 10, 13));
            for (k, (m, label)) in methods.iter().enumerate() {
                let tr = Rect::from_min_size(
                    pos2(bar.left() + k as f32 * tw, bar.top()),
                    vec2(tw, 36.0),
                )
                .shrink(3.0);
                let resp = ui.interact(tr, Id::new(("lumox_lock_method", *m)), Sense::click());
                let on = self.method == *m;
                if on {
                    p.rect_filled(
                        tr,
                        CornerRadius::same(10),
                        Color32::from_rgba_unmultiplied(139, 92, 246, 51),
                    );
                }
                p.text(
                    tr.center(),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(12.5),
                    if on { TEXT } else { TEXT_DIM },
                );
                if resp.clicked() {
                    self.method = *m;
                    self.answer.clear();
                    self.message = None;
                    self.focus = true;
                }
            }
            y += 50.0;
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
                TEXT_DIM,
            );
            y += 20.0;
            let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 40.0));
            p.rect_filled(field, CornerRadius::same(20), Color32::from_rgb(10, 10, 13));
            let err = now - self.shake_at < 0.8;
            p.rect_stroke(
                field,
                CornerRadius::same(20),
                Stroke::new(
                    1.0_f32,
                    if err {
                        Color32::from_rgb(248, 113, 113)
                    } else {
                        Color32::from_white_alpha(38)
                    },
                ),
                StrokeKind::Inside,
            );
            let edit = ui.put(
                field.shrink2(vec2(16.0, 0.0)),
                egui::TextEdit::singleline(&mut self.answer)
                    .id(Id::new("lumox_lock_answer"))
                    .password(self.method == 0)
                    .frame(egui::Frame::NONE)
                    .vertical_align(egui::Align::Center)
                    .font(if self.method == 0 {
                        FontId::proportional(14.0)
                    } else {
                        FontId::monospace(18.0)
                    }),
            );
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if self.method == 1 {
                self.answer.retain(|c| c.is_ascii_digit());
                self.answer.truncate(6);
            }
            y += 52.0;
            let msg = if wait > 0 {
                Some((
                    format!("Too many tries. Wait {wait} s, then try again"),
                    Color32::from_rgb(251, 191, 36),
                ))
            } else {
                self.message
                    .as_ref()
                    .map(|(m, _)| (m.clone(), Color32::from_rgb(252, 165, 165)))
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
            y += 22.0;
            p.text(
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                "Wrong answers count toward the same waits as wrong PINs.",
                FontId::proportional(11.5),
                TEXT_DIM,
            );
            let ready = wait == 0
                && if self.method == 0 {
                    !self.answer.is_empty()
                } else {
                    self.answer.len() == 6
                };
            let go = Rect::from_min_size(
                pos2(inner.right() - 110.0, inner.bottom() - 36.0),
                vec2(110.0, 36.0),
            );
            if pill(ui, p, go, "lumox_lock_recover", "Unlock", true, ready)
                || (ready && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                if ready {
                    out = Some(if self.method == 0 {
                        LockOut::Recovery(self.answer.clone())
                    } else {
                        LockOut::Code(self.answer.clone())
                    });
                }
            }
        }
        let back = Rect::from_min_size(
            pos2(inner.right() - 220.0, inner.bottom() - 36.0),
            vec2(100.0, 36.0),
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
        let r = Self::card(p, full, 420.0, 270.0, Color32::from_rgb(34, 211, 238));
        let inner = r.shrink(22.0);
        p.text(
            inner.min,
            Align2::LEFT_TOP,
            "Choose a new PIN",
            FontId::new(16.0, semibold()),
            TEXT,
        );
        p.text(
            inner.min + vec2(0.0, 24.0),
            Align2::LEFT_TOP,
            "4 to 8 digits",
            FontId::proportional(12.5),
            TEXT_DIM,
        );
        let mut y = inner.top() + 58.0;
        for (k, (val, hint)) in [
            (&mut self.new1, "New PIN"),
            (&mut self.new2, "Type it again"),
        ]
        .into_iter()
        .enumerate()
        {
            let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 40.0));
            p.rect_filled(field, CornerRadius::same(20), Color32::from_rgb(10, 10, 13));
            p.rect_stroke(
                field,
                CornerRadius::same(20),
                Stroke::new(1.0_f32, Color32::from_white_alpha(38)),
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
            if k == 0 && self.focus {
                edit.request_focus();
                self.focus = false;
            }
            val.retain(|c| c.is_ascii_digit());
            val.truncate(8);
            y += 50.0;
        }
        let ready = self.new1.len() >= 4 && self.new1 == self.new2;
        if !self.new2.is_empty() && self.new1 != self.new2 {
            p.text(
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                "The two PINs don't match",
                FontId::proportional(12.0),
                Color32::from_rgb(252, 165, 165),
            );
        }
        let go = Rect::from_min_size(
            pos2(inner.right() - 140.0, inner.bottom() - 36.0),
            vec2(140.0, 36.0),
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
        let h = 110.0 + self.others.len().max(1) as f32 * 48.0;
        let r = Self::card(p, full, 380.0, h, Color32::from_rgb(139, 92, 246));
        let inner = r.shrink(20.0);
        p.text(
            inner.min,
            Align2::LEFT_TOP,
            "Open another profile",
            FontId::new(16.0, semibold()),
            TEXT,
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
            let row = Rect::from_min_size(
                pos2(inner.left() - 6.0, y),
                vec2(inner.width() + 12.0, 44.0),
            );
            let resp = ui.interact(row, Id::new(("lumox_lock_other", k)), Sense::click());
            if resp.hovered() {
                p.rect_filled(row, CornerRadius::same(12), Color32::from_white_alpha(14));
            }
            let tile = Rect::from_min_size(
                pos2(row.left() + 8.0, row.center().y - 16.0),
                vec2(32.0, 32.0),
            );
            p.rect_filled(tile, CornerRadius::same(10), with_alpha(*color, 36));
            p.rect_stroke(
                tile,
                CornerRadius::same(10),
                Stroke::new(1.0_f32, with_alpha(*color, 140)),
                StrokeKind::Inside,
            );
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                name.chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default(),
                FontId::new(14.0, semibold()),
                *color,
            );
            p.text(
                pos2(tile.right() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(14.0),
                TEXT,
            );
            if *locked {
                lock_badge(p, pos2(row.right() - 22.0, row.center().y));
            }
            if resp.clicked() {
                out = Some(LockOut::OpenProfile(dir.clone()));
            }
            y += 48.0;
        }
        let back = Rect::from_min_size(
            pos2(inner.right() - 90.0, inner.bottom() - 34.0),
            vec2(90.0, 34.0),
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

fn lock_badge(p: &egui::Painter, c: egui::Pos2) {
    p.circle_filled(c, 15.0, Color32::from_rgb(11, 10, 16));
    p.circle_stroke(c, 15.0, Stroke::new(1.0_f32, Color32::from_white_alpha(36)));
    let body = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(11.0, 8.0));
    p.rect_stroke(
        body,
        CornerRadius::same(2),
        Stroke::new(1.6_f32, TEXT),
        StrokeKind::Middle,
    );
    let pts: Vec<egui::Pos2> = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
            c + vec2(a.cos() * 3.5, a.sin() * 4.0 - 1.5)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6_f32, TEXT)));
}

/// A pill button: `primary` is the violet→cyan one.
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
    let a = if enabled { 1.0 } else { 0.45 };
    if primary {
        crate::ui::gradient_rect(
            p,
            r,
            r.height() / 2.0,
            90.0,
            &[
                Color32::from_rgb(139, 92, 246).gamma_multiply(a),
                Color32::from_rgb(34, 211, 238).gamma_multiply(a),
            ],
        );
        if resp.hovered() && enabled {
            p.rect_stroke(
                r,
                CornerRadius::same((r.height() / 2.0) as u8),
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
            CornerRadius::same((r.height() / 2.0) as u8),
            Color32::from_white_alpha(if resp.hovered() { 20 } else { 0 }),
        );
        p.rect_stroke(
            r,
            CornerRadius::same((r.height() / 2.0) as u8),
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
