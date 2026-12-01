//! The command palette (Ctrl+K): one neon glass bar that finds tabs,
//! bookmarks, history, spaces, snapshots and actions, and runs them.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Modifiers, Rect, Sense, Stroke,
    StrokeKind,
};

use crate::bookmarks::Bookmarks;
use crate::history::History;
use crate::pages::PageKind;
use crate::settings::Settings;
use crate::ui::{
    draw_beam, draw_glow, semibold, truncate, with_alpha, Command, TabInfo, TEXT, TEXT_DIM,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Search,
    /// Typing a name for a new snapshot.
    NameSnapshot,
    /// Typing a name for a new space.
    NameSpace,
}

pub struct Palette {
    query: String,
    selected: usize,
    mode: Mode,
    focus: bool,
    pub rect: Rect,
}

struct Item {
    glyph: &'static str,
    color: Color32,
    title: String,
    sub: String,
    kind: &'static str,
    command: Option<Command>,
    /// Switch the palette into a naming mode instead of running a command.
    then: Option<Mode>,
}

pub enum PaletteOut {
    Open,
    Closed,
    Run(Command),
}

impl Palette {
    pub fn new(prefill: &str) -> Self {
        Self {
            query: prefill.to_string(),
            selected: 0,
            mode: Mode::Search,
            focus: true,
            rect: Rect::NOTHING,
        }
    }

    fn items(
        &self,
        tabs: &[TabInfo],
        settings: &Settings,
        active_space: usize,
        bookmarks: &Bookmarks,
        history: &History,
    ) -> Vec<Item> {
        let q = self.query.trim().to_lowercase();
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let mut out = Vec::new();
        let violet = Color32::from_rgb(167, 139, 250);
        let cyan = Color32::from_rgb(34, 211, 238);
        let pink = Color32::from_rgb(244, 114, 182);
        let amber = Color32::from_rgb(251, 191, 36);
        if self.mode != Mode::Search {
            let (title, cmd) = match self.mode {
                Mode::NameSnapshot => (
                    format!("Save snapshot \"{}\"", self.query.trim()),
                    Command::SaveSnapshot(self.query.trim().to_string()),
                ),
                _ => (
                    format!("Create space \"{}\"", self.query.trim()),
                    Command::NewSpace(self.query.trim().to_string()),
                ),
            };
            if !self.query.trim().is_empty() {
                out.push(Item {
                    glyph: "↵",
                    color: violet,
                    title,
                    sub: "Enter to confirm · Esc to cancel".into(),
                    kind: "",
                    command: Some(cmd),
                    then: None,
                });
            }
            return out;
        }
        // Actions.
        let mut action = |glyph: &'static str,
                          color: Color32,
                          title: &str,
                          sub: &str,
                          command: Option<Command>,
                          then: Option<Mode>| {
            if matches(title) || matches(sub) {
                out.push(Item {
                    glyph,
                    color,
                    title: title.into(),
                    sub: sub.into(),
                    kind: "Action",
                    command,
                    then,
                });
            }
        };
        action(
            "+",
            violet,
            "New tab",
            "Ctrl T",
            Some(Command::NewTab),
            None,
        );
        action(
            "⧉",
            violet,
            "New window",
            "Ctrl N",
            Some(Command::NewWindow(String::new())),
            None,
        );
        action(
            "◐",
            Color32::from_rgb(168, 85, 247),
            "New private window",
            "Ctrl Shift N",
            Some(Command::NewWindow("private".into())),
            None,
        );
        action(
            "◫",
            cyan,
            "Split view",
            "Ctrl Shift S",
            Some(Command::ToggleSplit),
            None,
        );
        action(
            "⌕",
            cyan,
            "Find in page",
            "Ctrl F",
            Some(Command::OpenFind),
            None,
        );
        action(
            "↺",
            cyan,
            "Reopen closed tab",
            "Ctrl Shift T",
            Some(Command::ReopenClosed),
            None,
        );
        action(
            "❄",
            Color32::from_rgb(125, 211, 252),
            "Freeze background tabs",
            "Free memory now",
            Some(Command::FreezeAll),
            None,
        );
        action(
            "◑",
            violet,
            if settings.dark_mode {
                "Turn dark mode off"
            } else {
                "Turn dark mode on"
            },
            "Dark mode for every site",
            Some(Command::ToggleDark),
            None,
        );
        action(
            "✕",
            pink,
            "Hide an element",
            "Element zapper",
            Some(Command::Zap),
            None,
        );
        action(
            "◉",
            pink,
            "Pick a colour",
            "Neon eyedropper",
            Some(Command::PickColor),
            None,
        );
        action(
            "⎙",
            TEXT_DIM,
            "Print",
            "Ctrl P",
            Some(Command::OpenPrint),
            None,
        );
        action(
            "⚙",
            TEXT_DIM,
            "Settings",
            "Lumox settings",
            Some(Command::OpenPage(PageKind::Settings)),
            None,
        );
        action(
            "↓",
            TEXT_DIM,
            "Downloads",
            "Download manager",
            Some(Command::OpenPage(PageKind::Downloads)),
            None,
        );
        action(
            "◷",
            TEXT_DIM,
            "History",
            "Ctrl H",
            Some(Command::OpenHistory),
            None,
        );
        action(
            "★",
            amber,
            "Bookmarks",
            "All bookmarks",
            Some(Command::OpenPage(PageKind::Bookmarks)),
            None,
        );
        action(
            "⚿",
            violet,
            "Passwords and cards",
            "Password manager",
            Some(Command::OpenPasswords),
            None,
        );
        action(
            "✎",
            TEXT_DIM,
            "User scripts",
            "Settings › User scripts",
            Some(Command::OpenSettings("User scripts")),
            None,
        );
        action(
            "⬡",
            violet,
            "Save snapshot…",
            "Save every open tab to restore later",
            None,
            Some(Mode::NameSnapshot),
        );
        action(
            "◍",
            cyan,
            "New space…",
            "A separate set of tabs",
            None,
            Some(Mode::NameSpace),
        );
        // Spaces.
        for (i, space) in settings.spaces.iter().enumerate() {
            if i != active_space && (matches(&space.name) || matches("space")) {
                out.push(Item {
                    glyph: "●",
                    color: crate::ui::space_color(space.color),
                    title: format!("Switch to {}", space.name),
                    sub: format!(
                        "{} tab{}",
                        tabs.iter().filter(|t| t.space == i).count(),
                        if tabs.iter().filter(|t| t.space == i).count() == 1 {
                            ""
                        } else {
                            "s"
                        }
                    ),
                    kind: "Space",
                    command: Some(Command::SwitchSpace(i)),
                    then: None,
                });
            }
        }
        // Snapshots.
        for (i, snap) in settings.snapshots.iter().enumerate() {
            if matches(&snap.name) || matches("snapshot") {
                out.push(Item {
                    glyph: "⬡",
                    color: violet,
                    title: format!("Restore {}", snap.name),
                    sub: format!("{} tabs · {}", snap.tabs.len(), age(&snap.taken)),
                    kind: "Snapshot",
                    command: Some(Command::RestoreSnapshot(i)),
                    then: None,
                });
                if !q.is_empty() {
                    out.push(Item {
                        glyph: "⌫",
                        color: pink,
                        title: format!("Delete snapshot {}", snap.name),
                        sub: String::new(),
                        kind: "Snapshot",
                        command: Some(Command::DeleteSnapshot(i)),
                        then: None,
                    });
                }
            }
        }
        // Open tabs.
        for (i, tab) in tabs.iter().enumerate() {
            let host = tab.host.clone().unwrap_or_default();
            if matches(&tab.title) || matches(&host) {
                let space = settings
                    .spaces
                    .get(tab.space)
                    .map(|s| s.name.as_str())
                    .unwrap_or("");
                out.push(Item {
                    glyph: "▢",
                    color: cyan,
                    title: if tab.title.is_empty() {
                        "New tab".into()
                    } else {
                        tab.title.clone()
                    },
                    sub: if settings.spaces.len() > 1 {
                        format!("{host} · {space}")
                    } else {
                        host
                    },
                    kind: "Tab",
                    command: Some(Command::ActivateTab(i)),
                    then: None,
                });
            }
        }
        if !q.is_empty() {
            let mut seen = Vec::new();
            for folder in &bookmarks.folders {
                for b in &folder.items {
                    if out.len() > 60 {
                        break;
                    }
                    if (matches(&b.title) || matches(&b.url)) && !seen.contains(&b.url) {
                        seen.push(b.url.clone());
                        out.push(Item {
                            glyph: "★",
                            color: amber,
                            title: b.title.clone(),
                            sub: b.url.clone(),
                            kind: "Bookmark",
                            command: Some(Command::Go(b.url.clone())),
                            then: None,
                        });
                    }
                }
            }
            for v in history.visits().iter().take(3000) {
                if seen.len() > 24 {
                    break;
                }
                if (matches(&v.title) || matches(&v.url)) && !seen.contains(&v.url) {
                    seen.push(v.url.clone());
                    out.push(Item {
                        glyph: "◷",
                        color: TEXT_DIM,
                        title: if v.title.is_empty() {
                            v.url.clone()
                        } else {
                            v.title.clone()
                        },
                        sub: v.url.clone(),
                        kind: "History",
                        command: Some(Command::Go(v.url.clone())),
                        then: None,
                    });
                }
            }
            out.push(Item {
                glyph: "⌕",
                color: violet,
                title: format!("Search or go to \"{}\"", self.query.trim()),
                sub: String::new(),
                kind: "Web",
                command: Some(Command::Go(self.query.trim().to_string())),
                then: None,
            });
        }
        out
    }

    /// Draw the palette over the window (`screen`).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        tabs: &[TabInfo],
        settings: &Settings,
        active_space: usize,
        bookmarks: &Bookmarks,
        history: &History,
    ) -> PaletteOut {
        let mut items = self.items(tabs, settings, active_space, bookmarks, history);
        let n = items.len();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.mode != Mode::Search {
                self.mode = Mode::Search;
                self.query.clear();
                return PaletteOut::Open;
            }
            return PaletteOut::Closed;
        }
        if n > 0 {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.selected = (self.selected + 1) % n;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.selected = (self.selected + n - 1) % n;
            }
        }
        self.selected = self.selected.min(n.saturating_sub(1));
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        // A click outside closes it.
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !self.rect.contains(p))
        });
        if outside && self.rect.is_positive() {
            return PaletteOut::Closed;
        }

        const ROW: f32 = 50.0;
        let shown = n.min(8);
        let width = 640.0_f32.min(screen.width() - 40.0);
        let height = 64.0 + shown as f32 * ROW + if shown > 0 { 16.0 } else { 0.0 };
        let rect = Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, screen.top() + 90.0),
            vec2(width, height),
        );
        self.rect = rect;
        let time = ctx.input(|i| i.time) as f32;
        let mut clicked = None;
        // Keep the selected row in view.
        let first = self.selected.saturating_sub(shown.saturating_sub(1));
        egui::Area::new(Id::new("lumox_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                let painter = ui.painter().clone();
                let haze = egui::epaint::Shadow {
                    offset: [0, 18],
                    blur: 60,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(76, 29, 149, 90),
                };
                painter.add(haze.as_shape(r, 24u8));
                crate::passwords::glass(&painter, r, 24.0);
                let bar = Rect::from_min_size(r.min, vec2(r.width(), 64.0));
                draw_glow(&painter, bar.shrink(6.0), 20.0, time);
                draw_beam(&painter, r, 24.0, time, 1.0);
                painter.text(
                    pos2(bar.left() + 24.0, bar.center().y),
                    Align2::LEFT_CENTER,
                    "⌘",
                    FontId::proportional(18.0),
                    Color32::from_rgb(196, 181, 253),
                );
                let hint = match self.mode {
                    Mode::Search => "Search tabs, bookmarks, history and actions",
                    Mode::NameSnapshot => "Name this snapshot",
                    Mode::NameSpace => "Name the new space",
                };
                if self.query.is_empty() {
                    painter.text(
                        pos2(bar.left() + 52.0, bar.center().y),
                        Align2::LEFT_CENTER,
                        hint,
                        FontId::proportional(16.0),
                        Color32::from_rgb(113, 113, 122),
                    );
                }
                let field = Rect::from_min_max(
                    pos2(bar.left() + 52.0, bar.center().y - 12.0),
                    pos2(bar.right() - 80.0, bar.center().y + 12.0),
                );
                let before = self.query.clone();
                let resp = crate::page_controls::bare_edit(
                    ui,
                    field,
                    "lumox_palette_field",
                    &mut self.query,
                    FontId::proportional(16.0),
                );
                if self.focus {
                    resp.request_focus();
                    self.focus = false;
                }
                if self.query != before {
                    self.selected = 0;
                }
                painter.text(
                    pos2(bar.right() - 22.0, bar.center().y),
                    Align2::RIGHT_CENTER,
                    "ESC",
                    FontId::monospace(11.0),
                    TEXT_DIM,
                );
                if shown > 0 {
                    painter.line_segment(
                        [
                            pos2(r.left() + 16.0, bar.bottom()),
                            pos2(r.right() - 16.0, bar.bottom()),
                        ],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
                    );
                }
                let list_top = bar.bottom() + 8.0;
                // Springing highlight under the selected row.
                if shown > 0 {
                    let y = list_top + self.selected.saturating_sub(first) as f32 * ROW;
                    let sy =
                        crate::tabs::spring_value(ctx, Id::new("lumox_palette_hl"), y, 0.45, y);
                    let hl =
                        Rect::from_min_size(pos2(r.left() + 8.0, sy), vec2(r.width() - 16.0, ROW));
                    painter.rect_filled(
                        hl,
                        CornerRadius::same(14),
                        Color32::from_rgba_unmultiplied(139, 92, 246, 46),
                    );
                    painter.rect_stroke(
                        hl,
                        CornerRadius::same(14),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 90)),
                        StrokeKind::Inside,
                    );
                }
                for (row, item) in items.iter().enumerate().skip(first).take(shown) {
                    let y = list_top + (row - first) as f32 * ROW;
                    let rr =
                        Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, ROW));
                    let resp = ui.interact(rr, Id::new(("lumox_palette_row", row)), Sense::click());
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.selected = row;
                    }
                    if resp.clicked() {
                        clicked = Some(row);
                    }
                    let icon = pos2(rr.left() + 26.0, rr.center().y);
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 12,
                        spread: 0,
                        color: with_alpha(item.color, 70),
                    };
                    painter.add(g.as_shape(Rect::from_center_size(icon, vec2(14.0, 14.0)), 7u8));
                    painter.text(
                        icon,
                        Align2::CENTER_CENTER,
                        item.glyph,
                        FontId::proportional(16.0),
                        item.color,
                    );
                    let tx = rr.left() + 52.0;
                    let chars = ((rr.width() - 150.0) / 7.5) as usize;
                    if item.sub.is_empty() {
                        painter.text(
                            pos2(tx, rr.center().y),
                            Align2::LEFT_CENTER,
                            truncate(&item.title, chars),
                            FontId::new(14.5, semibold()),
                            TEXT,
                        );
                    } else {
                        painter.text(
                            pos2(tx, rr.center().y - 8.0),
                            Align2::LEFT_CENTER,
                            truncate(&item.title, chars),
                            FontId::new(14.5, semibold()),
                            TEXT,
                        );
                        painter.text(
                            pos2(tx, rr.center().y + 11.0),
                            Align2::LEFT_CENTER,
                            truncate(&item.sub, chars + 10),
                            FontId::monospace(11.0),
                            TEXT_DIM,
                        );
                    }
                    if !item.kind.is_empty() {
                        painter.text(
                            pos2(rr.right() - 14.0, rr.center().y),
                            Align2::RIGHT_CENTER,
                            item.kind.to_uppercase(),
                            FontId::monospace(10.5),
                            Color32::from_rgb(139, 139, 149),
                        );
                    }
                }
                crate::ui::mark_popup(ui);
            });
        let chosen = clicked.or((enter && n > 0).then_some(self.selected));
        if let Some(i) = chosen {
            let item = items.swap_remove(i);
            if let Some(mode) = item.then {
                self.mode = mode;
                self.query.clear();
                self.selected = 0;
                self.focus = true;
                return PaletteOut::Open;
            }
            if let Some(cmd) = item.command {
                return PaletteOut::Run(cmd);
            }
        }
        PaletteOut::Open
    }
}

/// "today", "yesterday", "5 days ago" from a unix-seconds string.
fn age(taken: &str) -> String {
    let Ok(then) = taken.parse::<u64>() else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(then);
    match now.saturating_sub(then) / 86_400 {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}
