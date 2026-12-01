//! Lumox DevTools: a resizable neon glass panel docked under (or beside) the
//! page, with Elements (picker, tree, box model, styles, edit as HTML),
//! Console, Sources, Network and Privacy & Security tabs.
//!
//! The panel only draws and keeps state. It asks for page data with
//! [`DevAction`]s (run as `Command::Dev` in main.rs, mostly by evaluating the
//! small scripts below in the page) and main.rs hands the answers back
//! through the `on_*` methods. Console messages and the network log are kept
//! per tab in main.rs and given to the panel each frame as [`DevData`].

use std::collections::BTreeMap;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Order, Rect, Sense, Stroke,
    StrokeKind, UiBuilder,
};

use crate::ui::{draw_beam, Command, TEXT, TEXT_DIM};

// ── Colours (the mockup's) ───────────────────────────────────────────────────

const VIOLET: Color32 = Color32::from_rgb(167, 139, 250);
const VIOLET_SOFT: Color32 = Color32::from_rgb(196, 181, 253);
const CYAN: Color32 = Color32::from_rgb(103, 232, 249);
const PINK: Color32 = Color32::from_rgb(244, 114, 182);
const PINK_SOFT: Color32 = Color32::from_rgb(251, 207, 232);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const AMBER_SOFT: Color32 = Color32::from_rgb(253, 230, 138);
const GREEN: Color32 = Color32::from_rgb(134, 239, 172);
const YELLOW: Color32 = Color32::from_rgb(253, 224, 71);
const ORANGE: Color32 = Color32::from_rgb(251, 146, 60);
const MUTED: Color32 = Color32::from_rgb(113, 113, 122);
const FAINT: Color32 = Color32::from_rgb(82, 82, 91);

fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

fn a(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

// ── Data from main.rs ────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Log,
    Info,
    Warn,
    Error,
    Debug,
    /// Code typed into the console.
    Input,
    /// Its result.
    Output,
}

#[derive(Clone)]
pub struct ConsoleEntry {
    pub level: Level,
    pub message: String,
    /// "file.js:12" when known (uncaught errors), for the link into Sources.
    pub source: Option<(String, u32)>,
}

#[derive(Clone)]
pub struct NetEntry {
    pub url: String,
    /// "doc", "css", "js", "img", "font", "media", "fetch", "other".
    pub kind: &'static str,
    /// Milliseconds after the page started loading.
    pub start_ms: f64,
    /// Why Shields blocked it ("ad", "tracker", "miner").
    pub blocked: Option<&'static str>,
    /// From the page's own timing records, when it has them.
    pub status: Option<u16>,
    pub size: Option<u64>,
    pub duration_ms: Option<f64>,
    pub initiator: Option<String>,
}

#[derive(Clone, Default)]
pub struct DevData {
    pub page_url: String,
    /// The page is Servo's certificate-error page (the certificate wasn't valid).
    pub cert_error: bool,
    pub host: String,
    pub console: Vec<ConsoleEntry>,
    pub network: Vec<NetEntry>,
    /// Remembered permissions for this site: (feature name, allowed).
    pub permissions: Vec<(String, bool)>,
    pub shields_on: bool,
    /// (DOMContentLoaded, load) in ms, from the page.
    pub page_timing: Option<(f64, f64)>,
}

/// What the panel asks main.rs to do.
#[derive(Clone, Debug)]
pub enum DevAction {
    /// Read the page's element tree.
    Snapshot,
    /// Highlight an element on the page (None: remove the highlight).
    Highlight(Option<u32>),
    /// Read one element's box model, styles and HTML (and scroll to it).
    Inspect(u32),
    /// Start or stop picking an element with the mouse.
    Pick(bool),
    /// Replace an element's HTML.
    ApplyHtml(u32, String),
    /// Run JavaScript in the page.
    Run(String),
    ClearConsole,
    /// Right-click › Inspect: open DevTools on the element under the menu.
    InspectContext,
    /// Copy an element's HTML / a CSS selector for it to the clipboard.
    CopyHtml(u32),
    CopySelector(u32),
    /// Remove an element from the page.
    DeleteNode(u32),
    /// Open an address in a new tab.
    OpenUrl(String),
    /// Download a file's text for Sources.
    FetchSource(String),
    /// Read status, sizes and timings from the page.
    RefreshTiming,
    /// Read cookie and storage counts.
    RefreshStorage,
    ClearSiteData,
    ClearNetwork,
    SetPreserveLog(bool),
    /// Shields on (true) or off for this site.
    SetShields(bool),
    /// feature, Some(allow) or None (ask again).
    SetPermission(String, Option<bool>),
    Close,
}

// ── State ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Elements,
    Console,
    Sources,
    Network,
    Privacy,
}

#[derive(Clone)]
struct Node {
    id: u32,
    parent: i64,
    depth: u32,
    tag: String,
    id_attr: String,
    class: String,
    text: String,
    children: u32,
}

#[derive(Clone, Default)]
struct Details {
    tag: String,
    id_attr: String,
    class: String,
    w: f64,
    h: f64,
    margin: String,
    border: String,
    padding: String,
    styles: Vec<(String, String)>,
    html: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConsoleFilter {
    All,
    Errors,
    Warnings,
    Logs,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NetFilter {
    All,
    Doc,
    Css,
    Js,
    Img,
    Font,
    Fetch,
    Blocked,
}

#[derive(Clone, Default)]
pub struct Storage {
    pub cookies: u64,
    pub local: u64,
    pub local_bytes: u64,
    pub session: u64,
}

pub struct DevTools {
    pub open: bool,
    tab: Tab,
    /// Docked to the right of the page instead of below it.
    pub dock_right: bool,
    /// Panel size: height when below, width when on the right (logical px).
    pub size_below: f32,
    pub size_right: f32,
    opened_at: f64,
    data: DevData,
    actions: Vec<DevAction>,
    // Elements
    nodes: Vec<Node>,
    collapsed: std::collections::HashSet<u32>,
    selected: Option<u32>,
    hovered: Option<u32>,
    last_highlight: Option<Option<u32>>,
    details: Option<Details>,
    picking: bool,
    editing: Option<String>,
    edit_error: Option<String>,
    needs_snapshot: bool,
    /// Draggable dividers (like Chrome's): Elements tree share, Sources file
    /// list width, Network details width.
    el_split: f32,
    src_list_w: f32,
    net_detail_w: f32,
    /// This frame's dividers: (which, hit rect, drags sideways, pane size).
    dividers: Vec<(u8, Rect, bool, f32)>,
    /// Scroll the tree to the selected element (and unfold its parents)
    /// once the next tree arrives (picked on the page, right-click › Inspect).
    reveal: bool,
    // Console
    console_filter: ConsoleFilter,
    console_input: String,
    console_history: Vec<String>,
    // Sources
    source_url: Option<String>,
    source_text: BTreeMap<String, Result<String, String>>,
    source_line: Option<u32>,
    pretty: bool,
    copied_at: f64,
    // Network
    net_filter: NetFilter,
    net_query: String,
    net_selected: Option<String>,
    preserve: bool,
    // Privacy
    storage: Option<Storage>,
    cleared_at: f64,
}

impl Default for DevTools {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Elements,
            dock_right: false,
            size_below: 340.0,
            size_right: 520.0,
            opened_at: 0.0,
            data: DevData::default(),
            actions: Vec::new(),
            nodes: Vec::new(),
            collapsed: Default::default(),
            selected: None,
            hovered: None,
            last_highlight: None,
            details: None,
            picking: false,
            editing: None,
            edit_error: None,
            needs_snapshot: true,
            el_split: 0.52,
            src_list_w: 300.0,
            net_detail_w: 360.0,
            dividers: Vec::new(),
            reveal: false,
            console_filter: ConsoleFilter::All,
            console_input: String::new(),
            console_history: Vec::new(),
            source_url: None,
            source_text: BTreeMap::new(),
            source_line: None,
            pretty: true,
            copied_at: -10.0,
            net_filter: NetFilter::All,
            net_query: String::new(),
            net_selected: None,
            preserve: false,
            storage: None,
            cleared_at: -10.0,
        }
    }
}

impl DevTools {
    pub fn toggle(&mut self, now: f64) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.opened_at = now;
            self.needs_snapshot = true;
            self.actions.push(DevAction::RefreshTiming);
            self.actions.push(DevAction::RefreshStorage);
        }
    }

    pub fn close(&mut self) {
        if self.picking {
            self.actions.push(DevAction::Pick(false));
            self.picking = false;
        }
        self.actions.push(DevAction::Highlight(None));
        self.open = false;
    }

    /// Ctrl+Shift+C: open on Elements with the picker on.
    pub fn start_picking(&mut self, now: f64) {
        if !self.open {
            self.toggle(now);
        }
        self.tab = Tab::Elements;
        self.picking = true;
        self.actions.push(DevAction::Pick(true));
    }

    /// The page changed (navigation or another tab): old element ids are gone.
    pub fn page_changed(&mut self) {
        self.nodes.clear();
        self.selected = None;
        self.hovered = None;
        self.details = None;
        self.editing = None;
        self.last_highlight = None;
        self.storage = None;
        self.source_line = None;
        self.needs_snapshot = true;
        if self.picking {
            self.picking = false;
        }
        if self.open {
            self.actions.push(DevAction::RefreshTiming);
            self.actions.push(DevAction::RefreshStorage);
        }
    }

    pub fn set_data(&mut self, data: DevData) {
        self.data = data;
    }

    pub fn preserve_log(&self) -> bool {
        self.preserve
    }

    /// The page's element list (JSON from TREE_JS).
    pub fn on_tree(&mut self, json: &str) {
        let Ok(serde_json::Value::Array(rows)) = serde_json::from_str::<serde_json::Value>(json)
        else {
            return;
        };
        self.nodes = rows
            .iter()
            .filter_map(|r| {
                let r = r.as_array()?;
                Some(Node {
                    id: r.first()?.as_u64()? as u32,
                    parent: r.get(1)?.as_i64()?,
                    depth: r.get(2)?.as_u64()? as u32,
                    tag: r.get(3)?.as_str()?.to_string(),
                    id_attr: r.get(4)?.as_str()?.to_string(),
                    class: r.get(5)?.as_str()?.to_string(),
                    text: r.get(6)?.as_str()?.to_string(),
                    children: r.get(7)?.as_u64()? as u32,
                })
            })
            .collect();
        // Start with <head> folded, like other browsers.
        if let Some(head) = self.nodes.iter().find(|n| n.tag == "head") {
            self.collapsed.insert(head.id);
        }
        if self.reveal {
            if let Some(sel) = self.selected {
                let parents: std::collections::HashMap<u32, i64> =
                    self.nodes.iter().map(|n| (n.id, n.parent)).collect();
                let mut at = parents.get(&sel).copied().unwrap_or(-1);
                // The tree comes from the page: never trust it to end.
                let mut steps = 0;
                while at >= 0 && steps <= parents.len() {
                    steps += 1;
                    self.collapsed.remove(&(at as u32));
                    at = parents.get(&(at as u32)).copied().unwrap_or(-1);
                }
            }
        }
        if self.selected.is_none() {
            self.selected = self.nodes.iter().find(|n| n.tag == "body").map(|n| n.id);
            if let Some(id) = self.selected {
                self.actions.push(DevAction::Inspect(id));
            }
        }
    }

    /// One element's details (JSON from INSPECT_JS).
    pub fn on_details(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let styles = v
            .get("styles")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        Some((
                            p.first()?.as_str()?.to_string(),
                            p.get(1)?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.details = Some(Details {
            tag: s("tag"),
            id_attr: s("id"),
            class: s("cls"),
            w: f("w"),
            h: f("h"),
            margin: s("margin"),
            border: s("border"),
            padding: s("padding"),
            styles,
            html: s("html"),
        });
    }

    /// Right-click › Inspect: open on Elements; the element follows.
    pub fn open_for_inspect(&mut self, now: f64) {
        if !self.open {
            self.toggle(now);
        }
        self.tab = Tab::Elements;
    }

    /// The user picked an element on the page.
    pub fn on_picked(&mut self, id: u32) {
        // Only when Lumox asked (pick mode, or Inspect on the open panel):
        // a page can't pop DevTools open by faking the message.
        if !self.picking && !self.open {
            return;
        }
        self.picking = false;
        self.open = true;
        self.tab = Tab::Elements;
        self.selected = Some(id);
        self.editing = None;
        self.reveal = true;
        self.actions.push(DevAction::Snapshot);
        self.actions.push(DevAction::Inspect(id));
    }

    /// Edit as HTML: "OK:<new id>" or an error message.
    pub fn on_applied(&mut self, answer: &str) {
        if let Some(id) = answer.strip_prefix("OK:") {
            self.editing = None;
            self.edit_error = None;
            self.selected = id.trim().parse().ok();
            self.actions.push(DevAction::Snapshot);
            if let Some(id) = self.selected {
                self.actions.push(DevAction::Inspect(id));
            }
        } else {
            self.edit_error = Some(answer.trim_start_matches("ERR:").to_string());
        }
    }

    pub fn on_source(&mut self, url: String, text: Result<String, String>) {
        self.source_text.insert(url, text);
    }

    pub fn on_storage(&mut self, storage: Storage) {
        self.storage = Some(storage);
    }

    /// Open a file in Sources at a line (from a console link).
    fn open_source(&mut self, url: &str, line: Option<u32>) {
        self.tab = Tab::Sources;
        self.source_url = Some(url.to_string());
        self.source_line = line;
        if !self.source_text.contains_key(url) {
            self.actions.push(DevAction::FetchSource(url.to_string()));
        }
    }

    /// Where the page and the panel go inside `content` (logical px).
    pub fn split(&self, content: Rect) -> (Rect, Option<Rect>) {
        if !self.open {
            return (content, None);
        }
        if self.dock_right {
            let w = self
                .size_right
                .clamp(320.0, (content.width() - 240.0).max(320.0));
            let page = Rect::from_min_max(content.min, pos2(content.right() - w, content.bottom()));
            let panel = Rect::from_min_max(pos2(content.right() - w, content.top()), content.max);
            (page, Some(panel))
        } else {
            let h = self
                .size_below
                .clamp(160.0, (content.height() - 120.0).max(160.0));
            let page = Rect::from_min_max(content.min, pos2(content.right(), content.bottom() - h));
            let panel = Rect::from_min_max(pos2(content.left(), content.bottom() - h), content.max);
            (page, Some(panel))
        }
    }

    /// Draw the panel in `panel` and collect what it asks for.
    pub fn show(&mut self, ctx: &egui::Context, panel: Rect, commands: &mut Vec<Command>) {
        if self.needs_snapshot {
            self.needs_snapshot = false;
            self.actions.push(DevAction::Snapshot);
        }
        let now = ctx.input(|i| i.time);
        egui::Area::new(Id::new("lumox_devtools"))
            .order(Order::Middle)
            .fixed_pos(panel.min)
            .show(ctx, |ui| {
                // The mockup's look for scrollbars, text boxes and selections.
                {
                    let style = ui.style_mut();
                    // Solid bars, 8 px everywhere, against each pane's right edge.
                    let mut scroll = egui::style::ScrollStyle::solid();
                    scroll.bar_width = 8.0;
                    scroll.bar_inner_margin = 4.0;
                    scroll.bar_outer_margin = 2.0;
                    scroll.handle_min_length = 28.0;
                    scroll.foreground_color = false;
                    style.spacing.scroll = scroll;
                    let w = &mut style.visuals.widgets;
                    w.inactive.bg_fill = a(Color32::from_rgb(139, 92, 246), 170);
                    w.hovered.bg_fill = Color32::from_rgb(34, 211, 238);
                    w.active.bg_fill = Color32::from_rgb(167, 139, 250);
                    style.visuals.selection.bg_fill = a(Color32::from_rgb(139, 92, 246), 110);
                    style.visuals.text_cursor.stroke = Stroke::new(2.0_f32, VIOLET_SOFT);
                }
                let (rect, _) = ui.allocate_exact_size(panel.size(), Sense::hover());
                let painter = ui.painter().with_clip_rect(rect);
                crate::ui::gradient_rect(
                    &painter,
                    rect,
                    0.0,
                    180.0,
                    &[Color32::from_rgb(21, 17, 31), Color32::from_rgb(13, 12, 21)],
                );
                // The neon edge along the side that touches the page.
                let edge = if self.dock_right {
                    Rect::from_min_size(rect.min, vec2(2.0, rect.height()))
                } else {
                    Rect::from_min_size(rect.min, vec2(rect.width(), 2.0))
                };
                draw_beam(&painter, edge, 1.0, now as f32, 1.0);
                crate::ui::gradient_rect(
                    &painter,
                    edge,
                    1.0,
                    if self.dock_right { 180.0 } else { 90.0 },
                    &[
                        Color32::from_rgb(34, 211, 238),
                        Color32::from_rgb(139, 92, 246),
                        Color32::from_rgb(236, 72, 153),
                    ],
                );

                // Resize handle on that edge.
                let grip = if self.dock_right {
                    Rect::from_min_size(rect.min - vec2(4.0, 0.0), vec2(9.0, rect.height()))
                } else {
                    Rect::from_min_size(rect.min - vec2(0.0, 4.0), vec2(rect.width(), 9.0))
                };
                let grip_r = ui.interact(grip, Id::new("lumox_dt_grip"), Sense::drag());
                if grip_r.hovered() || grip_r.dragged() {
                    ctx.set_cursor_icon(if self.dock_right {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::ResizeVertical
                    });
                }
                if grip_r.dragged() {
                    let d = grip_r.drag_delta();
                    if self.dock_right {
                        self.size_right = (self.size_right - d.x).clamp(320.0, 1600.0);
                    } else {
                        self.size_below = (self.size_below - d.y).clamp(160.0, 1200.0);
                    }
                }

                let header =
                    Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width(), 40.0));
                self.header(ui, header, now);
                let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
                painter.line_segment(
                    [
                        pos2(body.left(), body.top()),
                        pos2(body.right(), body.top()),
                    ],
                    Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
                );
                ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body);
                    self.dividers.clear();
                    match self.tab {
                        Tab::Elements => self.elements(ui, body),
                        Tab::Console => self.console(ui, body),
                        Tab::Sources => self.sources(ui, body, now),
                        Tab::Network => self.network(ui, body),
                        Tab::Privacy => self.privacy(ui, body, now),
                    }
                    // Dividers last, so they win over the rows under them.
                    for (which, rect, sideways, total) in std::mem::take(&mut self.dividers) {
                        let d = divider(ui, Id::new(("lumox_dt_div", which)), rect, sideways);
                        if d != 0.0 {
                            match which {
                                0 => {
                                    self.el_split =
                                        (self.el_split + d / total.max(1.0)).clamp(0.2, 0.8)
                                }
                                1 => {
                                    self.src_list_w = (self.src_list_w + d)
                                        .clamp(140.0, (total - 220.0).max(140.0))
                                }
                                _ => {
                                    self.net_detail_w = (self.net_detail_w - d)
                                        .clamp(240.0, (total - 300.0).max(240.0))
                                }
                            }
                        }
                    }
                });
            });

        // Stay above the other middle-layer chrome (sidebar edge, split rims),
        // so wheel scrolling reaches the panel's lists everywhere.
        ctx.move_to_top(egui::LayerId::new(Order::Middle, Id::new("lumox_devtools")));

        // Keep the page highlight in step with the hovered / selected element.
        if self.tab == Tab::Elements && !self.picking {
            let want = self.hovered;
            if self.last_highlight != Some(want) {
                self.last_highlight = Some(want);
                self.actions.push(DevAction::Highlight(want));
            }
        }
        for action in self.actions.drain(..) {
            commands.push(Command::Dev(action));
        }
        self.hovered = None;
        if (now - self.opened_at) < 0.6 {
            ctx.request_repaint();
        }
    }

    // ── Header: picker, tabs, dock, close ───────────────────────────────────

    fn header(&mut self, ui: &mut egui::Ui, rect: Rect, now: f64) {
        let painter = ui.painter().clone();
        let mut x = rect.left() + 8.0;
        let cy = rect.center().y;

        // Element picker.
        let pick = Rect::from_center_size(pos2(x + 15.0, cy), vec2(30.0, 30.0));
        let pick_r = ui
            .interact(pick, Id::new("lumox_dt_pick"), Sense::click())
            .on_hover_text("Pick an element on the page (Ctrl+Shift+C)");
        if self.picking {
            let pulse = 0.55 + 0.45 * ((now * 4.4).sin() as f32 * 0.5 + 0.5);
            painter.rect_filled(
                pick,
                CornerRadius::same(8),
                a(Color32::from_rgb(139, 92, 246), (51.0 * pulse + 20.0) as u8),
            );
        } else if pick_r.hovered() {
            painter.rect_filled(pick, CornerRadius::same(8), a(Color32::WHITE, 20));
        }
        let ic = if self.picking { VIOLET_SOFT } else { TEXT_DIM };
        let o = pick.center() - vec2(6.0, 6.0);
        let st = Stroke::new(1.8_f32, ic);
        painter.line_segment([o, o + vec2(8.0, 0.0)], st);
        painter.line_segment([o, o + vec2(0.0, 8.0)], st);
        painter.add(egui::Shape::convex_polygon(
            vec![
                o + vec2(5.0, 5.0),
                o + vec2(13.0, 8.5),
                o + vec2(9.5, 9.5),
                o + vec2(8.5, 13.0),
            ],
            ic,
            Stroke::NONE,
        ));
        if pick_r.clicked() {
            self.picking = !self.picking;
            self.tab = Tab::Elements;
            self.actions.push(DevAction::Pick(self.picking));
        }
        if self.picking {
            ui.ctx().request_repaint();
        }
        x = pick.right() + 8.0;
        painter.line_segment(
            [pos2(x, cy - 9.0), pos2(x, cy + 9.0)],
            Stroke::new(1.0_f32, a(Color32::WHITE, 26)),
        );
        x += 8.0;

        let errors = self
            .data
            .console
            .iter()
            .filter(|e| e.level == Level::Error)
            .count();
        let tabs = [
            (Tab::Elements, "Elements", 0),
            (Tab::Console, "Console", errors),
            (Tab::Sources, "Sources", 0),
            (Tab::Network, "Network", 0),
            (Tab::Privacy, "Privacy & Security", 0),
        ];
        for (tab, label, badge) in tabs {
            let font = FontId::proportional(12.5);
            let tw = painter
                .layout_no_wrap(label.into(), font.clone(), TEXT)
                .size()
                .x;
            let bw = if badge > 0 { 24.0 } else { 0.0 };
            let r = Rect::from_min_size(pos2(x, cy - 15.0), vec2(tw + 28.0 + bw, 30.0));
            let resp = ui.interact(r, Id::new(("lumox_dt_tab", label)), Sense::click());
            let on = self.tab == tab;
            if on {
                painter.rect_filled(
                    r,
                    CornerRadius::same(8),
                    a(Color32::from_rgb(139, 92, 246), 38),
                );
                painter.line_segment(
                    [
                        pos2(r.left() + 6.0, r.bottom() - 1.0),
                        pos2(r.right() - 6.0, r.bottom() - 1.0),
                    ],
                    Stroke::new(2.0_f32, VIOLET),
                );
            } else if resp.hovered() {
                painter.rect_filled(r, CornerRadius::same(8), a(Color32::WHITE, 13));
            }
            painter.text(
                pos2(r.left() + 14.0, cy),
                Align2::LEFT_CENTER,
                label,
                font,
                if on || resp.hovered() {
                    Color32::from_rgb(244, 244, 245)
                } else {
                    TEXT_DIM
                },
            );
            if badge > 0 {
                let b = Rect::from_center_size(pos2(r.right() - 20.0, cy), vec2(18.0, 16.0));
                painter.rect_filled(b, CornerRadius::same(8), Color32::from_rgb(236, 72, 153));
                painter.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    badge.min(99).to_string(),
                    FontId::proportional(10.0),
                    Color32::WHITE,
                );
            }
            if resp.clicked() && !on {
                self.tab = tab;
                match tab {
                    Tab::Network => self.actions.push(DevAction::RefreshTiming),
                    Tab::Privacy => self.actions.push(DevAction::RefreshStorage),
                    Tab::Elements => self.needs_snapshot = self.nodes.is_empty(),
                    _ => {}
                }
            }
            x = r.right() + 4.0;
        }

        // Right side: shortcut hint, dock toggle, close.
        let close = Rect::from_center_size(pos2(rect.right() - 25.0, cy), vec2(30.0, 30.0));
        let dock = Rect::from_center_size(pos2(close.left() - 19.0, cy), vec2(30.0, 30.0));
        if dock.left() - 140.0 > x {
            painter.text(
                pos2(dock.left() - 10.0, cy),
                Align2::RIGHT_CENTER,
                "F12 · Ctrl+Shift+I",
                mono(11.0),
                MUTED,
            );
        }
        let dock_r = ui
            .interact(dock, Id::new("lumox_dt_dock"), Sense::click())
            .on_hover_text(if self.dock_right {
                "Dock below the page"
            } else {
                "Dock to the right"
            });
        let close_r = ui
            .interact(close, Id::new("lumox_dt_close"), Sense::click())
            .on_hover_text("Close DevTools (F12)");
        for (r, resp) in [(dock, &dock_r), (close, &close_r)] {
            if resp.hovered() {
                painter.rect_filled(r, CornerRadius::same(8), a(Color32::WHITE, 20));
            }
        }
        let ds = Stroke::new(1.6_f32, if dock_r.hovered() { TEXT } else { TEXT_DIM });
        let box_r = Rect::from_center_size(dock.center(), vec2(15.0, 12.0));
        painter.rect_stroke(box_r, CornerRadius::same(2), ds, StrokeKind::Inside);
        if self.dock_right {
            painter.line_segment(
                [
                    pos2(box_r.left(), box_r.bottom() - 4.0),
                    pos2(box_r.right(), box_r.bottom() - 4.0),
                ],
                ds,
            );
        } else {
            painter.line_segment(
                [
                    pos2(box_r.right() - 5.0, box_r.top()),
                    pos2(box_r.right() - 5.0, box_r.bottom()),
                ],
                ds,
            );
        }
        let cs = Stroke::new(2.0_f32, if close_r.hovered() { TEXT } else { TEXT_DIM });
        let c = close.center();
        painter.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], cs);
        painter.line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], cs);
        if dock_r.clicked() {
            self.dock_right = !self.dock_right;
        }
        if close_r.clicked() {
            self.close();
            self.actions.push(DevAction::Close);
        }
    }

    // ── Elements ─────────────────────────────────────────────────────────────

    fn visible_nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        let mut hidden_below: Option<u32> = None;
        for n in &self.nodes {
            if let Some(d) = hidden_below {
                if n.depth > d {
                    continue;
                }
                hidden_below = None;
            }
            out.push(n);
            if self.collapsed.contains(&n.id) {
                hidden_below = Some(n.depth);
            }
        }
        out
    }

    fn elements(&mut self, ui: &mut egui::Ui, body: Rect) {
        // The tree / details divider can be dragged.
        let frac = self.el_split.clamp(0.2, 0.8);
        let split = if self.dock_right {
            body.height() * frac
        } else {
            body.width() * frac
        };
        let line = if self.dock_right {
            Rect::from_min_max(
                pos2(body.left(), body.top() + split - 3.0),
                pos2(body.right(), body.top() + split + 3.0),
            )
        } else {
            Rect::from_min_max(
                pos2(body.left() + split - 3.0, body.top()),
                pos2(body.left() + split + 3.0, body.bottom()),
            )
        };
        let total = if self.dock_right {
            body.height()
        } else {
            body.width()
        };
        self.dividers.push((0, line, !self.dock_right, total));
        let (tree_r, side_r) = if self.dock_right {
            (
                Rect::from_min_max(body.min, pos2(body.right(), body.top() + split)),
                Rect::from_min_max(pos2(body.left(), body.top() + split), body.max),
            )
        } else {
            (
                Rect::from_min_max(body.min, pos2(body.left() + split, body.bottom())),
                Rect::from_min_max(pos2(body.left() + split, body.top()), body.max),
            )
        };
        ui.painter().line_segment(
            if self.dock_right {
                [side_r.left_top(), side_r.right_top()]
            } else {
                [side_r.left_top(), side_r.left_bottom()]
            },
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );

        // The tree.
        ui.scope_builder(
            UiBuilder::new().max_rect(tree_r.shrink2(vec2(0.0, 6.0))),
            |ui| {
                if self.nodes.is_empty() {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            egui::RichText::new("Reading the page…")
                                .color(MUTED)
                                .size(12.5),
                        );
                    });
                    return;
                }
                let rows: Vec<Node> = self.visible_nodes().into_iter().cloned().collect();
                let mut tree_area = egui::ScrollArea::both()
                    .id_salt("lumox_dt_tree")
                    .auto_shrink([false, false]);
                // Picked on the page: bring its line into view.
                if self.reveal {
                    if let Some(i) = rows.iter().position(|n| Some(n.id) == self.selected) {
                        let y = (i as f32 * 24.0 - tree_r.height() * 0.35).max(0.0);
                        tree_area = tree_area.vertical_scroll_offset(y);
                        self.reveal = false;
                    }
                }
                // show_rows spaces rows by the item spacing of this ui: zero it
                // here, not only inside, or it under-counts the rows that fit.
                ui.spacing_mut().item_spacing.y = 0.0;
                tree_area.show_rows(ui, 24.0, rows.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for n in &rows[range] {
                        let (r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(tree_r.width()), 24.0),
                            Sense::click(),
                        );
                        let p = ui.painter();
                        let sel = self.selected == Some(n.id);
                        if sel {
                            p.rect_filled(
                                r,
                                CornerRadius::ZERO,
                                a(Color32::from_rgb(139, 92, 246), 51),
                            );
                            p.line_segment(
                                [r.left_top(), r.left_bottom()],
                                Stroke::new(2.0_f32, VIOLET),
                            );
                        } else if resp.hovered() {
                            p.rect_filled(
                                r,
                                CornerRadius::ZERO,
                                a(Color32::from_rgb(139, 92, 246), 31),
                            );
                        }
                        if resp.hovered() {
                            self.hovered = Some(n.id);
                        }
                        let x0 = r.left() + 16.0 + n.depth as f32 * 16.0;
                        if n.children > 0 {
                            let folded = self.collapsed.contains(&n.id);
                            let ar = Rect::from_center_size(
                                pos2(x0 + 5.0, r.center().y),
                                vec2(14.0, 20.0),
                            );
                            p.text(
                                ar.center(),
                                Align2::CENTER_CENTER,
                                if folded { "▸" } else { "▾" },
                                mono(11.0),
                                MUTED,
                            );
                            if resp.clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    if ar.expand(3.0).contains(pos) {
                                        if folded {
                                            self.collapsed.remove(&n.id);
                                        } else {
                                            self.collapsed.insert(n.id);
                                        }
                                        continue;
                                    }
                                }
                            }
                        }
                        let mut job = LayoutJob::default();
                        let fmt = |c: Color32| TextFormat {
                            font_id: mono(12.5),
                            color: c,
                            ..Default::default()
                        };
                        job.append("<", 0.0, fmt(TEXT_DIM));
                        job.append(&n.tag, 0.0, fmt(VIOLET_SOFT));
                        if !n.id_attr.is_empty() {
                            job.append(" id=\"", 0.0, fmt(TEXT_DIM));
                            job.append(&n.id_attr, 0.0, fmt(AMBER_SOFT));
                            job.append("\"", 0.0, fmt(TEXT_DIM));
                        }
                        if !n.class.is_empty() {
                            job.append(" class=\"", 0.0, fmt(TEXT_DIM));
                            job.append(&n.class, 0.0, fmt(CYAN));
                            job.append("\"", 0.0, fmt(TEXT_DIM));
                        }
                        job.append(">", 0.0, fmt(TEXT_DIM));
                        if !n.text.is_empty() {
                            job.append("  ", 0.0, fmt(TEXT));
                            job.append(&n.text, 0.0, fmt(Color32::from_rgb(212, 212, 216)));
                        }
                        let galley = ui.painter().layout_job(job);
                        ui.painter().galley(
                            pos2(x0 + 14.0, r.center().y - galley.size().y / 2.0),
                            galley,
                            TEXT,
                        );
                        resp.context_menu(|ui| {
                            if ui.button("Edit as HTML").clicked() {
                                self.selected = Some(n.id);
                                self.actions.push(DevAction::Inspect(n.id));
                                self.editing = Some(String::new());
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Copy element").clicked() {
                                self.actions.push(DevAction::CopyHtml(n.id));
                                ui.close();
                            }
                            if ui.button("Copy selector").clicked() {
                                self.actions.push(DevAction::CopySelector(n.id));
                                ui.close();
                            }
                            if !n.text.is_empty() && ui.button("Copy text").clicked() {
                                ui.ctx().copy_text(n.text.clone());
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Scroll into view").clicked() {
                                self.selected = Some(n.id);
                                self.actions.push(DevAction::Inspect(n.id));
                                ui.close();
                            }
                            if ui.button("Delete element").clicked() {
                                self.actions.push(DevAction::DeleteNode(n.id));
                                self.actions.push(DevAction::Snapshot);
                                ui.close();
                            }
                        });
                        if resp.double_clicked() {
                            self.selected = Some(n.id);
                            self.actions.push(DevAction::Inspect(n.id));
                            self.editing = Some(String::new());
                        } else if resp.clicked() && self.selected != Some(n.id) {
                            self.selected = Some(n.id);
                            self.editing = None;
                            self.edit_error = None;
                            self.actions.push(DevAction::Inspect(n.id));
                        }
                    }
                });
            },
        );

        // Details: box model + styles, or the HTML editor.
        ui.scope_builder(
            UiBuilder::new().max_rect(side_r.shrink2(vec2(16.0, 12.0))),
            |ui| {
                let Some(d) = self.details.clone() else {
                    ui.label(
                        egui::RichText::new("Select an element.")
                            .color(MUTED)
                            .size(12.5),
                    );
                    return;
                };
                ui.horizontal(|ui| {
                    let mut job = LayoutJob::default();
                    let fmt = |c: Color32| TextFormat {
                        font_id: mono(12.5),
                        color: c,
                        ..Default::default()
                    };
                    job.append(&d.tag, 0.0, fmt(VIOLET_SOFT));
                    if !d.id_attr.is_empty() {
                        job.append(&format!("#{}", d.id_attr), 0.0, fmt(AMBER_SOFT));
                    }
                    if !d.class.is_empty() {
                        job.append(
                            &format!(
                                ".{}",
                                d.class.split_whitespace().collect::<Vec<_>>().join(".")
                            ),
                            0.0,
                            fmt(CYAN),
                        );
                    }
                    job.append(
                        &format!("  {} × {}", d.w.round(), d.h.round()),
                        0.0,
                        fmt(MUTED),
                    );
                    ui.add(egui::Label::new(job).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.editing.is_none() && pill(ui, "✎ Edit as HTML", false).clicked() {
                            self.editing = Some(d.html.clone());
                            self.edit_error = None;
                        }
                    });
                });
                // A double-click asked for the editor before the HTML arrived.
                if matches!(&self.editing, Some(s) if s.is_empty()) && !d.html.is_empty() {
                    self.editing = Some(d.html.clone());
                }
                ui.add_space(10.0);
                if let Some(mut draft) = self.editing.take() {
                    ui.label(
                        egui::RichText::new("EDIT AS HTML · CTRL+ENTER APPLIES, ESC CANCELS")
                            .color(MUTED)
                            .size(10.5),
                    );
                    ui.add_space(4.0);
                    // The editor: a neon-rimmed box (the mockup's), scrolling inside.
                    let box_h = (side_r.height() - 130.0).max(90.0);
                    let (box_r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), box_h), Sense::hover());
                    let focused = ui.memory(|m| m.has_focus(Id::new("lumox_dt_html")));
                    let _ = focused;
                    neon_frame(ui.painter(), box_r, 10, true);
                    let edit = ui
                        .scope_builder(UiBuilder::new().max_rect(box_r.shrink(8.0)), |ui| {
                            ui.set_clip_rect(box_r.shrink(2.0));
                            egui::ScrollArea::vertical()
                                .id_salt("lumox_dt_edit")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut draft)
                                            .id(Id::new("lumox_dt_html"))
                                            .code_editor()
                                            .frame(egui::Frame::NONE)
                                            .font(mono(12.5))
                                            .desired_rows(6)
                                            .desired_width(f32::INFINITY),
                                    )
                                })
                                .inner
                        })
                        .inner;
                    // (Never ask about focus inside `ui.input`: both lock egui's
                    // context, and doing it nested froze Lumox.)
                    let editor_focused = edit.has_focus();
                    let (enter, escape, command) = ui.input(|i| {
                        (
                            i.key_pressed(egui::Key::Enter),
                            i.key_pressed(egui::Key::Escape),
                            i.modifiers.command,
                        )
                    });
                    let apply_keys = editor_focused && enter && command;
                    let cancel_keys = editor_focused && escape;
                    if let Some(err) = &self.edit_error {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(err).color(PINK_SOFT).size(12.0));
                    }
                    ui.add_space(8.0);
                    let mut keep = true;
                    ui.horizontal(|ui| {
                        if pill(ui, "Apply", true).clicked() || apply_keys {
                            if let Some(id) = self.selected {
                                self.actions.push(DevAction::ApplyHtml(id, draft.clone()));
                            }
                        }
                        if pill(ui, "Cancel", false).clicked() || cancel_keys {
                            keep = false;
                            self.edit_error = None;
                        }
                        ui.label(
                            egui::RichText::new(
                                "Changes the live page only; a reload brings the original back.",
                            )
                            .color(MUTED)
                            .size(11.5),
                        );
                    });
                    if keep {
                        self.editing = Some(draft);
                    }
                    return;
                }
                // The scroll area spans the whole pane (bar at its edge); the
                // content keeps its 16 px margins inside.
                let full = Rect::from_min_max(
                    pos2(side_r.left() + 1.0, ui.cursor().top()),
                    side_r.right_bottom(),
                );
                ui.scope_builder(UiBuilder::new().max_rect(full), |ui| {
                    ui.set_clip_rect(full);
                    egui::ScrollArea::vertical()
                        .id_salt("lumox_dt_side")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin {
                                    left: 15,
                                    right: 16,
                                    top: 0,
                                    bottom: 12,
                                })
                                .show(ui, |ui| {
                                    box_model(ui, &d);
                                    ui.add_space(12.0);
                                    egui::Frame::new()
                                        .fill(a(Color32::WHITE, 6))
                                        .stroke(Stroke::new(1.0_f32, a(Color32::WHITE, 15)))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(egui::Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new("COMPUTED STYLES")
                                                    .color(MUTED)
                                                    .size(10.5),
                                            );
                                            ui.add_space(4.0);
                                            for (k, v) in &d.styles {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    ui.label(
                                                        egui::RichText::new(k)
                                                            .font(mono(12.0))
                                                            .color(CYAN),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(":")
                                                            .font(mono(12.0))
                                                            .color(MUTED),
                                                    );
                                                    if let Some(c) = css_color(v) {
                                                        let (sw, _) = ui.allocate_exact_size(
                                                            vec2(10.0, 10.0),
                                                            Sense::hover(),
                                                        );
                                                        ui.painter().rect_filled(
                                                            sw,
                                                            CornerRadius::same(3),
                                                            c,
                                                        );
                                                        ui.painter().rect_stroke(
                                                            sw,
                                                            CornerRadius::same(3),
                                                            Stroke::new(
                                                                1.0_f32,
                                                                a(Color32::WHITE, 64),
                                                            ),
                                                            StrokeKind::Inside,
                                                        );
                                                    }
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(v)
                                                                .font(mono(12.0))
                                                                .color(TEXT),
                                                        )
                                                        .truncate(),
                                                    );
                                                });
                                            }
                                        });
                                });
                        });
                });
            },
        );
    }

    // ── Console ──────────────────────────────────────────────────────────────

    fn console(&mut self, ui: &mut egui::Ui, body: Rect) {
        let entries = self.data.console.clone();
        let count = |f: &dyn Fn(Level) -> bool| entries.iter().filter(|e| f(e.level)).count();
        let errors = count(&|l| l == Level::Error);
        let warns = count(&|l| l == Level::Warn);
        let logs = count(&|l| matches!(l, Level::Log | Level::Info | Level::Debug));
        let bar = Rect::from_min_size(body.min, vec2(body.width(), 40.0));
        ui.scope_builder(
            UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 7.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    for (f, label, n, dot) in [
                        (ConsoleFilter::All, "All", entries.len(), VIOLET),
                        (ConsoleFilter::Errors, "Errors", errors, PINK),
                        (ConsoleFilter::Warnings, "Warnings", warns, AMBER),
                        (ConsoleFilter::Logs, "Logs", logs, TEXT_DIM),
                    ] {
                        if chip(
                            ui,
                            &format!("{label} {n}"),
                            self.console_filter == f,
                            Some(dot),
                        )
                        .clicked()
                        {
                            self.console_filter = f;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if chip(ui, "Clear", false, None).clicked() {
                            self.actions.push(DevAction::ClearConsole);
                        }
                    });
                });
            },
        );
        let input_r = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.0), body.max);
        let list_r = Rect::from_min_max(
            pos2(body.left(), bar.bottom()),
            pos2(body.right(), input_r.top()),
        );
        let p = ui.painter();
        p.line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );
        p.line_segment(
            [input_r.left_top(), input_r.right_top()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 18)),
        );

        let shown: Vec<&ConsoleEntry> = entries
            .iter()
            .filter(|e| match self.console_filter {
                ConsoleFilter::All => true,
                ConsoleFilter::Errors => e.level == Level::Error,
                ConsoleFilter::Warnings => e.level == Level::Warn,
                ConsoleFilter::Logs => !matches!(e.level, Level::Error | Level::Warn),
            })
            .collect();
        let mut open: Option<(String, u32)> = None;
        let mut clear_console = false;
        ui.scope_builder(UiBuilder::new().max_rect(list_r), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("lumox_dt_console")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if shown.is_empty() {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No messages yet.")
                                    .color(MUTED)
                                    .size(12.5),
                            );
                        });
                    }
                    for e in shown.iter().copied() {
                        let (icon, ic, tc, bg) = match e.level {
                            Level::Error => {
                                ("×", PINK, PINK_SOFT, a(Color32::from_rgb(236, 72, 153), 26))
                            }
                            Level::Warn => (
                                "!",
                                AMBER,
                                AMBER_SOFT,
                                a(Color32::from_rgb(245, 158, 11), 18),
                            ),
                            Level::Info => ("i", CYAN, TEXT, Color32::TRANSPARENT),
                            Level::Debug => ("·", MUTED, TEXT_DIM, Color32::TRANSPARENT),
                            Level::Input => (
                                "›",
                                Color32::from_rgb(139, 92, 246),
                                VIOLET_SOFT,
                                Color32::TRANSPARENT,
                            ),
                            Level::Output => (
                                "‹",
                                Color32::from_rgb(34, 211, 238),
                                TEXT,
                                Color32::TRANSPARENT,
                            ),
                            Level::Log => ("•", TEXT_DIM, TEXT, Color32::TRANSPARENT),
                        };
                        egui::Frame::new()
                            .fill(bg)
                            .inner_margin(egui::Margin::symmetric(16, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    ui.add_sized(
                                        vec2(14.0, 18.0),
                                        egui::Label::new(
                                            egui::RichText::new(icon)
                                                .font(mono(12.5))
                                                .color(ic)
                                                .strong(),
                                        ),
                                    );
                                    let src_w = e
                                        .source
                                        .as_ref()
                                        .map(|(f, l)| {
                                            (f.len() + l.to_string().len() + 1) as f32 * 7.0 + 8.0
                                        })
                                        .unwrap_or(0.0);
                                    let msg_w = (ui.available_width() - src_w).max(80.0);
                                    ui.allocate_ui(vec2(msg_w, 18.0), |ui| {
                                        let label = ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&e.message)
                                                    .font(mono(12.5))
                                                    .color(tc),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                        label.context_menu(|ui| {
                                            if ui.button("Copy message").clicked() {
                                                ui.ctx().copy_text(e.message.clone());
                                                ui.close();
                                            }
                                            if ui.button("Copy all messages").clicked() {
                                                let all: Vec<String> = entries
                                                    .iter()
                                                    .map(|e| e.message.clone())
                                                    .collect();
                                                ui.ctx().copy_text(all.join("\n"));
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Clear console").clicked() {
                                                clear_console = true;
                                                ui.close();
                                            }
                                        });
                                    });
                                    if let Some((file, line)) = &e.source {
                                        let name = file.rsplit('/').next().unwrap_or(file);
                                        let l = ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!("{name}:{line}"))
                                                    .font(mono(11.0))
                                                    .color(CYAN)
                                                    .underline(),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if l.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                            open = Some((file.clone(), *line));
                                        }
                                    }
                                });
                            });
                        ui.painter().line_segment(
                            [
                                pos2(list_r.left(), ui.cursor().top()),
                                pos2(list_r.right(), ui.cursor().top()),
                            ],
                            Stroke::new(1.0_f32, a(Color32::WHITE, 8)),
                        );
                    }
                });
        });
        if let Some((file, line)) = open {
            self.open_source(&file, Some(line));
        }
        if clear_console {
            self.actions.push(DevAction::ClearConsole);
        }

        ui.scope_builder(
            UiBuilder::new().max_rect(input_r.shrink2(vec2(14.0, 7.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new("›")
                            .font(mono(15.0))
                            .color(Color32::from_rgb(139, 92, 246)),
                    );
                    let w = ui.available_width();
                    let edit = neon_input(
                        ui,
                        Id::new("lumox_dt_js"),
                        &mut self.console_input,
                        "Run JavaScript in this page (try 6 * 7 or document.title)",
                        vec2(w, 30.0),
                        8,
                        mono(12.5),
                    );
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let code = std::mem::take(&mut self.console_input);
                        if !code.trim().is_empty() {
                            self.console_history.push(code.clone());
                            self.actions.push(DevAction::Run(code));
                            self.console_filter = ConsoleFilter::All;
                        }
                        edit.request_focus();
                    }
                    if edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                        if let Some(last) = self.console_history.last() {
                            self.console_input = last.clone();
                        }
                    }
                });
            },
        );
    }

    // ── Sources ──────────────────────────────────────────────────────────────

    fn sources(&mut self, ui: &mut egui::Ui, body: Rect, now: f64) {
        let list_w = self
            .src_list_w
            .clamp(140.0, (body.width() - 220.0).max(140.0));
        self.src_list_w = list_w;
        self.dividers.push((
            1,
            Rect::from_min_max(
                pos2(body.left() + list_w - 3.0, body.top()),
                pos2(body.left() + list_w + 3.0, body.bottom()),
            ),
            true,
            body.width(),
        ));
        let list_r = Rect::from_min_max(body.min, pos2(body.left() + list_w, body.bottom()));
        let code_r = Rect::from_min_max(pos2(list_r.right(), body.top()), body.max);
        ui.painter().line_segment(
            [code_r.left_top(), code_r.left_bottom()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );

        // Files grouped by site: the page, then everything it loaded.
        let mut groups: BTreeMap<(bool, String), Vec<NetEntry>> = BTreeMap::new();
        let mut seen = std::collections::HashSet::new();
        for e in &self.data.network {
            if !matches!(e.kind, "doc" | "css" | "js") || !seen.insert(e.url.clone()) {
                continue;
            }
            let host = host_of(&e.url);
            let own = host == self.data.host || host.ends_with(&format!(".{}", self.data.host));
            groups.entry((!own, host)).or_default().push(e.clone());
        }
        if self.source_url.is_none() {
            if let Some(first) = self.data.network.iter().find(|e| e.kind == "doc") {
                let url = first.url.clone();
                self.open_source(&url, None);
            }
        }
        ui.scope_builder(
            UiBuilder::new().max_rect(list_r.shrink2(vec2(0.0, 6.0))),
            |ui| {
                ui.set_clip_rect(list_r);
                egui::ScrollArea::vertical()
                    .id_salt("lumox_dt_files")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for ((_, host), files) in &groups {
                            let blocked_site = files.iter().all(|f| f.blocked.is_some());
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(egui::RichText::new("◎").color(TEXT_DIM).size(11.0));
                                let host_label = if host.is_empty() {
                                    "This page (inline)"
                                } else {
                                    host.as_str()
                                };
                                ui.label(egui::RichText::new(host_label).size(12.0).color(
                                    if blocked_site {
                                        MUTED
                                    } else {
                                        Color32::from_rgb(212, 212, 216)
                                    },
                                ));
                                if blocked_site {
                                    ui.label(
                                        egui::RichText::new("Shields")
                                            .size(10.0)
                                            .color(Color32::from_rgb(249, 168, 212)),
                                    );
                                }
                            });
                            for f in files {
                                let on = self.source_url.as_deref() == Some(f.url.as_str());
                                let (r, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 26.0),
                                    if f.blocked.is_some() {
                                        Sense::hover()
                                    } else {
                                        Sense::click()
                                    },
                                );
                                let p = ui.painter();
                                if on {
                                    p.rect_filled(
                                        r,
                                        CornerRadius::ZERO,
                                        a(Color32::from_rgb(139, 92, 246), 51),
                                    );
                                    p.line_segment(
                                        [r.left_top(), r.left_bottom()],
                                        Stroke::new(2.0_f32, VIOLET),
                                    );
                                } else if resp.hovered() {
                                    p.rect_filled(
                                        r,
                                        CornerRadius::ZERO,
                                        a(Color32::from_rgb(139, 92, 246), 31),
                                    );
                                }
                                let (tag, tc) = match f.kind {
                                    "doc" => ("HTML", ORANGE),
                                    "css" => ("CSS", CYAN),
                                    _ => ("JS", YELLOW),
                                };
                                let blocked = f.blocked.is_some();
                                p.text(
                                    pos2(r.left() + 36.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    tag,
                                    FontId::proportional(9.5),
                                    if blocked { MUTED } else { tc },
                                );
                                let name = file_name(&f.url);
                                let p = p.with_clip_rect(
                                    Rect::from_min_max(
                                        r.min,
                                        pos2(list_r.right() - 8.0, r.bottom()),
                                    )
                                    .intersect(p.clip_rect()),
                                );
                                let nr = p.text(
                                    pos2(r.left() + 70.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    &name,
                                    mono(12.0),
                                    if blocked {
                                        MUTED
                                    } else if on {
                                        Color32::from_rgb(244, 244, 245)
                                    } else {
                                        Color32::from_rgb(212, 212, 216)
                                    },
                                );
                                if blocked {
                                    p.line_segment(
                                        [
                                            pos2(nr.left(), r.center().y),
                                            pos2(
                                                nr.right().min(list_r.right() - 8.0),
                                                r.center().y,
                                            ),
                                        ],
                                        Stroke::new(1.0_f32, MUTED),
                                    );
                                }
                                if resp.clicked() {
                                    let url = f.url.clone();
                                    self.open_source(&url, None);
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Copy address").clicked() {
                                        ui.ctx().copy_text(f.url.clone());
                                        ui.close();
                                    }
                                    if ui.button("Open in new tab").clicked() {
                                        self.actions.push(DevAction::OpenUrl(f.url.clone()));
                                        ui.close();
                                    }
                                });
                            }
                            ui.add_space(4.0);
                        }
                    });
            },
        );

        // The code.
        let head = Rect::from_min_size(code_r.min, vec2(code_r.width(), 38.0));
        ui.painter().line_segment(
            [head.left_bottom(), head.right_bottom()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );
        let Some(url) = self.source_url.clone() else {
            return;
        };
        let text = self.source_text.get(&url).cloned();
        // Buttons on the right; the address (shortened) gets the rest.
        let inner = head.shrink2(vec2(14.0, 6.0));
        let buttons_w = 230.0_f32.min(inner.width() * 0.5);
        let label_r = Rect::from_min_max(
            inner.min,
            pos2(inner.right() - buttons_w - 10.0, inner.bottom()),
        );
        let buttons_r = Rect::from_min_max(pos2(inner.right() - buttons_w, inner.top()), inner.max);
        ui.scope_builder(UiBuilder::new().max_rect(label_r), |ui| {
            ui.set_clip_rect(label_r);
            ui.horizontal_centered(|ui| {
                let shown = display_url(&url);
                let meta = match &text {
                    Some(Ok(t)) => format!("{} · {}", kind_label(&url), human_size(t.len() as u64)),
                    _ => String::new(),
                };
                let meta_w = if meta.is_empty() { 0.0 } else { 110.0 };
                ui.allocate_ui(vec2((label_r.width() - meta_w).max(60.0), 24.0), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(shown).font(mono(12.0)).color(TEXT))
                            .truncate(),
                    )
                    .on_hover_text(url.chars().take(300).collect::<String>());
                });
                if !meta.is_empty() {
                    ui.label(egui::RichText::new(meta).size(11.0).color(MUTED));
                }
            });
        });
        ui.scope_builder(UiBuilder::new().max_rect(buttons_r), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if now - self.copied_at < 1.5 {
                    "Copied"
                } else {
                    "Copy"
                };
                if chip(ui, label, false, None).clicked() {
                    if let Some(Ok(t)) = &text {
                        ui.ctx().copy_text(t.clone());
                        self.copied_at = now;
                    }
                }
                if chip(ui, "{ } Pretty print", self.pretty, None).clicked() {
                    self.pretty = !self.pretty;
                }
            });
        });
        let view = Rect::from_min_max(pos2(code_r.left(), head.bottom()), code_r.max);
        ui.scope_builder(
            UiBuilder::new().max_rect(view.shrink2(vec2(0.0, 6.0))),
            |ui| {
                ui.set_clip_rect(view);
                match text {
                    None => {
                        ui.label(egui::RichText::new("   Loading…").color(MUTED).size(12.5));
                    }
                    Some(Err(e)) => {
                        ui.label(
                            egui::RichText::new(format!("   Couldn't load this file: {e}"))
                                .color(PINK_SOFT)
                                .size(12.5),
                        );
                    }
                    Some(Ok(t)) => {
                        let lang = lang_of(&url);
                        let shown = if self.pretty {
                            pretty_print(&t, lang)
                        } else {
                            t
                        };
                        let lines: Vec<&str> = shown.lines().collect();
                        let longest = lines
                            .iter()
                            .map(|l| l.chars().count().min(LINE_CAP))
                            .max()
                            .unwrap_or(0);
                        let content_w = (78.0 + longest as f32 * 7.6).max(view.width());
                        let target = self.source_line;
                        let scroll_to = target.map(|l| (l.saturating_sub(4)) as f32 * 21.0);
                        let mut area = egui::ScrollArea::both()
                            .id_salt("lumox_dt_code")
                            .auto_shrink([false, false]);
                        if let Some(y) = scroll_to {
                            area = area.vertical_scroll_offset(y);
                            self.source_line = None;
                        }
                        ui.spacing_mut().item_spacing.y = 0.0;
                        area.show_rows(ui, 21.0, lines.len(), |ui, range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for i in range {
                                let n = i as u32 + 1;
                                let (r, row) =
                                    ui.allocate_exact_size(vec2(content_w, 21.0), Sense::click());
                                row.context_menu(|ui| {
                                    if ui.button("Copy line").clicked() {
                                        ui.ctx().copy_text(lines[i].to_string());
                                        ui.close();
                                    }
                                    if ui.button("Copy file").clicked() {
                                        ui.ctx().copy_text(shown.clone());
                                        ui.close();
                                    }
                                    if ui.button("Copy address").clicked() {
                                        ui.ctx().copy_text(url.clone());
                                        ui.close();
                                    }
                                });
                                let p = ui.painter();
                                if target == Some(n) {
                                    p.rect_filled(
                                        r,
                                        CornerRadius::ZERO,
                                        a(Color32::from_rgb(236, 72, 153), 20),
                                    );
                                    p.line_segment(
                                        [r.left_top(), r.left_bottom()],
                                        Stroke::new(3.0_f32, Color32::from_rgb(236, 72, 153)),
                                    );
                                }
                                p.text(
                                    pos2(r.left() + 46.0, r.center().y),
                                    Align2::RIGHT_CENTER,
                                    n.to_string(),
                                    mono(12.0),
                                    if target == Some(n) { PINK } else { FAINT },
                                );
                                let line = lines[i];
                                let clipped: String = line.chars().take(LINE_CAP).collect();
                                let galley = p.layout_job(highlight(&clipped, lang));
                                p.galley(
                                    pos2(r.left() + 62.0, r.center().y - galley.size().y / 2.0),
                                    galley,
                                    TEXT,
                                );
                            }
                        });
                    }
                }
            },
        );
    }

    // ── Network ──────────────────────────────────────────────────────────────

    fn network(&mut self, ui: &mut egui::Ui, body: Rect) {
        let entries = self.data.network.clone();
        let bar = Rect::from_min_size(body.min, vec2(body.width(), 40.0));
        ui.scope_builder(
            UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 7.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    for (f, label) in [
                        (NetFilter::All, "All"),
                        (NetFilter::Doc, "Doc"),
                        (NetFilter::Css, "CSS"),
                        (NetFilter::Js, "JS"),
                        (NetFilter::Img, "Img"),
                        (NetFilter::Font, "Font"),
                        (NetFilter::Fetch, "Fetch/XHR"),
                        (NetFilter::Blocked, "Blocked"),
                    ] {
                        if chip(ui, label, self.net_filter == f, None).clicked() {
                            self.net_filter = f;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if chip(ui, "Clear", false, None).clicked() {
                            self.actions.push(DevAction::ClearNetwork);
                        }
                        if chip(ui, "Keep on reload", self.preserve, None).clicked() {
                            self.preserve = !self.preserve;
                            self.actions.push(DevAction::SetPreserveLog(self.preserve));
                        }
                        neon_input(
                            ui,
                            Id::new("lumox_dt_netq"),
                            &mut self.net_query,
                            "Filter by URL",
                            vec2(190.0, 26.0),
                            13,
                            mono(11.5),
                        );
                    });
                });
            },
        );
        ui.painter().line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );

        let details_w = if self.net_selected.is_some() && body.width() > 560.0 {
            self.net_detail_w
                .clamp(240.0, (body.width() - 300.0).max(240.0))
        } else {
            0.0
        };
        if details_w > 0.0 {
            let x = body.right() - details_w;
            self.net_detail_w = details_w;
            self.dividers.push((
                2,
                Rect::from_min_max(pos2(x - 3.0, bar.bottom()), pos2(x + 3.0, body.bottom())),
                true,
                body.width(),
            ));
        }
        let table = Rect::from_min_max(
            pos2(body.left(), bar.bottom()),
            pos2(body.right() - details_w, body.bottom() - 28.0),
        );
        let foot = Rect::from_min_max(
            pos2(body.left(), body.bottom() - 28.0),
            pos2(body.right() - details_w, body.bottom()),
        );
        let q = self.net_query.to_lowercase();
        let rows: Vec<&NetEntry> = entries
            .iter()
            .filter(|e| q.is_empty() || e.url.to_lowercase().contains(&q))
            .filter(|e| match self.net_filter {
                NetFilter::All => true,
                NetFilter::Doc => e.kind == "doc",
                NetFilter::Css => e.kind == "css",
                NetFilter::Js => e.kind == "js",
                NetFilter::Img => e.kind == "img",
                NetFilter::Font => e.kind == "font",
                NetFilter::Fetch => e.kind == "fetch",
                NetFilter::Blocked => e.blocked.is_some(),
            })
            .collect();
        let end = entries
            .iter()
            .map(|e| e.start_ms + e.duration_ms.unwrap_or(40.0))
            .fold(1.0_f64, f64::max);
        // Columns: name, status, type, domain, size, time, waterfall.
        let w = table.width() - 32.0;
        let cols = [w * 0.27, 64.0, 56.0, w * 0.17, 70.0, 64.0];
        let used: f32 = cols.iter().sum::<f32>() + 6.0 * 10.0;
        let wf = (w - used).max(60.0);
        let head = Rect::from_min_size(table.min, vec2(table.width(), 28.0));
        {
            let p = ui.painter();
            let mut x = head.left() + 16.0;
            for (i, label) in [
                "NAME",
                "STATUS",
                "TYPE",
                "DOMAIN",
                "SIZE",
                "TIME",
                "WATERFALL",
            ]
            .iter()
            .enumerate()
            {
                let cw = if i < 6 { cols[i] } else { wf };
                let right = i == 4 || i == 5;
                p.text(
                    pos2(if right { x + cw } else { x }, head.center().y),
                    if right {
                        Align2::RIGHT_CENTER
                    } else {
                        Align2::LEFT_CENTER
                    },
                    *label,
                    FontId::proportional(10.5),
                    MUTED,
                );
                x += cw + 10.0;
            }
            p.line_segment(
                [head.left_bottom(), head.right_bottom()],
                Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
            );
        }
        let list = Rect::from_min_max(pos2(table.left(), head.bottom()), table.max);
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .id_salt("lumox_dt_net")
                .auto_shrink([false, false])
                .show_rows(ui, 26.0, rows.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for e in &rows[range] {
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(list.width(), 26.0), Sense::click());
                        let p = ui.painter();
                        let on = self.net_selected.as_deref() == Some(e.url.as_str());
                        if on {
                            p.rect_filled(
                                r,
                                CornerRadius::ZERO,
                                a(Color32::from_rgb(139, 92, 246), 51),
                            );
                            p.line_segment(
                                [r.left_top(), r.left_bottom()],
                                Stroke::new(2.0_f32, VIOLET),
                            );
                        } else if resp.hovered() {
                            p.rect_filled(
                                r,
                                CornerRadius::ZERO,
                                a(Color32::from_rgb(139, 92, 246), 31),
                            );
                        }
                        let blocked = e.blocked.is_some();
                        let font = mono(12.0);
                        let cy = r.center().y;
                        let mut x = r.left() + 16.0;
                        let clip = |p: &egui::Painter,
                                    x: f32,
                                    w: f32,
                                    s: &str,
                                    c: Color32,
                                    right: bool| {
                            let p = p.with_clip_rect(Rect::from_min_max(
                                pos2(x, r.top()),
                                pos2(x + w, r.bottom()),
                            ));
                            let rr = p.text(
                                pos2(if right { x + w } else { x }, cy),
                                if right {
                                    Align2::RIGHT_CENTER
                                } else {
                                    Align2::LEFT_CENTER
                                },
                                s,
                                font.clone(),
                                c,
                            );
                            rr
                        };
                        let name = file_name(&e.url);
                        let nr = clip(
                            p,
                            x,
                            cols[0],
                            &name,
                            if blocked { TEXT_DIM } else { TEXT },
                            false,
                        );
                        if blocked {
                            p.line_segment(
                                [pos2(nr.left(), cy), pos2(nr.right().min(x + cols[0]), cy)],
                                Stroke::new(1.0_f32, TEXT_DIM),
                            );
                        }
                        x += cols[0] + 10.0;
                        let (status, sc) = match (e.blocked, e.status) {
                            (Some(_), _) => ("blocked".to_string(), PINK),
                            (None, Some(s)) if s >= 400 => (s.to_string(), PINK),
                            (None, Some(s)) if s > 0 => (s.to_string(), GREEN),
                            _ => ("—".to_string(), TEXT_DIM),
                        };
                        clip(p, x, cols[1], &status, sc, false);
                        x += cols[1] + 10.0;
                        clip(p, x, cols[2], e.kind, kind_color(e.kind), false);
                        x += cols[2] + 10.0;
                        clip(p, x, cols[3], &host_of(&e.url), TEXT_DIM, false);
                        x += cols[3] + 10.0;
                        let size = if blocked {
                            "—".into()
                        } else {
                            e.size.map(human_size).unwrap_or_else(|| "—".into())
                        };
                        clip(p, x, cols[4], &size, TEXT_DIM, true);
                        x += cols[4] + 10.0;
                        let time = if blocked {
                            "—".into()
                        } else {
                            e.duration_ms
                                .map(|d| format!("{} ms", d.round()))
                                .unwrap_or_else(|| "—".into())
                        };
                        clip(p, x, cols[5], &time, TEXT_DIM, true);
                        x += cols[5] + 10.0;
                        let track = Rect::from_min_size(pos2(x, cy - 4.0), vec2(wf, 8.0));
                        p.rect_filled(track, CornerRadius::same(4), a(Color32::WHITE, 8));
                        let left = (e.start_ms / end) as f32 * wf;
                        let width = if blocked {
                            3.0
                        } else {
                            ((e.duration_ms.unwrap_or(40.0) / end) as f32 * wf).max(3.0)
                        };
                        let seg = Rect::from_min_size(
                            pos2(track.left() + left.min(wf - 3.0), track.top()),
                            vec2(width.min(wf - left).max(3.0), 8.0),
                        );
                        if blocked {
                            p.rect_filled(seg, CornerRadius::same(4), PINK);
                        } else {
                            crate::ui::gradient_rect(
                                p,
                                seg,
                                4.0,
                                90.0,
                                &[
                                    Color32::from_rgb(34, 211, 238),
                                    Color32::from_rgb(139, 92, 246),
                                ],
                            );
                        }
                        if resp.clicked() {
                            self.net_selected = if on { None } else { Some(e.url.clone()) };
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Copy address").clicked() {
                                ui.ctx().copy_text(e.url.clone());
                                ui.close();
                            }
                            if ui.button("Open in new tab").clicked() {
                                self.actions.push(DevAction::OpenUrl(e.url.clone()));
                                ui.close();
                            }
                            if matches!(e.kind, "doc" | "css" | "js")
                                && e.blocked.is_none()
                                && ui.button("Open in Sources").clicked()
                            {
                                let url = e.url.clone();
                                self.open_source(&url, None);
                                ui.close();
                            }
                            if ui.button("Show details").clicked() {
                                self.net_selected = Some(e.url.clone());
                                ui.close();
                            }
                        });
                    }
                });
        });
        // Summary.
        let blocked = entries.iter().filter(|e| e.blocked.is_some()).count();
        let bytes: u64 = entries.iter().filter_map(|e| e.size).sum();
        let mut summary = format!(
            "{} requests     {} transferred     ",
            entries.len(),
            human_size(bytes)
        );
        if let Some((dcl, load)) = self.data.page_timing {
            summary.push_str(&format!(
                "DOMContentLoaded {:.2} s     Load {:.2} s",
                dcl / 1000.0,
                load / 1000.0
            ));
        }
        let p = ui.painter();
        p.line_segment(
            [foot.left_top(), foot.right_top()],
            Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
        );
        let sr = p.text(
            pos2(foot.left() + 16.0, foot.center().y),
            Align2::LEFT_CENTER,
            summary,
            FontId::proportional(11.5),
            TEXT_DIM,
        );
        if blocked > 0 {
            p.text(
                pos2(sr.right() + 18.0, foot.center().y),
                Align2::LEFT_CENTER,
                format!("{blocked} blocked by Shields"),
                FontId::proportional(11.5),
                Color32::from_rgb(249, 168, 212),
            );
        }

        // Details of the selected request.
        if details_w > 0.0 {
            let Some(e) = self
                .net_selected
                .as_ref()
                .and_then(|u| entries.iter().find(|e| &e.url == u))
                .cloned()
            else {
                return;
            };
            let d = Rect::from_min_max(pos2(body.right() - details_w, bar.bottom()), body.max);
            ui.painter().line_segment(
                [d.left_top(), d.left_bottom()],
                Stroke::new(1.0_f32, a(Color32::WHITE, 15)),
            );
            let d_in = Rect::from_min_max(pos2(d.left() + 1.0, d.top()), d.max);
            ui.scope_builder(UiBuilder::new().max_rect(d_in), |ui| {
                ui.set_clip_rect(d_in);
                egui::ScrollArea::vertical().id_salt("lumox_dt_req").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 15, right: 16, top: 12, bottom: 12 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(file_name(&e.url)).font(mono(12.5)).color(Color32::from_rgb(244, 244, 245))).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if chip(ui, "✕", false, None).clicked() {
                                self.net_selected = None;
                            }
                        });
                    });
                    if let Some(why) = e.blocked {
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .fill(a(Color32::from_rgb(236, 72, 153), 26))
                            .stroke(Stroke::new(1.0_f32, a(Color32::from_rgb(236, 72, 153), 102)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new(format!("Blocked by Lumox Shields ({why}). It was never sent.")).color(PINK_SOFT).size(12.0));
                            });
                    }
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("GENERAL").color(MUTED).size(10.5));
                    let rows = [
                        ("URL", e.url.clone()),
                        ("Type", e.kind.to_string()),
                        ("Status", match (e.blocked, e.status) {
                            (Some(_), _) => "Not sent (blocked)".into(),
                            (None, Some(s)) if s > 0 => s.to_string(),
                            _ => "—".into(),
                        }),
                        ("Initiator", e.initiator.clone().unwrap_or_else(|| if e.kind == "doc" { "Navigation".into() } else { "—".into() })),
                        ("Size", e.size.map(human_size).unwrap_or_else(|| "—".into())),
                        ("Started", format!("{} ms", e.start_ms.round())),
                        ("Took", e.duration_ms.map(|d| format!("{} ms", d.round())).unwrap_or_else(|| "—".into())),
                    ];
                    for (k, v) in rows {
                        ui.label(egui::RichText::new(k).font(mono(11.0)).color(CYAN));
                        ui.add(
                            egui::Label::new(egui::RichText::new(v).font(mono(11.5)).color(TEXT))
                                .wrap()
                                .selectable(true),
                        );
                        ui.add_space(4.0);
                    }
                    ui.add_space(10.0);
                    if chip(ui, "Open in Sources", false, None).clicked() && matches!(e.kind, "doc" | "css" | "js") && e.blocked.is_none() {
                        let url = e.url.clone();
                        self.open_source(&url, None);
                    }
                    });
                });
            });
        }
    }

    // ── Privacy & Security ───────────────────────────────────────────────────

    fn privacy(&mut self, ui: &mut egui::Ui, body: Rect, now: f64) {
        let net = self.data.network.clone();
        let https = net
            .iter()
            .filter(|e| e.url.starts_with("https://") || e.url.starts_with("wss://"))
            .count();
        let insecure = net
            .iter()
            .filter(|e| e.url.starts_with("http://") || e.url.starts_with("ws://"))
            .count();
        let page_secure = self.data.page_url.starts_with("https://") && !self.data.cert_error;
        let own = self.data.host.clone();
        // host -> (requests, blocked)
        let mut hosts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for e in &net {
            let h = host_of(&e.url);
            if h.is_empty() {
                continue;
            }
            let entry = hosts.entry(h).or_default();
            entry.0 += 1;
            if e.blocked.is_some() {
                entry.1 += 1;
            }
        }
        let blocked: Vec<&NetEntry> = net.iter().filter(|e| e.blocked.is_some()).collect();

        // Masonry: columns of cards, each card as tall as its content, each new
        // card going into the shortest column (heights from the last frame).
        let gap = 12.0;
        let full = Rect::from_min_max(pos2(body.left(), body.top() + 1.0), body.max);
        let inner_w = full.width() - 32.0 - 14.0;
        let cols = if inner_w >= 900.0 {
            3
        } else if inner_w >= 560.0 {
            2
        } else {
            1
        };
        let col_w = ((inner_w - gap * (cols as f32 - 1.0)) / cols as f32).max(200.0);
        let scroll_id = Id::new("lumox_dt_priv");
        let heights: Vec<f32> = (0..5)
            .map(|k| {
                ui.ctx()
                    .data(|d| d.get_temp(scroll_id.with(("h", k, cols))))
                    .unwrap_or(160.0)
            })
            .collect();
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); cols];
        let mut col_h = vec![0.0_f32; cols];
        for (k, h) in heights.iter().enumerate() {
            let c = (0..cols)
                .min_by(|a, b| {
                    col_h[*a]
                        .partial_cmp(&col_h[*b])
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or(0);
            columns[c].push(k);
            col_h[c] += h + gap;
        }
        ui.scope_builder(UiBuilder::new().max_rect(full), |ui| {
            ui.set_clip_rect(full);
            egui::ScrollArea::vertical()
                .id_salt(scroll_id)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 16,
                            right: 16,
                            top: 14,
                            bottom: 14,
                        })
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for column in &columns {
                                    ui.allocate_ui_with_layout(
                                        vec2(col_w, 0.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(col_w);
                                            ui.spacing_mut().item_spacing.y = gap;
                                            for &k in column {
                                                let h = egui::Frame::new()
                                                    .fill(a(Color32::WHITE, 6))
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        a(Color32::WHITE, 18),
                                                    ))
                                                    .corner_radius(CornerRadius::same(12))
                                                    .inner_margin(egui::Margin::symmetric(14, 12))
                                                    .show(ui, |ui| {
                                                        ui.set_width(col_w - 28.0);
                                                        ui.spacing_mut().item_spacing.y = 8.0;
                                                        match k {
                                                            0 => self.card_connection(
                                                                ui,
                                                                page_secure,
                                                                insecure,
                                                                https,
                                                                &own,
                                                            ),
                                                            1 => self
                                                                .card_shields(ui, &blocked, &hosts),
                                                            2 => self.card_storage(ui, now),
                                                            3 => self.card_sites(ui, &hosts, &own),
                                                            _ => self.card_permissions(ui),
                                                        }
                                                    })
                                                    .response
                                                    .rect
                                                    .height();
                                                let key = scroll_id.with(("h", k, cols));
                                                let old: f32 = ui
                                                    .ctx()
                                                    .data(|d| d.get_temp(key))
                                                    .unwrap_or(0.0);
                                                if (old - h).abs() > 0.5 {
                                                    ui.ctx().data_mut(|d| d.insert_temp(key, h));
                                                    ui.ctx().request_repaint();
                                                }
                                            }
                                        },
                                    );
                                }
                            });
                        });
                });
        });
    }

    fn card_connection(
        &mut self,
        ui: &mut egui::Ui,
        secure: bool,
        insecure: usize,
        https: usize,
        host: &str,
    ) {
        let ok = secure && insecure == 0;
        card_title(
            ui,
            if ok {
                CardIcon::Lock
            } else {
                CardIcon::Warning
            },
            "Connection",
            if ok { GREEN } else { AMBER },
        );
        ui.label(
            egui::RichText::new(if ok {
                "Secure (HTTPS)"
            } else if secure {
                "Secure page, some insecure content"
            } else if self.data.cert_error {
                "Not secure (certificate isn't valid)"
            } else {
                "Not secure (HTTP)"
            })
            .size(12.5)
            .color(if ok { GREEN } else { AMBER }),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(if ok {
                    format!("Everything on this page came over an encrypted connection to {host}. No mixed content.")
                } else if self.data.cert_error {
                    format!("{host} sent a certificate Lumox couldn't verify (expired, revoked, self-signed or for another address), so this connection can't be trusted.")
                } else {
                    "Some of what this page loads isn't encrypted, so it can be read or changed on the way.".to_string()
                })
                .size(12.0)
                .color(TEXT_DIM),
            )
            .wrap(),
        );
        kv(ui, "HTTPS requests", &https.to_string());
        kv(ui, "Insecure (http)", &insecure.to_string());
    }

    fn card_shields(
        &mut self,
        ui: &mut egui::Ui,
        blocked: &[&NetEntry],
        hosts: &BTreeMap<String, (usize, usize)>,
    ) {
        let on = self.data.shields_on;
        let mut flip = false;
        split_row(
            ui,
            24.0,
            |ui| card_title(ui, CardIcon::Shield, "Shields on this page", VIOLET),
            48.0,
            |ui| flip = switch(ui, Id::new("lumox_dt_shields"), on).clicked(),
        );
        if flip {
            self.actions.push(DevAction::SetShields(!on));
        }
        if !on {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Off for this site: ads and trackers load. Reload the page to apply.",
                    )
                    .size(12.5)
                    .color(AMBER),
                )
                .wrap(),
            );
            return;
        }
        let ads = blocked.iter().filter(|e| e.blocked == Some("ad")).count();
        let miners = blocked
            .iter()
            .filter(|e| e.blocked == Some("miner"))
            .count();
        let line = if blocked.is_empty() {
            "Nothing blocked on this page.".to_string()
        } else {
            let mut parts = Vec::new();
            if ads > 0 {
                parts.push(format!("{ads} ads and trackers"));
            }
            if miners > 0 {
                parts.push(format!("{miners} crypto-miners"));
            }
            format!("{} requests blocked: {}", blocked.len(), parts.join(", "))
        };
        ui.label(egui::RichText::new(line).size(12.5).color(VIOLET_SOFT));
        for (h, (_, b)) in hosts.iter().filter(|(_, (_, b))| *b > 0) {
            split_row(
                ui,
                18.0,
                |ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, PINK);
                    ui.add(
                        egui::Label::new(egui::RichText::new(h).font(mono(11.5)).color(TEXT))
                            .truncate(),
                    );
                },
                40.0,
                |ui| {
                    ui.label(
                        egui::RichText::new(b.to_string())
                            .font(mono(11.5))
                            .color(Color32::from_rgb(249, 168, 212)),
                    );
                },
            );
        }
    }

    fn card_storage(&mut self, ui: &mut egui::Ui, now: f64) {
        card_title(ui, CardIcon::Database, "Cookies and site data", AMBER);
        match self.storage.clone() {
            Some(s) => {
                kv(ui, "Cookies", &s.cookies.to_string());
                kv(
                    ui,
                    "Local storage",
                    &format!("{} keys · {}", s.local, human_size(s.local_bytes)),
                );
                kv(ui, "Session storage", &format!("{} keys", s.session));
            }
            None => {
                ui.label(egui::RichText::new("Reading…").size(12.0).color(MUTED));
            }
        }
        let cleared = now - self.cleared_at < 2.0;
        if chip(
            ui,
            if cleared {
                "Cleared"
            } else {
                "Clear site data"
            },
            false,
            Some(PINK),
        )
        .clicked()
        {
            self.actions.push(DevAction::ClearSiteData);
            self.actions.push(DevAction::RefreshStorage);
            self.cleared_at = now;
        }
    }

    fn card_sites(
        &mut self,
        ui: &mut egui::Ui,
        hosts: &BTreeMap<String, (usize, usize)>,
        own: &str,
    ) {
        card_title(ui, CardIcon::Globe, "Sites this page talked to", CYAN);
        if hosts.is_empty() {
            ui.label(
                egui::RichText::new("No requests yet. Reload the page to see them.")
                    .size(12.0)
                    .color(MUTED),
            );
            return;
        }
        let w = ui.available_width();
        for (h, (n, b)) in hosts {
            let first = !own.is_empty()
                && (h == own || h.ends_with(&format!(".{own}")) || own.ends_with(&format!(".{h}")));
            let (role, tag, c) = if *b > 0 && b == n {
                ("Blocked by Shields", "Blocked", PINK)
            } else if first {
                ("This site", "First-party", GREEN)
            } else {
                ("Another site", "Third-party", TEXT_DIM)
            };
            let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
            let p = ui.painter();
            let cy = r.center().y;
            let c1 = r.left();
            let c2 = r.left() + w * 0.42;
            let c4 = r.right() - 84.0;
            let c3 = c4 - 96.0;
            p.with_clip_rect(Rect::from_min_max(r.min, pos2(c2 - 8.0, r.bottom())))
                .text(pos2(c1, cy), Align2::LEFT_CENTER, h, mono(11.5), TEXT);
            p.with_clip_rect(Rect::from_min_max(
                pos2(c2, r.top()),
                pos2(c3 - 8.0, r.bottom()),
            ))
            .text(
                pos2(c2, cy),
                Align2::LEFT_CENTER,
                role,
                FontId::proportional(12.0),
                TEXT_DIM,
            );
            p.text(
                pos2(c3, cy),
                Align2::LEFT_CENTER,
                format!("{n} request{}", if *n == 1 { "" } else { "s" }),
                mono(11.5),
                TEXT_DIM,
            );
            let tag_r = Rect::from_min_size(pos2(c4, cy - 10.0), vec2(84.0, 20.0));
            p.rect_stroke(
                tag_r,
                CornerRadius::same(10),
                Stroke::new(1.0_f32, c),
                StrokeKind::Inside,
            );
            p.text(
                tag_r.center(),
                Align2::CENTER_CENTER,
                tag,
                FontId::proportional(11.0),
                c,
            );
        }
    }

    fn card_permissions(&mut self, ui: &mut egui::Ui) {
        card_title(
            ui,
            CardIcon::Sliders,
            "Permissions",
            Color32::from_rgb(249, 168, 212),
        );
        let perms = self.data.permissions.clone();
        for (feature, name) in [
            ("camera", "Camera"),
            ("microphone", "Microphone"),
            ("location", "Location"),
            ("notifications", "Notifications"),
        ] {
            let state = perms.iter().find(|(f, _)| f == feature).map(|(_, a)| *a);
            let (label, c, next) = match state {
                None => ("Ask", TEXT_DIM, Some(true)),
                Some(true) => ("Allowed", GREEN, Some(false)),
                Some(false) => ("Blocked", PINK, None),
            };
            let mut clicked = false;
            split_row(
                ui,
                26.0,
                |ui| {
                    ui.label(egui::RichText::new(name).size(12.0).color(TEXT));
                },
                110.0,
                |ui| {
                    clicked = chip(ui, label, false, Some(c))
                        .on_hover_text("Click to change")
                        .clicked()
                },
            );
            if clicked {
                self.actions
                    .push(DevAction::SetPermission(feature.to_string(), next));
            }
        }
    }
}

// ── Small widgets ────────────────────────────────────────────────────────────

fn pill(ui: &mut egui::Ui, label: &str, primary: bool) -> egui::Response {
    let font = FontId::proportional(12.5);
    let w = ui
        .painter()
        .layout_no_wrap(label.into(), font.clone(), TEXT)
        .size()
        .x
        + 28.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let p = ui.painter();
    if primary {
        p.rect_filled(r, CornerRadius::same(14), Color32::WHITE);
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            Color32::from_rgb(24, 19, 31),
        );
    } else {
        if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(14), a(Color32::WHITE, 20));
        }
        p.rect_stroke(
            r,
            CornerRadius::same(14),
            Stroke::new(1.0_f32, a(Color32::WHITE, 40)),
            StrokeKind::Inside,
        );
        p.text(r.center(), Align2::CENTER_CENTER, label, font, TEXT);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn chip(ui: &mut egui::Ui, label: &str, on: bool, dot: Option<Color32>) -> egui::Response {
    let font = FontId::proportional(12.0);
    let tw = ui
        .painter()
        .layout_no_wrap(label.into(), font.clone(), TEXT)
        .size()
        .x;
    let extra = if dot.is_some() { 13.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(tw + 24.0 + extra, 26.0), Sense::click());
    let p = ui.painter();
    let border = if on {
        dot.unwrap_or(VIOLET)
    } else if resp.hovered() {
        a(Color32::WHITE, 64)
    } else {
        a(Color32::WHITE, 31)
    };
    if on {
        p.rect_filled(r, CornerRadius::same(13), a(Color32::WHITE, 15));
    }
    p.rect_stroke(
        r,
        CornerRadius::same(13),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let mut x = r.left() + 12.0;
    if let Some(c) = dot {
        p.circle_filled(pos2(x + 3.5, r.center().y), 3.5, c);
        x += 13.0;
    }
    p.text(
        pos2(x, r.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        if on || resp.hovered() {
            Color32::from_rgb(244, 244, 245)
        } else {
            TEXT_DIM
        },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn switch(ui: &mut egui::Ui, id: Id, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(id, on, 0.25);
    let p = ui.painter();
    if on {
        crate::ui::gradient_rect(
            p,
            r,
            11.0,
            90.0,
            &[
                Color32::from_rgb(34, 211, 238),
                Color32::from_rgb(139, 92, 246),
            ],
        );
    } else {
        p.rect_filled(r, CornerRadius::same(11), Color32::from_rgb(63, 63, 70));
    }
    p.circle_filled(
        pos2(r.left() + 11.0 + 18.0 * t, r.center().y),
        8.0,
        Color32::WHITE,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

#[derive(Clone, Copy)]
enum CardIcon {
    Lock,
    Warning,
    Shield,
    Database,
    Globe,
    Sliders,
}

/// A card heading with a small line icon, like the mockup's.
fn card_title(ui: &mut egui::Ui, icon: CardIcon, title: &str, color: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        let p = ui.painter();
        let c = r.center();
        let st = Stroke::new(1.6_f32, color);
        match icon {
            CardIcon::Lock => {
                p.rect_stroke(
                    Rect::from_center_size(c + vec2(0.0, 2.5), vec2(11.0, 8.0)),
                    CornerRadius::same(2),
                    st,
                    StrokeKind::Middle,
                );
                let arc: Vec<egui::Pos2> = (0..=10)
                    .map(|i| {
                        let t = std::f32::consts::PI * (1.0 + i as f32 / 10.0);
                        c + vec2(3.2 * t.cos(), -1.5 + 3.5 * t.sin())
                    })
                    .collect();
                p.add(egui::Shape::line(arc, st));
            }
            CardIcon::Warning => {
                p.add(egui::Shape::closed_line(
                    vec![c + vec2(0.0, -6.0), c + vec2(6.5, 5.5), c + vec2(-6.5, 5.5)],
                    st,
                ));
                p.line_segment([c + vec2(0.0, -2.0), c + vec2(0.0, 1.5)], st);
            }
            CardIcon::Shield => {
                p.add(egui::Shape::closed_line(
                    vec![
                        c + vec2(0.0, -7.0),
                        c + vec2(6.0, -4.5),
                        c + vec2(5.0, 2.0),
                        c + vec2(0.0, 7.0),
                        c + vec2(-5.0, 2.0),
                        c + vec2(-6.0, -4.5),
                    ],
                    st,
                ));
            }
            CardIcon::Database => {
                p.rect_stroke(
                    Rect::from_center_size(c, vec2(11.0, 13.0)),
                    CornerRadius::same(4),
                    st,
                    StrokeKind::Middle,
                );
                p.line_segment([c + vec2(-5.5, -1.5), c + vec2(5.5, -1.5)], st);
                p.line_segment([c + vec2(-5.5, 2.5), c + vec2(5.5, 2.5)], st);
            }
            CardIcon::Globe => {
                p.circle_stroke(c, 6.5, st);
                p.line_segment([c + vec2(-6.5, 0.0), c + vec2(6.5, 0.0)], st);
                p.add(egui::Shape::ellipse_stroke(c, vec2(2.8, 6.5), st));
            }
            CardIcon::Sliders => {
                p.line_segment([c + vec2(-6.5, -3.0), c + vec2(6.5, -3.0)], st);
                p.line_segment([c + vec2(-6.5, 3.5), c + vec2(6.5, 3.5)], st);
                p.circle_filled(c + vec2(2.5, -3.0), 2.2, color);
                p.circle_filled(c + vec2(-2.0, 3.5), 2.2, color);
            }
        }
        ui.label(
            egui::RichText::new(title)
                .size(13.0)
                .strong()
                .color(Color32::from_rgb(244, 244, 245)),
        );
    });
}

fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    p.text(
        pos2(r.left(), r.center().y),
        Align2::LEFT_CENTER,
        k,
        mono(11.5),
        CYAN,
    );
    p.text(
        pos2(r.right(), r.center().y),
        Align2::RIGHT_CENTER,
        v,
        mono(11.5),
        TEXT,
    );
}

/// A draggable divider between two panes; returns how far it moved.
fn divider(ui: &mut egui::Ui, id: Id, rect: Rect, sideways: bool) -> f32 {
    let resp = ui.interact(rect, id, Sense::drag());
    let hot = resp.hovered() || resp.dragged();
    if hot {
        ui.ctx().set_cursor_icon(if sideways {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        });
        let c = rect.center();
        let line = if sideways {
            [pos2(c.x, rect.top()), pos2(c.x, rect.bottom())]
        } else {
            [pos2(rect.left(), c.y), pos2(rect.right(), c.y)]
        };
        ui.painter().line_segment(
            line,
            Stroke::new(2.0_f32, a(Color32::from_rgb(139, 92, 246), 200)),
        );
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        if sideways {
            d.x
        } else {
            d.y
        }
    } else {
        0.0
    }
}

/// A row of fixed height: `left` from the left, `right` (in `right_w`) from
/// the right. Fixed height keeps centred widgets from stretching cards.
fn split_row(
    ui: &mut egui::Ui,
    h: f32,
    left: impl FnOnce(&mut egui::Ui),
    right_w: f32,
    right: impl FnOnce(&mut egui::Ui),
) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let lr = Rect::from_min_max(
        r.min,
        pos2((r.right() - right_w - 8.0).max(r.left()), r.bottom()),
    );
    let rr = Rect::from_min_max(pos2(r.right() - right_w, r.top()), r.max);
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(lr)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(lr.intersect(ui.clip_rect()));
            left(ui)
        },
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rr)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        right,
    );
}

/// A text box drawn like the mockup's: dark glass, faint rim, violet rim and
/// glow while focused.
fn neon_input(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    hint: &str,
    size: egui::Vec2,
    radius: u8,
    font: FontId,
) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    neon_frame(ui.painter(), r, radius, focused);
    let inner = r.shrink2(vec2(10.0, 0.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .font(font)
                    .text_color(TEXT)
                    .hint_text(egui::RichText::new(hint).color(MUTED))
                    .vertical_align(egui::Align::Center)
                    .desired_width(inner.width()),
            )
        },
    )
    .inner
}

/// The input's box: #ffffff08 fill, #ffffff1a rim; violet rim and a soft
/// glow when focused.
fn neon_frame(painter: &egui::Painter, r: Rect, radius: u8, focused: bool) {
    if focused {
        painter.rect_filled(
            r.expand(3.0),
            CornerRadius::same(radius.saturating_add(3)),
            a(Color32::from_rgb(139, 92, 246), 34),
        );
    }
    painter.rect_filled(r, CornerRadius::same(radius), Color32::from_rgb(14, 12, 22));
    painter.rect_filled(r, CornerRadius::same(radius), a(Color32::WHITE, 8));
    painter.rect_stroke(
        r,
        CornerRadius::same(radius),
        Stroke::new(
            1.0_f32,
            if focused {
                Color32::from_rgb(139, 92, 246)
            } else {
                a(Color32::WHITE, 26)
            },
        ),
        StrokeKind::Inside,
    );
}

/// The nested margin / border / padding / content boxes.
fn box_model(ui: &mut egui::Ui, d: &Details) {
    let w = ui.available_width().min(460.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
    let outer = Rect::from_center_size(r.center(), vec2(w, 186.0));
    let p = ui.painter();
    let layers = [
        (
            "margin",
            &d.margin,
            Color32::from_rgb(245, 158, 11),
            Color32::from_rgb(252, 211, 77),
            true,
        ),
        ("border", &d.border, Color32::WHITE, TEXT_DIM, false),
        (
            "padding",
            &d.padding,
            Color32::from_rgb(34, 197, 94),
            GREEN,
            true,
        ),
    ];
    let mut rect = outer;
    for (name, value, c, tc, dashed) in layers {
        p.rect_filled(rect, CornerRadius::same(8), a(c, 20));
        if dashed {
            p.add(egui::Shape::dashed_line(
                &[
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ],
                Stroke::new(1.0_f32, a(c, 136)),
                4.0,
                3.0,
            ));
        } else {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, a(c, 61)),
                StrokeKind::Inside,
            );
        }
        p.text(
            rect.left_top() + vec2(8.0, 4.0),
            Align2::LEFT_TOP,
            format!("{name} {value}"),
            mono(10.5),
            tc,
        );
        rect = rect.shrink2(vec2(26.0, 20.0));
    }
    p.rect_filled(
        rect,
        CornerRadius::same(5),
        a(Color32::from_rgb(139, 92, 246), 51),
    );
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, Color32::from_rgb(139, 92, 246)),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("{} × {}", d.w.round(), d.h.round()),
        mono(11.0),
        Color32::from_rgb(233, 213, 255),
    );
}

// ── Helpers ──────────────────────────────────────────────────────────────────

pub fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

fn file_name(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let last = u
        .path_segments()
        .and_then(|mut s| s.next_back().map(str::to_string))
        .unwrap_or_default();
    let mut name = if last.is_empty() {
        u.host_str().unwrap_or("(index)").to_string()
    } else {
        last
    };
    if let Some(q) = u.query() {
        name.push('?');
        name.push_str(q);
    }
    name
}

/// A short address for headers and lists (data: pages are long).
fn display_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("data:") {
        let mime = rest.split([',', ';']).next().unwrap_or("text/plain");
        return format!("data:{mime} (inline page, {} characters)", url.len());
    }
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .to_string()
}

/// The contents of a data: address (percent-encoded or base64).
pub fn decode_data_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if meta.ends_with(";base64") {
        let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = base64_decode(&percent_decode(&clean))?;
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    Some(percent_decode(data))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        })
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| *c != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (k, c) in chunk.iter().enumerate() {
            n |= val(*c)? << (18 - 6 * k);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn human_size(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / 1048576.0)
    } else if b >= 1024 {
        format!("{:.1} kB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "doc" => ORANGE,
        "css" => CYAN,
        "js" => YELLOW,
        "font" => VIOLET_SOFT,
        "img" => GREEN,
        "fetch" => Color32::from_rgb(249, 168, 212),
        _ => TEXT_DIM,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Html,
    Css,
    Js,
}

fn lang_of(url: &str) -> Lang {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if path.ends_with(".css") {
        Lang::Css
    } else if path.ends_with(".js") || path.ends_with(".mjs") {
        Lang::Js
    } else {
        Lang::Html
    }
}

fn kind_label(url: &str) -> &'static str {
    match lang_of(url) {
        Lang::Css => "CSS",
        Lang::Js => "JS",
        Lang::Html => "HTML",
    }
}

/// A colour a style value names (#hex or rgb()).
fn css_color(v: &str) -> Option<Color32> {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#') {
        let n = u32::from_str_radix(hex.get(0..6)?, 16).ok()?;
        return Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
    }
    let inner = v
        .strip_prefix("rgba(")
        .or_else(|| v.strip_prefix("rgb("))?
        .trim_end_matches(')');
    let parts: Vec<f32> = inner
        .split([',', ' ', '/'])
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let alpha = parts.get(3).copied().unwrap_or(1.0);
    if alpha <= 0.0 {
        return None;
    }
    Some(Color32::from_rgba_unmultiplied(
        parts[0] as u8,
        parts[1] as u8,
        parts[2] as u8,
        (alpha * 255.0) as u8,
    ))
}

/// Re-indent minified JS/CSS (and leave HTML alone): good enough to read.
fn pretty_print(text: &str, lang: Lang) -> String {
    if lang == Lang::Html {
        return text.to_string();
    }
    // Already readable: most lines are short.
    let lines = text.lines().count().max(1);
    if text.len() / lines < 160 {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut depth: usize = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut paren = 0i32;
    let newline = |out: &mut String, depth: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    for ch in text.chars() {
        if let Some(q) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => {
                quote = Some(ch);
                out.push(ch);
            }
            '(' => {
                paren += 1;
                out.push(ch);
            }
            ')' => {
                paren -= 1;
                out.push(ch);
            }
            '{' => {
                out.push_str(" {");
                depth += 1;
                newline(&mut out, depth);
            }
            '}' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push('}');
                newline(&mut out, depth);
            }
            ';' if paren <= 0 => {
                out.push(';');
                newline(&mut out, depth);
            }
            '\n' | '\r' => {}
            _ => out.push(ch),
        }
    }
    out.lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Longest line Sources draws (minified files can have one huge line; pretty
/// print splits them).
const LINE_CAP: usize = 3000;

/// Colour one line of code (a simple tokenizer, like the mockup's).
fn highlight(line: &str, lang: Lang) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = mono(12.5);
    let mut push = |s: &str, c: Color32| {
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: font.clone(),
                color: c,
                ..Default::default()
            },
        );
    };
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == '-';
    const KW: [&str; 22] = [
        "const",
        "let",
        "var",
        "function",
        "return",
        "if",
        "else",
        "new",
        "this",
        "typeof",
        "of",
        "in",
        "for",
        "while",
        "true",
        "false",
        "null",
        "undefined",
        "class",
        "import",
        "export",
        "await",
    ];
    while i < chars.len() {
        let c = chars[i];
        let starts = |pat: &str| {
            let p: Vec<char> = pat.chars().collect();
            chars.len() >= i + p.len() && chars[i..i + p.len()] == p[..]
        };
        // Comments.
        if (lang == Lang::Js && starts("//"))
            || starts("/*")
            || (lang == Lang::Html && starts("<!--"))
        {
            let rest: String = chars[i..].iter().collect();
            push(&rest, Color32::from_rgb(107, 114, 128));
            break;
        }
        if c == '"' || c == '\'' || c == '`' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != c {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(chars.len());
            push(
                &chars[i..end].iter().collect::<String>(),
                Color32::from_rgb(252, 211, 77),
            );
            i = end;
            continue;
        }
        if lang == Lang::Html && c == '<' {
            let mut j = i + 1;
            if j < chars.len() && (chars[j] == '/' || chars[j] == '!') {
                j += 1;
            }
            let start = j;
            while j < chars.len() && word(chars[j]) {
                j += 1;
            }
            push(&chars[i..start].iter().collect::<String>(), MUTED);
            push(&chars[start..j].iter().collect::<String>(), VIOLET_SOFT);
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < chars.len()
                && (chars[j].is_ascii_alphanumeric() || chars[j] == '.' || chars[j] == '%')
            {
                j += 1;
            }
            push(
                &chars[i..j].iter().collect::<String>(),
                Color32::from_rgb(249, 168, 212),
            );
            i = j;
            continue;
        }
        if word(c) {
            let mut j = i;
            while j < chars.len() && word(chars[j]) {
                j += 1;
            }
            let w: String = chars[i..j].iter().collect();
            let next = chars[j..].iter().find(|c| !c.is_whitespace()).copied();
            let color = match lang {
                Lang::Js if KW.contains(&w.as_str()) => VIOLET_SOFT,
                Lang::Js if w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) => CYAN,
                Lang::Css
                    if next == Some(':') && !line.trim_start().starts_with(['.', '#', ':']) =>
                {
                    CYAN
                }
                Lang::Html if next == Some('=') => CYAN,
                _ => TEXT,
            };
            push(&w, color);
            i = j;
            continue;
        }
        let color = if lang == Lang::Css && (c == '.' || c == '#' || c == '@') {
            VIOLET_SOFT
        } else {
            TEXT_DIM
        };
        push(&c.to_string(), color);
        i += 1;
    }
    job
}

// ── Page scripts ─────────────────────────────────────────────────────────────

/// Shared helpers: stable ids for elements (kept on the page's window).
const PRELUDE: &str = "var W=window.__lumoxDT||(window.__lumoxDT={els:[],map:new WeakMap()});\
function idOf(e){var i=W.map.get(e);if(i===undefined){i=W.els.length;W.els.push(e);W.map.set(e,i);}return i;}";

/// The element tree: [id, parent, depth, tag, id, class, text, children].
pub fn tree_js() -> String {
    format!(
        "(function(){{{PRELUDE}var out=[],max=4000;\
function walk(e,d,p){{if(out.length>=max)return;var id=idOf(e),t='';\
for(var c=e.firstChild;c;c=c.nextSibling){{if(c.nodeType===3)t+=c.nodeValue;}}\
t=t.replace(/\\s+/g,' ').trim().slice(0,90);\
var tag=e.tagName.toLowerCase();if(tag==='script'||tag==='style')t=t.slice(0,60);\
out.push([id,p,d,tag,e.id||'',(typeof e.className==='string'?e.className:''),t,e.children.length]);\
for(var k=0;k<e.children.length;k++){{if(e.children[k].id==='__lumox_dt_hl')continue;walk(e.children[k],d+1,id);}}}}\
walk(document.documentElement,0,-1);return JSON.stringify(out);}})()"
    )
}

/// Draw (or remove) the highlight box over an element.
pub fn highlight_js(id: Option<u32>) -> String {
    let id = id.map(|i| i as i64).unwrap_or(-1);
    format!(
        "(function(){{{PRELUDE}var h=document.getElementById('__lumox_dt_hl');var e=W.els[{id}];\
if(!e||!e.getBoundingClientRect){{if(h)h.remove();return '';}}\
if(!h){{h=document.createElement('div');h.id='__lumox_dt_hl';h.style.cssText='position:fixed;z-index:2147483647;pointer-events:none;background:#8b5cf62e;outline:1.5px solid #8b5cf6;box-shadow:0 0 18px #8b5cf688;border-radius:2px;transition:all .15s ease';\
var l=document.createElement('div');l.style.cssText='position:absolute;left:0;top:100%;margin-top:6px;padding:4px 9px;border-radius:7px;background:#18131fee;border:1px solid #8b5cf6;box-shadow:0 0 12px #8b5cf688;font:11.5px JetBrains Mono,Consolas,monospace;color:#c4b5fd;white-space:nowrap';h.appendChild(l);(document.body||document.documentElement).appendChild(h);}}\
var r=e.getBoundingClientRect();h.style.left=r.left+'px';h.style.top=r.top+'px';h.style.width=r.width+'px';h.style.height=r.height+'px';\
var l=h.firstChild;var c=(typeof e.className==='string'&&e.className.trim())?'.'+e.className.trim().split(/\\s+/).join('.'):'';\
function LBL(l,e,r){{l.textContent='';l.style.display='flex';l.style.gap='8px';function sp(t,c){{var s=document.createElement('span');s.textContent=t;s.style.color=c;l.appendChild(s);}}sp(e.tagName.toLowerCase()+(e.id?'#'+e.id:''),'#c4b5fd');var c=(typeof e.className==='string'&&e.className.trim())?'.'+e.className.trim().split(/\\s+/).join('.'):'';if(c)sp(c,'#67e8f9');sp(Math.round(r.width)+' \\u00d7 '+Math.round(r.height),'#a1a1aa');}}LBL(l,e,r);\
if(r.bottom+30>innerHeight){{l.style.top='auto';l.style.bottom='100%';l.style.marginBottom='6px';}}else{{l.style.top='100%';l.style.bottom='auto';}}return '';}})()"
    )
}

/// One element's box model, a few computed styles and its HTML.
pub fn inspect_js(id: u32) -> String {
    format!(
        "(function(){{{PRELUDE}var e=W.els[{id}];if(!e)return '';\
try{{e.scrollIntoView({{block:'nearest',inline:'nearest'}});}}catch(x){{}}\
var s=getComputedStyle(e),r=e.getBoundingClientRect();\
function q(p){{return [s[p+'Top'],s[p+'Right'],s[p+'Bottom'],s[p+'Left']].map(function(v){{return parseFloat(v)||0;}}).join(' ');}}\
function b(){{return [s.borderTopWidth,s.borderRightWidth,s.borderBottomWidth,s.borderLeftWidth].map(function(v){{return parseFloat(v)||0;}}).join(' ');}}\
var keys=['display','position','width','height','margin','padding','color','background-color','font-family','font-size','font-weight','line-height','border-radius','z-index','opacity','overflow','flex-direction','gap','justify-content','align-items','grid-template-columns','transform'];\
var st=[];keys.forEach(function(k){{var v=s.getPropertyValue(k);if(v&&v!=='normal'&&v!=='none'&&v!=='auto'&&v!=='0px'&&v!=='rgba(0, 0, 0, 0)')st.push([k,v]);}});\
var h=e.outerHTML||'';if(h.length>20000)h=h.slice(0,20000)+'\\n<!-- … (cut at 20 000 characters) -->';\
return JSON.stringify({{tag:e.tagName.toLowerCase(),id:e.id||'',cls:(typeof e.className==='string'?e.className:''),w:r.width,h:r.height,margin:q('margin'),padding:q('padding'),border:b(),styles:st,html:h}});}})()"
    )
}

/// Start (or stop) picking an element: hover highlights, click reports it
/// through the console channel, Esc cancels.
pub fn pick_js(on: bool) -> String {
    format!(
        "(function(){{{PRELUDE}var P=window.__lumoxPick;\
function stop(){{var P=window.__lumoxPick;if(!P)return;removeEventListener('mousemove',P.m,true);removeEventListener('click',P.c,true);removeEventListener('mousedown',P.d,true);removeEventListener('keydown',P.k,true);window.__lumoxPick=null;}}\
stop();if(!{on}){{if(window.__lumoxDTHl)window.__lumoxDTHl(-1);return '';}}\
P={{m:function(ev){{var e=ev.target;if(e&&e.nodeType===1&&e.id!=='__lumox_dt_hl'&&window.__lumoxDTHl)window.__lumoxDTHl(idOf(e));}},\
d:function(ev){{ev.preventDefault();ev.stopPropagation();}},\
c:function(ev){{ev.preventDefault();ev.stopPropagation();var e=ev.target;stop();console.debug('__lumox_dt__:pick:'+idOf(e));}},\
k:function(ev){{if(ev.key==='Escape'){{ev.preventDefault();stop();if(window.__lumoxDTHl)window.__lumoxDTHl(-1);console.debug('__lumox_dt__:pickend');}}}}}};\
window.__lumoxPick=P;addEventListener('mousemove',P.m,true);addEventListener('click',P.c,true);addEventListener('mousedown',P.d,true);addEventListener('keydown',P.k,true);return '';}})()",
        on = on
    )
}

/// Replace an element's HTML; answers "OK:<id of the new element>" or "ERR:…".
pub fn apply_html_js(id: u32, html: &str) -> String {
    let html = serde_json::to_string(html).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{{PRELUDE}var e=W.els[{id}];if(!e||!e.parentNode)return 'ERR:That element is no longer on the page.';\
var t=document.createElement('template');t.innerHTML={html};var first=t.content.firstElementChild;\
if(!first&&!t.content.textContent.trim())return 'ERR:That HTML is empty.';\
var keep=first||e.parentElement;e.replaceWith(t.content);return 'OK:'+idOf(keep);}})()"
    )
}

/// Run code typed into the console; answers "0<result>" or "1<error>".
pub fn run_js(code: &str) -> String {
    let code = serde_json::to_string(code).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{function F(r){{if(r===undefined)return 'undefined';if(r===null)return 'null';\
if(typeof r==='string')return JSON.stringify(r);if(typeof r==='function')return 'ƒ '+(r.name||'anonymous')+'()';\
if(r instanceof Element){{var c=(typeof r.className==='string'&&r.className.trim())?'.'+r.className.trim().split(/\\s+/).join('.'):'';return '<'+r.tagName.toLowerCase()+(r.id?'#'+r.id:'')+c+'>';}}\
if(r&&typeof r.then==='function')return 'Promise {{ <pending> }}';\
if(typeof r==='object'){{try{{var j=JSON.stringify(r,null,1);if(j&&j.length>4000)j=j.slice(0,4000)+'…';return j||String(r);}}catch(x){{return String(r);}}}}return String(r);}}\
try{{var r=(0,eval)({code});return '0'+F(r);}}catch(e){{return '1'+(e&&e.name?e.name+': '+e.message:String(e));}}}})()"
    )
}

/// An element's outer HTML (for Copy).
pub fn copy_html_js(id: u32) -> String {
    format!("(function(){{{PRELUDE}var e=W.els[{id}];return e?e.outerHTML:'';}})()")
}

/// A CSS selector that finds the element (for Copy selector).
pub fn selector_js(id: u32) -> String {
    format!(
        "(function(){{{PRELUDE}var e=W.els[{id}];if(!e)return '';var parts=[];\
while(e&&e.nodeType===1&&e!==document.documentElement){{if(e.id){{parts.unshift('#'+(window.CSS&&CSS.escape?CSS.escape(e.id):e.id));break;}}\
var p=e.parentElement,t=e.tagName.toLowerCase(),s=t;if(p){{var same=[].filter.call(p.children,function(c){{return c.tagName===e.tagName;}});\
if(same.length>1)s+=':nth-of-type('+(same.indexOf(e)+1)+')';}}parts.unshift(s);e=p;}}return parts.join(' > ');}})()"
    )
}

/// Remove an element from the page.
pub fn delete_js(id: u32) -> String {
    format!("(function(){{{PRELUDE}var e=W.els[{id}];if(e&&e.parentNode)e.parentNode.removeChild(e);return 'OK';}})()")
}

/// The element that was right-clicked (for Inspect): its id, or "".
pub fn inspect_at_js() -> String {
    format!(
        "(function(){{{PRELUDE}var p=window.__lumoxCtx;if(!p)return '';var e=document.elementFromPoint(p[0],p[1]);\
if(!e||e.id==='__lumox_dt_hl')return '';return String(idOf(e));}})()"
    )
}

/// Status, sizes and timings from the page's Resource Timing records.
pub const TIMING_JS: &str = "(function(){try{var out={r:[],n:null};\
performance.getEntriesByType('resource').forEach(function(e){out.r.push([e.name,e.initiatorType||'',e.startTime||0,e.duration||0,e.transferSize||e.encodedBodySize||e.decodedBodySize||0,e.responseStatus||0]);});\
var n=performance.getEntriesByType('navigation')[0];if(n)out.n=[n.domContentLoadedEventEnd||0,n.loadEventEnd||0,n.transferSize||n.encodedBodySize||0,n.responseStatus||0,n.duration||0];\
return JSON.stringify(out);}catch(x){return '';}})()";

/// Cookie and storage counts.
pub const STORAGE_JS: &str = "(function(){var o={cookies:0,local:0,localBytes:0,session:0};\
try{o.cookies=document.cookie?document.cookie.split(';').filter(function(c){return c.trim();}).length:0;}catch(x){}\
try{o.local=localStorage.length;for(var i=0;i<localStorage.length;i++){var k=localStorage.key(i);o.localBytes+=k.length+(localStorage.getItem(k)||'').length;}}catch(x){}\
try{o.session=sessionStorage.length;}catch(x){}return JSON.stringify(o);})()";

/// Always in every page: report uncaught errors with their file and line, so
/// the Console can link them into Sources.
pub const ERROR_REPORTER: &str = "(function(){if(window.__lumoxErrors)return;window.__lumoxErrors=true;\
addEventListener('error',function(e){if(!e||!e.message)return;try{console.debug('__lumox_dt__:err:'+JSON.stringify([e.message,e.filename||'',e.lineno||0]));}catch(x){}},true);\
addEventListener('contextmenu',function(e){window.__lumoxCtx=[e.clientX,e.clientY];},true);\
addEventListener('unhandledrejection',function(e){var r=e&&e.reason;try{console.debug('__lumox_dt__:err:'+JSON.stringify(['Uncaught (in promise) '+(r&&r.name?r.name+': '+r.message:String(r)),'',0]));}catch(x){}});\
window.__lumoxDTHl=function(id){var W=window.__lumoxDT;if(!W)return;var e=W.els[id];var h=document.getElementById('__lumox_dt_hl');\
if(!h){h=document.createElement('div');h.id='__lumox_dt_hl';h.style.cssText='position:fixed;z-index:2147483647;pointer-events:none;background:#8b5cf62e;outline:1.5px solid #8b5cf6;box-shadow:0 0 18px #8b5cf688;border-radius:2px;transition:all .12s ease';var l=document.createElement('div');l.style.cssText='position:absolute;left:0;top:100%;margin-top:6px;padding:4px 9px;border-radius:7px;background:#18131fee;border:1px solid #8b5cf6;box-shadow:0 0 12px #8b5cf688;font:11.5px JetBrains Mono,Consolas,monospace;color:#c4b5fd;white-space:nowrap';h.appendChild(l);(document.body||document.documentElement).appendChild(h);}\
if(!e){h.remove();return;}var r=e.getBoundingClientRect();h.style.left=r.left+'px';h.style.top=r.top+'px';h.style.width=r.width+'px';h.style.height=r.height+'px';\
var c=(typeof e.className==='string'&&e.className.trim())?'.'+e.className.trim().split(/\\s+/).join('.'):'';function LBL(l,e,r){l.textContent='';l.style.display='flex';l.style.gap='8px';function sp(t,c){var s=document.createElement('span');s.textContent=t;s.style.color=c;l.appendChild(s);}sp(e.tagName.toLowerCase()+(e.id?'#'+e.id:''),'#c4b5fd');var c=(typeof e.className==='string'&&e.className.trim())?'.'+e.className.trim().split(/\\s+/).join('.'):'';if(c)sp(c,'#67e8f9');sp(Math.round(r.width)+' \\u00d7 '+Math.round(r.height),'#a1a1aa');}LBL(h.firstChild,e,r);};})();";
