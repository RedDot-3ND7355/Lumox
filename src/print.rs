//! Print preview, from the Print mockup: the page on a sheet of paper (on a
//! violet haze) and a glass panel with Destination, Pages, Layout, Colour,
//! Margins and Background graphics, plus Cancel and the rimmed Save/Print.
//!
//! Servo can capture only what's on screen, so Lumox prints a capture of the
//! visible page, split across as many sheets as it needs. It writes a real
//! PDF (JPEG images, one per sheet). "Printer" saves that PDF to a temporary
//! file and asks Windows to print it.

use std::path::Path;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Rect, Sense, Stroke};

use crate::ui::{conic_rim, semibold, RIM};

pub struct PrintPreview {
    pub title: String,
    pub url: String,
    image: Option<image::RgbaImage>,
    texture: Option<(egui::TextureHandle, bool)>,
    landscape: bool,
    colour: bool,
    to_printer: bool,
    message: Option<String>,
}

impl PrintPreview {
    pub fn new(title: String, url: String) -> Self {
        Self {
            title,
            url,
            image: None,
            texture: None,
            landscape: false,
            colour: true,
            to_printer: false,
            message: None,
        }
    }

    pub fn set_image(&mut self, image: image::RgbaImage) {
        self.image = Some(image);
        self.texture = None;
    }

    fn sheets(&self) -> usize {
        let Some(img) = &self.image else { return 1 };
        let (pw, ph) = page_size(self.landscape);
        let content_w = pw - 2.0 * MARGIN;
        let content_h = ph - 2.0 * MARGIN;
        let scale = content_w / img.width() as f32;
        ((img.height() as f32 * scale) / content_h).ceil().max(1.0) as usize
    }

    /// Returns true when the preview should close.
    pub fn show(&mut self, ctx: &egui::Context, screen: Rect) -> bool {
        let mut close = false;
        // (Re)make the preview texture, in colour or greyscale.
        if self.texture.as_ref().is_none_or(|(_, c)| *c != self.colour) {
            if let Some(img) = &self.image {
                let size = [img.width() as usize, img.height() as usize];
                let color = if self.colour {
                    egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())
                } else {
                    let grey: Vec<u8> = img
                        .pixels()
                        .flat_map(|p| {
                            let l = (0.299 * p[0] as f32
                                + 0.587 * p[1] as f32
                                + 0.114 * p[2] as f32) as u8;
                            [l, l, l, 255]
                        })
                        .collect();
                    egui::ColorImage::from_rgba_unmultiplied(size, &grey)
                };
                self.texture = Some((
                    ctx.load_texture("lumox-print", color, egui::TextureOptions::LINEAR),
                    self.colour,
                ));
            }
        }
        egui::Area::new(Id::new("lumox_print"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (full, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                let painter = ui.painter().with_clip_rect(full);
                painter.rect_filled(full, CornerRadius::ZERO, Color32::BLACK);
                let haze = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 220,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(76, 29, 149, 115),
                };
                painter.add(haze.as_shape(
                    Rect::from_center_size(
                        pos2(full.left() + 600.0, full.top() + 450.0),
                        vec2(330.0, 280.0),
                    ),
                    140u8,
                ));

                let panel_w = 400.0;
                let preview = Rect::from_min_max(
                    full.min,
                    pos2(full.right() - panel_w - 48.0, full.bottom()),
                );
                // The sheet of paper, scaled to fit.
                let (pw, ph) = page_size(self.landscape);
                let fit = ((preview.width() - 80.0) / pw)
                    .min((preview.height() - 120.0) / ph)
                    .min(1.2);
                let paper = Rect::from_center_size(
                    preview.center() - vec2(0.0, 10.0),
                    vec2(pw * fit, ph * fit),
                );
                let shadow = egui::epaint::Shadow {
                    offset: [0, 20],
                    blur: 60,
                    spread: 0,
                    color: Color32::from_black_alpha(200),
                };
                painter.add(shadow.as_shape(paper, 4u8));
                painter.rect_filled(
                    paper,
                    CornerRadius::same(4),
                    Color32::from_rgb(250, 250, 250),
                );
                if let (Some(tex), Some(img)) = (&self.texture, &self.image) {
                    let inner = paper.shrink(MARGIN * fit);
                    let shown_h = (inner.width() / img.width() as f32 * img.height() as f32)
                        .min(inner.height());
                    let v = (shown_h / (inner.width() / img.width() as f32)) / img.height() as f32;
                    let dest = Rect::from_min_size(inner.min, vec2(inner.width(), shown_h));
                    painter.image(
                        tex.0.id(),
                        dest,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, v.min(1.0))),
                        Color32::WHITE,
                    );
                } else {
                    painter.text(
                        paper.center(),
                        Align2::CENTER_CENTER,
                        "Preparing preview…",
                        FontId::proportional(14.0),
                        Color32::from_rgb(113, 113, 122),
                    );
                }
                painter.text(
                    pos2(preview.center().x, full.bottom() - 30.0),
                    Align2::CENTER_CENTER,
                    format!("Page 1 of {}", self.sheets()),
                    FontId::monospace(12.0),
                    Color32::from_rgb(139, 139, 149),
                );

                // The glass settings panel.
                let panel = Rect::from_min_max(
                    pos2(full.right() - panel_w - 24.0, full.top() + 24.0),
                    pos2(full.right() - 24.0, full.bottom() - 24.0),
                );
                crate::download_page::glass(&painter, panel, 22, true);
                let inner = panel.shrink(26.0);
                painter.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    "Print",
                    FontId::new(22.0, semibold()),
                    Color32::from_rgb(244, 244, 245),
                );
                let sheets = self.sheets();
                painter.text(
                    pos2(inner.right(), inner.top() + 8.0),
                    Align2::RIGHT_TOP,
                    format!(
                        "{sheets} sheet{} of paper",
                        if sheets == 1 { "" } else { "s" }
                    ),
                    FontId::proportional(13.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 160),
                );
                let mut y = inner.top() + 44.0;
                let row = |ui: &mut egui::Ui,
                           y: &mut f32,
                           label: &str,
                           add: &mut dyn FnMut(&mut egui::Ui, Rect)| {
                    let r = Rect::from_min_size(pos2(inner.left(), *y), vec2(inner.width(), 56.0));
                    ui.painter().text(
                        pos2(r.left(), r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(14.0),
                        Color32::from_rgb(244, 244, 245),
                    );
                    add(ui, r);
                    ui.painter().line_segment(
                        [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
                    );
                    *y += 56.0;
                };
                let value = |ui: &mut egui::Ui, r: Rect, text: &str| {
                    ui.painter().text(
                        pos2(r.right(), r.center().y),
                        Align2::RIGHT_CENTER,
                        text,
                        FontId::proportional(14.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 192),
                    );
                };
                let mut to_printer = self.to_printer;
                row(ui, &mut y, "Destination", &mut |ui, r| {
                    seg(
                        ui,
                        r,
                        "lumox_print_dest",
                        &["Save as PDF", "Printer"],
                        &mut to_printer,
                    );
                });
                self.to_printer = to_printer;
                row(ui, &mut y, "Pages", &mut |ui, r| value(ui, r, "All"));
                let mut landscape = self.landscape;
                row(ui, &mut y, "Layout", &mut |ui, r| {
                    seg(
                        ui,
                        r,
                        "lumox_print_layout",
                        &["Portrait", "Landscape"],
                        &mut landscape,
                    );
                });
                self.landscape = landscape;
                let mut bw = !self.colour;
                row(ui, &mut y, "Colour", &mut |ui, r| {
                    seg(
                        ui,
                        r,
                        "lumox_print_colour",
                        &["Colour", "Black and white"],
                        &mut bw,
                    );
                });
                self.colour = !bw;
                row(ui, &mut y, "Margins", &mut |ui, r| value(ui, r, "Default"));
                row(ui, &mut y, "What's printed", &mut |ui, r| {
                    value(ui, r, "Visible part of the page")
                });
                if let Some(msg) = &self.message {
                    painter.text(
                        pos2(inner.left(), y + 14.0),
                        Align2::LEFT_TOP,
                        msg,
                        FontId::proportional(12.5),
                        Color32::from_rgb(110, 231, 183),
                    );
                }

                // Cancel · Save / Print.
                let label = if self.to_printer { "Print" } else { "Save" };
                let save = Rect::from_min_size(
                    pos2(inner.right() - 110.0, inner.bottom() - 46.0),
                    vec2(110.0, 46.0),
                );
                let cancel = Rect::from_min_size(
                    pos2(save.left() - 12.0 - 104.0, save.top()),
                    vec2(104.0, 46.0),
                );
                if crate::pages::ghost_pill(ui, cancel, "lumox_print_cancel", "Cancel", true)
                    .clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
                let resp = ui.interact(save, Id::new("lumox_print_save"), Sense::click());
                let time = ui.input(|i| i.time) as f32;
                conic_rim(&painter, save, 23.0, &RIM, time);
                painter.rect_filled(
                    save.shrink(1.5),
                    CornerRadius::same(22),
                    if resp.hovered() {
                        Color32::from_rgb(20, 20, 26)
                    } else {
                        Color32::from_rgb(10, 10, 13)
                    },
                );
                painter.text(
                    save.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::new(14.0, semibold()),
                    Color32::WHITE,
                );
                if resp.clicked() && self.image.is_some() {
                    match self.output() {
                        Ok(Some(msg)) => {
                            self.message = Some(msg);
                            close = true;
                        }
                        Ok(None) => {}
                        Err(e) => self.message = Some(e),
                    }
                }
            });
        close
    }

    /// Write the PDF (and print it if asked). Ok(None) = cancelled.
    fn output(&self) -> Result<Option<String>, String> {
        let img = self.image.as_ref().ok_or("No preview yet")?;
        let pdf = make_pdf(img, self.landscape, self.colour)?;
        if self.to_printer {
            let path = std::env::temp_dir().join(format!("lumox-print-{}.pdf", std::process::id()));
            std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
            print_file(&path);
            Ok(Some("Sent to the printer".into()))
        } else {
            let name = format!("{}.pdf", sanitize(&self.title));
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(&name)
                .add_filter("PDF", &["pdf"])
                .save_file()
            else {
                return Ok(None);
            };
            std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
            Ok(Some(format!("Saved {}", path.display())))
        }
    }
}

const MARGIN: f32 = 36.0;

/// A4 in PDF points.
fn page_size(landscape: bool) -> (f32, f32) {
    if landscape {
        (842.0, 595.0)
    } else {
        (595.0, 842.0)
    }
}

fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "page".into()
    } else {
        s.chars().take(80).collect()
    }
}

/// Ask Windows to print a file with its default app.
pub fn print_file(path: &Path) {
    #[cfg(windows)]
    {
        // One -Command string with the path single-quoted, so spaces, $ or ;
        // in the path stay part of the name.
        let quoted = format!("'{}'", path.to_string_lossy().replace('\'', "''"));
        let _ = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &format!("Start-Process -FilePath {quoted} -Verb Print"),
            ])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("lp").arg(path).spawn();
    }
}

/// A tiny PDF writer: one JPEG image per sheet, the capture split down the pages.
pub fn make_pdf(img: &image::RgbaImage, landscape: bool, colour: bool) -> Result<Vec<u8>, String> {
    let (pw, ph) = page_size(landscape);
    let content_w = pw - 2.0 * MARGIN;
    let content_h = ph - 2.0 * MARGIN;
    let scale = content_w / img.width() as f32; // points per pixel
    let slice_px = ((content_h / scale).floor() as u32).max(1);
    let mut slices = Vec::new();
    let mut y = 0;
    while y < img.height() {
        let h = slice_px.min(img.height() - y);
        slices.push((y, h));
        y += h;
    }

    let mut out: Vec<u8> = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let n = slices.len();
    // Objects: 1 catalog, 2 pages, then 3 per sheet (page, contents, image).
    let page_id = |k: usize| 3 + k * 3;
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let id = offsets.len();
        out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|k| format!("{} 0 R", page_id(k))).collect();
    obj(
        &mut out,
        &mut offsets,
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes(),
    );
    for (k, (y0, h)) in slices.iter().enumerate() {
        let sub = image::imageops::crop_imm(img, 0, *y0, img.width(), *h).to_image();
        let (bytes, cs) = if colour {
            let rgb: Vec<u8> = sub.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
            (
                encode_jpeg(&rgb, sub.width(), *h, image::ExtendedColorType::Rgb8)?,
                "/DeviceRGB",
            )
        } else {
            let grey: Vec<u8> = sub
                .pixels()
                .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8)
                .collect();
            (
                encode_jpeg(&grey, sub.width(), *h, image::ExtendedColorType::L8)?,
                "/DeviceGray",
            )
        };
        let draw_w = content_w;
        let draw_h = *h as f32 * scale;
        let x = MARGIN;
        let y = ph - MARGIN - draw_h;
        let content = format!("q {draw_w:.2} 0 0 {draw_h:.2} {x:.2} {y:.2} cm /Im0 Do Q");
        let pid = page_id(k);
        obj(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                pid + 2,
                pid + 1
            )
            .as_bytes(),
        );
        let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        stream.extend_from_slice(content.as_bytes());
        stream.extend_from_slice(b"\nendstream");
        obj(&mut out, &mut offsets, &stream);
        let mut image_obj = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {cs} /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            sub.width(),
            h,
            bytes.len()
        )
        .into_bytes();
        image_obj.extend_from_slice(&bytes);
        image_obj.extend_from_slice(b"\nendstream");
        obj(&mut out, &mut offsets, &image_obj);
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for off in &offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    Ok(out)
}

fn encode_jpeg(
    data: &[u8],
    w: u32,
    h: u32,
    color: image::ExtendedColorType,
) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 88)
        .encode(data, w, h, color)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

/// A two-option segmented pill, right-aligned in `r`.
fn seg(ui: &mut egui::Ui, r: Rect, id: &str, options: &[&str; 2], second: &mut bool) {
    let font = FontId::proportional(13.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap(o.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
                + 30.0
        })
        .collect();
    let total = widths[0] + widths[1] + 12.0;
    let bar = Rect::from_min_size(
        pos2(r.right() - total, r.center().y - 20.0),
        vec2(total, 40.0),
    );
    let painter = ui.painter();
    painter.rect_filled(
        bar,
        CornerRadius::same(20),
        Color32::from_rgba_unmultiplied(255, 255, 255, 13),
    );
    let x0 = bar.left() + 4.0;
    let target = if *second { x0 + widths[0] + 4.0 } else { x0 };
    let sx = ui
        .ctx()
        .animate_value_with_time(Id::new((id, "x")), target, 0.3);
    let sw = ui.ctx().animate_value_with_time(
        Id::new((id, "w")),
        if *second { widths[1] } else { widths[0] },
        0.3,
    );
    painter.rect_filled(
        Rect::from_min_size(pos2(sx, bar.top() + 4.0), vec2(sw, 32.0)),
        CornerRadius::same(16),
        Color32::from_rgb(250, 250, 250),
    );
    let mut x = x0;
    for (k, o) in options.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(x, bar.top() + 4.0), vec2(widths[k], 32.0));
        let resp = ui.interact(cell, Id::new((id, k)), Sense::click());
        let on = (k == 1) == *second;
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            *o,
            font.clone(),
            if on {
                Color32::BLACK
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 176)
            },
        );
        if resp.clicked() {
            *second = k == 1;
        }
        x += widths[k] + 4.0;
    }
}
