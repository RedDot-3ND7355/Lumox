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

/// Resting the pointer on a frozen tab this long starts loading it, so it's
/// (partly) ready by the time it's clicked.
const PREWAKE_AFTER: f64 = 0.12;

/// Call each frame for a tab row: `hovered` while the pointer (or the
/// keyboard selection) is on it.
fn prewake_on_hover(
    ctx: &egui::Context,
    tab: &TabInfo,
    hovered: bool,
    commands: &mut Vec<Command>,
) {
    if !hovered || !tab.frozen {
        return;
    }
    let id = Id::new("lumox_prewake_hover");
    let now = ctx.input(|i| i.time);
    let (key, since, sent) = ctx
        .data_mut(|d| d.get_temp::<(u64, f64, bool)>(id))
        // Same tab as last time (and not long ago: it may have gone back to sleep).
        .filter(|(k, since, _)| *k == tab.key && now - since < 15.0)
        .unwrap_or((tab.key, now, false));
    if sent {
        return;
    }
    if now - since >= PREWAKE_AFTER {
        commands.push(Command::PrewakeTab(key));
        ctx.data_mut(|d| d.insert_temp(id, (key, since, true)));
    } else {
        ctx.data_mut(|d| d.insert_temp(id, (key, since, false)));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(
            PREWAKE_AFTER - (now - since),
        ));
    }
}

/// Width of a pinned tab (icon only).
const PIN_W: f32 = 44.0;
/// The narrowest a tab gets before the rest go to the overflow dropdown.
const MIN_W: f32 = 112.0;
/// The ▾ +N pill that opens the tab dropdown.
const OVERFLOW_W: f32 = 62.0;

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
    search: &mut TabSearch,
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
    // Tabs shrink to MIN_W (still showing a bit of title). Those that don't
    // fit even then go to the overflow dropdown (the ▾ +N pill), keeping a
    // run of tabs around the active one in the bar.
    // Pinned tabs get at most 60% of the room (the rest overflow too).
    let pinned_order: Vec<usize> = (0..tabs.len())
        .filter(|&i| tabs[i].visible && tabs[i].pinned)
        .collect();
    let pinned_cap = ((avail * 0.6 / (PIN_W + GAP)).floor() as usize).max(1);
    let pinned_shown = pinned_n.min(pinned_cap);
    let room = (avail - pinned_shown as f32 * (PIN_W + GAP)).max(0.0);
    let fits_all = pinned_shown == pinned_n && normal_n as f32 * (MIN_W + GAP) <= room;
    // May be 0 in a very narrow window (the active tab still shows).
    let in_bar_n = if fits_all {
        normal_n
    } else {
        ((room - OVERFLOW_W - GAP) / (MIN_W + GAP)).floor().max(0.0) as usize
    };
    let normal_order: Vec<usize> = (0..tabs.len())
        .filter(|&i| tabs[i].visible && !tabs[i].pinned)
        .collect();
    let first_shown = match normal_order.iter().position(|&i| i == active) {
        Some(pos) if pos >= in_bar_n => (pos + 1).saturating_sub(in_bar_n),
        _ => 0,
    };
    let in_bar: Vec<bool> = (0..tabs.len())
        .map(|i| {
            if !tabs[i].visible {
                return false;
            }
            if i == active {
                return true; // the active tab always shows
            }
            if tabs[i].pinned {
                return pinned_order
                    .iter()
                    .position(|&j| j == i)
                    .is_some_and(|p| p < pinned_shown);
            }
            normal_order
                .iter()
                .position(|&j| j == i)
                .is_some_and(|p| p >= first_shown && p < first_shown + in_bar_n)
        })
        .collect();
    search.hidden = (0..tabs.len())
        .filter(|&i| tabs[i].visible && !in_bar[i])
        .collect();
    let active_is_normal = normal_order.contains(&active);
    let shown_n = in_bar_n
        .min(normal_n)
        .max((active_is_normal && in_bar_n == 0) as usize);
    let normal_w = if shown_n == 0 {
        TAB_W
    } else {
        let spare = if fits_all {
            room
        } else {
            room - OVERFLOW_W - GAP
        };
        (spare / shown_n as f32 - GAP).clamp(MIN_W, TAB_W)
    };
    // Tabs of other spaces, and those in the dropdown, fold away to nothing.
    let target_w = |i: usize| {
        if !in_bar[i] {
            0.0
        } else if tabs[i].pinned {
            PIN_W
        } else {
            normal_w
        }
    };
    // Widths grow in from 0 for new tabs.
    let widths: Vec<f32> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            spring_value(
                &ctx,
                Id::new(("lumox_tab_w", t.key)),
                target_w(i),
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
        let centre = px - grab + widths[di] / 2.0;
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
    let target_strip = (x - start.x - GAP).max(0.0).min(avail);
    // When a tab closes, the strip (and the "+" after it) slides in instead
    // of jumping, so the tabs and the indicator settling back stay visible.
    // Growing follows the new tab's own grow-in exactly.
    let strip_w = spring_value(
        &ctx,
        Id::new("lumox_strip_w"),
        target_strip,
        0.45,
        target_strip,
    )
    .max(target_strip)
    .min(avail);
    let (strip, _) = ui.allocate_exact_size(vec2(strip_w, TAB_H), Sense::hover());
    // Safety net: nothing of the strip ever draws past its room.
    let old_clip = ui.clip_rect();
    ui.set_clip_rect(
        Rect::from_min_max(old_clip.min, pos2(strip.right() + 2.0, old_clip.max.y))
            .intersect(old_clip),
    );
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
            .filter(|_| !tabs[i].pinned && in_bar[i]);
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
        prewake_on_hover(
            ui.ctx(),
            tab,
            response.hovered() && !lifted && !active_tab,
            commands,
        );
        response.context_menu(|ui| {
            tab_menu(ui, index, tabs.len(), tab, tabs, commands);
            crate::ui::mark_popup(ui);
        });
    }
    ui.set_clip_rect(old_clip);
    overflow_pill(ui, search);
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
            prewake_on_hover(ui.ctx(), tab, response.hovered() && !active_tab, commands);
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

/// The tab dropdown: tabs that don't fit in the bar, every tab of this space,
/// recently closed ones, and a search box (Ctrl+Shift+A).
pub struct TabSearch {
    pub open: bool,
    pub query: String,
    /// Tabs (indices) not shown in the bar this frame.
    pub hidden: Vec<usize>,
    /// Recently closed pages (address, newest first), from the app.
    pub closed: Vec<String>,
    /// Where the panel hangs from (under the ▾ pill) and what it covers.
    anchor: Option<egui::Pos2>,
    /// The ▾ pill (presses on it toggle the panel, not "outside" it).
    pill: Rect,
    pub rect: Rect,
    opened_at: f64,
    selected: usize,
    focus: bool,
}

// egui's Rect has no Default: start both rects empty.
impl Default for TabSearch {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            hidden: Vec::new(),
            closed: Vec::new(),
            anchor: None,
            pill: Rect::NOTHING,
            rect: Rect::NOTHING,
            opened_at: 0.0,
            selected: 0,
            focus: false,
        }
    }
}

impl TabSearch {
    pub fn toggle(&mut self, now: f64) {
        self.open = !self.open;
        self.query.clear();
        self.selected = 0;
        self.focus = self.open;
        self.opened_at = now;
        if !self.open {
            self.rect = Rect::NOTHING;
        }
    }

    pub fn close(&mut self, _now: f64) {
        if self.open {
            self.open = false;
            self.rect = Rect::NOTHING;
        }
    }

    /// Vertical tabs: no ▾ pill, so the panel opens at its default spot.
    pub fn reset_anchor(&mut self) {
        self.anchor = None;
        self.pill = Rect::NOTHING;
    }
}

/// The ▾ +N pill after the last tab in the bar (only when some don't fit).
fn overflow_pill(ui: &mut egui::Ui, search: &mut TabSearch) {
    let n = search.hidden.len();
    if n == 0 {
        if !search.open {
            search.anchor = None;
        }
        search.pill = Rect::NOTHING;
        return;
    }
    let (slot, _) = ui.allocate_exact_size(vec2(OVERFLOW_W, TAB_H), Sense::hover());
    let rect = Rect::from_center_size(slot.center(), vec2(OVERFLOW_W - 4.0, 30.0));
    let r = ui
        .interact(rect, Id::new("lumox_tab_overflow"), Sense::click())
        .on_hover_text(format!("{n} more tabs · search tabs (Ctrl+Shift+A)"));
    let violet = Color32::from_rgb(167, 139, 250);
    let on = search.open;
    let painter = ui.painter();
    if r.hovered() || on {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: crate::ui::with_alpha(violet, 90),
        };
        painter.add(g.as_shape(rect, 10u8));
    }
    painter.rect(
        rect,
        CornerRadius::same(10),
        crate::ui::with_alpha(violet, if on { 64 } else { 32 }),
        Stroke::new(
            1.0_f32,
            crate::ui::with_alpha(violet, if on { 230 } else { 120 }),
        ),
        egui::StrokeKind::Inside,
    );
    // Chevron (up while open), then the count.
    let c = pos2(rect.left() + 15.0, rect.center().y);
    let dy = if on { -2.0 } else { 2.0 };
    let ink = Color32::from_rgb(221, 214, 254);
    painter.line(
        vec![c + vec2(-4.0, -dy), c + vec2(0.0, dy), c + vec2(4.0, -dy)],
        Stroke::new(1.8_f32, ink),
    );
    painter.text(
        pos2(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("+{n}"),
        FontId::monospace(12.0),
        ink,
    );
    search.anchor = Some(pos2(rect.left(), rect.bottom() + 6.0));
    search.pill = rect;
    if r.clicked() {
        let now = ui.input(|i| i.time);
        search.toggle(now);
    }
}

/// "5 min ago" from seconds.
fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => {
            let h = secs / 3600;
            format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
        }
        _ => {
            let d = secs / 86_400;
            format!("{d} day{} ago", if d == 1 { "" } else { "s" })
        }
    }
}

enum RowKind {
    Tab(usize),
    Closed(String),
}

/// The dropdown panel. Drawn on top of everything; `search.rect` tells the
/// app where it is so clicks there don't reach the page.
pub fn search_panel(
    ctx: &egui::Context,
    tabs: &[TabInfo],
    active: usize,
    favicons: &HashMap<u64, egui::TextureHandle>,
    search: &mut TabSearch,
    commands: &mut Vec<Command>,
) {
    if !search.open {
        search.rect = Rect::NOTHING;
        return;
    }
    let now = ctx.input(|i| i.time);
    let time = now as f32;
    let screen = ctx.content_rect();
    const W: f32 = 388.0;
    let anchor = search
        .anchor
        .unwrap_or_else(|| pos2(screen.left() + 60.0, screen.top() + 46.0));
    let x = anchor
        .x
        .clamp(screen.left() + 8.0, (screen.right() - W - 8.0).max(8.0));
    let max_h = (screen.bottom() - anchor.y - 16.0).clamp(160.0, 640.0);

    // What to list. (Indices from the bar's last layout: drop any that no
    // longer exist, e.g. after closing tabs or switching to vertical tabs.)
    search
        .hidden
        .retain(|&i| i < tabs.len() && tabs[i].visible && i != active);
    let q = search.query.trim().to_lowercase();
    let mut sections: Vec<(String, Color32, Vec<RowKind>)> = Vec::new();
    let in_space: Vec<usize> = (0..tabs.len()).filter(|&i| tabs[i].visible).collect();
    if q.is_empty() {
        let overflowing = !search.hidden.is_empty();
        if overflowing {
            sections.push((
                format!("NOT IN THE TAB BAR · {}", search.hidden.len()),
                Color32::from_rgb(167, 139, 250),
                search.hidden.iter().map(|&i| RowKind::Tab(i)).collect(),
            ));
        }
        let bar: Vec<usize> = in_space
            .iter()
            .copied()
            .filter(|i| !search.hidden.contains(i))
            .collect();
        sections.push((
            if overflowing {
                format!("IN THE TAB BAR · {}", bar.len())
            } else {
                format!("TABS · {}", bar.len())
            },
            Color32::from_rgb(34, 211, 238),
            bar.into_iter().map(RowKind::Tab).collect(),
        ));
        if !search.closed.is_empty() {
            sections.push((
                "RECENTLY CLOSED".into(),
                Color32::from_rgb(245, 158, 11),
                search
                    .closed
                    .iter()
                    .take(5)
                    .map(|u| RowKind::Closed(u.clone()))
                    .collect(),
            ));
        }
    } else {
        let found: Vec<RowKind> = in_space
            .iter()
            .copied()
            .filter(|&i| {
                tabs[i].title.to_lowercase().contains(&q) || tabs[i].url.to_lowercase().contains(&q)
            })
            .map(RowKind::Tab)
            .collect();
        if !found.is_empty() {
            sections.push((
                format!("RESULTS · {}", found.len()),
                Color32::from_rgb(167, 139, 250),
                found,
            ));
        }
    }
    let rows_total: usize = sections.iter().map(|s| s.2.len()).sum();

    // Keys: read first, then act (never touch focus inside `input`).
    // Consumed, so the search field, page dialogs and the find bar don't
    // also act on them.
    let (up, down, enter, escape) = ctx.input_mut(|i| {
        use egui::{Key, Modifiers};
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if down && rows_total > 0 {
        search.selected = (search.selected + 1).min(rows_total - 1);
    }
    if up {
        search.selected = search.selected.saturating_sub(1);
    }
    search.selected = search.selected.min(rows_total.saturating_sub(1));

    const ROW: f32 = 52.0;
    let list_h: f32 = sections
        .iter()
        .map(|s| 30.0 + s.2.len() as f32 * ROW)
        .sum::<f32>()
        .max(if q.is_empty() { 0.0 } else { 70.0 });
    let height = (70.0 + list_h + 10.0).min(max_h);
    let rect = Rect::from_min_size(pos2(x, anchor.y), vec2(W, height));
    search.rect = rect;

    let mut pick: Option<RowKind> = None;
    let mut close_tab: Option<usize> = None;
    egui::Area::new(Id::new("lumox_tab_search"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (_, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            let painter = ui.painter().clone();
            // Glass panel with a violet rim and a soft glow.
            let shadow = egui::epaint::Shadow {
                offset: [0, 18],
                blur: 50,
                spread: 0,
                color: Color32::from_black_alpha(200),
            };
            painter.add(shadow.as_shape(rect, 18u8));
            if !crate::neon::glass(&painter, rect, 18.0) {
                painter.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(20, 17, 30));
            }
            crate::ui::gradient_rect(
                &painter,
                rect,
                18.0,
                180.0,
                &[
                    Color32::from_rgba_unmultiplied(22, 19, 31, 236),
                    Color32::from_rgba_unmultiplied(12, 11, 18, 244),
                ],
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(18),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(139, 92, 246, 110)),
                egui::StrokeKind::Inside,
            );

            // Search box.
            let field = Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(W - 28.0, 40.0));
            let typing = !search.query.is_empty();
            if typing {
                let g = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(139, 92, 246, 70),
                };
                painter.add(g.as_shape(field, 12u8));
            }
            painter.rect(
                field,
                CornerRadius::same(12),
                Color32::from_rgb(7, 6, 11),
                Stroke::new(
                    1.0_f32,
                    if typing {
                        Color32::from_rgb(167, 139, 250)
                    } else {
                        Color32::from_white_alpha(32)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let mg = pos2(field.left() + 20.0, field.center().y);
            let st = Stroke::new(1.6_f32, TEXT_DIM);
            painter.circle_stroke(mg + vec2(-1.0, -1.0), 5.0, st);
            painter.line_segment([mg + vec2(2.8, 2.8), mg + vec2(6.0, 6.0)], st);
            let kbd = painter.layout_no_wrap("Ctrl ⇧ A".into(), FontId::monospace(11.0), TEXT_DIM);
            let kbd_rect = Rect::from_min_size(
                pos2(field.right() - kbd.size().x - 20.0, field.center().y - 10.0),
                vec2(kbd.size().x + 12.0, 20.0),
            );
            painter.rect_stroke(
                kbd_rect,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, Color32::from_white_alpha(32)),
                egui::StrokeKind::Inside,
            );
            painter.galley(
                kbd_rect.min + vec2(6.0, 10.0 - kbd.size().y / 2.0),
                kbd,
                TEXT_DIM,
            );
            let text_rect = Rect::from_min_max(
                pos2(field.left() + 36.0, field.center().y - 9.0),
                pos2(kbd_rect.left() - 8.0, field.center().y + 9.0),
            );
            let before = search.query.clone();
            let edit = ui.put(
                text_rect,
                egui::TextEdit::singleline(&mut search.query)
                    .id(Id::new("lumox_tab_search_field"))
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.0))
                    .text_color(TEXT)
                    .hint_text(
                        egui::RichText::new("Search tabs")
                            .font(FontId::proportional(14.0))
                            .color(TEXT_DIM),
                    )
                    .desired_width(text_rect.width()),
            );
            // Keep typing going to the search box while the panel is open.
            let nothing_focused = ui.ctx().memory(|m| m.focused().is_none());
            if search.focus || nothing_focused {
                search.focus = false;
                edit.request_focus();
            }
            if search.query != before {
                search.selected = 0;
            }

            // The list, with Lumox's neon scrollbar.
            let list = Rect::from_min_max(
                pos2(rect.left() + 8.0, field.bottom() + 8.0),
                pos2(rect.right() - 8.0, rect.bottom() - 8.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
            child.set_clip_rect(list.intersect(rect));
            // Arrow keys: scroll so the selected row stays in view.
            if up || down {
                let mut y = 0.0;
                let mut k = 0usize;
                let mut row_y = None;
                for (_, _, rows) in &sections {
                    y += 30.0;
                    for _ in rows {
                        if k == search.selected {
                            row_y = Some(y);
                        }
                        y += ROW;
                        k += 1;
                    }
                }
                if let Some(ry) = row_y {
                    let id = child
                        .id()
                        .with(("lumox_neon_scroll", "lumox_tab_search_list"));
                    let mut off: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
                    if ry - 30.0 < off {
                        off = (ry - 30.0).max(0.0);
                    } else if ry + ROW > off + list.height() {
                        off = ry + ROW - list.height();
                    }
                    ctx.data_mut(|d| d.insert_temp(id, off));
                }
            }
            let mut n = 0usize;
            crate::pages::neon_scroll(
                &mut child,
                "lumox_tab_search_list",
                Some(list.height()),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let w = ui.available_width();
                    if rows_total == 0 {
                        let (r, _) = ui.allocate_exact_size(vec2(w, 70.0), Sense::hover());
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            format!("No tabs match “{}”", search.query.trim()),
                            FontId::proportional(13.0),
                            TEXT_DIM,
                        );
                    }
                    for (label, dot, rows) in &sections {
                        let (head, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                        let p = ui.painter();
                        let dc = pos2(head.left() + 11.0, head.center().y + 3.0);
                        p.circle_filled(dc, 5.0, crate::ui::with_alpha(*dot, 60));
                        p.circle_filled(dc, 3.0, *dot);
                        p.text(
                            pos2(head.left() + 22.0, head.center().y + 3.0),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::monospace(11.0),
                            TEXT_DIM,
                        );
                        for row in rows {
                            let (r, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
                            let selected = n == search.selected;
                            n += 1;
                            let p = ui.painter().clone();
                            let is_active = matches!(row, RowKind::Tab(i) if *i == active);
                            if let RowKind::Tab(i) = row {
                                if let Some(t) = tabs.get(*i) {
                                    prewake_on_hover(
                                        ui.ctx(),
                                        t,
                                        (resp.contains_pointer() || selected) && !is_active,
                                        commands,
                                    );
                                }
                            }
                            let bg = if resp.contains_pointer() || selected {
                                Color32::from_rgba_unmultiplied(139, 92, 246, 34)
                            } else if is_active {
                                Color32::from_rgba_unmultiplied(34, 211, 238, 16)
                            } else {
                                Color32::TRANSPARENT
                            };
                            p.rect_filled(r.shrink2(vec2(0.0, 2.0)), CornerRadius::same(12), bg);
                            let tile = Rect::from_min_size(
                                pos2(r.left() + 8.0, r.center().y - 18.0),
                                vec2(36.0, 36.0),
                            );
                            p.rect(
                                tile,
                                CornerRadius::same(10),
                                Color32::from_white_alpha(10),
                                Stroke::new(
                                    1.0_f32,
                                    if is_active {
                                        Color32::from_rgba_unmultiplied(34, 211, 238, 110)
                                    } else {
                                        Color32::from_white_alpha(20)
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            let (title, sub) = match row {
                                RowKind::Tab(i) => {
                                    let t = &tabs[*i];
                                    let favicon = favicons.get(&t.key).map(|f| f.id());
                                    tab_icon(&p, tile.shrink(9.0), t, favicon, time);
                                    let host =
                                        t.host.clone().unwrap_or_else(|| "New Tab".to_string());
                                    (t.title.clone(), format!("{host}  ·  {}", ago(t.idle_secs)))
                                }
                                RowKind::Closed(url) => {
                                    let host = url::Url::parse(url)
                                        .ok()
                                        .and_then(|u| u.host_str().map(str::to_string))
                                        .unwrap_or_else(|| url.clone());
                                    p.text(
                                        tile.center(),
                                        Align2::CENTER_CENTER,
                                        "↺",
                                        FontId::proportional(16.0),
                                        Color32::from_rgb(245, 158, 11),
                                    );
                                    (host, url.clone())
                                }
                            };
                            let tx = tile.right() + 12.0;
                            let right_pad = 44.0;
                            let max_chars = (((r.right() - right_pad - tx) / 7.2) as usize).max(6);
                            p.text(
                                pos2(tx, r.center().y - 9.0),
                                Align2::LEFT_CENTER,
                                truncate(&title, max_chars),
                                FontId::new(13.5, semibold()),
                                TEXT,
                            );
                            p.text(
                                pos2(tx, r.center().y + 10.0),
                                Align2::LEFT_CENTER,
                                truncate(&sub, max_chars + 4),
                                FontId::proportional(12.0),
                                TEXT_DIM,
                            );
                            // × (tabs) or the current-tab tag.
                            let x_rect = Rect::from_center_size(
                                pos2(r.right() - 22.0, r.center().y),
                                vec2(28.0, 28.0),
                            );
                            if let RowKind::Tab(i) = row {
                                if resp.contains_pointer() || selected {
                                    let xr = ui.interact(
                                        x_rect,
                                        Id::new(("lumox_tab_search_x", tabs[*i].key)),
                                        Sense::click(),
                                    );
                                    let red = Color32::from_rgb(248, 113, 113);
                                    if xr.hovered() {
                                        p.rect_filled(
                                            x_rect,
                                            CornerRadius::same(8),
                                            crate::ui::with_alpha(red, 40),
                                        );
                                    }
                                    let xc = x_rect.center();
                                    let xs = Stroke::new(
                                        1.8_f32,
                                        if xr.hovered() { red } else { TEXT_DIM },
                                    );
                                    p.line_segment(
                                        [xc + vec2(-4.5, -4.5), xc + vec2(4.5, 4.5)],
                                        xs,
                                    );
                                    p.line_segment(
                                        [xc + vec2(4.5, -4.5), xc + vec2(-4.5, 4.5)],
                                        xs,
                                    );
                                    if xr.clicked() {
                                        close_tab = Some(*i);
                                        continue;
                                    }
                                } else if is_active {
                                    p.circle_filled(
                                        x_rect.center(),
                                        4.0,
                                        Color32::from_rgb(103, 232, 249),
                                    );
                                }
                            }
                            if resp.clicked() || (selected && enter) {
                                pick = Some(match row {
                                    RowKind::Tab(i) => RowKind::Tab(*i),
                                    RowKind::Closed(u) => RowKind::Closed(u.clone()),
                                });
                            }
                        }
                    }
                },
            );
        });

    if let Some(i) = close_tab {
        commands.push(Command::CloseTab(i));
        pick = None; // indices shift after a close
    }
    match pick {
        Some(RowKind::Tab(i)) => {
            commands.push(Command::ActivateTab(i));
            search.close(now);
        }
        Some(RowKind::Closed(url)) => {
            commands.push(Command::ReopenUrl(url));
            search.close(now);
        }
        None => {}
    }
    if escape {
        search.close(now);
    }
    // A press outside the panel closes it (the ▾ pill toggles it itself).
    if now - search.opened_at > 0.15 {
        let pill = search.pill;
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !rect.expand(4.0).contains(p) && !pill.contains(p))
        });
        if pressed_outside {
            search.close(now);
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
}
