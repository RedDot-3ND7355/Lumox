//! Glass popovers anchored under the address bar, from the Popovers mockup:
//! site info (padlock) and "Bookmark added" (star).

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};

use crate::bookmarks::Bookmarks;
use crate::pages::{self, MUTED, PAGE_TEXT};
use crate::passwords::glass;
use crate::ui::{motion_scale, semibold, Command};

/// What Lumox knows about the current site, gathered by the app when the padlock is clicked.
pub struct SiteSummary {
    pub host: String,
    pub secure: bool,
    /// Site name as Servo's site data manager reports it (registrable domain).
    pub site: Option<String>,
    pub cookies: bool,
    pub local_storage: bool,
    pub session_storage: bool,
    pub cleared: bool,
}

pub enum Popover {
    SiteInfo(SiteSummary),
    Bookmark {
        url: String,
        title: String,
    },
    /// Downloads list (empty until Servo's download support lands).
    Downloads,
}

#[derive(Default)]
pub struct Popovers {
    pub current: Option<Popover>,
    anchor: Pos2,
    opened_at: f64,
}

const LABEL: Color32 = Color32::from_rgba_premultiplied(168, 168, 168, 168);

impl Popovers {
    pub fn open(&mut self, popover: Popover, anchor: Pos2, time: f64) {
        self.current = Some(popover);
        self.anchor = anchor;
        self.opened_at = time;
    }

    pub fn close(&mut self) {
        self.current = None;
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Area the open popover covers (for mouse routing).
    pub fn rect(&self) -> Option<Rect> {
        let height = match self.current.as_ref()? {
            Popover::SiteInfo(_) => 290.0,
            Popover::Bookmark { .. } => 250.0,
            Popover::Downloads => 170.0,
        };
        Some(Rect::from_min_size(self.anchor, vec2(340.0, height)))
    }

    pub fn update_site(&mut self, summary: SiteSummary) {
        if let Some(Popover::SiteInfo(s)) = &mut self.current {
            *s = summary;
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        bookmarks: &mut Bookmarks,
        commands: &mut Vec<Command>,
    ) {
        let Some(rect) = self.rect() else { return };
        let time = ctx.input(|i| i.time);
        // Pop in: drop 8 px and fade.
        let t =
            (((time - self.opened_at) as f32) / (0.35 * motion_scale().max(0.01))).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let rect = rect.translate(vec2(0.0, -8.0 * (1.0 - ease)));
        let mut close = false;
        egui::Area::new(Id::new("lumox_popover"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_opacity(ease);
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::click());
                let painter = ui.painter().clone();
                glass(&painter, rect, 22.0);
                let inner = rect.shrink(18.0);
                match self.current.as_mut() {
                    Some(Popover::SiteInfo(site)) => {
                        // Header: lock badge + host + status.
                        let badge = Rect::from_min_size(inner.min, vec2(40.0, 40.0));
                        let green = Color32::from_rgb(52, 211, 153);
                        let amber = Color32::from_rgb(245, 158, 11);
                        let tone = if site.secure { green } else { amber };
                        painter.rect_filled(
                            badge,
                            CornerRadius::same(12),
                            crate::ui::with_alpha(tone, 30),
                        );
                        lock(&painter, badge.center(), tone, site.secure);
                        painter.text(
                            pos2(badge.right() + 12.0, badge.top() + 2.0),
                            Align2::LEFT_TOP,
                            crate::ui::truncate(&site.host, 28),
                            FontId::new(15.0, semibold()),
                            PAGE_TEXT,
                        );
                        let status = if site.secure {
                            "Connection is secure"
                        } else {
                            "Connection is not secure"
                        };
                        painter.text(
                            pos2(badge.right() + 12.0, badge.top() + 22.0),
                            Align2::LEFT_TOP,
                            status,
                            FontId::proportional(12.5),
                            tone,
                        );

                        let mut y = badge.bottom() + 20.0;
                        painter.text(
                            pos2(inner.left(), y),
                            Align2::LEFT_TOP,
                            "COOKIES AND SITE DATA",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        y += 22.0;
                        let rows = [
                            ("Cookies", site.cookies),
                            ("Local storage", site.local_storage),
                            ("Session storage", site.session_storage),
                        ];
                        for (name, has) in rows {
                            painter.text(
                                pos2(inner.left(), y),
                                Align2::LEFT_TOP,
                                name,
                                FontId::proportional(13.5),
                                PAGE_TEXT,
                            );
                            painter.text(
                                pos2(inner.right(), y),
                                Align2::RIGHT_TOP,
                                if has { "Stored" } else { "None" },
                                FontId::proportional(13.0),
                                if has { PAGE_TEXT } else { MUTED },
                            );
                            y += 24.0;
                        }
                        y += 8.0;
                        let has_any = site.cookies || site.local_storage || site.session_storage;
                        let button =
                            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 40.0));
                        let label = if site.cleared {
                            "Site data cleared ✓"
                        } else {
                            "Clear site data"
                        };
                        if pages::ghost_pill(
                            ui,
                            button,
                            "lumox_pop_clear",
                            label,
                            has_any && site.site.is_some(),
                        )
                        .clicked()
                        {
                            if let Some(name) = &site.site {
                                commands.push(Command::ClearSite(name.clone()));
                            }
                        }
                        painter.text(
                            pos2(inner.left(), button.bottom() + 12.0),
                            Align2::LEFT_TOP,
                            "Permissions arrive when Servo exposes them",
                            FontId::proportional(11.5),
                            MUTED,
                        );
                    }
                    Some(Popover::Bookmark { url, title }) => {
                        let star_c = pos2(inner.left() + 10.0, inner.top() + 12.0);
                        crate::ui::star(
                            &painter,
                            star_c,
                            9.0,
                            Some(Color32::from_rgb(251, 191, 36)),
                            Color32::from_rgb(251, 191, 36),
                        );
                        painter.text(
                            pos2(inner.left() + 28.0, inner.top() + 2.0),
                            Align2::LEFT_TOP,
                            "Bookmark added",
                            FontId::new(15.0, semibold()),
                            PAGE_TEXT,
                        );
                        let mut y = inner.top() + 40.0;
                        painter.text(
                            pos2(inner.left(), y),
                            Align2::LEFT_TOP,
                            "NAME",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        y += 18.0;
                        let field =
                            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 34.0));
                        painter.rect_filled(
                            field,
                            CornerRadius::same(12),
                            Color32::from_rgb(10, 10, 13),
                        );
                        painter.rect_stroke(
                            field,
                            CornerRadius::same(12),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 30),
                            ),
                            StrokeKind::Inside,
                        );
                        let edit = ui
                            .scope(|ui| {
                                let v = ui.visuals_mut();
                                v.extreme_bg_color = Color32::TRANSPARENT;
                                v.widgets.inactive.bg_stroke = Stroke::NONE;
                                v.widgets.hovered.bg_stroke = Stroke::NONE;
                                v.widgets.active.bg_stroke = Stroke::NONE;
                                v.selection.stroke = Stroke::NONE;
                                ui.put(
                                    field.shrink2(vec2(10.0, 7.0)),
                                    egui::TextEdit::singleline(title)
                                        .font(FontId::proportional(13.5)),
                                )
                            })
                            .inner;
                        if edit.lost_focus() || edit.changed() {
                            bookmarks.rename(url, title);
                        }
                        y += 46.0;
                        painter.text(
                            pos2(inner.left(), y),
                            Align2::LEFT_TOP,
                            "FOLDER",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        y += 18.0;
                        let current = bookmarks.folder_of(url).unwrap_or(0);
                        let names: Vec<String> =
                            bookmarks.folders.iter().map(|f| f.name.clone()).collect();
                        let folder_rect =
                            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 34.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(folder_rect), |ui| {
                            egui::ComboBox::from_id_salt("lumox_pop_folder")
                                .width(inner.width())
                                .selected_text(names.get(current).cloned().unwrap_or_default())
                                .show_ui(ui, |ui| {
                                    for (i, name) in names.iter().enumerate() {
                                        if ui.selectable_label(i == current, name).clicked()
                                            && i != current
                                        {
                                            bookmarks.move_to(url, i);
                                        }
                                    }
                                });
                        });
                        y += 50.0;
                        let half = (inner.width() - 10.0) / 2.0;
                        let remove = Rect::from_min_size(pos2(inner.left(), y), vec2(half, 40.0));
                        let done = Rect::from_min_size(
                            pos2(inner.left() + half + 10.0, y),
                            vec2(half, 40.0),
                        );
                        if pages::ghost_pill(ui, remove, "lumox_pop_remove", "Remove", true)
                            .clicked()
                        {
                            bookmarks.toggle(url, title);
                            close = true;
                        }
                        if pages::white_pill(ui, done, "lumox_pop_done", "Done").clicked() {
                            close = true;
                        }
                    }
                    Some(Popover::Downloads) => {
                        painter.text(
                            inner.left_top(),
                            Align2::LEFT_TOP,
                            "DOWNLOADS",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        // Empty state: a soft arrow tray and a note.
                        let c = pos2(inner.center().x, inner.top() + 52.0);
                        let s = Stroke::new(1.8_f32, Color32::from_rgb(139, 92, 246));
                        painter.line_segment([pos2(c.x, c.y - 14.0), pos2(c.x, c.y + 6.0)], s);
                        painter.line(
                            vec![
                                pos2(c.x - 8.0, c.y - 2.0),
                                pos2(c.x, c.y + 6.0),
                                pos2(c.x + 8.0, c.y - 2.0),
                            ],
                            s,
                        );
                        painter.line_segment(
                            [pos2(c.x - 12.0, c.y + 14.0), pos2(c.x + 12.0, c.y + 14.0)],
                            s,
                        );
                        painter.text(
                            pos2(inner.center().x, c.y + 32.0),
                            Align2::CENTER_TOP,
                            "No downloads yet",
                            FontId::new(14.0, semibold()),
                            PAGE_TEXT,
                        );
                        painter.text(
                            pos2(inner.center().x, c.y + 54.0),
                            Align2::CENTER_TOP,
                            "Downloading files arrives with Servo's download support",
                            FontId::proportional(11.5),
                            MUTED,
                        );
                    }
                    None => {}
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
        // Click outside closes it.
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                // Other foreground layers (the folder list, the sidebar) don't close it.
                let over_combo = ctx
                    .layer_id_at(p)
                    .is_some_and(|l| l.order == Order::Foreground || l.order == Order::Tooltip);
                if !rect.expand(4.0).contains(p) && !over_combo && time - self.opened_at > 0.2 {
                    close = true;
                }
            }
        }
        if close {
            self.close();
        }
    }
}

fn lock(painter: &egui::Painter, c: Pos2, color: Color32, closed: bool) {
    let s = Stroke::new(1.8_f32, color);
    let body = Rect::from_center_size(pos2(c.x, c.y + 3.0), vec2(14.0, 10.0));
    painter.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
    let lift = if closed { 0.0 } else { -3.0 };
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = std::f32::consts::PI + std::f32::consts::PI * i as f32 / 12.0;
            pos2(c.x + 4.5 * a.cos(), c.y - 2.0 + lift + 5.0 * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(arc, s));
}
