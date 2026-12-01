//! Tabs, in both layouts, with the Vertical Tabs mockup's motion: one
//! beam-rimmed indicator that springs between tabs (cubic-bezier(.34,1.45,.5,1)),
//! tabs that grow in when opened, and a right-click menu on every tab.

use std::collections::HashMap;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, Vec2};

use crate::ui::{draw_beam, semibold, spectrum_at, truncate, Command, TabInfo, TEXT, TEXT_DIM};

const TAB_W: f32 = 220.0;
const TAB_H: f32 = 38.0;
const GAP: f32 = 8.0;
const INDICATOR: Color32 = Color32::from_rgb(26, 21, 48);

/// A value that springs to `target` with a little overshoot, like the mockup's
/// `transition: transform .6s cubic-bezier(.34,1.45,.5,1)`. Starts at `initial`
/// the first time it's asked for.
pub fn spring_value(ctx: &egui::Context, id: Id, target: f32, duration: f32, initial: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let duration = (duration * crate::ui::motion_scale()).max(0.001);
    let (from, to, start) = ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || (initial, target, now));
        if (state.1 - target).abs() > 0.01 {
            // Restart from where we are now.
            let t = (((now - state.2) as f32) / duration).clamp(0.0, 1.0);
            let current = state.0 + (state.1 - state.0) * ease(t);
            *state = (current, target, now);
        }
        *state
    });
    let t = (((now - start) as f32) / duration).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    from + (to - from) * ease(t)
}

/// cubic-bezier(.34,1.45,.5,1) is close to a back-out with a ~1.3 overshoot constant.
fn ease(t: f32) -> f32 {
    let c1 = 1.3;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Width of a pinned tab (icon only).
const PIN_W: f32 = 44.0;
/// The narrowest a tab gets (its icon) before the strip starts scrolling.
const MIN_W: f32 = 48.0;

/// A stable neon colour for a site (tab groups).
pub fn site_color(host: &str) -> Color32 {
    let hash = host
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    spectrum_at((hash % 1000) as f32 / 1000.0)
}

/// The horizontal tab strip: pinned tabs first (icon only), tabs shrink to
/// fit, drag to reorder (the others spring out of the way), and neighbouring
/// tabs from the same site are joined by a glowing group line in its colour.
pub fn horizontal(
    ui: &mut egui::Ui,
    tabs: &[TabInfo],
    active: usize,
    favicons: &HashMap<u64, egui::TextureHandle>,
    commands: &mut Vec<Command>,
) {
    let ctx = ui.ctx().clone();
    let start = ui.cursor().min;
    let time = ui.input(|i| i.time) as f32;
    let pinned_n = tabs.iter().filter(|t| t.visible && t.pinned).count();
    let normal_n = tabs.iter().filter(|t| t.visible).count() - pinned_n;
    // Leave room for "+", a bit of drag area, the Private/Guest badge and the
    // window buttons, which must never be pushed out of the window.
    let badge = if crate::storage::mode() != crate::storage::Mode::Normal {
        120.0
    } else {
        0.0
    };
    let avail = (ui.available_width() - 230.0 - badge).max(120.0);
    // Tabs shrink down to their icon; past that the strip scrolls.
    let normal_w = if normal_n == 0 {
        TAB_W
    } else {
        ((avail - pinned_n as f32 * (PIN_W + GAP)) / normal_n as f32 - GAP).clamp(MIN_W, TAB_W)
    };
    // Tabs of other spaces fold away to nothing.
    let target_w = |t: &TabInfo| {
        if !t.visible {
            0.0
        } else if t.pinned {
            PIN_W
        } else {
            normal_w
        }
    };
    // Widths grow in from 0 for new tabs.
    let widths: Vec<f32> = tabs
        .iter()
        .map(|t| {
            spring_value(
                &ctx,
                Id::new(("lumox_tab_w", t.key)),
                target_w(t),
                0.45,
                0.0,
            )
            .max(0.0)
        })
        .collect();

    // Dragging: (tab key, pointer x minus the tab's left edge when grabbed).
    let drag_id = Id::new("lumox_tab_drag");
    let drag: Option<(u64, f32)> = ctx.data(|d| d.get_temp(drag_id));
    let pointer_x = ctx
        .input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()))
        .map(|p| p.x);
    let dragged_index = drag.and_then(|(k, _)| tabs.iter().position(|t| t.key == k));
    // Display order: the dragged tab moves to the slot its centre is over
    // (within its own section: pinned or not).
    let mut order: Vec<usize> = (0..tabs.len()).collect();
    let mut drop_slot = None;
    if let (Some(di), Some((_, grab)), Some(px)) = (dragged_index, drag, pointer_x) {
        // In strip coordinates (the strip may be scrolled).
        let prev_scroll: f32 = ctx
            .data(|d| d.get_temp(Id::new("lumox_tab_scroll")))
            .unwrap_or(0.0);
        let centre = px - grab + widths[di] / 2.0 + prev_scroll;
        let rest: Vec<usize> = order.iter().copied().filter(|&i| i != di).collect();
        let mut x = start.x;
        let mut slot = 0;
        for (k, &i) in rest.iter().enumerate() {
            if tabs[i].pinned != tabs[di].pinned {
                if tabs[i].pinned {
                    slot = k + 1;
                }
                x += gap_after(widths[i]);
                continue;
            }
            if x + widths[i] / 2.0 < centre {
                slot = k + 1;
            }
            x += gap_after(widths[i]);
        }
        // Keep pinned tabs in front of the others.
        let first_normal = rest
            .iter()
            .position(|&i| !tabs[i].pinned)
            .unwrap_or(rest.len());
        let slot = if tabs[di].pinned {
            slot.min(first_normal)
        } else {
            slot.max(first_normal)
        };
        order = rest;
        order.insert(slot, di);
        drop_slot = Some(slot);
    }
    // Where each tab should be, then sprung there.
    let mut slot_left = vec![0.0; tabs.len()];
    let mut x = start.x;
    for &i in &order {
        slot_left[i] = x;
        x += gap_after(widths[i]);
    }
    let content_w = (x - start.x - GAP).max(0.0);
    let strip_w = content_w.min(avail);
    let (strip, _) = ui.allocate_exact_size(vec2(strip_w, TAB_H), Sense::hover());
    // Too many tabs even at their smallest: scroll the strip (mouse wheel),
    // keeping the active tab in view when it changes.
    // Measured at the tabs' final widths (they spring in), so a just-opened
    // tab at the end can be scrolled fully into view.
    let target_content_w =
        (tabs.iter().map(|t| gap_after(target_w(t))).sum::<f32>() - GAP).max(0.0);
    let max_scroll = (content_w.max(target_content_w) - strip_w).max(0.0);
    let scroll_id = Id::new("lumox_tab_scroll");
    let mut scroll: f32 = ctx.data(|d| d.get_temp(scroll_id)).unwrap_or(0.0);
    let hovering = pointer_x.is_some()
        && ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| strip.contains(p));
    if hovering && max_scroll > 0.0 {
        let delta = ctx.input(|i| i.smooth_scroll_delta);
        scroll -= delta.x + delta.y;
    }
    let active_key = tabs.get(active).map(|t| t.key);
    let seen_id = Id::new("lumox_tab_scroll_active");
    let seen: Option<(Option<u64>, f32)> = ctx.data(|d| d.get_temp(seen_id));
    let changed_at = match seen {
        Some((k, t)) if k == active_key => t,
        _ => {
            ctx.data_mut(|d| d.insert_temp(seen_id, (active_key, time)));
            time
        }
    };
    // For a moment after the active tab changes (while new tabs grow in),
    // keep it in view.
    if time - changed_at < 0.8 && dragged_index.is_none() {
        if tabs.get(active).is_some_and(|t| t.visible) {
            let left = slot_left[active] - start.x;
            let right = left + target_w(&tabs[active]);
            if left < scroll {
                scroll = left;
            } else if right > scroll + strip_w {
                scroll = right - strip_w;
            }
        }
        ctx.request_repaint();
    }
    let scroll = scroll.clamp(0.0, max_scroll);
    ctx.data_mut(|d| d.insert_temp(scroll_id, scroll));
    // Nothing of the strip draws or reacts outside its own area.
    let old_clip = ui.clip_rect();
    ui.set_clip_rect(strip.intersect(old_clip));
    let lefts: Vec<f32> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if Some(i) == dragged_index {
                let (_, grab) = drag.unwrap_or_default();
                pointer_x
                    .map(|px| px - grab)
                    .unwrap_or(slot_left[i])
                    .clamp(start.x - 20.0, strip.right() - widths[i] + 20.0)
            } else {
                spring_value(
                    &ctx,
                    Id::new(("lumox_tab_x", t.key)),
                    slot_left[i],
                    0.45,
                    slot_left[i],
                )
            }
        })
        .collect();
    let lefts: Vec<f32> = lefts
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if Some(i) == dragged_index {
                *l
            } else {
                l - scroll
            }
        })
        .collect();
    if let Some(di) = dragged_index {
        // Keep the dragged tab's spring where it is, so it settles from there.
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new(("lumox_tab_x", tabs[di].key)),
                (lefts[di], lefts[di], 0.0_f64),
            )
        });
    }

    let painter = ui.painter().clone();
    // Same-site groups: a glowing line under neighbouring tabs from one site.
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        let host = tabs[i]
            .host
            .clone()
            .filter(|_| !tabs[i].pinned && tabs[i].visible);
        let mut end = k;
        if let Some(h) = &host {
            while end + 1 < order.len()
                && !tabs[order[end + 1]].pinned
                && tabs[order[end + 1]].host.as_deref() == Some(h.as_str())
            {
                end += 1;
            }
        }
        if let (Some(h), true) = (&host, end > k) {
            let left = (k..=end).map(|j| lefts[order[j]]).fold(f32::MAX, f32::min);
            let right = (k..=end)
                .map(|j| lefts[order[j]] + widths[order[j]])
                .fold(f32::MIN, f32::max);
            let c = site_color(h);
            let band = Rect::from_min_max(pos2(left, start.y), pos2(right, start.y + TAB_H));
            painter.rect_filled(band, CornerRadius::same(14), crate::ui::with_alpha(c, 14));
            let line = Rect::from_min_max(
                pos2(left + 10.0, start.y + TAB_H + 1.0),
                pos2(right - 10.0, start.y + TAB_H + 3.5),
            );
            let breathe = 0.75 + 0.25 * (time * 1.7).sin().abs();
            let glow = egui::epaint::Shadow {
                offset: [0, 0],
                blur: 10,
                spread: 0,
                color: crate::ui::with_alpha(c, (130.0 * breathe) as u8),
            };
            painter.add(glow.as_shape(line, 2u8));
            painter.rect_filled(line, CornerRadius::same(2), c);
        }
        k = end + 1;
    }

    // The tab in split view's other pane: a cyan twin of the indicator, so
    // both halves of the split show in the strip.
    for (index, tab) in tabs.iter().enumerate() {
        if tab.split && index != active {
            if let (Some(&l), Some(&w)) = (lefts.get(index), widths.get(index)) {
                let r = Rect::from_min_size(pos2(l, start.y), vec2(w, TAB_H));
                painter.rect_filled(
                    r,
                    CornerRadius::same(13),
                    Color32::from_rgba_unmultiplied(34, 211, 238, 22),
                );
                painter.rect_stroke(
                    r,
                    CornerRadius::same(13),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(34, 211, 238, 90)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    // The sliding indicator under the active tab.
    if let (Some(&l), Some(&w)) = (lefts.get(active), widths.get(active)) {
        let ix = if dragged_index == Some(active) {
            l
        } else {
            spring_value(&ctx, Id::new("lumox_tab_indicator_x"), l, 0.6, l)
        };
        let iw = spring_value(&ctx, Id::new("lumox_tab_indicator_w"), w, 0.6, w);
        let r = Rect::from_min_size(pos2(ix, start.y), vec2(iw.max(0.0), TAB_H));
        painter.rect_filled(r, CornerRadius::same(13), INDICATOR);
        draw_beam(&painter, r, 13.0, time, 1.0);
    }
    // Draw the dragged tab last, on top, lifted with a glow.
    let mut draw_order: Vec<usize> = (0..tabs.len()).collect();
    if let Some(di) = dragged_index {
        draw_order.retain(|&i| i != di);
        draw_order.push(di);
    }
    for index in draw_order {
        let tab = &tabs[index];
        let rect = Rect::from_min_size(pos2(lefts[index], start.y), vec2(widths[index], TAB_H));
        if rect.width() < 24.0 {
            continue;
        }
        let response = ui.interact(
            rect,
            Id::new(("lumox_tab", tab.key)),
            Sense::click_and_drag(),
        );
        let active_tab = index == active;
        let lifted = dragged_index == Some(index);
        if lifted {
            let g = egui::epaint::Shadow {
                offset: [0, 6],
                blur: 22,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(139, 92, 246, 90),
            };
            painter.add(g.as_shape(rect, 13u8));
            painter.rect_filled(rect, CornerRadius::same(13), Color32::from_rgb(22, 18, 40));
            draw_beam(&painter, rect, 13.0, time, 2.0);
        } else if response.hovered() && !active_tab {
            painter.rect_filled(
                rect,
                CornerRadius::same(13),
                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            );
        }
        let favicon = favicons.get(&tab.key).map(|t| t.id());
        tab_body(
            ui,
            rect,
            index,
            tab,
            active_tab,
            favicon,
            time,
            commands,
            !tab.pinned && rect.width() > 110.0,
        );
        if response.drag_started() {
            if let Some(px) = pointer_x {
                ctx.data_mut(|d| d.insert_temp(drag_id, (tab.key, px - rect.left())));
            }
        }
        if response.dragged() {
            ctx.request_repaint();
        }
        if response.drag_stopped() {
            ctx.data_mut(|d| d.remove::<(u64, f32)>(drag_id));
            if let (Some(slot), Some(di)) = (drop_slot, dragged_index) {
                if slot != di {
                    commands.push(Command::MoveTab(di, slot));
                }
            }
        }
        if response.clicked() {
            commands.push(Command::ActivateTab(index));
        }
        if response.middle_clicked() {
            commands.push(Command::CloseTab(index));
        }
        if response.hovered() && !lifted {
            tab_tooltip(ui.ctx(), rect, tab, false, commands);
        }
        response.context_menu(|ui| {
            tab_menu(ui, index, tabs.len(), tab, tabs, commands);
            crate::ui::mark_popup(ui);
        });
    }
    ui.set_clip_rect(old_clip);
}

/// A liquid-glass tooltip with the tab's full title and site, under (or beside)
/// the hovered tab after a short delay, fading and sliding in with a neon rim.
pub fn tab_tooltip(
    ctx: &egui::Context,
    anchor: Rect,
    tab: &TabInfo,
    beside: bool,
    commands: &mut Vec<Command>,
) {
    let id = Id::new("lumox_tab_tip");
    let now = ctx.input(|i| i.time);
    // Hover start, per tab: the tip shows 0.45 s after the pointer settles on
    // a tab; leaving (no call for a moment) or moving to another tab restarts it.
    let since = match ctx.data(|d| d.get_temp::<(u64, f64, f64)>(id)) {
        Some((key, since, seen)) if key == tab.key && now - seen < 0.25 => since,
        _ => now,
    };
    ctx.data_mut(|d| d.insert_temp(id, (tab.key, since, now)));
    let p = (((now - since - 0.45) / 0.25) as f32).clamp(0.0, 1.0);
    ctx.request_repaint();
    if p <= 0.0 {
        return;
    }
    let e = 1.0 - (1.0 - p).powi(3);
    // Ask for fresh page numbers now and then while the tip is up.
    if !tab.frozen {
        let req = id.with(("usage", tab.key));
        let last: f64 = ctx.data(|d| d.get_temp(req)).unwrap_or(-10.0);
        if now - last > 3.0 {
            ctx.data_mut(|d| d.insert_temp(req, now));
            commands.push(Command::TabUsage(tab.key));
        }
    }
    let title = if tab.title.is_empty() {
        "New tab"
    } else {
        tab.title.as_str()
    };
    let host = tab.host.clone().unwrap_or_default();
    let (state, state_color) = if tab.frozen {
        (
            "❄  Frozen · uses no memory",
            Color32::from_rgb(125, 211, 252),
        )
    } else if tab.loading {
        ("●  Loading…", Color32::from_rgb(34, 211, 238))
    } else {
        ("●  Awake", Color32::from_rgb(52, 211, 153))
    };
    let usage = tab.usage.filter(|_| !tab.frozen).map(|u| {
        let size = if u.bytes == 0 {
            "—".to_string()
        } else if u.bytes >= 1 << 20 {
            format!("{:.1} MB", u.bytes as f64 / (1u64 << 20) as f64)
        } else {
            format!("{} KB", (u.bytes / 1024).max(1))
        };
        (
            format!("{size} downloaded · {} elements", group(u.elements)),
            format!("{} scripts · {} images", u.scripts, u.images),
        )
    });
    let pos = if beside {
        pos2(anchor.right() + 10.0 + 6.0 * (1.0 - e), anchor.top())
    } else {
        pos2(anchor.left(), anchor.bottom() + 8.0 - 6.0 * (1.0 - e))
    };
    egui::Area::new(id.with("area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(e);
            let galley =
                ui.painter()
                    .layout(title.to_string(), FontId::proportional(13.0), TEXT, 360.0);
            let extra = 22.0 + if usage.is_some() { 36.0 } else { 0.0 };
            let w = galley.size().x.max(250.0) + 28.0;
            let h = galley.size().y + if host.is_empty() { 20.0 } else { 38.0 } + extra;
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let painter = ui.painter();
            crate::passwords::glass(painter, r, 14.0);
            draw_beam(painter, r, 14.0, now as f32, 1.0);
            painter.galley(pos2(r.left() + 14.0, r.top() + 10.0), galley.clone(), TEXT);
            let mut y = r.top() + 10.0 + galley.size().y + 6.0;
            if !host.is_empty() {
                painter.text(
                    pos2(r.left() + 14.0, y),
                    Align2::LEFT_TOP,
                    host,
                    FontId::monospace(11.0),
                    TEXT_DIM,
                );
                y += 18.0;
            }
            painter.line_segment(
                [
                    pos2(r.left() + 14.0, y + 4.0),
                    pos2(r.right() - 14.0, y + 4.0),
                ],
                egui::Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
            );
            y += 10.0;
            painter.text(
                pos2(r.left() + 14.0, y),
                Align2::LEFT_TOP,
                state,
                FontId::proportional(12.0),
                state_color,
            );
            y += 18.0;
            if let Some((a, b)) = &usage {
                painter.text(
                    pos2(r.left() + 14.0, y),
                    Align2::LEFT_TOP,
                    a,
                    FontId::monospace(11.0),
                    Color32::from_rgb(196, 181, 253),
                );
                painter.text(
                    pos2(r.left() + 14.0, y + 16.0),
                    Align2::LEFT_TOP,
                    b,
                    FontId::monospace(11.0),
                    TEXT_DIM,
                );
            }
        });
}

/// 12345 → "12,345".
fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The vertical tab list (the Vertical Tabs mockup): search, the list with the
/// springing indicator, and "+ New tab".
pub fn vertical(
    ui: &mut egui::Ui,
    tabs: &[TabInfo],
    active: usize,
    favicons: &HashMap<u64, egui::TextureHandle>,
    search: &mut String,
    commands: &mut Vec<Command>,
) {
    let ctx = ui.ctx().clone();
    let time = ui.input(|i| i.time) as f32;
    let width = ui.available_width();
    // Search tabs.
    let (sr, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    crate::pages::beam_search(ui, sr, "lumox_vtab_search", search, "Search tabs");
    ui.add_space(10.0);
    let q = search.to_lowercase();
    let shown: Vec<usize> = (0..tabs.len())
        .filter(|&i| tabs[i].visible)
        .filter(|&i| {
            q.is_empty()
                || tabs[i].title.to_lowercase().contains(&q)
                || tabs[i].host.as_deref().unwrap_or("").contains(&q)
        })
        .collect();

    let (label, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let dot = pos2(label.left() + 16.0, label.center().y);
    let g = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 8,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(34, 211, 238, 200),
    };
    ui.painter()
        .add(g.as_shape(Rect::from_center_size(dot, Vec2::splat(8.0)), 4u8));
    ui.painter()
        .circle_filled(dot, 4.0, Color32::from_rgb(34, 211, 238));
    ui.painter().text(
        pos2(dot.x + 12.0, dot.y),
        Align2::LEFT_CENTER,
        format!("TABS · {}", tabs.iter().filter(|t| t.visible).count()),
        FontId::monospace(11.0),
        Color32::from_rgb(139, 139, 149),
    );
    ui.add_space(8.0);

    let step = 40.0;
    let list_h = ui.available_height() - 50.0;
    crate::pages::neon_scroll(ui, "lumox_vtab_scroll", Some(list_h), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        // The highlight lives inside the list, so it scrolls with the tabs.
        let top = ui.cursor().min.y;
        if let Some(pos) = shown.iter().position(|&i| i == active) {
            // Sprung in list coordinates, so scrolling moves it without lag.
            let y = pos as f32 * step;
            let iy = top + spring_value(&ctx, Id::new("lumox_vtab_indicator"), y, 0.6, y);
            let r = Rect::from_min_size(pos2(ui.cursor().min.x, iy), vec2(width, TAB_H));
            ui.painter()
                .rect_filled(r, CornerRadius::same(12), INDICATOR);
            draw_beam(ui.painter(), r, 12.0, time, 1.0);
        }
        for &index in &shown {
            let tab = &tabs[index];
            let (rect, response) = ui.allocate_exact_size(vec2(width, TAB_H), Sense::click());
            let active_tab = index == active;
            if response.hovered() && !active_tab {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                );
            }
            let favicon = favicons.get(&tab.key).map(|t| t.id());
            tab_body(
                ui,
                rect,
                index,
                tab,
                active_tab,
                favicon,
                time,
                commands,
                response.hovered() || active_tab,
            );
            if response.clicked() {
                commands.push(Command::ActivateTab(index));
            }
            if response.middle_clicked() {
                commands.push(Command::CloseTab(index));
            }
            if response.hovered() {
                tab_tooltip(ui.ctx(), rect, tab, true, commands);
            }
            response.context_menu(|ui| {
                tab_menu(ui, index, tabs.len(), tab, tabs, commands);
                crate::ui::mark_popup(ui);
            });
        }
    });
    let (r, resp) = ui.allocate_exact_size(vec2(width, TAB_H), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            r,
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
        );
    }
    ui.painter().text(
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        "+ New tab",
        FontId::proportional(13.0),
        Color32::from_rgb(139, 139, 149),
    );
    if resp.clicked() {
        commands.push(Command::NewTab);
    }
}

/// Icon, title and × for one tab.
#[allow(clippy::too_many_arguments)]
fn tab_body(
    ui: &mut egui::Ui,
    rect: Rect,
    index: usize,
    tab: &TabInfo,
    active: bool,
    favicon: Option<egui::TextureId>,
    time: f32,
    commands: &mut Vec<Command>,
    show_close: bool,
) {
    let painter = ui.painter().clone();
    if rect.width() < 60.0 {
        let tile = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
        tab_icon(&painter, tile, tab, favicon, time);
        if tab.frozen {
            painter.circle_filled(
                pos2(tile.right() + 1.0, tile.top() + 1.0),
                3.5,
                Color32::from_rgb(125, 211, 252),
            );
        }
        return;
    }
    let tile = Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), Vec2::splat(18.0));
    tab_icon(&painter, tile, tab, favicon, time);
    let title_color = if active { TEXT } else { TEXT_DIM };
    let right = if show_close { 30.0 } else { 10.0 };
    let title_rect = Rect::from_min_max(
        pos2(rect.left() + 38.0, rect.top()),
        pos2(rect.right() - right, rect.bottom()),
    );
    let max_chars = ((title_rect.width() / 7.0) as usize).max(4);
    let galley = painter.layout_no_wrap(
        truncate(&tab.title, max_chars),
        FontId::proportional(13.0),
        title_color,
    );
    let gh = galley.size().y;
    painter.with_clip_rect(title_rect).galley(
        pos2(title_rect.left(), rect.center().y - gh / 2.0),
        galley,
        title_color,
    );
    if show_close {
        let close_rect = Rect::from_center_size(
            pos2(rect.right() - 16.0, rect.center().y),
            Vec2::splat(20.0),
        );
        let close = ui
            .interact(
                close_rect,
                Id::new(("lumox_tab_close", tab.key)),
                Sense::click(),
            )
            .on_hover_text("Close tab");
        if close.hovered() {
            painter.circle_filled(
                close_rect.center(),
                10.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            );
        }
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(15.0),
            TEXT_DIM,
        );
        if close.clicked() {
            commands.push(Command::CloseTab(index));
        }
    }
    if tab.frozen {
        // A little snowflake dot for frozen tabs.
        painter.circle_filled(
            pos2(tile.right() + 1.0, tile.top() + 1.0),
            3.5,
            Color32::from_rgb(125, 211, 252),
        );
    }
}

/// The site's favicon, or a rounded letter tile in the site's own neon colour
/// (shimmering through the spectrum while the page loads).
pub fn tab_icon(
    painter: &egui::Painter,
    tile: Rect,
    tab: &TabInfo,
    favicon: Option<egui::TextureId>,
    time: f32,
) {
    match (favicon, tab.loading) {
        (Some(texture), false) => {
            painter.image(
                texture,
                tile.shrink(1.0),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        _ => {
            let seed = tab.host.as_deref().unwrap_or(&tab.title);
            let hash = seed
                .bytes()
                .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            let color = if tab.loading {
                spectrum_at(time * 0.8)
            } else if tab.host.is_none() {
                Color32::from_rgb(228, 228, 231)
            } else {
                spectrum_at((hash % 1000) as f32 / 1000.0)
            };
            painter.rect_filled(tile, CornerRadius::same(6), color);
            let letter = match &tab.host {
                Some(host) => host
                    .trim_start_matches("www.")
                    .chars()
                    .next()
                    .unwrap_or('•')
                    .to_uppercase()
                    .to_string(),
                None => "+".to_string(),
            };
            painter.text(
                tile.center(),
                Align2::CENTER_CENTER,
                letter,
                FontId::new(10.5, semibold()),
                Color32::BLACK,
            );
        }
    }
}

/// Right-click menu for a tab.
fn tab_menu(
    ui: &mut egui::Ui,
    index: usize,
    count: usize,
    tab: &TabInfo,
    all: &[TabInfo],
    commands: &mut Vec<Command>,
) {
    ui.set_min_width(240.0);
    let mut item = |ui: &mut egui::Ui, label: &str, key: &str, enabled: bool, cmd: Command| {
        if menu_item(ui, label, key, enabled) {
            commands.push(cmd);
            ui.close();
        }
    };
    item(
        ui,
        "New tab to the right",
        "",
        true,
        Command::NewTabAt(index + 1),
    );
    separator(ui);
    item(ui, "Reload", "Ctrl R", true, Command::ReloadTab(index));
    item(
        ui,
        if tab.pinned { "Unpin" } else { "Pin" },
        "",
        true,
        Command::TogglePin(index),
    );
    let same_site = tab
        .host
        .as_ref()
        .map(|h| all.iter().filter(|t| t.host.as_ref() == Some(h)).count())
        .unwrap_or(0);
    item(
        ui,
        "Group tabs from this site",
        "",
        same_site > 1,
        Command::GroupSite(index),
    );
    // Move to another space.
    let spaces = crate::ui::space_names();
    if spaces.len() > 1 {
        separator(ui);
        for (k, name) in spaces.iter().enumerate() {
            if k != tab.space {
                item(
                    ui,
                    &format!("Move to {name}"),
                    "",
                    true,
                    Command::MoveTabToSpace(index, k),
                );
            }
        }
        separator(ui);
    }
    item(ui, "Duplicate", "", true, Command::DuplicateTab(index));
    item(
        ui,
        "Open in split view",
        "",
        count > 1,
        Command::SplitTab(index),
    );
    if tab.frozen {
        item(ui, "Wake tab", "", true, Command::WakeTab(index));
    } else {
        item(ui, "Freeze tab", "", true, Command::FreezeTab(index));
    }
    separator(ui);
    item(
        ui,
        "Reopen closed tab",
        "Ctrl ⇧ T",
        true,
        Command::ReopenClosed,
    );
    item(ui, "Close", "Ctrl W", true, Command::CloseTab(index));
    item(
        ui,
        "Close other tabs",
        "",
        count > 1,
        Command::CloseOthers(index),
    );
    item(
        ui,
        "Close tabs to the right",
        "",
        index + 1 < count,
        Command::CloseRight(index),
    );
}

/// A 36 px menu row (the Menus mockup's `.row`) for egui context menus.
pub fn menu_item(ui: &mut egui::Ui, label: &str, key: &str, enabled: bool) -> bool {
    let width = ui.available_width().max(240.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let k = label
        .bytes()
        .fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
    crate::page_controls::menu_row(ui, r, k, label, key, enabled)
}

pub fn separator(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(r.left() + 8.0, r.center().y),
            pos2(r.right() - 8.0, r.center().y),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 31)),
    );
}

/// A tab's width plus the gap after it; tabs of other spaces (0 wide) take no gap.
fn gap_after(width: f32) -> f32 {
    if width > 0.5 {
        width + GAP
    } else {
        0.0
    }
}
