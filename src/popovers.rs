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
    /// The certificate wasn't valid (Servo's certificate-error page).
    pub cert_error: bool,
    /// Remembered permission answers for this host: (feature, allowed).
    pub permissions: Vec<(String, bool)>,
}

/// Extra height the site popover needs for its permission rows.
fn permissions_height(site: &SiteSummary) -> f32 {
    if site.permissions.is_empty() {
        0.0
    } else {
        28.0 + site.permissions.len() as f32 * 30.0
    }
}

pub enum Popover {
    SiteInfo(SiteSummary),
    Bookmark {
        url: String,
        title: String,
    },
    /// Downloads list (empty until Servo's download support lands).
    Downloads,
    /// The profile card: this profile, other profiles, add one, guest window.
    Profile {
        adding: Option<String>,
    },
    /// "Save password?" after a sign-in form was sent.
    SavePassword {
        site: String,
        username: String,
        password: String,
        /// An existing login for this site and user gets the new password.
        update: bool,
    },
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
            Popover::SiteInfo(s) => 290.0 + permissions_height(s),
            Popover::Bookmark { .. } => 250.0,
            Popover::Downloads => 300.0,
            Popover::SavePassword { .. } => 214.0,
            Popover::Profile { adding } => {
                let n = crate::storage::profiles().len() as f32;
                200.0 + n * 46.0 + if adding.is_some() { 52.0 } else { 0.0 } + 40.0
            }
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
        downloads: &crate::downloads::Downloads,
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
                        let tone = if site.cert_error {
                            Color32::from_rgb(248, 113, 113)
                        } else if site.secure {
                            green
                        } else {
                            amber
                        };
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
                        let status = if site.cert_error {
                            "Certificate isn't valid"
                        } else if site.secure {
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
                        let mut y = button.bottom() + 16.0;
                        if site.permissions.is_empty() {
                            painter.text(
                                pos2(inner.left(), y - 4.0),
                                Align2::LEFT_TOP,
                                "No permissions asked for yet",
                                FontId::proportional(11.5),
                                MUTED,
                            );
                        } else {
                            painter.text(
                                pos2(inner.left(), y),
                                Align2::LEFT_TOP,
                                "PERMISSIONS",
                                FontId::monospace(11.0),
                                LABEL,
                            );
                            y += 24.0;
                            for (feature, allowed) in &site.permissions {
                                let row = Rect::from_min_size(
                                    pos2(inner.left(), y),
                                    vec2(inner.width(), 26.0),
                                );
                                let mut name = feature.clone();
                                if let Some(first) = name.get_mut(0..1) {
                                    first.make_ascii_uppercase();
                                }
                                painter.text(
                                    pos2(row.left(), row.center().y),
                                    Align2::LEFT_CENTER,
                                    name,
                                    FontId::proportional(13.5),
                                    PAGE_TEXT,
                                );
                                // Reset (forget the answer), then Allowed/Blocked, which flips it.
                                let reset = Rect::from_center_size(
                                    pos2(row.right() - 11.0, row.center().y),
                                    vec2(22.0, 22.0),
                                );
                                let r = ui.interact(
                                    reset,
                                    ui.id().with(("perm_reset", feature)),
                                    egui::Sense::click(),
                                );
                                let x_c = if r.hovered() { PAGE_TEXT } else { MUTED };
                                if r.hovered() {
                                    painter.rect_filled(
                                        reset,
                                        CornerRadius::same(6),
                                        Color32::from_white_alpha(14),
                                    );
                                }
                                let c = reset.center();
                                for (a, b) in [
                                    (vec2(-4.0, -4.0), vec2(4.0, 4.0)),
                                    (vec2(4.0, -4.0), vec2(-4.0, 4.0)),
                                ] {
                                    painter.line_segment(
                                        [c + a, c + b],
                                        egui::Stroke::new(1.4_f32, x_c),
                                    );
                                }
                                if r.on_hover_text("Ask again next time").clicked() {
                                    commands.push(Command::ForgetPermission(
                                        site.host.clone(),
                                        feature.clone(),
                                    ));
                                }
                                let tone = if *allowed {
                                    Color32::from_rgb(52, 211, 153)
                                } else {
                                    Color32::from_rgb(248, 113, 113)
                                };
                                let pill = Rect::from_min_max(
                                    pos2(reset.left() - 84.0, row.top() + 1.0),
                                    pos2(reset.left() - 6.0, row.bottom() - 1.0),
                                );
                                let p = ui.interact(
                                    pill,
                                    ui.id().with(("perm_flip", feature)),
                                    egui::Sense::click(),
                                );
                                painter.rect(
                                    pill,
                                    CornerRadius::same(13),
                                    crate::ui::with_alpha(tone, if p.hovered() { 44 } else { 26 }),
                                    egui::Stroke::new(1.0_f32, crate::ui::with_alpha(tone, 110)),
                                    egui::StrokeKind::Inside,
                                );
                                painter.text(
                                    pill.center(),
                                    Align2::CENTER_CENTER,
                                    if *allowed { "Allowed" } else { "Blocked" },
                                    FontId::proportional(12.0),
                                    tone,
                                );
                                if p.on_hover_text("Click to change").clicked() {
                                    commands.push(Command::RememberPermission(
                                        site.host.clone(),
                                        feature.clone(),
                                        !*allowed,
                                    ));
                                }
                                y += 30.0;
                            }
                        }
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
                                v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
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
                        // Header: label + "Show all".
                        painter.text(
                            inner.left_top(),
                            Align2::LEFT_TOP,
                            "DOWNLOADS",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        let all = Rect::from_min_size(
                            pos2(inner.right() - 64.0, inner.top() - 4.0),
                            vec2(64.0, 20.0),
                        );
                        let all_r = ui.interact(all, Id::new("lumox_pop_dl_all"), Sense::click());
                        painter.text(
                            all.right_center(),
                            Align2::RIGHT_CENTER,
                            "Show all",
                            FontId::proportional(12.5),
                            if all_r.hovered() {
                                PAGE_TEXT
                            } else {
                                Color32::from_rgb(165, 180, 252)
                            },
                        );
                        let mut open_manager = all_r.clicked();
                        let mut y = inner.top() + 28.0;
                        let recent: Vec<&crate::downloads::Item> =
                            downloads.items.iter().take(3).collect();
                        if recent.is_empty() {
                            let c = pos2(inner.center().x, inner.top() + 84.0);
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
                                pos2(c.x, c.y + 32.0),
                                Align2::CENTER_TOP,
                                "No downloads yet",
                                FontId::new(14.0, semibold()),
                                PAGE_TEXT,
                            );
                            painter.text(
                                pos2(c.x, c.y + 54.0),
                                Align2::CENTER_TOP,
                                "Links to files download here",
                                FontId::proportional(11.5),
                                MUTED,
                            );
                        }
                        for item in recent {
                            let row = Rect::from_min_size(
                                pos2(inner.left(), y),
                                vec2(inner.width(), 58.0),
                            );
                            let r = ui.interact(
                                row,
                                Id::new(("lumox_pop_dl", item.id)),
                                Sense::click(),
                            );
                            if r.hovered() {
                                painter.rect_filled(
                                    row.expand2(vec2(6.0, 0.0)),
                                    CornerRadius::same(12),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                                );
                            }
                            if r.clicked() {
                                if item.state == crate::downloads::State::Done {
                                    crate::downloads::open_file(&item.path);
                                } else {
                                    open_manager = true;
                                }
                            }
                            let status = match item.state {
                                crate::downloads::State::Done => "Open".to_string(),
                                crate::downloads::State::Failed => "Failed".into(),
                                crate::downloads::State::Paused => "Paused".into(),
                                _ => format!("{}%", (item.fraction() * 100.0).round()),
                            };
                            painter.text(
                                pos2(row.left(), row.top() + 8.0),
                                Align2::LEFT_TOP,
                                crate::ui::truncate(&item.name, 30),
                                FontId::proportional(13.5),
                                PAGE_TEXT,
                            );
                            painter.text(
                                pos2(row.right(), row.top() + 8.0),
                                Align2::RIGHT_TOP,
                                status,
                                FontId::monospace(12.0),
                                Color32::from_rgb(165, 180, 252),
                            );
                            if item.state != crate::downloads::State::Done {
                                let track = Rect::from_min_size(
                                    pos2(row.left(), row.top() + 31.0),
                                    vec2(row.width(), 4.0),
                                );
                                painter.rect_filled(
                                    track,
                                    CornerRadius::same(2),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                                );
                                let f = item.fraction();
                                if f > 0.0 {
                                    let bar = Rect::from_min_size(
                                        track.min,
                                        vec2(track.width() * f, 4.0),
                                    );
                                    let g = egui::epaint::Shadow {
                                        offset: [0, 0],
                                        blur: 10,
                                        spread: 0,
                                        color: Color32::from_rgba_unmultiplied(139, 92, 246, 150),
                                    };
                                    painter.add(g.as_shape(bar, 2u8));
                                    crate::ui::gradient_capsule(
                                        &painter,
                                        bar,
                                        &[
                                            Color32::from_rgb(139, 92, 246),
                                            Color32::from_rgb(34, 211, 238),
                                            Color32::from_rgb(236, 72, 153),
                                        ],
                                    );
                                }
                            }
                            let meta =
                                if item.total > 0 && item.state != crate::downloads::State::Done {
                                    format!(
                                        "{} of {}",
                                        crate::downloads::human_size(item.received),
                                        crate::downloads::human_size(item.total)
                                    )
                                } else {
                                    format!(
                                        "{} · {}",
                                        crate::downloads::human_size(item.total.max(item.received)),
                                        item.host()
                                    )
                                };
                            painter.text(
                                pos2(row.left(), row.top() + 42.0),
                                Align2::LEFT_TOP,
                                meta,
                                FontId::proportional(11.5),
                                MUTED,
                            );
                            y += 62.0;
                        }
                        // Bottom: open the full download manager.
                        let button = Rect::from_min_size(
                            pos2(inner.left(), rect.bottom() - 18.0 - 40.0),
                            vec2(inner.width(), 40.0),
                        );
                        if pages::ghost_pill(
                            ui,
                            button,
                            "lumox_pop_dl_manager",
                            "Open download manager",
                            true,
                        )
                        .clicked()
                        {
                            open_manager = true;
                        }
                        if open_manager {
                            commands.push(Command::OpenPage(crate::pages::PageKind::Downloads));
                            close = true;
                        }
                    }
                    Some(Popover::SavePassword {
                        site,
                        username,
                        password,
                        update,
                    }) => {
                        // Key badge in a violet glow.
                        let badge = Rect::from_min_size(inner.min, vec2(40.0, 40.0));
                        let violet = Color32::from_rgb(139, 92, 246);
                        let g = egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 18,
                            spread: 0,
                            color: crate::ui::with_alpha(violet, 90),
                        };
                        painter.add(g.as_shape(badge, 12u8));
                        painter.rect_filled(
                            badge,
                            CornerRadius::same(12),
                            crate::ui::with_alpha(violet, 40),
                        );
                        painter.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            "⚿",
                            FontId::proportional(20.0),
                            Color32::from_rgb(221, 214, 254),
                        );
                        painter.text(
                            pos2(badge.right() + 14.0, badge.top() + 2.0),
                            Align2::LEFT_TOP,
                            if *update {
                                "Update password?"
                            } else {
                                "Save password?"
                            },
                            FontId::new(15.0, semibold()),
                            PAGE_TEXT,
                        );
                        painter.text(
                            pos2(badge.right() + 14.0, badge.top() + 24.0),
                            Align2::LEFT_TOP,
                            crate::ui::truncate(site, 34),
                            FontId::monospace(11.5),
                            MUTED,
                        );
                        let row = |y: f32, label: &str, value: &str| {
                            painter.text(
                                pos2(inner.left(), y),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::monospace(11.0),
                                LABEL,
                            );
                            painter.text(
                                pos2(inner.left() + 90.0, y),
                                Align2::LEFT_CENTER,
                                value,
                                FontId::proportional(13.5),
                                PAGE_TEXT,
                            );
                        };
                        row(
                            inner.top() + 66.0,
                            "USERNAME",
                            if username.is_empty() {
                                "(none)"
                            } else {
                                username.as_str()
                            },
                        );
                        let dots: String = "•".repeat(password.chars().count().min(16));
                        row(inner.top() + 94.0, "PASSWORD", &dots);
                        let y = inner.bottom() - 38.0;
                        let save =
                            Rect::from_min_size(pos2(inner.right() - 96.0, y), vec2(96.0, 38.0));
                        let never =
                            Rect::from_min_size(pos2(save.left() - 106.0, y), vec2(96.0, 38.0));
                        if pages::white_pill(
                            ui,
                            save,
                            "lumox_pw_save",
                            if *update { "Update" } else { "Save" },
                        )
                        .clicked()
                        {
                            commands.push(Command::SavePassword(
                                site.clone(),
                                username.clone(),
                                password.clone(),
                            ));
                            close = true;
                        }
                        if pages::ghost_pill(ui, never, "lumox_pw_never", "Not now", true).clicked()
                        {
                            close = true;
                        }
                    }
                    Some(Popover::Profile { adding }) => {
                        // Who you are.
                        let name = crate::storage::profile().unwrap_or_else(|| {
                            std::env::var("USERNAME").unwrap_or_else(|_| "You".into())
                        });
                        let av = Rect::from_min_size(inner.min, vec2(44.0, 44.0));
                        let t = ui.input(|i| i.time) as f32;
                        crate::ui::conic_rim(&painter, av, 22.0, &crate::ui::RIM, t);
                        painter.circle_filled(av.center(), 20.5, Color32::from_rgb(10, 10, 13));
                        let letter = name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_default();
                        painter.text(
                            av.center(),
                            Align2::CENTER_CENTER,
                            letter,
                            FontId::new(15.0, semibold()),
                            Color32::WHITE,
                        );
                        painter.text(
                            pos2(av.right() + 14.0, av.top() + 4.0),
                            Align2::LEFT_TOP,
                            crate::ui::truncate(&name, 22),
                            FontId::new(15.0, semibold()),
                            PAGE_TEXT,
                        );
                        let status = match crate::storage::mode() {
                            crate::storage::Mode::Private => "Private window",
                            crate::storage::Mode::Guest => "Guest window",
                            crate::storage::Mode::Normal => "Local profile · saved on this PC",
                        };
                        painter.text(
                            pos2(av.right() + 14.0, av.top() + 25.0),
                            Align2::LEFT_TOP,
                            status,
                            FontId::proportional(12.0),
                            MUTED,
                        );
                        let mut y = av.bottom() + 18.0;
                        painter.text(
                            pos2(inner.left(), y),
                            Align2::LEFT_TOP,
                            "OTHER PROFILES",
                            FontId::monospace(11.0),
                            LABEL,
                        );
                        y += 22.0;
                        let current = crate::storage::profile();
                        let mut others: Vec<String> = crate::storage::profiles();
                        if current.is_some() {
                            others.insert(0, String::new()); // the main profile
                        }
                        others.retain(|p| Some(p) != current.as_ref());
                        for p in &others {
                            let row = Rect::from_min_size(
                                pos2(inner.left() - 6.0, y),
                                vec2(inner.width() + 12.0, 42.0),
                            );
                            let r = ui.interact(
                                row,
                                Id::new(("lumox_pop_prof", p.as_str())),
                                Sense::click(),
                            );
                            if r.hovered() {
                                painter.rect_filled(
                                    row,
                                    CornerRadius::same(12),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                                );
                            }
                            let label = if p.is_empty() {
                                "Main profile".to_string()
                            } else {
                                p.clone()
                            };
                            let tile = Rect::from_min_size(
                                pos2(row.left() + 8.0, row.center().y - 14.0),
                                vec2(28.0, 28.0),
                            );
                            let hash = label
                                .bytes()
                                .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                            painter.rect_filled(
                                tile,
                                CornerRadius::same(9),
                                crate::ui::spectrum_at((hash % 1000) as f32 / 1000.0),
                            );
                            painter.text(
                                tile.center(),
                                Align2::CENTER_CENTER,
                                label
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_default(),
                                FontId::new(12.0, semibold()),
                                Color32::BLACK,
                            );
                            painter.text(
                                pos2(tile.right() + 12.0, row.center().y),
                                Align2::LEFT_CENTER,
                                &label,
                                FontId::proportional(14.0),
                                PAGE_TEXT,
                            );
                            if r.clicked() {
                                commands.push(Command::NewWindow(if p.is_empty() {
                                    "main".into()
                                } else {
                                    p.clone()
                                }));
                                close = true;
                            }
                            y += 46.0;
                        }
                        // + Add profile.
                        if adding.is_some() {
                            {
                                let text = adding.as_mut().unwrap();
                                let field = Rect::from_min_size(
                                    pos2(inner.left(), y),
                                    vec2(inner.width() - 80.0, 38.0),
                                );
                                painter.rect_filled(
                                    field,
                                    CornerRadius::same(12),
                                    Color32::from_rgb(10, 10, 13),
                                );
                                painter.rect_stroke(
                                    field,
                                    CornerRadius::same(12),
                                    Stroke::new(1.0_f32, Color32::from_rgb(139, 92, 246)),
                                    StrokeKind::Inside,
                                );
                                let resp = crate::page_controls::bare_edit(
                                    ui,
                                    field.shrink2(vec2(12.0, 9.0)),
                                    "lumox_new_profile",
                                    text,
                                    FontId::proportional(14.0),
                                );
                                resp.request_focus();
                                let ok = Rect::from_min_size(
                                    pos2(field.right() + 8.0, y),
                                    vec2(72.0, 38.0),
                                );
                                let clean: String = text
                                    .chars()
                                    .filter(|c| {
                                        c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_'
                                    })
                                    .collect::<String>()
                                    .trim()
                                    .to_string();
                                if (pages::white_pill(ui, ok, "lumox_new_profile_ok", "Create")
                                    .clicked()
                                    || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    && !clean.is_empty()
                                {
                                    crate::storage::add_profile(&clean);
                                    commands.push(Command::NewWindow(clean));
                                    close = true;
                                }
                                y += 52.0;
                            }
                        } else {
                            {
                                let row = Rect::from_min_size(
                                    pos2(inner.left() - 6.0, y),
                                    vec2(inner.width() + 12.0, 42.0),
                                );
                                let r =
                                    ui.interact(row, Id::new("lumox_pop_add_prof"), Sense::click());
                                if r.hovered() {
                                    painter.rect_filled(
                                        row,
                                        CornerRadius::same(12),
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                                    );
                                }
                                painter.text(
                                    pos2(row.left() + 22.0, row.center().y),
                                    Align2::CENTER_CENTER,
                                    "+",
                                    FontId::proportional(18.0),
                                    Color32::from_rgb(196, 181, 253),
                                );
                                painter.text(
                                    pos2(row.left() + 48.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    "Add profile",
                                    FontId::proportional(14.0),
                                    PAGE_TEXT,
                                );
                                if r.clicked() {
                                    *adding = Some(String::new());
                                }
                                y += 46.0;
                            }
                        }
                        painter.line_segment(
                            [pos2(inner.left(), y + 4.0), pos2(inner.right(), y + 4.0)],
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                            ),
                        );
                        y += 12.0;
                        let half = (inner.width() - 8.0) / 2.0;
                        let guest = Rect::from_min_size(pos2(inner.left(), y), vec2(half, 38.0));
                        let private = Rect::from_min_size(
                            pos2(inner.left() + half + 8.0, y),
                            vec2(half, 38.0),
                        );
                        if pages::ghost_pill(ui, guest, "lumox_pop_guest", "Guest window", true)
                            .clicked()
                        {
                            commands.push(Command::NewWindow("guest".into()));
                            close = true;
                        }
                        if pages::ghost_pill(
                            ui,
                            private,
                            "lumox_pop_private",
                            "Private window",
                            true,
                        )
                        .clicked()
                        {
                            commands.push(Command::NewWindow("private".into()));
                            close = true;
                        }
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
