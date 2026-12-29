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

//! Editing a layout: picking, moving, sizing and turning elements, and the free places. Nothing here reaches the game.

use std::collections::BTreeSet;

use egui::{
    Color32, Context, CornerRadius, CursorIcon, Id, Key, Mesh, Modifiers, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};

use super::boxes::Pop;
use super::page::{Desk, Env};
use super::paint::{self, faint, symbol};
use super::raster::picture;
use super::state::{Item, def};
use super::tabs::{Room, min_of, rot_step};
use super::words::tr;

/// What the pointer drags while the layout is edited.
pub(super) enum Drag {
    None,
    Move {
        start: Pos2,
        moved: bool,
        ids: BTreeSet<String>,
        again: Option<String>,
    },
    Size {
        id: String,
        edge: Edge,
        start: Pos2,
        from: Room,
        now: Room,
        free: bool,
    },
    Lasso {
        start: Pos2,
        moved: bool,
        base: BTreeSet<String>,
    },
    /// A card of the window of elements.
    Card {
        kind: &'static str,
        start: Pos2,
        moved: bool,
    },
}

impl Drag {
    pub(super) fn sized(&self) -> Option<(String, Room)> {
        match self {
            Drag::Size { id, now, .. } => Some((id.clone(), *now)),
            _ => None,
        }
    }

    fn moving(&self) -> bool {
        match self {
            Drag::Move { moved, .. } | Drag::Lasso { moved, .. } | Drag::Card { moved, .. } => *moved,
            Drag::Size { .. } => true,
            Drag::None => false,
        }
    }
}

/// The sides of an element that follow the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Edge {
    n: bool,
    s: bool,
    e: bool,
    w: bool,
}

impl Edge {
    /// The side or corner of `r` under `at`.
    fn at(r: Rect, at: Pos2) -> Option<Edge> {
        if !r.expand(3.0).contains(at) {
            return None;
        }
        let near = |a: f32, b: f32, deep: f32| (a - b).abs() <= deep;
        let corner = 11.0;
        let (l, rt) = (at.x - r.left() < corner, r.right() - at.x < corner);
        let (t, b) = (at.y - r.top() < corner, r.bottom() - at.y < corner);
        if (l || rt) && (t || b) {
            return Some(Edge { n: t && !b, s: b, e: rt, w: l && !rt });
        }
        let edge = Edge {
            n: near(at.y, r.top(), 6.0),
            s: near(at.y, r.bottom(), 6.0),
            e: near(at.x, r.right(), 6.0),
            w: near(at.x, r.left(), 6.0),
        };
        (edge != Edge::default()).then_some(edge)
    }

    fn cursor(self) -> CursorIcon {
        match (self.n || self.s, self.e || self.w) {
            (true, false) => CursorIcon::ResizeVertical,
            (false, _) => CursorIcon::ResizeHorizontal,
            _ if (self.n && self.w) || (self.s && self.e) => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        }
    }
}

enum Under {
    Edge(String, Edge),
    Item(String),
}

/// The three buttons of an element.
struct Bar {
    rect: Rect,
    inside: bool,
}

impl Desk {
    fn picked(&self, it: &Item) -> bool {
        self.tabs.picked.contains(&it.id)
    }

    /// What a press at `at` takes hold of; `over` leaves the hidden body of a picked decoration out.
    fn under(&self, env: &Env, items: &[Item], at: Pos2) -> Option<Under> {
        let rect = |it: &Item| env.place(Room::of(it));
        let deco = |it: &&Item| it.def().deco();
        for it in items.iter().rev().filter(deco).filter(|it| self.picked(it)) {
            if let Some(edge) = Edge::at(rect(it), at) {
                return Some(Under::Edge(it.id.clone(), edge));
            }
            if self.tabs.deep == it.id && rect(it).contains(at) {
                return Some(Under::Item(it.id.clone()));
            }
        }
        for picked in [true, false] {
            for it in items.iter().rev().filter(|it| !it.def().deco() && self.picked(it) == picked) {
                if let Some(edge) = Edge::at(rect(it), at) {
                    return Some(Under::Edge(it.id.clone(), edge));
                }
                if rect(it).contains(at) {
                    return Some(Under::Item(it.id.clone()));
                }
            }
        }
        let below = items.iter().rev().filter(deco).find(|it| !self.picked(it) && rect(it).contains(at));
        below.map(|it| Under::Item(it.id.clone()))
    }

    /// The buttons of `it`: in its own line of the title where it has room for them, else above or below it.
    fn bar(&self, env: &Env, it: &Item) -> Bar {
        let r = env.place(Room::of(it));
        let d = it.def();
        let own = !matches!(d.kind.as_str(), "button" | "strip" | "decor") && it.rot() == 0;
        if own && r.width() - 8.0 >= 170.0 && r.height() - 8.0 >= 60.0 && !it.label().is_empty() {
            let rect = Rect::from_min_size(pos2(r.right() - 5.0 - 85.0, r.top() + 5.0), vec2(85.0, 25.0));
            return Bar { rect, inside: true };
        }
        let size = vec2(91.0, 31.0);
        let y = if r.top() - env.canvas.top() < 34.0 { r.bottom() } else { r.top() - size.y };
        Bar { rect: Rect::from_min_size(pos2(r.right() - size.x, y), size), inside: false }
    }

    pub(super) fn editing(&mut self, ui: &mut Ui, env: &Env, items: &[Item]) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter_at(env.canvas);
        self.dots(&painter, env);
        let response = ui.interact(env.canvas, ui.scope_id().with("edit"), Sense::click_and_drag());
        let pointer = ctx.pointer_latest_pos();
        let here = pointer.filter(|at| env.canvas.contains(*at) && response.contains_pointer());
        self.over = here.and_then(|at| {
            // The buttons of an element belong to it.
            let still = self.over.as_ref().and_then(|id| items.iter().find(|it| it.id == *id));
            if let Some(it) = still.filter(|it| self.bar(env, it).rect.contains(at)) {
                return Some(it.id.clone());
            }
            match self.under(env, items, at)? {
                Under::Item(id) | Under::Edge(id, _) => Some(id),
            }
        });
        let (pressed, down, shift) =
            ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift));
        if pressed
            && response.is_pointer_button_down_on()
            && let Some(at) = here
        {
            self.grab(&ctx, env, items, at, shift);
        }
        let dragging = self.drag.moving();
        for it in items.iter().filter(|it| it.def().deco() && !self.picked(it)) {
            self.placed(&painter, env, it);
        }
        if !dragging {
            self.free_places(ui, env);
        }
        let over = self.over.clone();
        let raised = |it: &Item| over.as_deref() == Some(it.id.as_str());
        for step in 0..3 {
            for it in items.iter().filter(|it| !it.def().deco()) {
                let level = if self.picked(it) { 2 } else { usize::from(raised(it)) };
                if level == step {
                    self.placed(&painter, env, it);
                }
            }
        }
        for it in items.iter().filter(|it| it.def().deco() && self.picked(it)) {
            self.placed(&painter, env, it);
        }
        self.follow(&painter, env, items, pointer, down, shift);
        if !self.drag.moving() {
            for it in items {
                let near = raised(it) || self.picked(it);
                if near || !it.def().deco() {
                    self.buttons(ui, env, it, near);
                }
            }
            if let Some(at) = here
                && matches!(self.pop, Pop::None)
            {
                let icon = match self.under(env, items, at) {
                    Some(Under::Edge(_, edge)) => edge.cursor(),
                    Some(Under::Item(_)) => CursorIcon::Grab,
                    None => CursorIcon::Default,
                };
                if response.hovered() {
                    ctx.set_cursor_icon(icon);
                }
            }
        } else {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
    }

    fn dots(&self, painter: &Painter, env: &Env) {
        let id = Id::unique("desk-dot");
        let known = painter.ctx().data(|data| data.get_temp::<TextureHandle>(id));
        let texture = known.unwrap_or_else(|| {
            let svg = "<defs><radialGradient id=\"d\" gradientUnits=\"userSpaceOnUse\" cx=\"2\" cy=\"2\" r=\"1.6\"><stop offset=\".69\" stop-color=\"#ffffff\"/><stop offset=\"1\" stop-color=\"#ffffff\" stop-opacity=\"0\"/></radialGradient></defs><rect width=\"4\" height=\"4\" fill=\"url(#d)\"/>";
            let texture = painter.ctx().load_texture(
                "desk-dot",
                picture(svg, [4.0, 4.0], [16, 16]).unwrap_or_default(),
                TextureOptions::LINEAR,
            );
            painter.ctx().data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
        let step = self.tabs.saved.snap;
        let (a, b) = (env.cell.0 * step, env.cell.1 * step);
        let tab = self.tabs.tab();
        let (cols, rows) = ((tab.cols / step).round() as usize, (tab.rows / step).round() as usize);
        let mut mesh = Mesh::with_texture(texture.id());
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let color = env.tints.line3.gamma_multiply(0.75);
        for y in 0..=rows {
            for x in 0..=cols {
                let at = env.canvas.min + vec2((x as f64 * a) as f32, (y as f64 * b) as f32);
                mesh.add_rect_with_uv(Rect::from_center_size(at, Vec2::splat(4.0)), whole, color);
            }
        }
        painter.add(Shape::mesh(mesh));
    }

    /// An element with its frame, where it lies or where the pointer has it.
    fn placed(&self, painter: &Painter, env: &Env, it: &Item) {
        let mut rect = env.place(Room::of(it));
        let mut free = true;
        if let Drag::Size { id, now, free: fits, .. } = &self.drag
            && *id == it.id
        {
            (rect, free) = (env.place(*now), *fits);
        }
        if let Drag::Move { moved: true, ids, .. } = &self.drag
            && ids.contains(&it.id)
        {
            return;
        }
        self.element(painter, env, it, rect, 1.0);
        self.outline(painter, env, it, rect, free);
    }

    fn outline(&self, painter: &Painter, env: &Env, it: &Item, rect: Rect, free: bool) {
        let t = &env.tints;
        let inner = rect.shrink(1.0);
        let deco = it.def().deco();
        let picked = self.picked(it);
        let bold = |color| {
            painter.rect_stroke(inner, CornerRadius::same(3), Stroke::new(2.0, color), StrokeKind::Inside);
        };
        if !free {
            bold(t.bad);
        } else if picked {
            bold(t.acc);
        } else if !deco || self.over.as_deref() == Some(it.id.as_str()) {
            paint::dashed(painter, inner, t.line3);
        }
        if !deco || picked {
            let at = rect.max - Vec2::splat(3.0);
            painter.rect_filled(Rect::from_min_max(at - vec2(9.0, 2.0), at), CornerRadius::ZERO, t.acc);
            painter.rect_filled(Rect::from_min_max(at - vec2(2.0, 9.0), at), CornerRadius::ZERO, t.acc);
        }
    }

    fn buttons(&mut self, ui: &mut Ui, env: &Env, it: &Item, near: bool) {
        let bar = self.bar(env, it);
        if it.def().deco() && !self.picked(it) || !bar.inside && !near {
            return;
        }
        let t = &env.tints;
        let id = ui.scope_id().with(("bar", &it.id));
        // The strip itself belongs to the element, so a press between the buttons does nothing.
        if !bar.inside {
            ui.interact(bar.rect, id, Sense::click_and_drag());
        }
        let first = if bar.inside { bar.rect.min } else { bar.rect.min + vec2(3.0, 3.0) };
        let turn = format!("Повернуть на {}°", rot_step(it));
        for (at, (name, icon)) in [(turn.as_str(), paint::TURN), ("Настроить", paint::GEAR), ("Удалить", paint::TRASH)]
            .into_iter()
            .enumerate()
        {
            if at == 0 && !near {
                continue;
            }
            let place = Rect::from_min_size(first + vec2(at as f32 * 29.0, 0.0), vec2(27.0, 25.0));
            let response = paint::area(ui, id.with(at), place, name, t);
            let ground = match (response.hovered(), at) {
                (true, 2) => Color32::from_rgb(0x6b, 0x27, 0x23),
                (true, _) => t.sel2,
                _ => t.sel,
            };
            paint::frame(ui.painter(), place, 5.0, ground, Stroke::new(1.0, t.line2));
            symbol(ui.painter(), place.center(), icon, 15.0, t.text);
            if response.on_hover_text(tr(name)).clicked() {
                match at {
                    0 => self.rotate(&it.id, env.now),
                    1 => self.settings_of(&it.id),
                    _ => self.delete(&BTreeSet::from([it.id.clone()]), env.now),
                }
            }
        }
    }

    pub(super) fn rotate(&mut self, id: &str, now: f64) {
        self.pop = Pop::None;
        if let Some(said) = self.tabs.rotate(id) {
            self.say_below(said, false, now);
        }
    }

    pub(super) fn delete(&mut self, ids: &BTreeSet<String>, now: f64) {
        if ids.is_empty() {
            return;
        }
        self.pop = Pop::None;
        self.tabs.remove(ids);
        let text = if ids.len() > 1 {
            format!("Удалено элементов: {}", ids.len())
        } else {
            "Элемент удалён".into()
        };
        self.say_below(text, true, now);
    }

    pub(super) fn paste(&mut self, copies: &[Item], now: f64) {
        if !copies.is_empty() && !self.tabs.paste(copies) {
            self.say_below("Для части копий нет свободного места", false, now);
        }
    }

    /// The pointer goes down on the desk.
    fn grab(&mut self, ctx: &Context, env: &Env, items: &[Item], at: Pos2, shift: bool) {
        self.pop = Pop::None;
        self.naming = None;
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        // A picked decoration is dragged by any free place, also where another one lies over it.
        let held = items
            .iter()
            .find(|it| !shift && self.picked(it) && it.def().deco() && env.place(Room::of(it)).contains(at))
            .map(|it| it.id.clone());
        let id = match self.under(env, items, at) {
            Some(Under::Edge(id, edge)) => {
                let Some(from) = items.iter().find(|it| it.id == id).map(Room::of) else { return };
                self.tabs.picked = BTreeSet::from([id.clone()]);
                self.drag = Drag::Size { id, edge, start: at, from, now: from, free: true };
                return;
            }
            Some(Under::Item(id)) => {
                let deco = items.iter().any(|it| it.id == id && it.def().deco());
                held.filter(|_| deco).unwrap_or(id)
            }
            None => match held {
                Some(id) => id,
                None => {
                    if !shift {
                        self.tabs.picked.clear();
                    }
                    self.tabs.deep.clear();
                    self.drag = Drag::Lasso { start: at, moved: false, base: self.tabs.picked.clone() };
                    return;
                }
            },
        };
        let again = self.tabs.picked.len() == 1 && self.tabs.picked.contains(&id);
        if shift {
            if !self.tabs.picked.remove(&id) {
                self.tabs.picked.insert(id);
            }
            self.tabs.deep.clear();
            return;
        }
        if !self.tabs.picked.contains(&id) {
            self.tabs.picked = BTreeSet::from([id.clone()]);
            self.tabs.deep.clear();
        }
        let ids = self.tabs.moved_along();
        self.drag = Drag::Move { start: at, moved: false, ids, again: again.then_some(id) };
    }

    /// A second click on the picked element picks the next one under the pointer.
    fn next_under(&mut self, env: &Env, items: &[Item], at: Pos2, id: &str) {
        let under: Vec<&Item> = items.iter().filter(|it| env.place(Room::of(it)).contains(at)).collect();
        let (deco, solid): (Vec<&Item>, Vec<&Item>) = under.into_iter().partition(|it| it.def().deco());
        let all: Vec<&Item> = solid.into_iter().chain(deco.into_iter().rev()).collect();
        let next = all.iter().position(|it| it.id == id).map_or(0, |at| at + 1);
        if let Some(it) = all.get(next % all.len().max(1)) {
            self.tabs.picked = BTreeSet::from([it.id.clone()]);
            self.tabs.deep = if it.def().deco() { it.id.clone() } else { String::new() };
        }
    }

    fn follow(&mut self, painter: &Painter, env: &Env, items: &[Item], at: Option<Pos2>, down: bool, shift: bool) {
        let at = at.unwrap_or(env.canvas.center());
        let (cols, rows) = (self.tabs.tab().cols, self.tabs.tab().rows);
        let t = &env.tints;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::None => {}
            Drag::Move { start, mut moved, ids, again } => {
                let by = at - start;
                moved |= by.length() >= 5.0;
                let picked: Vec<&Item> = items.iter().filter(|it| ids.contains(&it.id)).collect();
                if !moved {
                    if down {
                        self.drag = Drag::Move { start, moved, ids, again };
                    } else if let Some(id) = again {
                        self.next_under(env, items, at, &id);
                    }
                    return;
                }
                let edge = |of: fn(&Item) -> f64, most: bool| {
                    let all = picked.iter().map(|it| of(it));
                    if most { all.fold(f64::MIN, f64::max) } else { all.fold(f64::MAX, f64::min) }
                };
                let step =
                    |by: f32, cell: f64, low: f64, high: f64| self.tabs.snap(f64::from(by) / cell).min(high).max(low);
                let dx = step(by.x, env.cell.0, -edge(|it| it.x, false), cols - edge(|it| it.x + it.w, true));
                let dy = step(by.y, env.cell.1, -edge(|it| it.y, false), rows - edge(|it| it.y + it.h, true));
                let mut free = true;
                for it in &picked {
                    let room = Room { x: it.x + dx, y: it.y + dy, w: it.w, h: it.h };
                    let fits = self.tabs.free(room, &it.t, &ids);
                    free &= fits;
                    ghost(painter, env.place(room), if fits { t.acc } else { t.bad }, fits);
                }
                for it in &picked {
                    let rect = env.place(Room::of(it)).translate(by);
                    self.element(painter, env, it, rect, 0.72);
                    self.outline(painter, env, it, rect, true);
                }
                if down {
                    self.drag = Drag::Move { start, moved, ids, again };
                } else if !free {
                    self.say_below("Место занято, элемент вернулся", false, env.now);
                } else if dx != 0.0 || dy != 0.0 {
                    self.tabs.shift(&ids, dx, dy);
                }
            }
            Drag::Size { id, edge, start, from, mut now, mut free } => {
                let Some(it) = items.iter().find(|it| it.id == id) else { return };
                let least = min_of(it);
                let dx = self.tabs.snap(f64::from(at.x - start.x) / env.cell.0);
                let dy = self.tabs.snap(f64::from(at.y - start.y) / env.cell.1);
                let (mut x0, mut y0, mut x1, mut y1) = (from.x, from.y, from.x + from.w, from.y + from.h);
                if edge.e {
                    x1 = (x1 + dx).min(cols).max(x0 + least[0]);
                }
                if edge.w {
                    x0 = (x0 + dx).max(0.0).min(x1 - least[0]);
                }
                if edge.s {
                    y1 = (y1 + dy).min(rows).max(y0 + least[1]);
                }
                if edge.n {
                    y0 = (y0 + dy).max(0.0).min(y1 - least[1]);
                }
                if down {
                    now = Room { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
                    free = self.tabs.free(now, &it.t, &BTreeSet::from([id.clone()]));
                    self.drag = Drag::Size { id, edge, start, from, now, free };
                } else if !free {
                    self.say_below("Место занято, размер вернулся", false, env.now);
                } else if now != from {
                    self.tabs.resize(&id, now);
                }
            }
            Drag::Lasso { start, mut moved, base } => {
                let rect = Rect::from_two_pos(start, at);
                moved |= rect.width() + rect.height() >= 8.0;
                if moved {
                    let inside = |it: &&Item| {
                        let r = env.place(Room::of(it));
                        if it.def().deco() { rect.contains_rect(r) } else { rect.intersects(r) }
                    };
                    self.tabs.picked = base.clone();
                    self.tabs.picked.extend(items.iter().filter(inside).map(|it| it.id.clone()));
                    paint::frame(painter, rect, 0.0, faint(t.acc, 0.11), Stroke::new(1.0, t.acc));
                }
                if down {
                    self.drag = Drag::Lasso { start, moved, base };
                }
                let _ = shift;
            }
            Drag::Card { kind, start, mut moved } => {
                moved |= (at - start).length() >= 7.0;
                let [w, h] = def(kind).size;
                let to = at - env.canvas.min;
                let x = self.tabs.snap(f64::from(to.x) / env.cell.0 - w / 2.0).min(cols - w).max(0.0);
                let y = self.tabs.snap(f64::from(to.y) / env.cell.1 - h / 2.0).min(rows - h).max(0.0);
                let room = Room { x, y, w, h };
                let fits = env.canvas.contains(at) && self.tabs.free(room, kind, &BTreeSet::new());
                if moved {
                    ghost(painter, env.place(room), if fits { t.acc } else { t.bad }, fits);
                }
                if down {
                    self.drag = Drag::Card { kind, start, moved };
                } else if moved && fits {
                    self.pop = Pop::None;
                    self.tabs.add(kind, room);
                } else if moved {
                    self.say_below("Место занято", false, env.now);
                }
            }
        }
    }

    /// The free places with their "+".
    fn free_places(&mut self, ui: &mut Ui, env: &Env) {
        let rooms: Vec<Room> = self.tabs.list().iter().map(Room::of).collect();
        let step = self.tabs.saved.snap;
        let known = self.zones.as_ref().is_some_and(|(of, at, _)| *of == rooms && *at == step);
        if !known {
            self.zones = Some((rooms, step, self.tabs.zones()));
        }
        let zones = self.zones.as_ref().map(|(.., zones)| zones.clone()).unwrap_or_default();
        let t = &env.tints;
        for (at, zone) in zones.into_iter().enumerate() {
            let rect = env.place(zone).shrink(4.0);
            paint::frame(ui.painter(), rect, 4.0, faint(t.acc, 0.03), Stroke::NONE);
            paint::dashed(ui.painter(), rect, t.line3);
            let size = vec2((rect.width() * 0.86).min(44.0), (rect.height() * 0.86).min(44.0));
            let place = Rect::from_center_size(rect.center(), size);
            let response = paint::area(ui, ui.scope_id().with(("zone", at)), place, "Добавить элемент", t);
            if response.hovered() {
                paint::frame(ui.painter(), place, 8.0, t.sel, Stroke::new(1.0, t.acc));
            }
            symbol(ui.painter(), place.center(), paint::PLUS, 24.0, t.acc);
            if response.on_hover_text(tr("Добавить элемент")).clicked() {
                self.pick(Some(zone), rect);
            }
        }
    }

    /// The keys of the desk; a field that is written in keeps its own.
    pub(super) fn keys(&mut self, ctx: &Context, env: &Env) {
        if ctx.text_edit_focused() {
            return;
        }
        let key = |modifiers: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        let popped = !matches!(self.pop, Pop::None);
        if (popped || self.tabs.edit) && key(Modifiers::NONE, Key::Escape) {
            if popped {
                self.pop = Pop::None;
            } else if self.mfd_editor() && self.display_menu.take().is_some() {
                return;
            } else if self.tabs.picked.is_empty() {
                self.set_edit(false);
            } else {
                self.tabs.picked.clear();
                self.tabs.deep.clear();
            }
            return;
        }
        if !self.tabs.edit {
            return;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
            self.pop = Pop::None;
            self.tabs.redo();
        } else if key(Modifiers::COMMAND, Key::Z) {
            self.pop = Pop::None;
            self.tabs.undo();
        }
        if self.mfd_editor() {
            return;
        }
        let (copy, insert) = ctx.input(|i| {
            let paste = |event: &egui::Event| matches!(event, egui::Event::Paste(_));
            (i.events.iter().any(|event| matches!(event, egui::Event::Copy)), i.events.iter().any(paste))
        });
        if copy || key(Modifiers::COMMAND, Key::C) {
            self.clip = self.tabs.list().iter().filter(|it| self.tabs.picked.contains(&it.id)).cloned().collect();
        }
        if insert || key(Modifiers::COMMAND, Key::V) {
            let copies = self.clip.clone();
            self.paste(&copies, env.now);
        }
        if self.tabs.picked.is_empty() {
            return;
        }
        if self.tabs.picked.len() == 1
            && key(Modifiers::NONE, Key::R)
            && let Some(id) = self.tabs.picked.first().cloned()
        {
            self.rotate(&id, env.now);
        }
        if key(Modifiers::NONE, Key::Delete) {
            let ids = self.tabs.picked.clone();
            self.delete(&ids, env.now);
        }
        for (arrow, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            let grow = key(Modifiers::SHIFT, arrow);
            if grow || key(Modifiers::NONE, arrow) {
                self.pop = Pop::None;
                self.tabs.nudge(dx, dy, grow);
            }
        }
    }
}

pub(super) fn ghost(painter: &Painter, rect: Rect, color: Color32, free: bool) {
    let ground = faint(color, if free { 0.13 } else { 0.17 });
    paint::frame(painter, rect, 4.0, ground, Stroke::new(2.0, color));
}
