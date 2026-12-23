//! The PDF viewer, from the PDF mockup: page thumbnails on the left with a
//! springing beam indicator, the page in the middle on dark grey, and a
//! floating glass toolbar (file name · page · zoom · rotate · download ·
//! print). Pages are rendered by hayro, a pure-Rust PDF renderer, on a
//! background thread.

use std::sync::mpsc::{channel, Receiver};

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::tabs::spring_value;
use crate::ui::{draw_beam, Command};

enum Msg {
    Count(usize),
    Page(usize, egui::ColorImage),
    Failed(String),
}

pub struct PdfViewer {
    pub url: String,
    pub name: String,
    rx: Receiver<Msg>,
    count: Option<usize>,
    pages: Vec<Option<(egui::TextureHandle, [usize; 2])>>,
    page: usize,
    zoom: u32,
    turns: u8,
    error: Option<String>,
}

impl PdfViewer {
    /// Start loading and rendering `url` (http(s) or file).
    pub fn open(url: &str, waker: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let address = url.to_string();
        std::thread::Builder::new()
            .name("lumox-pdf".into())
            .spawn(move || {
                let bytes = match fetch(&address) {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = tx.send(Msg::Failed(e));
                        waker();
                        return;
                    }
                };
                render_all(bytes, &tx, &waker);
            })
            .ok();
        let name = url::Url::parse(url)
            .ok()
            .and_then(|u| {
                u.path_segments()
                    .and_then(|mut s| s.next_back().map(str::to_string))
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "document.pdf".into());
        Self {
            url: url.to_string(),
            name,
            rx,
            count: None,
            pages: Vec::new(),
            page: 0,
            zoom: 100,
            turns: 0,
            error: None,
        }
    }

    /// Returns true when the viewer should close.
    pub fn show(&mut self, ctx: &egui::Context, area: Rect, commands: &mut Vec<Command>) -> bool {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Count(n) => {
                    self.count = Some(n);
                    self.pages = (0..n).map(|_| None).collect();
                }
                Msg::Page(i, image) => {
                    let size = image.size();
                    if let Some(slot) = self.pages.get_mut(i) {
                        *slot = Some((
                            ctx.load_texture(
                                format!("lumox-pdf-{i}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            ),
                            size,
                        ));
                    }
                }
                Msg::Failed(e) => self.error = Some(e),
            }
        }
        let mut close = false;
        let time = ctx.input(|i| i.time) as f32;
        let count = self.count.unwrap_or(0);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if count > 0 {
            if ctx.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown)
            }) {
                self.page = (self.page + 1).min(count - 1);
            }
            if ctx
                .input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
            {
                self.page = self.page.saturating_sub(1);
            }
        }

        egui::Area::new(Id::new("lumox_pdf"))
            .order(Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                let (full, _) = ui.allocate_exact_size(area.size(), Sense::click());
                let painter = ui.painter().with_clip_rect(full);
                painter.rect_filled(full, CornerRadius::ZERO, Color32::from_rgb(11, 11, 14));

                // Thumbnails column.
                let thumbs = Rect::from_min_max(full.min, pos2(full.left() + 170.0, full.bottom()));
                painter.rect_filled(thumbs, CornerRadius::ZERO, Color32::from_rgb(6, 6, 8));
                painter.line_segment(
                    [
                        pos2(thumbs.right(), thumbs.top()),
                        pos2(thumbs.right(), thumbs.bottom()),
                    ],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
                );
                let step = 178.0;
                let list = Rect::from_min_max(pos2(thumbs.left(), thumbs.top() + 90.0), thumbs.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("lumox_pdf_thumbs")
                        .show(ui, |ui| {
                            let top = ui.cursor().min.y;
                            let x = ui.cursor().min.x + 25.0;
                            let iy = spring_value(
                                ui.ctx(),
                                Id::new("lumox_pdf_thumb_y"),
                                top + self.page as f32 * step,
                                0.6,
                                top,
                            );
                            let ind =
                                Rect::from_min_size(pos2(x - 6.0, iy - 6.0), vec2(132.0, 172.0));
                            ui.painter().rect_filled(
                                ind,
                                CornerRadius::same(14),
                                Color32::from_rgb(6, 6, 8),
                            );
                            draw_beam(ui.painter(), ind, 14.0, time, 1.0);
                            for i in 0..count {
                                let (slot, resp) =
                                    ui.allocate_exact_size(vec2(170.0, step), Sense::click());
                                let cell =
                                    Rect::from_min_size(pos2(x, slot.top()), vec2(120.0, 160.0));
                                let page_rect =
                                    Rect::from_center_size(cell.center(), vec2(104.0, 140.0));
                                match &self.pages[i] {
                                    Some((tex, size)) => {
                                        let fit = fit_size(*size, page_rect.size());
                                        let r = Rect::from_center_size(page_rect.center(), fit);
                                        ui.painter().image(
                                            tex.id(),
                                            r,
                                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    None => {
                                        ui.painter().rect_filled(
                                            page_rect,
                                            CornerRadius::same(3),
                                            Color32::from_rgb(228, 228, 231),
                                        );
                                    }
                                }
                                ui.painter().text(
                                    pos2(cell.center().x, cell.bottom() + 2.0),
                                    Align2::CENTER_TOP,
                                    format!("{}", i + 1),
                                    FontId::monospace(10.5),
                                    Color32::from_rgb(113, 113, 122),
                                );
                                if resp.clicked() {
                                    self.page = i;
                                }
                            }
                        });
                });

                // The page.
                let view = Rect::from_min_max(pos2(thumbs.right(), full.top() + 80.0), full.max);
                if let Some(e) = &self.error {
                    painter.text(
                        view.center(),
                        Align2::CENTER_CENTER,
                        format!("Couldn't open this PDF: {e}"),
                        FontId::proportional(14.0),
                        Color32::from_rgb(253, 164, 175),
                    );
                } else if let Some(Some((tex, size))) = self.pages.get(self.page) {
                    let k = self.zoom as f32 / 100.0;
                    let base = fit_size(
                        *size,
                        vec2(view.width() - 120.0, (view.height() - 40.0) * 1.6),
                    );
                    let mut page_size = base * k;
                    if self.turns % 2 == 1 {
                        page_size = vec2(page_size.y, page_size.x);
                    }
                    ui.scope_builder(egui::UiBuilder::new().max_rect(view), |ui| {
                        egui::ScrollArea::both()
                            .id_salt(("lumox_pdf_page", self.page))
                            .show(ui, |ui| {
                                let width = ui.available_width().max(page_size.x + 40.0);
                                let (slot, _) = ui.allocate_exact_size(
                                    vec2(width, page_size.y + 40.0),
                                    Sense::hover(),
                                );
                                let r = Rect::from_min_size(
                                    pos2(slot.center().x - page_size.x / 2.0, slot.top() + 16.0),
                                    page_size,
                                );
                                let shadow = egui::epaint::Shadow {
                                    offset: [0, 20],
                                    blur: 60,
                                    spread: 0,
                                    color: Color32::BLACK,
                                };
                                ui.painter().add(shadow.as_shape(r, 4u8));
                                rotated_image(ui.painter(), tex.id(), r, self.turns);
                                ui.painter().rect_stroke(
                                    r,
                                    CornerRadius::same(4),
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                                    ),
                                    StrokeKind::Outside,
                                );
                            });
                    });
                } else {
                    let msg = if self.count.is_none() {
                        "Opening…"
                    } else {
                        "Rendering…"
                    };
                    painter.text(
                        view.center(),
                        Align2::CENTER_CENTER,
                        msg,
                        FontId::proportional(14.0),
                        Color32::from_rgb(139, 139, 149),
                    );
                }

                // Floating glass toolbar.
                let name = crate::ui::truncate(&self.name, 32);
                let name_w = painter
                    .layout_no_wrap(name.clone(), FontId::proportional(14.0), Color32::WHITE)
                    .size()
                    .x;
                let bar_w = name_w
                    + 20.0
                    + 10.0
                    + 1.0
                    + 80.0
                    + 1.0
                    + 34.0
                    + 48.0
                    + 34.0
                    + 1.0
                    + 4.0 * 34.0
                    + 30.0;
                let bar = Rect::from_center_size(
                    pos2(
                        (thumbs.right() + full.right()) / 2.0,
                        full.top() + 22.0 + 23.0,
                    ),
                    vec2(bar_w, 46.0),
                );
                let shadow = egui::epaint::Shadow {
                    offset: [0, 18],
                    blur: 50,
                    spread: 0,
                    color: Color32::from_black_alpha(176),
                };
                painter.add(shadow.as_shape(bar, 23u8));
                crate::ui::gradient_rect(
                    &painter,
                    bar,
                    23.0,
                    150.0,
                    &[
                        Color32::from_rgba_unmultiplied(48, 46, 60, 245),
                        Color32::from_rgba_unmultiplied(30, 29, 38, 245),
                        Color32::from_rgba_unmultiplied(40, 39, 50, 245),
                    ],
                );
                painter.rect_stroke(
                    bar,
                    CornerRadius::same(23),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
                    StrokeKind::Inside,
                );
                let mut x = bar.left() + 20.0;
                painter.text(
                    pos2(x, bar.center().y),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(14.0),
                    Color32::from_rgb(244, 244, 245),
                );
                x += name_w + 10.0;
                let sep = |x: &mut f32| {
                    painter.line_segment(
                        [
                            pos2(*x, bar.center().y - 10.0),
                            pos2(*x, bar.center().y + 10.0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
                    );
                    *x += 1.0;
                };
                sep(&mut x);
                painter.text(
                    pos2(x + 40.0, bar.center().y),
                    Align2::CENTER_CENTER,
                    format!("{} / {}", if count > 0 { self.page + 1 } else { 0 }, count),
                    FontId::monospace(12.5),
                    Color32::from_rgb(244, 244, 245),
                );
                x += 80.0;
                sep(&mut x);
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_zoom_out",
                    Tool::Minus,
                    "Zoom out",
                ) {
                    self.zoom = (self.zoom - 10).max(50);
                }
                x += 34.0;
                painter.text(
                    pos2(x + 24.0, bar.center().y),
                    Align2::CENTER_CENTER,
                    format!("{}%", self.zoom),
                    FontId::monospace(12.5),
                    Color32::from_rgb(244, 244, 245),
                );
                x += 48.0;
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_zoom_in",
                    Tool::Plus,
                    "Zoom in",
                ) {
                    self.zoom = (self.zoom + 10).min(200);
                }
                x += 34.0;
                sep(&mut x);
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_rotate",
                    Tool::Rotate,
                    "Rotate",
                ) {
                    self.turns = (self.turns + 1) % 4;
                }
                x += 34.0;
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_download",
                    Tool::Download,
                    "Download",
                ) {
                    commands.push(Command::Download(self.url.clone()));
                }
                x += 34.0;
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_print",
                    Tool::Print,
                    "Print (opens in your PDF app)",
                ) {
                    commands.push(Command::PrintFile(self.url.clone()));
                }
                x += 34.0;
                if tool(
                    ui,
                    pos2(x + 17.0, bar.center().y),
                    "pdf_close",
                    Tool::Close,
                    "Close (Esc)",
                ) {
                    close = true;
                }
            });
        // Keep the indicator and the spinner-ish states moving.
        if self
            .count
            .is_none_or(|n| self.pages.iter().take(n).any(Option::is_none))
            && self.error.is_none()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        close
    }
}

fn fit_size(size: [usize; 2], into: Vec2) -> Vec2 {
    let (w, h) = (size[0] as f32, size[1] as f32);
    let k = (into.x / w).min(into.y / h);
    vec2(w * k, h * k)
}

/// Draw a texture rotated by quarter turns.
fn rotated_image(painter: &egui::Painter, tex: egui::TextureId, r: Rect, turns: u8) {
    let uv = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    let mut mesh = egui::Mesh::with_texture(tex);
    for k in 0..4 {
        let u = uv[(k + 4 - turns as usize % 4) % 4];
        mesh.vertices.push(egui::epaint::Vertex {
            pos: corners[k],
            uv: u,
            color: Color32::WHITE,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

#[derive(Clone, Copy)]
enum Tool {
    Minus,
    Plus,
    Rotate,
    Download,
    Print,
    Close,
}

/// The mockup's `.ib` toolbar button (34 px).
fn tool(ui: &mut egui::Ui, c: Pos2, id: &str, kind: Tool, tip: &str) -> bool {
    let r = Rect::from_center_size(c, Vec2::splat(34.0));
    let resp = ui
        .interact(r, Id::new(("lumox_pdf_tool", id)), Sense::click())
        .on_hover_text(tip);
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(
            r,
            CornerRadius::same(11),
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    let col = Color32::from_rgb(228, 228, 231);
    let s = Stroke::new(1.6_f32, col);
    match kind {
        Tool::Minus => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "−",
                FontId::proportional(17.0),
                col,
            );
        }
        Tool::Plus => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(17.0),
                col,
            );
        }
        Tool::Rotate => {
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = (-60.0_f32 + 270.0 * i as f32 / 20.0).to_radians();
                    pos2(c.x + 6.0 * a.cos(), c.y + 6.0 * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(pts, s));
            painter.line(
                vec![
                    pos2(c.x + 1.0, c.y - 8.5),
                    pos2(c.x + 3.5, c.y - 5.5),
                    pos2(c.x + 0.0, c.y - 3.0),
                ],
                s,
            );
        }
        Tool::Download => {
            painter.line_segment([pos2(c.x, c.y - 7.0), pos2(c.x, c.y + 3.0)], s);
            painter.line(
                vec![
                    pos2(c.x - 4.5, c.y - 1.5),
                    pos2(c.x, c.y + 3.0),
                    pos2(c.x + 4.5, c.y - 1.5),
                ],
                s,
            );
            painter.line_segment([pos2(c.x - 6.0, c.y + 7.0), pos2(c.x + 6.0, c.y + 7.0)], s);
        }
        Tool::Print => {
            painter.rect_stroke(
                Rect::from_center_size(pos2(c.x, c.y + 1.0), vec2(14.0, 7.0)),
                CornerRadius::same(2),
                s,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_center_size(pos2(c.x, c.y - 5.0), vec2(8.0, 4.0)),
                CornerRadius::ZERO,
                s,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_center_size(pos2(c.x, c.y + 5.5), vec2(8.0, 5.0)),
                CornerRadius::ZERO,
                s,
                StrokeKind::Middle,
            );
        }
        Tool::Close => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(17.0),
                col,
            );
        }
    }
    resp.clicked()
}

/// Read the PDF: a local file, or download it.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if parsed.scheme() == "file" {
        let path = parsed
            .to_file_path()
            .map_err(|_| "Bad file address".to_string())?;
        return std::fs::read(path).map_err(|e| e.to_string());
    }
    let response = ureq::get(url).call().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    use std::io::Read;
    response
        .into_body()
        .into_reader()
        .take(512 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Render every page with hayro and send them over as they're done.
fn render_all(bytes: Vec<u8>, tx: &std::sync::mpsc::Sender<Msg>, waker: &(impl Fn() + Send)) {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

    let pdf = match Pdf::new(bytes) {
        Ok(p) => p,
        Err(e) => {
            let _ = tx.send(Msg::Failed(format!("{e:?}")));
            waker();
            return;
        }
    };
    let pages = pdf.pages();
    let _ = tx.send(Msg::Count(pages.len()));
    waker();
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: 2.0,
        y_scale: 2.0,
        bg_color: WHITE,
    };
    for (i, page) in pages.iter().enumerate() {
        let pixmap = render(page, &cache, &settings, &render_settings, &pixmap_settings);
        let Ok(png) = pixmap.into_png() else { continue };
        let Ok(decoded) = image::load_from_memory(&png) else {
            continue;
        };
        let rgba = decoded.to_rgba8();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        if tx.send(Msg::Page(i, image)).is_err() {
            return; // the viewer was closed
        }
        waker();
    }
}
