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

//! The figure of a large biometrics card: a suited pilot as a projection over a round base, drawn from outlines of its
//! own with light edges, a faint body and fine lines across. A hurt part glows in the colour of the bed it needs and
//! carries a small tag beside it. Below it the trace of the pulse, worked out from the beats per minute alone.

use egui::{Color32, Mesh, Pos2, Rect, Stroke, Ui, vec2};
use versekit_core::telemetry::biometrics::Body;
use versekit_core::theme::Scheme;

use super::{GRID, Piece, SEVERE, tier_tone};
use crate::color;
use crate::projection;
use crate::telemetry_board::tone_colour;

/// One row of an outline on the grid: how far down it is, its left and its right end.
type Row = (f32, f32, f32);

const HEAD: &[Row] = &[
    (4.0, 46.0, 54.0),
    (6.0, 42.0, 58.0),
    (10.0, 39.0, 61.0),
    (18.0, 37.5, 62.5),
    (26.0, 39.0, 61.0),
    (31.0, 42.0, 58.0),
    (35.0, 44.0, 56.0),
];
const TORSO: &[Row] = &[
    (35.0, 41.0, 59.0),
    (39.0, 38.0, 62.0),
    (42.0, 31.5, 68.5),
    (47.0, 29.5, 70.5),
    (56.0, 30.5, 69.5),
    (66.0, 33.0, 67.0),
    (78.0, 35.5, 64.5),
    (88.0, 35.5, 64.5),
    (96.0, 34.0, 66.0),
    (104.0, 33.5, 66.5),
    (109.0, 37.0, 63.0),
];
/// The arm and the leg on the left of the screen; the other side is their mirror.
const ARM: &[Row] = &[
    (42.0, 24.0, 29.0),
    (45.0, 20.0, 28.8),
    (52.0, 17.5, 29.0),
    (60.0, 18.0, 28.5),
    (63.0, 19.0, 27.5),
    (74.0, 18.0, 26.8),
    (80.0, 16.0, 26.3),
    (90.0, 14.8, 25.5),
    (102.0, 15.5, 23.8),
    (106.0, 14.0, 24.0),
    (115.0, 14.0, 23.0),
    (121.0, 16.5, 21.0),
];
const LEG: &[Row] = &[
    (110.0, 34.0, 48.8),
    (120.0, 32.5, 48.8),
    (134.0, 33.2, 48.0),
    (146.0, 34.8, 47.2),
    (150.0, 33.4, 47.8),
    (160.0, 33.8, 47.4),
    (164.0, 34.8, 46.6),
    (174.0, 33.8, 46.6),
    (188.0, 35.2, 45.8),
    (193.0, 34.0, 46.6),
    (204.0, 33.4, 46.8),
    (212.0, 30.0, 47.0),
    (214.0, 30.5, 46.8),
];
/// The seams of the suit, on the left of the screen; the other side is their mirror.
const SEAMS: [(Piece, &[(f32, f32)]); 9] = [
    (Piece::Torso, &[(34.0, 47.0), (47.5, 50.0), (47.5, 66.0), (37.0, 63.0), (34.0, 47.0)]),
    (Piece::Torso, &[(39.5, 70.0), (47.5, 73.0), (47.5, 86.0)]),
    (Piece::Torso, &[(35.5, 90.0), (50.0, 91.5)]),
    (Piece::Torso, &[(34.2, 97.0), (50.0, 98.5)]),
    (Piece::RightArm, &[(18.0, 60.0), (23.0, 62.5), (28.5, 60.0)]),
    (Piece::RightArm, &[(15.2, 101.0), (24.0, 103.0)]),
    (Piece::RightLeg, &[(33.4, 150.0), (40.5, 146.0), (47.8, 150.0), (46.5, 161.0), (40.5, 165.0), (34.0, 161.0)]),
    (Piece::RightLeg, &[(35.0, 122.0), (40.0, 143.0)]),
    (Piece::RightLeg, &[(34.0, 193.0), (46.6, 193.0)]),
];
const VISOR: [(f32, f32); 8] =
    [(42.0, 13.0), (50.0, 11.5), (58.0, 13.0), (60.5, 18.5), (57.0, 25.0), (50.0, 27.5), (43.0, 25.0), (39.5, 18.5)];

/// The round base the figure stands on.
const BASE: (f32, f32) = (50.0, 211.0);
/// How many steps a piece is shaded in, across.
const ACROSS: usize = 12;

fn outline(piece: Piece) -> (&'static [Row], bool) {
    match piece {
        Piece::Head => (HEAD, false),
        Piece::Torso => (TORSO, false),
        Piece::RightArm => (ARM, false),
        Piece::LeftArm => (ARM, true),
        Piece::RightLeg => (LEG, false),
        Piece::LeftLeg => (LEG, true),
    }
}

/// Where the tag of a hurt piece stands, and the point of the piece it belongs to.
fn tag_at(piece: Piece) -> ((f32, f32), (f32, f32)) {
    match piece {
        Piece::Head => ((82.0, 12.0), (61.0, 16.0)),
        Piece::Torso => ((2.0, 50.0), (34.0, 58.0)),
        Piece::RightArm => ((-2.0, 88.0), (16.0, 88.0)),
        Piece::LeftArm => ((102.0, 74.0), (81.0, 74.0)),
        Piece::RightLeg => ((14.0, 160.0), (34.0, 156.0)),
        Piece::LeftLeg => ((86.0, 160.0), (66.0, 156.0)),
    }
}

/// The ends of an outline at `y`, eased between its rows so the figure has no corners.
fn ends(rows: &[Row], y: f32) -> (f32, f32) {
    let at = rows.partition_point(|row| row.0 <= y).clamp(1, rows.len() - 1);
    let (a, b) = (rows[at - 1], rows[at]);
    let share = ((y - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let eased = share * share * (3.0 - 2.0 * share);
    (a.1 + (b.1 - a.1) * eased, a.2 + (b.2 - a.2) * eased)
}

/// The colour of the bed a hurt piece needs.
fn tone_of(scheme: &Scheme, piece: Piece, body: &Body) -> Option<Color32> {
    piece.tier(body).map(|tier| color(tone_colour(scheme, tier_tone(tier))))
}

/// The round base, its circles `flat` times as high as wide.
fn base(
    painter: &egui::Painter,
    at: &dyn Fn((f32, f32)) -> Pos2,
    scale: f32,
    flat: f32,
    ground: Color32,
    tint: Color32,
) {
    for (radius, wide, light) in [(44.0, 1.0, 0.3), (36.0, 1.8, 0.75), (25.0, 1.0, 0.4)] {
        painter.add(egui::Shape::Ellipse(egui::epaint::EllipseShape {
            center: at(BASE),
            radius: vec2(radius, radius * flat) * scale,
            fill: tint.gamma_multiply(0.05),
            stroke: Stroke::new(wide, ground.lerp_to_gamma(tint, light)),
            angle: 0.0,
        }));
    }
}

/// The tags over everything: the tier of the bed beside each hurt piece, filled where the injury is severe, with a
/// line to its point of `points`. A figure `turned` around has them on the other side.
fn tags(
    ui: &Ui,
    scheme: &Scheme,
    rect: Rect,
    body: &Body,
    at: &dyn Fn((f32, f32)) -> Pos2,
    points: [Pos2; Piece::ALL.len()],
    turned: bool,
) {
    let ground = color(scheme.surface);
    let font = egui::TextStyle::Small.resolve(ui.style());
    for (piece, target) in Piece::ALL.into_iter().zip(points) {
        let (Some(tier), Some(tone)) = (piece.tier(body), tone_of(scheme, piece, body)) else { continue };
        let (x, y) = tag_at(piece).0;
        let severe = tier <= SEVERE;
        let ink = if severe { ground } else { tone };
        let text = ui.painter().layout_no_wrap(format!("T{tier}"), font.clone(), ink);
        let size = text.size() + vec2(8.0, 2.0);
        let mut center = at((if turned { GRID.0 - x } else { x }, y));
        center.x = center.x.clamp(rect.left() + size.x / 2.0, (rect.right() - size.x / 2.0).max(rect.left()));
        let frame = Rect::from_center_size(center, size);
        let from = egui::pos2(if target.x > center.x { frame.right() } else { frame.left() }, center.y);
        ui.painter().line_segment([from, target], Stroke::new(1.0, tone));
        ui.painter().circle_filled(target, 2.0, tone);
        let fill = if severe { tone } else { ground.lerp_to_gamma(tone, 0.12) };
        ui.painter().rect(frame, 2.0, fill, Stroke::new(1.0, tone), egui::StrokeKind::Inside);
        ui.painter().galley(frame.min + vec2(4.0, 1.0), text, ink);
    }
}

/// How high the pilot in the helmet is, in metres, and how high on the grid.
const PILOT: (f32, f32) = (1.9, 203.0);

/// The middle of a piece on the model of the pilot, in metres; its right is +x. Every suit and armour has the same body.
fn on_the_pilot(piece: Piece) -> [f32; 3] {
    match piece {
        Piece::Head => [0.0, 1.72, -0.04],
        Piece::Torso => [0.0, 1.25, 0.0],
        Piece::RightArm => [0.27, 1.15, 0.0],
        Piece::LeftArm => [-0.27, 1.15, 0.0],
        Piece::RightLeg => [0.11, 0.55, 0.0],
        Piece::LeftLeg => [-0.11, 0.55, 0.0],
    }
}

/// How the model in `rect` is turned: by dragging, a double click turns it back to `first`.
fn turned(ui: &Ui, rect: Rect, id: egui::Id, first: projection::Turn) -> (egui::Id, projection::Turn) {
    let grab = ui.interact(rect, id, egui::Sense::CLICK | egui::Sense::DRAG);
    let mut turn = ui.data(|data| data.get_temp::<projection::Turn>(id)).unwrap_or(first);
    if grab.double_clicked() {
        turn = first;
    } else if grab.dragged() {
        turn = turn.dragged(grab.drag_delta());
    }
    ui.data_mut(|data| data.insert_temp(id, turn));
    if grab.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if grab.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    (id, turn)
}

/// The ship the player sits in, `half` as far as it reaches from its middle: in the colour of its hull, around it the
/// shield of each side (front, back, left, right) in the colour of its level.
pub(super) fn ship(
    ui: &Ui,
    scheme: &Scheme,
    rect: Rect,
    half: [f32; 3],
    tint: Color32,
    shields: [Option<(f64, Color32)>; 4],
) {
    let (id, turn) = turned(ui, rect, ui.make_persistent_id("schiff-drehen"), projection::Turn::SHIP);
    let ground = color(scheme.surface);
    // Turned any way the model stays inside the ring and the ring inside the place.
    let ring = half[0].hypot(half[2]) * 1.02;
    let metre =
        (rect.width() / 2.0 / (ring * 1.05)).min(rect.height() / 2.0 / (ring * turn.above.sin() * 1.2 + half[1]));
    let lens = projection::Lens { rect, middle: [0.0; 3], metre: metre * 0.96, turn };
    // The angle from the nose (-z) to the right.
    let around = |angle: f32, far: f32| lens.at([angle.sin() * far, -half[1], -angle.cos() * far]);
    let line = |from: f32, to: f32, far: f32, stroke: Stroke| {
        let points = (0..=40).map(|i| around(from + (to - from) * i as f32 / 40.0, far)).collect();
        ui.painter().add(egui::Shape::line(points, stroke));
    };
    let turn_whole = std::f32::consts::TAU;
    line(0.0, turn_whole, ring * 0.72, Stroke::new(1.0, ground.lerp_to_gamma(tint, 0.25)));
    for (side, shield) in [0.0, 0.5, 0.75, 0.25].into_iter().zip(shields) {
        let (from, to) = ((side - 0.115) * turn_whole, (side + 0.115) * turn_whole);
        line(from, to, ring, Stroke::new(2.0, color(crate::tiles::bar_track(scheme))));
        if let Some((share, tone)) = shield.filter(|(share, _)| *share > 0.0) {
            let reach = (to - from) / 2.0 * share.clamp(0.0, 1.0) as f32;
            let middle = side * turn_whole;
            line(middle - reach, middle + reach, ring, Stroke::new(2.5, tone));
        }
    }
    let inks = projection::Inks { ground, light: color(scheme.fg), parts: [(tint, false); projection::PARTS] };
    if ui.painter().clip_rect().intersects(rect) {
        projection::show(ui, id, projection::Subject::Ship, &lens, &inks);
    }
}

/// The pilot as a model of the graphics card, turned by dragging, a double click turns it back; `None` without the
/// model files. Gives each piece with its middle on the screen.
pub(super) fn model(
    ui: &Ui,
    scheme: &Scheme,
    rect: Rect,
    tint: Color32,
    body: &Body,
    response: &egui::Response,
) -> Option<Vec<(Piece, Pos2)>> {
    if !projection::ready() {
        return None;
    }
    let (id, turn) = turned(ui, rect, response.id.with("drehen"), projection::Turn::default());
    let scale = (rect.width() / (GRID.0 + 24.0)).min(rect.height() / GRID.1);
    let origin = rect.center() - vec2(GRID.0, GRID.1) * scale / 2.0;
    let at = |(x, y): (f32, f32)| origin + vec2(x, y) * scale;
    let ground = color(scheme.surface);
    base(ui.painter(), &at, scale, turn.above.sin(), ground, tint);
    // The picture reaches from the base as far down as up, so the feet stand in the middle of the circles.
    let metre = PILOT.1 / PILOT.0 * scale;
    let middle = [0.0, PILOT.0 / 2.0, -0.02];
    let feet = vec2(0.0, middle[1] * turn.above.cos() * metre);
    let lens = projection::Lens {
        rect: Rect::from_center_size(at(BASE) - feet, vec2(GRID.0 + 24.0, GRID.1 + 30.0) * scale),
        middle,
        metre,
        turn,
    };
    let inks = projection::Inks {
        ground,
        light: color(scheme.fg),
        parts: std::array::from_fn(|part| {
            let hurt = Piece::ALL.get(part).and_then(|piece| tone_of(scheme, *piece, body));
            (hurt.unwrap_or(tint), hurt.is_some())
        }),
    };
    let clipped = ui.painter().clip_rect();
    if clipped.intersects(lens.rect) {
        projection::show(ui, id, projection::Subject::Pilot, &lens, &inks);
    }
    let points = Piece::ALL.map(|piece| lens.at(on_the_pilot(piece)));
    tags(ui, scheme, rect, body, &at, points, turn.side.cos() < 0.0);
    Some(Piece::ALL.into_iter().zip(points).collect())
}

/// The figure in `rect`, its light in `tint`. Gives each piece with its middle on the screen.
pub(super) fn figure(ui: &Ui, scheme: &Scheme, rect: Rect, tint: Color32, body: &Body) -> Vec<(Piece, Pos2)> {
    let scale = (rect.width() / (GRID.0 + 24.0)).min(rect.height() / GRID.1);
    let origin = rect.center() - vec2(GRID.0, GRID.1) * scale / 2.0;
    let at = |(x, y): (f32, f32)| origin + vec2(x, y) * scale;
    let ground = color(scheme.surface);
    let blend = |tone: Color32, share: f32| ground.lerp_to_gamma(tone, share);
    let painter = ui.painter();
    base(painter, &at, scale, 8.0 / 44.0, ground, tint);
    for piece in Piece::ALL {
        let (rows, mirrored) = outline(piece);
        let hurt = tone_of(scheme, piece, body);
        let tone = hurt.unwrap_or(tint);
        let lift = if hurt.is_some() { 0.24 } else { 0.0 };
        let (top, bottom) = (rows[0].0, rows[rows.len() - 1].0);
        let steps = ((bottom - top) / 1.5).ceil() as usize;
        let place = |x: f32| if mirrored { GRID.0 - x } else { x };
        let mut mesh = Mesh::default();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for step in 0..=steps {
            let y = top + (bottom - top) * step as f32 / steps as f32;
            let (a, b) = ends(rows, y);
            left.push(at((place(a), y)));
            right.push(at((place(b), y)));
            for column in 0..=ACROSS {
                let u = column as f32 / ACROSS as f32;
                // Lit from the edges, a little more from the left: the body looks round.
                let edge = (2.0 * u - 1.0).abs().powi(3);
                let light = 0.13 + lift + 0.34 * edge + 0.10 * (1.0 - u);
                mesh.colored_vertex(at((place(a + (b - a) * u), y)), blend(tone, light.min(0.9)));
            }
            if step > 0 {
                let row = (ACROSS + 1) as u32;
                let start = step as u32 * row;
                for column in 0..ACROSS as u32 {
                    let v = start + column;
                    mesh.add_triangle(v - row, v - row + 1, v);
                    mesh.add_triangle(v - row + 1, v, v + 1);
                }
            }
        }
        painter.add(mesh);
        // The fine lines across a projection.
        let mut y = top + 1.0;
        while y < bottom {
            let (a, b) = ends(rows, y);
            painter.line_segment([at((place(a), y)), at((place(b), y))], Stroke::new(0.7, ground.gamma_multiply(0.45)));
            y += (2.6 / scale).max(1.2);
        }
        right.reverse();
        left.extend(right);
        painter.add(egui::Shape::closed_line(left, Stroke::new((0.8 * scale).clamp(0.9, 1.6), blend(tone, 0.95))));
        let seam = Stroke::new((0.55 * scale).clamp(0.7, 1.2), blend(tone, 0.6));
        for (of, points) in SEAMS {
            let sides: &[bool] = match (of, piece) {
                (Piece::Torso, Piece::Torso) => &[false, true],
                (Piece::RightArm, Piece::RightArm) | (Piece::RightLeg, Piece::RightLeg) => &[false],
                (Piece::RightArm, Piece::LeftArm) | (Piece::RightLeg, Piece::LeftLeg) => &[true],
                _ => &[],
            };
            for other in sides {
                let line = points.iter().map(|(x, y)| at((if *other { GRID.0 - x } else { *x }, *y))).collect();
                painter.add(egui::Shape::line(line, seam));
            }
        }
        if piece == Piece::Head {
            let points = VISOR.iter().map(|p| at(*p)).collect();
            let edge = Stroke::new(1.0, blend(tone, 0.9));
            painter.add(egui::Shape::convex_polygon(points, blend(tone, 0.42), edge));
            let glint = [at((44.0, 16.0)), at((52.0, 14.5))];
            painter.line_segment(glint, Stroke::new((1.1 * scale).max(1.0), blend(color(scheme.fg), 0.75)));
        }
    }
    let points = Piece::ALL.map(|piece| at(tag_at(piece).1));
    tags(ui, scheme, rect, body, &at, points, false);
    Piece::ALL.into_iter().map(|piece| (piece, at(piece.middle()))).collect()
}

/// How much of the time the trace of the pulse shows, in seconds.
const TRACE_SECONDS: f32 = 3.0;

/// The height of the trace at `phase` of a beat (0 to 1), from -1 to 1.
fn beat(phase: f32) -> f32 {
    let bump = |middle: f32, wide: f32, tall: f32| tall * (-((phase - middle) / wide).powi(2)).exp();
    bump(0.18, 0.035, 0.13)
        + bump(0.285, 0.011, -0.16)
        + bump(0.31, 0.012, 1.0)
        + bump(0.338, 0.012, -0.34)
        + bump(0.53, 0.05, 0.22)
}

/// The trace of a pulse of `beats` a minute in `rect`. The game sends the number alone: the shape of a beat is always
/// the same, how close the beats stand is the pulse. Stands still with motion reduced.
pub(super) fn pulse_trace(ui: &Ui, scheme: &Scheme, rect: Rect, beats: f64, tint: Color32) {
    let rate = (beats as f32 / 60.0).clamp(0.0, 5.0);
    let still = versekit_core::motion::reduced();
    let id = egui::Id::unique("biometrie-puls-spur");
    let time = ui.input(|i| i.time);
    // Counted on from frame to frame, so a changed pulse does not make the trace jump.
    let phase = ui.data_mut(|data| {
        let (last, phase) = data.get_temp::<(f64, f32)>(id).unwrap_or((time, 0.6));
        let phase = if still { 0.6 } else { (phase + (time - last).clamp(0.0, 1.0) as f32 * rate).fract() };
        data.insert_temp(id, (time, phase));
        phase
    });
    let ground = color(scheme.surface);
    let steps = (rect.width() * 1.5).max(2.0) as usize;
    let point = |step: usize| {
        let u = step as f32 / steps as f32;
        let at = (phase - (1.0 - u) * TRACE_SECONDS * rate).rem_euclid(1.0);
        egui::pos2(rect.left() + rect.width() * u, rect.bottom() - rect.height() * (0.28 + 0.68 * beat(at)))
    };
    for step in 1..=steps {
        let light = 0.25 + 0.7 * step as f32 / steps as f32;
        let line = Stroke::new(1.4, ground.lerp_to_gamma(tint, light));
        ui.painter().line_segment([point(step - 1), point(step)], line);
    }
    if !still {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}
