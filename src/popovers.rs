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
#[derive(Clone)]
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
    /// An https page: the Certificate row and viewer.
    pub https: bool,
    /// The site's certificate chain, read for the viewer.
    pub cert: Option<crate::certview::CertState>,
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
    /// "Save card?" after a checkout form was sent.
    SaveCard(crate::vault::Card),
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
    /// The certificate viewer beside the site popover.
    cert_open: bool,
    /// Which certificate of the chain it shows.
    cert_sel: usize,
    /// "Copied", "Saved …".
    cert_note: Option<String>,
    /// Its height last frame (it's laid out as it's drawn).
    cert_height: f32,
    /// Moves and shrinks it to fit a small window (see `fit_transform`).
    fit: Option<egui::emath::TSTransform>,
}

const CERT_W: f32 = 452.0;
/// Height of the site popover's Certificate row (https pages).
const CERT_ROW: f32 = 64.0;

const LABEL: Color32 = Color32::from_rgba_premultiplied(168, 168, 168, 168);

impl Popovers {
    pub fn open(&mut self, popover: Popover, anchor: Pos2, time: f64) {
        self.current = Some(popover);
        self.anchor = anchor;
        self.opened_at = time;
    }

    pub fn close(&mut self) {
        self.current = None;
        self.cert_open = false;
        self.cert_note = None;
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Area the open popover covers (for mouse routing), with the
    /// certificate viewer beside it when that's open.
    pub fn rect(&self) -> Option<Rect> {
        let main = self.main_rect()?;
        let r = match self.cert_rect() {
            Some(c) => main.union(c),
            None => main,
        };
        Some(self.fit.map(|f| f.mul_rect(r)).unwrap_or(r))
    }

    fn cert_rect(&self) -> Option<Rect> {
        match (&self.current, self.cert_open) {
            (Some(Popover::SiteInfo(s)), true) if s.https => {
                let main = self.main_rect()?;
                Some(Rect::from_min_size(
                    pos2(main.right() + 14.0, main.top()),
                    vec2(CERT_W, self.cert_height.max(160.0)),
                ))
            }
            _ => None,
        }
    }

    fn main_rect(&self) -> Option<Rect> {
        let height = match self.current.as_ref()? {
            Popover::SiteInfo(s) => {
                290.0 + permissions_height(s) + if s.https { CERT_ROW } else { 0.0 }
            }
            Popover::Bookmark { .. } => 250.0,
            Popover::Downloads => 300.0,
            Popover::SavePassword { .. } => 214.0,
            Popover::SaveCard(_) => 214.0,
            Popover::Profile { adding } => {
                let n = crate::storage::profile_book().profiles.len() as f32;
                200.0 + n * 46.0 + if adding.is_some() { 52.0 } else { 0.0 } + 40.0
            }
        };
        Some(Rect::from_min_size(self.anchor, vec2(340.0, height)))
    }

    pub fn update_site(&mut self, summary: SiteSummary) {
        if let Some(Popover::SiteInfo(s)) = &mut self.current {
            if s.host != summary.host {
                self.cert_open = false;
                self.cert_sel = 0;
            }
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
        let Some(rect) = self.main_rect() else { return };
        // Too big for the window (with the certificate viewer beside it):
        // move it in, and shrink it if need be.
        let whole = match self.cert_rect() {
            Some(c) => rect.union(c),
            None => rect,
        };
        let fit = crate::ui::fit_transform(whole, ctx.content_rect().shrink(8.0));
        self.fit = Some(fit);
        crate::ui::fit_layers(
            ctx,
            &[
                (Order::Foreground, "lumox_popover"),
                (Order::Foreground, "lumox_cert_view"),
            ],
            fit,
        );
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
                // Shrunk to fit (fit_transform): the window's edge is applied
                // after the shrink, not before it.
                ui.set_clip_rect(rect.expand(48.0));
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
                        if site.https {
                            let row = Rect::from_min_size(
                                pos2(inner.left() - 4.0, y - 4.0),
                                vec2(inner.width() + 8.0, 52.0),
                            );
                            let r = ui.interact(row, Id::new("lumox_pop_cert"), Sense::click());
                            let on = self.cert_open;
                            painter.rect(
                                row,
                                CornerRadius::same(14),
                                if on {
                                    Color32::from_rgba_unmultiplied(139, 92, 246, 28)
                                } else if r.hovered() {
                                    Color32::from_white_alpha(14)
                                } else {
                                    Color32::from_white_alpha(6)
                                },
                                Stroke::new(
                                    1.0_f32,
                                    if on {
                                        Color32::from_rgba_unmultiplied(139, 92, 246, 85)
                                    } else {
                                        Color32::from_white_alpha(16)
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            cert_icon(&painter, pos2(row.left() + 22.0, row.center().y), tone);
                            painter.text(
                                pos2(row.left() + 42.0, row.top() + 9.0),
                                Align2::LEFT_TOP,
                                "Certificate",
                                FontId::proportional(13.5),
                                PAGE_TEXT,
                            );
                            let line = match &site.cert {
                                None | Some(crate::certview::CertState::Loading) => {
                                    "Reading the certificate…".to_string()
                                }
                                Some(crate::certview::CertState::Failed(_)) => {
                                    "Couldn't read it · click for details".to_string()
                                }
                                Some(crate::certview::CertState::Ready(rep)) => {
                                    let (verdict, _) =
                                        crate::certview::verdict(rep, site.cert_error);
                                    match rep.chain.first() {
                                        Some(leaf) if verdict == "Valid" => format!(
                                            "Valid until {} · {}",
                                            crate::certview::date(leaf.not_after),
                                            leaf.issuer
                                        ),
                                        Some(leaf) => format!("{verdict} · {}", leaf.issuer),
                                        None => verdict.to_string(),
                                    }
                                }
                            };
                            painter.text(
                                pos2(row.left() + 42.0, row.top() + 28.0),
                                Align2::LEFT_TOP,
                                crate::ui::truncate(&line, 40),
                                FontId::proportional(12.0),
                                MUTED,
                            );
                            chevron(&painter, pos2(row.right() - 16.0, row.center().y), MUTED);
                            if r.clicked() {
                                self.cert_open = !self.cert_open;
                                self.cert_sel = 0;
                                self.cert_note = None;
                            }
                            y += CERT_ROW;
                        }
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
                    Some(Popover::SaveCard(card)) => {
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
                        // A small card.
                        let c = badge.center();
                        let cardr = Rect::from_center_size(c, vec2(20.0, 14.0));
                        let ink = Color32::from_rgb(221, 214, 254);
                        painter.rect_stroke(
                            cardr,
                            CornerRadius::same(3),
                            Stroke::new(1.6_f32, ink),
                            StrokeKind::Middle,
                        );
                        painter.line_segment(
                            [
                                cardr.left_top() + vec2(0.0, 4.5),
                                cardr.right_top() + vec2(0.0, 4.5),
                            ],
                            Stroke::new(1.6_f32, ink),
                        );
                        painter.text(
                            pos2(badge.right() + 14.0, badge.top() + 2.0),
                            Align2::LEFT_TOP,
                            "Save card?",
                            FontId::new(15.0, semibold()),
                            PAGE_TEXT,
                        );
                        painter.text(
                            pos2(badge.right() + 14.0, badge.top() + 24.0),
                            Align2::LEFT_TOP,
                            "Encrypted with your Windows account",
                            FontId::proportional(11.5),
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
                            "CARD",
                            &format!(
                                "•••• {}  ·  {:02}/{:02}",
                                card.last4(),
                                card.exp_month,
                                card.exp_year % 100
                            ),
                        );
                        row(
                            inner.top() + 94.0,
                            "NAME",
                            if card.name.is_empty() {
                                "(none)"
                            } else {
                                card.name.as_str()
                            },
                        );
                        let y = inner.bottom() - 38.0;
                        let save =
                            Rect::from_min_size(pos2(inner.right() - 96.0, y), vec2(96.0, 38.0));
                        let never =
                            Rect::from_min_size(pos2(save.left() - 106.0, y), vec2(96.0, 38.0));
                        if pages::white_pill(ui, save, "lumox_card_save", "Save").clicked() {
                            commands.push(Command::SaveCard(card.clone()));
                            close = true;
                        }
                        if pages::ghost_pill(ui, never, "lumox_card_never", "Not now", true)
                            .clicked()
                        {
                            close = true;
                        }
                    }
                    Some(Popover::Profile { adding }) => {
                        // Who you are.
                        let name = crate::storage::look().0;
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
                        let current = crate::storage::profile().unwrap_or_default();
                        let mut others = crate::storage::profile_book().all();
                        others.retain(|p| p.dir != current);
                        for info in &others {
                            let p = &info.dir;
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
                            let label = info.label();
                            let tile = Rect::from_min_size(
                                pos2(row.left() + 8.0, row.center().y - 14.0),
                                vec2(28.0, 28.0),
                            );
                            let (cr, cg, cb) = info.rgb();
                            painter.rect_filled(
                                tile,
                                CornerRadius::same(9),
                                Color32::from_rgb(cr, cg, cb),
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
                                commands.push(Command::OpenProfile(p.clone()));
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
                                let clean = crate::storage::clean_profile_name(text);
                                if (pages::white_pill(ui, ok, "lumox_new_profile_ok", "Create")
                                    .clicked()
                                    || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    && !clean.is_empty()
                                {
                                    let dir = crate::storage::add_profile(text.trim());
                                    commands.push(Command::OpenProfile(dir));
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
        // The certificate viewer, beside the site popover.
        let cert_site = match &self.current {
            Some(Popover::SiteInfo(site)) if self.cert_open && site.https => Some(site.clone()),
            _ => None,
        };
        if let (Some(site), Some(crect)) = (cert_site, self.cert_rect()) {
            let crect = crect.translate(vec2(0.0, -8.0 * (1.0 - ease_of(self.opened_at, time))));
            egui::Area::new(Id::new("lumox_cert_view"))
                .order(Order::Foreground)
                .fixed_pos(crect.min)
                .show(ctx, |ui| {
                    ui.set_clip_rect(crect.expand(48.0).with_max_y(crect.top() + 2000.0));
                    let (h, closed) = cert_panel(
                        ui,
                        crect,
                        &site,
                        &mut self.cert_sel,
                        &mut self.cert_note,
                        time,
                        commands,
                    );
                    self.cert_height = h;
                    if closed {
                        self.cert_open = false;
                    }
                });
        }
        let rect = self.rect().unwrap_or(rect);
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

fn ease_of(opened_at: f64, time: f64) -> f32 {
    let t = (((time - opened_at) as f32) / (0.35 * motion_scale().max(0.01))).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn chevron(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8_f32, color);
    painter.line_segment([c + vec2(-3.0, -5.0), c + vec2(2.0, 0.0)], s);
    painter.line_segment([c + vec2(2.0, 0.0), c + vec2(-3.0, 5.0)], s);
}

/// A small certificate: a card with lines and a rosette.
fn cert_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.6_f32, color);
    let card = Rect::from_center_size(c + vec2(-1.0, -2.0), vec2(16.0, 11.0));
    painter.rect_stroke(card, CornerRadius::same(2), s, StrokeKind::Middle);
    painter.line_segment(
        [
            card.left_top() + vec2(3.5, 3.5),
            card.left_top() + vec2(10.0, 3.5),
        ],
        s,
    );
    painter.line_segment(
        [
            card.left_top() + vec2(3.5, 6.5),
            card.left_top() + vec2(7.5, 6.5),
        ],
        s,
    );
    let r = c + vec2(5.0, 5.0);
    painter.circle_filled(r, 3.6, Color32::from_rgb(14, 13, 22));
    painter.circle_stroke(r, 3.0, s);
}

const CERT_LABEL: Color32 = Color32::from_rgb(139, 139, 149);

/// Lay out `text` wrapped to `width` and paint it at `pos`; returns its height.
fn wrapped(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> f32 {
    let galley = painter.layout(text.to_string(), font, color, width);
    let h = galley.size().y;
    painter.galley(pos, galley, color);
    h
}

/// Small grey section heading ("CHAIN", "VALID"…).
fn cert_label(painter: &egui::Painter, pos: Pos2, text: &str) {
    painter.text(
        pos,
        Align2::LEFT_TOP,
        text,
        FontId::monospace(11.0),
        CERT_LABEL,
    );
}

fn soft_box(painter: &egui::Painter, r: Rect) {
    painter.rect(
        r,
        CornerRadius::same(14),
        Color32::from_white_alpha(6),
        Stroke::new(1.0_f32, Color32::from_white_alpha(16)),
        StrokeKind::Inside,
    );
}

/// The certificate viewer. Returns its height and whether it was closed.
fn cert_panel(
    ui: &mut egui::Ui,
    rect: Rect,
    site: &SiteSummary,
    sel: &mut usize,
    note: &mut Option<String>,
    time: f64,
    commands: &mut Vec<Command>,
) -> (f32, bool) {
    use crate::certview::{date, span, verdict, CertState};
    let mut closed = false;
    let painter = ui.painter().clone();
    // The height is only known once laid out: paint onto last frame's size,
    // and report the new one.
    let _ = ui.allocate_exact_size(rect.size(), Sense::click());
    glass(&painter, rect, 22.0);
    let inner = rect.shrink(20.0);
    let w = inner.width();
    let green = Color32::from_rgb(52, 211, 153);
    let red = Color32::from_rgb(248, 113, 113);
    let amber = Color32::from_rgb(245, 158, 11);

    let (verdict_text, problem, report) = match &site.cert {
        Some(CertState::Ready(rep)) => {
            let (v, p) = verdict(rep, site.cert_error);
            (v.to_string(), p, Some(rep.clone()))
        }
        Some(CertState::Failed(e)) => ("Unknown".to_string(), Some(e.clone()), None),
        _ => ("Reading…".to_string(), None, None),
    };
    let tone = match verdict_text.as_str() {
        "Valid" => green,
        "Reading…" | "Unknown" => amber,
        _ => red,
    };

    // Header: shield badge, title, host, verdict pill, close.
    let badge = Rect::from_min_size(inner.min, vec2(44.0, 44.0));
    painter.rect(
        badge,
        CornerRadius::same(14),
        crate::ui::with_alpha(tone, 30),
        Stroke::new(1.0_f32, crate::ui::with_alpha(tone, 85)),
        StrokeKind::Inside,
    );
    {
        let c = badge.center();
        let s = Stroke::new(1.9_f32, tone);
        let pts = vec![
            c + vec2(0.0, -9.0),
            c + vec2(8.0, -6.0),
            c + vec2(8.0, 0.0),
            c + vec2(5.0, 6.5),
            c + vec2(0.0, 9.0),
            c + vec2(-5.0, 6.5),
            c + vec2(-8.0, 0.0),
            c + vec2(-8.0, -6.0),
            c + vec2(0.0, -9.0),
        ];
        painter.add(egui::Shape::line(pts, s));
        if verdict_text == "Valid" {
            painter.line_segment([c + vec2(-3.5, 0.0), c + vec2(-1.0, 2.5)], s);
            painter.line_segment([c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)], s);
        } else {
            painter.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 1.0)], s);
            painter.circle_filled(c + vec2(0.0, 4.0), 1.1, tone);
        }
    }
    painter.text(
        pos2(badge.right() + 12.0, badge.top() + 3.0),
        Align2::LEFT_TOP,
        "Certificate",
        FontId::new(16.0, semibold()),
        PAGE_TEXT,
    );
    painter.text(
        pos2(badge.right() + 12.0, badge.top() + 25.0),
        Align2::LEFT_TOP,
        crate::ui::truncate(&site.host, 30),
        FontId::monospace(12.0),
        MUTED,
    );
    let close_r = Rect::from_center_size(
        pos2(inner.right() - 12.0, badge.center().y),
        vec2(28.0, 28.0),
    );
    let close = ui.interact(close_r, Id::new("lumox_cert_close"), Sense::click());
    if close.hovered() {
        painter.rect_filled(
            close_r,
            CornerRadius::same(9),
            Color32::from_white_alpha(14),
        );
    }
    for (a, b) in [
        (vec2(-4.5, -4.5), vec2(4.5, 4.5)),
        (vec2(4.5, -4.5), vec2(-4.5, 4.5)),
    ] {
        painter.line_segment(
            [close_r.center() + a, close_r.center() + b],
            Stroke::new(1.6_f32, if close.hovered() { PAGE_TEXT } else { MUTED }),
        );
    }
    if close.clicked() {
        closed = true;
    }
    let pill_font = FontId::new(11.5, semibold());
    let pw = painter
        .layout_no_wrap(verdict_text.clone(), pill_font.clone(), tone)
        .size()
        .x
        + 20.0;
    let pill = Rect::from_center_size(
        pos2(close_r.left() - 8.0 - pw / 2.0, badge.center().y),
        vec2(pw, 24.0),
    );
    painter.rect(
        pill,
        CornerRadius::same(12),
        crate::ui::with_alpha(tone, 26),
        Stroke::new(1.0_f32, crate::ui::with_alpha(tone, 100)),
        StrokeKind::Inside,
    );
    painter.text(
        pill.center(),
        Align2::CENTER_CENTER,
        &verdict_text,
        pill_font,
        tone,
    );
    let mut y = badge.bottom() + 14.0;

    // What's wrong (or why there's nothing to show).
    if let Some(p) = &problem {
        let text_w = w - 24.0;
        let galley = painter.layout(
            p.clone(),
            FontId::proportional(12.5),
            Color32::from_rgb(254, 202, 202),
            text_w,
        );
        let boxr = Rect::from_min_size(pos2(inner.left(), y), vec2(w, galley.size().y + 20.0));
        painter.rect(
            boxr,
            CornerRadius::same(12),
            crate::ui::with_alpha(red, 20),
            Stroke::new(1.0_f32, crate::ui::with_alpha(red, 68)),
            StrokeKind::Inside,
        );
        painter.galley(boxr.min + vec2(12.0, 10.0), galley, PAGE_TEXT);
        y = boxr.bottom() + 14.0;
    }

    let Some(report) = report else {
        if site.cert.is_none() || matches!(site.cert, Some(CertState::Loading)) {
            let c = pos2(inner.center().x, y + 26.0);
            let a = time as f32 * 5.0;
            painter.add(egui::Shape::line(
                (0..=20)
                    .map(|k| {
                        let t = a + k as f32 * 0.22;
                        c + vec2(t.cos(), t.sin()) * 11.0
                    })
                    .collect(),
                Stroke::new(2.0_f32, Color32::from_rgb(167, 139, 250)),
            ));
            ui.ctx().request_repaint();
            painter.text(
                pos2(inner.center().x, y + 52.0),
                Align2::CENTER_TOP,
                "Reading the certificate…",
                FontId::proportional(12.5),
                MUTED,
            );
            y += 80.0;
        }
        if matches!(site.cert, Some(CertState::Failed(_))) {
            let font = FontId::proportional(12.5);
            let bw = painter
                .layout_no_wrap("Try again".into(), font.clone(), PAGE_TEXT)
                .size()
                .x
                + 28.0;
            let b = Rect::from_min_size(pos2(inner.right() - bw, y), vec2(bw, 32.0));
            let r = ui.interact(b, Id::new("lumox_cert_retry"), Sense::click());
            painter.rect(
                b,
                CornerRadius::same(16),
                Color32::from_white_alpha(if r.hovered() { 20 } else { 10 }),
                Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
                StrokeKind::Inside,
            );
            painter.text(
                b.center(),
                Align2::CENTER_CENTER,
                "Try again",
                font,
                PAGE_TEXT,
            );
            if r.clicked() {
                commands.push(Command::RetryCertificate);
            }
            y += 32.0 + 14.0;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            closed = true;
        }
        return (y - rect.top() + 20.0 - 14.0, closed);
    };
    let n = report.chain.len();
    if *sel >= n {
        *sel = 0;
    }
    let cert = &report.chain[*sel];

    // Chain chips.
    cert_label(&painter, pos2(inner.left(), y), "CHAIN");
    y += 20.0;
    let mut x = inner.left();
    let chip_font = FontId::proportional(12.0);
    for (i, c) in report.chain.iter().enumerate() {
        let label = crate::ui::truncate(&c.name, 26);
        let tw = painter
            .layout_no_wrap(label.clone(), chip_font.clone(), PAGE_TEXT)
            .size()
            .x;
        let cw = tw + 40.0;
        if x + cw > inner.right() && x > inner.left() {
            x = inner.left();
            y += 34.0;
        }
        let chip = Rect::from_min_size(pos2(x, y), vec2(cw, 28.0));
        let r = ui.interact(chip, Id::new(("lumox_cert_chip", i)), Sense::click());
        let on = i == *sel;
        painter.rect(
            chip,
            CornerRadius::same(14),
            if on {
                Color32::from_rgba_unmultiplied(139, 92, 246, 38)
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(
                1.0_f32,
                if on {
                    Color32::from_rgb(167, 139, 250)
                } else if r.hovered() {
                    Color32::from_rgba_unmultiplied(167, 139, 250, 136)
                } else {
                    Color32::from_white_alpha(31)
                },
            ),
            StrokeKind::Inside,
        );
        painter.text(
            pos2(chip.left() + 12.0, chip.center().y),
            Align2::LEFT_CENTER,
            (i + 1).to_string(),
            FontId::monospace(10.0),
            CERT_LABEL,
        );
        painter.text(
            pos2(chip.left() + 26.0, chip.center().y),
            Align2::LEFT_CENTER,
            label,
            chip_font.clone(),
            if on { PAGE_TEXT } else { MUTED },
        );
        if r.clicked() {
            *sel = i;
            *note = None;
        }
        x += cw + 6.0;
    }
    y += 28.0 + 14.0;

    // Issued to / issued by.
    let half = (w - 10.0) / 2.0;
    let text_w = half - 24.0;
    let boxes = [
        ("ISSUED TO", &cert.subject, &cert.subject_org),
        ("ISSUED BY", &cert.issuer, &cert.issuer_org),
    ];
    let heights: Vec<f32> = boxes
        .iter()
        .map(|(_, main, org)| {
            let a = painter
                .layout(
                    main.to_string(),
                    FontId::proportional(13.5),
                    PAGE_TEXT,
                    text_w,
                )
                .size()
                .y;
            let b = if org.is_empty() {
                0.0
            } else {
                painter
                    .layout(org.to_string(), FontId::proportional(12.0), MUTED, text_w)
                    .size()
                    .y
                    + 2.0
            };
            a + b
        })
        .collect();
    let box_h = 12.0 + 14.0 + 6.0 + heights.iter().cloned().fold(0.0, f32::max) + 12.0;
    for (k, (label, main, org)) in boxes.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(inner.left() + k as f32 * (half + 10.0), y),
            vec2(half, box_h),
        );
        soft_box(&painter, r);
        cert_label(&painter, r.min + vec2(12.0, 12.0), label);
        let h = wrapped(
            &painter,
            r.min + vec2(12.0, 32.0),
            main,
            FontId::proportional(13.5),
            PAGE_TEXT,
            text_w,
        );
        if !org.is_empty() {
            wrapped(
                &painter,
                r.min + vec2(12.0, 34.0 + h),
                org,
                FontId::proportional(12.0),
                MUTED,
                text_w,
            );
        }
    }
    y += box_h + 10.0;

    // Validity.
    {
        let now = crate::certview::now_secs();
        let r = Rect::from_min_size(pos2(inner.left(), y), vec2(w, 76.0));
        soft_box(&painter, r);
        cert_label(&painter, r.min + vec2(12.0, 12.0), "VALID");
        let expired = now > cert.not_after;
        let left = if expired {
            format!("Expired {}", span(cert.not_after - now))
        } else if now < cert.not_before {
            format!("Starts {}", span(cert.not_before - now))
        } else {
            format!("Expires {}", span(cert.not_after - now))
        };
        painter.text(
            pos2(r.right() - 12.0, r.top() + 11.0),
            Align2::RIGHT_TOP,
            left,
            FontId::proportional(12.0),
            if expired {
                Color32::from_rgb(252, 165, 165)
            } else {
                MUTED
            },
        );
        let bar = Rect::from_min_size(r.min + vec2(12.0, 34.0), vec2(w - 24.0, 6.0));
        painter.rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(18));
        let total = (cert.not_after - cert.not_before).max(1) as f32;
        let used = ((now - cert.not_before) as f32 / total).clamp(0.0, 1.0);
        let fill = Rect::from_min_size(bar.min, vec2(bar.width() * used, bar.height()));
        if expired {
            painter.rect_filled(fill, CornerRadius::same(3), red);
        } else {
            crate::ui::gradient_rect(
                &painter,
                fill,
                3.0,
                90.0,
                &[green, Color32::from_rgb(34, 211, 238)],
            );
        }
        painter.text(
            pos2(r.left() + 12.0, r.bottom() - 12.0),
            Align2::LEFT_BOTTOM,
            format!("Issued {}", date(cert.not_before)),
            FontId::proportional(12.0),
            MUTED,
        );
        painter.text(
            pos2(r.right() - 12.0, r.bottom() - 12.0),
            Align2::RIGHT_BOTTOM,
            format!(
                "{} {}",
                if expired { "Expired" } else { "Expires" },
                date(cert.not_after)
            ),
            FontId::proportional(12.0),
            MUTED,
        );
        y = r.bottom() + 14.0;
    }

    // Other names it covers.
    if !cert.sans.is_empty() {
        cert_label(&painter, pos2(inner.left(), y), "ALSO VALID FOR");
        y += 20.0;
        let font = FontId::monospace(11.5);
        let mut x = inner.left();
        let shown = cert.sans.len().min(12);
        let mut labels: Vec<String> = cert.sans[..shown]
            .iter()
            .map(|s| crate::ui::truncate(s, 34))
            .collect();
        if cert.sans.len() > shown {
            labels.push(format!("+{} more", cert.sans.len() - shown));
        }
        for l in labels {
            let tw = painter
                .layout_no_wrap(l.clone(), font.clone(), PAGE_TEXT)
                .size()
                .x
                + 16.0;
            if x + tw > inner.right() && x > inner.left() {
                x = inner.left();
                y += 28.0;
            }
            let chip = Rect::from_min_size(pos2(x, y), vec2(tw, 22.0));
            painter.rect(
                chip,
                CornerRadius::same(8),
                Color32::from_white_alpha(10),
                Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
                StrokeKind::Inside,
            );
            painter.text(
                chip.center(),
                Align2::CENTER_CENTER,
                l,
                font.clone(),
                Color32::from_rgb(212, 212, 216),
            );
            x += tw + 6.0;
        }
        y += 22.0 + 14.0;
    }

    // Details.
    {
        let facts = [
            ("SHA-256", cert.sha256.clone(), true),
            ("Serial", cert.serial.clone(), true),
            ("Public key", cert.key.clone(), false),
            ("Signature", cert.signature.clone(), false),
        ];
        let value_w = w - 24.0 - 104.0;
        let layouts: Vec<_> = facts
            .iter()
            .map(|(_, v, mono)| {
                let font = if *mono {
                    FontId::monospace(11.5)
                } else {
                    FontId::proportional(12.5)
                };
                painter.layout(v.clone(), font, PAGE_TEXT, value_w)
            })
            .collect();
        let rows_h: f32 = layouts.iter().map(|g| g.size().y.max(16.0) + 16.0).sum();
        let r = Rect::from_min_size(pos2(inner.left(), y), vec2(w, rows_h + 8.0));
        soft_box(&painter, r);
        let mut ry = r.top() + 4.0;
        for (k, ((label, _, _), g)) in facts.iter().zip(layouts).enumerate() {
            let rh = g.size().y.max(16.0) + 16.0;
            painter.text(
                pos2(r.left() + 12.0, ry + 8.0),
                Align2::LEFT_TOP,
                *label,
                FontId::proportional(12.0),
                CERT_LABEL,
            );
            painter.galley(pos2(r.left() + 116.0, ry + 8.0), g, PAGE_TEXT);
            ry += rh;
            if k + 1 < facts.len() {
                painter.line_segment(
                    [pos2(r.left() + 12.0, ry), pos2(r.right() - 12.0, ry)],
                    Stroke::new(1.0_f32, Color32::from_white_alpha(10)),
                );
            }
        }
        y = r.bottom() + 14.0;
    }

    // Buttons.
    {
        let font = FontId::proportional(12.5);
        let labels = ["Save .pem…", "Copy fingerprint"];
        let mut x = inner.right();
        let mut clicked = [false; 2];
        for (k, l) in labels.iter().enumerate() {
            let bw = painter
                .layout_no_wrap(l.to_string(), font.clone(), PAGE_TEXT)
                .size()
                .x
                + 28.0;
            let b = Rect::from_min_size(pos2(x - bw, y), vec2(bw, 32.0));
            let r = ui.interact(b, Id::new(("lumox_cert_btn", k)), Sense::click());
            painter.rect(
                b,
                CornerRadius::same(16),
                Color32::from_white_alpha(if r.hovered() { 20 } else { 10 }),
                Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
                StrokeKind::Inside,
            );
            painter.text(
                b.center(),
                Align2::CENTER_CENTER,
                *l,
                font.clone(),
                PAGE_TEXT,
            );
            clicked[k] = r.clicked();
            x = b.left() - 8.0;
        }
        if clicked[1] {
            ui.ctx().copy_text(cert.sha256.clone());
            *note = Some("SHA-256 fingerprint copied".into());
        }
        if clicked[0] {
            let file: String = cert
                .name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let file = if file.is_empty() {
                "certificate".to_string()
            } else {
                file
            };
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{file}.pem"))
                .add_filter("Certificate", &["pem", "crt"])
                .set_title("Save the certificate")
                .save_file()
            {
                // The chosen certificate and the ones that vouch for it.
                let text = crate::certview::pem(&report.chain[*sel..]);
                *note = Some(match std::fs::write(&path, text) {
                    Ok(()) => format!(
                        "Saved {}",
                        path.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ),
                    Err(e) => format!("Couldn't save it: {e}"),
                });
            }
        }
        if let Some(n) = note.as_deref() {
            painter.text(
                pos2(inner.left(), y + 16.0),
                Align2::LEFT_CENTER,
                crate::ui::truncate(n, 30),
                FontId::proportional(12.0),
                Color32::from_rgb(103, 232, 249),
            );
        }
        y += 32.0;
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        closed = true;
    }
    (y - rect.top() + 20.0, closed)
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
