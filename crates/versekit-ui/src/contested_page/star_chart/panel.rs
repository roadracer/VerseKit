// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 Xharig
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
use egui::{Painter, Pos2, RichText, Role, Shape, Stroke, WidgetInfo};
const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
pub(super) const CYAN: Color32 = Color32::from_rgb(99, 221, 239);
pub(super) const INK: Color32 = Color32::from_rgb(227, 247, 255);
pub(super) const SOFT: Color32 = Color32::from_rgb(154, 183, 197);
pub(super) const AMBER: Color32 = Color32::from_rgb(255, 195, 108);

pub(super) fn controls(ui: &mut Ui) {
    ui.spacing_mut().interact_size.y = 44.;
    ui.spacing_mut().button_padding = vec2(10., 6.);
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = rgb(21, 67, 85);
    visuals.selection.stroke = Stroke::new(1., CYAN);
    let widgets = &mut visuals.widgets;
    for (state, hot) in [(&mut widgets.inactive, false), (&mut widgets.hovered, true), (&mut widgets.active, true)] {
        state.weak_bg_fill = if hot { rgb(21, 67, 85) } else { rgb(16, 38, 51) };
        state.bg_fill = state.weak_bg_fill;
        state.bg_stroke = Stroke::new(1., if hot { CYAN } else { rgb(50, 100, 119) });
        state.fg_stroke.color = if hot { CYAN } else { INK };
        state.corner_radius = egui::CornerRadius::same(2);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Start,
    Finish,
    Focus,
    Pin,
    Stop,
    Avoid,
    Reverse,
    Clear,
}

pub(super) fn search_icon(p: &Painter, c: Pos2) {
    icon(p, c, Key::Focus);
}

fn icon(p: &Painter, c: Pos2, key: Key) {
    let stroke = Stroke::new(1.7, CYAN);
    let at = |x, y| c + vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    match key {
        Key::Start => line(&[(-6., 9.), (-6., -9.), (7., -6.), (3., -2.), (7., 2.), (-6., 0.)]),
        Key::Finish => {
            p.circle_stroke(c, 7.5, stroke);
            for v in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                p.line_segment([c + v * 5., c + v * 11.], stroke);
            }
            p.circle_filled(c, 1.5, CYAN);
        }
        Key::Focus => {
            p.circle_stroke(at(-2., -2.), 6., stroke);
            line(&[(2., 2.), (9., 9.)]);
            line(&[(-5., -2.), (1., -2.)]);
            line(&[(-2., -5.), (-2., 1.)]);
        }
        Key::Pin => line(&[(-6., -9.), (6., -9.), (6., 9.), (0., 4.), (-6., 9.), (-6., -9.)]),
        Key::Stop => {
            line(&[(-8., 0.), (8., 0.)]);
            line(&[(0., -8.), (0., 8.)]);
        }
        Key::Avoid => {
            line(&[(0., -9.), (10., 8.), (-10., 8.), (0., -9.)]);
            line(&[(0., -3.), (0., 2.)]);
            p.circle_filled(at(0., 5.), 1., CYAN);
        }
        _ => {}
    }
}

fn key_button(ui: &mut Ui, key: Key, label: String, active: bool, width: f32) -> bool {
    let clear = key == Key::Clear;
    let small = key == Key::Reverse;
    let inset = if clear || small { 0. } else { 31. };
    let font = if small { TextStyle::Body } else { TextStyle::Heading }.resolve(ui.style());
    let text = ui.painter().layout(label.clone(), font, if clear { AMBER } else { INK }, (width - inset - 16.).max(1.));
    let height = (text.size().y + 16.).max(if small { 44. } else { 52. });
    let (r, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, &label));
    let hot = response.hovered() || response.has_focus();
    let p = ui.painter();
    let fill = if clear {
        rgb(35, 30, 26)
    } else if active || hot {
        rgb(21, 67, 85)
    } else {
        rgb(16, 38, 51)
    };
    let edge = if clear {
        AMBER
    } else if active || hot {
        CYAN
    } else {
        rgb(50, 100, 119)
    };
    let x = vec2(10., 0.);
    let y = vec2(0., 10.);
    p.add(Shape::convex_polygon(
        vec![
            r.left_top() + x,
            r.right_top(),
            r.right_bottom() - y,
            r.right_bottom() - x,
            r.left_bottom(),
            r.left_top() + y,
        ],
        fill,
        Stroke::new(if hot { 2. } else { 1. }, edge),
    ));
    let tick = r.left_bottom() + vec2(8., -1.);
    p.line_segment(
        [tick, tick + vec2(width * if active { 0.85 } else { 0.25 }, 0.)],
        (3., if active || clear { edge } else { rgb(75, 152, 172) }),
    );
    let origin = r.center() - vec2((text.size().x + inset) * 0.5, 0.)
        + vec2(0., if response.is_pointer_button_down_on() { 1. } else { 0. });
    if inset > 0. {
        icon(p, origin + vec2(11., 0.), key);
    }
    p.galley(origin + vec2(inset, -text.size().y * 0.5), text, INK);
    response.clicked()
}

fn step(ui: &mut Ui, n: usize, title: String, detail: String, active: bool) -> bool {
    let width = ui.available_width();
    let font = TextStyle::Heading.resolve(ui.style());
    let gutter = (font.size * 2.7).max(46.);
    let wrap = (width - gutter - 30.).max(1.);
    let main = ui.painter().layout(title.clone(), font, if active { CYAN } else { INK }, wrap);
    let sub = ui.painter().layout(detail.clone(), TextStyle::Body.resolve(ui.style()), SOFT, wrap);
    let h = main.size().y + sub.size().y + 3.;
    let (r, response) = ui.allocate_exact_size(vec2(width, (h + 18.).max(67.)), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, format!("{n} {title} {detail}")));
    let p = ui.painter();
    let hot = active || response.hovered() || response.has_focus();
    p.rect_filled(r, 0., if hot { rgb(18, 53, 68) } else { rgb(11, 28, 40) });
    p.line_segment([r.left_top(), r.left_bottom()], (3., if hot { CYAN } else { rgb(49, 81, 93) }));
    let center = r.left_center() + vec2(gutter * 0.48, 0.);
    if n == 0 {
        icon(p, center, Key::Start);
    } else {
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{n:02}"),
            TextStyle::Monospace.resolve(ui.style()),
            if active { CYAN } else { SOFT },
        );
    }
    let pos = r.left_center() + vec2(gutter, -h * 0.5);
    p.galley(pos + vec2(0., main.size().y + 3.), sub, SOFT);
    p.galley(pos, main, INK);
    let end = r.right_center() - vec2(14., 0.);
    p.add(Shape::line(
        vec![end - vec2(4., 4.), end, end + vec2(-4., 4.)],
        Stroke::new(if active { 3. } else { 1. }, CYAN),
    ));
    response.clicked()
}

pub(super) fn endpoint_menu(response: &egui::Response, name: &str) -> Option<bool> {
    let mut choice = None;
    response.context_menu(|ui| {
        ui.strong(name);
        for (start, label) in [(true, "s_atlas_start"), (false, "s_atlas_finish")] {
            if ui.add_sized([144., 44.], egui::Button::new(t(label))).clicked() {
                choice = Some(start);
                ui.close();
            }
        }
    });
    choice
}

impl Atlas {
    pub(super) fn endpoint(&mut self, i: usize, start: bool) {
        self.route = true;
        if start {
            self.start = Some(i);
            self.manual = true;
        } else {
            self.finish = Some(i);
        }
    }

    pub(super) fn target_panel(&mut self, ui: &mut Ui, i: usize, now: f64) {
        let o = &self.objects[i];
        ui.horizontal_wrapped(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(6., 16.), Sense::hover());
            ui.painter().rect_filled(mark, 0., CYAN);
            ui.colored_label(
                CYAN,
                RichText::new(t("s_atlas_selected").to_uppercase()).strong().extra_letter_spacing(1.),
            );
            let system_width = ui
                .painter()
                .layout_no_wrap(o.system.to_uppercase(), TextStyle::Body.resolve(ui.style()), SOFT)
                .size()
                .x;
            ui.add_space((ui.available_size_before_wrap().x - system_width - 2.).max(0.));
            ui.colored_label(SOFT, o.system.to_uppercase());
        });
        ui.separator();
        let size = TextStyle::Heading.resolve(ui.style()).size * 1.9;
        let focus = ui
            .add(egui::Button::new(RichText::new(&o.name).size(size).color(INK).strong()).frame(false).wrap())
            .clicked();
        let mut kind = match o.kind.as_str() {
            "Planet" => t("s_atlas_planet"),
            "Manmade" => t("s_atlas_station"),
            "Snapshot" => t("s_atlas_snapshot"),
            "Moon" => t("s_atlas_moon"),
            _ => o.kind.clone(),
        };
        let radius = flight::dimensions(o).0;
        if flight::display_radius(o) != radius {
            ui.small(t("s_atlas_unscaled"));
        } else if radius > 0. {
            kind.push_str(&format!("   ·   {}", tf("s_atlas_radius", &[("0", (radius / 1000.).into())])));
        }
        ui.colored_label(SOFT, kind);
        if o.kind == "Clinic" {
            ui.small(t("s_atlas_service_note"));
        }
        if o.children.is_empty() && matches!(o.kind.as_str(), "Planet" | "Moon") {
            ui.small(t("s_atlas_no_sites"));
        }
        if let Some(j) = o.parent
            && ui.button(&self.objects[j].name).clicked()
        {
            self.choose(j, true, now);
        }
        if focus {
            self.choose(i, true, now);
        }
        ui.add_space(8.);
        let pin = self.pins.contains(&i);
        let buttons = [
            (Key::Start, "s_atlas_start", self.start == Some(i)),
            (Key::Finish, "s_atlas_finish", self.finish == Some(i)),
            (Key::Focus, "s_atlas_focus", false),
            (Key::Pin, if pin { "s_atlas_unpin" } else { "s_atlas_pin" }, pin),
            (Key::Stop, "s_atlas_stop", self.stops.contains(&i)),
            (Key::Avoid, "s_atlas_avoid", self.avoid.contains(&i)),
        ];
        let width = ui.available_width();
        let cols = if width >= TextStyle::Heading.resolve(ui.style()).size * 16. { 2 } else { 1 };
        let w = (width - (cols - 1) as f32 * ui.spacing().item_spacing.x) / cols as f32;
        for row in buttons.chunks(cols) {
            ui.horizontal_top(|ui| {
                for &(key, label, active) in row {
                    if key_button(ui, key, t(label), active, w) {
                        match key {
                            Key::Start | Key::Finish => self.endpoint(i, key == Key::Start),
                            Key::Focus => self.choose(i, true, now),
                            Key::Pin => {
                                if !self.pins.remove(&i) {
                                    self.pins.insert(i);
                                }
                            }
                            Key::Stop => {
                                self.stops.push(i);
                                self.route = true;
                            }
                            Key::Avoid => {
                                if !self.avoid.remove(&i) {
                                    self.avoid.insert(i);
                                }
                            }
                            _ => unreachable!(),
                        }
                    }
                }
            });
        }
    }

    pub(super) fn route_panel(&mut self, ui: &mut Ui, now: f64) {
        ui.separator();
        if self.manual {
            if ui.button(t("s_atlas_restore_auto")).clicked() {
                self.manual = false;
                self.start = self.position;
            }
        } else if self.position.is_some() {
            ui.colored_label(CYAN, t("s_atlas_auto_origin"));
        }
        self.mission_controls(ui, now);
        let path = self.planned();
        self.sync_preview(&path);
        let count = path.len().saturating_sub(1);
        let width = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.heading(t("s_atlas_route").to_uppercase());
            if count > 0 {
                ui.heading(RichText::new(format!("{:02}/{count:02}", self.leg + 1)).color(CYAN));
            }
            if self.start.is_some() && self.finish.is_some() {
                if ui.available_size_before_wrap().x >= 145. {
                    ui.add_space(ui.available_size_before_wrap().x - 145.);
                }
                if key_button(ui, Key::Reverse, t("s_atlas_reverse"), false, 145_f32.min(width)) {
                    self.manual = true;
                    std::mem::swap(&mut self.start, &mut self.finish);
                    self.stops.reverse();
                }
            }
        });
        let path = self.planned();
        self.sync_preview(&path);
        if !self.plan.chain.is_empty() {
            ui.heading(&self.plan.chain);
        }
        let mut steps = Vec::new();
        let mut total = 0.;
        let mut warnings = Vec::new();
        for (index, pair) in path.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let (from, to) = (&self.objects[a], &self.objects[b]);
            let mut title = to.name.clone();
            if to.kind == "OM"
                && let Some(parent) = to.parent
                && !title.contains(&self.objects[parent].name)
            {
                title = format!("{} · {title}", self.objects[parent].name);
            }
            let detail = if from.system == to.system {
                let km = distance(from.pos, to.pos) / 1000.;
                total += km;
                if let Some(k) = self.plan.blocks[index] {
                    warnings.push(format!(
                        "{} {} · {} · {}",
                        t("s_atlas_leg"),
                        index + 1,
                        t(if self.is_centre(k) && (k == a || k == b) { "s_atlas_centre" } else { "s_atlas_blocked" }),
                        self.objects[k].name
                    ));
                }
                if to.kind == "JumpPoint"
                    && let Some(&exit) = path.get(index + 2)
                    && self.objects[exit].system != to.system
                {
                    title = format!("{} → {}", from.system.to_uppercase(), self.objects[exit].system.to_uppercase());
                }
                let length = if km >= 100000. {
                    tf("s_atlas_gm", &[("0", (km / 1e6).into())])
                } else {
                    tf("s_atlas_km", &[("0", km.into())])
                };
                if to.kind == "JumpPoint" { format!("{length} · {}", to.name) } else { length }
            } else {
                title = format!("{} · {}", t("s_atlas_jump"), to.system.to_uppercase());
                format!("{} → {}", from.name, to.name)
            };
            steps.push((b, title, detail));
        }
        if path.len() > 1 {
            self.fuel_panel(ui);
        }
        if !self.plan.excluded.is_empty() {
            warnings.push(format!("{} {}", t("s_atlas_excluded"), self.plan.excluded));
        }
        if path.iter().any(|&i| self.objects[i].system == "nyx") {
            warnings.push(t("s_atlas_unknown"));
        }
        if !warnings.is_empty() {
            let warning = egui::Frame::NONE
                .fill(rgb(43, 36, 23))
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.colored_label(AMBER, warnings.join("\n"));
                })
                .response
                .rect;
            ui.painter().line_segment([warning.left_top(), warning.left_bottom()], (3., AMBER));
        }
        if let Some(i) = self.start
            && step(ui, 0, self.objects[i].name.clone(), t("s_atlas_depart"), false)
        {
            self.choose(i, true, now);
        }
        if let Some(&first) = path.first()
            && Some(first) != self.start
            && ui.button(&self.objects[first].name).clicked()
        {
            self.choose(first, true, now);
        }
        for (index, (b, title, detail)) in steps.into_iter().enumerate() {
            if step(ui, index + 1, title, detail, self.leg == index) {
                self.leg = index;
                self.choose(b, true, now);
            }
        }
        if let Some(i) = self.finish
            && path.last().copied() != Some(i)
            && ui.button(format!("{} · {}", t("s_atlas_finish"), self.objects[i].name)).clicked()
        {
            self.choose(i, true, now);
        }
        self.route_preview(ui, now, &path);
        ui.collapsing(t("s_atlas_settings"), |ui| {
            if self.plan.qt_gm.is_some() {
                ui.label(t("s_atlas_range"));
                ui.add(egui::TextEdit::singleline(&mut self.range_gm).desired_width(100.).char_limit(12));
            }
            if total > 0. && self.plan.blocks.iter().all(Option::is_none) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("s_atlas_speed"));
                    ui.add(egui::DragValue::new(&mut self.speed).range(1.0..=300000.0).speed(500.).suffix(" km/s"));
                });
                let seconds = (total / self.speed).ceil() as u64;
                let duration = format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
                ui.strong(tf("s_atlas_total", &[("0", total.into()), ("1", duration.into())]));
                ui.small(t("s_atlas_eta"));
            }
            ui.small(t("s_atlas_direct"));
            if self.uses_auto_om(&path) {
                ui.small(t("s_atlas_auto_om"));
            }
        });
        if key_button(ui, Key::Clear, t("s_atlas_clear"), false, width) {
            self.stops.clear();
            self.manual = false;
            self.start = None;
            self.finish = None;
        }
    }

    fn fuel_panel(&self, ui: &mut Ui) {
        ui.separator();
        let manual = self.plan.qt_gm.is_some() && !self.range_gm.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.heading(t("s_atlas_fuel").to_uppercase());
            if !manual && let Some(ship) = &self.ship {
                let words = ship.split_once('_').map_or(ship.as_str(), |(_, model)| model);
                let model = words
                    .split('_')
                    .map(|word| {
                        let mut chars = word.chars();
                        chars.next().map(|c| format!("{}{}", c.to_uppercase(), chars.as_str())).unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                ui.colored_label(SOFT, model).on_hover_text(ship);
            }
        });
        let fuel = self.fuel();
        let percent = if manual { self.manual_percent() } else { fuel.map(|(_, percent)| percent) };
        if let Some(percent) = percent {
            let tint = if percent > 100. { Color32::LIGHT_RED } else { CYAN };
            ui.horizontal_wrapped(|ui| {
                if !manual && let Some((amount, _)) = fuel {
                    let size = TextStyle::Heading.resolve(ui.style()).size * 1.35;
                    let value =
                        tf(if amount < 0.01 { "s_atlas_scu_small" } else { "s_atlas_scu" }, &[("0", amount.into())]);
                    ui.heading(RichText::new(value).monospace().size(size).color(tint)).on_hover_text(tf(
                        "s_atlas_qt_fuel",
                        &[
                            ("0", amount.into()),
                            ("1", percent.into()),
                            ("2", self.ship.as_deref().unwrap_or_default().into()),
                        ],
                    ));
                }
                ui.heading(RichText::new(tf("s_atlas_tank", &[("0", percent.into())])).color(tint));
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.), Sense::hover());
            let segments = (r.width() / 13.).floor().max(1.) as usize;
            let dx = r.width() / segments as f32;
            for i in 0..segments {
                let a = r.left_top() + vec2(dx * i as f32 + 3., 0.);
                let b = r.left_bottom() + vec2(dx * i as f32, 0.);
                let w = vec2(dx - 4., 0.);
                ui.painter().add(Shape::convex_polygon(
                    vec![a, a + w, b + w, b],
                    if (i as f64) < (segments as f64 * percent / 100.).round() { tint } else { rgb(36, 69, 84) },
                    Stroke::NONE,
                ));
            }
            ui.colored_label(SOFT, t(if manual { "s_atlas_manual" } else { "s_atlas_stock" }));
        } else {
            ui.colored_label(
                if manual { AMBER } else { SOFT },
                t(if manual {
                    "s_atlas_bad_range"
                } else if self.plan.qt_gm.is_none() {
                    "s_atlas_qt_unknown"
                } else if self.ship.is_none() {
                    "s_atlas_no_ship"
                } else if self.pending.is_some() {
                    "s_atlas_qt_loading"
                } else {
                    "s_atlas_no_drive"
                }),
            );
        }
        if let Some(gm) = self.plan.qt_gm {
            ui.colored_label(SOFT, tf("s_atlas_qt_distance", &[("0", gm.into())]));
        }
    }
}
