//! The sign-in dialog for pages behind HTTP authentication (routers, NAS
//! dashboards, staging sites): Servo asks, Lumox shows a neon glass card over
//! the page, and the answer goes back to the waiting request.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, Sense, Stroke};

use crate::ui::{draw_beam, semibold, TEXT, TEXT_DIM};

pub struct AuthPrompt {
    pub host: String,
    pub proxy: bool,
    pub secure: bool,
    pub user: String,
    pub pass: String,
    pub remember: bool,
    /// Logins saved in the password vault for this site.
    pub saved: Vec<(String, String)>,
    focused: bool,
}

pub enum AuthOutcome {
    /// Username, password, save to the vault.
    SignIn(String, String, bool),
    Cancel,
}

impl AuthPrompt {
    pub fn new(host: String, proxy: bool, secure: bool, saved: Vec<(String, String)>) -> Self {
        let (user, pass) = saved.first().cloned().unwrap_or_default();
        Self {
            host,
            proxy,
            secure,
            user,
            pass,
            remember: false,
            saved,
            focused: false,
        }
    }
}

const WIDTH: f32 = 420.0;
const RADIUS: f32 = 20.0;

/// Draw the dialog centred over `area`; returns the answer once given.
pub fn show(ctx: &egui::Context, area: Rect, prompt: &mut AuthPrompt) -> Option<AuthOutcome> {
    let mut outcome = None;
    // Dim the page behind.
    let veil = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::new("lumox_auth"), // the card's layer, drawn first: the veil sits under the card,
    ));
    veil.rect_filled(area, CornerRadius::ZERO, Color32::from_black_alpha(150));

    let height = 330.0 + if prompt.saved.is_empty() { 0.0 } else { 44.0 };
    let rect = Rect::from_center_size(area.center(), vec2(WIDTH, height));
    let time = ctx.input(|i| i.time) as f32;
    egui::Area::new(Id::new("lumox_auth"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (_, _card) = ui.allocate_exact_size(rect.size(), Sense::click());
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

            let pad = 24.0;
            let inner = rect.shrink(pad);
            // Key badge and heading.
            let badge = Rect::from_min_size(inner.min, vec2(40.0, 40.0));
            let violet = Color32::from_rgb(167, 139, 250);
            painter.rect_filled(
                badge,
                CornerRadius::same(12),
                crate::ui::with_alpha(violet, 34),
            );
            let c = badge.center();
            painter.circle_stroke(c + vec2(-4.0, 0.0), 5.0, Stroke::new(1.8_f32, violet));
            painter.line_segment(
                [c + vec2(1.0, 0.0), c + vec2(10.0, 0.0)],
                Stroke::new(1.8_f32, violet),
            );
            painter.line_segment(
                [c + vec2(7.0, 0.0), c + vec2(7.0, 4.0)],
                Stroke::new(1.8_f32, violet),
            );
            painter.text(
                pos2(badge.right() + 12.0, badge.top() + 1.0),
                Align2::LEFT_TOP,
                if prompt.proxy {
                    "Proxy sign-in"
                } else {
                    "Sign in"
                },
                FontId::new(17.0, semibold()),
                TEXT,
            );
            painter.text(
                pos2(badge.right() + 12.0, badge.top() + 24.0),
                Align2::LEFT_TOP,
                crate::ui::truncate(&prompt.host, 40),
                FontId::monospace(12.0),
                TEXT_DIM,
            );
            let mut y = badge.bottom() + 14.0;
            if !prompt.secure {
                painter.text(
                    pos2(inner.left(), y),
                    Align2::LEFT_TOP,
                    "This connection isn't private: the password is sent unencrypted.",
                    FontId::proportional(12.0),
                    Color32::from_rgb(251, 191, 36),
                );
            }
            y += 22.0;

            // Saved logins as chips.
            if !prompt.saved.is_empty() {
                let mut x = inner.left();
                for (k, (user, pass)) in prompt.saved.clone().iter().enumerate().take(4) {
                    let label = crate::ui::truncate(user, 18);
                    let w = painter
                        .layout_no_wrap(label.clone(), FontId::proportional(12.5), TEXT)
                        .size()
                        .x
                        + 28.0;
                    let chip = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
                    let r = ui.interact(chip, Id::new(("lumox_auth_saved", k)), Sense::click());
                    let on = prompt.user == *user;
                    painter.rect(
                        chip,
                        CornerRadius::same(15),
                        crate::ui::with_alpha(violet, if on || r.hovered() { 46 } else { 22 }),
                        Stroke::new(
                            1.0_f32,
                            crate::ui::with_alpha(violet, if on { 160 } else { 70 }),
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        chip.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.5),
                        TEXT,
                    );
                    if r.on_hover_text("Use this saved login").clicked() {
                        prompt.user = user.clone();
                        prompt.pass = pass.clone();
                    }
                    x += w + 8.0;
                }
                y += 44.0;
            }

            // Fields.
            let field = |ui: &mut egui::Ui,
                         y: f32,
                         label: &str,
                         text: &mut String,
                         secret: bool,
                         id: &str| {
                ui.painter().text(
                    pos2(inner.left(), y),
                    Align2::LEFT_TOP,
                    label,
                    FontId::proportional(12.0),
                    TEXT_DIM,
                );
                let r =
                    Rect::from_min_size(pos2(inner.left(), y + 20.0), vec2(inner.width(), 40.0));
                ui.painter().rect(
                    r,
                    CornerRadius::same(12),
                    Color32::from_rgb(7, 6, 11),
                    Stroke::new(1.0_f32, Color32::from_white_alpha(32)),
                    egui::StrokeKind::Inside,
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 10.0))),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(text)
                                .id(Id::new(id))
                                .password(secret)
                                .frame(egui::Frame::NONE)
                                .text_color(TEXT)
                                .font(FontId::proportional(14.0))
                                .desired_width(f32::INFINITY),
                        )
                    },
                )
                .inner
            };
            let user_r = field(
                ui,
                y,
                "Username",
                &mut prompt.user,
                false,
                "lumox_auth_user",
            );
            y += 70.0;
            let pass_r = field(ui, y, "Password", &mut prompt.pass, true, "lumox_auth_pass");
            y += 72.0;
            if !prompt.focused {
                prompt.focused = true;
                if prompt.user.is_empty() {
                    user_r.request_focus();
                } else {
                    pass_r.request_focus();
                }
            }

            // Remember in the vault.
            let check = Rect::from_min_size(pos2(inner.left(), y), vec2(18.0, 18.0));
            let check_r = ui.interact(
                Rect::from_min_size(check.min, vec2(220.0, 18.0)),
                Id::new("lumox_auth_remember"),
                Sense::click(),
            );
            if check_r.clicked() {
                prompt.remember = !prompt.remember;
            }
            painter.rect(
                check,
                CornerRadius::same(5),
                if prompt.remember {
                    violet
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(
                    1.2_f32,
                    if prompt.remember {
                        violet
                    } else {
                        Color32::from_white_alpha(70)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if prompt.remember {
                let c = check.center();
                painter.line_segment(
                    [c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5)],
                    Stroke::new(2.0_f32, Color32::BLACK),
                );
                painter.line_segment(
                    [c + vec2(-1.0, 3.5), c + vec2(4.5, -3.5)],
                    Stroke::new(2.0_f32, Color32::BLACK),
                );
            }
            painter.text(
                pos2(check.right() + 10.0, check.center().y),
                Align2::LEFT_CENTER,
                "Save in the password vault",
                FontId::proportional(12.5),
                TEXT_DIM,
            );

            // Buttons.
            let sign = Rect::from_min_size(
                pos2(inner.right() - 108.0, rect.bottom() - pad - 40.0),
                vec2(108.0, 40.0),
            );
            let cancel =
                Rect::from_min_size(pos2(sign.left() - 104.0, sign.top()), vec2(96.0, 40.0));
            let sign_r = ui.interact(sign, Id::new("lumox_auth_sign"), Sense::click());
            let cancel_r = ui.interact(cancel, Id::new("lumox_auth_cancel"), Sense::click());
            if sign_r.hovered() {
                painter.rect_filled(
                    sign.expand(3.0),
                    CornerRadius::same(23),
                    crate::ui::with_alpha(violet, 50),
                );
            }
            crate::ui::gradient_rect(
                &painter,
                sign,
                20.0,
                90.0,
                &[
                    Color32::from_rgb(139, 92, 246),
                    Color32::from_rgb(99, 102, 241),
                    Color32::from_rgb(34, 211, 238),
                ],
            );
            painter.text(
                sign.center(),
                Align2::CENTER_CENTER,
                "Sign in",
                FontId::new(14.0, semibold()),
                Color32::WHITE,
            );
            painter.rect(
                cancel,
                CornerRadius::same(20),
                if cancel_r.hovered() {
                    Color32::from_white_alpha(20)
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                cancel.center(),
                Align2::CENTER_CENTER,
                "Cancel",
                FontId::proportional(14.0),
                TEXT,
            );

            // Keys: read them first, then act (never touch focus inside `input`).
            let typing = user_r.has_focus()
                || pass_r.has_focus()
                || user_r.lost_focus()
                || pass_r.lost_focus();
            let (enter, escape) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if sign_r.clicked() || (typing && enter) {
                outcome = Some(AuthOutcome::SignIn(
                    prompt.user.clone(),
                    prompt.pass.clone(),
                    prompt.remember,
                ));
            } else if cancel_r.clicked() || escape {
                outcome = Some(AuthOutcome::Cancel);
            }
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    outcome
}
