//! Things a web page asks the browser to show: `<select>` dropdowns, colour
//! and file pickers, `alert()` / `confirm()` / `prompt()`, the page's
//! right-click menu, and permission requests (camera, location, …).
//! Servo hands each of these to the embedder; Lumox draws them in its
//! liquid-glass style.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};
use servo::{
    ColorPicker, ContextMenu, ContextMenuAction, ContextMenuItem, EmbedderControlId, FilePicker,
    PermissionFeature, PermissionRequest, RgbColor, SelectElement, SelectElementOptionOrOptgroup,
    SimpleDialog,
};

use crate::passwords::glass;
use crate::ui::{motion_scale, semibold, with_alpha, Command, TEXT};

const ROW_TEXT: Color32 = Color32::from_rgb(244, 244, 245);
const KEY_TEXT: Color32 = Color32::from_rgba_premultiplied(160, 160, 160, 160);
const VIOLET: Color32 = Color32::from_rgb(139, 92, 246);

/// A device-pixel rectangle inside the page (from Servo).
#[derive(Clone, Copy)]
pub struct PageRect {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

pub enum PageControl {
    Select {
        ctrl: SelectElement,
        at: PageRect,
    },
    Dialog {
        dialog: SimpleDialog,
        origin: String,
        text: String,
    },
    Context {
        menu: ContextMenu,
        at: PageRect,
        page_url: Option<String>,
    },
    Color {
        picker: ColorPicker,
        at: PageRect,
        hex: String,
    },
    /// Waiting for the native file dialog (running on another thread).
    File {
        picker: FilePicker,
        result: Arc<Mutex<Option<Option<Vec<PathBuf>>>>>,
    },
}

pub struct PermissionPrompt {
    pub answer: PermissionAnswer,
    pub site: String,
    pub feature: PermissionFeature,
}

/// Who is waiting for a permission answer.
pub enum PermissionAnswer {
    /// Servo's own request (location, notifications, …).
    Servo(PermissionRequest),
    /// Lumox's camera / microphone gate in the page (`MEDIA_GATE`).
    Page {
        webview: servo::WebView,
        id: u64,
        features: Vec<String>,
    },
}

/// Answer the page's camera / microphone request (see page_scripts::MEDIA_GATE).
pub fn answer_page_permission(webview: &servo::WebView, id: u64, allow: bool) {
    webview.evaluate_javascript(
        format!("window.__lumoxPermAnswer&&window.__lumoxPermAnswer({id},{allow})"),
        |_| {},
    );
}

#[derive(Default)]
pub struct PageControls {
    pub items: Vec<(EmbedderControlId, PageControl, f64)>,
    pub permissions: Vec<PermissionPrompt>,
    /// The page's `title="…"` tooltip (Servo 0.9): control id, text, when it
    /// was asked for.
    pub tooltip: Option<(EmbedderControlId, String, f64)>,
}

/// What a permission decision should do (remember it per site).
pub struct PermissionDecision {
    pub site: String,
    pub feature: String,
    pub allow: bool,
}

pub fn feature_name(f: PermissionFeature) -> &'static str {
    match f {
        PermissionFeature::Geolocation => "location",
        PermissionFeature::Notifications => "notifications",
        PermissionFeature::Push => "push messages",
        PermissionFeature::Midi => "MIDI devices",
        PermissionFeature::Camera => "camera",
        PermissionFeature::Microphone => "microphone",
        PermissionFeature::Speaker => "speakers",
        PermissionFeature::DeviceInfo => "device info",
        PermissionFeature::BackgroundSync => "background sync",
        PermissionFeature::Bluetooth => "Bluetooth",
        PermissionFeature::PersistentStorage => "persistent storage",
        PermissionFeature::ScreenWakeLock(_) => "keeping the screen on",
        PermissionFeature::Gamepad => "game controllers",
    }
}

impl PageControls {
    pub fn add(&mut self, id: EmbedderControlId, control: PageControl, time: f64) {
        self.items.push((id, control, time));
    }

    /// Servo closed a control itself (e.g. the page navigated).
    pub fn hide(&mut self, id: EmbedderControlId) {
        self.items.retain(|(i, _, _)| *i != id);
        if self.tooltip.as_ref().is_some_and(|(i, _, _)| *i == id) {
            self.tooltip = None;
        }
    }

    /// The pointer rests on an element with a `title`: show it after a beat.
    pub fn set_tooltip(&mut self, id: EmbedderControlId, text: String, time: f64) {
        let text = text.trim().to_string();
        if text.is_empty() {
            self.tooltip = None;
            return;
        }
        // Same text again (the pointer moved within the element): keep the timer.
        let since = match &self.tooltip {
            Some((_, old, since)) if *old == text => *since,
            _ => time,
        };
        self.tooltip = Some((id, text, since));
    }

    pub fn is_empty(&self) -> bool {
        self.items
            .iter()
            .all(|(_, c, _)| matches!(c, PageControl::File { .. }))
            && self.permissions.is_empty()
    }

    /// Is this point covered by a control (so the page shouldn't get the click)?
    pub fn blocks_page(&self) -> bool {
        self.items
            .iter()
            .any(|(_, c, _)| !matches!(c, PageControl::File { .. }))
    }

    /// Draw everything that's open. `content` is where the page is (logical px).
    /// Returns permission decisions to remember.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        content: Rect,
        commands: &mut Vec<Command>,
    ) -> Vec<PermissionDecision> {
        let ppp = ctx.pixels_per_point();
        let now = ctx.input(|i| i.time);
        let to_logical = |r: PageRect| {
            Rect::from_min_max(
                pos2(
                    content.left() + r.min.0 as f32 / ppp,
                    content.top() + r.min.1 as f32 / ppp,
                ),
                pos2(
                    content.left() + r.max.0 as f32 / ppp,
                    content.top() + r.max.1 as f32 / ppp,
                ),
            )
        };

        // File pickers finish on their own thread.
        let mut finished = Vec::new();
        for (k, (_, control, _)) in self.items.iter().enumerate() {
            if let PageControl::File { result, .. } = control {
                if result.lock().unwrap().is_some() {
                    finished.push(k);
                }
            }
        }
        for k in finished.into_iter().rev() {
            let (_, control, _) = self.items.remove(k);
            if let PageControl::File { mut picker, result } = control {
                match result.lock().unwrap().take().flatten() {
                    Some(paths) => {
                        picker.select(&paths);
                        picker.submit();
                    }
                    None => picker.dismiss(),
                }
            }
        }

        // Only the newest visual control is shown (pages open one at a time).
        let mut close = false;
        let mut resolved: Option<Resolve> = None;
        if let Some((_, control, opened)) = self
            .items
            .iter_mut()
            .rev()
            .find(|(_, c, _)| !matches!(c, PageControl::File { .. }))
        {
            let appear =
                (((now - *opened) as f32) / (0.3 * motion_scale().max(0.01))).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - appear).powi(3);
            match control {
                PageControl::Select { ctrl, at } => {
                    let anchor = to_logical(*at);
                    if let Some(choice) = select_popup(ctx, ctrl, anchor, content, ease) {
                        resolved = Some(choice);
                    }
                }
                PageControl::Dialog {
                    dialog,
                    origin,
                    text,
                } => {
                    if let Some(choice) = dialog_sheet(ctx, content, dialog, origin, text, ease) {
                        resolved = Some(choice);
                    }
                }
                PageControl::Context { menu, at, page_url } => {
                    let anchor = to_logical(*at).min;
                    if let Some(choice) = context_menu(
                        ctx,
                        content,
                        menu,
                        anchor,
                        page_url.as_deref(),
                        ease,
                        commands,
                    ) {
                        resolved = Some(choice);
                    }
                }
                PageControl::Color { picker, at, hex } => {
                    let anchor = to_logical(*at);
                    if let Some(choice) = color_popup(ctx, picker, anchor, hex, ease) {
                        resolved = Some(choice);
                    }
                }
                PageControl::File { .. } => {}
            }
            if resolved.is_some() {
                close = true;
            }
        }
        if close {
            if let Some(k) = self
                .items
                .iter()
                .rposition(|(_, c, _)| !matches!(c, PageControl::File { .. }))
            {
                let (_, control, _) = self.items.remove(k);
                finish(control, resolved.unwrap_or(Resolve::Dismiss));
            }
        }

        // The page's tooltip, unless a picker, menu or dialog is up.
        if !self.blocks_page() {
            if let Some((_, text, since)) = &self.tooltip {
                page_tooltip(ctx, content, text, now - since);
            }
        }

        // Permission prompt (one at a time), hanging under the address bar.
        let mut decisions = Vec::new();
        if let Some(prompt) = self.permissions.first() {
            if let Some(allow) = permission_prompt(ctx, content, prompt) {
                let prompt = self.permissions.remove(0);
                match prompt.answer {
                    PermissionAnswer::Servo(request) => {
                        decisions.push(PermissionDecision {
                            site: prompt.site.clone(),
                            feature: feature_name(prompt.feature).to_string(),
                            allow,
                        });
                        if allow {
                            request.allow();
                        } else {
                            request.deny();
                        }
                    }
                    PermissionAnswer::Page {
                        webview,
                        id,
                        features,
                    } => {
                        for f in features {
                            decisions.push(PermissionDecision {
                                site: prompt.site.clone(),
                                feature: f,
                                allow,
                            });
                        }
                        answer_page_permission(&webview, id, allow);
                    }
                }
            }
        }
        decisions
    }
}

/// A liquid-glass tip with the page's `title` text, just below and right of
/// the pointer, fading and sliding in after half a second (like the tab tips).
fn page_tooltip(ctx: &egui::Context, content: Rect, text: &str, age: f64) {
    const DELAY: f64 = 0.5;
    if age < DELAY {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(DELAY - age));
        return;
    }
    let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    if !content.contains(pointer) {
        return;
    }
    let p = (((age - DELAY) / (0.18 * motion_scale().max(0.01) as f64)) as f32).clamp(0.0, 1.0);
    if p < 1.0 {
        ctx.request_repaint();
    }
    let e = 1.0 - (1.0 - p).powi(3);
    // Very long titles are cut, like other browsers do.
    let shown: String = if text.chars().count() > 600 {
        text.chars().take(600).chain(std::iter::once('…')).collect()
    } else {
        text.to_string()
    };
    let galley = ctx
        .layer_painter(egui::LayerId::new(
            Order::Tooltip,
            Id::new("lumox_page_tooltip"),
        ))
        .layout(shown, FontId::proportional(12.5), ROW_TEXT, 380.0);
    let size = vec2(galley.size().x + 24.0, galley.size().y + 14.0);
    let mut pos = pos2(pointer.x + 12.0, pointer.y + 22.0 - 5.0 * (1.0 - e));
    if pos.x + size.x > content.right() - 6.0 {
        pos.x = (content.right() - 6.0 - size.x).max(content.left() + 6.0);
    }
    if pos.y + size.y > content.bottom() - 6.0 {
        // No room below: sit above the pointer instead.
        pos.y = (pointer.y - 10.0 - size.y).max(content.top() + 6.0);
    }
    egui::Area::new(Id::new("lumox_page_tooltip"))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(e);
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            glass(painter, r, 10.0);
            crate::ui::draw_beam(painter, r, 10.0, ctx.input(|i| i.time) as f32, 1.0);
            painter.galley(pos2(r.left() + 12.0, r.top() + 7.0), galley, ROW_TEXT);
        });
}

/// How a control was answered.
enum Resolve {
    Dismiss,
    Select(usize),
    DialogOk,
    DialogCancel,
    Menu(ContextMenuAction),
    Color(Option<RgbColor>),
}

fn finish(control: PageControl, how: Resolve) {
    match (control, how) {
        (PageControl::Select { mut ctrl, .. }, Resolve::Select(id)) => {
            ctrl.select(vec![id]);
            ctrl.submit();
        }
        (PageControl::Select { ctrl, .. }, _) => ctrl.submit(),
        (PageControl::Dialog { dialog, text, .. }, Resolve::DialogOk) => match dialog {
            SimpleDialog::Prompt(mut p) => {
                p.set_current_value(&text);
                p.confirm();
            }
            other => other.confirm(),
        },
        (PageControl::Dialog { dialog, .. }, _) => dialog.dismiss(),
        (PageControl::Context { menu, .. }, Resolve::Menu(action)) => menu.select(action),
        (PageControl::Context { menu, .. }, _) => menu.dismiss(),
        (PageControl::Color { mut picker, .. }, Resolve::Color(c)) => {
            picker.select(c);
            picker.submit();
        }
        (PageControl::Color { picker, .. }, _) => picker.submit(),
        (PageControl::File { picker, .. }, _) => picker.dismiss(),
    }
}

/// A click outside `rect`, or Escape.
fn dismissed(ctx: &egui::Context, rect: Rect, opened_for: f32) -> bool {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return true;
    }
    opened_for > 0.15
        && ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !rect.contains(p))
}

fn select_popup(
    ctx: &egui::Context,
    ctrl: &mut SelectElement,
    anchor: Rect,
    screen: Rect,
    ease: f32,
) -> Option<Resolve> {
    // Flatten options and group labels into rows.
    enum Row {
        Group(String),
        Option {
            id: usize,
            label: String,
            disabled: bool,
        },
    }
    let mut rows = Vec::new();
    for entry in ctrl.options() {
        match entry {
            SelectElementOptionOrOptgroup::Option(o) => rows.push(Row::Option {
                id: o.id,
                label: o.label.clone(),
                disabled: o.is_disabled,
            }),
            SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                rows.push(Row::Group(label.clone()));
                for o in options {
                    rows.push(Row::Option {
                        id: o.id,
                        label: format!("  {}", o.label),
                        disabled: o.is_disabled,
                    });
                }
            }
        }
    }
    let selected = ctrl.selected_options();
    let width = anchor.width().max(180.0);
    let height = (rows.len() as f32 * 34.0 + 12.0).min(360.0);
    let mut top = anchor.bottom() + 6.0;
    if top + height > screen.bottom() - 8.0 {
        top = (anchor.top() - 6.0 - height).max(screen.top() + 8.0);
    }
    let rect = Rect::from_min_size(
        pos2(anchor.left(), top - 6.0 * (1.0 - ease)),
        vec2(width, height),
    );
    let mut out = None;
    egui::Area::new(Id::new("lumox_select"))
        .order(Order::Tooltip)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_opacity(ease);
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            glass(ui.painter(), r, 16.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(6.0)), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (k, row) in rows.iter().enumerate() {
                        let (rr, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        match row {
                            Row::Group(label) => {
                                ui.painter().text(
                                    pos2(rr.left() + 10.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    label.to_uppercase(),
                                    FontId::monospace(11.0),
                                    KEY_TEXT,
                                );
                            }
                            Row::Option {
                                id,
                                label,
                                disabled,
                            } => {
                                let on = selected.contains(id);
                                if (resp.hovered() && !disabled) || on {
                                    ui.painter().rect_filled(
                                        rr,
                                        CornerRadius::same(10),
                                        if on {
                                            with_alpha(VIOLET, 60)
                                        } else {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 31)
                                        },
                                    );
                                }
                                ui.painter().text(
                                    pos2(rr.left() + 12.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(13.5),
                                    if *disabled { KEY_TEXT } else { ROW_TEXT },
                                );
                                if resp.clicked() && !disabled {
                                    out = Some(Resolve::Select(*id));
                                }
                            }
                        }
                        let _ = k;
                    }
                });
            });
        });
    if out.is_none() && dismissed(ctx, rect.union(anchor), ease) {
        out = Some(Resolve::Dismiss);
    }
    out
}

fn dialog_sheet(
    ctx: &egui::Context,
    content: Rect,
    dialog: &SimpleDialog,
    origin: &str,
    text: &mut String,
    ease: f32,
) -> Option<Resolve> {
    let (kind, message) = match dialog {
        SimpleDialog::Alert(d) => (0, d.message().to_string()),
        SimpleDialog::Confirm(d) => (1, d.message().to_string()),
        SimpleDialog::Prompt(d) => (2, d.message().to_string()),
    };
    let width = 440.0_f32.min(content.width() - 40.0);
    let mut out = None;
    egui::Area::new(Id::new("lumox_page_dialog"))
        .order(Order::Tooltip)
        .fixed_pos(content.min)
        .show(ctx, |ui| {
            let (page, _) = ui.allocate_exact_size(content.size(), Sense::click());
            ui.painter().rect_filled(
                page,
                CornerRadius::ZERO,
                Color32::from_black_alpha((110.0 * ease) as u8),
            );
            let painter = ui.painter().clone();
            let galley = painter.layout(
                message.clone(),
                FontId::proportional(14.0),
                ROW_TEXT,
                width - 48.0,
            );
            let height = 24.0
                + 22.0
                + 12.0
                + galley.size().y
                + if kind == 2 { 56.0 } else { 0.0 }
                + 20.0
                + 40.0
                + 24.0;
            // Hangs from the top of the page so it can't be mistaken for Lumox's own UI.
            let sheet = Rect::from_min_size(
                pos2(
                    page.center().x - width / 2.0,
                    page.top() + 18.0 - 10.0 * (1.0 - ease),
                ),
                vec2(width, height),
            );
            glass(&painter, sheet, 20.0);
            let inner = sheet.shrink(24.0);
            painter.text(
                inner.left_top(),
                Align2::LEFT_TOP,
                format!("{origin} says"),
                FontId::new(15.0, semibold()),
                TEXT,
            );
            let gh = galley.size().y;
            painter.galley(pos2(inner.left(), inner.top() + 34.0), galley, ROW_TEXT);
            let mut y = inner.top() + 34.0 + gh + 14.0;
            if kind == 2 {
                let field = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 40.0));
                painter.rect_filled(field, CornerRadius::same(12), Color32::from_rgb(10, 10, 13));
                painter.rect_stroke(
                    field,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, VIOLET),
                    StrokeKind::Inside,
                );
                let r = bare_edit(
                    ui,
                    field.shrink2(vec2(12.0, 10.0)),
                    "lumox_dialog_text",
                    text,
                    FontId::proportional(14.0),
                );
                if ease < 0.5 {
                    r.request_focus();
                }
                y += 56.0;
            }
            let _ = y;
            let ok = Rect::from_min_size(
                pos2(inner.right() - 90.0, inner.bottom() - 40.0),
                vec2(90.0, 40.0),
            );
            if crate::pages::white_pill(ui, ok, "lumox_dialog_ok", "OK").clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                out = Some(Resolve::DialogOk);
            }
            if kind > 0 {
                let cancel =
                    Rect::from_min_size(pos2(ok.left() - 100.0, ok.top()), vec2(90.0, 40.0));
                if crate::pages::ghost_pill(ui, cancel, "lumox_dialog_cancel", "Cancel", true)
                    .clicked()
                {
                    out = Some(Resolve::DialogCancel);
                }
            }
        });
    if out.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Some(if kind == 0 {
            Resolve::DialogOk
        } else {
            Resolve::DialogCancel
        });
    }
    out
}

/// The page's right-click menu: Servo's items, plus Lumox's own extras.
#[allow(clippy::too_many_arguments)]
fn context_menu(
    ctx: &egui::Context,
    content: Rect,
    menu: &ContextMenu,
    at: Pos2,
    page_url: Option<&str>,
    ease: f32,
    commands: &mut Vec<Command>,
) -> Option<Resolve> {
    let info = menu.element_info().clone();
    let mut rows: Vec<MenuRow> = Vec::new();
    for item in menu.items() {
        match item {
            ContextMenuItem::Item {
                label,
                action,
                enabled,
            } => {
                let label = match action {
                    ContextMenuAction::OpenLinkInNewWebView => "Open link in new tab".to_string(),
                    ContextMenuAction::OpenImageInNewView => "Open image in new tab".to_string(),
                    _ => label.clone(),
                };
                rows.push(MenuRow::Servo(label, *action, *enabled, shortcut(*action)));
            }
            ContextMenuItem::Separator => rows.push(MenuRow::Sep),
        }
    }
    // Lumox extras.
    let mut extras: Vec<(String, Command)> = Vec::new();
    if let Some(link) = &info.link_url {
        extras.push((
            "Open link in split view".into(),
            Command::SplitWithUrl(link.to_string()),
        ));
        extras.push(("Save link as…".into(), Command::Download(link.to_string())));
    }
    if let Some(img) = &info.image_url {
        extras.push(("Save image as…".into(), Command::Download(img.to_string())));
    }
    if let Some(url) = page_url {
        extras.push(("Bookmark this page".into(), Command::ToggleBookmark));
        extras.push(("Print…".into(), Command::OpenPrint));
        extras.push(("Hide an element…".into(), Command::Zap));
        extras.push(("Pick a colour…".into(), Command::PickColor));
        if url.starts_with("http") {
            extras.push(("Reader mode".into(), Command::ToggleReader));
            extras.push(("Screenshot…".into(), Command::Screenshot(true)));
            extras.push(("View page source".into(), Command::ViewSource));
        }
    }
    // DevTools on the element under the menu (Ctrl+Shift+C picks one instead).
    extras.push((
        "Inspect".into(),
        Command::Dev(crate::devtools::DevAction::InspectContext),
    ));
    rows.push(MenuRow::Sep);
    for (label, cmd) in extras {
        rows.push(MenuRow::Lumox(label, Some(cmd)));
    }

    let height: f32 = rows
        .iter()
        .map(|r| {
            if matches!(r, MenuRow::Sep) {
                13.0
            } else {
                36.0
            }
        })
        .sum::<f32>()
        + 16.0;
    let width = 260.0;
    let mut pos = at;
    if pos.x + width > content.right() - 8.0 {
        pos.x = (pos.x - width).max(content.left() + 8.0);
    }
    if pos.y + height > content.bottom() - 8.0 {
        pos.y = (pos.y - height).max(content.top() + 8.0);
    }
    let rect = Rect::from_min_size(pos2(pos.x, pos.y - 8.0 * (1.0 - ease)), vec2(width, height));
    // Taller than the window: shrink it to fit (drawing and clicks).
    let fit = crate::ui::fit_transform(rect, content.shrink(8.0));
    crate::ui::fit_layers(ctx, &[(Order::Tooltip, "lumox_page_menu")], fit);
    let mut out = None;
    let mut chosen: Option<Command> = None;
    egui::Area::new(Id::new("lumox_page_menu"))
        .order(Order::Tooltip)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_opacity(ease);
            // Shrunk to fit: clip after the shrink, not before it.
            ui.set_clip_rect(rect.expand(48.0));
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            glass(ui.painter(), r, 20.0);
            let mut y = r.top() + 8.0;
            for (k, row) in rows.iter_mut().enumerate() {
                match row {
                    MenuRow::Sep => {
                        let ly = y + 6.5;
                        ui.painter().line_segment(
                            [pos2(r.left() + 16.0, ly), pos2(r.right() - 16.0, ly)],
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                            ),
                        );
                        y += 13.0;
                    }
                    MenuRow::Servo(label, action, enabled, key) => {
                        let rr = Rect::from_min_size(
                            pos2(r.left() + 8.0, y),
                            vec2(r.width() - 16.0, 36.0),
                        );
                        if menu_row(ui, rr, k, label, key, *enabled) {
                            out = Some(Resolve::Menu(*action));
                        }
                        y += 36.0;
                    }
                    MenuRow::Lumox(label, cmd) => {
                        let rr = Rect::from_min_size(
                            pos2(r.left() + 8.0, y),
                            vec2(r.width() - 16.0, 36.0),
                        );
                        if menu_row(ui, rr, k, label, "", true) {
                            chosen = cmd.take();
                            out = Some(Resolve::Dismiss);
                        }
                        y += 36.0;
                    }
                }
            }
        });
    if let Some(cmd) = chosen {
        commands.push(cmd);
    }
    if out.is_none() && dismissed(ctx, fit.mul_rect(rect), ease) {
        out = Some(Resolve::Dismiss);
    }
    out
}

enum MenuRow {
    Servo(String, ContextMenuAction, bool, &'static str),
    Lumox(String, Option<Command>),
    Sep,
}

fn shortcut(action: ContextMenuAction) -> &'static str {
    match action {
        ContextMenuAction::GoBack => "Alt ←",
        ContextMenuAction::GoForward => "Alt →",
        ContextMenuAction::Reload => "Ctrl R",
        ContextMenuAction::Cut => "Ctrl X",
        ContextMenuAction::Copy => "Ctrl C",
        ContextMenuAction::Paste => "Ctrl V",
        ContextMenuAction::SelectAll => "Ctrl A",
        _ => "",
    }
}

/// One `.row` of the Menus mockup: 36 px, hover fill, shortcut on the right.
pub fn menu_row(
    ui: &mut egui::Ui,
    r: Rect,
    k: usize,
    label: &str,
    key: &str,
    enabled: bool,
) -> bool {
    let resp = ui.interact(
        r,
        ui.id().with(("lumox_cm_row", k)),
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
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    let a = if enabled { 255 } else { 100 };
    painter.text(
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        with_alpha(ROW_TEXT, a),
    );
    if !key.is_empty() {
        painter.text(
            pos2(r.right() - 12.0, r.center().y),
            Align2::RIGHT_CENTER,
            key,
            FontId::monospace(11.0),
            with_alpha(KEY_TEXT, a),
        );
    }
    enabled && resp.clicked()
}

fn color_popup(
    ctx: &egui::Context,
    picker: &mut ColorPicker,
    anchor: Rect,
    hex: &mut String,
    ease: f32,
) -> Option<Resolve> {
    const SWATCHES: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (82, 82, 91),
        (161, 161, 170),
        (255, 255, 255),
        (239, 68, 68),
        (249, 115, 22),
        (245, 158, 11),
        (234, 179, 8),
        (34, 197, 94),
        (16, 185, 129),
        (34, 211, 238),
        (59, 130, 246),
        (99, 102, 241),
        (139, 92, 246),
        (236, 72, 153),
        (244, 63, 94),
    ];
    let rect = Rect::from_min_size(
        pos2(anchor.left(), anchor.bottom() + 6.0 - 6.0 * (1.0 - ease)),
        vec2(232.0, 196.0),
    );
    let mut out = None;
    egui::Area::new(Id::new("lumox_color"))
        .order(Order::Tooltip)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_opacity(ease);
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            glass(ui.painter(), r, 18.0);
            for (k, (cr, cg, cb)) in SWATCHES.iter().enumerate() {
                let cell = Rect::from_min_size(
                    pos2(
                        r.left() + 16.0 + (k % 4) as f32 * 52.0,
                        r.top() + 16.0 + (k / 4) as f32 * 32.0,
                    ),
                    vec2(44.0, 24.0),
                );
                let resp = ui.interact(cell, Id::new(("lumox_color_sw", k)), Sense::click());
                let c = Color32::from_rgb(*cr, *cg, *cb);
                if resp.hovered() {
                    let g = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 12,
                        spread: 0,
                        color: with_alpha(c, 150),
                    };
                    ui.painter().add(g.as_shape(cell, 8u8));
                }
                ui.painter().rect_filled(cell, CornerRadius::same(8), c);
                ui.painter().rect_stroke(
                    cell,
                    CornerRadius::same(8),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                    StrokeKind::Inside,
                );
                if resp.clicked() {
                    *hex = format!("#{cr:02x}{cg:02x}{cb:02x}");
                    picker.select(Some(RgbColor {
                        red: *cr,
                        green: *cg,
                        blue: *cb,
                    }));
                }
            }
            let field =
                Rect::from_min_size(pos2(r.left() + 16.0, r.bottom() - 52.0), vec2(110.0, 36.0));
            ui.painter()
                .rect_filled(field, CornerRadius::same(12), Color32::from_rgb(10, 10, 13));
            ui.painter().rect_stroke(
                field,
                CornerRadius::same(12),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                StrokeKind::Inside,
            );
            bare_edit(
                ui,
                field.shrink2(vec2(10.0, 8.0)),
                "lumox_color_hex",
                hex,
                FontId::monospace(13.0),
            );
            let ok = Rect::from_min_size(
                pos2(r.right() - 16.0 - 80.0, r.bottom() - 52.0),
                vec2(80.0, 36.0),
            );
            if crate::pages::white_pill(ui, ok, "lumox_color_ok", "Done").clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                out = Some(Resolve::Color(parse_hex(hex)));
            }
        });
    if out.is_none() && dismissed(ctx, rect.union(anchor), ease) {
        out = Some(Resolve::Color(parse_hex(hex)));
    }
    out
}

fn parse_hex(hex: &str) -> Option<RgbColor> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(RgbColor {
        red: (v >> 16) as u8,
        green: (v >> 8) as u8,
        blue: v as u8,
    })
}

/// "example.com wants to use your camera" — under the address bar, like Chrome's.
fn permission_prompt(
    ctx: &egui::Context,
    content: Rect,
    prompt: &PermissionPrompt,
) -> Option<bool> {
    let rect = Rect::from_min_size(
        pos2(content.left() + 24.0, content.top() + 8.0),
        vec2(360.0, 150.0),
    );
    let mut out = None;
    egui::Area::new(Id::new("lumox_permission"))
        .order(Order::Tooltip)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            let painter = ui.painter().clone();
            glass(&painter, r, 20.0);
            crate::ui::draw_beam(&painter, r, 20.0, ui.input(|i| i.time) as f32, 1.0);
            let inner = r.shrink(20.0);
            painter.text(
                inner.left_top(),
                Align2::LEFT_TOP,
                &prompt.site,
                FontId::new(15.0, semibold()),
                TEXT,
            );
            painter.text(
                pos2(inner.left(), inner.top() + 26.0),
                Align2::LEFT_TOP,
                format!("wants to use your {}", feature_name(prompt.feature)),
                FontId::proportional(13.5),
                ROW_TEXT,
            );
            let unsupported = matches!(
                prompt.feature,
                PermissionFeature::Camera | PermissionFeature::Microphone
            );
            if unsupported {
                painter.text(
                    pos2(inner.left(), inner.top() + 48.0),
                    Align2::LEFT_TOP,
                    "Servo can't capture media on Windows yet",
                    FontId::proportional(11.5),
                    KEY_TEXT,
                );
            }
            let allow = Rect::from_min_size(
                pos2(inner.right() - 90.0, inner.bottom() - 38.0),
                vec2(90.0, 38.0),
            );
            let block =
                Rect::from_min_size(pos2(allow.left() - 100.0, allow.top()), vec2(90.0, 38.0));
            if crate::pages::white_pill(ui, allow, "lumox_perm_allow", "Allow").clicked() {
                out = Some(true);
            }
            if crate::pages::ghost_pill(ui, block, "lumox_perm_block", "Block", true).clicked() {
                out = Some(false);
            }
        });
    out
}

pub fn page_rect(min_x: i32, min_y: i32, max_x: i32, max_y: i32) -> PageRect {
    PageRect {
        min: (min_x, min_y),
        max: (max_x, max_y),
    }
}

/// A borderless one-line field filling `rect`, text centred vertically.
pub fn bare_edit(
    ui: &mut egui::Ui,
    rect: Rect,
    id: &str,
    text: &mut String,
    font: FontId,
) -> egui::Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_stroke = Stroke::NONE;
        v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
        let r = ui.put(
            rect,
            egui::TextEdit::singleline(text)
                .id(Id::new(id))
                .font(font)
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center)
                .min_size(rect.size())
                .desired_width(rect.width()),
        );
        text_menu(&r, Id::new(id), text, false, false);
        r
    })
    .inner
}

/// What a right-click on one of Lumox's own text fields chose.
#[derive(PartialEq, Eq)]
pub enum TextMenuChoice {
    None,
    /// "Paste and go" in the address bar: the field now holds the clipboard text.
    PasteAndGo,
}

/// The selected char range of a text field, sorted, or None when nothing is selected.
fn selection(ctx: &egui::Context, id: Id) -> Option<(usize, usize)> {
    let state = egui::text_edit::TextEditState::load(ctx, id)?;
    let range = state.cursor.char_range()?;
    let (a, b) = (range.primary.index.0, range.secondary.index.0);
    (a != b).then(|| (a.min(b), a.max(b)))
}

fn cursor_at(ctx: &egui::Context, id: Id, len: usize) -> usize {
    egui::text_edit::TextEditState::load(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index.0.min(len))
        .unwrap_or(len)
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

fn set_cursor(ctx: &egui::Context, id: Id, from: usize, to: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(from),
        CCursor::new(to),
    )));
    state.store(ctx, id);
}

pub fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

pub fn set_clipboard(text: &str) {
    if let Ok(mut c) = arboard::Clipboard::new() {
        let _ = c.set_text(text.to_string());
    }
}

/// Cut / Copy / Paste / Select all for a text field (plus "Paste and go" when
/// `paste_go` is set), shown on right-click in the glass menu style.
pub fn text_menu(
    response: &egui::Response,
    id: Id,
    text: &mut String,
    paste_go: bool,
    password: bool,
) -> TextMenuChoice {
    let mut choice = TextMenuChoice::None;
    let ctx = response.ctx.clone();
    if response.secondary_clicked() {
        // Keep the selection the user had, but make sure the field has focus.
        ctx.memory_mut(|m| m.request_focus(id));
    }
    response.context_menu(|ui| {
        ui.set_min_width(200.0);
        let sel = selection(&ctx, id);
        let has_clip = clipboard_text().is_some_and(|c| !c.is_empty());
        let item = |ui: &mut egui::Ui, label: &str, key: &str, enabled: bool| {
            ui.add_enabled(
                enabled,
                egui::Button::new(egui::RichText::new(label).size(13.5))
                    .shortcut_text(egui::RichText::new(key).monospace().size(11.0))
                    .min_size(vec2(200.0, 30.0)),
            )
            .clicked()
        };
        if item(ui, "Cut", "Ctrl X", sel.is_some() && !password) {
            if let Some((a, b)) = sel {
                let (ba, bb) = (byte_at(text, a), byte_at(text, b));
                set_clipboard(&text[ba..bb]);
                text.replace_range(ba..bb, "");
                set_cursor(&ctx, id, a, a);
            }
            ui.close();
        }
        if item(ui, "Copy", "Ctrl C", sel.is_some() && !password) {
            if let Some((a, b)) = sel {
                set_clipboard(&text[byte_at(text, a)..byte_at(text, b)]);
            }
            ui.close();
        }
        if item(ui, "Paste", "Ctrl V", has_clip) {
            if let Some(clip) = clipboard_text() {
                let clip = clip.replace(['\r', '\n'], " ");
                let (a, b) = sel.unwrap_or_else(|| {
                    let c = cursor_at(&ctx, id, text.chars().count());
                    (c, c)
                });
                let (ba, bb) = (byte_at(text, a), byte_at(text, b));
                text.replace_range(ba..bb, &clip);
                let end = a + clip.chars().count();
                set_cursor(&ctx, id, end, end);
            }
            ui.close();
        }
        if paste_go && item(ui, "Paste and go", "", has_clip) {
            if let Some(clip) = clipboard_text() {
                *text = clip.trim().to_string();
                choice = TextMenuChoice::PasteAndGo;
            }
            ui.close();
        }
        if item(ui, "Delete", "Del", sel.is_some()) {
            if let Some((a, b)) = sel {
                text.replace_range(byte_at(text, a)..byte_at(text, b), "");
                set_cursor(&ctx, id, a, a);
            }
            ui.close();
        }
        ui.separator();
        if item(ui, "Select all", "Ctrl A", !text.is_empty()) {
            set_cursor(&ctx, id, 0, text.chars().count());
            ui.close();
        }
        crate::ui::mark_popup(ui);
    });
    choice
}
