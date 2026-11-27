//! The Bookmarks page, from the Bookmarks mockup: folder list with the liquid
//! highlight on the left, a 3-column grid of glowing bookmark cards, search,
//! import from Chrome/Edge and new folders.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::bookmarks::{Bookmarks, Source, BAR, OTHER};
use crate::pages::{self, CARD, MUTED, PAGE_TEXT};
use crate::ui::{truncate, with_alpha, Command, TEXT};

#[derive(Default)]
pub struct BookmarksPage {
    folder: usize,
    search: String,
    import_menu: bool,
    message: Option<String>,
    renaming: Option<String>,
}

impl BookmarksPage {
    pub fn on_open(&mut self) {
        self.import_menu = false;
        self.message = None;
        self.renaming = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        bookmarks: &mut Bookmarks,
        commands: &mut Vec<Command>,
    ) -> bool {
        let mut close = false;
        self.folder = self.folder.min(bookmarks.folders.len().saturating_sub(1));
        pages::page(ctx, "lumox_bookmarks_page", area, |ui, page| {
            let painter = ui.painter().clone();
            let pad = 28.0;
            let top = page.top() + 18.0;

            // Header: title · search · Import · + New folder · close.
            pages::title(
                &painter,
                pos2(page.left() + pad, top + 21.0),
                "Bookmarks",
                20.0,
            );
            let search = Rect::from_min_size(
                pos2(page.left() + pad + 292.0, top),
                vec2((page.width() - 760.0).clamp(220.0, 560.0), 42.0),
            );
            pages::beam_search(
                ui,
                search,
                "lumox_bm_search",
                &mut self.search,
                "Search bookmarks",
            );
            let close_rect = Rect::from_center_size(
                pos2(page.right() - pad - 14.0, top + 21.0),
                Vec2::splat(32.0),
            );
            let new_rect = Rect::from_min_size(
                pos2(close_rect.left() - 12.0 - 128.0, top + 1.0),
                vec2(128.0, 40.0),
            );
            let import_rect = Rect::from_min_size(
                pos2(new_rect.left() - 10.0 - 96.0, top + 1.0),
                vec2(96.0, 40.0),
            );
            if pages::ghost_pill(ui, import_rect, "lumox_bm_import", "Import", true).clicked() {
                self.import_menu = !self.import_menu;
            }
            if pages::white_pill(ui, new_rect, "lumox_bm_new", "+ New folder").clicked() {
                self.folder = bookmarks.new_folder();
                self.renaming = Some(bookmarks.folders[self.folder].name.clone());
            }
            let close_r = ui
                .interact(close_rect, Id::new("lumox_bm_close"), Sense::click())
                .on_hover_text("Close (Esc)");
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(18.0),
                if close_r.hovered() { TEXT } else { MUTED },
            );
            if close_r.clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.renaming.is_none()
            {
                close = true;
            }

            // Left: folders with the liquid highlight.
            let nav = Rect::from_min_size(
                pos2(page.left() + pad, top + 72.0),
                vec2(268.0, 42.0 * bookmarks.folders.len() as f32),
            );
            let items: Vec<(String, String)> = bookmarks
                .folders
                .iter()
                .map(|f| (f.name.clone(), f.items.len().to_string()))
                .collect();
            if let Some(i) = pages::side_nav(
                ui,
                "lumox_bm_nav",
                nav,
                &items,
                self.folder,
                |p, _, c, color| pages::folder_icon(p, c, color),
            ) {
                self.folder = i;
                self.renaming = None;
            }

            // Right: folder title, actions, and the grid.
            let main = Rect::from_min_max(
                pos2(nav.right() + 32.0, top + 66.0),
                pos2(page.right() - pad, page.bottom() - 16.0),
            );
            let folder_name = bookmarks.folders[self.folder].name.clone();
            let builtin = folder_name == BAR || folder_name == OTHER;
            ui.scope_builder(egui::UiBuilder::new().max_rect(main), |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 16.0);
                ui.horizontal(|ui| {
                    if let Some(name) = &mut self.renaming {
                        let r = ui.add(
                            egui::TextEdit::singleline(name)
                                .font(FontId::new(22.0, crate::ui::semibold()))
                                .desired_width(320.0),
                        );
                        r.request_focus();
                        if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            bookmarks.rename_folder(self.folder, name);
                            self.renaming = None;
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(&folder_name)
                                .size(26.0)
                                .family(crate::ui::semibold())
                                .color(PAGE_TEXT),
                        );
                        if !builtin {
                            if ui.small_button("Rename").clicked() {
                                self.renaming = Some(folder_name.clone());
                            }
                            if ui.small_button("Delete folder").clicked() {
                                bookmarks.delete_folder(self.folder);
                                self.folder = 0;
                            }
                        }
                    }
                });
                if let Some(message) = &self.message {
                    ui.label(
                        egui::RichText::new(message)
                            .size(12.5)
                            .color(Color32::from_rgb(110, 231, 183)),
                    );
                }
                self.grid(ui, bookmarks, commands);
            });

            // Import menu (glass popover under the Import button).
            if self.import_menu {
                let menu = Rect::from_min_size(
                    pos2(import_rect.left() - 80.0, import_rect.bottom() + 8.0),
                    vec2(240.0, 120.0),
                );
                crate::passwords::glass(&painter, menu, 18.0);
                painter.text(
                    pos2(menu.left() + 16.0, menu.top() + 22.0),
                    Align2::LEFT_CENTER,
                    "Import bookmarks from",
                    FontId::proportional(13.0),
                    MUTED,
                );
                for (k, source) in [Source::Chrome, Source::Edge].into_iter().enumerate() {
                    let row = Rect::from_min_size(
                        pos2(menu.left() + 8.0, menu.top() + 40.0 + k as f32 * 38.0),
                        vec2(menu.width() - 16.0, 34.0),
                    );
                    let available = source.is_available();
                    let r = ui.interact(
                        row,
                        Id::new(("lumox_bm_import_src", k)),
                        if available {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    if r.hovered() && available {
                        painter.rect_filled(
                            row,
                            CornerRadius::same(10),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                        );
                    }
                    let label = if available {
                        source.name().to_string()
                    } else {
                        format!("{} (not found)", source.name())
                    };
                    painter.text(
                        pos2(row.left() + 10.0, row.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(14.0),
                        if available { TEXT } else { MUTED },
                    );
                    if r.clicked() {
                        self.message = Some(match bookmarks.import(source) {
                            Ok(0) => format!("Nothing new to import from {}", source.name()),
                            Ok(n) => format!("Imported {n} bookmarks from {} ✓", source.name()),
                            Err(e) => e,
                        });
                        self.import_menu = false;
                    }
                }
            }
        });
        close
    }

    fn grid(&mut self, ui: &mut egui::Ui, bookmarks: &mut Bookmarks, commands: &mut Vec<Command>) {
        let query = self.search.to_lowercase();
        // While searching, look through every folder.
        let entries: Vec<(usize, usize)> = bookmarks
            .folders
            .iter()
            .enumerate()
            .filter(|(fi, _)| !query.is_empty() || *fi == self.folder)
            .flat_map(|(fi, f)| f.items.iter().enumerate().map(move |(ii, b)| (fi, ii, b)))
            .filter(|(_, _, b)| {
                query.is_empty()
                    || b.title.to_lowercase().contains(&query)
                    || b.url.to_lowercase().contains(&query)
            })
            .map(|(fi, ii, _)| (fi, ii))
            .collect();

        if entries.is_empty() {
            ui.add_space(30.0);
            let text = if query.is_empty() {
                "No bookmarks here yet. Use the star in the address bar, or Import."
            } else {
                "No matches."
            };
            ui.label(egui::RichText::new(text).size(14.0).color(MUTED));
            return;
        }

        let mut remove = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let cols = 3;
                let gap = 16.0;
                let w = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
                for chunk in entries.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                        for (fi, ii) in chunk {
                            let b = &bookmarks.folders[*fi].items[*ii];
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(w, 76.0), Sense::click());
                            let lift = ui.ctx().animate_bool_with_time(
                                Id::new(("lumox_bm_lift", fi, ii)),
                                response.hovered(),
                                0.2,
                            );
                            let card = rect.translate(vec2(0.0, -3.0 * lift));
                            let painter = ui.painter();
                            if lift > 0.01 {
                                let glow = egui::epaint::Shadow {
                                    offset: [0, 0],
                                    blur: 28,
                                    spread: 0,
                                    color: Color32::from_rgba_unmultiplied(
                                        139,
                                        92,
                                        246,
                                        (70.0 * lift) as u8,
                                    ),
                                };
                                painter.add(glow.as_shape(card, 18u8));
                            }
                            painter.rect_filled(card, CornerRadius::same(18), CARD);
                            let border = if lift > 0.5 {
                                Color32::from_rgb(139, 92, 246)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                            };
                            painter.rect_stroke(
                                card,
                                CornerRadius::same(18),
                                Stroke::new(1.0_f32, border),
                                StrokeKind::Inside,
                            );

                            let host = url::Url::parse(&b.url)
                                .ok()
                                .and_then(|u| {
                                    u.host_str()
                                        .map(|h| h.trim_start_matches("www.").to_string())
                                })
                                .unwrap_or_default();
                            let tile = Rect::from_center_size(
                                pos2(card.left() + 36.0, card.center().y),
                                Vec2::splat(36.0),
                            );
                            pages::letter_tile(
                                painter,
                                tile,
                                &host,
                                &b.title
                                    .chars()
                                    .next()
                                    .unwrap_or('•')
                                    .to_uppercase()
                                    .to_string(),
                            );
                            let chars = ((w - 110.0) / 7.5).max(8.0) as usize;
                            painter.text(
                                pos2(card.left() + 66.0, card.center().y - 9.0),
                                Align2::LEFT_CENTER,
                                truncate(&b.title, chars),
                                FontId::proportional(14.0),
                                Color32::from_rgb(244, 244, 245),
                            );
                            painter.text(
                                pos2(card.left() + 66.0, card.center().y + 10.0),
                                Align2::LEFT_CENTER,
                                truncate(&host, chars),
                                FontId::proportional(12.0),
                                Color32::from_rgb(139, 139, 149),
                            );

                            // Remove button on hover.
                            let x_rect = Rect::from_center_size(
                                pos2(card.right() - 18.0, card.top() + 18.0),
                                Vec2::splat(22.0),
                            );
                            let x = ui
                                .interact(x_rect, Id::new(("lumox_bm_x", fi, ii)), Sense::click())
                                .on_hover_text("Remove bookmark");
                            if response.hovered() || x.hovered() {
                                ui.painter().circle_filled(
                                    x_rect.center(),
                                    11.0,
                                    with_alpha(Color32::WHITE, if x.hovered() { 30 } else { 14 }),
                                );
                                ui.painter().text(
                                    x_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "×",
                                    FontId::proportional(14.0),
                                    TEXT,
                                );
                            }
                            if x.clicked() {
                                remove = Some((*fi, *ii));
                            } else if response.clicked() {
                                commands.push(Command::OpenUrl(b.url.clone()));
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            });
        if let Some((fi, ii)) = remove {
            bookmarks.remove(fi, ii);
        }
    }
}
