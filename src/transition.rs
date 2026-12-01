//! The tab-switch transition: the page area fades into a dark veil with the
//! Lumox logo inside a spinning neon ring, waits there while the new tab gets
//! its first frame (the ring settles, and spins again if it's still waiting),
//! then fades out onto the new page.
//!
//! It's only a few egui shapes over the page (no snapshot of the old tab:
//! the old frame stays on screen underneath while the new one is prepared),
//! so it costs about as much as one toast.

use egui::{pos2, vec2, Color32, Id, LayerId, Order, Rect, Shape, Stroke};

/// Settings › Appearance › Tab switch: 0 Off, 1 Fade, 2 Fade with logo.
pub const OFF: u8 = 0;
pub const FADE: u8 = 1;

pub struct TabTransition {
    /// When the veil started fading in. Set on its first frame: the time
    /// egui reports before then can be from long ago (an idle page).
    start: Option<f64>,
    /// When the new tab was ready and the veil started fading out.
    released: Option<f64>,
    /// How opaque the veil was last frame.
    alpha: f32,
}

impl TabTransition {
    pub fn new(_now: f64) -> Self {
        Self {
            start: None,
            released: None,
            alpha: 0.0,
        }
    }
}

fn fade_times() -> (f32, f32) {
    // Reduced motion: a quicker, plain fade.
    if crate::ui::motion_scale() < 1.0 {
        (0.06, 0.12)
    } else {
        (0.09, 0.2)
    }
}

/// Start a transition. If one is already showing (another switch came
/// quickly, or the same switch was asked for twice), carry on from how far
/// the veil already is, so it never blinks back to clear and in again.
pub fn begin(slot: &mut Option<TabTransition>, now: f64) {
    let Some(tr) = slot.as_mut() else {
        *slot = Some(TabTransition::new(now));
        return;
    };
    if tr.released.is_none() {
        return; // still fading in or waiting: just keep going
    }
    // Fading out: fade back in from the current opacity.
    let (fade_in, _) = fade_times();
    let a = tr.alpha.clamp(0.0, 1.0);
    let t = 1.0 - (1.0 - a).cbrt(); // inverse of ease_out
    *tr = TabTransition {
        start: Some(now - (t * fade_in) as f64),
        released: None,
        alpha: a,
    };
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Draw the veil over `area` (the page). `waiting`: the new tab isn't ready.
/// `style`: OFF, FADE, or anything else for the logo. Clears `slot` when done.
/// Returns true while the old page must stay on screen: until the veil has
/// fully faded in, so the swap underneath never shows through.
pub fn show(
    ctx: &egui::Context,
    area: Rect,
    slot: &mut Option<TabTransition>,
    waiting: bool,
    style: u8,
    logo: Option<egui::TextureId>,
) -> bool {
    let Some(tr) = slot.as_mut() else {
        return false;
    };
    let motion = crate::ui::motion_scale();
    if style == OFF || motion <= 0.0 || area.width() < 2.0 {
        *slot = None;
        return false;
    }
    let (fade_in, fade_out) = fade_times();
    let now = ctx.input(|i| i.time);
    let start = *tr.start.get_or_insert(now);
    let t = (now - start) as f32;
    // Fully faded in before fading out, so the swap is hidden.
    if tr.released.is_none() && !waiting && t >= fade_in {
        tr.released = Some(now);
    }
    let a_in = ease_out(t / fade_in);
    let a_out = match tr.released {
        Some(at) => ease_out((now - at) as f32 / fade_out),
        None => 0.0,
    };
    if a_out >= 1.0 {
        *slot = None;
        return false;
    }
    let covering = tr.released.is_none();
    let alpha = a_in * (1.0 - a_out);
    tr.alpha = alpha;
    ctx.request_repaint();

    let painter = ctx.layer_painter(LayerId::new(Order::Middle, Id::new("lumox_tab_transition")));
    let painter = painter.with_clip_rect(area);
    let a = |v: f32| (v * alpha).round().clamp(0.0, 255.0) as u8;
    painter.rect_filled(
        area,
        egui::CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(5, 5, 7, a(235.0)),
    );
    if style == FADE || motion < 1.0 {
        return covering;
    }

    // Soft violet glow behind the logo.
    let c = area.center();
    for k in 0..6 {
        painter.circle_filled(
            c,
            46.0 + 14.0 * k as f32,
            Color32::from_rgba_unmultiplied(139, 92, 246, a(14.0 - 2.0 * k as f32)),
        );
    }
    // The ring: one ease-out turn every 0.7 s (it "settles", then goes again
    // while still waiting), drawn as a spectrum arc with a brighter head.
    let period = 0.7_f32;
    let phase = t / period;
    let turns = phase.floor() + ease_out(phase.fract());
    let angle = turns * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let radius = 38.0;
    let colors = [
        Color32::from_rgb(139, 92, 246),
        Color32::from_rgb(34, 211, 238),
        Color32::from_rgb(236, 72, 153),
        Color32::from_rgb(139, 92, 246),
    ];
    let steps = 48;
    let sweep = std::f32::consts::TAU * 0.78;
    for i in 0..steps {
        let f0 = i as f32 / steps as f32;
        let f1 = (i + 1) as f32 / steps as f32;
        let p = |f: f32| {
            let th = angle - sweep * (1.0 - f);
            c + vec2(th.cos(), th.sin()) * radius
        };
        let col = crate::ui::gradient_at(&colors, f0);
        // Fades in along the arc towards the bright head.
        let strength = 0.25 + 0.75 * f0;
        let col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a(255.0 * strength));
        painter.add(Shape::line_segment(
            [p(f0), p(f1)],
            Stroke::new(3.0_f32, col),
        ));
        // Glow under the bright part.
        if f0 > 0.6 {
            let glow =
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a(40.0 * strength));
            painter.add(Shape::line_segment(
                [p(f0), p(f1)],
                Stroke::new(9.0_f32, glow),
            ));
        }
    }
    // The head: a bright dot.
    let head = c + vec2(angle.cos(), angle.sin()) * radius;
    painter.circle_filled(
        head,
        5.0,
        Color32::from_rgba_unmultiplied(236, 72, 153, a(70.0)),
    );
    painter.circle_filled(
        head,
        2.6,
        Color32::from_rgba_unmultiplied(255, 255, 255, a(255.0)),
    );
    // The logo, breathing slightly.
    if let Some(tex) = logo {
        let s = 44.0 * (1.0 + 0.04 * (t * 5.0).sin());
        painter.image(
            tex,
            Rect::from_center_size(c, vec2(s, s)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_white_alpha(a(255.0)),
        );
    }
    covering
}
