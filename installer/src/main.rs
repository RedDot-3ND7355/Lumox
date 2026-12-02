//! LumoxSetup: installs (or, with --uninstall, removes) Lumox, in the same
//! neon liquid glass as the browser. The glows, rims and the logo are drawn by
//! a small GPU shader (shader.rs); egui draws the text and controls on top.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod shader;

use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Rect, Sense, Stroke,
    StrokeKind,
};

const TEXT: Color32 = Color32::from_rgb(244, 244, 245);
const BRIGHT: Color32 = Color32::from_rgb(250, 250, 250);
const MUTED: Color32 = Color32::from_rgb(161, 161, 170);
const DIM: Color32 = Color32::from_rgb(139, 139, 149);
const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);
const CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const PINK: Color32 = Color32::from_rgb(236, 72, 153);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);

const WINDOW: [f32; 2] = [880.0, 720.0];

/// Shown from the setup screen ("By installing, you accept…").
const LICENSE_TEXT: &str = concat!(
    include_str!("../../LICENSE"),
    "\n\n",
    include_str!("../../BRAND.md")
);
const PRIVACY_TEXT: &str = include_str!("../../PRIVACY.md");
const PANEL: [f32; 2] = [760.0, 600.0];

fn main() -> eframe::Result {
    // "Uninstall Lumox.exe" (the copy Setup leaves in the install folder)
    // uninstalls when opened directly too, not only with --uninstall.
    let named_uninstall = std::env::current_exe()
        .ok()
        .and_then(|e| e.file_stem().map(|n| n.to_string_lossy().to_lowercase()))
        .is_some_and(|n| n.starts_with("uninstall"));
    let uninstall = named_uninstall || std::env::args().any(|a| a == "--uninstall");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall {
                "Uninstall Lumox"
            } else {
                "Lumox Setup"
            })
            .with_inner_size(WINDOW)
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: include_bytes!("../../assets/lumox-64.rgba").to_vec(),
                width: 64,
                height: 64,
            }))
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Lumox Setup",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, uninstall)))),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Setup,
    Working,
    Done,
    Failed,
}

struct App {
    neon: Option<Arc<shader::Neon>>,
    uninstall: bool,
    stage: Stage,
    stage_at: f64,
    dir: String,
    desktop: bool,
    default_browser: bool,
    launch: bool,
    remove_data: bool,
    /// The license or privacy policy being read: (title, text).
    reading: Option<(&'static str, &'static str)>,
    progress: install::Shared,
    finished: bool,
    /// The percentage the liquid bar shows: it flows toward the real one at
    /// a steady pace, so it always visibly fills up.
    shown_pct: f32,
    last_frame: f64,
    /// When the bar reached 100 % (the success screen follows a moment later).
    full_at: Option<f64>,
}

fn semibold() -> FontFamily {
    FontFamily::Name("Inter SemiBold".into())
}

fn fonts() -> egui::FontDefinitions {
    use egui::FontData;
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        "Inter",
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    );
    add(
        "Inter SemiBold",
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    );
    add(
        "JetBrains Mono",
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    );
    let prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let with = |first: &str, rest: &[String]| -> Vec<String> {
        std::iter::once(first.to_owned())
            .chain(rest.iter().cloned())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with("Inter", &prop));
    fonts
        .families
        .insert(semibold(), with("Inter SemiBold", &prop));
    fonts
        .families
        .insert(FontFamily::Monospace, with("JetBrains Mono", &mono));
    fonts
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, uninstall: bool) -> Self {
        cc.egui_ctx.set_fonts(fonts());
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.global_style_mut(|s| {
            s.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(139, 92, 246, 110);
            s.visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
            // The window is see-through outside the glass panel.
            s.visuals.panel_fill = Color32::TRANSPARENT;
            s.visuals.text_cursor.stroke = Stroke::new(2.0_f32, Color32::from_rgb(196, 181, 253));
        });
        let neon = cc
            .gl
            .as_ref()
            .and_then(|gl| shader::Neon::new(gl).ok())
            .map(Arc::new);
        // An update installs over the existing copy, wherever it is.
        let existing = if uninstall {
            None
        } else {
            install::existing_install()
        };
        let updating = existing.is_some();
        let dir = if uninstall {
            install::installed_dir()
        } else {
            existing.unwrap_or_else(install::default_dir)
        };
        Self {
            neon,
            uninstall,
            stage: Stage::Setup,
            stage_at: 0.0,
            dir: dir.to_string_lossy().to_string(),
            desktop: true,
            // Already set up on first install; don't reopen Default apps on updates.
            default_browser: !updating,
            launch: true,
            remove_data: false,
            reading: None,
            progress: Arc::new(Mutex::new(install::Progress::default())),
            finished: false,
            shown_pct: 0.0,
            last_frame: 0.0,
            full_at: None,
        }
    }

    fn go(&mut self, ctx: &egui::Context, stage: Stage) {
        self.stage = stage;
        self.stage_at = ctx.input(|i| i.time);
    }

    fn options(&self) -> install::Options {
        install::Options {
            dir: self.dir.clone().into(),
            desktop: self.desktop,
            default_browser: self.default_browser,
            launch: self.launch,
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        *self.progress.lock().unwrap() = install::Progress::default();
        self.shown_pct = 0.0;
        self.full_at = None;
        let p = self.progress.clone();
        let ctx2 = ctx.clone();
        if self.uninstall {
            let dir = std::path::PathBuf::from(&self.dir);
            let data = self.remove_data;
            std::thread::spawn(move || {
                install::uninstall(dir, data, p);
                ctx2.request_repaint();
            });
        } else {
            let opts = self.options();
            std::thread::spawn(move || {
                install::install(opts, p);
                ctx2.request_repaint();
            });
        }
        self.go(ctx, Stage::Working);
    }
}

// ── Drawing helpers ────────────────────────────────────────────────────────

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// A capsule filled left to right with `colors` (looping by `shift`).
/// The progress bar as a liquid: a glass tube filling with the flowing neon
/// gradient, a wavy front, a gloss line, a light that glides through it and
/// small bubbles drifting along.
fn liquid_bar(painter: &egui::Painter, track: Rect, pct: f32, t: f32) {
    let r = track.height() / 2.0;
    painter.rect_filled(
        track,
        CornerRadius::same(r as u8),
        Color32::from_white_alpha(13),
    );
    painter.rect_stroke(
        track,
        CornerRadius::same(r as u8),
        Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
        StrokeKind::Inside,
    );
    let frac = (pct / 100.0).clamp(0.0, 1.0);
    if frac <= 0.0 {
        return;
    }
    let w = (track.width() * frac).max(track.height());
    let fill = Rect::from_min_size(track.min, vec2(w, track.height()));
    glow(painter, fill, r, alpha(VIOLET, 0.55), 22);
    glow(painter, fill, r, alpha(CYAN, 0.28), 40);
    // Body: the moving gradient, a little short of the front.
    let full = frac >= 0.999;
    let body = if full {
        fill
    } else {
        Rect::from_min_max(
            fill.min,
            pos2((fill.right() - 5.0).max(fill.left() + r), fill.bottom()),
        )
    };
    gradient_capsule(painter, body, &[CYAN, VIOLET, PINK, CYAN], -t / 2.4, 1.0);
    let clip = painter.with_clip_rect(fill.intersect(painter.clip_rect()));
    // Wavy front: thin slices reaching a little further where the wave peaks.
    if !full {
        let front = lerp(PINK, CYAN, 0.5 + 0.5 * (t * 0.8).sin());
        let slices = 9;
        let sh = track.height() / slices as f32;
        for k in 0..slices {
            let yy = track.top() + k as f32 * sh;
            let wave = 3.0 + 2.6 * (t * 5.5 + k as f32 * 0.85).sin();
            let x1 = (body.right() + wave).min(track.right() - 1.0);
            let rr = Rect::from_min_max(pos2(body.right() - 2.0, yy), pos2(x1, yy + sh + 0.5));
            painter
                .with_clip_rect(track)
                .rect_filled(rr, CornerRadius::same(1), front);
        }
    }
    // Gloss along the top of the liquid.
    clip.rect_filled(
        Rect::from_min_max(
            pos2(fill.left() + r * 0.6, fill.top() + 2.5),
            pos2(fill.right() - r * 0.6, fill.top() + 5.0),
        ),
        CornerRadius::same(2),
        Color32::from_white_alpha(46),
    );
    // A light gliding through.
    let span = fill.width() + 80.0;
    let gx = fill.left() - 40.0 + (t * 140.0) % span;
    for (dx, a) in [(0.0, 26u8), (10.0, 18), (-10.0, 18), (20.0, 9), (-20.0, 9)] {
        clip.rect_filled(
            Rect::from_center_size(pos2(gx + dx, fill.center().y), vec2(10.0, fill.height())),
            CornerRadius::ZERO,
            Color32::from_white_alpha(a),
        );
    }
    // Bubbles drifting right and bobbing.
    for k in 0..7 {
        let seed = k as f32 * 0.6180339;
        let speed = 26.0 + 14.0 * ((k * 7) % 5) as f32;
        let x = fill.left() + ((seed * 997.0 + t * speed) % fill.width().max(1.0));
        let y = fill.center().y + (t * (1.6 + seed) + k as f32).sin() * (track.height() * 0.22);
        let radius = 1.2 + ((k * 3) % 4) as f32 * 0.45;
        clip.circle_filled(pos2(x, y), radius, Color32::from_white_alpha(70));
    }
}

fn gradient_capsule(painter: &egui::Painter, rect: Rect, colors: &[Color32], shift: f32, a: f32) {
    if rect.width() < 1.0 {
        return;
    }
    let at = |t: f32| -> Color32 {
        // Only wrap around when the gradient is moving (its ends then match).
        let u = if shift == 0.0 {
            t.clamp(0.0, 1.0)
        } else {
            (t + shift).rem_euclid(1.0)
        };
        let t = u * (colors.len() - 1) as f32;
        let i = (t.floor() as usize).min(colors.len() - 2);
        alpha(lerp(colors[i], colors[i + 1], t - i as f32), a)
    };
    // Vertical slices across the whole width, ends rounded by trimming each
    // slice to the cap's circle, so the gradient runs edge to edge like CSS.
    // Meshes have no anti-aliasing: a smooth capsule underneath gives the
    // edge, and the gradient sits half a pixel inside it.
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        at(0.5),
    );
    let rect = rect.shrink(0.6);
    let r = rect.height() / 2.0;
    let mut mesh = egui::Mesh::default();
    let n = ((rect.width() / 1.5) as usize).clamp(24, 400);
    for k in 0..=n {
        let t = k as f32 / n as f32;
        let x = rect.left() + rect.width() * t;
        let dx = if x < rect.left() + r {
            rect.left() + r - x
        } else if x > rect.right() - r {
            x - (rect.right() - r)
        } else {
            0.0
        };
        let h = (r * r - dx * dx).max(0.0).sqrt();
        let c = at(t);
        mesh.colored_vertex(pos2(x, rect.center().y - h), c);
        mesh.colored_vertex(pos2(x, rect.center().y + h), c);
        if k > 0 {
            let b = (2 * k) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn glow(painter: &egui::Painter, rect: Rect, radius: f32, color: Color32, blur: u8) {
    let s = egui::epaint::Shadow {
        offset: [0, 0],
        blur,
        spread: 0,
        color,
    };
    painter.add(s.as_shape(rect, CornerRadius::same(radius as u8)));
}

fn white_pill(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, a: f32) -> bool {
    let r = ui.interact(rect, Id::new(id), Sense::click());
    let lit = ui
        .ctx()
        .animate_bool_with_time(r.id.with("h"), r.hovered(), 0.2);
    let p = ui.painter();
    glow(
        p,
        rect,
        rect.height() / 2.0,
        alpha(Color32::from_rgb(196, 181, 253), (0.35 + 0.3 * lit) * a),
        24,
    );
    p.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        alpha(BRIGHT, a),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(14.0, semibold()),
        alpha(Color32::from_rgb(10, 10, 13), a),
    );
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.clicked()
}

fn ghost_pill(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, a: f32) -> bool {
    let r = ui.interact(rect, Id::new(id), Sense::click());
    let lit = ui
        .ctx()
        .animate_bool_with_time(r.id.with("h"), r.hovered(), 0.2);
    let p = ui.painter();
    let cr = CornerRadius::same((rect.height() / 2.0) as u8);
    p.rect_filled(
        rect,
        cr,
        alpha(Color32::from_white_alpha(255), (0.05 + 0.05 * lit) * a),
    );
    p.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0_f32, alpha(Color32::from_white_alpha(255), 0.15 * a)),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        alpha(Color32::from_rgb(212, 212, 216), a),
    );
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.clicked()
}

/// The mockup's toggle: a violet → cyan capsule with a glowing white knob.
fn toggle(ui: &mut egui::Ui, rect: Rect, id: &str, on: &mut bool, a: f32) {
    let r = ui.interact(rect, Id::new(id), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let t = ui.ctx().animate_bool_with_time(r.id.with("on"), *on, 0.35);
    // Springy knob: overshoot a little.
    let ease = t + (t * std::f32::consts::PI).sin() * 0.12;
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(13),
        alpha(Color32::from_white_alpha(255), 0.1 * a),
    );
    if t > 0.01 {
        glow(p, rect, 13.0, alpha(VIOLET, 0.55 * t * a), 14);
        gradient_capsule(p, rect, &[VIOLET, CYAN], 0.0, t * a);
    }
    let knob = pos2(rect.left() + 13.0 + 18.0 * ease, rect.center().y);
    glow(
        p,
        Rect::from_center_size(knob, vec2(20.0, 20.0)),
        10.0,
        alpha(Color32::WHITE, 0.5 * a),
        10,
    );
    p.circle_filled(knob, 10.0, alpha(Color32::WHITE, a));
}

fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

// ── The app ────────────────────────────────────────────────────────────────

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx_owned = root.ctx().clone();
        let ctx = &ctx_owned;
        ctx.request_repaint();
        // Pick up the installer thread's progress.
        let (pct, step, done, error, note) = {
            let g = self.progress.lock().unwrap();
            (g.pct, g.step, g.done, g.error.clone(), g.note.clone())
        };
        // The liquid flows toward the real progress: never faster than about a
        // full bar in 1.6 s, easing in as it gets close. Once the work is done it
        // fills to 100 %, rests there a moment, then the success screen shows.
        let now = ctx.input(|i| i.time);
        let dt = ((now - self.last_frame) as f32).clamp(0.0, 0.1);
        self.last_frame = now;
        if self.stage == Stage::Working {
            let target = if done { 100.0 } else { pct.min(99.0) };
            let gap = target - self.shown_pct;
            if gap > 0.0 {
                let ease = gap * (1.0 - (-dt * 4.0).exp());
                let step = ease.clamp((18.0 * dt).min(gap), 62.0 * dt);
                self.shown_pct = (self.shown_pct + step).min(target);
            }
            if done && self.shown_pct >= 99.95 {
                self.shown_pct = 100.0;
                let at = *self.full_at.get_or_insert(now);
                if now - at >= 0.6 {
                    self.go(ctx, Stage::Done);
                }
            }
        }
        if self.stage == Stage::Working && error.is_some() {
            self.go(ctx, Stage::Failed);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(root, |ui| {
                let screen = ui.max_rect();
                let time = ui.input(|i| i.time);
                let panel = Rect::from_center_size(screen.center(), vec2(PANEL[0], PANEL[1]));
                // Rise into view after each stage change.
                let p = (((time - self.stage_at) / 0.6) as f32).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - p).powi(3);
                let a = e;
                let dy = 14.0 * (1.0 - e);
                let x0 = panel.left() + 40.0;
                let body_top = panel.top() + 48.0;

                // The logo tile for this stage (drawn by the shader).
                let tile = match self.stage {
                    // The reader (license / privacy) uses the whole panel.
                    Stage::Setup if self.reading.is_some() => None,
                    Stage::Setup => Some((
                        Rect::from_min_size(pos2(x0, body_top + 34.0 + dy), vec2(76.0, 76.0)),
                        22.0,
                    )),
                    Stage::Done | Stage::Failed => Some((
                        Rect::from_center_size(
                            pos2(panel.center().x, body_top + 150.0 + dy),
                            vec2(120.0, 120.0),
                        ),
                        34.0,
                    )),
                    Stage::Working => None,
                };
                if let Some(neon) = &self.neon {
                    ui.painter().add(shader::callback(
                        neon.clone(),
                        screen,
                        shader::Frame {
                            panel,
                            radius: 26.0,
                            tile: tile.map(|(r, rad)| (r, rad, a)),
                            time: time as f32,
                        },
                    ));
                } else {
                    // No shader (very old graphics): plain glass.
                    ui.painter().rect_filled(
                        panel,
                        CornerRadius::same(26),
                        Color32::from_rgb(10, 10, 13),
                    );
                    ui.painter().rect_stroke(
                        panel,
                        CornerRadius::same(26),
                        Stroke::new(1.5_f32, VIOLET),
                        StrokeKind::Inside,
                    );
                    if let Some((r, rad)) = tile {
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(rad as u8),
                            Color32::from_rgb(10, 10, 13),
                        );
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(rad as u8),
                            Stroke::new(2.0_f32, VIOLET),
                            StrokeKind::Inside,
                        );
                    }
                }
                let painter = ui.painter().clone();

                // Title bar: drag to move, minimize, close.
                let bar = Rect::from_min_size(panel.min, vec2(panel.width(), 48.0));
                let drag = ui.interact(
                    bar.shrink2(vec2(90.0, 0.0)).translate(vec2(-45.0, 0.0)),
                    Id::new("bar"),
                    Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                painter.line_segment(
                    [
                        pos2(bar.left() + 1.0, bar.bottom()),
                        pos2(bar.right() - 1.0, bar.bottom()),
                    ],
                    Stroke::new(1.0_f32, Color32::from_white_alpha(15)),
                );
                let lx = bar.left() + 20.0;
                let lc = bar.center().y;
                // The small Beam L: its gradient flows like the big one's.
                let flow = [CYAN, VIOLET, PINK, CYAN];
                let path = [
                    pos2(lx, lc - 7.0),
                    pos2(lx, lc + 7.0),
                    pos2(lx + 9.5, lc + 7.0),
                ];
                glow(
                    &painter,
                    Rect::from_min_max(pos2(lx - 1.0, lc - 7.0), pos2(lx + 9.5, lc + 7.0)),
                    3.0,
                    alpha(VIOLET, 0.35),
                    8,
                );
                for w in path.windows(2) {
                    const N: usize = 10;
                    for k in 0..N {
                        let a0 = w[0] + (w[1] - w[0]) * (k as f32 / N as f32);
                        let a1 = w[0] + (w[1] - w[0]) * ((k + 1) as f32 / N as f32);
                        let mid = a0 + (a1 - a0) * 0.5;
                        let f = (((mid.x - lx + mid.y - (lc - 7.0)) / 28.0) - time as f32 / 3.0)
                            .rem_euclid(1.0)
                            * 3.0;
                        let i = (f.floor() as usize).min(2);
                        let c = lerp(flow[i], flow[i + 1], f - i as f32);
                        painter.line_segment([a0, a1], Stroke::new(2.6_f32, c));
                    }
                }
                painter.text(
                    pos2(lx + 20.0, lc),
                    Align2::LEFT_CENTER,
                    if self.uninstall {
                        "Uninstall Lumox"
                    } else {
                        "Lumox Setup"
                    },
                    FontId::new(13.0, semibold()),
                    Color32::from_rgb(212, 212, 216),
                );
                painter.text(
                    pos2(lx + 130.0, lc),
                    Align2::LEFT_CENTER,
                    format!("V{}", install::VERSION),
                    mono(10.0),
                    DIM,
                );
                for (k, glyph) in ["–", "×"].iter().enumerate() {
                    let b = Rect::from_min_size(
                        pos2(bar.right() - 92.0 + k as f32 * 44.0, bar.top() + 8.0),
                        vec2(40.0, 32.0),
                    );
                    let r = ui.interact(b, Id::new(("win", k)), Sense::click());
                    if r.hovered() {
                        let fill = if k == 1 {
                            Color32::from_rgba_unmultiplied(190, 24, 93, 200)
                        } else {
                            Color32::from_white_alpha(18)
                        };
                        painter.rect_filled(b, CornerRadius::same(10), fill);
                    }
                    painter.text(
                        b.center(),
                        Align2::CENTER_CENTER,
                        *glyph,
                        FontId::proportional(16.0),
                        MUTED,
                    );
                    if r.clicked() {
                        if k == 0 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        } else if self.stage != Stage::Working {
                            if self.uninstall && self.stage == Stage::Done {
                                install::remove_self(std::path::Path::new(&self.dir));
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }

                ui.scope(|ui| {
                    ui.set_opacity(a);
                    match self.stage {
                        Stage::Setup => self.setup(ui, panel, x0, body_top + dy, a),
                        Stage::Working => {
                            let shown = self.shown_pct;
                            self.working(ui, panel, body_top + dy, shown, step)
                        }
                        Stage::Done => self.done(ui, ctx, panel, body_top + dy, a, note.as_deref()),
                        Stage::Failed => self.failed(
                            ui,
                            ctx,
                            panel,
                            body_top + dy,
                            a,
                            error.as_deref().unwrap_or(""),
                        ),
                    }
                });
            });
    }
}

impl App {
    /// The license or the privacy policy, full size inside the panel.
    fn reader(&mut self, ui: &mut egui::Ui, panel: Rect, top: f32, a: f32) {
        let Some((title, text)) = self.reading else {
            return;
        };
        let painter = ui.painter().clone();
        let x0 = panel.left() + 40.0;
        let right = panel.right() - 40.0;
        painter.text(
            pos2(x0, top + 30.0),
            Align2::LEFT_CENTER,
            title,
            FontId::new(24.0, semibold()),
            BRIGHT,
        );
        let fy = panel.bottom() - 30.0 - 44.0;
        let body = Rect::from_min_max(pos2(x0, top + 60.0), pos2(right, fy - 16.0));
        painter.rect_filled(body, CornerRadius::same(16), Color32::from_black_alpha(85));
        painter.rect_stroke(
            body,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, Color32::from_white_alpha(24)),
            StrokeKind::Inside,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(body.shrink(16.0)), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("reader", title))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .font(FontId::proportional(12.5))
                                .color(Color32::from_rgb(212, 212, 216)),
                        )
                        .wrap(),
                    );
                });
        });
        let back = Rect::from_min_size(pos2(right - 120.0, fy), vec2(120.0, 44.0));
        if white_pill(ui, back, "reader_back", "Back", a)
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.reading = None;
        }
    }

    fn setup(&mut self, ui: &mut egui::Ui, panel: Rect, x0: f32, top: f32, a: f32) {
        if self.reading.is_some() {
            self.reader(ui, panel, top, a);
            return;
        }
        let painter = ui.painter().clone();
        let y0 = top + 34.0;
        let (title, sub) = if self.uninstall {
            (
                "Uninstall Lumox",
                "Removes Lumox, its shortcuts and its Windows registration.",
            )
        } else {
            (
                "Install Lumox",
                "A fast, private browser in neon liquid glass.",
            )
        };
        painter.text(
            pos2(x0 + 98.0, y0 + 24.0),
            Align2::LEFT_CENTER,
            title,
            FontId::new(30.0, semibold()),
            BRIGHT,
        );
        painter.text(
            pos2(x0 + 98.0, y0 + 56.0),
            Align2::LEFT_CENTER,
            sub,
            FontId::proportional(14.0),
            MUTED,
        );
        let right = panel.right() - 40.0;

        let mut y = y0 + 100.0;
        if !self.uninstall {
            painter.text(
                pos2(x0, y + 6.0),
                Align2::LEFT_CENTER,
                "INSTALL TO",
                mono(11.0),
                DIM,
            );
            let field = Rect::from_min_max(pos2(x0, y + 20.0), pos2(right - 120.0, y + 62.0));
            painter.rect_filled(field, CornerRadius::same(14), Color32::from_black_alpha(85));
            painter.rect_stroke(
                field,
                CornerRadius::same(14),
                Stroke::new(1.0_f32, Color32::from_white_alpha(31)),
                StrokeKind::Inside,
            );
            ui.put(
                field.shrink2(vec2(14.0, 11.0)),
                egui::TextEdit::singleline(&mut self.dir)
                    .frame(egui::Frame::NONE)
                    .font(mono(13.0))
                    .text_color(Color32::from_rgb(228, 228, 231)),
            );
            let change = Rect::from_min_max(pos2(right - 108.0, y + 20.0), pos2(right, y + 62.0));
            if ghost_pill(ui, change, "change", "Change…", a) {
                if let Some(d) = rfd::FileDialog::new()
                    .set_title("Install Lumox to")
                    .pick_folder()
                {
                    self.dir = d.join("Lumox").to_string_lossy().to_string();
                }
            }
            y += 86.0;
        }

        // Options card.
        let rows: Vec<(&str, &str, u8)> = if self.uninstall {
            vec![(
                "Also remove my data",
                "Bookmarks, passwords, history and settings",
                3,
            )]
        } else {
            vec![
                ("Desktop shortcut", "Put Lumox on your desktop", 0),
                (
                    "Make Lumox my default browser",
                    "Windows asks you to confirm when setup finishes",
                    1,
                ),
                (
                    "Launch Lumox when setup finishes",
                    "Starts with the first-run welcome",
                    2,
                ),
            ]
        };
        let card = Rect::from_min_size(pos2(x0, y), vec2(right - x0, rows.len() as f32 * 62.0));
        painter.rect_filled(card, CornerRadius::same(18), Color32::from_white_alpha(5));
        painter.rect_stroke(
            card,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, Color32::from_white_alpha(18)),
            StrokeKind::Inside,
        );
        let n = rows.len();
        for (k, (name, desc, which)) in rows.into_iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(card.left(), card.top() + k as f32 * 62.0),
                vec2(card.width(), 62.0),
            );
            if k + 1 < n {
                painter.line_segment(
                    [
                        pos2(row.left() + 1.0, row.bottom()),
                        pos2(row.right() - 1.0, row.bottom()),
                    ],
                    Stroke::new(1.0_f32, Color32::from_white_alpha(13)),
                );
            }
            painter.text(
                pos2(row.left() + 18.0, row.top() + 22.0),
                Align2::LEFT_CENTER,
                name,
                FontId::new(14.0, semibold()),
                TEXT,
            );
            painter.text(
                pos2(row.left() + 18.0, row.top() + 42.0),
                Align2::LEFT_CENTER,
                desc,
                FontId::proportional(12.0),
                DIM,
            );
            let t = Rect::from_min_size(
                pos2(row.right() - 62.0, row.center().y - 13.0),
                vec2(44.0, 26.0),
            );
            let flag = match which {
                0 => &mut self.desktop,
                1 => &mut self.default_browser,
                2 => &mut self.launch,
                _ => &mut self.remove_data,
            };
            toggle(ui, t, &format!("opt{which}"), flag, a);
        }

        // Footer.
        let fy = panel.bottom() - 30.0 - 44.0;
        if !self.uninstall {
            // "By installing, you accept the License · read the Privacy policy"
            let font = FontId::proportional(12.0);
            let grey = Color32::from_rgb(113, 113, 122);
            let link = Color32::from_rgb(196, 181, 253);
            let mut x = x0;
            let y = fy + 12.0;
            let parts: [(&str, Option<(&'static str, &'static str)>); 4] = [
                ("By installing, you accept the ", None),
                ("License", Some(("License", LICENSE_TEXT))),
                (" · ", None),
                ("Privacy policy", Some(("Privacy policy", PRIVACY_TEXT))),
            ];
            for (k, (label, doc)) in parts.into_iter().enumerate() {
                let galley = painter.layout_no_wrap(
                    label.to_string(),
                    font.clone(),
                    if doc.is_some() { link } else { grey },
                );
                let r = Rect::from_min_size(pos2(x, y - galley.size().y / 2.0), galley.size());
                if let Some(doc) = doc {
                    let resp = ui.interact(r, Id::new(("legal", k)), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.line_segment(
                            [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                            Stroke::new(1.0_f32, link),
                        );
                    }
                    if resp.clicked() {
                        self.reading = Some(doc);
                    }
                }
                x = r.right();
                painter.galley(r.min, galley, grey);
            }
            painter.text(
                pos2(x0, fy + 32.0),
                Align2::LEFT_CENTER,
                "Windows 10 or 11 (64-bit) · about 200 MB",
                font,
                grey,
            );
        }
        let go = Rect::from_min_size(pos2(right - 120.0, fy), vec2(120.0, 44.0));
        let cancel = Rect::from_min_size(pos2(go.left() - 112.0, fy), vec2(100.0, 44.0));
        if ghost_pill(ui, cancel, "cancel", "Cancel", a) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if white_pill(
            ui,
            go,
            "go",
            if self.uninstall {
                "Uninstall"
            } else {
                "Install"
            },
            a,
        ) {
            let ctx = ui.ctx().clone();
            self.start(&ctx);
        }
    }

    fn working(&mut self, ui: &mut egui::Ui, panel: Rect, top: f32, pct: f32, step: usize) {
        let painter = ui.painter().clone();
        let x0 = panel.left() + 56.0;
        let right = panel.right() - 56.0;
        let vc = self.progress.lock().ok().and_then(|g| g.vc.clone());
        let vc_name = match vc.as_deref() {
            Some("present") => "Visual C++ runtime · already installed",
            Some("installed") => "Visual C++ runtime · installed",
            Some("failed") => "Visual C++ runtime · not installed",
            _ => "Visual C++ runtime",
        };
        let names: [&str; 4] = if self.uninstall {
            [
                "Closing Lumox",
                "Shortcuts",
                "Windows registration",
                "Files",
            ]
        } else {
            [
                "Copying Lumox",
                vc_name,
                "Shortcuts",
                "Registering with Windows",
            ]
        };
        // `pct` is already the smoothly flowing value (see `update`).
        let shown = pct;
        let y = top + 120.0;
        painter.text(
            pos2(x0, y),
            Align2::LEFT_CENTER,
            if self.uninstall {
                "UNINSTALLING"
            } else {
                "INSTALLING"
            },
            mono(11.0),
            DIM,
        );
        let label = if pct >= 100.0 {
            "Finishing up".to_string()
        } else {
            format!("{}…", names[step.min(3)])
        };
        painter.text(
            pos2(x0, y + 34.0),
            Align2::LEFT_CENTER,
            label,
            FontId::new(26.0, semibold()),
            BRIGHT,
        );
        let num = painter.layout_no_wrap(format!("{}", shown.round() as i32), mono(40.0), BRIGHT);
        let pct_w = painter.layout_no_wrap("%".into(), mono(20.0), DIM).size().x;
        painter.galley(
            pos2(right - pct_w - num.size().x - 2.0, y + 8.0),
            num.clone(),
            BRIGHT,
        );
        painter.text(
            pos2(right, y + 40.0),
            Align2::RIGHT_BOTTOM,
            "%",
            mono(20.0),
            DIM,
        );

        let track = Rect::from_min_size(pos2(x0, y + 72.0), vec2(right - x0, 18.0));
        let t = ui.input(|i| i.time) as f32;
        liquid_bar(&painter, track, shown, t);

        // Steps, 2 × 2.
        let gw = (right - x0 - 12.0) / 2.0;
        for (k, name) in names.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    x0 + (k % 2) as f32 * (gw + 12.0),
                    track.bottom() + 30.0 + (k / 2) as f32 * 56.0,
                ),
                vec2(gw, 44.0),
            );
            let finished = k < step || pct >= 100.0;
            let now = k == step && pct < 100.0;
            let (border, bg) = if now {
                (
                    Color32::from_rgba_unmultiplied(139, 92, 246, 102),
                    Color32::from_rgba_unmultiplied(139, 92, 246, 20),
                )
            } else {
                (Color32::from_white_alpha(18), Color32::from_white_alpha(5))
            };
            painter.rect_filled(r, CornerRadius::same(14), bg);
            painter.rect_stroke(
                r,
                CornerRadius::same(14),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
            let dot = pos2(r.left() + 21.0, r.center().y);
            let (dc, gc) = if finished {
                (GREEN, Some(GREEN))
            } else if now {
                (Color32::from_rgb(167, 139, 250), Some(VIOLET))
            } else {
                (Color32::from_white_alpha(38), None)
            };
            if let Some(g) = gc {
                glow(
                    &painter,
                    Rect::from_center_size(dot, vec2(10.0, 10.0)),
                    5.0,
                    alpha(g, 0.9),
                    12,
                );
            }
            painter.circle_filled(dot, 5.0, dc);
            painter.text(
                pos2(r.left() + 38.0, r.center().y),
                Align2::LEFT_CENTER,
                *name,
                FontId::proportional(13.0),
                if finished || now {
                    Color32::from_rgb(228, 228, 231)
                } else {
                    Color32::from_rgb(113, 113, 122)
                },
            );
        }
    }

    fn done(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        panel: Rect,
        top: f32,
        a: f32,
        note: Option<&str>,
    ) {
        let painter = ui.painter().clone();
        let c = panel.center().x;
        let y = top + 240.0;
        let title = if self.uninstall {
            "Lumox was removed"
        } else {
            "Lumox is ready"
        };
        painter.text(
            pos2(c, y),
            Align2::CENTER_CENTER,
            title,
            FontId::new(34.0, semibold()),
            BRIGHT,
        );
        let sub = if self.uninstall {
            "Thanks for trying it. You can install it again any time."
        } else {
            "Find it in the Start menu and on your desktop. Your first launch walks you through importing bookmarks and picking a look."
        };
        let galley = painter.layout(sub.into(), FontId::proportional(14.0), MUTED, 430.0);
        let gy = y + 30.0;
        painter.galley(pos2(c - galley.size().x / 2.0, gy), galley.clone(), MUTED);
        if let Some(note) = note {
            let ng = painter.layout(
                note.into(),
                FontId::proportional(12.0),
                Color32::from_rgb(251, 191, 36),
                520.0,
            );
            painter.galley(
                pos2(c - ng.size().x / 2.0, gy + galley.size().y + 12.0),
                ng,
                Color32::from_rgb(251, 191, 36),
            );
        }
        let by = panel.bottom() - 30.0 - 44.0;
        if self.uninstall {
            let close = Rect::from_center_size(pos2(c, by + 22.0), vec2(120.0, 44.0));
            if white_pill(ui, close, "close", "Close", a) {
                install::remove_self(std::path::Path::new(&self.dir));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let launch = Rect::from_min_size(pos2(c + 6.0, by), vec2(150.0, 44.0));
        let close = Rect::from_min_size(pos2(c - 6.0 - 110.0, by), vec2(110.0, 44.0));
        if ghost_pill(ui, close, "close", "Close", a) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if white_pill(ui, launch, "launch", "Launch Lumox", a) {
            let mut opts = self.options();
            opts.launch = true;
            opts.default_browser = false;
            install::finish(&opts);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // On arrival: open Windows' default-apps page and/or start Lumox, once.
        if !self.finished {
            self.finished = true;
            install::finish(&self.options());
        }
        // Lumox was started for the user: setup's job is done, so close after
        // a moment on the success screen (stay open if there's a warning).
        if self.launch && note.is_none() {
            let shown = ctx.input(|i| i.time) - self.stage_at;
            if shown >= 1.5 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(1.5 - shown));
            }
        }
    }

    fn failed(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        panel: Rect,
        top: f32,
        a: f32,
        error: &str,
    ) {
        let painter = ui.painter().clone();
        let c = panel.center().x;
        let y = top + 240.0;
        painter.text(
            pos2(c, y),
            Align2::CENTER_CENTER,
            "Setup couldn't finish",
            FontId::new(30.0, semibold()),
            BRIGHT,
        );
        let g = painter.layout(
            error.into(),
            FontId::proportional(14.0),
            Color32::from_rgb(251, 113, 133),
            520.0,
        );
        painter.galley(
            pos2(c - g.size().x / 2.0, y + 30.0),
            g,
            Color32::from_rgb(251, 113, 133),
        );
        let by = panel.bottom() - 30.0 - 44.0;
        let retry = Rect::from_min_size(pos2(c + 6.0, by), vec2(120.0, 44.0));
        let close = Rect::from_min_size(pos2(c - 6.0 - 110.0, by), vec2(110.0, 44.0));
        if ghost_pill(ui, close, "close", "Close", a) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if white_pill(ui, retry, "retry", "Try again", a) {
            self.go(ctx, Stage::Setup);
        }
    }
}
