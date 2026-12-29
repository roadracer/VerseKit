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

pub(super) fn sky(p: &egui::Painter, rect: egui::Rect) {
    p.rect_filled(rect, 6., Color32::from_rgb(6, 13, 25));
    // Fixed decorative background, independent of navigation and hit testing.
    for i in 1..=340 {
        let x = (i * 197 % 347) as f32 / 347.;
        let y = (i * i * 31 % 353) as f32 / 353.;
        let pt = rect.min + rect.size() * vec2(x, y);
        p.circle_filled(pt, if i % 11 == 0 { 1.1 } else { 0.7 }, Color32::from_rgb(46, 68, 91));
    }
}

pub(super) fn sun(p: &egui::Painter, c: egui::Pos2, r: f32, tint: Color32) {
    for k in (1..=12).rev() {
        p.circle_filled(c, r * (1. + k as f32 * 0.43), tint.gamma_multiply(0.055));
    }
    p.circle_filled(c, r, tint);
    p.circle_filled(c, r * 0.62, Color32::from_rgb(255, 249, 221));
}

// Shaded orthographic disk. This represents illumination, never a terrain map.
pub(super) fn disk(p: &egui::Painter, c: egui::Pos2, r: f32, tint: Color32) {
    let mut mesh = egui::Mesh::default();
    let steps = if r < 40. { 8 } else { 24 };
    let slices = steps * 3;
    for ring in 0..=steps {
        let (rho, z) = (std::f32::consts::FRAC_PI_2 * ring as f32 / steps as f32).sin_cos();
        for j in 0..slices {
            let (y, x) = (std::f32::consts::TAU * j as f32 / slices as f32).sin_cos();
            let normal = vec2(x, y) * rho;
            let light = (0.56 * z - 0.64 * normal.x - 0.52 * normal.y).max(0.);
            let shade = 0.1 + 0.76 * light + 0.27 * (1. - z).powi(4);
            let channel = |v: u8, base: f32| (base + v as f32 * shade) as u8;
            mesh.colored_vertex(
                c + normal * r,
                Color32::from_rgb(channel(tint.r(), 3.), channel(tint.g(), 9.), channel(tint.b(), 22.)),
            );
            if ring > 0 {
                let a = ring * slices + j;
                let b = ring * slices + (j + 1) % slices;
                mesh.add_triangle(a, b, a - slices);
                mesh.add_triangle(b, b - slices, a - slices);
            }
        }
    }
    p.add(mesh);
}

pub(super) fn camera_input(ui: &Ui, response: &egui::Response) -> (Vec2, f32, Option<Vec2>) {
    let rect = response.rect;
    if let Some(touch) = ui.input(|i| i.multi_touch()).filter(|t| rect.contains(t.start_pos)) {
        let scale = touch.zoom_delta.clamp(0.1, 10.);
        return (
            touch.center_pos - rect.center() - touch.translation_delta,
            scale.ln() * 250.,
            Some(touch.translation_delta),
        );
    }
    let keyboard = response.has_focus() || ui.memory(|m| m.focused().is_none());
    if keyboard && ui.is_enabled() {
        let zoom = ui.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                0.
            } else if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                90.
            } else if i.key_pressed(egui::Key::Minus) {
                -90.
            } else {
                0.
            }
        });
        if zoom != 0. {
            return (Vec2::ZERO, zoom, None);
        }
    }
    if let Some(cursor) = ui.input(|i| i.pointer.hover_pos())
        && ui.rect_contains_pointer(rect)
    {
        let scroll = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
        return (cursor - rect.center(), scroll, None);
    }
    (Vec2::ZERO, 0., None)
}

pub(super) fn focus_outline(ui: &Ui, response: &egui::Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, 0., ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
}

impl Atlas {
    pub(super) fn overview(&mut self, ui: &mut Ui, size: Vec2, now: f64, player: Option<usize>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::focusable_noninteractive());
        let (anchor, scroll, pan) = camera_input(ui, &response);
        if scroll != 0. || pan.is_some() {
            let old = self.overview_zoom;
            self.overview_zoom = (old * (scroll * 0.004).exp()).clamp(1., 4.);
            let limit = size * ((self.overview_zoom - 1.) * 0.5);
            self.overview_pan =
                (anchor + (self.overview_pan - anchor) * (self.overview_zoom / old) + pan.unwrap_or_default())
                    .clamp(-limit, limit);
        }
        let p = ui.painter_at(rect);
        sky(&p, rect);
        focus_outline(ui, &response);
        let systems: Vec<_> = self.systems.iter().cloned().collect();
        let wide = size.x > 420.;
        let step = (if wide { size.x } else { size.y - 32. }) / systems.len().max(1) as f32;
        let radius = (step * 0.36).min(size.min_elem() * 0.22) * self.overview_zoom;
        let mut previous: Vec<(egui::Pos2, &str)> = vec![];
        for (index, system) in systems.iter().enumerate() {
            let offset = (index as f32 + 0.5) * step;
            let c = rect.min
                + if wide {
                    vec2(offset, size.y * if index % 2 == 0 { 0.55 } else { 0.34 })
                } else {
                    vec2(size.x * 0.5, offset + 24.)
                };
            let c = rect.center() + (c - rect.center()) * self.overview_zoom + self.overview_pan;
            let response = ui.interact(
                egui::Rect::from_center_size(c, vec2(radius * 2., radius * 1.6)).intersect(rect),
                ui.scope_id().with(system),
                Sense::click(),
            );
            let tint = match system.as_str() {
                "nyx" => Color32::from_rgb(160, 172, 255),
                "pyro" => Color32::from_rgb(255, 144, 82),
                _ => Color32::from_rgb(255, 221, 153),
            };
            let objects: Vec<_> = self.objects.iter().filter(|o| &o.system == system).collect();
            let span = objects.iter().map(|o| distance([0.; 3], o.pos)).fold(1., f64::max);
            for &(prev, from) in &previous {
                if self.gate(from, system).is_some() && self.gate(system, from).is_some() {
                    let inset = (c - prev).normalized() * radius * 0.69;
                    p.extend(egui::Shape::dashed_line(
                        &[prev + inset, c - inset],
                        (1.5, Color32::from_rgb(215, 166, 91)),
                        7.,
                        5.,
                    ));
                }
            }
            previous.push((c, system.as_str()));
            let hot = response.hovered();
            for n in 1..=3 {
                p.add(egui::epaint::EllipseShape::stroke(
                    c,
                    vec2(1., 0.52) * radius * n as f32 / 3.,
                    (1., tint.gamma_multiply(if hot { 0.78 } else { 0.32 })),
                ));
            }
            for o in &objects {
                let pos = c + vec2((o.pos[0] / span) as f32, (-o.pos[1] / span) as f32 * 0.52) * radius;
                p.circle_filled(pos, if o.kind == "Planet" { 3.5 } else { 1.4 }, tint);
            }
            sun(&p, c, radius * if hot { 0.15 } else { 0.11 }, tint);
            let color = if player.is_some_and(|i| &self.objects[i].system == system) {
                Color32::LIGHT_GREEN
            } else {
                Color32::WHITE
            };
            p.text(
                c + vec2(0., radius * 0.54),
                Align2::CENTER_TOP,
                system.to_uppercase(),
                TextStyle::Heading.resolve(ui.style()),
                color,
            );
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.navigate(Some(system.clone()), None, now);
            }
        }
    }
}

// Schematic orbital habitat. Project the hub, spokes and segmented pressure
// ring in the camera frame, behind labels and the actual navigation marker.
pub(super) fn habitat(p: &egui::Painter, c: egui::Pos2, cam: &Camera, size: f32) {
    let (a, b) = (cam.pitch as f32 + 0.6).sin_cos();
    let (s, t) = (cam.yaw as f32).sin_cos();
    let project = |x: f32, y: f32, z: f32| {
        let v = x * s + y * t;
        (c + vec2(x * t - y * s, -v * b - z * a) * size, z * b - v * a)
    };
    let mut faces = Vec::with_capacity(200);
    let mut panel = |corners: [(egui::Pos2, f32); 4], color| {
        let depth = corners.iter().map(|q| q.1).sum::<f32>();
        faces.push((depth, corners.map(|q| q.0), color));
    };
    for i in 0..48 {
        let edge = |j: f32, r: f32, h: f32| {
            let (y, x) = ((i as f32 + j) * std::f32::consts::TAU / 48.).sin_cos();
            project(x * r, y * r, h)
        };
        let plate = if i % 6 == 0 { Color32::from_rgb(212, 137, 68) } else { Color32::from_rgb(147, 175, 190) };
        for (r, z, next, top, tint) in [
            (0.77, -0.10, 0.77, 0.10, 0.44),
            (0.77, 0.10, 1., 0.10, 1.),
            (1., 0.10, 1., -0.10, 0.64),
            (1., -0.10, 0.77, -0.10, 0.36),
            (0.22, -0.48, 0.22, 0.48, 0.79),
            (0.22, 0.48, 0., 0.48, 1.),
            (0.22, -0.48, 0., -0.48, 0.5),
        ] {
            panel(
                [edge(0., r, z), edge(1., r, z), edge(1., next, top), edge(0., next, top)],
                plate.gamma_multiply(tint),
            );
        }
        if i % 8 == 0 {
            panel([edge(-1., 0.2, 0.), edge(1., 0.2, 0.), edge(0.35, 0.8, 0.), edge(-0.35, 0.8, 0.)], plate);
        }
        panel(
            [edge(0.15, 1.01, 0.05), edge(0.85, 1.01, 0.05), edge(0.85, 1.01, 0.), edge(0.15, 1.01, 0.)],
            Color32::from_rgb(120, 232, 255),
        );
    }
    faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (_, corners, color) in faces {
        p.add(egui::Shape::convex_polygon(corners.to_vec(), color, (0.6, Color32::from_rgb(18, 36, 55))));
    }
}
