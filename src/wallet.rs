//! Payment cards: Lumox's "Halo rim" cards (style A of the card mockups),
//! the Cards tab of the password manager, and the checkout picker: a stack of
//! saved cards to scroll through, then Windows Hello or the Lumox PIN, then
//! the page's card fields are filled. The security code is never stored.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind,
};

use crate::ui::{conic_rim, gradient_rect, semibold, with_alpha, TEXT, TEXT_DIM};
use crate::vault::{card_number_ok, Card, Vault};

/// The mockup's rim colours.
const HALO: [Color32; 7] = [
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(139, 92, 246),
];
const HOLO: [Color32; 5] = [
    Color32::from_rgb(240, 171, 252),
    Color32::from_rgb(147, 197, 253),
    Color32::from_rgb(134, 239, 172),
    Color32::from_rgb(253, 230, 138),
    Color32::from_rgb(240, 171, 252),
];
const LABEL: Color32 = Color32::from_rgb(139, 139, 149);

/// What a card shows: safe details only.
#[derive(Clone)]
pub struct CardFace {
    pub network: String,
    pub masked: String,
    pub name: String,
    pub expiry: String,
    pub nickname: String,
}

impl CardFace {
    pub fn of(card: &Card) -> Self {
        Self {
            network: card.network().to_string(),
            masked: card.masked(),
            name: card.name.clone(),
            expiry: card.expiry(),
            nickname: card.nickname.clone(),
        }
    }
}

/// Draw one Halo rim card (credit-card proportions) in `rect`.
pub fn draw_card(painter: &egui::Painter, rect: Rect, face: &CardFace, time: f32, rim: bool) {
    let s = rect.width() / 340.0;
    let radius = 20.0 * s;
    painter.rect_filled(
        rect,
        CornerRadius::same(radius as u8),
        Color32::from_rgb(12, 12, 16),
    );
    if rim {
        conic_rim(painter, rect, radius, &HALO, time);
    } else {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
            StrokeKind::Inside,
        );
    }
    let pad = 20.0 * s;
    let inner = rect.shrink(pad);
    // Holo chip, its film drifting slowly.
    let chip = Rect::from_min_size(inner.min, vec2(34.0 * s, 26.0 * s));
    let drift = (time * 72.0).rem_euclid(360.0);
    gradient_rect(painter, chip, 6.0 * s, 100.0 + drift * 0.15, &HOLO);
    let mono = |size: f32| FontId::monospace(size * s);
    painter.text(
        pos2(inner.right(), chip.center().y),
        Align2::RIGHT_CENTER,
        face.network.to_uppercase(),
        mono(11.0),
        Color32::from_rgb(212, 212, 216),
    );
    if !face.nickname.is_empty() {
        painter.text(
            pos2(chip.right() + 10.0 * s, chip.center().y),
            Align2::LEFT_CENTER,
            crate::ui::truncate(&face.nickname, 18),
            FontId::proportional(12.0 * s),
            TEXT_DIM,
        );
    }
    painter.text(
        pos2(inner.left(), inner.center().y + 2.0 * s),
        Align2::LEFT_CENTER,
        &face.masked,
        mono(17.0),
        Color32::from_rgb(244, 244, 245),
    );
    painter.text(
        pos2(inner.left(), inner.bottom() - 20.0 * s),
        Align2::LEFT_BOTTOM,
        "CARDHOLDER",
        mono(10.0),
        LABEL,
    );
    painter.text(
        pos2(inner.left(), inner.bottom()),
        Align2::LEFT_BOTTOM,
        crate::ui::truncate(&face.name, 24),
        FontId::new(14.0 * s, semibold()),
        Color32::from_rgb(250, 250, 250),
    );
    painter.text(
        pos2(inner.right(), inner.bottom() - 20.0 * s),
        Align2::RIGHT_BOTTOM,
        "EXPIRES",
        mono(10.0),
        LABEL,
    );
    painter.text(
        pos2(inner.right(), inner.bottom()),
        Align2::RIGHT_BOTTOM,
        &face.expiry,
        mono(14.0),
        Color32::from_rgb(250, 250, 250),
    );
}

// ── The Cards tab of the password manager ───────────────────────────────────

#[derive(Default)]
pub struct CardForm {
    name: String,
    number: String,
    expiry: String,
    nickname: String,
    error: Option<String>,
}

#[derive(Default)]
pub struct WalletView {
    form: Option<CardForm>,
    pin: String,
    pin_note: Option<(String, f64)>,
}

impl WalletView {
    /// Draw the saved cards, the add-card form and the PIN row in `area`.
    pub fn show(&mut self, ui: &mut egui::Ui, area: Rect, vault: &mut Vault, time: f32, now: f64) {
        let painter = ui.painter().with_clip_rect(area.expand(30.0));
        let mut y = area.top();
        // PIN row.
        let pin_row = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 54.0));
        crate::download_page::glass(&painter, pin_row, 16, false);
        painter.text(
            pos2(pin_row.left() + 18.0, pin_row.center().y - 8.0),
            Align2::LEFT_CENTER,
            if vault.has_pin() {
                "Lumox PIN is set"
            } else {
                "Set a Lumox PIN"
            },
            FontId::new(13.5, semibold()),
            TEXT,
        );
        let field = Rect::from_min_size(
            pos2(pin_row.right() - 300.0, pin_row.center().y - 17.0),
            vec2(150.0, 34.0),
        );
        // The description fits before the field (shorter when it's narrow).
        let room = field.left() - pin_row.left() - 18.0 - 16.0;
        let long = "Asked before a card is filled when Windows Hello isn't available";
        let short = "Used when Windows Hello isn't available";
        let font = FontId::proportional(11.5);
        let fits = |t: &str| {
            painter
                .layout_no_wrap(t.into(), font.clone(), TEXT_DIM)
                .size()
                .x
                <= room
        };
        let text = if fits(long) {
            long.to_string()
        } else if fits(short) {
            short.to_string()
        } else {
            crate::ui::truncate(short, ((room / 6.5) as usize).max(8))
        };
        // "PIN saved" shows in its place for a moment.
        let note = self
            .pin_note
            .as_ref()
            .filter(|(_, at)| now - at < 3.0)
            .map(|(n, _)| n.clone());
        painter.text(
            pos2(pin_row.left() + 18.0, pin_row.center().y + 10.0),
            Align2::LEFT_CENTER,
            note.clone().unwrap_or(text),
            font,
            if note.is_some() {
                Color32::from_rgb(196, 181, 253)
            } else {
                TEXT_DIM
            },
        );
        painter.rect_filled(field, CornerRadius::same(17), Color32::from_black_alpha(80));
        painter.rect_stroke(
            field,
            CornerRadius::same(17),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
            StrokeKind::Inside,
        );
        ui.put(
            field.shrink2(vec2(14.0, 0.0)),
            egui::TextEdit::singleline(&mut self.pin)
                .vertical_align(egui::Align::Center)
                .id(Id::new("lumox_wallet_pin"))
                .password(true)
                .frame(egui::Frame::NONE)
                .hint_text(if vault.has_pin() {
                    "New PIN"
                } else {
                    "4–8 digits"
                })
                .font(FontId::monospace(14.0)),
        );
        self.pin.retain(|c| c.is_ascii_digit());
        self.pin.truncate(8);
        let save = Rect::from_min_size(pos2(field.right() + 10.0, field.top()), vec2(120.0, 34.0));
        let valid = self.pin.len() >= 4;
        if crate::download_page::act(ui, save, "lumox_wallet_pin_save", "Save PIN", valid) {
            vault.set_pin(&self.pin);
            self.pin.clear();
            self.pin_note = Some(("PIN saved".into(), now));
        }
        y = pin_row.bottom() + 20.0;

        // Add-card form.
        if let Some(form) = &mut self.form {
            let panel = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 150.0));
            crate::download_page::glass(&painter, panel, 18, false);
            let col = (panel.width() - 36.0 - 3.0 * 12.0) / 4.0;
            let fields: [(&str, &str, &mut String, f32); 4] = [
                ("NAME ON CARD", "lumox_card_name", &mut form.name, col * 1.3),
                (
                    "CARD NUMBER",
                    "lumox_card_number",
                    &mut form.number,
                    col * 1.3,
                ),
                (
                    "EXPIRES MM/YY",
                    "lumox_card_exp",
                    &mut form.expiry,
                    col * 0.7,
                ),
                ("NICKNAME", "lumox_card_nick", &mut form.nickname, col * 0.7),
            ];
            let mut x = panel.left() + 18.0;
            for (label, id, text, w) in fields {
                painter.text(
                    pos2(x, panel.top() + 24.0),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::monospace(10.5),
                    LABEL,
                );
                let r = Rect::from_min_size(pos2(x, panel.top() + 38.0), vec2(w, 38.0));
                painter.rect_filled(r, CornerRadius::same(12), Color32::from_black_alpha(80));
                painter.rect_stroke(
                    r,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                    StrokeKind::Inside,
                );
                crate::page_controls::bare_edit(
                    ui,
                    r.shrink2(vec2(12.0, 8.0)),
                    id,
                    text,
                    FontId::proportional(13.5),
                );
                x += w + 12.0;
            }
            form.number.retain(|c| c.is_ascii_digit());
            form.number.truncate(19);
            if let Some(err) = &form.error {
                painter.text(
                    pos2(panel.left() + 18.0, panel.bottom() - 26.0),
                    Align2::LEFT_CENTER,
                    err,
                    FontId::proportional(12.0),
                    Color32::from_rgb(244, 114, 182),
                );
            } else {
                painter.text(
                    pos2(panel.left() + 18.0, panel.bottom() - 26.0),
                    Align2::LEFT_CENTER,
                    "Encrypted with your Windows account. The security code is never saved.",
                    FontId::proportional(12.0),
                    TEXT_DIM,
                );
            }
            let add = Rect::from_min_size(
                pos2(panel.right() - 128.0, panel.bottom() - 46.0),
                vec2(110.0, 34.0),
            );
            let cancel = Rect::from_min_size(pos2(add.left() - 104.0, add.top()), vec2(94.0, 34.0));
            let mut close = false;
            if crate::download_page::act(ui, cancel, "lumox_card_cancel", "Cancel", true) {
                close = true;
            }
            if crate::download_page::act(ui, add, "lumox_card_add", "Save card", true) {
                match parse_form(form) {
                    Ok(card) => {
                        vault.add_card(card);
                        close = true;
                    }
                    Err(e) => form.error = Some(e),
                }
            }
            if close {
                self.form = None;
            }
            y = panel.bottom() + 24.0;
        }

        // The cards, in a grid, plus an "Add card" tile.
        let card_w = 300.0_f32.min(area.width());
        let card_h = card_w / 1.586;
        let gap = 28.0;
        let per_row = (((area.width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let mut remove = None;
        let count = vault.cards().len();
        for k in 0..=count {
            let (r, c) = (k / per_row, k % per_row);
            let rect = Rect::from_min_size(
                pos2(
                    area.left() + c as f32 * (card_w + gap),
                    y + r as f32 * (card_h + gap) + 8.0,
                ),
                vec2(card_w, card_h),
            );
            if rect.top() > area.bottom() {
                break;
            }
            let resp = ui.interact(rect, Id::new(("lumox_wallet_card", k)), Sense::click());
            if k == count {
                // "+ Add card"
                let lit = ui
                    .ctx()
                    .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.25);
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(20),
                    Stroke::new(
                        1.5_f32,
                        Color32::from_rgba_unmultiplied(167, 139, 250, (60.0 + 100.0 * lit) as u8),
                    ),
                    StrokeKind::Inside,
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "+  Add card",
                    FontId::new(14.0, semibold()),
                    Color32::from_rgb(196, 181, 253),
                );
                if resp.clicked() && self.form.is_none() {
                    self.form = Some(CardForm::default());
                }
                continue;
            }
            let card = &vault.cards()[k];
            let lift = ui
                .ctx()
                .animate_bool_with_time(resp.id.with("lift"), resp.hovered(), 0.35);
            let r = rect.translate(vec2(0.0, -4.0 * lift));
            draw_card(
                &painter,
                r,
                &CardFace::of(card),
                time + k as f32 * 1.3,
                true,
            );
            if resp.hovered() {
                let del = Rect::from_center_size(
                    pos2(r.right() - 16.0, r.top() + 16.0),
                    vec2(26.0, 26.0),
                );
                let d = ui.interact(del, Id::new(("lumox_wallet_del", k)), Sense::click());
                painter.circle_filled(
                    del.center(),
                    13.0,
                    if d.hovered() {
                        Color32::from_rgb(190, 24, 93)
                    } else {
                        Color32::from_black_alpha(170)
                    },
                );
                painter.text(
                    del.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(15.0),
                    TEXT,
                );
                if d.clicked() {
                    remove = Some(k);
                }
            }
        }
        if let Some(k) = remove {
            vault.remove_card(k);
        }
    }
}

fn parse_form(form: &CardForm) -> Result<Card, String> {
    let name = form.name.trim().to_string();
    if name.is_empty() {
        return Err("Add the name on the card.".into());
    }
    if !card_number_ok(&form.number) {
        return Err("That card number doesn't look right.".into());
    }
    let digits: String = form.expiry.chars().filter(|c| c.is_ascii_digit()).collect();
    let (m, y) = match digits.len() {
        4 => (&digits[..2], &digits[2..]),
        6 => (&digits[..2], &digits[4..]),
        _ => return Err("Expiry should look like 08/29.".into()),
    };
    let month: u8 = m.parse().unwrap_or(0);
    let year: u16 = 2000 + y.parse::<u16>().unwrap_or(0);
    if !(1..=12).contains(&month) {
        return Err("Expiry month should be 01–12.".into());
    }
    Ok(Card {
        name,
        number: form.number.clone(),
        exp_month: month,
        exp_year: year,
        nickname: form.nickname.trim().to_string(),
    })
}

// ── Checkout picker ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Pick,
    Hello,
    Pin,
}

pub enum PickerOut {
    None,
    Close,
    /// Ask Windows Hello before filling card `index`.
    Hello(usize),
    /// Check the Lumox PIN, then fill card `index`.
    Pin(usize, String),
    /// Save this as the Lumox PIN, then fill card `index`.
    SetPin(usize, String),
}

pub struct CardPicker {
    faces: Vec<(usize, CardFace)>,
    /// The page's card field, in page coordinates.
    pub field: Rect,
    has_pin: bool,
    index: usize,
    stage: Stage,
    pin: String,
    error: Option<String>,
    wheel: f32,
    pub rect: Rect,
}

impl CardPicker {
    pub fn new(faces: Vec<(usize, CardFace)>, field: Rect, has_pin: bool) -> Self {
        Self {
            faces,
            field,
            has_pin,
            index: 0,
            stage: Stage::Pick,
            pin: String::new(),
            error: None,
            wheel: 0.0,
            rect: Rect::NOTHING,
        }
    }

    /// Windows Hello said no, or isn't set up: ask for the PIN instead.
    pub fn need_pin(&mut self, message: Option<String>) {
        self.stage = Stage::Pin;
        self.error = message;
    }

    pub fn pin_wrong(&mut self) {
        self.pin.clear();
        self.error = Some("That PIN isn't right.".into());
    }

    pub fn show(&mut self, ctx: &egui::Context, content_origin: egui::Vec2) -> PickerOut {
        let mut out = PickerOut::None;
        let field = self.field.translate(content_origin);
        let width = 380.0;
        // Title, the card stack, the dots and the button, without overlaps.
        let height = 440.0;
        self.rect = Rect::from_min_size(
            pos2(field.left(), field.bottom() + 8.0),
            vec2(width, height),
        );
        let time = ctx.input(|i| i.time) as f32;
        let n = self.faces.len();
        egui::Area::new(Id::new("lumox_card_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.rect.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(self.rect.size(), Sense::hover());
                let painter = ui.painter().clone();
                let haze = egui::epaint::Shadow {
                    offset: [0, 14],
                    blur: 44,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(124, 58, 237, 70),
                };
                painter.add(haze.as_shape(r, 24u8));
                crate::passwords::glass(&painter, r, 24.0);
                let inner = r.shrink(22.0);
                let close = Rect::from_center_size(
                    pos2(inner.right() - 10.0, inner.top() + 10.0),
                    vec2(26.0, 26.0),
                );
                if ui
                    .interact(close, Id::new("lumox_card_close"), Sense::click())
                    .clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    out = PickerOut::Close;
                }
                painter.text(
                    close.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(16.0),
                    TEXT_DIM,
                );
                let (idx, face) = self.faces[self.index.min(n - 1)].clone();
                match self.stage {
                    Stage::Pick => {
                        painter.text(
                            inner.left_top(),
                            Align2::LEFT_TOP,
                            "Pay with a saved card",
                            FontId::new(15.0, semibold()),
                            TEXT,
                        );
                        painter.text(
                            pos2(inner.right() - 30.0, inner.top() + 2.0),
                            Align2::RIGHT_TOP,
                            format!("{} CARD{}", n, if n == 1 { "" } else { "S" }),
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        // Scroll through the stack.
                        if ui.rect_contains_pointer(r) {
                            self.wheel += ui.input(|i| i.smooth_scroll_delta.y);
                            if self.wheel.abs() > 60.0 && n > 1 {
                                self.index = if self.wheel < 0.0 {
                                    (self.index + 1) % n
                                } else {
                                    (self.index + n - 1) % n
                                };
                                self.wheel = 0.0;
                            }
                        }
                        let stack = Rect::from_min_size(
                            pos2(inner.left(), inner.top() + 34.0),
                            vec2(inner.width(), 250.0),
                        );
                        let card_h = inner.width() / 1.586;
                        // Back plates (the next cards).
                        for (depth, alpha) in [(2.0_f32, 60u8), (1.0, 110)] {
                            if (depth as usize) < n {
                                let plate = Rect::from_min_size(
                                    pos2(
                                        stack.left() + 18.0 * depth,
                                        stack.top() + 22.0 - 18.0 * depth + 18.0,
                                    ),
                                    vec2(stack.width() - 36.0 * depth, card_h),
                                );
                                painter.rect_filled(
                                    plate,
                                    CornerRadius::same(18),
                                    Color32::from_rgba_unmultiplied(21, 20, 29, alpha),
                                );
                                painter.rect_stroke(
                                    plate,
                                    CornerRadius::same(18),
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, alpha / 4),
                                    ),
                                    StrokeKind::Inside,
                                );
                            }
                        }
                        // The front card springs into place when it changes.
                        let target = self.index as f32;
                        let sprung = crate::tabs::spring_value(
                            ctx,
                            Id::new("lumox_card_index"),
                            target,
                            0.5,
                            target,
                        );
                        let slide = ((sprung - target) * 40.0).clamp(-40.0, 40.0);
                        let front = Rect::from_min_size(
                            pos2(stack.left(), stack.top() + 58.0 + slide),
                            vec2(stack.width(), card_h),
                        );
                        draw_card(&painter, front, &face, time, true);
                        // Dots.
                        let dots_y = front.bottom() + 22.0;
                        let total_w = n as f32 * 10.0 + 14.0;
                        let mut x = r.center().x - total_w / 2.0;
                        for k in 0..n {
                            let w = if k == self.index { 22.0 } else { 6.0 };
                            let dot = Rect::from_min_size(pos2(x, dots_y - 3.0), vec2(w, 6.0));
                            let resp = ui.interact(
                                dot.expand(6.0),
                                Id::new(("lumox_card_dot", k)),
                                Sense::click(),
                            );
                            if resp.clicked() {
                                self.index = k;
                            }
                            if k == self.index {
                                crate::ui::gradient_capsule(&painter, dot, &[HALO[0], HALO[2]]);
                            } else {
                                painter.rect_filled(
                                    dot,
                                    CornerRadius::same(3),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 51),
                                );
                            }
                            x += w + 4.0;
                        }
                        let use_btn = Rect::from_min_size(
                            pos2(
                                inner.right() - 150.0,
                                (dots_y + 18.0).max(inner.bottom() - 40.0),
                            ),
                            vec2(150.0, 40.0),
                        );
                        if crate::pages::white_pill(ui, use_btn, "lumox_card_use", "Use this card")
                            .clicked()
                        {
                            self.stage = Stage::Hello;
                            self.error = None;
                            out = PickerOut::Hello(idx);
                        }
                        painter.text(
                            pos2(inner.left(), use_btn.center().y),
                            Align2::LEFT_CENTER,
                            if n > 1 { "Scroll to switch cards" } else { "" },
                            FontId::proportional(12.0),
                            TEXT_DIM,
                        );
                    }
                    Stage::Hello | Stage::Pin => {
                        let ring = Rect::from_center_size(
                            pos2(r.center().x, inner.top() + 62.0),
                            vec2(88.0, 88.0),
                        );
                        painter.circle_filled(ring.center(), 44.0, Color32::from_rgb(12, 12, 16));
                        conic_rim(&painter, ring, 44.0, &HALO, time);
                        painter.text(
                            ring.center(),
                            Align2::CENTER_CENTER,
                            if self.stage == Stage::Hello {
                                "☺"
                            } else {
                                "⚿"
                            },
                            FontId::proportional(34.0),
                            Color32::from_rgb(196, 181, 253),
                        );
                        let creating = self.stage == Stage::Pin && !self.has_pin;
                        let title = match self.stage {
                            Stage::Hello => "Confirm it's you",
                            _ if creating => "Create a Lumox PIN",
                            _ => "Enter your Lumox PIN",
                        };
                        painter.text(
                            pos2(r.center().x, ring.bottom() + 26.0),
                            Align2::CENTER_CENTER,
                            title,
                            FontId::new(16.0, semibold()),
                            TEXT,
                        );
                        painter.text(
                            pos2(r.center().x, ring.bottom() + 48.0),
                            Align2::CENTER_CENTER,
                            format!("Lumox will fill {} {}", face.network, face.masked),
                            FontId::proportional(12.5),
                            TEXT_DIM,
                        );
                        if self.stage == Stage::Hello {
                            painter.text(
                                pos2(r.center().x, ring.bottom() + 90.0),
                                Align2::CENTER_CENTER,
                                "Waiting for Windows Hello…",
                                FontId::proportional(13.0),
                                Color32::from_rgb(196, 181, 253),
                            );
                            ctx.request_repaint();
                            let pin_btn = Rect::from_center_size(
                                pos2(r.center().x, inner.bottom() - 20.0),
                                vec2(160.0, 40.0),
                            );
                            if crate::download_page::act(
                                ui,
                                pin_btn,
                                "lumox_card_usepin",
                                "Use Lumox PIN",
                                true,
                            ) {
                                self.stage = Stage::Pin;
                            }
                        } else {
                            // PIN dots over a hidden field.
                            let field = Rect::from_center_size(
                                pos2(r.center().x, ring.bottom() + 92.0),
                                vec2(200.0, 36.0),
                            );
                            let edit = ui.put(
                                field,
                                egui::TextEdit::singleline(&mut self.pin)
                                    .id(Id::new("lumox_card_pin"))
                                    .password(true)
                                    .frame(egui::Frame::NONE)
                                    .text_color(Color32::TRANSPARENT)
                                    .font(FontId::monospace(1.0)),
                            );
                            edit.request_focus();
                            self.pin.retain(|c| c.is_ascii_digit());
                            self.pin.truncate(8);
                            let slots = self.pin.len().max(4);
                            let total = slots as f32 * 26.0 - 12.0;
                            for k in 0..slots {
                                let c = pos2(
                                    r.center().x - total / 2.0 + 7.0 + k as f32 * 26.0,
                                    field.center().y,
                                );
                                if k < self.pin.len() {
                                    let g = egui::epaint::Shadow {
                                        offset: [0, 0],
                                        blur: 12,
                                        spread: 0,
                                        color: with_alpha(HALO[0], 160),
                                    };
                                    painter.add(g.as_shape(
                                        Rect::from_center_size(c, vec2(14.0, 14.0)),
                                        7u8,
                                    ));
                                    painter.circle_filled(
                                        c,
                                        7.0,
                                        crate::ui::lerp_color(HALO[0], HALO[2], k as f32 / 6.0),
                                    );
                                } else {
                                    painter.circle_stroke(
                                        c,
                                        6.5,
                                        Stroke::new(
                                            1.5_f32,
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 64),
                                        ),
                                    );
                                }
                            }
                            if let Some(err) = &self.error {
                                painter.text(
                                    pos2(r.center().x, field.bottom() + 20.0),
                                    Align2::CENTER_CENTER,
                                    err,
                                    FontId::proportional(12.0),
                                    Color32::from_rgb(244, 114, 182),
                                );
                            }
                            let ok = Rect::from_center_size(
                                pos2(r.center().x, inner.bottom() - 20.0),
                                vec2(160.0, 40.0),
                            );
                            let ready = self.pin.len() >= 4;
                            let enter = ready && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let label = if creating {
                                "Save PIN & fill"
                            } else {
                                "Confirm"
                            };
                            if (crate::pages::white_pill(ui, ok, "lumox_card_confirm", label)
                                .clicked()
                                && ready)
                                || enter
                            {
                                let pin = std::mem::take(&mut self.pin);
                                out = if creating {
                                    PickerOut::SetPin(idx, pin)
                                } else {
                                    PickerOut::Pin(idx, pin)
                                };
                            }
                        }
                    }
                }
                crate::ui::mark_popup(ui);
            });
        out
    }
}
