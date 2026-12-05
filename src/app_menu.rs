//! The ⋮ app menu, from the Menus mockup: a 320 px liquid-glass panel of
//! 36 px rows with shortcuts on the right, separators, and a zoom row.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense};

use crate::pages::PageKind;
use crate::passwords::glass;
use crate::sidebar::Panel as SidePanel;
use crate::ui::{motion_scale, Command};

const WIDTH: f32 = 320.0;
const ROW: f32 = 36.0;
const SEP: f32 = 13.0;
/// The "Lock profile" row at the top (and its separator).
const LOCK_ROW: f32 = 52.0;
const ROW_TEXT: Color32 = Color32::from_rgb(244, 244, 245);
const KEY_TEXT: Color32 = Color32::from_rgba_premultiplied(160, 160, 160, 160);

#[derive(Default)]
pub struct AppMenu {
    open: bool,
    /// Top-right corner the menu hangs from.
    anchor: Pos2,
    opened_at: f64,
    /// When a click outside closed it: the same click on the ⋮ button
    /// mustn't open it again.
    closed_at: f64,
    more_tools: bool,
    /// This profile has a PIN (read when the menu opens).
    has_pin: bool,
    /// A window too short for the whole menu: how far it's scrolled, and
    /// the lowest point it may reach (window bottom, logical px).
    scroll: f32,
    bottom: f32,
}

/// The lock row shows in normal and private windows (not guest ones).
fn lock_row_shown() -> bool {
    crate::storage::mode() != crate::storage::Mode::Guest
}

fn lock_extra() -> f32 {
    if lock_row_shown() {
        LOCK_ROW + SEP
    } else {
        0.0
    }
}

/// What the menu asks the chrome to do besides plain commands.
#[derive(Default)]
pub struct MenuOutput {
    pub panel: Option<SidePanel>,
    pub zoom: Option<f32>,
    pub fullscreen: bool,
    pub toggle_pin: bool,
    pub downloads: bool,
}

enum Item {
    /// Label, shortcut, enabled.
    Row(&'static str, &'static str, bool),
    Sep,
    Zoom,
}

const ITEMS: [Item; 21] = [
    Item::Row("New tab", "Ctrl T", true),
    Item::Row("New window", "Ctrl N", true),
    Item::Row("New private window", "Ctrl ⇧ N", true),
    Item::Row("Split view", "Ctrl ⇧ S", true),
    Item::Sep,
    Item::Row("History", "Ctrl H", true),
    Item::Row("Downloads", "Ctrl J", true),
    Item::Row("Bookmarks and lists", "Ctrl ⇧ O", true),
    Item::Row("Passwords and autofill", "", true),
    Item::Row("Extensions", "", true),
    Item::Sep,
    Item::Zoom,
    Item::Sep,
    Item::Row("Print…", "Ctrl P", true),
    Item::Row("Find and edit", "Ctrl F", true),
    Item::Row("Screenshot", "Ctrl ⇧ X", true),
    Item::Row("More tools", "›", true),
    Item::Sep,
    Item::Row("Settings", "", true),
    Item::Row("Help", "", true),
    Item::Row("Exit", "", true),
];

impl AppMenu {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self, anchor: Pos2, time: f64) {
        if !self.open && time - self.closed_at < 0.3 {
            return;
        }
        self.open = !self.open;
        self.anchor = anchor;
        self.opened_at = time;
        self.more_tools = false;
        self.scroll = 0.0;
        if self.open {
            self.has_pin =
                crate::storage::data_dir().is_some_and(|d| crate::profile_lock::has_pin_in(&d));
        }
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// The panel's rect (for mouse routing), including the More tools flyout.
    pub fn rect(&self) -> Option<Rect> {
        if !self.open {
            return None;
        }
        let mut r = self.visible_rect();
        if self.more_tools {
            r = r.union(self.tools_rect());
        }
        Some(r)
    }

    /// The part of the menu that fits above the window's bottom edge (it
    /// scrolls when that's less than the whole menu).
    fn visible_rect(&self) -> Rect {
        let full = self.panel_rect();
        if self.bottom <= full.top() + 120.0 {
            return full;
        }
        Rect::from_min_max(full.min, pos2(full.right(), full.bottom().min(self.bottom)))
    }

    fn max_scroll(&self) -> f32 {
        (self.panel_rect().height() - self.visible_rect().height()).max(0.0)
    }

    fn panel_rect(&self) -> Rect {
        let h: f32 = ITEMS
            .iter()
            .map(|i| match i {
                Item::Row(..) => ROW,
                Item::Sep => SEP,
                Item::Zoom => 40.0,
            })
            .sum::<f32>()
            + 16.0
            + lock_extra();
        Rect::from_min_size(pos2(self.anchor.x - WIDTH, self.anchor.y), vec2(WIDTH, h))
    }

    fn tools_rect(&self) -> Rect {
        let panel = self.panel_rect();
        let h = 7.0 * ROW + 16.0;
        // Beside "More tools" (wherever the menu is scrolled to), kept inside the window.
        let mut top = panel.top() + 511.0 + lock_extra() - self.scroll;
        if self.bottom > panel.top() + 120.0 {
            top = top.min(self.bottom - h).max(panel.top());
        }
        Rect::from_min_size(pos2(panel.left() - 236.0, top), vec2(228.0, h))
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        commands: &mut Vec<Command>,
        zoom: Option<f32>,
        sidebar_pinned: bool,
    ) -> MenuOutput {
        let mut out = MenuOutput::default();
        if !self.open {
            return out;
        }
        let time = ctx.input(|i| i.time);
        let p =
            (((time - self.opened_at) as f32) / (0.4 * motion_scale().max(0.01))).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p).powi(3);
        // A window too short for the whole menu: it ends at the window's
        // bottom edge and scrolls (wheel), at full size.
        self.bottom = ctx.content_rect().bottom() - 8.0;
        let max_scroll = self.max_scroll();
        let visible = self.visible_rect();
        if max_scroll > 0.0
            && ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| visible.contains(p))
        {
            let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                self.scroll -= wheel;
                ctx.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
            }
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        let scroll = self.scroll;
        let panel = visible.translate(vec2(0.0, -8.0 * (1.0 - ease)));
        let mut close = false;
        egui::Area::new(Id::new("lumox_app_menu"))
            .order(Order::Foreground)
            .fixed_pos(panel.min)
            .show(ctx, |ui| {
                ui.set_opacity(ease);
                let (panel, _) = ui.allocate_exact_size(panel.size(), Sense::click());
                glass(ui.painter(), panel, 20.0);
                // Rows outside the visible part are neither drawn nor clickable.
                ui.set_clip_rect(panel.shrink2(vec2(0.0, 6.0)));
                let painter = ui.painter().clone();
                if max_scroll > 0.0 {
                    let track = panel.shrink2(vec2(0.0, 16.0));
                    let h =
                        (panel.height() / (panel.height() + max_scroll) * track.height()).max(24.0);
                    let ty = track.top() + scroll / max_scroll * (track.height() - h);
                    let bar = Rect::from_min_size(pos2(panel.right() - 6.0, ty), vec2(3.0, h));
                    ui.painter().with_clip_rect(panel).rect_filled(
                        bar,
                        CornerRadius::same(2),
                        Color32::from_rgb(167, 139, 250),
                    );
                }
                let mut y = panel.top() + 8.0 - scroll;
                let x0 = panel.left() + 8.0;
                let w = panel.width() - 16.0;
                // Lock this profile (mockup LockMenu): set a PIN first if it has none.
                if lock_row_shown() {
                    let r = Rect::from_min_size(pos2(x0, y), vec2(w, LOCK_ROW));
                    if lock_row(ui, r, self.has_pin) {
                        commands.push(Command::LockProfile);
                        close = true;
                    }
                    y += LOCK_ROW;
                    let ly = y + SEP / 2.0;
                    painter.line_segment(
                        [pos2(x0 + 8.0, ly), pos2(x0 + w - 8.0, ly)],
                        egui::Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                        ),
                    );
                    y += SEP;
                }
                for (i, item) in ITEMS.iter().enumerate() {
                    match item {
                        Item::Sep => {
                            let ly = y + SEP / 2.0;
                            painter.line_segment(
                                [pos2(x0 + 8.0, ly), pos2(x0 + w - 8.0, ly)],
                                egui::Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                                ),
                            );
                            y += SEP;
                        }
                        Item::Zoom => {
                            let r = Rect::from_min_size(pos2(x0, y), vec2(w, 40.0));
                            painter.text(
                                pos2(r.left() + 12.0, r.center().y),
                                Align2::LEFT_CENTER,
                                "Zoom",
                                FontId::proportional(13.5),
                                ROW_TEXT,
                            );
                            let level = zoom.unwrap_or(1.0);
                            let full = Rect::from_min_size(
                                pos2(r.right() - 36.0, r.top() + 4.0),
                                vec2(32.0, 32.0),
                            );
                            let plus = full.translate(vec2(-36.0, 0.0));
                            let pct = Rect::from_min_size(
                                pos2(plus.left() - 48.0, r.top() + 4.0),
                                vec2(44.0, 32.0),
                            );
                            let minus = Rect::from_min_size(
                                pos2(pct.left() - 36.0, r.top() + 4.0),
                                vec2(32.0, 32.0),
                            );
                            let enabled = zoom.is_some();
                            if small_button(ui, minus, "zoom-", "−", enabled) {
                                out.zoom = Some(step_zoom(level, -1));
                            }
                            painter.text(
                                pct.center(),
                                Align2::CENTER_CENTER,
                                format!("{}%", (level * 100.0).round()),
                                FontId::monospace(12.0),
                                ROW_TEXT,
                            );
                            if small_button(ui, plus, "zoom+", "+", enabled) {
                                out.zoom = Some(step_zoom(level, 1));
                            }
                            if small_button(ui, full, "full", "", true) {
                                out.fullscreen = true;
                                close = true;
                            }
                            // Full-screen corners icon.
                            let c = full.center();
                            let s = egui::Stroke::new(1.6_f32, Color32::WHITE);
                            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                                let corner = pos2(c.x + 6.0 * sx, c.y + 6.0 * sy);
                                painter.line(
                                    vec![
                                        pos2(corner.x, corner.y - 3.5 * sy),
                                        corner,
                                        pos2(corner.x - 3.5 * sx, corner.y),
                                    ],
                                    s,
                                );
                            }
                            y += 40.0;
                        }
                        Item::Row(label, key, enabled) => {
                            let r = Rect::from_min_size(pos2(x0, y), vec2(w, ROW));
                            let active = *label == "More tools" && self.more_tools;
                            if row(ui, r, i, label, key, *enabled, active) {
                                match *label {
                                    "New tab" => commands.push(Command::NewTab),
                                    "History" => commands.push(Command::OpenHistory),
                                    "Downloads" => out.downloads = true,
                                    "Bookmarks and lists" => {
                                        commands.push(Command::OpenPage(PageKind::Bookmarks))
                                    }
                                    "Passwords and autofill" => {
                                        commands.push(Command::OpenPasswords)
                                    }
                                    "Extensions" => {
                                        commands.push(Command::OpenPage(PageKind::Extensions))
                                    }
                                    "Settings" => {
                                        commands.push(Command::OpenPage(PageKind::Settings))
                                    }
                                    "Exit" => commands.push(Command::Exit),
                                    "New window" => {
                                        commands.push(Command::NewWindow(String::new()))
                                    }
                                    "New private window" => {
                                        commands.push(Command::NewWindow("private".into()))
                                    }
                                    "Split view" => commands.push(Command::ToggleSplit),
                                    "Find and edit" => commands.push(Command::OpenFind),
                                    "Print…" => commands.push(Command::OpenPrint),
                                    "Screenshot" => commands.push(Command::Screenshot(true)),
                                    "Help" => commands.push(Command::OpenUrl(
                                        "https://github.com/RedDot-3ND7355/Lumox".into(),
                                    )),
                                    _ => {}
                                }
                                if *label == "More tools" {
                                    self.more_tools = !self.more_tools;
                                } else {
                                    close = true;
                                }
                            }
                            y += ROW;
                        }
                    }
                }
            });

        if self.more_tools {
            let tools = self.tools_rect().translate(vec2(0.0, -8.0 * (1.0 - ease)));
            egui::Area::new(Id::new("lumox_app_menu_tools"))
                .order(Order::Foreground)
                .fixed_pos(tools.min)
                .show(ctx, |ui| {
                    let (tools, _) = ui.allocate_exact_size(tools.size(), Sense::click());
                    glass(ui.painter(), tools, 18.0);
                    let pin = if sidebar_pinned {
                        "Auto-hide sidebar"
                    } else {
                        "Keep sidebar open"
                    };
                    let rows: [(&str, &str, Option<SidePanel>); 7] = [
                        ("Reader mode", "F9", None),
                        ("View page source", "Ctrl U", None),
                        ("Capture visible page", "", None),
                        ("Cleaner", "", Some(SidePanel::Cleaner)),
                        ("Tab freezer", "", Some(SidePanel::Freezer)),
                        ("Shields", "", Some(SidePanel::Shields)),
                        (pin, "", None),
                    ];
                    for (k, (label, key, panel)) in rows.into_iter().enumerate() {
                        let r = Rect::from_min_size(
                            pos2(tools.left() + 8.0, tools.top() + 8.0 + k as f32 * ROW),
                            vec2(tools.width() - 16.0, ROW),
                        );
                        if row(ui, r, 100 + k, label, key, true, false) {
                            match (label, panel) {
                                ("Reader mode", _) => commands.push(Command::ToggleReader),
                                ("View page source", _) => commands.push(Command::ViewSource),
                                ("Capture visible page", _) => {
                                    commands.push(Command::Screenshot(false))
                                }
                                (_, Some(p)) => out.panel = Some(p),
                                (_, None) => out.toggle_pin = true,
                            }
                            close = true;
                        }
                    }
                });
        }

        // Escape or a click elsewhere closes it.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.pointer.any_pressed()) && time - self.opened_at > 0.15 {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !self.rect().is_some_and(|r| r.expand(4.0).contains(p)) {
                    close = true;
                }
            }
        }
        if close {
            self.open = false;
            self.closed_at = time;
        }
        out
    }
}

/// The cyan "Lock “Work”" row with its padlock tile.
fn lock_row(ui: &mut egui::Ui, r: Rect, has_pin: bool) -> bool {
    let cyan = Color32::from_rgb(34, 211, 238);
    let resp = ui.interact(r, Id::new("lumox_menu_lock"), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(Id::new("lumox_menu_lock_h"), resp.hovered(), 0.25);
    let painter = ui.painter();
    painter.rect_filled(
        r,
        CornerRadius::same(12),
        crate::ui::with_alpha(cyan, (18.0 + 20.0 * hover) as u8),
    );
    if hover > 0.01 {
        painter.rect_stroke(
            r,
            CornerRadius::same(12),
            egui::Stroke::new(1.0_f32, crate::ui::with_alpha(cyan, (102.0 * hover) as u8)),
            egui::StrokeKind::Inside,
        );
    }
    let tile = Rect::from_center_size(pos2(r.left() + 27.0, r.center().y), vec2(30.0, 30.0));
    painter.rect_filled(
        tile,
        CornerRadius::same(10),
        crate::ui::with_alpha(cyan, 36),
    );
    painter.rect_stroke(
        tile,
        CornerRadius::same(10),
        egui::Stroke::new(1.0_f32, crate::ui::with_alpha(cyan, 102)),
        egui::StrokeKind::Inside,
    );
    // Padlock.
    let ink = Color32::from_rgb(103, 232, 249);
    let c = tile.center();
    let body = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(11.0, 8.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(2),
        egui::Stroke::new(1.6_f32, ink),
        egui::StrokeKind::Middle,
    );
    let pts: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
            c + vec2(a.cos() * 3.5, a.sin() * 4.0 - 1.5)
        })
        .collect();
    painter.add(egui::Shape::line(pts, egui::Stroke::new(1.6_f32, ink)));
    let name = crate::ui::truncate(&crate::storage::look().0, 18);
    painter.text(
        pos2(tile.right() + 12.0, r.center().y - 8.0),
        Align2::LEFT_CENTER,
        format!("Lock “{name}”"),
        FontId::new(13.5, crate::ui::semibold()),
        Color32::from_rgb(250, 250, 250),
    );
    painter.text(
        pos2(tile.right() + 12.0, r.center().y + 9.0),
        Align2::LEFT_CENTER,
        if has_pin {
            "Hides everything until the PIN is entered"
        } else {
            "Set a PIN first to lock this profile"
        },
        FontId::proportional(11.5),
        Color32::from_rgb(139, 139, 149),
    );
    painter.text(
        pos2(r.right() - 12.0, r.center().y),
        Align2::RIGHT_CENTER,
        "Ctrl ⇧ L",
        FontId::monospace(11.0),
        KEY_TEXT,
    );
    resp.clicked()
}

/// Chromium's zoom steps.
fn step_zoom(level: f32, dir: i32) -> f32 {
    const STEPS: [f32; 15] = [
        0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
    ];
    let i = STEPS
        .iter()
        .position(|s| (s - level).abs() < 0.02)
        .unwrap_or(7) as i32;
    STEPS[(i + dir).clamp(0, STEPS.len() as i32 - 1) as usize]
}

fn row(
    ui: &mut egui::Ui,
    r: Rect,
    i: usize,
    label: &str,
    key: &str,
    enabled: bool,
    active: bool,
) -> bool {
    let resp = ui.interact(
        r,
        Id::new(("lumox_menu_row", i)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp
    } else {
        resp.on_hover_text("Coming in a later build")
    };
    let hover = ui.ctx().animate_bool_with_time(
        Id::new(("lumox_menu_row_h", i)),
        (resp.hovered() && enabled) || active,
        0.25,
    );
    let painter = ui.painter();
    if hover > 0.01 {
        painter.rect_filled(
            r,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, (31.0 * hover) as u8),
        );
    }
    let alpha = if enabled { 255 } else { 100 };
    painter.text(
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        crate::ui::with_alpha(ROW_TEXT, alpha),
    );
    if !key.is_empty() {
        let font = if key == "›" {
            FontId::proportional(15.0)
        } else {
            FontId::monospace(11.0)
        };
        painter.text(
            pos2(r.right() - 12.0, r.center().y),
            Align2::RIGHT_CENTER,
            key,
            font,
            crate::ui::with_alpha(KEY_TEXT, alpha),
        );
    }
    enabled && resp.clicked()
}

fn small_button(ui: &mut egui::Ui, r: Rect, id: &str, label: &str, enabled: bool) -> bool {
    let resp = ui.interact(
        r,
        Id::new(("lumox_menu_small", id)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    if resp.hovered() && enabled {
        painter.rect_filled(
            r,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 13),
        );
    }
    if !label.is_empty() {
        let color = if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(82, 82, 91)
        };
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(16.0),
            color,
        );
    }
    enabled && resp.clicked()
}
