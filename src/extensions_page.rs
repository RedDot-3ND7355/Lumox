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
}

struct Builtin {
    name: &'static str,
    desc: &'static str,
    color: Color32,
    /// None = not built yet.
    available: bool,
    panel: Option<SidePanel>,
}

const BUILTINS: [Builtin; 5] = [
    Builtin {
        name: "Ad and tracker blocker",
        desc: "EasyList and EasyPrivacy filters, applied before the page loads.",
        color: Color32::from_rgb(52, 211, 153),
        available: true,
        panel: Some(SidePanel::Shields),
    },
    Builtin {
        name: "Crypto-mining protection",
        desc: "Blocks scripts that use your CPU to mine cryptocurrency.",
        color: Color32::from_rgb(251, 191, 36),
        available: true,
        panel: Some(SidePanel::Shields),
    },
    Builtin {
        name: "Pop-up blocker",
        desc: "Stops pop-ups, pop-unders and redirect tabs.",
        color: Color32::from_rgb(245, 158, 11),
        available: false,
        panel: None,
    },
    Builtin {
        name: "Smooth scroll",
        desc: "Eased wheel and keyboard scrolling on every page.",
        color: Color32::from_rgb(34, 211, 238),
        available: false,
        panel: None,
    },
    Builtin {
        name: "Neon controls",
        desc: "Gives unstyled pages the liquid-glass controls. Off by default.",
        color: Color32::from_rgb(232, 121, 249),
        available: false,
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

            pages::label(
                &painter,
                pos2(page.left() + pad, y + 8.0),
                "Built in · always available",
            );
            y += 26.0;

            let query = self.search.to_lowercase();
            let shown: Vec<&Builtin> = BUILTINS
                .iter()
                .filter(|b| query.is_empty() || b.name.to_lowercase().contains(&query))
                .collect();
            let inner_w = page.width() - pad * 2.0;
            let cols = if inner_w > 1100.0 { 5 } else { 3 };
            let gap = 16.0;
            let card_w = (inner_w - gap * (cols - 1) as f32) / cols as f32;
            let card_h = 184.0;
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
                let on = match b.name {
                    "Ad and tracker blocker" => settings.block_ads,
                    "Crypto-mining protection" => settings.block_miners,
                    _ => false,
                };
                if let Some(a) = builtin_card(ui, rect, b, on, k) {
                    match a {
                        CardAction::Toggle => match b.name {
                            "Ad and tracker blocker" => settings.block_ads = !settings.block_ads,
                            "Crypto-mining protection" => {
                                settings.block_miners = !settings.block_miners
                            }
                            _ => {}
                        },
                        CardAction::Settings => {
                            if let Some(panel) = b.panel {
                                action = Some(ExtensionsAction::OpenPanel(panel));
                            }
                        }
                    }
                }
            }
            let rows = shown.len().div_ceil(cols).max(1);
            y += rows as f32 * (card_h + gap) + 14.0;

            pages::label(&painter, pos2(page.left() + pad, y + 8.0), "Installed");
            y += 26.0;
            let get_more =
                Rect::from_min_size(pos2(page.left() + pad, y), vec2(card_w.max(260.0), 160.0));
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

    // Tinted icon tile with a glowing ring.
    let tile = Rect::from_min_size(rect.min + vec2(20.0, 20.0), Vec2::splat(40.0));
    painter.rect_filled(tile, CornerRadius::same(12), with_alpha(b.color, 36));
    painter.circle_stroke(tile.center(), 9.0, Stroke::new(2.0_f32, b.color));
    painter.circle_filled(tile.center(), 3.0, b.color);
    painter.text(
        pos2(tile.right() + 12.0, tile.center().y),
        Align2::LEFT_CENTER,
        b.name,
        FontId::new(14.5, semibold()),
        Color32::from_rgb(250, 250, 250),
    );

    // Description, wrapped.
    let galley = painter.layout(
        b.desc.to_string(),
        FontId::proportional(13.0),
        Color32::from_rgb(161, 161, 170),
        rect.width() - 40.0,
    );
    painter.galley(
        rect.min + vec2(20.0, 76.0),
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
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(
                139,
                92,
                246,
                (136.0 * t * crate::ui::glow_strength().min(1.0)) as u8,
            ),
        };
        painter.add(glow.as_shape(rect, 13u8));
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
