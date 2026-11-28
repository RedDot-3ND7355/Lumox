//! The password manager, built from the Passwords mockup: a page over the
//! web content with drifting cyan/violet/pink blobs, a big glass panel
//! (title, vault badge, search, Import and + Add, liquid tabs, glass login
//! cards with Weak/Reused flags) and a side column with the password checkup
//! ring and a beam-rimmed detail panel (copy, reveal, change on site, edit,
//! delete).

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Order, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};

use crate::download_page::{act, act_width};
use crate::ui::{
    draw_beam, gradient_rect, motion_scale, semibold, spectrum_at, with_alpha, TEXT, TEXT_DIM,
};
use crate::vault::{generate_password, Health, Login, Vault};

const TABS: [&str; 5] = ["All", "Weak", "Reused", "Passkeys", "Cards"];
/// The Cards tab: saved payment cards (see wallet.rs).
const CARDS_TAB: usize = 4;
const WEAK: Color32 = Color32::from_rgb(251, 113, 133);
const REUSED: Color32 = Color32::from_rgb(251, 191, 36);
const GOOD: Color32 = Color32::from_rgb(52, 211, 153);
const SOFT: Color32 = Color32::from_rgba_premultiplied(160, 160, 160, 160);

#[derive(Default)]
struct Editor {
    /// `None` when adding a new login.
    index: Option<usize>,
    site: String,
    username: String,
    password: String,
    show_password: bool,
}

#[derive(Default)]
pub struct PasswordManager {
    open: bool,
    tab: usize,
    selected: Option<usize>,
    search: String,
    reveal: bool,
    editor: Option<Editor>,
    confirm_delete: bool,
    /// When the selection last changed (the detail panel slides in).
    picked_at: f64,
    copied: Option<(&'static str, f64)>,
    /// Result of the last CSV import, shown briefly under the header.
    import_note: Option<(String, f64)>,
    wallet: crate::wallet::WalletView,
}

/// What the page asks the browser to do.
#[derive(Default)]
pub struct PasswordsOutput {
    /// "Change on site": open this address in a new tab.
    pub open_url: Option<String>,
}

impl PasswordManager {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.reveal = false;
        self.editor = None;
        self.confirm_delete = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.reveal = false;
        self.editor = None;
    }

    fn pick(&mut self, index: Option<usize>, now: f64) {
        if index != self.selected {
            self.selected = index;
            self.reveal = false;
            self.confirm_delete = false;
            self.picked_at = now;
        }
    }

    /// Draw the manager over `area` (the web content).
    pub fn show(&mut self, ctx: &egui::Context, area: Rect, vault: &mut Vault) -> PasswordsOutput {
        let mut out = PasswordsOutput::default();
        if !self.open {
            return out;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.editor.is_some() {
                self.editor = None;
            } else {
                self.close();
                return out;
            }
        }
        let now = ctx.input(|i| i.time);
        let time = now as f32;
        let health = vault.health();
        // Default selection: the first login.
        if self.selected.is_none() && self.editor.is_none() && !vault.logins().is_empty() {
            self.selected = Some(0);
        }

        egui::Area::new(Id::new("lumox_pw_window"))
            .order(Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                let (page, _) = ui.allocate_exact_size(area.size(), Sense::click());
                let painter = ui.painter().with_clip_rect(page);
                painter.rect_filled(page, CornerRadius::ZERO, Color32::from_rgb(5, 4, 10));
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
                    page.width() * 0.2,
                    420.0,
                    520.0,
                    Color32::from_rgba_unmultiplied(14, 116, 144, 110),
                    0.0,
                    15.0,
                );
                blob(
                    page.width() * 0.55,
                    600.0,
                    480.0,
                    Color32::from_rgba_unmultiplied(109, 40, 217, 120),
                    2.0,
                    18.0,
                );
                blob(
                    page.width() - 240.0,
                    230.0,
                    440.0,
                    Color32::from_rgba_unmultiplied(190, 24, 93, 90),
                    4.0,
                    16.0,
                );

                let pad = 28.0;
                let side_w = 380.0;
                let narrow = page.width() < 1050.0;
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
                crate::download_page::glass(&painter, main, 22, true);
                let inner = main.shrink(26.0);
                self.header(ui, &painter, inner, vault, now);
                let strip_top = inner.top() + 38.0;
                self.tabs(ui, &painter, inner, strip_top, vault, &health);
                let list = Rect::from_min_max(pos2(inner.left(), strip_top + 66.0), inner.max);
                if self.tab == CARDS_TAB {
                    self.wallet.show(ui, list, vault, time, now);
                } else {
                    self.list(ui, list, vault, &health, now);
                }

                if self.tab == CARDS_TAB {
                    // No login detail beside the cards.
                } else if !narrow {
                    let side = Rect::from_min_max(
                        pos2(main.right() + 24.0, main.top()),
                        pos2(page.right() - pad, main.bottom()),
                    );
                    let check = Rect::from_min_size(side.min, vec2(side.width(), 140.0));
                    checkup(&painter, check, &health);
                    let detail =
                        Rect::from_min_max(pos2(side.left(), check.bottom() + 24.0), side.max);
                    if let Some(url) = self.detail(ui, &painter, detail, vault, &health, time, now)
                    {
                        out.open_url = Some(url);
                    }
                } else if self.editor.is_some() || self.selected.is_some() {
                    // Narrow window: the detail panel floats over the list's right side.
                    let detail = Rect::from_min_max(
                        pos2(
                            main.right() - 380.0_f32.min(main.width() - 40.0) - 12.0,
                            strip_top + 60.0,
                        ),
                        pos2(main.right() - 12.0, main.bottom() - 12.0),
                    );
                    if let Some(url) = self.detail(ui, &painter, detail, vault, &health, time, now)
                    {
                        out.open_url = Some(url);
                    }
                }
            });
        out
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        vault: &mut Vault,
        now: f64,
    ) {
        let y = inner.top() + 20.0;
        painter.text(
            pos2(inner.left(), y),
            Align2::LEFT_CENTER,
            "Passwords",
            FontId::new(24.0, semibold()),
            Color32::from_rgb(244, 244, 245),
        );
        // Vault badge.
        let (text, color) = match (&vault.problem, vault.is_encrypted_on_disk()) {
            (Some(p), _) => (crate::ui::truncate(p, 52), REUSED),
            (None, true) => (
                "Vault encrypted · protected by your Windows account".to_string(),
                GOOD,
            ),
            (None, false) => ("Kept for this session only".to_string(), REUSED),
        };
        let galley = painter.layout_no_wrap(
            text,
            FontId::proportional(12.0),
            Color32::from_rgb(167, 243, 208),
        );
        let badge = Rect::from_min_size(
            pos2(inner.left() + 136.0, y - 15.0),
            vec2(galley.size().x + 44.0, 30.0),
        );
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: with_alpha(color, 51),
        };
        painter.add(g.as_shape(badge, 15u8));
        painter.rect_filled(badge, CornerRadius::same(15), with_alpha(color, 26));
        painter.rect_stroke(
            badge,
            CornerRadius::same(15),
            Stroke::new(1.0_f32, with_alpha(color, 85)),
            StrokeKind::Inside,
        );
        lock(
            painter,
            pos2(badge.left() + 18.0, badge.center().y),
            13.0,
            Stroke::new(1.6_f32, Color32::from_rgb(167, 243, 208)),
        );
        let gw = galley.size();
        painter.galley(
            pos2(badge.left() + 32.0, badge.center().y - gw.y / 2.0),
            galley,
            Color32::WHITE,
        );

        // Right: close, + Add, Import, search.
        let close = Rect::from_center_size(pos2(inner.right() - 14.0, y), Vec2::splat(32.0));
        let close_r = ui
            .interact(close, Id::new("lumox_pw_close"), Sense::click())
            .on_hover_text("Close (Esc)");
        painter.text(
            close.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(18.0),
            if close_r.hovered() {
                Color32::WHITE
            } else {
                SOFT
            },
        );
        if close_r.clicked() {
            self.close();
        }
        let add_w = act_width(ui, "+ Add");
        let add = Rect::from_min_size(
            pos2(close.left() - 12.0 - add_w, y - 17.0),
            vec2(add_w, 34.0),
        );
        let add_r = ui.interact(add, Id::new("lumox_pw_add"), Sense::click());
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 20,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                if add_r.hovered() { 110 } else { 85 },
            ),
        };
        painter.add(glow.as_shape(add, 17u8));
        painter.rect_filled(
            add,
            CornerRadius::same(17),
            Color32::from_rgb(250, 250, 250),
        );
        painter.text(
            add.center(),
            Align2::CENTER_CENTER,
            "+ Add",
            FontId::proportional(12.5),
            Color32::BLACK,
        );
        if add_r.clicked() {
            self.editor = Some(Editor::default());
            self.picked_at = now;
        }
        let import_w = act_width(ui, "Import");
        let import = Rect::from_min_size(
            pos2(add.left() - 10.0 - import_w, y - 17.0),
            vec2(import_w, 34.0),
        );
        ui.interact(import, Id::new("lumox_pw_import_tip"), Sense::hover())
            .on_hover_text(
                "Import a passwords .csv exported from Chrome, Edge, Firefox or Bitwarden",
            );
        if let Some((note, at)) = &self.import_note {
            if now - at < 5.0 {
                painter.text(
                    pos2(import.right(), import.bottom() + 14.0),
                    Align2::RIGHT_CENTER,
                    note,
                    FontId::proportional(12.0),
                    Color32::from_rgb(196, 181, 253),
                );
                ui.ctx().request_repaint();
            }
        }
        if act(ui, import, "pw_import", "Import", true) {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Passwords CSV", &["csv"])
                .set_title("Import passwords")
                .pick_file()
            {
                let result = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| vault.import_csv(&text));
                self.import_note = Some((
                    match result {
                        Ok(0) => "No new passwords in that file".to_string(),
                        Ok(n) => format!("Imported {n} password{}", if n == 1 { "" } else { "s" }),
                        Err(e) => e,
                    },
                    now,
                ));
            }
        }
        let search_w = (import.left() - 14.0 - (badge.right() + 14.0)).min(240.0);
        if search_w > 120.0 {
            let search = Rect::from_min_size(
                pos2(import.left() - 14.0 - search_w, y - 20.0),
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
            let s = Stroke::new(1.5_f32, SOFT);
            painter.circle_stroke(pos2(ic.x - 0.5, ic.y - 0.5), 4.4, s);
            painter.line_segment(
                [pos2(ic.x + 3.0, ic.y + 3.0), pos2(ic.x + 5.5, ic.y + 5.5)],
                s,
            );
            let field = Rect::from_min_max(
                pos2(search.left() + 36.0, search.center().y - 10.0),
                pos2(search.right() - 14.0, search.center().y + 10.0),
            );
            plain_field(
                ui,
                field,
                "lumox_pw_search",
                &mut self.search,
                "Search passwords",
                false,
                FontId::proportional(13.5),
            );
        }
    }

    fn tabs(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        vault: &Vault,
        health: &[Health],
    ) {
        let tab_w = 120.0;
        let strip = Rect::from_min_size(
            pos2(inner.left(), top),
            vec2(
                TABS.len() as f32 * tab_w + (TABS.len() - 1) as f32 * 4.0 + 8.0,
                46.0,
            ),
        );
        painter.rect_filled(strip, CornerRadius::same(23), Color32::from_black_alpha(56));
        painter.rect_stroke(
            strip,
            CornerRadius::same(23),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
            StrokeKind::Inside,
        );
        let m = motion_scale().max(0.01);
        let target = self.tab as f32 * (tab_w + 4.0);
        let fast = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_pw_bead"), target, 0.45 * m);
        let slow = ui
            .ctx()
            .animate_value_with_time(Id::new("lumox_pw_bead2"), target, 0.95 * m);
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
                .interact(r, Id::new(("lumox_pw_tab", i)), Sense::click())
                .clicked()
            {
                self.tab = i;
            }
            let n = if i == CARDS_TAB {
                vault.cards().len()
            } else {
                health.iter().filter(|h| in_tab(i, **h)).count()
            };
            let fg = if self.tab == i {
                Color32::from_rgb(11, 10, 20)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 192)
            };
            let label = painter.layout_no_wrap(name.to_string(), FontId::proportional(13.5), fg);
            let count = painter.layout_no_wrap(
                format!(" {n}"),
                FontId::monospace(11.0),
                with_alpha(fg, (fg.a() as f32 * 0.6) as u8),
            );
            let (lw, lh, ch, cw) = (
                label.size().x,
                label.size().y,
                count.size().y,
                count.size().x,
            );
            let x = r.center().x - (lw + cw) / 2.0;
            painter.galley(pos2(x, r.center().y - lh / 2.0), label, fg);
            painter.galley(pos2(x + lw, r.center().y - ch / 2.0 + 1.0), count, fg);
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, list: Rect, vault: &Vault, health: &[Health], now: f64) {
        let q = self.search.to_lowercase();
        let shown: Vec<usize> = (0..vault.logins().len())
            .filter(|&i| in_tab(self.tab, health[i]))
            .filter(|&i| {
                let l = &vault.logins()[i];
                q.is_empty()
                    || l.site.to_lowercase().contains(&q)
                    || l.username.to_lowercase().contains(&q)
            })
            .collect();
        let mut picked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            crate::pages::neon_scroll(ui, "lumox_pw_scroll", None, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
                if shown.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        let (title, sub) = if vault.logins().is_empty() {
                            ("No saved passwords yet", "Use + Add to save one. They're encrypted with your Windows account.")
                        } else if self.tab == 3 {
                            ("No passkeys yet", "Passkeys arrive when Servo supports WebAuthn.")
                        } else {
                            ("Nothing here", "No logins match.")
                        };
                        ui.label(RichText::new(title).size(15.0).color(Color32::from_rgb(244, 244, 245)));
                        ui.label(RichText::new(sub).size(12.5).color(SOFT));
                    });
                }
                for &i in &shown {
                    let login = &vault.logins()[i];
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
                    let selected = self.selected == Some(i) && self.editor.is_none();
                    let lift = ui.ctx().animate_bool_with_time(response.id.with("lift"), response.hovered(), 0.45);
                    let sel = ui.ctx().animate_bool_with_time(response.id.with("sel"), selected, 0.3);
                    let rect = rect.translate(vec2(0.0, -2.0 * crate::sidebar::back_out(lift)));
                    let painter = ui.painter();
                    let violet = Color32::from_rgb(139, 92, 246);
                    let glow = (51.0 * lift).max(85.0 * sel);
                    if glow > 1.0 {
                        let g = egui::epaint::Shadow { offset: [0, 0], blur: 26, spread: 0, color: with_alpha(violet, glow as u8) };
                        painter.add(g.as_shape(rect, 16u8));
                    }
                    card_glass(painter, rect, crate::ui::lerp_color(Color32::from_rgba_unmultiplied(255, 255, 255, 26), violet, sel));
                    let color = site_color(&login.site);
                    let tile = Rect::from_min_size(pos2(rect.left() + 16.0, rect.center().y - 20.0), Vec2::splat(40.0));
                    letter_tile(painter, tile, 12, &login.site, color, 16.0);
                    painter.text(pos2(tile.right() + 14.0, rect.center().y - 9.0), Align2::LEFT_CENTER, crate::ui::truncate(&login.site, 48), FontId::proportional(14.5), Color32::from_rgb(244, 244, 245));
                    painter.text(pos2(tile.right() + 14.0, rect.center().y + 10.0), Align2::LEFT_CENTER, crate::ui::truncate(&login.username, 48), FontId::proportional(12.5), SOFT);
                    let flag = match health[i] {
                        Health::Weak => Some(("Weak", WEAK)),
                        Health::Reused => Some(("Reused", REUSED)),
                        Health::Ok => None,
                    };
                    if let Some((text, c)) = flag {
                        let g = painter.layout_no_wrap(text.into(), FontId::monospace(11.5), crate::ui::lerp_color(c, Color32::WHITE, 0.6));
                        let chip = Rect::from_min_size(pos2(rect.right() - 16.0 - g.size().x - 20.0, rect.center().y - 12.0), vec2(g.size().x + 20.0, 24.0));
                        painter.rect_filled(chip, CornerRadius::same(12), with_alpha(c, 31));
                        painter.rect_stroke(chip, CornerRadius::same(12), Stroke::new(1.0_f32, with_alpha(c, 102)), StrokeKind::Inside);
                        let gs = g.size();
                        painter.galley(chip.center() - gs / 2.0, g, Color32::WHITE);
                    }
                    if response.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
        if let Some(i) = picked {
            self.editor = None;
            self.pick(Some(i), now);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn detail(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        vault: &mut Vault,
        health: &[Health],
        time: f32,
        now: f64,
    ) -> Option<String> {
        // Beam-rimmed dark glass that slides in from the right when the selection changes.
        let p =
            (((now - self.picked_at) as f32) / (0.55 * motion_scale().max(0.01))).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - p).powi(3);
        if p < 1.0 {
            ui.ctx().request_repaint();
        }
        crate::download_page::glass(painter, rect, 24, true);
        painter.rect_filled(
            rect,
            CornerRadius::same(24),
            Color32::from_rgba_unmultiplied(11, 10, 18, 204),
        );
        draw_beam(painter, rect, 24.0, time, 1.0);
        let inner = rect.shrink(24.0).translate(vec2(18.0 * (1.0 - e), 0.0));
        let mut open_url = None;

        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_opacity(e.max(0.05));
            ui.spacing_mut().item_spacing = vec2(8.0, 16.0);
            if let Some(editor) = &mut self.editor {
                let title = if editor.index.is_some() {
                    "Edit login"
                } else {
                    "Add login"
                };
                ui.label(
                    RichText::new(title)
                        .size(18.0)
                        .family(semibold())
                        .color(TEXT),
                );
                labelled(ui, "Site", |ui| {
                    box_field(
                        ui,
                        "lumox_pw_ed_site",
                        &mut editor.site,
                        "example.com",
                        false,
                    );
                });
                labelled(ui, "Username", |ui| {
                    box_field(
                        ui,
                        "lumox_pw_ed_user",
                        &mut editor.username,
                        "you@example.com",
                        false,
                    );
                });
                let mut generate = false;
                let mut toggle = false;
                let show = editor.show_password;
                labelled(ui, "Password", |ui| {
                    let r = box_field_with(
                        ui,
                        "lumox_pw_ed_pass",
                        &mut editor.password,
                        "",
                        !show,
                        76.0,
                    );
                    let eye = Rect::from_center_size(
                        pos2(r.right() - 58.0, r.center().y),
                        Vec2::splat(32.0),
                    );
                    let gen = Rect::from_center_size(
                        pos2(r.right() - 24.0, r.center().y),
                        Vec2::splat(32.0),
                    );
                    if icon_button(ui, eye, "lumox_pw_ed_eye", Glyph::Eye, show)
                        .on_hover_text(if show { "Hide" } else { "Show" })
                        .clicked()
                    {
                        toggle = true;
                    }
                    if icon_button(ui, gen, "lumox_pw_ed_gen", Glyph::Sparkle, false)
                        .on_hover_text("Generate a strong password")
                        .clicked()
                    {
                        generate = true;
                    }
                });
                if toggle {
                    editor.show_password = !editor.show_password;
                }
                if generate {
                    editor.password = generate_password();
                    editor.show_password = true;
                }
                if !editor.password.is_empty() {
                    let (text, color) = if crate::vault::is_weak(&editor.password) {
                        ("Weak password", WEAK)
                    } else {
                        ("Strong password", GOOD)
                    };
                    ui.label(RichText::new(text).size(12.0).color(color));
                }
                let valid = !editor.site.trim().is_empty() && !editor.password.is_empty();
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let cancel =
                    Rect::from_min_size(pos2(row.right() - 96.0, row.top()), vec2(96.0, 44.0));
                let save = Rect::from_min_max(row.min, pos2(cancel.left() - 10.0, row.bottom()));
                let save_clicked = beam_pill(ui, save, "lumox_pw_save", "Save", valid);
                let cancel_clicked = act(ui, cancel, "pw_cancel", "Cancel", true);
                if save_clicked {
                    let login = Login {
                        site: clean_site(&editor.site),
                        username: editor.username.trim().to_string(),
                        password: editor.password.clone(),
                    };
                    match editor.index {
                        Some(index) => vault.update(index, login),
                        None => vault.add(login),
                    }
                    self.editor = None;
                    self.selected = None;
                } else if cancel_clicked {
                    self.editor = None;
                }
                return;
            }

            let Some(index) = self.selected.filter(|i| *i < vault.logins().len()) else {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Pick a login").size(16.0).color(TEXT));
                    ui.label(
                        RichText::new("Its details show up here.")
                            .size(12.5)
                            .color(TEXT_DIM),
                    );
                });
                return;
            };
            let login = vault.logins()[index].clone();
            let color = site_color(&login.site);

            // Header: big tile, site, "SAVED LOGIN".
            let (head, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            let tile = Rect::from_min_size(head.min, Vec2::splat(48.0));
            let g = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 24,
                spread: 0,
                color: with_alpha(color, 136),
            };
            ui.painter().add(g.as_shape(tile, 14u8));
            letter_tile(ui.painter(), tile, 14, &login.site, color, 18.0);
            ui.painter().text(
                pos2(tile.right() + 14.0, head.top() + 4.0),
                Align2::LEFT_TOP,
                crate::ui::truncate(&login.site, 26),
                FontId::new(18.0, semibold()),
                Color32::from_rgb(244, 244, 245),
            );
            ui.painter().text(
                pos2(tile.right() + 14.0, head.top() + 29.0),
                Align2::LEFT_TOP,
                "SAVED LOGIN",
                FontId::monospace(11.0),
                SOFT,
            );

            let mut copy = None;
            labelled(ui, "Username", |ui| {
                let r = value_box(ui, &login.username, FontId::proportional(14.0));
                let b =
                    Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), Vec2::splat(32.0));
                if icon_button(ui, b, "lumox_pw_copy_user", Glyph::Copy, false)
                    .on_hover_text("Copy username")
                    .clicked()
                {
                    copy = Some(("username", login.username.clone()));
                }
            });
            labelled(ui, "Password", |ui| {
                let shown = if self.reveal {
                    login.password.clone()
                } else {
                    "•".repeat(12)
                };
                let r = value_box(ui, &shown, FontId::monospace(14.0));
                let eye =
                    Rect::from_center_size(pos2(r.right() - 58.0, r.center().y), Vec2::splat(32.0));
                let b =
                    Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), Vec2::splat(32.0));
                if icon_button(ui, eye, "lumox_pw_eye", Glyph::Eye, self.reveal)
                    .on_hover_text(if self.reveal {
                        "Hide password"
                    } else {
                        "Show password"
                    })
                    .clicked()
                {
                    self.reveal = !self.reveal;
                }
                if icon_button(ui, b, "lumox_pw_copy_pass", Glyph::Copy, false)
                    .on_hover_text("Copy password")
                    .clicked()
                {
                    copy = Some(("password", login.password.clone()));
                }
            });
            if let Some((what, text)) = copy {
                ui.ctx().copy_text(text);
                self.copied = Some((what, now));
            }
            if let Some((what, at)) = self.copied {
                if now - at < 1.6 {
                    ui.label(
                        RichText::new(format!("Copied {what} ✓"))
                            .size(12.0)
                            .color(GOOD),
                    );
                }
            }

            let warning = match health.get(index) {
                Some(Health::Weak) => Some((
                    "This password is easy to guess. Change it on the site.",
                    WEAK,
                )),
                Some(Health::Reused) => Some((
                    "Used on more than one site. If one leaks, the others are at risk.",
                    REUSED,
                )),
                _ => None,
            };
            if let Some((text, c)) = warning {
                egui::Frame::default()
                    .fill(with_alpha(c, 26))
                    .stroke(Stroke::new(1.0_f32, with_alpha(c, 85)))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(text).size(12.5).color(crate::ui::lerp_color(
                            c,
                            Color32::WHITE,
                            0.6,
                        )));
                    });
            }

            // Buttons at the bottom: Change on site (beam) · Edit · Delete.
            let bottom = ui.max_rect().bottom();
            let row = Rect::from_min_max(
                pos2(inner.left(), bottom - 44.0),
                pos2(inner.right(), bottom),
            );
            if self.confirm_delete {
                let keep =
                    Rect::from_min_size(pos2(row.right() - 90.0, row.top()), vec2(90.0, 44.0));
                let really = Rect::from_min_max(row.min, pos2(keep.left() - 10.0, row.bottom()));
                if danger(ui, really, "pw_really", "Delete this login") {
                    vault.remove(index);
                    self.selected = None;
                    self.confirm_delete = false;
                }
                if act(ui, keep, "pw_keep", "Keep", true) {
                    self.confirm_delete = false;
                }
            } else {
                let del =
                    Rect::from_min_size(pos2(row.right() - 84.0, row.top()), vec2(84.0, 44.0));
                let edit = Rect::from_min_size(
                    pos2(del.left() - 10.0 - 70.0, row.top()),
                    vec2(70.0, 44.0),
                );
                let change = Rect::from_min_max(row.min, pos2(edit.left() - 10.0, row.bottom()));
                if beam_pill(ui, change, "lumox_pw_change", "Change on site", true) {
                    open_url = Some(format!("https://{}", login.site));
                }
                if act(ui, edit, "pw_edit", "Edit", true) {
                    self.editor = Some(Editor {
                        index: Some(index),
                        site: login.site.clone(),
                        username: login.username.clone(),
                        password: login.password.clone(),
                        show_password: false,
                    });
                    self.picked_at = now;
                }
                if danger(ui, del, "pw_delete", "Delete") {
                    self.confirm_delete = true;
                }
            }
        });
        open_url
    }
}

fn in_tab(tab: usize, health: Health) -> bool {
    match tab {
        1 => health == Health::Weak,
        2 => health == Health::Reused,
        3 => false, // passkeys: none yet
        _ => true,
    }
}

/// The checkup card: a ring split into OK / reused / weak, and the counts.
fn checkup(painter: &egui::Painter, rect: Rect, health: &[Health]) {
    crate::download_page::glass(painter, rect, 22, true);
    let total = health.len().max(1) as f32;
    let weak = health.iter().filter(|h| **h == Health::Weak).count();
    let reused = health.iter().filter(|h| **h == Health::Reused).count();
    let ok = health.len() - weak - reused;
    let pct = if health.is_empty() {
        100.0
    } else {
        ok as f32 / total * 100.0
    };
    let c = pos2(rect.left() + 22.0 + 48.0, rect.center().y);
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 34,
        spread: 0,
        color: with_alpha(GOOD, 85),
    };
    painter.add(g.as_shape(Rect::from_center_size(c, Vec2::splat(96.0)), 48u8));
    let parts = [
        (ok as f32 / total, GOOD),
        (reused as f32 / total, REUSED),
        (weak as f32 / total, WEAK),
    ];
    let mut start = 0.0;
    let mut mesh = egui::Mesh::default();
    for (share, color) in parts {
        let share = if health.is_empty() && color == GOOD {
            1.0
        } else {
            share
        };
        let steps = ((share * 96.0).ceil() as usize).max(1);
        for k in 0..steps {
            if share <= 0.0 {
                break;
            }
            let a0 = start + share * k as f32 / steps as f32;
            let a1 = start + share * (k + 1) as f32 / steps as f32;
            let at = |t: f32| {
                let a = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                Pos2::new(c.x + 48.0 * a.cos(), c.y + 48.0 * a.sin())
            };
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(c, color);
            mesh.colored_vertex(at(a0), color);
            mesh.colored_vertex(at(a1), color);
            mesh.add_triangle(base, base + 1, base + 2);
        }
        start += share;
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.circle_filled(c, 40.0, Color32::from_rgba_unmultiplied(11, 10, 20, 230));
    let num = painter.layout_no_wrap(
        format!("{}", pct.round()),
        FontId::new(24.0, semibold()),
        Color32::WHITE,
    );
    let pc = painter.layout_no_wrap("%".into(), FontId::proportional(12.0), SOFT);
    let (nw, nh, pw) = (num.size().x, num.size().y, pc.size().x);
    let x = c.x - (nw + pw) / 2.0;
    painter.galley(pos2(x, c.y - nh / 2.0), num, Color32::WHITE);
    painter.galley(pos2(x + nw, c.y - 2.0), pc, Color32::WHITE);

    let tx = c.x + 48.0 + 20.0;
    painter.text(
        pos2(tx, rect.top() + 32.0),
        Align2::LEFT_TOP,
        "Password checkup",
        FontId::new(16.0, semibold()),
        Color32::from_rgb(244, 244, 245),
    );
    let lines = [
        (format!("{reused} reused"), Color32::from_rgb(252, 211, 77)),
        (format!("{weak} weak"), Color32::from_rgb(253, 164, 175)),
        (
            format!("{} saved", health.len()),
            Color32::from_rgb(110, 231, 183),
        ),
    ];
    for (k, (text, color)) in lines.into_iter().enumerate() {
        painter.text(
            pos2(tx, rect.top() + 60.0 + k as f32 * 20.0),
            Align2::LEFT_TOP,
            text,
            FontId::proportional(12.5),
            color,
        );
    }
}

/// `.g2` card glass.
fn card_glass(painter: &egui::Painter, rect: Rect, border: Color32) {
    gradient_rect(
        painter,
        rect,
        16.0,
        150.0,
        &[
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            Color32::from_rgba_unmultiplied(255, 255, 255, 5),
            Color32::from_rgba_unmultiplied(255, 255, 255, 12),
        ],
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            pos2(rect.left() + 16.0, rect.top() + 1.0),
            pos2(rect.right() - 16.0, rect.top() + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 48)),
    );
}

fn letter_tile(
    painter: &egui::Painter,
    tile: Rect,
    radius: u8,
    site: &str,
    color: Color32,
    size: f32,
) {
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 16,
        spread: 0,
        color: with_alpha(color, 85),
    };
    painter.add(g.as_shape(tile, radius));
    painter.rect_filled(tile, CornerRadius::same(radius), with_alpha(color, 34));
    painter.rect_stroke(
        tile,
        CornerRadius::same(radius),
        Stroke::new(1.0_f32, with_alpha(color, 136)),
        StrokeKind::Inside,
    );
    let letter = site
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new(size * 0.85, semibold()),
        Color32::WHITE,
    );
}

fn labelled(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
        ui.label(
            RichText::new(spaced(&label.to_uppercase()))
                .size(11.0)
                .monospace()
                .color(SOFT),
        );
        add(ui);
    });
}

fn spaced(text: &str) -> String {
    text.chars()
        .flat_map(|c| [c, '\u{200A}'])
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// The mockup's `.fv` value box (46 px, black 25 %, faint border).
fn value_box(ui: &mut egui::Ui, text: &str, font: FontId) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(14), Color32::from_black_alpha(64));
    painter.rect_stroke(
        r,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(r.left() + 14.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::ui::truncate(text, 34),
        font,
        Color32::from_rgb(244, 244, 245),
    );
    r
}

fn box_field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str, password: bool) {
    box_field_with(ui, id, text, hint, password, 0.0);
}

/// An editable `.fv` box; `right` leaves room for buttons inside it.
fn box_field_with(
    ui: &mut egui::Ui,
    id: &str,
    text: &mut String,
    hint: &str,
    password: bool,
    right: f32,
) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let focused = ui.ctx().memory(|m| m.has_focus(Id::new(id)));
    let painter = ui.painter();
    if focused {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 14,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, 85),
        };
        painter.add(g.as_shape(r, 14u8));
    }
    painter.rect_filled(r, CornerRadius::same(14), Color32::from_black_alpha(64));
    let border = if focused {
        Color32::from_rgb(139, 92, 246)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    };
    painter.rect_stroke(
        r,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let field = Rect::from_min_max(
        pos2(r.left() + 14.0, r.center().y - 10.0),
        pos2(r.right() - 14.0 - right, r.center().y + 10.0),
    );
    let font = if password {
        FontId::monospace(14.0)
    } else {
        FontId::proportional(14.0)
    };
    plain_field(ui, field, id, text, hint, password, font);
    r
}

/// A borderless one-line text field filling `rect`, vertically centred.
fn plain_field(
    ui: &mut egui::Ui,
    rect: Rect,
    id: &str,
    text: &mut String,
    hint: &str,
    password: bool,
    font: FontId,
) {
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
                .password(password)
                .font(font.clone())
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center)
                .min_size(rect.size())
                .desired_width(rect.width())
                .hint_text(
                    RichText::new(hint)
                        .font(font)
                        .color(Color32::from_rgb(113, 113, 122)),
                ),
        );
        crate::page_controls::text_menu(&r, Id::new(id), text, false, password);
    });
}

#[derive(Clone, Copy)]
enum Glyph {
    Copy,
    Eye,
    Sparkle,
}

/// The mockup's `.ib`: a 32 px icon button inside a value box.
fn icon_button(ui: &mut egui::Ui, r: Rect, id: &str, glyph: Glyph, on: bool) -> egui::Response {
    let response = ui.interact(r, Id::new(id), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(
            r,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    let color = if on {
        Color32::from_rgb(196, 181, 253)
    } else if response.hovered() {
        Color32::WHITE
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 176)
    };
    let s = Stroke::new(1.5_f32, color);
    let k = 15.0 / 24.0;
    let c = r.center();
    let p = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    match glyph {
        Glyph::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(p(8.0, 8.0), p(20.0, 20.0)),
                CornerRadius::same(2),
                s,
                StrokeKind::Middle,
            );
            painter.line(
                vec![
                    p(16.0, 8.0),
                    p(16.0, 5.0),
                    p(15.0, 4.0),
                    p(5.0, 4.0),
                    p(4.0, 5.0),
                    p(4.0, 15.0),
                    p(5.0, 16.0),
                    p(8.0, 16.0),
                ],
                s,
            );
        }
        Glyph::Eye => {
            let mut top =
                crate::ui::cubic(p(2.0, 12.0), p(5.0, 6.0), p(19.0, 6.0), p(22.0, 12.0), 12);
            top.insert(0, p(2.0, 12.0));
            let bottom =
                crate::ui::cubic(p(22.0, 12.0), p(19.0, 18.0), p(5.0, 18.0), p(2.0, 12.0), 12);
            top.extend(bottom);
            painter.add(egui::Shape::line(top, s));
            painter.circle_stroke(p(12.0, 12.0), 3.0 * k, s);
        }
        Glyph::Sparkle => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(12.0, 3.0),
                    p(14.0, 10.0),
                    p(21.0, 12.0),
                    p(14.0, 14.0),
                    p(12.0, 21.0),
                    p(10.0, 14.0),
                    p(3.0, 12.0),
                    p(10.0, 10.0),
                ],
                s,
            ));
        }
    }
    response
}

/// A 44 px pill with the travelling beam (the mockup's "Change on site").
fn beam_pill(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, enabled: bool) -> bool {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    let r = rect.height() / 2.0;
    painter.rect_filled(
        rect,
        CornerRadius::same(r as u8),
        Color32::from_rgb(10, 10, 13),
    );
    draw_beam(
        painter,
        rect,
        r,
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
        FontId::new(13.5, semibold()),
        if enabled { Color32::WHITE } else { TEXT_DIM },
    );
    enabled && response.clicked()
}

/// The mockup's red-tinted Delete button.
fn danger(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str) -> bool {
    let response = ui.interact(rect, Id::new(("lumox_pw_danger", id)), Sense::click());
    let painter = ui.painter();
    let r = (rect.height() / 2.0) as u8;
    if response.hovered() {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: with_alpha(WEAK, 85),
        };
        painter.add(g.as_shape(rect, r));
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(r),
        with_alpha(WEAK, if response.hovered() { 46 } else { 26 }),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, with_alpha(WEAK, 102)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        Color32::from_rgb(254, 205, 211),
    );
    response.clicked()
}

fn lock(painter: &egui::Painter, c: Pos2, size: f32, s: Stroke) {
    let k = size / 24.0;
    let p = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    painter.rect_stroke(
        Rect::from_min_max(p(5.0, 11.0), p(19.0, 21.0)),
        CornerRadius::same(2),
        s,
        StrokeKind::Middle,
    );
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = std::f32::consts::PI + std::f32::consts::PI * i as f32 / 12.0;
            p(12.0 + 4.0 * a.cos(), 8.0 + 4.0 * a.sin())
        })
        .collect();
    let mut pts = vec![p(8.0, 11.0)];
    pts.extend(arc);
    pts.push(p(16.0, 11.0));
    painter.add(egui::Shape::line(pts, s));
}

/// A rounded button with the travelling beam (used by other windows).
pub(crate) fn pill(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let width = 24.0 + label.chars().count() as f32 * 8.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(84.0), 36.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    painter.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(10, 10, 13));
    if enabled {
        draw_beam(
            painter,
            rect,
            18.0,
            time,
            if response.hovered() { 2.2 } else { 1.0 },
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        if enabled { TEXT } else { TEXT_DIM },
    );
    response
}

/// Dark glass for menus and pop-ups.
pub(crate) fn glass(painter: &egui::Painter, rect: Rect, radius: f32) {
    let corner = CornerRadius::same(radius as u8);
    let shadow = egui::epaint::Shadow {
        offset: [0, 16],
        blur: 60,
        spread: 0,
        color: Color32::from_black_alpha(190),
    };
    painter.add(shadow.as_shape(rect, corner));
    // Frosted glass: the blurred page shows through a lighter tint.
    let frosted = crate::neon::glass(painter, rect, radius);
    let alpha = if frosted {
        168
    } else {
        crate::ui::glass_alpha()
    };
    painter.rect_filled(
        rect,
        corner,
        Color32::from_rgba_unmultiplied(15, 13, 26, alpha),
    );
    painter.line_segment(
        [
            pos2(rect.left() + radius, rect.top() + 1.0),
            pos2(rect.right() - radius, rect.top() + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
    );
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
        StrokeKind::Inside,
    );
}

/// A stable neon colour per site, for its letter tile.
fn site_color(site: &str) -> Color32 {
    let hash = site
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    spectrum_at((hash % 1000) as f32 / 1000.0)
}

/// "https://www.github.com/login" → "github.com"
fn clean_site(input: &str) -> String {
    let text = input.trim();
    let host = url::Url::parse(text)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| text.split('/').next().unwrap_or(text).to_string());
    host.trim_start_matches("www.").to_lowercase()
}
