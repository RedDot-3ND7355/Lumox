//! The floating liquid-glass toast: a frosted card with a turning neon rim
//! that springs up from the bottom-right corner, counts down 5 seconds (the
//! timer pauses while the pointer is over it) and slides away. Used when a
//! setting needs a restart or open pages need a reload to take it.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, Sense, Stroke};

use crate::ui::{draw_beam, semibold, Command, TEXT, TEXT_DIM};

/// How long a toast stays up (seconds the pointer isn't on it).
const LIFETIME: f32 = 5.0;
const WIDTH: f32 = 392.0;
const RADIUS: f32 = 19.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastAction {
    /// "Restart Lumox": the setting applies from the next start.
    Restart,
    /// "Reload tabs": open pages keep the old behaviour until they reload.
    ReloadTabs,
    /// A site's notification: "Show" brings its tab (by key) forward.
    Open(u64),
    /// Just information: "Got it".
    Info,
    /// A new release: "Update now".
    InstallUpdate,
    /// A link for another app (steam:, zoommtg:…): "Open app".
    OpenApp,
    /// A screenshot was saved: "Show in folder".
    ShowScreenshot,
    /// A user script link was clicked: "Install".
    InstallScript,
}

pub struct Toast {
    pub title: String,
    pub body: String,
    pub action: ToastAction,
    shown_at: f64,
    last: f64,
    remaining: f32,
    leaving_at: Option<f64>,
}

impl Toast {
    pub fn new(title: impl Into<String>, body: impl Into<String>, action: ToastAction) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            action,
            shown_at: f64::NAN,
            last: f64::NAN,
            remaining: LIFETIME,
            leaving_at: None,
        }
    }

    /// Start sliding away (Later, ×, or the timer ran out).
    pub fn leave(&mut self, now: f64) {
        if self.leaving_at.is_none() {
            self.leaving_at = Some(now);
        }
    }
}

/// easeOutBack, close to the mockups' cubic-bezier(.34, 1.35, .5, 1).
fn spring(t: f32) -> f32 {
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// Draw the toast (if any) in the bottom-right of `area`. Returns the rect it
/// covers, for input routing; clears `slot` once it has slid away.
pub fn show(
    ctx: &egui::Context,
    slot: &mut Option<Toast>,
    area: Rect,
    commands: &mut Vec<Command>,
) -> Option<Rect> {
    let toast = slot.as_mut()?;
    let now = ctx.input(|i| i.time);
    if toast.shown_at.is_nan() {
        toast.shown_at = now;
        toast.last = now;
    }
    let motion = crate::ui::motion_scale();
    let dt = (now - toast.last).max(0.0) as f32;
    toast.last = now;

    // In: spring up from 28 px lower and fade in over .62 s. Out: drop 18 px
    // and fade over .32 s. `lift` is how far below its resting place it is.
    let (lift, alpha) = match toast.leaving_at {
        Some(at) => {
            let t = if motion > 0.0 {
                ((now - at) as f32 / 0.32).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if t >= 1.0 {
                *slot = None;
                return None;
            }
            (18.0 * t * t, 1.0 - t)
        }
        None => {
            let t = if motion > 0.0 {
                ((now - toast.shown_at) as f32 / 0.62).clamp(0.0, 1.0)
            } else {
                1.0
            };
            (28.0 * (1.0 - spring(t)), (t * 2.0).min(1.0))
        }
    };

    // Layout: icon disc, text column, close button; progress line at the bottom.
    let pad = 18.0;
    let text_w = WIDTH - pad * 2.0 - 38.0 - 14.0 - 26.0 - 8.0;
    let measure = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::new("lumox_toast"),
    ));
    let title = measure.layout(
        toast.title.clone(),
        FontId::new(14.5, semibold()),
        TEXT,
        text_w,
    );
    let body = measure.layout(
        toast.body.clone(),
        FontId::proportional(12.5),
        Color32::from_rgb(196, 196, 204),
        text_w,
    );
    let height = pad + title.size().y + 4.0 + body.size().y + 10.0 + 32.0 + 16.0 + 3.0;
    let rect = Rect::from_min_size(
        pos2(
            area.right() - 28.0 - WIDTH,
            area.bottom() - 28.0 - height + lift,
        ),
        vec2(WIDTH, height),
    );

    let mut hovered = false;
    egui::Area::new(Id::new("lumox_toast"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (_, card) = ui.allocate_exact_size(rect.size(), Sense::hover());
            hovered = card.hovered() || card.contains_pointer();
            let mut painter = ui.painter().clone();
            painter.set_opacity(alpha);
            let time = now as f32;

            // Frosted glass, tint, sheen, then the turning neon rim.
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
                    Color32::from_rgba_unmultiplied(29, 23, 48, 214),
                    Color32::from_rgba_unmultiplied(16, 16, 26, 222),
                ],
            );
            crate::download_page::glass(&painter, rect, RADIUS as u8, true);
            draw_beam(&painter, rect, RADIUS, time, 1.0);

            // Icon: a breathing violet disc with a restart (or reload) arrow.
            let icon_c = pos2(rect.left() + pad + 19.0, rect.top() + pad + 19.0);
            let breathe = 0.5 + 0.5 * (time * std::f32::consts::TAU / 2.4).sin() * motion.min(1.0);
            for k in 0..5 {
                painter.circle_filled(
                    icon_c,
                    19.0 + 2.5 * k as f32 + 3.0 * breathe,
                    Color32::from_rgba_unmultiplied(139, 92, 246, (22 - 4 * k) as u8),
                );
            }
            painter.circle_filled(icon_c, 19.0, Color32::from_rgb(109, 40, 217));
            painter.circle_filled(
                icon_c + vec2(-4.0, -4.0),
                11.0,
                Color32::from_rgba_unmultiplied(167, 139, 250, 120),
            );
            if !matches!(
                toast.action,
                ToastAction::Restart | ToastAction::ReloadTabs | ToastAction::InstallUpdate
            ) {
                // A bell (notifications) or an "i" (information).
                let w = Stroke::new(2.0_f32, Color32::WHITE);
                if matches!(toast.action, ToastAction::Open(_)) {
                    let pts: Vec<egui::Pos2> = (0..=16)
                        .map(|k| {
                            let a = std::f32::consts::PI * (1.0 + k as f32 / 16.0);
                            icon_c + vec2(a.cos() * 6.0, a.sin() * 7.0 - 0.5)
                        })
                        .collect();
                    painter.add(egui::Shape::line(pts, w));
                    painter.line_segment([icon_c + vec2(-6.0, -0.5), icon_c + vec2(-7.5, 5.0)], w);
                    painter.line_segment([icon_c + vec2(6.0, -0.5), icon_c + vec2(7.5, 5.0)], w);
                    painter.line_segment([icon_c + vec2(-8.5, 5.0), icon_c + vec2(8.5, 5.0)], w);
                    painter.circle_filled(icon_c + vec2(0.0, 8.0), 1.8, Color32::WHITE);
                } else {
                    painter.circle_filled(icon_c + vec2(0.0, -6.0), 1.6, Color32::WHITE);
                    painter.line_segment([icon_c + vec2(0.0, -2.0), icon_c + vec2(0.0, 7.0)], w);
                }
            } else {
                let arc: Vec<egui::Pos2> = (0..=20)
                    .map(|i| {
                        let a = (-40.0_f32 + i as f32 * 14.5).to_radians();
                        icon_c + vec2(a.cos(), a.sin()) * 7.5
                    })
                    .collect();
                let tip = *arc.first().unwrap_or(&icon_c);
                painter.add(egui::Shape::line(arc, Stroke::new(2.2_f32, Color32::WHITE)));
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        tip + vec2(-1.0, -5.0),
                        tip + vec2(4.5, 1.5),
                        tip + vec2(-4.0, 2.5),
                    ],
                    Color32::WHITE,
                    Stroke::NONE,
                ));
            }

            // Title and message.
            let tx = icon_c.x + 19.0 + 14.0;
            let mut y = rect.top() + pad;
            painter.galley(pos2(tx, y), title.clone(), TEXT);
            y += title.size().y + 4.0;
            painter.galley(pos2(tx, y), body.clone(), Color32::from_rgb(196, 196, 204));
            y += body.size().y + 10.0;

            // Buttons: a white pill for the action, a ghost pill for Later.
            let label = match toast.action {
                ToastAction::Restart => "Restart Lumox",
                ToastAction::ReloadTabs => "Reload tabs",
                ToastAction::Open(_) => "Show",
                ToastAction::Info => "Got it",
                ToastAction::InstallUpdate => "Update now",
                ToastAction::OpenApp => "Open app",
                ToastAction::ShowScreenshot => "Show in folder",
                ToastAction::InstallScript => "Install",
            };
            let font = FontId::new(12.5, semibold());
            let lw = painter
                .layout_no_wrap(label.into(), font.clone(), TEXT)
                .size()
                .x;
            let act = Rect::from_min_size(pos2(tx, y), vec2(lw + 32.0, 32.0));
            let act_r = ui.interact(act, Id::new("lumox_toast_act"), Sense::click());
            if act_r.hovered() {
                for k in 1..4 {
                    painter.rect_filled(
                        act.expand(k as f32 * 2.5),
                        CornerRadius::same(16 + k * 3),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                    );
                }
            }
            painter.rect_filled(act, CornerRadius::same(16), Color32::WHITE);
            painter.text(
                act.center(),
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                Color32::from_rgb(24, 19, 31),
            );
            let later_w = painter
                .layout_no_wrap("Later".into(), FontId::proportional(12.5), TEXT)
                .size()
                .x;
            let later = Rect::from_min_size(pos2(act.right() + 8.0, y), vec2(later_w + 28.0, 32.0));
            let later_r = ui.interact(later, Id::new("lumox_toast_later"), Sense::click());
            if later_r.hovered() {
                painter.rect_filled(
                    later,
                    CornerRadius::same(16),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                );
            }
            painter.rect_stroke(
                later,
                CornerRadius::same(16),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                later.center(),
                Align2::CENTER_CENTER,
                "Later",
                FontId::proportional(12.5),
                TEXT,
            );

            // Close (×).
            let close = Rect::from_center_size(
                pos2(rect.right() - pad - 9.0, rect.top() + pad + 9.0),
                vec2(26.0, 26.0),
            );
            let close_r = ui.interact(close, Id::new("lumox_toast_close"), Sense::click());
            if close_r.hovered() {
                painter.circle_filled(
                    close.center(),
                    13.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                );
            }
            let xc = close.center();
            let xs = Stroke::new(2.0_f32, if close_r.hovered() { TEXT } else { TEXT_DIM });
            painter.line_segment([xc + vec2(-4.0, -4.0), xc + vec2(4.0, 4.0)], xs);
            painter.line_segment([xc + vec2(4.0, -4.0), xc + vec2(-4.0, 4.0)], xs);

            // The countdown: a neon line that shrinks over 5 s.
            let track = Rect::from_min_max(
                pos2(rect.left() + RADIUS * 0.6, rect.bottom() - 4.0),
                pos2(rect.right() - RADIUS * 0.6, rect.bottom() - 1.0),
            );
            painter.rect_filled(
                track,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            );
            let left = (toast.remaining / LIFETIME).clamp(0.0, 1.0);
            if left > 0.0 {
                let bar =
                    Rect::from_min_size(track.min, vec2(track.width() * left, track.height()));
                crate::ui::gradient_rect(
                    &painter,
                    bar,
                    1.5,
                    90.0,
                    &[
                        Color32::from_rgb(34, 211, 238),
                        Color32::from_rgb(139, 92, 246),
                        Color32::from_rgb(236, 72, 153),
                    ],
                );
            }

            if toast.leaving_at.is_none() {
                if act_r.clicked() {
                    match toast.action {
                        ToastAction::Restart => commands.push(Command::Restart),
                        ToastAction::ReloadTabs => commands.push(Command::ReloadAllTabs),
                        ToastAction::Open(key) => commands.push(Command::FocusTabKey(key)),
                        ToastAction::Info => {}
                        ToastAction::InstallUpdate => commands.push(Command::InstallUpdate),
                        ToastAction::OpenApp => commands.push(Command::OpenPendingApp),
                        ToastAction::ShowScreenshot => commands.push(Command::ShowScreenshot),
                        ToastAction::InstallScript => commands.push(Command::InstallPendingScript),
                    }
                    toast.leave(now);
                } else if later_r.clicked() || close_r.clicked() {
                    toast.leave(now);
                }
            }
        });

    if toast.leaving_at.is_none() && !hovered {
        toast.remaining -= dt;
        if toast.remaining <= 0.0 {
            toast.leave(now);
        }
    }
    ctx.request_repaint();
    Some(rect)
}
