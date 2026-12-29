// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 HoboKit contributors
//
// SPDX-License-Identifier: GPL-3.0-only
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 3.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use super::*;
use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use std::f32::consts::PI;

fn label(ui: &Ui, at: Pos2, text: &str, color: Color32, size: f32) {
    ui.painter().text(
        at,
        egui::Align2::CENTER_CENTER,
        text,
        if size <= 11.0 { egui::TextStyle::Small } else { egui::TextStyle::Body }.resolve(ui.style()),
        color,
    );
}
fn plate(ui: &Ui, r: Rect, cut: f32, line: Color32, fill: Color32) {
    let (a, b) = (r.min, r.max);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(a.x + cut, a.y),
            pos2(b.x - cut, a.y),
            pos2(b.x, a.y + cut),
            pos2(b.x, b.y - cut),
            pos2(b.x - cut, b.y),
            pos2(a.x + cut, b.y),
            pos2(a.x, b.y - cut),
            pos2(a.x, a.y + cut),
        ],
        fill,
        Stroke::new(1.0, line),
    ));
}
fn smooth(v: f32) -> f32 {
    let f = v.clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}
fn shields(ui: &Ui, c: Pos2, r: Vec2, m: &Value, cyan: Color32, red: Color32) {
    let point = |a: f32| c + vec2(a.cos() * r.x, a.sin() * r.y);
    for (side, (field, title)) in [("front", "hk_party_front"), ("rear", "hk_party_rear")].into_iter().enumerate() {
        let Some(v) = m[field].as_u64() else { continue };
        let mid = 2.49 + PI * side as f32;
        for i in 0..20 {
            let a = mid - PI * 0.5 + (i as f32 + 0.12) * PI / 20.0;
            let b = a + 0.76 * PI / 20.0;
            let on = (i as f32 + 0.5 - 10.0).abs() * 10.0 > 100.0 - v as f32;
            let ink = if v < 50 { red } else { cyan };
            let inner = |angle| c + (point(angle) - c) * 0.92;
            ui.painter().add(egui::Shape::convex_polygon(
                vec![point(a), point(b), inner(b), inner(a)],
                if on { ink } else { ink.gamma_multiply(0.08) },
                Stroke::new(0.6, ink.gamma_multiply(0.6)),
            ));
        }
        let sign = if side == 0 { -1.0 } else { 1.0 };
        let at = if r.x < 62. || r.y < 30. {
            c + vec2(sign * (r.x + 17.), 0.)
        } else {
            c + vec2(sign * r.x * 0.77, -sign * (r.y + 10.0))
        };
        ui.painter().line_segment([point(mid), at], Stroke::new(1.0, cyan));
        label(ui, at + vec2(0.0, -5.0), &t(title), ui.visuals().text_color(), 10.0);
        label(ui, at + vec2(0.0, 7.0), &format!("{v}%"), ui.visuals().strong_text_color(), 12.0);
    }
}
fn alarm_labels(metrics: &Value) -> Vec<&'static str> {
    [
        ("missile", "hk_patrol_missile"),
        ("radar", "hk_patrol_lock"),
        ("hit", "hk_patrol_hit"),
        ("injured", "hk_party_injured"),
    ]
    .into_iter()
    .filter_map(|(field, label)| flag(metrics, field).then_some(label))
    .collect()
}

fn live_surface(metrics: &Value, person: bool, level: f64) -> Option<crate::desk::FleetDamage> {
    if flag(metrics, "hit") {
        Some(crate::desk::FleetDamage::Impact(level))
    } else if person && flag(metrics, "injured") {
        Some(crate::desk::FleetDamage::Injury(level))
    } else {
        None
    }
}

impl Operations {
    pub(super) fn toggle_patrol_focus(focus: &mut String, id: &str) {
        if *focus == id { focus.clear() } else { *focus = id.into() }
    }
    pub(super) fn patrol_map(&mut self, ui: &mut Ui, room: &Value, theme: &str, time: f64, metrics: &Value) {
        let members = list(room, "members");
        if !members.iter().any(|m| m["id"] == self.patrol_focus) {
            self.patrol_focus.clear();
        }
        let training = self.scene_frame.is_some();
        let reading = |seat: &Value| {
            if training && seat["online"] == false { &Value::Null } else { &metrics[txt(seat, "id")] }
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("hk_party_hologram"));
            let count = members.iter().filter(|m| reading(m)["ship"].is_string()).count();
            ui.small(tf("hk_party_ship_count", &[("0", Arg::from(count))]));
        });
        let (area, _) = ui.allocate_exact_size(ui.available_size().max(vec2(1.0, 1.0)), egui::Sense::hover());
        let cyan = Color32::from_rgb(50, 201, 224);
        let red = Color32::from_rgb(249, 66, 84);
        let reduced = versekit_core::motion::reduced();
        let mut join = smooth(((time - 2.5) / 1.52) as f32) * (1.0 - smooth(((time - 43.25) / 1.9) as f32));
        if reduced {
            join = if members.len() == 4 { 1.0 } else { 0.0 };
        }
        let gap = 4.0;
        let wide = area.width() > area.height() * 2.15;
        let cols = if wide { 4 } else { 2 };
        let w = (area.width() - gap * (cols + 1) as f32) / cols as f32;
        let rows = if training { if wide { 1 } else { 2 } } else { members.len().div_ceil(cols).max(1) };
        let h = (area.height() - gap * (rows + 1) as f32) / rows as f32;
        let focused = !self.patrol_focus.is_empty();
        for (i, seat) in members.iter().enumerate() {
            let id = txt(seat, "id");
            if focused && self.patrol_focus != id {
                continue;
            }
            let mut x = gap + (w + gap) * (i % cols) as f32;
            let y = gap + (h + gap) * (i / cols) as f32;
            let shift = smooth(join / 0.57);
            let mut width = w;
            if training && wide && i < 3 {
                let solo = (area.width() - 4.0 * gap) / 3.0;
                x += (gap + (solo + gap) * i as f32 - x) * (1.0 - shift);
                width += (solo - w) * (1.0 - shift);
            }
            if training && !wide && i == 2 {
                x += ((area.width() - w) * 0.5 - x) * (1.0 - shift);
            }
            if !training {
                let occupied = (members.len() - (i / cols) * cols).min(cols);
                x += (cols - occupied) as f32 * (w + gap) * 0.5;
            }
            let scale = if training && i == 3 && !focused { smooth((join - 0.49) / 0.51) } else { 1.0 };
            if scale < 0.03 {
                continue;
            }
            let cell =
                if focused { area.shrink(gap) } else { Rect::from_min_size(area.min + vec2(x, y), vec2(width, h)) };
            if !cell.is_positive() {
                continue;
            }
            let r = Rect::from_center_size(cell.center(), cell.size() * scale);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let m = reading(seat);
            let class = m["ship"].as_str().or(m["last_model"].as_str());
            let event = |field: &str| if training { m[field].as_f64().unwrap_or_default() } else { 0.0 };
            let leg = event("leg");
            let arm = event("arm");
            let shield = event("shield_hit");
            let impact = event("impact");
            let alarms = alarm_labels(m);
            let alert = alarms.first().copied();
            let pulse = if reduced { 0.85 } else { (0.75 + 0.24 * (time * 9.0).cos()) as f32 };
            let rim = if alert.is_some() {
                red.gamma_multiply(pulse)
            } else if leg + arm > 0.0 {
                Color32::from_rgb(239, 158, 50)
            } else {
                cyan.gamma_multiply(0.45)
            };
            if !training && alert.is_some() && !reduced {
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            }
            let dark = ui.visuals().dark_mode;
            let surface = if dark {
                if alert.is_some() { Color32::from_rgb(27, 22, 36) } else { Color32::from_rgb(10, 26, 36) }
            } else {
                ui.visuals().faint_bg_color
            };
            plate(ui, r, 9.0_f32.min(r.width() * 0.1), rim, surface);
            for row in 1..(r.height() / 17.0) as usize {
                for col in 1..(r.width() / 17.0) as usize {
                    ui.painter().circle_filled(
                        r.min + vec2(col as f32 * 17.0, row as f32 * 17.0),
                        0.7,
                        cyan.gamma_multiply(0.13),
                    );
                }
            }
            let mut body = r.shrink2(vec2(4.0, 22.0));
            if !training && !alarms.is_empty() {
                let top = body.top();
                body.min.y += 19.0;
                let width = body.width() / alarms.len() as f32;
                for (i, key) in alarms.iter().enumerate() {
                    let center = pos2(body.left() + (i as f32 + 0.5) * width, top + 8.0);
                    let badge = Rect::from_center_size(center, vec2((width - 2.0).clamp(1.0, 110.0), 15.0));
                    let title = t(key);
                    let font = egui::TextStyle::Small.resolve(ui.style());
                    let full = ui.painter().layout_no_wrap(title.clone(), font.clone(), red);
                    let text =
                        if full.size().x + 6.0 <= badge.width() { title } else { title.chars().take(1).collect() };
                    plate(ui, badge, 3.0, rim, Color32::from_rgb(58, 19, 30));
                    ui.painter_at(badge).text(center, egui::Align2::CENTER_CENTER, text, font, red);
                }
            }
            let details = txt(seat, "alert_details");
            if !training && (focused || body.width() >= 270.0) && !details.is_empty() {
                let font = egui::TextStyle::Small.resolve(ui.style());
                let line_height = ui.text_style_height(&egui::TextStyle::Small);
                let limit = (body.height() * 0.22 / line_height) as usize;
                for line in details.lines().take(limit) {
                    let row = Rect::from_min_size(body.min, vec2(body.width(), line_height));
                    ui.painter_at(row).text(
                        row.left_center(),
                        egui::Align2::LEFT_CENTER,
                        line,
                        font.clone(),
                        ui.visuals().text_color(),
                    );
                    body.min.y += line_height;
                }
            }
            let c = body.center();
            if !body.is_positive() {
                continue;
            }
            let rad = vec2((r.width() * 0.39).min(body.height() * 0.68), 0.0);
            let rad = vec2(rad.x, rad.x * 0.36);
            if training && class.is_some() && m["front"].is_number() {
                shields(ui, c, rad, m, cyan, red);
            } else if let Some(value) = m["shields"].as_u64() {
                let rr = Rect::from_center_size(c + vec2(0.0, rad.y + 7.0), vec2(rad.x * 1.45, 3.0));
                ui.painter().rect_filled(rr, 0.0, cyan.gamma_multiply(0.18));
                ui.painter().rect_filled(
                    Rect::from_min_size(rr.min, vec2(rr.width() * value as f32 / 100.0, 3.0)),
                    0.0,
                    cyan,
                );
                label(ui, rr.center() + vec2(0.0, 9.0), &format!("{} {value}%", t("kat_unter_schild")), cyan, 11.0);
            }
            let dim = if class.is_some() {
                vec2(rad.x * 1.65, rad.x * 1.02)
            } else {
                vec2(body.width() * 0.65, body.height() * 0.94)
            };
            let damage = if arm + leg > 0.0 {
                Some(crate::desk::FleetDamage::SimulatedWounds(arm * pulse as f64, leg * pulse as f64))
            } else if !training {
                live_surface(m, class.is_none(), pulse as f64)
            } else if impact > 0.06 {
                Some(crate::desk::FleetDamage::Hull(impact))
            } else if shield > 0.06 {
                Some(crate::desk::FleetDamage::Shield((0.55 + shield).min(1.0)))
            } else {
                None
            };
            crate::desk::fleet_picture(
                ui,
                Rect::from_center_size(c, dim),
                id,
                class,
                &super::fleet::member_outfit(Some(m)),
                theme,
                damage,
            );
            let text = ui.visuals().strong_text_color();
            label(ui, pos2(c.x, r.top() + 10.0), txt(seat, "name"), text, 14.0);
            let status = if !flag(seat, "online") && (!training || m.is_null()) {
                t("hk_party_no_contact")
            } else if m["no_feed"] == true {
                t("hk_party_no_feed")
            } else if m["seat"] == "turret" {
                format!("{} · {}", t("hk_party_turret"), model_name(class.unwrap_or_default()))
            } else {
                class.map(model_name).unwrap_or_else(|| if m["seat"] == "foot" { "FPS".into() } else { "—".into() })
            };
            let at = pos2(c.x, r.bottom() - 21.0);
            if flag(m, "quantum") {
                let line = Rect::from_center_size(at, vec2(body.width(), 14.0));
                super::fleet::caption(ui, line, &format!("{} · {status}", t("hk_party_quantum")), cyan);
            } else {
                label(ui, at, &status, text, 12.0);
            }
            label(ui, pos2(c.x, r.bottom() - 8.0), txt(m, "place"), ui.visuals().text_color(), 10.0);
            if let Some(key) = alert {
                let rr = body.shrink2(vec2(body.width() * 0.06, body.height() * 0.1));
                for sx in [-1.0, 1.0] {
                    for sy in [-1.0, 1.0] {
                        let q = rr.center() + rr.size() * vec2(sx, sy) * 0.5;
                        for d in [vec2(-sx * 12.0, 0.0), vec2(0.0, -sy * 12.0)] {
                            ui.painter().line_segment([q, q + d], Stroke::new(2.0, rim));
                        }
                    }
                }
                if flag(m, "radar") || flag(m, "missile") {
                    let phase = if reduced { 0.5 } else { (time as f32 * 1.35).fract() };
                    ui.painter().add(egui::Shape::ellipse_stroke(c, rad * (1.0 + 0.12 * phase), Stroke::new(1.6, rim)));
                    if flag(m, "missile") {
                        let head = c + vec2(rad.x, -rad.y) * (1.0 - phase);
                        ui.painter().line_segment([head, head + vec2(rad.x, -rad.y) * 0.27], Stroke::new(2.4, rim));
                        ui.painter().circle_filled(head, 2.4, red);
                    }
                }
                if training {
                    let badge = Rect::from_center_size(pos2(c.x, rr.top()), vec2(82.0, 17.0));
                    plate(ui, badge, 5.0, rim, Color32::from_rgb(58, 19, 30));
                    label(ui, badge.center(), &t(key), red, 12.0);
                }
            }
            for (v, dir, y, tier, col) in [
                (arm, 1.0, -0.13, "T2", Color32::from_rgb(255, 116, 43)),
                (leg, -1.0, 0.23, "T3", Color32::from_rgb(239, 176, 43)),
            ] {
                if v <= 0.01 {
                    continue;
                }
                let start = c + vec2(dir * dim.y * 0.12, y * dim.y);
                let end = c + vec2(dir * (r.width() * 0.32).min(dim.y * 0.37), y * dim.y);
                ui.painter().line_segment([start, end], Stroke::new(1.2, col));
                ui.painter().circle_filled(start, 2.4, col);
                let tag = Rect::from_center_size(end, vec2(25.0, 16.0));
                plate(ui, tag, 3.0, col, ui.visuals().panel_fill);
                label(ui, end, tier, col, 11.0);
            }
            let response = ui.interact(r, ui.scope_id().with(id), egui::Sense::click());
            let response = if !training && !details.is_empty() { response.on_hover_text(details) } else { response };
            if response.clicked() {
                Self::toggle_patrol_focus(&mut self.patrol_focus, id);
                if !training {
                    self.fleet_ship = id.into();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_live_events_include_neutral_impact_even_with_a_missile_and_injury() {
        let m = json!({"hit":true,"radar":true,"missile":true,"injured":true});
        assert_eq!(alarm_labels(&m), ["hk_patrol_missile", "hk_patrol_lock", "hk_patrol_hit", "hk_party_injured"]);
        assert!(matches!(live_surface(&m, false, 0.8), Some(crate::desk::FleetDamage::Impact(_))));
        assert!(matches!(live_surface(&m, true, 0.8), Some(crate::desk::FleetDamage::Impact(_))));
    }
}
