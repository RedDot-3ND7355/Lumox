//! The Extensions page, from the Extensions mockup: built-in extension cards
//! (glowing when on), an "Installed" section, and developer mode.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::pages::{self, CARD, MUTED};
use crate::settings::Settings;
use crate::sidebar::Panel as SidePanel;
use crate::ui::{semibold, with_alpha, TEXT};

#[derive(Default)]
pub struct ExtensionsPage {
    search: String,
    developer: bool,
}

/// What the page asks the chrome to do.
pub enum ExtensionsAction {
    OpenPanel(SidePanel),
    /// Settings › Built-in extensions.
    OpenSettings,
}

struct Builtin {
    /// Settings key (see sidebar::ext_enabled).
    key: &'static str,
    name: &'static str,
    desc: &'static str,
    color: Color32,
    /// None = not built yet.
    available: bool,
    panel: Option<SidePanel>,
}

const BUILTINS: [Builtin; 11] = [
    Builtin {
        key: "ads",
        name: "Ad and tracker blocker",
        desc: "EasyList and EasyPrivacy filters, applied before the page loads.",
        color: Color32::from_rgb(52, 211, 153),
        available: true,
        panel: None,
    },
    Builtin {
        key: "popups",
        name: "Pop-up blocker",
        desc: "Stops pop-ups, pop-unders and redirect tabs.",
        color: Color32::from_rgb(245, 158, 11),
        available: true,
        panel: None,
    },
    Builtin {
        key: "smooth",
        name: "Smooth scroll",
        desc: "Eased mouse-wheel scrolling on every page.",
        color: Color32::from_rgb(34, 211, 238),
        available: true,
        panel: None,
    },
    Builtin {
        key: "neon",
        name: "Neon controls",
        desc: "Gives unstyled pages the liquid-glass controls. Off by default.",
        color: Color32::from_rgb(232, 121, 249),
        available: true,
        panel: None,
    },
    Builtin {
        key: "miner",
        name: "Crypto-mining protection",
        desc: "Blocks scripts that use your CPU to mine cryptocurrency.",
        color: Color32::from_rgb(251, 191, 36),
        available: true,
        panel: Some(SidePanel::Shields),
    },
    Builtin {
        key: "cookies",
        name: "Cookie banner blocker",
        desc: "Rejects cookie banners where it can and hides the rest. Part of Shields.",
        color: Color32::from_rgb(167, 139, 250),
        available: true,
        panel: Some(SidePanel::Shields),
    },
    Builtin {
        key: "links",
        name: "Tracking link cleaner",
        desc: "Strips utm_, fbclid and other trackers from links, and unwraps redirect links. Part of Shields.",
        color: Color32::from_rgb(34, 211, 238),
        available: true,
        panel: Some(SidePanel::Shields),
    },
    Builtin {
        key: "dark",
        name: "Dark mode",
        desc: "A dark palette for every light site. Dark sites and sites you exclude are left alone.",
        color: Color32::from_rgb(167, 139, 250),
        available: true,
        panel: None,
    },
    Builtin {
        key: "zap",
        name: "Element zapper",
        desc: "Point at anything on a page to hide it there for good. Right-click › Hide this element.",
        color: Color32::from_rgb(244, 63, 94),
        available: true,
        panel: None,
    },
    Builtin {
        key: "scripts",
        name: "User scripts",
        desc: "Run your own scripts on the sites you choose. Imports Greasemonkey and Tampermonkey .user.js files.",
        color: Color32::from_rgb(96, 165, 250),
        available: true,
        panel: None,
    },
    Builtin {
        key: "picker",
        name: "Colour picker",
        desc: "A neon eyedropper: pick any colour on a page and copy it as HEX, RGB or HSL.",
        color: Color32::from_rgb(244, 114, 182),
        available: true,
        panel: None,
    },
];

impl ExtensionsPage {
    /// Returns (close page?, action).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        settings: &mut Settings,
    ) -> (bool, Option<ExtensionsAction>) {
        let mut close = false;
        let mut action = None;
        pages::page(ctx, "lumox_extensions_page", area, |ui, page| {
            let painter = ui.painter().clone();
            let pad = 28.0;
            let top = page.top() + 18.0;

            pages::title(
                &painter,
                pos2(page.left() + pad, top + 21.0),
                "Extensions",
                20.0,
            );
            let search = Rect::from_min_size(
                pos2(page.left() + pad + 224.0, top),
                vec2((page.width() - 700.0).clamp(220.0, 560.0), 42.0),
            );
            pages::beam_search(
                ui,
                search,
                "lumox_ext_search",
                &mut self.search,
                "Search extensions",
            );

            let close_rect = Rect::from_center_size(
                pos2(page.right() - pad - 14.0, top + 21.0),
                Vec2::splat(32.0),
            );
            let close_r = ui
                .interact(close_rect, Id::new("lumox_ext_close"), Sense::click())
                .on_hover_text("Close (Esc)");
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(18.0),
                if close_r.hovered() { TEXT } else { MUTED },
            );
            if close_r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            // Developer mode switch (store extensions aren't supported yet, so it only explains that).
            let dev_rect = Rect::from_min_size(
                pos2(close_rect.left() - 16.0 - 44.0, top + 8.0),
                vec2(44.0, 26.0),
            );
            painter.text(
                pos2(dev_rect.left() - 12.0, dev_rect.center().y),
                Align2::RIGHT_CENTER,
                "Developer mode",
                FontId::proportional(13.0),
                Color32::from_rgb(161, 161, 170),
            );
            if toggle(ui, dev_rect, "lumox_ext_dev", self.developer).clicked() {
                self.developer = !self.developer;
            }

            let mut y = top + 70.0;
            if self.developer {
                painter.text(pos2(page.left() + pad, y + 10.0), Align2::LEFT_CENTER, "Loading unpacked extensions needs WebExtensions support in Servo, which isn't available yet.", FontId::proportional(13.0), Color32::from_rgb(251, 191, 36));
                y += 32.0;
            }

            let query = self.search.to_lowercase();
            let shown: Vec<&Builtin> = BUILTINS
                .iter()
                .filter(|b| query.is_empty() || b.name.to_lowercase().contains(&query))
                .collect();
            let inner_w = page.width() - pad * 2.0;
            let cols = if inner_w > 1100.0 { 5 } else { 3 };
            let gap = 16.0;
            let card_w = (inner_w - gap * (cols - 1) as f32) / cols as f32;
            let card_h = 204.0;
            let rows = shown.len().div_ceil(cols).max(1);
            // Everything below the header scrolls.
            let content_h = 26.0 + rows as f32 * (card_h + gap) + 14.0 + 26.0 + 160.0 + 28.0;
            let view = Rect::from_min_max(pos2(page.left(), y), page.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(view), |ui| {
                pages::neon_scroll(ui, "lumox_ext_scroll", None, |ui| {
                    let (content, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), content_h), Sense::hover());
                    let painter = ui.painter().clone();
                    let mut y = content.top();
                    pages::label(
                        &painter,
                        pos2(page.left() + pad, y + 8.0),
                        "Built in · always available",
                    );
                    y += 26.0;

                    for (k, b) in shown.iter().enumerate() {
                        let col = k % cols;
                        let row = k / cols;
                        let rect = Rect::from_min_size(
                            pos2(
                                page.left() + pad + col as f32 * (card_w + gap),
                                y + row as f32 * (card_h + gap),
                            ),
                            vec2(card_w, card_h),
                        );
                        let on = *crate::sidebar::ext_enabled(settings, b.key);
                        if let Some(a) = builtin_card(ui, rect, b, on, k) {
                            match a {
                                CardAction::Toggle => {
                                    let v = crate::sidebar::ext_enabled(settings, b.key);
                                    *v = !*v;
                                }
                                CardAction::Settings => {
                                    action = Some(match b.panel {
                                        Some(panel) => ExtensionsAction::OpenPanel(panel),
                                        None => ExtensionsAction::OpenSettings,
                                    });
                                }
                            }
                        }
                    }
                    y += rows as f32 * (card_h + gap) + 14.0;

                    pages::label(&painter, pos2(page.left() + pad, y + 8.0), "Installed");
                    y += 26.0;
                    let get_more = Rect::from_min_size(
                        pos2(page.left() + pad, y),
                        vec2(card_w.max(260.0), 160.0),
                    );
                    painter.rect_stroke(
                        get_more,
                        CornerRadius::same(20),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        pos2(get_more.center().x, get_more.center().y - 22.0),
                        Align2::CENTER_CENTER,
                        "+",
                        FontId::proportional(26.0),
                        Color32::from_rgb(196, 181, 253),
                    );
                    painter.text(
                        pos2(get_more.center().x, get_more.center().y + 8.0),
                        Align2::CENTER_CENTER,
                        "Store extensions",
                        FontId::proportional(14.0),
                        Color32::from_rgb(161, 161, 170),
                    );
                    painter.text(
                        pos2(get_more.center().x, get_more.center().y + 30.0),
                        Align2::CENTER_CENTER,
                        "Coming when Servo supports them",
                        FontId::proportional(12.0),
                        MUTED,
                    );
                });
            });
        });
        (close, action)
    }
}

enum CardAction {
    Toggle,
    Settings,
}

fn builtin_card(
    ui: &mut egui::Ui,
    rect: Rect,
    b: &Builtin,
    on: bool,
    k: usize,
) -> Option<CardAction> {
    let painter = ui.painter().clone();
    let t = ui
        .ctx()
        .animate_bool_with_time(Id::new(("lumox_ext_on", k)), on, 0.3);
    if t > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 30,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, (40.0 * t) as u8),
        };
        painter.add(glow.as_shape(rect, 20u8));
    }
    painter.rect_filled(rect, CornerRadius::same(20), CARD);
    let border = Color32::from_rgba_unmultiplied(139, 92, 246, (16.0 + 70.0 * t) as u8);
    painter.rect_stroke(
        rect,
        CornerRadius::same(20),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    // Tinted icon tile with the extension's own icon (the mockup's SVG paths).
    let tile = Rect::from_min_size(rect.min + vec2(20.0, 20.0), Vec2::splat(40.0));
    painter.rect_filled(tile, CornerRadius::same(12), with_alpha(b.color, 34));
    ext_icon(&painter, b.name, tile.center(), b.color);

    // Name: 15 px SemiBold, wrapping onto a second line when the card is narrow.
    let name_w = rect.right() - 20.0 - (tile.right() + 12.0);
    let name = painter.layout(
        b.name.to_string(),
        FontId::new(15.0, semibold()),
        Color32::from_rgb(250, 250, 250),
        name_w.max(40.0),
    );
    let name_h = name.size().y;
    painter.galley(
        pos2(tile.right() + 12.0, tile.center().y - name_h / 2.0),
        name,
        Color32::from_rgb(250, 250, 250),
    );

    // Description (13 px, line-height 1.5), 16 px below the header.
    let header_bottom = tile.bottom().max(tile.center().y + name_h / 2.0);
    let mut job = egui::text::LayoutJob::simple(
        b.desc.to_string(),
        FontId::proportional(13.0),
        Color32::from_rgb(161, 161, 170),
        rect.width() - 40.0,
    );
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(19.5);
    }
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(rect.left() + 20.0, header_bottom + 16.0),
        galley,
        Color32::from_rgb(161, 161, 170),
    );

    let mut out = None;
    let bottom = rect.bottom() - 36.0;
    if b.available {
        let settings_btn =
            Rect::from_min_size(pos2(rect.left() + 20.0, bottom - 2.0), vec2(80.0, 32.0));
        if pages::ghost_pill(
            ui,
            settings_btn,
            &format!("lumox_ext_set_{k}"),
            "Settings",
            true,
        )
        .clicked()
        {
            out = Some(CardAction::Settings);
        }
        let sw = Rect::from_min_size(
            pos2(rect.right() - 20.0 - 44.0, bottom + 1.0),
            vec2(44.0, 26.0),
        );
        if toggle(ui, sw, &format!("lumox_ext_toggle_{k}"), on).clicked() {
            out = Some(CardAction::Toggle);
        }
    } else {
        painter.text(
            pos2(rect.left() + 20.0, bottom + 14.0),
            Align2::LEFT_CENTER,
            "COMING SOON",
            FontId::monospace(11.0),
            MUTED,
        );
    }
    out
}

/// The violet neon switch from the mockups, drawn at `rect` (44×26).
pub fn toggle(ui: &mut egui::Ui, rect: Rect, id: &str, on: bool) -> egui::Response {
    // The mockups' .tg: 44×26 track, violet→cyan gradient and a violet glow when
    // on, faint white when off; a 20 px glowing white dot that springs 18 px.
    let rect = Rect::from_center_size(rect.center(), vec2(44.0, 26.0));
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let t = ui.ctx().animate_bool_with_time(Id::new((id, "t")), on, 0.4);
    let slide = ui
        .ctx()
        .animate_bool_with_time(Id::new((id, "x")), on, 0.55);
    let painter = ui.painter();
    if t > 0.01 {
        // The mockup's `box-shadow: 0 0 14px #8b5cf688`, plus a tighter halo.
        let strength = crate::ui::glow_strength().clamp(0.6, 1.2);
        for (blur, a) in [(16u8, 120.0_f32), (6, 70.0)] {
            let glow = egui::epaint::Shadow {
                offset: [0, 0],
                blur,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(139, 92, 246, (a * t * strength) as u8),
            };
            painter.add(glow.as_shape(rect, 13u8));
        }
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(13),
        Color32::from_rgba_unmultiplied(255, 255, 255, (38.0 * (1.0 - t)) as u8),
    );
    if t > 0.01 {
        let a = (255.0 * t) as u8;
        crate::ui::gradient_capsule(
            painter,
            rect,
            &[
                with_alpha(Color32::from_rgb(139, 92, 246), a),
                with_alpha(Color32::from_rgb(34, 211, 238), a),
            ],
        );
    }
    let x = rect.left() + 13.0 + crate::sidebar::back_out(slide) * 18.0;
    knob(painter, pos2(x, rect.center().y));
    response
}

fn knob(painter: &egui::Painter, c: Pos2) {
    let glow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 10,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(255, 255, 255, 120),
    };
    painter.add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(20.0)), 10u8));
    painter.circle_filled(c, 10.0, Color32::WHITE);
}

/// The mockup's icon for each built-in (24-unit SVG paths drawn at 20 px).
fn ext_icon(painter: &egui::Painter, name: &str, c: Pos2, color: Color32) {
    let k = 20.0 / 24.0;
    let p = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    let s = Stroke::new(1.7_f32, color);
    match name {
        "Ad and tracker blocker" => {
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
            painter.add(egui::Shape::closed_line(pts, s));
        }
        "Pop-up blocker" => {
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 4.0), p(20.0, 20.0)),
                CornerRadius::same(1),
                s,
                StrokeKind::Middle,
            );
            painter.line_segment([p(9.0, 9.0), p(15.0, 15.0)], s);
            painter.line_segment([p(15.0, 9.0), p(9.0, 15.0)], s);
        }
        "Smooth scroll" => {
            painter.line_segment([p(12.0, 4.0), p(12.0, 20.0)], s);
            painter.line(vec![p(7.0, 9.0), p(12.0, 4.0), p(17.0, 9.0)], s);
            painter.line(vec![p(7.0, 15.0), p(12.0, 20.0), p(17.0, 15.0)], s);
        }
        "Neon controls" => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(12.0, 3.0),
                    p(14.5, 8.5),
                    p(20.0, 11.0),
                    p(14.5, 13.5),
                    p(12.0, 19.0),
                    p(9.5, 13.5),
                    p(4.0, 11.0),
                    p(9.5, 8.5),
                ],
                s,
            ));
        }
        "Dark mode" => {
            painter.circle_stroke(p(12.0, 12.0), 8.0 * k, s);
            painter.circle_filled(p(15.5, 9.5), 6.5 * k, Color32::from_rgb(10, 10, 14));
        }
        "Element zapper" => {
            painter.circle_stroke(p(12.0, 12.0), 7.0 * k, s);
            for (a, b) in [
                ((12.0, 2.0), (12.0, 6.0)),
                ((12.0, 18.0), (12.0, 22.0)),
                ((2.0, 12.0), (6.0, 12.0)),
                ((18.0, 12.0), (22.0, 12.0)),
            ] {
                painter.line_segment([p(a.0, a.1), p(b.0, b.1)], s);
            }
            painter.circle_filled(p(12.0, 12.0), 1.6, color);
        }
        "User scripts" => {
            painter.line(vec![p(8.0, 7.0), p(3.0, 12.0), p(8.0, 17.0)], s);
            painter.line(vec![p(16.0, 7.0), p(21.0, 12.0), p(16.0, 17.0)], s);
            painter.line_segment([p(14.0, 5.0), p(10.0, 19.0)], s);
        }
        "Colour picker" => {
            painter.line_segment([p(5.0, 19.0), p(14.0, 10.0)], s);
            painter.circle_stroke(p(16.5, 7.5), 3.5 * k, s);
            painter.circle_filled(p(5.0, 19.0), 1.6, color);
        }
        "Cookie banner blocker" => {
            painter.circle_stroke(p(12.0, 12.0), 8.5 * k, s);
            for (x, y) in [(9.0, 9.0), (14.5, 10.0), (10.5, 14.5), (15.0, 15.0)] {
                painter.circle_filled(p(x, y), 1.4, color);
            }
        }
        "Tracking link cleaner" => {
            painter.rect_stroke(
                Rect::from_min_max(p(3.0, 9.0), p(12.0, 15.0)),
                CornerRadius::same(3),
                s,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(p(12.0, 9.0), p(21.0, 15.0)),
                CornerRadius::same(3),
                s,
                StrokeKind::Middle,
            );
            painter.line_segment([p(5.0, 20.0), p(19.0, 4.0)], s);
        }
        _ => {
            // Crypto-mining protection: a chip with pins.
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
    }
}
