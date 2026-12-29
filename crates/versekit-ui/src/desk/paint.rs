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

//! What the page around the elements is made of: its writing, symbols, buttons and fields.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Galley, Id, Mesh, Painter, Pos2, Rect, Response,
    Role, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::draw::{Colors, rgb};
use super::raster::picture;
use super::words::tr;

/// The families of the page as [`crate::fonts`] names them.
pub const MEDIUM: &str = "exo2-medium";
pub const SEMI: &str = "exo2-semibold";

pub const PENCIL: &str = "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3";
pub const UNDO: &str = "M8 5L3 10l5 5M3 10h11a6 6 0 0 1 0 12h-3";
pub const REDO: &str = "M16 5l5 5-5 5M21 10H10a6 6 0 0 0 0 12h3";
pub const FLASK: &str = "M9 3h6M10 3v6L4.5 19a1.5 1.5 0 0 0 1.4 2h12.2a1.5 1.5 0 0 0 1.4-2L14 9V3M7.5 15h9";
pub const CHECK: &str = "M5 12l5 5L20 7";
pub const TRASH: &str = "M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14M10 11v6M14 11v6";
pub const PLUS: &str = "M12 5v14M5 12h14";
pub const CROSS: &str = "M6 6l12 12M18 6L6 18";
pub const PLAY: &str = "M7 4l13 8-13 8z";
pub const PAUSE: &str = "M8 5v14M16 5v14";
pub const LOOP: &str = "M17 2l4 4-4 4M3 11V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4M21 13v2a3 3 0 0 1-3 3H3";
pub const MORE: &str = "M5 12h.01M12 12h.01M19 12h.01";
pub const COPY: &str = "M9 9h12v12H9zM5 15H3V3h12v2";
pub const DOWN: &str = "M6 9l6 6 6-6";
pub const UP: &str = "M6 15l6-6 6 6";
/// One arrow up and one down: out to a file and in from one.
pub const SHARE: &str = "M8 20V5M3.5 9.5L8 5l4.5 4.5M16 4v15M11.5 14.5L16 19l4.5-4.5";
pub const RESET: &str = "M4 4v6h6M4.5 10a8 8 0 1 1-.5 4";
pub const TURN: &str = "M20 4v6h-6M19.5 10a8 8 0 1 0 .5 4";
pub const GEAR: &str = "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1";

/// The colours of the page as egui takes them.
#[derive(Clone, Debug)]
pub struct Tints {
    pub bg: Color32,
    pub text: Color32,
    pub mute: Color32,
    pub acc: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub pop: Color32,
    pub line: Color32,
    pub line2: Color32,
    pub line3: Color32,
    pub field: Color32,
    pub hov: Color32,
    pub sel: Color32,
    pub sel2: Color32,
    pub ink: Color32,
    pub acc2: Color32,
}

pub fn tint(color: &str) -> Color32 {
    let [r, g, b] = rgb(color).map(|v| v as u8);
    Color32::from_rgb(r, g, b)
}

/// `color` as `share` of itself.
pub fn faint(color: Color32, share: f32) -> Color32 {
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (share.clamp(0.0, 1.0) * 255.0).round() as u8)
}

impl Tints {
    pub fn of(c: &Colors) -> Tints {
        Tints {
            bg: tint(&c.bg),
            text: tint(&c.text),
            mute: tint(&c.mute),
            acc: tint(&c.acc),
            good: tint(Toggle::active(c)),
            warn: tint(&c.warn),
            bad: tint(&c.bad),
            pop: tint(&c.pop),
            line: tint(&c.line1),
            line2: tint(&c.line2),
            line3: tint(&c.line3),
            field: tint(&c.field),
            hov: tint(&c.hov),
            sel: tint(&c.sel),
            sel2: tint(&c.sel2),
            ink: tint(&c.ink),
            acc2: tint(&c.acc2),
        }
    }
}

/// One latch geometry for native controls and the editable SVG instruments.
/// The centre position is reserved for an unknown reading.
pub(super) struct Toggle {
    offset: f64,
    radius: f64,
    height: f64,
}

impl Toggle {
    pub const WIDTH: f64 = 40.;
    pub fn new(on: Option<bool>, height: f64) -> Self {
        let offset = match on {
            Some(true) => 10.,
            Some(false) => -10.,
            None => 0.,
        };
        Self { offset, radius: height / 2. - 3.5, height }
    }

    pub fn active(c: &Colors) -> &str {
        if c.acc == "#38d6f5" { "#64ebbc" } else { &c.good }
    }

    pub fn svg(&self, right: f64, cy: f64, tone: &str) -> String {
        use super::draw::n1;
        let (lw, lh) = (Self::WIDTH, self.height);
        let (lx, ly) = (right - lw, cy - lh / 2.);
        let knob = lx + lw / 2. + self.offset;
        format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{lw}\" height=\"{lh}\" rx=\"{}\" fill=\"{}\" fill-opacity=\".35\" stroke=\"{tone}\" stroke-width=\"1.3\"/><circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{tone}\"/>",
            n1(lx),
            n1(ly),
            lh / 2.0,
            if self.offset > 0. { tone } else { "none" },
            n1(knob),
            n1(cy),
            self.radius
        )
    }

    pub fn paint(&self, p: &Painter, center: Pos2, tone: Color32) {
        let rail = Rect::from_center_size(center, vec2(Self::WIDTH as f32, self.height as f32));
        let fill = if self.offset > 0. { faint(tone, 0.35) } else { Color32::TRANSPARENT };
        frame(p, rail, self.height as f32 / 2., fill, Stroke::new(1.3, tone));
        p.circle_filled(center + vec2(self.offset as f32, 0.), self.radius as f32, tone);
    }
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMI.into()))
}

/// `text` in one line of at most `room`, cut off with "…".
pub fn line(painter: &Painter, text: &str, font: FontId, color: Color32, room: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(tr(text).into(), TextFormat { font_id: font, color, ..Default::default() });
    job.wrap = TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    painter.layout_job(job)
}

/// Writes `text` with its middle at the height of `at`; tells how wide it is.
pub fn write(painter: &Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32) -> f32 {
    painter.text(at, align, tr(text), font, color).width()
}

pub fn wide(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter.layout_no_wrap(tr(text).into(), font, Color32::WHITE).size().x
}

thread_local! {
    static SYMBOLS: RefCell<HashMap<(&'static str, u32), TextureHandle>> = RefCell::default();
}

/// A symbol of `size` points around `at`.
pub fn symbol(painter: &Painter, at: Pos2, path: &'static str, size: f32, color: Color32) {
    let pixels = (size * painter.ctx().pixels_per_point()).round().max(1.0);
    let texture = SYMBOLS.with_borrow_mut(|known| {
        known
            .entry((path, pixels as u32))
            .or_insert_with(|| {
                let svg = format!(
                    "<path d=\"{path}\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
                );
                let image = picture(&svg, [24.0, 24.0], [pixels as usize; 2]).unwrap_or_default();
                painter.ctx().load_texture("desk-symbol", image, TextureOptions::LINEAR)
            })
            .id()
    });
    let corner = snapped(painter, at - Vec2::splat(size / 2.0));
    show(painter, texture, Rect::from_min_size(corner, Vec2::splat(pixels / painter.ctx().pixels_per_point())), color);
}

/// Each window has its own texture namespace, including the offline preview renderer.
pub fn forget_symbols() {
    SYMBOLS.with_borrow_mut(HashMap::clear);
}

pub fn snapped(painter: &Painter, at: Pos2) -> Pos2 {
    let scale = painter.ctx().pixels_per_point();
    pos2((at.x * scale).round() / scale, (at.y * scale).round() / scale)
}

pub fn show(painter: &Painter, texture: TextureId, rect: Rect, color: Color32) {
    painter.image(texture, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
}

/// The picture turned clockwise by `degrees` around the middle of `rect`.
pub fn show_turned(painter: &Painter, texture: TextureId, rect: Rect, degrees: i32, color: Color32) {
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
    for vertex in &mut mesh.vertices {
        vertex.pos = turned(vertex.pos, rect.center(), degrees);
    }
    painter.add(Shape::mesh(mesh));
}

pub fn turned(at: Pos2, around: Pos2, degrees: i32) -> Pos2 {
    let (dx, dy) = (at.x - around.x, at.y - around.y);
    let (s, c) = match degrees.rem_euclid(360) {
        0 => return at,
        90 => (1.0, 0.0),
        180 => (0.0, -1.0),
        270 => (-1.0, 0.0),
        other => (other as f32).to_radians().sin_cos(),
    };
    around + vec2(dx * c - dy * s, dx * s + dy * c)
}

pub fn dashed(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink(0.5);
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    for side in 0..4 {
        painter.extend(Shape::dashed_line(
            &[corners[side], corners[(side + 1) % 4]],
            Stroke::new(1.0, color),
            3.0,
            3.0,
        ));
    }
}

pub fn frame(painter: &Painter, rect: Rect, radius: f32, fill: Color32, stroke: Stroke) {
    painter.rect(rect, CornerRadius::same(radius as u8), fill, stroke, StrokeKind::Inside);
}

/// A place to click, with a name for those who hear the page, and a frame while the keyboard is on it.
pub fn area(ui: &Ui, id: Id, rect: Rect, name: &str, tints: &Tints) -> Response {
    // With the drag as well, or the press would also reach what lies below and can be dragged.
    let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let spoken = tr(name).to_string();
    response.widget_info(move || WidgetInfo::labeled(Role::Button, true, spoken.as_str()));
    focus_frame(ui, &response, tints);
    response
}

pub fn focus_frame(ui: &Ui, response: &Response, tints: &Tints) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, tints.acc);
        ui.painter().rect_stroke(response.rect.expand(1.0), CornerRadius::same(4), stroke, StrokeKind::Outside);
    }
}

pub struct Tool<'a> {
    pub icon: Option<&'static str>,
    pub text: &'a str,
    pub name: &'a str,
    pub off: bool,
    pub lit: bool,
    /// The one button in the colour of the scheme.
    pub main: bool,
}

impl<'a> Tool<'a> {
    pub fn icon(icon: &'static str, name: &'a str) -> Tool<'a> {
        Tool { icon: Some(icon), text: "", name, off: false, lit: false, main: false }
    }

    pub fn width(&self, painter: &Painter) -> f32 {
        let pad = if self.main { 14.0 } else { 8.0 };
        let words = if self.text.is_empty() { 0.0 } else { 8.0 + wide(painter, self.text, semi(14.0)) };
        (pad * 2.0 + 20.0 + words).max(36.0)
    }

    /// 34 points high, its left edge at `at`, its middle at the height of `at`.
    pub fn show(&self, ui: &Ui, id: Id, at: Pos2, tints: &Tints) -> Response {
        let rect = Rect::from_min_size(at - vec2(0.0, 17.0), vec2(self.width(ui.painter()), 34.0));
        let response = area(ui, id, rect, self.name, tints);
        let over = response.hovered() && !self.off;
        let (fill, mut ink) = match () {
            () if self.main => (if over { tints.acc2 } else { tints.acc }, tints.ink),
            () if over => (tints.hov, tints.text),
            () => (Color32::TRANSPARENT, tints.mute),
        };
        if self.lit {
            ink = tints.warn;
        }
        if self.off {
            ink = faint(ink, 0.35);
        }
        let painter = ui.painter();
        frame(painter, rect, 7.0, fill, Stroke::NONE);
        let words = if self.text.is_empty() { 0.0 } else { 8.0 + wide(painter, self.text, semi(14.0)) };
        let mut x = rect.center().x - (20.0 + words) / 2.0;
        if let Some(icon) = self.icon {
            symbol(painter, pos2(x + 10.0, at.y), icon, 20.0, ink);
        }
        x += 28.0;
        if !self.text.is_empty() {
            write(painter, pos2(x, at.y), Align2::LEFT_CENTER, self.text, semi(14.0), ink);
        }
        response.on_hover_text(tr(self.name))
    }
}

/// A button with a frame, 32 points high.
#[derive(Clone, Copy, Default)]
pub struct Push {
    pub main: bool,
    pub red: bool,
    pub icon: Option<&'static str>,
}

pub fn push_width(painter: &Painter, text: &str, look: Push) -> f32 {
    let font = if look.main { semi(14.0) } else { medium(14.0) };
    wide(painter, text, font) + 28.0 + if look.icon.is_some() { 22.0 } else { 0.0 }
}

pub fn push(ui: &Ui, id: Id, at: Pos2, text: &str, look: Push, tints: &Tints) -> Response {
    let painter = ui.painter();
    let rect = Rect::from_min_size(at, vec2(push_width(painter, text, look), 32.0));
    let response = area(ui, id, rect, text, tints);
    let over = response.hovered();
    let (fill, edge, ink) = match () {
        () if look.main => (tints.acc, tints.acc, tints.ink),
        () if over && look.red => (Color32::from_rgb(0x6b, 0x27, 0x23), tints.line2, tints.text),
        () => (if over { tints.sel2 } else { tints.sel }, tints.line2, tints.text),
    };
    frame(painter, rect, 7.0, fill, Stroke::new(1.0, edge));
    let mut x = rect.left() + 14.0;
    if let Some(icon) = look.icon {
        symbol(painter, pos2(x + 8.0, rect.center().y), icon, 16.0, ink);
        x += 22.0;
    }
    let font = if look.main { semi(14.0) } else { medium(14.0) };
    write(painter, pos2(x, rect.center().y), Align2::LEFT_CENTER, text, font, ink);
    response
}

/// Puts a menu or a window beside `by`, wholly inside `page`: right of it, left, below or above.
pub fn beside(page: Rect, by: Rect, size: Vec2) -> Pos2 {
    let m = 8.0;
    let into = |v: f32, low: f32, high: f32| v.min(high).max(low);
    let x = into(by.left(), page.left() + m, page.right() - size.x - m);
    let y = into(by.top(), page.top() + m, page.bottom() - size.y - m);
    let tries = [
        pos2(by.right() + m, y),
        pos2(by.left() - size.x - m, y),
        pos2(x, by.bottom() + m),
        pos2(x, by.top() - size.y - m),
    ];
    let room = page.shrink(m - 0.01);
    tries
        .into_iter()
        .find(|at| room.contains_rect(Rect::from_min_size(*at, size)))
        .unwrap_or(pos2(x, into(by.top() + 40.0, page.top() + m, page.bottom() - size.y - m)))
}
