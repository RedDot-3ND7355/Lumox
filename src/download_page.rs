//! The download manager, from the Downloads mockup: a deep violet/cyan/pink
//! backdrop with drifting colour blobs, a big glass panel (title, search,
//! Open folder, Clear completed, liquid tabs and glass download cards) and a
//! side column with the "Now downloading" ring and the save settings.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::downloads::{self, Downloads, State, PARALLEL};
use crate::ui::{gradient_capsule, motion_scale, semibold, with_alpha};

const TABS: [&str; 4] = ["All", "Active", "Completed", "Failed"];
const WHITE_A: Color32 = Color32::from_rgba_premultiplied(160, 160, 160, 160);

#[derive(Default)]
pub struct DownloadPage {
    tab: usize,
    search: String,
}

fn in_tab(tab: usize, state: State) -> bool {
    match tab {
        1 => matches!(state, State::Active | State::Queued | State::Paused),
        2 => state == State::Done,
        3 => state == State::Failed,
        _ => true,
    }
}

/// Badge colour per file type, like the mockup's.
fn type_color(ext: &str) -> Color32 {
    match ext {
        "ZIP" | "7Z" | "RAR" => Color32::from_rgb(244, 63, 94),
        "GZ" | "TGZ" | "TAR" | "XZ" | "TXZ" => Color32::from_rgb(139, 92, 246),
        "EXE" | "MSI" | "MSIX" => Color32::from_rgb(245, 158, 11),
        "PDF" => Color32::from_rgb(251, 113, 133),
        "PNG" | "JPG" | "JPEG" | "WEBP" | "GIF" => Color32::from_rgb(34, 211, 238),
        "DOC" | "DOCX" | "ODT" => Color32::from_rgb(96, 165, 250),
        "XLS" | "XLSX" | "ODS" | "CSV" => Color32::from_rgb(52, 211, 153),
        _ => Color32::from_rgb(52, 211, 153),
    }
}

/// The mockup's `.g` glass: faint diagonal sheen, white rim, top highlight, deep shadow.
pub(crate) fn glass(painter: &egui::Painter, rect: Rect, radius: u8, strong: bool) {
    let shadow = egui::epaint::Shadow {
        offset: [0, 24],
        blur: 70,
        spread: 0,
        color: Color32::from_black_alpha(if strong { 150 } else { 60 }),
    };
    if strong {
        painter.add(shadow.as_shape(rect, radius));
    }
    crate::ui::gradient_rect(
        painter,
        rect,
        radius as f32,
        150.0,
        &[
            Color32::from_rgba_unmultiplied(255, 255, 255, if strong { 30 } else { 20 }),
            Color32::from_rgba_unmultiplied(255, 255, 255, 8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 5),
            Color32::from_rgba_unmultiplied(255, 255, 255, if strong { 18 } else { 12 }),
        ],
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, if strong { 36 } else { 26 }),
        ),
        StrokeKind::Inside,
    );
    let r = radius as f32;
    painter.line_segment(
        [
            pos2(rect.left() + r, rect.top() + 1.0),
            pos2(rect.right() - r, rect.top() + 1.0),
        ],
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, if strong { 80 } else { 48 }),
        ),
    );
}

/// The mockup's `.act` pill button.
pub(crate) fn act(
    ui: &mut egui::Ui,
    rect: Rect,
    id: impl std::hash::Hash,
    label: &str,
    enabled: bool,
) -> bool {
    let r = ui.interact(
        rect,
        Id::new(("lumox_dl_act", id)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover = ui
        .ctx()
        .animate_bool_with_time(r.id.with("h"), r.hovered() && enabled, 0.3);
    let painter = ui.painter();
    if hover > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(34, 211, 238, (85.0 * hover) as u8),
        };
        painter.add(g.as_shape(rect, 17u8));
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(17),
        Color32::from_rgba_unmultiplied(255, 255, 255, (18.0 + 18.0 * hover) as u8),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(17),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 46)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(113, 113, 122)
        },
    );
    enabled && r.clicked()
}

pub(crate) fn act_width(ui: &egui::Ui, label: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.5), Color32::WHITE)
        .size()
        .x
        + 30.0
}

impl DownloadPage {
    /// Returns true when the page should close.
    pub fn show(&mut self, ctx: &egui::Context, area: Rect, downloads: &mut Downloads) -> bool {
        let mut close = false;
        let time = ctx.input(|i| i.time) as f32;
        egui::Area::new(Id::new("lumox_downloads_page"))
            .order(egui::Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                let (page, _) = ui.allocate_exact_size(area.size(), Sense::click());
                let painter = ui.painter().with_clip_rect(page);
                painter.rect_filled(page, CornerRadius::ZERO, Color32::from_rgb(5, 4, 10));
                // Three slowly floating colour blobs behind the glass.
                let m = motion_scale();
                let blob = |x: f32, y: f32, size: f32, color: Color32, phase: f32, period: f32| {
                    let t = ((time * m) / period * std::f32::consts::TAU + phase).sin() * 0.5 + 0.5;
                    let c = pos2(page.left() + x + 30.0 * t, page.top() + y - 24.0 * t);
                    let s = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 220,
                        spread: 0,
                        color,
                    };
                    painter.add(s.as_shape(
                        Rect::from_center_size(c, Vec2::splat(size * 0.55)),
                        (size * 0.27) as u8,
                    ));
                };
                blob(
                    page.width() * 0.25,
                    360.0,
                    520.0,
                    Color32::from_rgba_unmultiplied(109, 40, 217, 120),
                    0.0,
                    14.0,
                );
                blob(
                    page.width() * 0.55,
                    620.0,
                    460.0,
                    Color32::from_rgba_unmultiplied(8, 145, 178, 110),
                    2.0,
                    18.0,
                );
                blob(
                    page.width() - 250.0,
                    250.0,
                    420.0,
                    Color32::from_rgba_unmultiplied(219, 39, 119, 90),
                    4.0,
                    16.0,
                );

                let pad = 28.0;
                let side_w = 330.0;
                let narrow = page.width() < 1000.0;
                let main = Rect::from_min_max(
                    pos2(page.left() + pad, page.top() + pad),
                    pos2(
                        if narrow {
                            page.right() - pad
                        } else {
                            page.right() - pad - side_w - 24.0
                        },
                        page.bottom() - pad,
                    ),
                );
                glass(&painter, main, 22, true);

                // ── Header ──────────────────────────────────────────────────
                let inner = main.shrink(26.0);
                let head_y = inner.top() + 20.0;
                painter.text(
                    pos2(inner.left(), head_y),
                    Align2::LEFT_CENTER,
                    "Downloads",
                    FontId::new(24.0, semibold()),
                    Color32::from_rgb(244, 244, 245),
                );
                let close_rect =
                    Rect::from_center_size(pos2(inner.right() - 14.0, head_y), Vec2::splat(32.0));
                let close_r = ui
                    .interact(close_rect, Id::new("lumox_dl_close"), Sense::click())
                    .on_hover_text("Close (Esc)");
                painter.text(
                    close_rect.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(18.0),
                    if close_r.hovered() {
                        Color32::WHITE
                    } else {
                        WHITE_A
                    },
                );
                if close_r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                let clear_w = act_width(ui, "Clear completed");
                let clear = Rect::from_min_size(
                    pos2(close_rect.left() - 12.0 - clear_w, head_y - 17.0),
                    vec2(clear_w, 34.0),
                );
                let folder_w = act_width(ui, "Open folder");
                let folder = Rect::from_min_size(
                    pos2(clear.left() - 10.0 - folder_w, head_y - 17.0),
                    vec2(folder_w, 34.0),
                );
                let any_done = downloads
                    .items
                    .iter()
                    .any(|i| matches!(i.state, State::Done | State::Failed));
                if act(ui, clear, "clear", "Clear completed", any_done) {
                    downloads.clear_completed();
                }
                if act(ui, folder, "folder", "Open folder", true) {
                    let f = downloads.folder();
                    let _ = std::fs::create_dir_all(&f);
                    downloads::show_in_folder(&f);
                }
                let search_w = (folder.left() - 16.0 - (inner.left() + 160.0)).min(280.0);
                if search_w > 120.0 {
                    let search = Rect::from_min_size(
                        pos2(folder.left() - 16.0 - search_w, head_y - 20.0),
                        vec2(search_w, 40.0),
                    );
                    painter.rect_filled(
                        search,
                        CornerRadius::same(20),
                        Color32::from_black_alpha(64),
                    );
                    painter.rect_stroke(
                        search,
                        CornerRadius::same(20),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 31)),
                        StrokeKind::Inside,
                    );
                    let ic = pos2(search.left() + 21.0, search.center().y);
                    let s = Stroke::new(1.5_f32, WHITE_A);
                    painter.circle_stroke(pos2(ic.x - 0.5, ic.y - 0.5), 4.4, s);
                    painter.line_segment(
                        [pos2(ic.x + 3.0, ic.y + 3.0), pos2(ic.x + 5.5, ic.y + 5.5)],
                        s,
                    );
                    let field = Rect::from_min_max(
                        pos2(search.left() + 36.0, search.center().y - 9.0),
                        pos2(search.right() - 14.0, search.center().y + 9.0),
                    );
                    ui.scope(|ui| {
                        let v = ui.visuals_mut();
                        v.extreme_bg_color = Color32::TRANSPARENT;
                        v.widgets.inactive.bg_stroke = Stroke::NONE;
                        v.widgets.hovered.bg_stroke = Stroke::NONE;
                        v.widgets.active.bg_stroke = Stroke::NONE;
                        v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
                        let r = ui.put(
                            field,
                            egui::TextEdit::singleline(&mut self.search)
                                .id(Id::new("lumox_dl_search"))
                                .font(FontId::proportional(13.5))
                                .margin(egui::Margin::ZERO)
                                .vertical_align(egui::Align::Center)
                                .hint_text("Search downloads"),
                        );
                        crate::page_controls::text_menu(
                            &r,
                            Id::new("lumox_dl_search"),
                            &mut self.search,
                            false,
                            false,
                        );
                    });
                }

                // ── Liquid tabs ─────────────────────────────────────────────
                let tabs_top = head_y + 38.0;
                let tab_w = 120.0;
                let strip = Rect::from_min_size(
                    pos2(inner.left(), tabs_top),
                    vec2(4.0 * tab_w + 3.0 * 4.0 + 8.0, 46.0),
                );
                painter.rect_filled(strip, CornerRadius::same(23), Color32::from_black_alpha(56));
                painter.rect_stroke(
                    strip,
                    CornerRadius::same(23),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
                    StrokeKind::Inside,
                );
                let target = self.tab as f32 * (tab_w + 4.0);
                let fast = ui.ctx().animate_value_with_time(
                    Id::new("lumox_dl_bead"),
                    target,
                    0.45 * m.max(0.01),
                );
                let slow = ui.ctx().animate_value_with_time(
                    Id::new("lumox_dl_bead2"),
                    target,
                    0.95 * m.max(0.01),
                );
                let bead = Color32::from_rgb(233, 231, 255);
                let big = Rect::from_min_size(
                    pos2(strip.left() + 4.0 + fast, strip.top() + 4.0),
                    vec2(tab_w, 38.0),
                );
                let small = Rect::from_min_size(
                    pos2(strip.left() + 20.0 + slow, strip.top() + 10.0),
                    vec2(88.0, 26.0),
                );
                let bridge = Rect::from_min_max(
                    pos2(big.left().min(small.left()), strip.top() + 12.0),
                    pos2(big.right().max(small.right()), strip.top() + 34.0),
                );
                painter.rect_filled(bridge, CornerRadius::same(11), bead);
                painter.rect_filled(small, CornerRadius::same(13), bead);
                painter.rect_filled(big, CornerRadius::same(19), bead);
                for (i, name) in TABS.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            strip.left() + 4.0 + i as f32 * (tab_w + 4.0),
                            strip.top() + 4.0,
                        ),
                        vec2(tab_w, 38.0),
                    );
                    if ui
                        .interact(r, Id::new(("lumox_dl_tab", i)), Sense::click())
                        .clicked()
                    {
                        self.tab = i;
                    }
                    let n = downloads
                        .items
                        .iter()
                        .filter(|d| in_tab(i, d.state))
                        .count();
                    let fg = if self.tab == i {
                        Color32::from_rgb(11, 10, 20)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 192)
                    };
                    let label =
                        painter.layout_no_wrap(name.to_string(), FontId::proportional(13.5), fg);
                    let count = painter.layout_no_wrap(
                        format!(" {n}"),
                        FontId::monospace(11.0),
                        with_alpha(fg, (fg.a() as f32 * 0.6) as u8),
                    );
                    let w = label.size().x + count.size().x;
                    let x = r.center().x - w / 2.0;
                    let lw = label.size().x;
                    painter.galley(pos2(x, r.center().y - label.size().y / 2.0), label, fg);
                    painter.galley(
                        pos2(x + lw, r.center().y - count.size().y / 2.0 + 1.0),
                        count,
                        fg,
                    );
                }

                // ── Cards ───────────────────────────────────────────────────
                let list = Rect::from_min_max(pos2(inner.left(), strip.bottom() + 20.0), inner.max);
                let q = self.search.to_lowercase();
                let shown: Vec<usize> = downloads
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| in_tab(self.tab, d.state))
                    .filter(|(_, d)| {
                        q.is_empty()
                            || d.name.to_lowercase().contains(&q)
                            || d.url.to_lowercase().contains(&q)
                    })
                    .map(|(i, _)| i)
                    .collect();
                let mut action: Option<(u64, &'static str)> = None;
                ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if shown.is_empty() {
                                ui.add_space(40.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new(if downloads.items.is_empty() {
                                            "No downloads yet"
                                        } else {
                                            "Nothing here"
                                        })
                                        .size(15.0)
                                        .color(Color32::from_rgb(244, 244, 245)),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Links to files (zip, exe, pdf, …) download here.",
                                        )
                                        .size(12.5)
                                        .color(WHITE_A),
                                    );
                                });
                            }
                            for (k, &i) in shown.iter().enumerate() {
                                let item = &downloads.items[i];
                                let (rect, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 86.0),
                                    Sense::hover(),
                                );
                                ui.add_space(12.0);
                                if let Some(a) = card(ui, rect, item, k, time) {
                                    action = Some((item.id, a));
                                }
                            }
                        });
                });
                if let Some((id, a)) = action {
                    match a {
                        "Pause" => downloads.pause(id),
                        "Resume" | "Retry" => downloads.resume(id),
                        "Cancel" => downloads.cancel(id),
                        "Open" => {
                            if let Some(item) = downloads.items.iter().find(|d| d.id == id) {
                                downloads::open_file(&item.path);
                            }
                        }
                        "Show" => {
                            if let Some(item) = downloads.items.iter().find(|d| d.id == id) {
                                downloads::show_in_folder(&item.path);
                            }
                        }
                        _ => {}
                    }
                }

                // ── Side column ─────────────────────────────────────────────
                if !narrow {
                    let side = Rect::from_min_max(
                        pos2(main.right() + 24.0, main.top()),
                        pos2(page.right() - pad, main.bottom()),
                    );
                    let ring_card = Rect::from_min_size(side.min, vec2(side.width(), 300.0));
                    glass(&painter, ring_card, 22, true);
                    painter.text(
                        pos2(ring_card.left() + 24.0, ring_card.top() + 30.0),
                        Align2::LEFT_CENTER,
                        "NOW DOWNLOADING",
                        FontId::monospace(11.0),
                        WHITE_A,
                    );
                    let active: Vec<&downloads::Item> = downloads
                        .items
                        .iter()
                        .filter(|d| d.state == State::Active)
                        .collect();
                    let (got, total): (u64, u64) = active.iter().fold((0, 0), |(g, t), d| {
                        (g + d.received, t + d.total.max(d.received))
                    });
                    let pct = if total > 0 {
                        got as f32 / total as f32
                    } else {
                        0.0
                    };
                    let shown_pct =
                        ui.ctx()
                            .animate_value_with_time(Id::new("lumox_dl_ring"), pct, 0.6);
                    let c = pos2(ring_card.center().x, ring_card.top() + 140.0);
                    ring(&painter, c, 85.0, shown_pct);
                    painter.circle_filled(
                        c,
                        73.0,
                        Color32::from_rgba_unmultiplied(11, 10, 20, 230),
                    );
                    painter.text(
                        pos2(c.x, c.y - 8.0),
                        Align2::CENTER_CENTER,
                        format!("{}", (shown_pct * 100.0).round()),
                        FontId::new(36.0, semibold()),
                        Color32::WHITE,
                    );
                    painter.text(
                        pos2(c.x, c.y + 22.0),
                        Align2::CENTER_CENTER,
                        format!("{} active", active.len()),
                        FontId::proportional(12.0),
                        WHITE_A,
                    );
                    let speed: f64 = active.iter().map(|d| d.speed).sum();
                    let left = if speed > 1.0 {
                        (total.saturating_sub(got)) as f64 / speed
                    } else {
                        f64::NAN
                    };
                    let stats_y = ring_card.bottom() - 46.0;
                    for (k, (value, label)) in [
                        (
                            format!("{}/s", downloads::human_size(speed as u64)),
                            "SPEED",
                        ),
                        (downloads::human_time(left), "LEFT"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let x = c.x + if k == 0 { -50.0 } else { 50.0 };
                        painter.text(
                            pos2(x, stats_y),
                            Align2::CENTER_CENTER,
                            value,
                            FontId::new(18.0, semibold()),
                            Color32::WHITE,
                        );
                        painter.text(
                            pos2(x, stats_y + 22.0),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::monospace(11.0),
                            WHITE_A,
                        );
                    }

                    let save = Rect::from_min_size(
                        pos2(side.left(), ring_card.bottom() + 24.0),
                        vec2(side.width(), 178.0),
                    );
                    glass(&painter, save, 22, true);
                    let x = save.left() + 22.0;
                    painter.text(
                        pos2(x, save.top() + 28.0),
                        Align2::LEFT_CENTER,
                        "SAVE TO",
                        FontId::monospace(11.0),
                        WHITE_A,
                    );
                    let folder = downloads.folder();
                    let shown = folder.display().to_string();
                    let home = std::env::var("USERPROFILE").unwrap_or_default();
                    let shown = if !home.is_empty() && shown.starts_with(&home) {
                        format!("~{}", &shown[home.len()..])
                    } else {
                        shown
                    };
                    painter.text(
                        pos2(x, save.top() + 56.0),
                        Align2::LEFT_CENTER,
                        crate::ui::truncate(&shown, 34),
                        FontId::monospace(13.0),
                        Color32::WHITE,
                    );
                    painter.line_segment(
                        [
                            pos2(x, save.top() + 80.0),
                            pos2(save.right() - 22.0, save.top() + 80.0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
                    );
                    for (k, (l, r)) in [
                        ("Ask where to save", "Off".to_string()),
                        ("Parallel downloads", PARALLEL.to_string()),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let y = save.top() + 108.0 + k as f32 * 32.0;
                        painter.text(
                            pos2(x, y),
                            Align2::LEFT_CENTER,
                            l,
                            FontId::proportional(13.5),
                            Color32::from_rgb(244, 244, 245),
                        );
                        painter.text(
                            pos2(save.right() - 22.0, y),
                            Align2::RIGHT_CENTER,
                            r,
                            FontId::proportional(13.5),
                            WHITE_A,
                        );
                    }
                }
            });
        close
    }
}

/// One download card: type badge · name + status · flowing bar · meta · action.
fn card(
    ui: &mut egui::Ui,
    rect: Rect,
    item: &downloads::Item,
    k: usize,
    time: f32,
) -> Option<&'static str> {
    let id = Id::new(("lumox_dl_card", item.id));
    let hovered = ui.rect_contains_pointer(rect);
    let lift = ui
        .ctx()
        .animate_bool_with_time(id.with("lift"), hovered, 0.45);
    let _ = k;
    let rect = rect.translate(vec2(0.0, -2.0 * crate::sidebar::back_out(lift)));
    let painter = ui.painter().clone();
    if lift > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 28,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, (51.0 * lift) as u8),
        };
        painter.add(g.as_shape(rect, 16u8));
    }
    glass(&painter, rect, 16, false);

    let ext = item.ext();
    let color = type_color(&ext);
    let badge = Rect::from_min_size(
        pos2(rect.left() + 18.0, rect.center().y - 23.0),
        Vec2::splat(46.0),
    );
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 18,
        spread: 0,
        color: with_alpha(color, 85),
    };
    painter.add(g.as_shape(badge, 14u8));
    painter.rect_filled(badge, CornerRadius::same(14), with_alpha(color, 34));
    painter.rect_stroke(
        badge,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, with_alpha(color, 136)),
        StrokeKind::Inside,
    );
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        &ext,
        FontId::monospace(11.0),
        Color32::WHITE,
    );

    let (status, status_color, action): (String, Color32, &'static str) = match item.state {
        State::Active => (
            if item.speed > 0.0 {
                format!(
                    "Downloading · {}/s",
                    downloads::human_size(item.speed as u64)
                )
            } else {
                "Downloading".into()
            },
            Color32::from_rgb(103, 232, 249),
            "Pause",
        ),
        State::Queued => ("Waiting".into(), Color32::from_rgb(196, 181, 253), "Pause"),
        State::Paused => ("Paused".into(), Color32::from_rgb(252, 211, 77), "Resume"),
        State::Done => ("Complete".into(), Color32::from_rgb(110, 231, 183), "Open"),
        State::Failed => ("Failed".into(), Color32::from_rgb(253, 164, 175), "Retry"),
    };

    let action_w = act_width(ui, action);
    let x0 = badge.right() + 16.0;
    // Secondary small action (Cancel while running, Show in folder when done).
    let second = match item.state {
        State::Done => Some(("Show", "Show in folder")),
        State::Failed | State::Paused | State::Active | State::Queued => Some(("Cancel", "Cancel")),
    };
    let act_rect = Rect::from_min_size(
        pos2(rect.right() - 18.0 - action_w, rect.center().y - 17.0),
        vec2(action_w, 34.0),
    );
    let mut x1 = act_rect.left() - 16.0;
    let mut out = None;
    if let Some((key, label)) = second {
        let w = act_width(ui, label);
        let r = Rect::from_min_size(
            pos2(act_rect.left() - 8.0 - w, act_rect.top()),
            vec2(w, 34.0),
        );
        if act(ui, r, (item.id, key), label, true) {
            out = Some(key);
        }
        x1 = r.left() - 16.0;
    }
    if act(ui, act_rect, (item.id, action), action, true) {
        out = Some(action);
    }

    let top = rect.top() + 16.0;
    let status_g = painter.layout_no_wrap(status, FontId::monospace(12.0), status_color);
    let status_w = status_g.size().x;
    painter.galley(pos2(x1 - status_w, top), status_g, status_color);
    let name_max = ((x1 - status_w - 12.0 - x0) / 7.6).max(8.0) as usize;
    painter.text(
        pos2(x0, top - 1.0),
        Align2::LEFT_TOP,
        crate::ui::truncate(&item.name, name_max),
        FontId::proportional(14.5),
        Color32::from_rgb(244, 244, 245),
    );

    // Flowing gradient bar (not for finished files).
    if item.state != State::Done {
        let track = Rect::from_min_max(
            pos2(x0, rect.center().y - 2.5),
            pos2(x1, rect.center().y + 2.5),
        );
        painter.rect_filled(
            track,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        );
        let f = item.fraction();
        let f = if item.total == 0 && item.state == State::Active {
            0.15 + 0.1 * (time * 2.0).sin().abs()
        } else {
            f
        };
        if f > 0.0 {
            let bar = Rect::from_min_max(
                track.min,
                pos2(track.left() + track.width() * f, track.bottom()),
            );
            let flow = if item.state == State::Active {
                (time / 1.8 * motion_scale()).fract()
            } else {
                0.0
            };
            let colors = [
                Color32::from_rgb(139, 92, 246),
                Color32::from_rgb(34, 211, 238),
                Color32::from_rgb(236, 72, 153),
                Color32::from_rgb(139, 92, 246),
            ];
            // Shift the colours along the bar to make them flow.
            let stops: Vec<Color32> = (0..=8)
                .map(|s| {
                    crate::ui::gradient_at(&colors, ((s as f32 / 8.0) * 0.5 - flow).rem_euclid(1.0))
                })
                .collect();
            let stops: Vec<Color32> = if item.state == State::Active {
                stops
            } else {
                stops.iter().map(|c| grey(*c)).collect()
            };
            if item.state == State::Active {
                let g = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(139, 92, 246, 170),
                };
                painter.add(g.as_shape(bar, 3u8));
            }
            gradient_capsule(&painter, bar, &stops);
        }
    }

    let meta = match item.state {
        State::Done => format!(
            "{} · {}",
            downloads::human_size(item.total.max(item.received)),
            item.host()
        ),
        State::Failed => format!(
            "{} · {}{}",
            item.error.clone().unwrap_or_else(|| "Error".into()),
            downloads::human_size(item.received),
            if item.total > 0 {
                format!(" of {}", downloads::human_size(item.total))
            } else {
                String::new()
            }
        ),
        _ if item.total > 0 => format!(
            "{} of {}",
            downloads::human_size(item.received),
            downloads::human_size(item.total)
        ),
        _ => downloads::human_size(item.received),
    };
    painter.text(
        pos2(x0, rect.bottom() - 16.0),
        Align2::LEFT_BOTTOM,
        crate::ui::truncate(&meta, 80),
        FontId::proportional(12.0),
        WHITE_A,
    );
    out
}

fn grey(c: Color32) -> Color32 {
    let l = (c.r() as f32 * 0.3 + c.g() as f32 * 0.59 + c.b() as f32 * 0.11) * 0.8;
    let g = |v: u8| ((v as f32) * 0.2 + l * 0.8) as u8;
    Color32::from_rgba_premultiplied(g(c.r()), g(c.g()), g(c.b()), c.a())
}

/// The progress ring: violet → cyan up to `f`, faint white after.
fn ring(painter: &egui::Painter, c: egui::Pos2, r: f32, f: f32) {
    let glow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 40,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(139, 92, 246, 85),
    };
    painter.add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r as u8));
    const N: u32 = 120;
    let mut mesh = egui::Mesh::default();
    for k in 0..N {
        let a0 = k as f32 / N as f32;
        let a1 = (k + 1) as f32 / N as f32;
        let color = if a0 < f {
            crate::ui::lerp_color(
                Color32::from_rgb(139, 92, 246),
                Color32::from_rgb(34, 211, 238),
                if f > 0.0 { a0 / f } else { 0.0 },
            )
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 20)
        };
        let at = |t: f32| {
            let a = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            egui::Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
        };
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(c, color);
        mesh.colored_vertex(at(a0), color);
        mesh.colored_vertex(at(a1), color);
        mesh.add_triangle(base, base + 1, base + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}
