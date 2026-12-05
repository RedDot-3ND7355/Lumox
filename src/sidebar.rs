//! The Lumox liquid sidebar, built from the Sidebar mockup:
//!
//! * a breathing neon line on the left edge (always there; brighter while the
//!   rail is hidden) that reveals the rail on hover;
//! * a 70 px glass rail that springs in from the left, with the panel icons
//!   (Control, Cleaner, Tab freezer, Shields) and a gooey highlight that flows
//!   between them, then the shortcuts (Downloads, Passwords, History,
//!   Bookmarks), the pinned extensions, the "+" pin manager and the push-pin;
//! * a 380 px glass panel with a travelling beam rim that slides in beside it.

use std::f32::consts::{PI, TAU};

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};

use crate::pages::PageKind;
use crate::settings::{Settings, Stats};
use crate::ui::{
    draw_beam, draw_checkbox, gradient_capsule, motion_scale, semibold, truncate, with_alpha,
    Command, TabInfo, TEXT,
};

/// Space the rail takes when pinned: 14 margin + 70 rail + 14 gap.
pub const RAIL_WIDTH: f32 = 98.0;
/// The invisible strip on the left edge that reveals the rail. It never takes
/// clicks from the page, and the rail only comes out after the pointer rests
/// there for `EDGE_DWELL` seconds (so passing over it, or using the page's
/// own left edge, doesn't pop it open).
const EDGE_WIDTH: f32 = 6.0;
const EDGE_DWELL: f64 = 0.3;
const RAIL_W: f32 = 70.0;
const PANEL_W: f32 = 380.0;
const ICON: f32 = 46.0;
const GAP: f32 = 8.0;

const LABEL: Color32 = Color32::from_rgba_premultiplied(153, 153, 153, 153);
const DIM: Color32 = Color32::from_rgb(161, 161, 170);
const BLOB: Color32 = Color32::from_rgb(42, 31, 77);
const LILAC: Color32 = Color32::from_rgb(196, 181, 253);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Control,
    Cleaner,
    Freezer,
    Shields,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Open {
    Panel(Panel),
    /// A pinned built-in extension's quick panel.
    Ext(usize),
    PinManager,
}

const PANELS: [(Panel, &str, Color32); 4] = [
    (Panel::Control, "Control", Color32::from_rgb(34, 211, 238)),
    (Panel::Cleaner, "Cleaner", Color32::from_rgb(232, 121, 249)),
    (
        Panel::Freezer,
        "Tab freezer",
        Color32::from_rgb(125, 211, 252),
    ),
    (Panel::Shields, "Shields", Color32::from_rgb(52, 211, 153)),
];

/// The overlays the rail's shortcuts open.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shortcut {
    Downloads,
    Passwords,
    History,
    Bookmarks,
}

const SHORTCUTS: [(Shortcut, &str); 4] = [
    (Shortcut::Downloads, "Downloads (Ctrl+J)"),
    (Shortcut::Passwords, "Passwords"),
    (Shortcut::History, "History (Ctrl+H)"),
    (Shortcut::Bookmarks, "Bookmarks (Ctrl+Shift+O)"),
];

/// Built-in extensions that can be pinned: key, name, letter, colour, what it does.
pub const EXTENSIONS: [(&str, &str, &str, Color32, &str); 9] = [
    (
        "ads",
        "Ad and tracker blocker",
        "A",
        Color32::from_rgb(52, 211, 153),
        "EasyList and EasyPrivacy filters, applied before the page loads.",
    ),
    (
        "miner",
        "Crypto-mining protection",
        "C",
        Color32::from_rgb(251, 191, 36),
        "Blocks scripts that use your CPU to mine cryptocurrency.",
    ),
    (
        "popups",
        "Pop-up blocker",
        "P",
        Color32::from_rgb(245, 158, 11),
        "Stops pop-ups, pop-unders and redirect tabs.",
    ),
    (
        "smooth",
        "Smooth scroll",
        "S",
        Color32::from_rgb(34, 211, 238),
        "Eased mouse-wheel scrolling on every page.",
    ),
    (
        "neon",
        "Neon controls",
        "N",
        Color32::from_rgb(232, 121, 249),
        "Gives unstyled pages the liquid-glass controls.",
    ),
    (
        "dark",
        "Dark mode",
        "D",
        Color32::from_rgb(167, 139, 250),
        "A dark palette for every light site; leaves dark sites alone.",
    ),
    (
        "zap",
        "Element zapper",
        "Z",
        Color32::from_rgb(244, 63, 94),
        "Point at anything on a page to hide it there for good.",
    ),
    (
        "scripts",
        "User scripts",
        "U",
        Color32::from_rgb(96, 165, 250),
        "Your own scripts on the sites you choose (Greasemonkey style).",
    ),
    (
        "picker",
        "Colour picker",
        "E",
        Color32::from_rgb(244, 114, 182),
        "A neon eyedropper: pick any colour on a page, copy HEX, RGB or HSL.",
    ),
];

pub(crate) fn ext_enabled<'a>(settings: &'a mut Settings, key: &str) -> &'a mut bool {
    match key {
        "ads" => &mut settings.block_ads,
        "miner" => &mut settings.block_miners,
        "popups" => &mut settings.block_popups,
        "smooth" => &mut settings.smooth_scroll,
        "dark" => &mut settings.dark_mode,
        "zap" => &mut settings.zapper,
        "scripts" => &mut settings.user_scripts_on,
        "picker" => &mut settings.color_picker,
        "cookies" => &mut settings.block_cookie_banners,
        "links" => &mut settings.clean_links,
        _ => &mut settings.neon_controls,
    }
}

pub struct Sidebar {
    open: Option<Open>,
    /// Bumped on every panel change, to restart the slide-in.
    opened_at: f64,
    /// Screen areas the sidebar covered last frame (logical px), for input routing.
    covered: Vec<Rect>,
    /// When the pointer arrived at the left edge (None: not there).
    edge_since: Option<f64>,
    // Cleaner choices.
    clean: [bool; 5],
    cleaned_at: Option<f64>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            open: None,
            opened_at: 0.0,
            covered: Vec::new(),
            edge_since: None,
            clean: [true, false, false, false, false],
            cleaned_at: None,
        }
    }
}

impl Sidebar {
    /// Is the pointer (logical px) over any part of the sidebar?
    pub fn covers(&self, pos: Pos2) -> bool {
        self.covered.iter().any(|r| r.contains(pos))
    }

    pub fn close_panel(&mut self) {
        self.open = None;
    }

    pub fn open_panel(&mut self, panel: Panel) {
        self.open = Some(Open::Panel(panel));
        self.opened_at = f64::NEG_INFINITY;
    }

    fn set_open(&mut self, open: Option<Open>, time: f64) {
        if open != self.open {
            self.open = open;
            self.opened_at = time;
        }
    }

    /// Draw the sidebar. `area` is the region below the toolbar, in logical px.
    /// `current` is the overlay that's showing (so its shortcut lights up and
    /// toggles it closed). Returns how much width the page should give up.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        settings: &mut Settings,
        stats: &Stats,
        tabs: &[TabInfo],
        active: usize,
        current: Option<Shortcut>,
        commands: &mut Vec<Command>,
    ) -> f32 {
        let now = ctx.input(|i| i.time);
        let time = now as f32;
        let pointer = ctx.pointer_hover_pos();
        let motion = motion_scale();

        // ── Open / auto-hide ────────────────────────────────────────────────
        let edge = Rect::from_min_size(area.min, vec2(EDGE_WIDTH, area.height()));
        let at_edge = pointer.is_some_and(|p| edge.contains(p));
        if at_edge {
            let since = *self.edge_since.get_or_insert(now);
            if now - since < EDGE_DWELL {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    EDGE_DWELL - (now - since),
                ));
            }
        } else {
            self.edge_since = None;
        }
        let dwelled = self.edge_since.is_some_and(|t| now - t >= EDGE_DWELL);
        let hovering = dwelled || pointer.is_some_and(|p| self.covers(p));
        let open = settings.sidebar_pinned || self.open.is_some() || hovering;
        // translateX(-110 → 0) over .7 s with cubic-bezier(.34,1.35,.5,1).
        let linear =
            ctx.animate_bool_with_time(Id::new("lumox_rail_open"), open, 0.7 * motion.max(0.01));
        let slide = spring(linear);
        let fade =
            ctx.animate_bool_with_time(Id::new("lumox_rail_fade"), open, 0.4 * motion.max(0.01));

        self.covered.clear();

        // ── The breathing edge line (always visible; dim while open) ────────
        {
            let painter =
                ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::new("lumox_edge")));
            let opacity = 1.0 - 0.65 * fade;
            let t = time * motion;
            let breathe = 0.5 + 0.5 * (t * TAU / 3.0).sin(); // 0..1
            let scale = 0.85 + 0.15 * breathe;
            let alpha = (0.5 + 0.5 * breathe) * opacity;
            let full_h = area.height() * 0.4;
            let h = full_h * scale;
            let top = area.center().y - h / 2.0;
            let x = area.left() + 4.5;
            let colors = [
                Color32::from_rgb(34, 211, 238),
                Color32::from_rgb(139, 92, 246),
                Color32::from_rgb(236, 72, 153),
                Color32::from_rgb(34, 211, 238),
            ];
            let flow = (t / 4.0).fract();
            // box-shadow: 0 0 12px #8b5cf6, 0 0 26px #22d3ee88 — soft blurred
            // glows that follow the 3 px line.
            let line = Rect::from_min_max(pos2(x - 1.5, top), pos2(x + 1.5, top + h));
            for (blur, c, a) in [(26u8, colors[0], 0.45_f32), (12u8, colors[1], 0.85)] {
                let glow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur,
                    spread: 0,
                    color: with_alpha(c, (255.0 * a * alpha) as u8),
                };
                painter.add(glow.as_shape(line, 2u8));
            }
            let steps = 48;
            for k in 0..steps {
                let y0 = top + h * k as f32 / steps as f32;
                let y1 = top + h * (k + 1) as f32 / steps as f32;
                let f = (k as f32 / steps as f32 * 0.5 + flow).fract();
                let c = crate::ui::gradient_at(&colors, f);
                painter.line_segment(
                    [pos2(x, y0), pos2(x, y1)],
                    Stroke::new(3.0_f32, with_alpha(c, (255.0 * alpha) as u8)),
                );
            }
            // Rounded ends (border-radius: 99px).
            for (y, f) in [(top, flow), (top + h, (0.5 + flow).fract())] {
                let c = crate::ui::gradient_at(&colors, f);
                painter.circle_filled(pos2(x, y), 1.5, with_alpha(c, (255.0 * alpha) as u8));
            }
        }

        // The page slides aside smoothly when the sidebar is pinned or unpinned.
        let push = ctx.animate_bool_with_time(
            Id::new("lumox_rail_push"),
            settings.sidebar_pinned,
            0.55 * motion.max(0.01),
        );
        let reserved = RAIL_WIDTH * spring(push).max(0.0);
        if push > 0.0 && push < 1.0 {
            ctx.request_repaint();
        }

        if fade <= 0.01 && linear <= 0.01 {
            return reserved;
        }

        // ── Icon rail ───────────────────────────────────────────────────────
        let rail = Rect::from_min_size(
            pos2(
                area.left() + 14.0 - 110.0 * (1.0 - slide),
                area.top() + 16.0,
            ),
            vec2(RAIL_W, area.height() - 32.0),
        );
        // Only a rail that's (mostly) out takes the pointer from the page.
        if fade > 0.5 {
            self.covered.push(rail.expand(4.0));
        }
        let current_open = self.open;

        egui::Area::new(Id::new("lumox_rail"))
            .order(Order::Foreground)
            .fixed_pos(rail.min)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                let (rect, _) = ui.allocate_exact_size(rail.size(), Sense::hover());
                let painter = ui.painter().clone();
                glass(
                    &painter,
                    rect,
                    24.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                );
                let cx = rect.center().x;
                // Everything above the push-pin scrolls when the window is too
                // short for it (panels, shortcuts, pinned extensions, "+"); the
                // push-pin always stays visible.
                let region = Rect::from_min_max(
                    pos2(rect.left(), rect.top() + 4.0),
                    pos2(rect.right(), rect.bottom() - 14.0 - ICON - 10.0),
                );
                let sid = Id::new("lumox_rail_scroll");
                let content_h: f32 = ctx.data(|d| d.get_temp(sid.with("h"))).unwrap_or(0.0);
                let max_off = (content_h - region.height()).max(0.0);
                let mut off: f32 = ctx.data(|d| d.get_temp(sid)).unwrap_or(0.0);
                if ctx
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|p| region.contains(p))
                {
                    off -= ctx.input(|i| i.smooth_scroll_delta.y);
                }
                let off = off.clamp(0.0, max_off);
                ctx.data_mut(|d| d.insert_temp(sid, off));
                let full_painter = painter.clone();
                let painter = painter.with_clip_rect(region);
                if max_off > 0.0 {
                    // Slim neon indicator of where the rail is scrolled to.
                    let track = region.shrink2(vec2(0.0, 10.0));
                    let h = (region.height() / content_h * track.height()).max(18.0);
                    let ty = track.top() + off / max_off * (track.height() - h);
                    let bar = Rect::from_min_size(pos2(rect.right() - 5.0, ty), vec2(2.5, h));
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 8,
                        spread: 0,
                        color: with_alpha(LILAC, 120),
                    };
                    full_painter.add(g.as_shape(bar, 2u8));
                    full_painter.rect_filled(bar, CornerRadius::same(2), LILAC);
                }
                let start = rect.top() + 14.0 - off;
                let mut y = start;

                // Gooey highlight behind the selected panel icon: a fast 46 px
                // blob and a slow 32 px one, joined like the mockup's goo filter.
                let selected = match current_open {
                    Some(Open::Panel(p)) => PANELS.iter().position(|(q, _, _)| *q == p),
                    _ => None,
                };
                let target = selected.unwrap_or(0) as f32 * (ICON + GAP);
                let fast = ctx.animate_value_with_time(
                    Id::new("lumox_blob_fast"),
                    target,
                    0.45 * motion.max(0.01),
                );
                let slow = ctx.animate_value_with_time(
                    Id::new("lumox_blob_slow"),
                    target,
                    0.95 * motion.max(0.01),
                );
                let blob_on =
                    ctx.animate_bool_with_time(Id::new("lumox_blob_on"), selected.is_some(), 0.3);
                if blob_on > 0.01 {
                    let c = with_alpha(BLOB, (255.0 * blob_on) as u8);
                    let big =
                        Rect::from_min_size(pos2(cx - ICON / 2.0, y + fast), Vec2::splat(ICON));
                    let small =
                        Rect::from_center_size(pos2(cx, y + slow + ICON / 2.0), Vec2::splat(32.0));
                    let bridge = Rect::from_min_max(
                        pos2(cx - 12.0, big.center().y.min(small.center().y)),
                        pos2(cx + 12.0, big.center().y.max(small.center().y)),
                    );
                    painter.rect_filled(bridge, CornerRadius::same(10), c);
                    painter.rect_filled(small, CornerRadius::same(12), c);
                    painter.rect_filled(big, CornerRadius::same(15), c);
                }

                for (i, (panel, name, color)) in PANELS.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(cx - ICON / 2.0, y), Vec2::splat(ICON));
                    let response = ui
                        .interact(
                            r.intersect(region),
                            Id::new(("lumox_rail_icon", i)),
                            Sense::click(),
                        )
                        .on_hover_text(*name);
                    let on = selected == Some(i);
                    let grow = hover_grow(ui, response.id, response.hovered());
                    let stroke_color = if on { *color } else { DIM };
                    if on {
                        // drop-shadow(0 0 6px c) drop-shadow(0 0 14px c): a soft halo
                        // around the glyph plus a faint wide copy of its strokes.
                        let halo = Rect::from_center_size(r.center(), Vec2::splat(18.0));
                        for (blur, a) in [(14u8, 80u8), (6u8, 60u8)] {
                            let g = egui::epaint::Shadow {
                                offset: [0, 0],
                                blur,
                                spread: 0,
                                color: with_alpha(*color, a),
                            };
                            painter.add(g.as_shape(halo, 9u8));
                        }
                        panel_icon(
                            &painter,
                            *panel,
                            r.center(),
                            22.0 * grow,
                            Stroke::new(3.5_f32, with_alpha(*color, 45)),
                        );
                    }
                    panel_icon(
                        &painter,
                        *panel,
                        r.center(),
                        22.0 * grow,
                        Stroke::new(1.9_f32, stroke_color),
                    );
                    if response.clicked() {
                        let next = if on { None } else { Some(Open::Panel(*panel)) };
                        self.set_open(next, now);
                    }
                    y += ICON + GAP;
                }

                divider(&painter, cx, &mut y);

                for (shortcut, name) in SHORTCUTS {
                    let r = Rect::from_min_size(pos2(cx - ICON / 2.0, y), Vec2::splat(ICON));
                    let response = ui
                        .interact(
                            r.intersect(region),
                            Id::new(("lumox_rail_shortcut", name)),
                            Sense::click(),
                        )
                        .on_hover_text(name);
                    let on = current == Some(shortcut);
                    let grow = hover_grow(ui, response.id, response.hovered());
                    if on {
                        painter.rect_filled(r, CornerRadius::same(15), BLOB);
                    }
                    let color = if on {
                        LILAC
                    } else if response.hovered() {
                        TEXT
                    } else {
                        DIM
                    };
                    if on {
                        shortcut_icon(
                            &painter,
                            shortcut,
                            r.center(),
                            20.0 * grow,
                            Stroke::new(6.0_f32, with_alpha(Color32::from_rgb(139, 92, 246), 60)),
                        );
                    }
                    shortcut_icon(
                        &painter,
                        shortcut,
                        r.center(),
                        20.0 * grow,
                        Stroke::new(1.9_f32, color),
                    );
                    if shortcut == Shortcut::Downloads && stats.active_downloads > 0 {
                        let dot = pos2(r.right() - 11.0, r.top() + 11.0);
                        painter.circle_filled(
                            dot,
                            6.0,
                            with_alpha(Color32::from_rgb(34, 211, 238), 60),
                        );
                        painter.circle_filled(dot, 3.5, Color32::from_rgb(34, 211, 238));
                    }
                    if response.clicked() {
                        // Shortcuts replace whatever was open; clicking the open one closes it.
                        self.set_open(None, now);
                        commands.push(if on {
                            Command::CloseOverlays
                        } else {
                            match shortcut {
                                Shortcut::Downloads => Command::OpenPage(PageKind::Downloads),
                                Shortcut::Passwords => Command::OpenPasswords,
                                Shortcut::History => Command::OpenHistory,
                                Shortcut::Bookmarks => Command::OpenPage(PageKind::Bookmarks),
                            }
                        });
                    }
                    y += ICON + GAP;
                }

                divider(&painter, cx, &mut y);

                // Pinned extensions: glowing letter tiles.
                for (k, (key, name, letter, color, _)) in EXTENSIONS.iter().enumerate() {
                    if !settings.pinned_ext.iter().any(|p| p == key) {
                        continue;
                    }
                    let r = Rect::from_min_size(pos2(cx - ICON / 2.0, y), Vec2::splat(ICON));
                    let response = ui
                        .interact(
                            r.intersect(region),
                            Id::new(("lumox_rail_ext", k)),
                            Sense::click(),
                        )
                        .on_hover_text(*name);
                    let on = current_open == Some(Open::Ext(k));
                    let grow = hover_grow(ui, response.id, response.hovered());
                    if on {
                        // box-shadow: 0 0 0 1.5px c, 0 0 18px c88; background c1f.
                        let g = egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 18,
                            spread: 0,
                            color: with_alpha(*color, 136),
                        };
                        painter.add(g.as_shape(r, 15u8));
                        painter.rect_filled(r, CornerRadius::same(15), with_alpha(*color, 31));
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(15),
                            Stroke::new(1.5_f32, *color),
                            StrokeKind::Outside,
                        );
                    }
                    let tile = Rect::from_center_size(r.center(), Vec2::splat(26.0 * grow));
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 14,
                        spread: 0,
                        color: with_alpha(*color, 136),
                    };
                    painter.add(g.as_shape(tile, 8u8));
                    let enabled = *ext_enabled(settings, key);
                    painter.rect_filled(
                        tile,
                        CornerRadius::same(8),
                        if enabled {
                            *color
                        } else {
                            with_alpha(*color, 110)
                        },
                    );
                    painter.text(
                        tile.center(),
                        Align2::CENTER_CENTER,
                        *letter,
                        FontId::new(12.0, semibold()),
                        Color32::BLACK,
                    );
                    if response.clicked() {
                        let next = if on { None } else { Some(Open::Ext(k)) };
                        self.set_open(next, now);
                    }
                    y += ICON + GAP;
                }

                // "+" pin manager: dashed 40 px tile.
                let r = Rect::from_center_size(pos2(cx, y + 20.0), Vec2::splat(40.0));
                let response = ui
                    .interact(
                        r.intersect(region),
                        Id::new("lumox_rail_pins"),
                        Sense::click(),
                    )
                    .on_hover_text("Pin extensions");
                let on = current_open == Some(Open::PinManager);
                let grow = hover_grow(ui, response.id, response.hovered());
                let r = Rect::from_center_size(r.center(), r.size() * grow);
                dashed_rect(
                    &painter,
                    r,
                    13.0,
                    if on {
                        LILAC
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 64)
                    },
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "+",
                    FontId::proportional(20.0),
                    LILAC,
                );
                if response.clicked() {
                    let next = if on { None } else { Some(Open::PinManager) };
                    self.set_open(next, now);
                }
                // How tall the scrolling part was (for next frame's scrolling).
                let measured = (y + 50.0) - (start - 10.0);
                ctx.data_mut(|d| d.insert_temp(sid.with("h"), measured));

                let painter = full_painter;
                // Push-pin at the bottom: keep the sidebar open.
                let r = Rect::from_center_size(
                    pos2(cx, rect.bottom() - 14.0 - ICON / 2.0),
                    Vec2::splat(ICON),
                );
                let response = ui
                    .interact(r, Id::new("lumox_pin"), Sense::click())
                    .on_hover_text(if settings.sidebar_pinned {
                        "Auto-hide sidebar"
                    } else {
                        "Keep sidebar open"
                    });
                let grow = hover_grow(ui, response.id, response.hovered());
                let pinned = settings.sidebar_pinned;
                let color = if pinned {
                    LILAC
                } else {
                    Color32::from_rgb(113, 113, 122)
                };
                if pinned {
                    pin_icon(
                        &painter,
                        r.center(),
                        19.0 * grow,
                        Stroke::new(6.0_f32, with_alpha(Color32::from_rgb(139, 92, 246), 70)),
                    );
                }
                pin_icon(
                    &painter,
                    r.center(),
                    19.0 * grow,
                    Stroke::new(1.9_f32, color),
                );
                if response.clicked() {
                    settings.sidebar_pinned = !settings.sidebar_pinned;
                }
            });

        // ── Panel ───────────────────────────────────────────────────────────
        if let Some(open) = self.open {
            let panel_rect = Rect::from_min_size(
                pos2(rail.left() + 84.0, rail.top()),
                vec2(PANEL_W, rail.height()),
            );
            self.covered.push(panel_rect.expand(6.0));
            // inA: from translateX(-24px) scale(.97), blurred and transparent, over .6 s.
            let p = (((now - self.opened_at) as f32) / (0.6 * motion.max(0.01))).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - p).powi(3);
            let scale = 0.97 + 0.03 * e;
            let shown = Rect::from_center_size(
                panel_rect.center() - vec2(24.0 * (1.0 - e), 0.0),
                panel_rect.size() * scale,
            );
            if p < 1.0 {
                ctx.request_repaint();
            }
            egui::Area::new(Id::new("lumox_panel_area"))
                .order(Order::Foreground)
                .fixed_pos(shown.min)
                .show(ctx, |ui| {
                    ui.set_opacity(e.max(0.05) * fade);
                    let (rect, _) = ui.allocate_exact_size(shown.size(), Sense::click());
                    let painter = ui.painter().clone();
                    // .beam rim around a dark glass body.
                    glass(&painter, rect, 26.0, Color32::TRANSPARENT);
                    draw_beam(&painter, rect, 26.0, time, 1.0);

                    let inner = rect.shrink(22.0);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        ui.set_width(inner.width());
                        ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
                        // Panels taller than a small window scroll (the
                        // freezer and extension panels scroll their own lists).
                        let scrolls = matches!(
                            open,
                            Open::Panel(Panel::Control | Panel::Cleaner | Panel::Shields)
                                | Open::PinManager
                        );
                        if scrolls {
                            crate::pages::neon_scroll(
                                ui,
                                ("lumox_panel_scroll", format!("{open:?}")),
                                None,
                                |ui| {
                                    ui.set_width(inner.width() - 12.0);
                                    match open {
                                        Open::Panel(Panel::Control) => {
                                            control_panel(ui, settings, stats)
                                        }
                                        Open::Panel(Panel::Cleaner) => {
                                            self.cleaner_panel(ui, stats, commands, now)
                                        }
                                        Open::Panel(Panel::Shields) => {
                                            shields_panel(ui, settings, stats, commands)
                                        }
                                        _ => pin_manager(ui, settings),
                                    }
                                },
                            );
                            return;
                        }
                        match open {
                            Open::Panel(Panel::Control) => control_panel(ui, settings, stats),
                            Open::Panel(Panel::Cleaner) => {
                                self.cleaner_panel(ui, stats, commands, now)
                            }
                            Open::Panel(Panel::Freezer) => {
                                freezer_panel(ui, settings, tabs, active, commands)
                            }
                            Open::Panel(Panel::Shields) => {
                                shields_panel(ui, settings, stats, commands)
                            }
                            Open::Ext(k) => {
                                if ext_panel(ui, settings, k, commands) {
                                    self.open = None;
                                }
                            }
                            Open::PinManager => pin_manager(ui, settings),
                        }
                    });
                });
        }

        reserved
    }

    fn cleaner_panel(
        &mut self,
        ui: &mut egui::Ui,
        stats: &Stats,
        commands: &mut Vec<Command>,
        now: f64,
    ) {
        let items: [(&str, String); 5] = [
            ("Cache", format!("{} items", stats.http_cache_entries)),
            ("Cookies", "signs you out".into()),
            ("Site storage", format!("{} sites", stats.sites_with_data)),
            ("Browsing history", format!("{} pages", stats.history_count)),
            (
                "Finished downloads list",
                format!("{} entries", stats.finished_downloads),
            ),
        ];
        let count = self.clean.iter().filter(|c| **c).count();
        header(ui, "Cleaner", &format!("{count} selected"));
        panel_card(ui, None, 6.0, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, (name, size)) in items.iter().enumerate() {
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(12),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 13),
                    );
                }
                let cb =
                    Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), Vec2::splat(20.0));
                draw_checkbox(ui.ctx(), ui.painter(), cb, response.id, self.clean[i]);
                ui.painter().text(
                    pos2(cb.right() + 12.0, r.center().y),
                    Align2::LEFT_CENTER,
                    *name,
                    FontId::proportional(13.5),
                    Color32::from_rgb(244, 244, 245),
                );
                ui.painter().text(
                    pos2(r.right() - 12.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    size,
                    FontId::monospace(12.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 160),
                );
                if response.clicked() {
                    self.clean[i] = !self.clean[i];
                    self.cleaned_at = None;
                }
            }
        });
        // Meter that fills when cleaning is done.
        let target = if self.cleaned_at.is_some() { 1.0 } else { 0.0 };
        let fill = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_clean_meter"), target, 0.6);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(
            r,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        );
        if fill > 0.01 {
            let bar = Rect::from_min_size(r.min, vec2(r.width() * fill, r.height()));
            let g = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 14,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(139, 92, 246, 200),
            };
            ui.painter().add(g.as_shape(bar, 4u8));
            gradient_capsule(
                ui.painter(),
                bar,
                &[
                    Color32::from_rgb(34, 211, 238),
                    Color32::from_rgb(139, 92, 246),
                    Color32::from_rgb(236, 72, 153),
                ],
            );
        }
        let label = if self.cleaned_at.is_some() {
            "Cleaned ✓"
        } else {
            "Clean selected"
        };
        if beam_button(ui, label, count > 0).clicked() {
            commands.push(Command::Clean {
                cache: self.clean[0],
                cookies: self.clean[1],
                site_storage: self.clean[2],
                history: self.clean[3],
                downloads: self.clean[4],
            });
            self.cleaned_at = Some(now);
        }
    }
}

// ── Panels ───────────────────────────────────────────────────────────────────

fn control_panel(ui: &mut egui::Ui, settings: &mut Settings, stats: &Stats) {
    header(ui, "Control", "Limiters");
    let cyan = Color32::from_rgb(34, 211, 238);
    let amber = Color32::from_rgb(245, 158, 11);
    let green = Color32::from_rgb(52, 211, 153);

    // RAM limiter.
    let used_gb = stats.ram_bytes as f32 / 1_073_741_824.0;
    let limit_gb = settings.ram_limit_mb as f32 / 1024.0;
    let on = settings.ram_limit;
    limiter_card(
        ui,
        LimitIcon::Ram,
        "RAM limiter",
        cyan,
        &mut settings.ram_limit,
        &format!("{used_gb:.1} GB"),
        &if on {
            format!("{limit_gb:.1} GB")
        } else {
            "off".into()
        },
        if limit_gb > 0.0 {
            used_gb / limit_gb
        } else {
            0.0
        },
        |ui| {
            let mut mb = settings.ram_limit_mb;
            if crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_ram",
                &mut mb,
                512,
                16384,
                ui.available_width(),
                "",
            ) {
                settings.ram_limit_mb = (mb / 256).max(2) * 256;
            }
        },
    );
    // CPU limiter.
    let on = settings.cpu_limit;
    let pct = settings.cpu_limit_pct;
    limiter_card(
        ui,
        LimitIcon::Cpu,
        "CPU limiter",
        amber,
        &mut settings.cpu_limit,
        &format!("{:.0}%", stats.cpu_pct),
        &if on { format!("{pct}%") } else { "off".into() },
        stats.cpu_pct / pct.max(1) as f32,
        |ui| {
            crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_cpu",
                &mut settings.cpu_limit_pct,
                10,
                100,
                ui.available_width(),
                "",
            );
        },
    );
    // Network limiter (downloads).
    let on = settings.net_limit;
    let mbps = settings.net_limit_mbps;
    let speed = stats.net_bps / 1_000_000.0;
    limiter_card(
        ui,
        LimitIcon::Net,
        "Network limiter",
        green,
        &mut settings.net_limit,
        &format!("{speed:.1} MB/s"),
        &if on {
            format!("{mbps} MB/s")
        } else {
            "none".into()
        },
        (speed / mbps.max(1) as f64) as f32,
        |ui| {
            crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_net",
                &mut settings.net_limit_mbps,
                1,
                100,
                ui.available_width(),
                "",
            );
        },
    );
    footnote(ui, "Live readings for Lumox. RAM over the limit freezes background tabs; the CPU limit is a hard cap; the network limit applies to downloads.");
}

#[derive(Clone, Copy)]
enum LimitIcon {
    Ram,
    Cpu,
    Net,
}

#[allow(clippy::too_many_arguments)]
fn limiter_card(
    ui: &mut egui::Ui,
    icon: LimitIcon,
    name: &str,
    color: Color32,
    on: &mut bool,
    using: &str,
    limit: &str,
    fraction: f32,
    slider: impl FnOnce(&mut egui::Ui),
) {
    let border = if *on { Some(color) } else { None };
    panel_card(ui, border, 14.0, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let painter = ui.painter();
        let ic = pos2(r.left() + 9.0, r.center().y);
        for (w, a) in [(6.0_f32, 50u8), (2.0, 255)] {
            limit_icon(painter, icon, ic, Stroke::new(w, with_alpha(color, a)));
        }
        painter.text(
            pos2(r.left() + 28.0, r.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::new(14.5, semibold()),
            Color32::from_rgb(244, 244, 245),
        );
        let tg = Rect::from_min_size(pos2(r.right() - 44.0, r.top()), vec2(44.0, 26.0));
        if crate::extensions_page::toggle(ui, tg, &format!("lumox_lim_{name}"), *on).clicked() {
            *on = !*on;
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let soft = Color32::from_rgba_unmultiplied(255, 255, 255, 176);
        ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            format!("Using {using}"),
            FontId::proportional(12.5),
            soft,
        );
        ui.painter().text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            format!("Limit {limit}"),
            FontId::proportional(12.5),
            soft,
        );
        // Meter: 6 px, colour → violet with a glow.
        let shown = ui.ctx().animate_value_with_time(
            Id::new(("lumox_lim_meter", name)),
            fraction.clamp(0.0, 1.0),
            0.6,
        );
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(
            r,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        );
        if shown > 0.005 {
            let bar = Rect::from_min_size(r.min, vec2(r.width() * shown, 6.0));
            let g = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 10,
                spread: 0,
                color: with_alpha(color, 200),
            };
            ui.painter().add(g.as_shape(bar, 3u8));
            gradient_capsule(ui.painter(), bar, &[color, Color32::from_rgb(139, 92, 246)]);
        }
        let enabled = *on;
        ui.add_enabled_ui(enabled, slider);
    });
}

fn freezer_panel(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    tabs: &[TabInfo],
    active: usize,
    commands: &mut Vec<Command>,
) {
    let frozen = tabs.iter().filter(|t| t.frozen).count();
    header(ui, "Tab freezer", &format!("{frozen} frozen"));
    panel_card(ui, None, 14.0, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            "Freeze idle tabs",
            FontId::proportional(14.0),
            Color32::from_rgb(244, 244, 245),
        );
        let tg = Rect::from_min_size(pos2(r.right() - 44.0, r.top()), vec2(44.0, 26.0));
        if crate::extensions_page::toggle(ui, tg, "lumox_frz_auto", settings.auto_freeze).clicked()
        {
            settings.auto_freeze = !settings.auto_freeze;
        }
        ui.label(
            egui::RichText::new(format!(
                "Background tabs idle for {} minutes are frozen. They wake up when you open them.",
                settings.freeze_after_minutes
            ))
            .size(12.5)
            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
        );
        let on = settings.auto_freeze;
        ui.add_enabled_ui(on, |ui| {
            crate::pages::neon_slider_u32(
                ui,
                "lumox_sb_freeze",
                &mut settings.freeze_after_minutes,
                1,
                60,
                ui.available_width() - 64.0,
                " min",
            );
        });
    });
    let ice = Color32::from_rgb(125, 211, 252);
    let list_h = ui.available_height() - 30.0;
    crate::pages::neon_scroll(ui, "lumox_frz_scroll", Some(list_h), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
        for (i, tab) in tabs.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
            let t =
                ui.ctx()
                    .animate_bool_with_time(Id::new(("lumox_frz_t", tab.key)), tab.frozen, 0.5);
            let painter = ui.painter();
            if t > 0.01 {
                let g = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 18,
                    spread: 0,
                    color: with_alpha(ice, (51.0 * t) as u8),
                };
                painter.add(g.as_shape(r, 14u8));
            }
            painter.rect_filled(
                r,
                CornerRadius::same(14),
                crate::ui::lerp_color(Color32::from_black_alpha(51), with_alpha(ice, 20), t),
            );
            painter.rect_stroke(
                r,
                CornerRadius::same(14),
                Stroke::new(
                    1.0_f32,
                    crate::ui::lerp_color(
                        Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                        with_alpha(ice, 85),
                        t,
                    ),
                ),
                StrokeKind::Inside,
            );
            // Colour square (greyed when frozen).
            let seed = tab.host.as_deref().unwrap_or(&tab.title);
            let hash = seed
                .bytes()
                .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            let mut c = crate::ui::spectrum_at((hash % 1000) as f32 / 1000.0);
            if tab.frozen {
                c = crate::ui::lerp_color(c, Color32::from_rgb(200, 220, 235), 0.7);
            }
            painter.rect_filled(
                Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), Vec2::splat(18.0)),
                CornerRadius::same(5),
                c,
            );
            let fg = if tab.frozen {
                Color32::from_rgb(186, 230, 253)
            } else {
                Color32::from_rgb(244, 244, 245)
            };
            painter.text(
                pos2(r.left() + 42.0, r.top() + 12.0),
                Align2::LEFT_TOP,
                truncate(&tab.title, 30),
                FontId::proportional(13.5),
                fg,
            );
            let state = if i == active {
                "Active tab"
            } else if tab.frozen {
                "Frozen"
            } else {
                "Loaded"
            };
            painter.text(
                pos2(r.left() + 42.0, r.top() + 31.0),
                Align2::LEFT_TOP,
                state,
                FontId::monospace(11.5),
                if tab.frozen {
                    ice
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 153)
                },
            );
            if i != active {
                let label = if tab.frozen { "Wake" } else { "Freeze" };
                let w = 64.0;
                let b = Rect::from_min_size(
                    pos2(r.right() - 12.0 - w, r.center().y - 15.0),
                    vec2(w, 30.0),
                );
                let resp = ui.interact(b, Id::new(("lumox_frz_btn", tab.key)), Sense::click());
                let painter = ui.painter();
                if tab.frozen {
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 12,
                        spread: 0,
                        color: with_alpha(ice, 85),
                    };
                    painter.add(g.as_shape(b, 15u8));
                }
                painter.rect_filled(
                    b,
                    CornerRadius::same(15),
                    if tab.frozen {
                        with_alpha(ice, 26)
                    } else {
                        Color32::from_rgba_unmultiplied(
                            255,
                            255,
                            255,
                            if resp.hovered() { 26 } else { 13 },
                        )
                    },
                );
                painter.rect_stroke(
                    b,
                    CornerRadius::same(15),
                    Stroke::new(
                        1.0_f32,
                        if tab.frozen {
                            with_alpha(ice, 102)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 38)
                        },
                    ),
                    StrokeKind::Inside,
                );
                painter.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.0),
                    if tab.frozen {
                        Color32::from_rgb(224, 242, 254)
                    } else {
                        Color32::from_rgb(228, 228, 231)
                    },
                );
                if resp.clicked() {
                    commands.push(if tab.frozen {
                        Command::WakeTab(i)
                    } else {
                        Command::FreezeTab(i)
                    });
                }
            }
        }
    });
}

fn shields_panel(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    stats: &Stats,
    commands: &mut Vec<Command>,
) {
    let total = stats.blocked_ads + stats.blocked_miners;
    header(ui, "Shields", &format!("{total} blocked"));
    let rows: [(&str, &str, Color32, String); 5] = [
        (
            "ads",
            "Ad and tracker blocking",
            Color32::from_rgb(52, 211, 153),
            format!("{} blocked this session", stats.blocked_ads),
        ),
        (
            "miner",
            "Crypto-mining protection",
            Color32::from_rgb(251, 191, 36),
            format!("{} miners blocked this session", stats.blocked_miners),
        ),
        (
            "popups",
            "Pop-up blocking",
            Color32::from_rgb(245, 158, 11),
            if settings.popup_level == 1 {
                "Strict: no script pop-ups".into()
            } else {
                "Standard: pop-ups need a click".into()
            },
        ),
        (
            "cookies",
            "Cookie banners",
            Color32::from_rgb(167, 139, 250),
            format!("{} dismissed this session", stats.cookie_banners),
        ),
        (
            "links",
            "Tracking link cleaner",
            Color32::from_rgb(34, 211, 238),
            format!("{} links cleaned this session", stats.cleaned_links),
        ),
    ];
    for (key, name, color, line) in rows {
        let on = *ext_enabled(settings, key);
        panel_card(ui, on.then_some(color), 14.0, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let painter = ui.painter();
            let c = pos2(r.left() + 9.0, r.center().y);
            for (w, a) in [(6.0_f32, 50u8), (2.0, 255)] {
                shield_glyph(painter, c, 18.0, Stroke::new(w, with_alpha(color, a)));
            }
            painter.text(
                pos2(r.left() + 28.0, r.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::new(14.5, semibold()),
                Color32::from_rgb(244, 244, 245),
            );
            let tg = Rect::from_min_size(pos2(r.right() - 44.0, r.top()), vec2(44.0, 26.0));
            if crate::extensions_page::toggle(ui, tg, &format!("lumox_sh_{key}"), on).clicked() {
                let v = ext_enabled(settings, key);
                *v = !*v;
            }
            ui.label(
                egui::RichText::new(line)
                    .size(12.5)
                    .monospace()
                    .color(Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
            );
            if key == "popups" {
                let enabled = settings.block_popups;
                ui.add_enabled_ui(enabled, |ui| {
                    if let Some(i) = crate::pages::segmented(
                        ui,
                        "lumox_sh_poplevel",
                        &["Standard", "Strict"],
                        settings.popup_level as usize,
                        &[true, true],
                    ) {
                        settings.popup_level = i as u8;
                    }
                });
            }
        });
    }
    if pill_button(ui, "Filter lists and more…") {
        commands.push(Command::OpenSettings("Built-in extensions"));
    }
    footnote(
        ui,
        "Changes apply to new requests; reload a page to apply them everywhere on it.",
    );
}

/// A pinned built-in's quick panel. Returns true when it was unpinned.
fn ext_panel(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    k: usize,
    commands: &mut Vec<Command>,
) -> bool {
    let (key, name, letter, color, desc) = EXTENSIONS[k];
    let mut unpinned = false;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let painter = ui.painter().clone();
    let tile = Rect::from_min_size(pos2(r.left(), r.top() + 2.0), Vec2::splat(34.0));
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 18,
        spread: 0,
        color: with_alpha(color, 136),
    };
    painter.add(g.as_shape(tile, 10u8));
    painter.rect_filled(tile, CornerRadius::same(10), color);
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new(14.0, semibold()),
        Color32::BLACK,
    );
    painter.text(
        pos2(tile.right() + 12.0, tile.top() + 1.0),
        Align2::LEFT_TOP,
        name,
        FontId::new(17.0, semibold()),
        Color32::from_rgb(244, 244, 245),
    );
    painter.text(
        pos2(tile.right() + 12.0, tile.top() + 23.0),
        Align2::LEFT_TOP,
        "PINNED EXTENSION",
        FontId::monospace(10.5),
        LABEL,
    );
    let unpin = Rect::from_min_size(
        pos2(r.right() - 64.0, r.center().y - 15.0),
        vec2(64.0, 30.0),
    );
    let resp = ui.interact(unpin, Id::new("lumox_ext_unpin"), Sense::click());
    painter.rect_filled(
        unpin,
        CornerRadius::same(15),
        Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 26 } else { 13 }),
    );
    painter.rect_stroke(
        unpin,
        CornerRadius::same(15),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );
    painter.text(
        unpin.center(),
        Align2::CENTER_CENTER,
        "Unpin",
        FontId::proportional(12.0),
        Color32::from_rgb(228, 228, 231),
    );
    if resp.clicked() {
        settings.pinned_ext.retain(|p| p != key);
        unpinned = true;
    }

    // Body: a dark well with the extension's big tile, its switch and settings.
    let (well, _) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            (ui.available_height() - 4.0).max(220.0),
        ),
        Sense::hover(),
    );
    painter.rect_filled(well, CornerRadius::same(18), Color32::from_black_alpha(85));
    painter.rect_stroke(
        well,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
        StrokeKind::Inside,
    );
    let c = pos2(well.center().x, well.center().y - 60.0);
    let big = Rect::from_center_size(c, Vec2::splat(56.0));
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 30,
        spread: 0,
        color: with_alpha(color, 136),
    };
    painter.add(g.as_shape(big, 16u8));
    painter.rect_filled(big, CornerRadius::same(16), color);
    painter.text(
        big.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new(22.0, semibold()),
        Color32::BLACK,
    );
    let on = *ext_enabled(settings, key);
    painter.text(
        pos2(c.x, big.bottom() + 16.0),
        Align2::CENTER_TOP,
        if on { "On" } else { "Off" },
        FontId::new(14.0, semibold()),
        Color32::from_rgb(244, 244, 245),
    );
    let desc_g = painter.layout(
        desc.to_string(),
        FontId::proportional(12.5),
        Color32::from_rgba_unmultiplied(255, 255, 255, 144),
        260.0,
    );
    let desc_w = desc_g.size().x;
    painter.galley(
        pos2(c.x - desc_w / 2.0, big.bottom() + 40.0),
        desc_g,
        Color32::WHITE,
    );
    let tg = Rect::from_center_size(pos2(c.x, big.bottom() + 100.0), vec2(44.0, 26.0));
    if crate::extensions_page::toggle(ui, tg, &format!("lumox_ext_tg_{key}"), on).clicked() {
        let v = ext_enabled(settings, key);
        *v = !*v;
    }
    let s = Rect::from_center_size(pos2(c.x, big.bottom() + 148.0), vec2(110.0, 32.0));
    let resp = ui.interact(s, Id::new("lumox_ext_settings"), Sense::click());
    painter.rect_filled(
        s,
        CornerRadius::same(16),
        Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 26 } else { 13 }),
    );
    painter.rect_stroke(
        s,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );
    painter.text(
        s.center(),
        Align2::CENTER_CENTER,
        "Settings",
        FontId::proportional(12.5),
        Color32::from_rgb(228, 228, 231),
    );
    if resp.clicked() {
        commands.push(Command::OpenSettings(match key {
            "scripts" => "User scripts",
            "dark" | "zap" => "Built-in extensions",
            _ => "Built-in extensions",
        }));
    }
    // Tools with an action: a white pill under Settings.
    let action = match key {
        "zap" => Some(("Hide an element", Command::Zap)),
        "picker" => Some(("Pick a colour", Command::PickColor)),
        "dark" => Some(("Reload this page", Command::Reload)),
        _ => None,
    };
    if let Some((label, cmd)) = action {
        let a = Rect::from_center_size(pos2(c.x, big.bottom() + 196.0), vec2(160.0, 38.0));
        if crate::pages::white_pill(ui, a, "lumox_ext_action", label).clicked() {
            commands.push(cmd);
        }
    }
    unpinned
}

fn pin_manager(ui: &mut egui::Ui, settings: &mut Settings) {
    let count = settings.pinned_ext.len();
    header(ui, "Pin extensions", &format!("{count} pinned"));
    panel_card(ui, None, 6.0, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (key, name, letter, color, _) in EXTENSIONS {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            let painter = ui.painter();
            let tile =
                Rect::from_center_size(pos2(r.left() + 26.0, r.center().y), Vec2::splat(28.0));
            painter.rect_filled(tile, CornerRadius::same(9), color);
            painter.text(
                tile.center(),
                Align2::CENTER_CENTER,
                letter,
                FontId::new(12.0, semibold()),
                Color32::BLACK,
            );
            painter.text(
                pos2(tile.right() + 12.0, r.center().y - 8.0),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(13.5),
                Color32::from_rgb(244, 244, 245),
            );
            painter.text(
                pos2(tile.right() + 12.0, r.center().y + 9.0),
                Align2::LEFT_CENTER,
                "Built in",
                FontId::proportional(11.5),
                Color32::from_rgba_unmultiplied(255, 255, 255, 128),
            );
            let pinned = settings.pinned_ext.iter().any(|p| p == key);
            let tg = Rect::from_min_size(
                pos2(r.right() - 12.0 - 44.0, r.center().y - 13.0),
                vec2(44.0, 26.0),
            );
            if crate::extensions_page::toggle(ui, tg, &format!("lumox_pin_{key}"), pinned).clicked()
            {
                if pinned {
                    settings.pinned_ext.retain(|p| p != key);
                } else {
                    settings.pinned_ext.push(key.to_string());
                }
            }
        }
    });
    footnote(ui, "Built-ins can be pinned now; store extensions join them once Servo supports WebExtensions.");
}

// ── Building blocks ──────────────────────────────────────────────────────────

/// Panel title (20 px SemiBold) with a small mono label on the right.
fn header(ui: &mut egui::Ui, title: &str, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        title,
        FontId::new(20.0, semibold()),
        Color32::from_rgb(244, 244, 245),
    );
    ui.painter().text(
        r.right_center() + vec2(0.0, 2.0),
        Align2::RIGHT_CENTER,
        spaced(&label.to_uppercase()),
        FontId::monospace(11.0),
        LABEL,
    );
}

fn spaced(text: &str) -> String {
    text.chars()
        .flat_map(|c| [c, '\u{200A}'])
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn footnote(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(12.0)
            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 128)),
    );
}

/// The mockup's `.card` (radius 16, black 25 %, faint border); a coloured
/// border and glow when `accent` is set.
fn panel_card(
    ui: &mut egui::Ui,
    accent: Option<Color32>,
    pad: f32,
    add: impl FnOnce(&mut egui::Ui),
) {
    let response = egui::Frame::default()
        .fill(Color32::from_black_alpha(64))
        .stroke(Stroke::new(
            1.0_f32,
            accent
                .map(|c| with_alpha(c, 102))
                .unwrap_or(Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
        ))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(
            if pad > 10.0 { 16 } else { pad as i8 },
            pad as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response;
    if let Some(c) = accent {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 24,
            spread: 0,
            color: with_alpha(c, 34),
        };
        ui.painter().add(g.as_shape(response.rect, 16u8));
    }
}

/// A 48 px pill with the travelling beam (the Cleaner's button).
fn beam_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 48.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    painter.rect_filled(rect, CornerRadius::same(24), Color32::from_rgb(10, 10, 13));
    draw_beam(
        painter,
        rect,
        24.0,
        time,
        if response.hovered() && enabled {
            2.2
        } else {
            1.0
        },
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(14.5, semibold()),
        if enabled { Color32::WHITE } else { DIM },
    );
    response
}

fn pill_button(ui: &mut egui::Ui, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(18),
        Color32::from_rgba_unmultiplied(255, 255, 255, if response.hovered() { 26 } else { 13 }),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        Color32::from_rgb(228, 228, 231),
    );
    response.clicked()
}

/// The mockup's `.glass`: dark translucent body with a diagonal sheen, a
/// bright top edge, a hairline border and a deep shadow.
fn glass(painter: &egui::Painter, rect: Rect, radius: f32, border: Color32) {
    let corner = CornerRadius::same(radius as u8);
    let shadow = egui::epaint::Shadow {
        offset: [0, 24],
        blur: 70,
        spread: 0,
        color: Color32::from_black_alpha(176),
    };
    painter.add(shadow.as_shape(rect, corner));
    let frosted = crate::neon::glass(painter, rect, radius);
    let alpha = if frosted {
        186
    } else {
        crate::ui::glass_alpha().max(214)
    };
    painter.rect_filled(
        rect,
        corner,
        Color32::from_rgba_unmultiplied(11, 10, 18, alpha),
    );
    crate::ui::gradient_rect(
        painter,
        rect,
        radius,
        160.0,
        &[
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
            Color32::from_rgba_unmultiplied(255, 255, 255, 8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        ],
    );
    painter.line_segment(
        [
            pos2(rect.left() + radius, rect.top() + 1.0),
            pos2(rect.right() - radius, rect.top() + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 68)),
    );
    if border.a() > 0 {
        painter.rect_stroke(
            rect,
            corner,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
}

fn divider(painter: &egui::Painter, cx: f32, y: &mut f32) {
    *y += 6.0 - GAP + 4.0;
    painter.line_segment(
        [pos2(cx - 15.0, *y), pos2(cx + 15.0, *y)],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 31)),
    );
    *y += 6.0 + GAP;
}

fn dashed_rect(painter: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    // Sample the rounded outline and draw every other short segment.
    let n = 40;
    let pts: Vec<Pos2> = (0..=n)
        .map(|k| rounded_point(rect, radius, k as f32 / n as f32))
        .collect();
    for k in (0..n).step_by(2) {
        painter.line_segment([pts[k], pts[k + 1]], Stroke::new(1.0_f32, color));
    }
}

fn rounded_point(rect: Rect, r: f32, s: f32) -> Pos2 {
    let w = rect.width() - 2.0 * r;
    let h = rect.height() - 2.0 * r;
    let arc = PI * r / 2.0;
    let total = 2.0 * (w + h) + 4.0 * arc;
    let mut d = s.rem_euclid(1.0) * total;
    let corner = |c: Pos2, a0: f32, d: f32| {
        let a = a0 + d / r;
        pos2(c.x + r * a.cos(), c.y + r * a.sin())
    };
    let segs: [(f32, &dyn Fn(f32) -> Pos2); 8] = [
        (w, &|d: f32| pos2(rect.left() + r + d, rect.top())),
        (arc, &|d: f32| {
            corner(pos2(rect.right() - r, rect.top() + r), -PI / 2.0, d)
        }),
        (h, &|d: f32| pos2(rect.right(), rect.top() + r + d)),
        (arc, &|d: f32| {
            corner(pos2(rect.right() - r, rect.bottom() - r), 0.0, d)
        }),
        (w, &|d: f32| pos2(rect.right() - r - d, rect.bottom())),
        (arc, &|d: f32| {
            corner(pos2(rect.left() + r, rect.bottom() - r), PI / 2.0, d)
        }),
        (h, &|d: f32| pos2(rect.left(), rect.bottom() - r - d)),
        (arc, &|d: f32| {
            corner(pos2(rect.left() + r, rect.top() + r), PI, d)
        }),
    ];
    for (len, f) in segs {
        if d <= len {
            return f(d);
        }
        d -= len;
    }
    pos2(rect.left() + r, rect.top())
}

/// .ico:hover — scale 1.1 with a springy cubic-bezier(.3,1.6,.4,1).
fn hover_grow(ui: &egui::Ui, id: Id, hovered: bool) -> f32 {
    let t =
        ui.ctx()
            .animate_bool_with_time(id.with("grow"), hovered, 0.5 * motion_scale().max(0.01));
    1.0 + 0.1 * back_out(t)
}

/// cubic-bezier(.34,1.35,.5,1)-like spring: overshoots a little, then settles.
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.1;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Overshooting ease for the springy "liquid" feel.
pub(crate) fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

// ── Icons: the mockup's 24-unit SVG paths, drawn at `size` px ────────────────

fn grid(c: Pos2, size: f32) -> impl Fn(f32, f32) -> Pos2 {
    let k = size / 24.0;
    move |x, y| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k)
}

fn arc_pts(
    p: &impl Fn(f32, f32) -> Pos2,
    cx: f32,
    cy: f32,
    r: f32,
    a0: f32,
    a1: f32,
    n: usize,
) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            p(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn panel_icon(painter: &egui::Painter, panel: Panel, c: Pos2, size: f32, s: Stroke) {
    let p = grid(c, size);
    match panel {
        Panel::Control => {
            // M12 14l4-4  M4 18a8 8 0 1 1 16 0
            painter.line_segment([p(12.0, 14.0), p(16.0, 10.0)], s);
            painter.add(Shape::line(
                arc_pts(&p, 12.0, 18.0, 8.0, 180.0, 360.0, 24),
                s,
            ));
        }
        Panel::Cleaner => {
            let star = |cx: f32, cy: f32, r: f32, w: f32| {
                vec![
                    p(cx, cy - r),
                    p(cx + w, cy - w),
                    p(cx + r, cy),
                    p(cx + w, cy + w),
                    p(cx, cy + r),
                    p(cx - w, cy + w),
                    p(cx - r, cy),
                    p(cx - w, cy - w),
                ]
            };
            painter.add(Shape::closed_line(star(12.0, 9.0, 6.0, 1.8), s));
            painter.add(Shape::closed_line(star(18.0, 18.0, 3.0, 0.9), s));
        }
        Panel::Freezer => {
            painter.line_segment([p(12.0, 2.0), p(12.0, 22.0)], s);
            painter.line_segment([p(4.0, 6.0), p(20.0, 18.0)], s);
            painter.line_segment([p(20.0, 6.0), p(4.0, 18.0)], s);
            painter.line(vec![p(9.0, 3.0), p(12.0, 6.0), p(15.0, 3.0)], s);
            painter.line(vec![p(9.0, 21.0), p(12.0, 18.0), p(15.0, 21.0)], s);
        }
        Panel::Shields => shield_glyph(painter, c, size, s),
    }
}

fn shield_glyph(painter: &egui::Painter, c: Pos2, size: f32, s: Stroke) {
    let p = grid(c, size);
    let mut pts = vec![p(12.0, 3.0), p(20.0, 6.0), p(20.0, 12.0)];
    pts.extend(crate::ui::cubic(
        p(20.0, 12.0),
        p(20.0, 16.5),
        p(16.6, 20.2),
        p(12.0, 21.0),
        12,
    ));
    pts.extend(crate::ui::cubic(
        p(12.0, 21.0),
        p(7.4, 20.2),
        p(4.0, 16.5),
        p(4.0, 12.0),
        12,
    ));
    pts.push(p(4.0, 6.0));
    painter.add(Shape::closed_line(pts, s));
}

fn shortcut_icon(painter: &egui::Painter, shortcut: Shortcut, c: Pos2, size: f32, s: Stroke) {
    let p = grid(c, size);
    match shortcut {
        Shortcut::Downloads => {
            painter.line_segment([p(12.0, 4.0), p(12.0, 15.0)], s);
            painter.line(vec![p(7.0, 10.0), p(12.0, 15.0), p(17.0, 10.0)], s);
            painter.line_segment([p(5.0, 20.0), p(19.0, 20.0)], s);
        }
        Shortcut::Passwords => {
            // Key: a ring and a toothed shaft.
            // A full turn ends on its first point: drop the repeat. A closed
            // line with a zero-length segment has no direction there, and its
            // join shot a long flickering spike through the button.
            let mut ring = arc_pts(&p, 15.0, 11.0, 4.0, 0.0, 360.0, 24);
            ring.pop();
            painter.add(Shape::closed_line(ring, s));
            painter.line(
                vec![
                    p(11.1, 12.0),
                    p(3.0, 12.0),
                    p(3.0, 15.0),
                    p(6.0, 15.0),
                    p(6.0, 18.0),
                    p(9.0, 18.0),
                    p(9.0, 15.0),
                    p(11.5, 15.0),
                ],
                s,
            );
            painter.circle_filled(p(16.0, 10.0), s.width.min(2.0) * 0.6, s.color);
        }
        Shortcut::History => {
            // M12 7v5l3 2  M3 12a9 9 0 1 0 3-6.7  M3 4v4h4
            painter.line(vec![p(12.0, 7.0), p(12.0, 12.0), p(15.0, 14.0)], s);
            painter.add(Shape::line(
                arc_pts(&p, 12.0, 12.0, 9.0, 180.0, -131.8, 36),
                s,
            ));
            painter.line(vec![p(3.0, 4.0), p(3.0, 8.0), p(7.0, 8.0)], s);
        }
        Shortcut::Bookmarks => {
            painter.add(Shape::closed_line(
                vec![
                    p(6.0, 3.0),
                    p(18.0, 3.0),
                    p(18.0, 21.0),
                    p(12.0, 17.0),
                    p(6.0, 21.0),
                ],
                s,
            ));
        }
    }
}

fn pin_icon(painter: &egui::Painter, c: Pos2, size: f32, s: Stroke) {
    // M9 4h6l-1 6 4 3H6l4-3z  M12 13v7
    let p = grid(c, size);
    painter.add(Shape::closed_line(
        vec![
            p(9.0, 4.0),
            p(15.0, 4.0),
            p(14.0, 10.0),
            p(18.0, 13.0),
            p(6.0, 13.0),
            p(10.0, 10.0),
        ],
        s,
    ));
    painter.line_segment([p(12.0, 13.0), p(12.0, 20.0)], s);
}

fn limit_icon(painter: &egui::Painter, icon: LimitIcon, c: Pos2, s: Stroke) {
    let p = grid(c, 18.0);
    match icon {
        LimitIcon::Ram => {
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 8.0), p(20.0, 16.0)),
                CornerRadius::same(1),
                s,
                StrokeKind::Middle,
            );
            for x in [8.0, 12.0, 16.0] {
                painter.line_segment([p(x, 8.0), p(x, 16.0)], s);
            }
        }
        LimitIcon::Cpu => {
            painter.rect_stroke(
                Rect::from_min_max(p(7.0, 7.0), p(17.0, 17.0)),
                CornerRadius::same(1),
                s,
                StrokeKind::Middle,
            );
            for x in [9.0, 15.0] {
                painter.line_segment([p(x, 3.0), p(x, 7.0)], s);
                painter.line_segment([p(x, 17.0), p(x, 21.0)], s);
            }
            for y in [9.0, 15.0] {
                painter.line_segment([p(3.0, y), p(7.0, y)], s);
                painter.line_segment([p(17.0, y), p(21.0, y)], s);
            }
        }
        LimitIcon::Net => {
            painter.line_segment([p(12.0, 20.0), p(12.0, 8.0)], s);
            painter.line(vec![p(7.0, 13.0), p(12.0, 8.0), p(17.0, 13.0)], s);
            painter.line_segment([p(4.0, 4.0), p(20.0, 4.0)], s);
        }
    }
}
