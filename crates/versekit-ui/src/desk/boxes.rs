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

//! What opens over the desk: menus, the window of elements, the settings of one element, the simulator and the short
//! notes below.

use std::collections::{BTreeSet, HashMap};

use egui::{
    Align2, Area, Color32, Context, CornerRadius, CursorIcon, Id, Key, Order, Pos2, Rect, Response, Role, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::Value;

use super::draw::{Colors, js_round};
use super::edit::{Drag, ghost};
use super::page::{Desk, Env, shadow};
use super::paint::{self, Push, Tints, Tool, faint, medium, semi, symbol, tint, wide, write};
use super::raster::Wanted;
use super::state::{Answer, BODY, Def, Item, data, def, defs, face_keys, known};
use super::tabs::{AUTO, BASE, Room, min_of, rot_step};
use super::words::{russian, tr};

pub(super) enum Pop {
    None,
    Menu(Menu),
    Picker(Picker),
    Props(Props),
    Share(super::share::Share),
}

pub(super) struct Menu {
    /// What was clicked.
    by: Rect,
    rows: Vec<Row>,
    head: String,
}

/// What a row of a menu does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Do {
    Go(usize),
    Pin(String),
    Sit(String),
    DropSit,
    Rename(usize),
    Copy(usize),
    Default(usize),
    Remove(usize),
    Export,
    Import,
}

pub(super) struct Row {
    text: String,
    act: Do,
    icon: Option<&'static str>,
    note: String,
}

impl Row {
    pub(super) fn new(text: &str, act: Do) -> Row {
        Row { text: text.into(), act, icon: None, note: String::new() }
    }

    pub(super) fn ticked(self, on: bool) -> Row {
        Row { icon: on.then_some(paint::CHECK), ..self }
    }

    pub(super) fn icon(self, icon: &'static str) -> Row {
        Row { icon: Some(icon), ..self }
    }

    fn note(self, note: &str) -> Row {
        Row { note: note.into(), ..self }
    }
}

pub(super) struct Picker {
    /// The place chosen by its "+"; none from the row above.
    room: Option<Room>,
    by: Rect,
    cat: String,
    words: String,
    first: bool,
    /// The pictures of the cards as they were when the window opened.
    cards: HashMap<&'static str, String>,
}

pub(super) struct Props {
    id: String,
    /// The property changed last: a slider that moves is one step back, not a hundred.
    last: String,
    label: String,
    sizes: [String; 2],
    open: Option<&'static str>,
    height: f32,
    at: Option<Pos2>,
}

#[derive(Default)]
pub(super) struct SimPanel {
    pub open: bool,
    fold: bool,
    /// Where the player put it, from the corner of the desk.
    at: Option<Vec2>,
    height: f32,
}

const PALETTE: [&str; 6] = ["#e2edf3", "#4cc3e6", "#9ce430", "#ffb43a", "#ff6a5e", "#b69cff"];
const WIDTH: f32 = 344.0;

fn millimetres(size: [f64; 2]) -> String {
    format!("{} × {} мм", size[0] * 10.0, size[1] * 10.0)
}

pub(super) fn ground(ui: &Ui, rect: Rect, radius: u8, t: &Tints) {
    ui.painter().add(shadow(rect, radius, 18, 50, 0xcc));
    paint::frame(ui.painter(), rect, f32::from(radius), t.pop, Stroke::new(1.0, t.line2));
}

/// Opens an area over the desk of exactly `rect`, which keeps clicks from what lies under it.
pub(super) fn over<R>(ctx: &Context, id: &str, order: Order, rect: Rect, show: impl FnOnce(&mut Ui) -> R) -> R {
    let area = Area::new(Id::unique(id)).order(order).fixed_pos(rect.min).constrain(false).fade_in(false);
    area.show(ctx, |ui| {
        ui.set_clip_rect(ui.ctx().content_rect());
        ui.allocate_rect(rect, Sense::click_and_drag());
        show(ui)
    })
    .inner
}

impl Desk {
    pub(super) fn menu(&mut self, by: Rect, rows: Vec<Row>, head: &str) {
        self.pop = Pop::Menu(Menu { by, rows, head: head.into() });
    }

    pub(super) fn sit_menu(&mut self, by: Rect) {
        let tab = self.tabs.tab();
        let own = |key: &str| tab.sit.contains_key(key);
        let sits = &data().sits;
        if self.tabs.edit {
            let sit = &self.tabs.sit;
            let row = |(key, name): &(String, String)| {
                let note = if key == BASE {
                    ""
                } else if own(key) {
                    "своя"
                } else {
                    "как обычно"
                };
                Row::new(name, Do::Sit(key.clone())).ticked(key == sit).note(note)
            };
            let mut rows: Vec<Row> = sits.iter().map(row).collect();
            if sit != BASE && own(sit) {
                rows.push(Row::new("Вернуть как обычно", Do::DropSit).icon(paint::RESET));
            }
            self.menu(by, rows, "Раскладка для ситуации");
        } else {
            let mut rows = vec![Row::new("Авто", Do::Pin(AUTO.into())).ticked(tab.pin == AUTO).note("по игре")];
            for (key, name) in sits.iter().filter(|(key, _)| key == BASE || own(key)) {
                rows.push(Row::new(name, Do::Pin(key.clone())).ticked(tab.pin == *key));
            }
            self.menu(by, rows, "Ситуация");
        }
    }

    pub(super) fn tab_menu(&mut self, by: Rect, at: usize) {
        let mut rows = vec![
            Row::new("Переименовать", Do::Rename(at)).icon(paint::PENCIL),
            Row::new("Копировать", Do::Copy(at)).icon(paint::COPY),
        ];
        if self.tabs.is_shipped(at) {
            rows.push(Row::new("Вернуть по умолчанию", Do::Default(at)).icon(paint::RESET));
        }
        if self.tabs.saved.tabs.len() > 1 {
            rows.push(Row::new("Удалить", Do::Remove(at)).icon(paint::TRASH));
        }
        self.menu(by, rows, "");
    }

    pub(super) fn run(&mut self, act: Do, env: &Env) {
        self.pop = Pop::None;
        match act {
            // They need the window, see the menu.
            Do::Export | Do::Import => {}
            Do::Go(at) => self.go(at, env.now),
            Do::Pin(sit) => self.tabs.tab_mut().pin = sit,
            Do::Sit(sit) => {
                self.tabs.sit = sit;
                self.tabs.picked.clear();
                self.tabs.deep.clear();
            }
            Do::DropSit => self.tabs.drop_sit(),
            Do::Rename(at) => self.naming = Some((at, self.tabs.saved.tabs[at].name.clone(), true)),
            Do::Copy(at) => self.tabs.copy_tab(at),
            Do::Default(at) => {
                let name = self.tabs.saved.tabs[at].name.clone();
                self.tabs.restore(at);
                self.say_below(format!("Вкладка «{name}» возвращена по умолчанию"), true, env.now);
            }
            Do::Remove(at) => {
                let name = self.tabs.saved.tabs[at].name.clone();
                self.tabs.remove_tab(at);
                self.say_below(format!("Вкладка «{name}» удалена"), true, env.now);
            }
        }
    }

    pub(super) fn name_field(&mut self, ui: &mut Ui, env: &Env, rect: Rect) {
        let Some((at, text, first)) = &mut self.naming else { return };
        let t = &env.tints;
        paint::frame(ui.painter(), rect, 5.0, t.field, Stroke::new(1.0, t.acc));
        let field = TextEdit::singleline(text).char_limit(24).font(semi(15.0)).text_color(t.text);
        let response = written(ui, rect, field, "Название вкладки", t);
        if std::mem::take(first) {
            response.request_focus();
            select_all(ui.ctx(), response.id, text.chars().count());
        } else if response.lost_focus() || !response.has_focus() {
            let (at, text) = (*at, std::mem::take(text));
            self.naming = None;
            if !ui.input(|i| i.key_pressed(Key::Escape)) {
                self.tabs.rename(at, &text);
            }
        }
    }

    pub(super) fn toast(&mut self, ctx: &Context, env: &Env) {
        let Some(toast) = self.toast.as_ref().filter(|toast| toast.until > env.now) else {
            self.toast = None;
            return;
        };
        let (text, undo) = (toast.text.clone(), toast.undo);
        let t = &env.tints;
        // Dark letters on a light ground come out heavier than light ones.
        let ink = faint(t.bg, 0.88);
        let painter = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("desk-toast")));
        let button = if undo { wide(&painter, "Отменить", semi(14.0)) + 12.0 } else { 0.0 };
        let written = paint::line(&painter, &text, semi(14.0), ink, env.page.width() * 0.8 - 32.0 - button);
        let size = vec2(written.size().x + 32.0 + button, 37.0);
        // In the middle of the window, with the menu.
        let middle = ctx.content_rect().center().x.max(env.page.left() + size.x / 2.0 + 8.0);
        let rect = Rect::from_min_size(pos2(middle - size.x / 2.0, env.page.bottom() - 18.0 - size.y), size);
        painter.add(shadow(rect, 8, 10, 30, 0xaa));
        paint::frame(&painter, rect, 8.0, t.text, Stroke::NONE);
        painter.galley(pos2(rect.left() + 16.0, rect.center().y - written.size().y / 2.0), written, ink);
        ctx.accesskit_node_builder(Id::unique("desk-toast"), |node| node.set_label(&*tr(&text)));
        if undo {
            let place =
                Rect::from_min_max(pos2(rect.right() - 16.0 - button + 12.0, rect.top()), rect.max - vec2(16.0, 0.0));
            // Written with the ground: an area of its own may come to lie under it.
            write(&painter, place.center(), Align2::CENTER_CENTER, "Отменить", semi(14.0), ink);
            painter.hline(place.x_range(), place.center().y + 8.0, Stroke::new(1.0, ink));
            let clicked = over(ctx, "desk-toast-undo", Order::Tooltip, place, |ui| {
                paint::area(ui, ui.scope_id().with("undo"), place, "Отменить", t).clicked()
            });
            if clicked {
                self.toast = None;
                self.pop = Pop::None;
                self.tabs.undo();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    pub(super) fn boxes(&mut self, ctx: &Context, env: &Env, party: &mut dyn FnMut(&mut Ui, &str, bool)) {
        self.answered(env);
        if self.panel.open && self.sim.on {
            self.sim_box(ctx, env, party);
        }
        match std::mem::replace(&mut self.pop, Pop::None) {
            Pop::None => {}
            Pop::Menu(menu) => self.menu_box(ctx, env, menu),
            Pop::Picker(picker) => self.picker_box(ctx, env, picker),
            Pop::Props(props) => self.props_box(ctx, env, props),
            Pop::Share(share) => self.share_box(ctx, env, share),
        }
    }

    fn menu_box(&mut self, ctx: &Context, env: &Env, menu: Menu) {
        let t = &env.tints;
        let painter = ctx.debug_painter();
        let row_width = |row: &Row| {
            let note = if row.note.is_empty() { 0.0 } else { wide(&painter, &row.note, medium(12.0)) + 10.0 };
            wide(&painter, &row.text, medium(14.0)) + note + 20.0 + 30.0 + 14.0
        };
        let width = menu.rows.iter().map(row_width).fold(210.0, f32::max).ceil();
        let head = if menu.head.is_empty() { 0.0 } else { 27.5 };
        let size = vec2(width, 14.0 + head + menu.rows.len() as f32 * 34.0);
        let x = menu.by.left().min(env.page.right() - size.x - 8.0).max(env.page.left() + 8.0);
        let rect = Rect::from_min_size(pos2(x, menu.by.bottom() + 6.0), size);
        let chosen = over(ctx, "desk-menu", Order::Foreground, rect, |ui| {
            ground(ui, rect, 10, t);
            let mut y = rect.top() + 7.0;
            if head > 0.0 {
                let at = pos2(rect.left() + 17.0, y + 6.0 + 8.8);
                write(ui.painter(), at, Align2::LEFT_CENTER, &menu.head, medium(13.0), t.mute);
                y += head;
            }
            let mut chosen = None;
            for (at, row) in menu.rows.iter().enumerate() {
                let place = Rect::from_min_size(pos2(rect.left() + 7.0, y), vec2(width - 14.0, 34.0));
                let response = paint::area(ui, ui.scope_id().with(at), place, &row.text, t);
                if response.hovered() {
                    paint::frame(ui.painter(), place, 6.0, t.sel, Stroke::NONE);
                }
                let middle = place.center().y;
                if let Some(icon) = row.icon {
                    symbol(ui.painter(), pos2(place.left() + 20.0, middle), icon, 20.0, t.text);
                }
                let words = pos2(place.left() + 40.0, middle - 1.0);
                write(ui.painter(), words, Align2::LEFT_CENTER, &row.text, medium(14.0), t.text);
                let note = pos2(place.right() - 10.0, middle - 1.0);
                write(ui.painter(), note, Align2::RIGHT_CENTER, &row.note, medium(12.0), t.mute);
                if response.clicked() {
                    chosen = Some(row.act.clone());
                }
                y += 34.0;
            }
            chosen
        });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.latest_pos().is_some_and(|at| !rect.contains(at) && !menu.by.contains(at))
        });
        match chosen {
            Some(Do::Export) => self.share(menu.by),
            Some(Do::Import) => self.fetch(ctx, menu.by),
            Some(act) => self.run(act, env),
            None if outside => {}
            None => self.pop = Pop::Menu(menu),
        }
    }

    // The window of elements.

    pub(super) fn pick(&mut self, room: Option<Room>, by: Rect) {
        self.pop = Pop::Picker(Picker {
            room,
            by,
            cat: "fit".into(),
            words: String::new(),
            first: true,
            cards: HashMap::new(),
        });
    }

    /// The size an element takes in the chosen place, and where; none where it does not fit.
    fn fits(&self, d: &Def, room: Option<Room>) -> Option<Room> {
        if let Some(room) = room {
            let fits = room.w >= d.min[0] && room.h >= d.min[1];
            return fits.then(|| Room { x: room.x, y: room.y, w: d.size[0].min(room.w), h: d.size[1].min(room.h) });
        }
        let tab = self.tabs.tab();
        if d.deco() {
            let (w, h) = (d.size[0].min(tab.cols), d.size[1].min(tab.rows));
            let middle = |all: f64, own: f64| self.tabs.snap((all - own) / 2.0);
            return Some(Room { x: middle(tab.cols, w), y: middle(tab.rows, h), w, h });
        }
        [d.size, d.min].into_iter().find_map(|[w, h]| self.tabs.spot(w, h).map(|(x, y)| Room { x, y, w, h }))
    }

    fn picker_box(&mut self, ctx: &Context, env: &Env, mut picker: Picker) {
        if matches!(self.drag, Drag::Card { moved: true, .. }) {
            self.pop = Pop::Picker(picker);
            return;
        }
        let t = &env.tints;
        let size = vec2(760.0f32.min(env.page.width() - 16.0), 560.0f32.min(env.page.height() - 24.0));
        let mut by = picker.by;
        if let Some(room) = picker.room {
            let part = env.place(Room { w: room.w.min(12.0), h: room.h.min(7.0), ..room });
            ghost(&ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::unique("desk-target"))), part, t.acc, true);
            by = part;
        }
        let rect = Rect::from_min_size(paint::beside(env.page, by, size), size);
        let kind = self.tabs.tab().kind.clone();
        let there: BTreeSet<&str> = self.tabs.list().iter().map(|it| it.t.as_str()).collect();
        let fit = data().fit.get(&kind).or_else(|| data().fit.get("own"));
        let in_cat = |cat: &str| -> Vec<&'static Def> {
            if cat == "fit" {
                let all = fit.into_iter().flatten().filter_map(|id| known(id));
                return all.filter(|d| d.deco() || !there.contains(d.id.as_str())).collect();
            }
            defs().iter().filter(|d| d.cat == cat).collect()
        };
        let mut close = false;
        let mut taken = None;
        let mut said = None;
        let mut drag = None;
        let mut wanted: Vec<Wanted> = Vec::new();
        over(ctx, "desk-picker", Order::Foreground, rect, |ui| {
            ground(ui, rect, 10, t);
            // The search above.
            let bar = Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(size.x, 54.0));
            let field =
                Rect::from_min_max(bar.min + vec2(13.0, 8.5), pos2(bar.right() - 13.0 - 36.0 - 10.0, bar.top() + 44.5));
            paint::frame(ui.painter(), field, 7.0, t.field, Stroke::new(1.0, t.line2));
            let edit = TextEdit::singleline(&mut picker.words)
                .font(medium(14.0))
                .text_color(t.text)
                .hint_text(egui::RichText::new(tr("Поиск")).font(medium(14.0)).color(t.mute));
            let search = written(ui, field, edit, "Поиск элемента", t);
            if std::mem::take(&mut picker.first) {
                search.request_focus();
            }
            if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
            let at = pos2(bar.right() - 13.0 - 36.0, bar.center().y);
            close |= Tool::icon(paint::CROSS, "Закрыть").show(ui, ui.scope_id().with("close"), at, t).clicked();
            ui.painter().hline(bar.x_range().shrink(1.0), bar.bottom() - 0.5, Stroke::new(1.0, t.line));
            // The kinds on the left.
            let left = Rect::from_min_max(
                pos2(rect.left() + 1.0, bar.bottom()),
                pos2(rect.left() + 178.0, rect.bottom() - 1.0),
            );
            ui.painter().vline(left.right(), left.y_range(), Stroke::new(1.0, t.line));
            let words = picker.words.trim().to_lowercase();
            let mut y = left.top() + 8.0;
            for (key, name) in &data().cats {
                let place = Rect::from_min_size(pos2(left.left() + 8.0, y), vec2(161.0, 36.0));
                let response = paint::area(ui, ui.scope_id().with(("cat", key)), place, name, t);
                let on = words.is_empty() && picker.cat == *key;
                if on {
                    paint::frame(ui.painter(), place, 6.0, t.sel, Stroke::NONE);
                }
                let ink = if on || response.hovered() { t.text } else { t.mute };
                let middle = place.center().y;
                write(ui.painter(), pos2(place.left() + 10.0, middle), Align2::LEFT_CENTER, name, medium(14.0), ink);
                let count = in_cat(key).len().to_string();
                let at = pos2(place.right() - 10.0, middle);
                write(ui.painter(), at, Align2::RIGHT_CENTER, &count, medium(12.0), ink.gamma_multiply(0.8));
                if response.clicked() {
                    picker.cat = key.clone();
                    picker.words.clear();
                }
                y += 36.0;
            }
            // The cards.
            let cat_name = |d: &Def| data().cats.iter().find(|(key, _)| *key == d.cat).map_or("", |(_, name)| name);
            let words = picker.words.trim().to_lowercase();
            let list = if words.is_empty() {
                in_cat(&picker.cat)
            } else {
                let hit = |d: &&Def| format!("{} {}", tr(&d.name), tr(cat_name(d))).to_lowercase().contains(&words);
                defs().iter().filter(|d| !d.cat.is_empty()).filter(hit).collect()
            };
            let grouped = words.is_empty() && picker.cat == "decor";
            let right = Rect::from_min_max(pos2(left.right() + 1.0, bar.bottom()), rect.max - vec2(1.0, 1.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(right).id_salt("cards"));
            inner.set_clip_rect(right);
            let salt = (picker.cat.clone(), words.clone());
            let scrolls = bar_of_scrolling(&mut inner, t);
            ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(&mut inner, |ui| {
                let origin = ui.cursor().min + vec2(12.0, 12.0);
                // The bar takes its room only where there is something to scroll.
                let full = list.len().div_ceil(3) as f32 * 152.0 + 14.0 > right.height() || grouped;
                let width = (right.width() - 24.0 - 20.0 - if full { scrolls } else { 0.0 }) / 3.0;
                if list.is_empty() {
                    let text = if words.is_empty() {
                        "Всё подходящее уже на вкладке"
                    } else {
                        "Ничего не найдено"
                    };
                    let at = pos2(right.center().x, origin.y + 40.0);
                    write(ui.painter(), at, Align2::CENTER_CENTER, text, medium(14.0), t.mute);
                }
                let (mut column, mut y, mut group) = (0, origin.y, "");
                for d in list {
                    let own = d.group.as_deref().unwrap_or("");
                    if grouped && own != group {
                        if column > 0 {
                            y += 152.0;
                        }
                        (column, group) = (0, own);
                        let at = pos2(origin.x, y + 4.0 + 8.8);
                        write(ui.painter(), at, Align2::LEFT_CENTER, own, semi(13.0), t.mute);
                        y += 31.5;
                    }
                    let place =
                        Rect::from_min_size(pos2(origin.x + column as f32 * (width + 10.0), y), vec2(width, 142.0));
                    column += 1;
                    if column == 3 {
                        (column, y) = (0, y + 152.0);
                    }
                    if !place.intersects(right) {
                        continue;
                    }
                    let room = self.fits(d, picker.room);
                    let id = ui.scope_id().with(("card", &d.id));
                    let response =
                        ui.interact(place, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr(&d.name)));
                    let edge = if response.hovered() { t.acc } else { t.line };
                    let dim = if room.is_some() { 1.0 } else { 0.45 };
                    paint::frame(
                        ui.painter(),
                        place,
                        8.0,
                        t.field.gamma_multiply(dim),
                        Stroke::new(1.0, edge.gamma_multiply(dim)),
                    );
                    // The picture of the element as it would stand on the desk.
                    let (w, h) = (d.size[0] * env.cell.0 - 8.0, d.size[1] * env.cell.1 - 8.0);
                    let svg = picker.cards.entry(d.id.as_str()).or_insert_with(|| {
                        let it = Item { t: d.id.clone(), w: d.size[0], h: d.size[1], ..Item::default() };
                        self.with_cx(ctx, env, true, |cx| cx.render(&it, w, h))
                    });
                    let view = vec2((w as f32).min(150.0).min(width - 18.0), (h as f32).min(75.0));
                    let k = (view.x / w as f32).min(view.y / h as f32);
                    let shown = vec2(w as f32 * k, h as f32 * k);
                    let pixels = [shown.x, shown.y].map(|v| ((v * env.scale).round() as usize).max(1));
                    let key = format!("card-{}", d.id);
                    wanted.push(Wanted { key: key.clone(), svg: svg.clone(), size: [w, h], pixels });
                    if let Some(texture) = self.card_picture(&key) {
                        let middle = pos2(place.center().x, place.top() + 1.0 + 45.9);
                        let at = paint::snapped(ui.painter(), middle - shown / 2.0);
                        let size = vec2(pixels[0] as f32, pixels[1] as f32) / env.scale;
                        let tint = Color32::WHITE.gamma_multiply(dim);
                        paint::show(ui.painter(), texture, Rect::from_min_size(at, size), tint);
                    }
                    let line = place.bottom() - 49.0;
                    ui.painter().hline(place.x_range().shrink(1.0), line, Stroke::new(1.0, t.line.gamma_multiply(dim)));
                    let note = match &room {
                        None => format!("Нужно {}", millimetres(d.min)),
                        Some(_) if !d.deco() && there.contains(d.id.as_str()) => "Уже на вкладке".into(),
                        Some(_) => millimetres(d.size),
                    };
                    for (text, font, ink, y) in
                        [(d.name.as_str(), semi(14.0), t.text, 16.0), (note.as_str(), medium(12.0), t.mute, 33.5)]
                    {
                        let ink = ink.gamma_multiply(dim);
                        let words = paint::line(ui.painter(), text, font, ink, width - 22.0);
                        let at = pos2(place.left() + 11.0, line + y - words.size().y / 2.0);
                        ui.painter().galley(at, words, ink);
                    }
                    if response.clicked() {
                        match room {
                            Some(room) => taken = Some((d.id.as_str(), room)),
                            None => {
                                let what = if picker.room.is_none() {
                                    "На вкладке нет места"
                                } else {
                                    "Здесь мало места"
                                };
                                said = Some(format!("{what}: нужно {}", millimetres(d.min)));
                            }
                        }
                    }
                    if response.drag_started()
                        && let Some(start) = ui.input(|i| i.pointer.press_origin())
                    {
                        drag = Some(Drag::Card { kind: d.id.as_str(), start, moved: false });
                    }
                }
                let end = if column > 0 { y + 152.0 } else { y };
                ui.allocate_rect(
                    Rect::from_min_max(ui.cursor().min, pos2(ui.max_rect().right(), end + 2.0)),
                    Sense::hover(),
                );
            });
        });
        self.card_pictures(ctx, wanted);
        if let Some(text) = said {
            self.say_below(text, false, env.now);
        }
        if let Some(drag) = drag {
            self.drag = drag;
        }
        match taken {
            Some((kind, room)) => {
                self.drag = Drag::None;
                self.tabs.add(kind, room);
            }
            None if close => {}
            None => self.pop = Pop::Picker(picker),
        }
    }

    // The settings of one element.

    pub(super) fn settings_of(&mut self, id: &str) {
        let Some(it) = self.tabs.find(id) else { return };
        let d = it.def();
        let label = if d.kind == "decor" {
            it.text("label").unwrap_or(match it.t.as_str() {
                "title" => "Заголовок",
                "tag" => "Метка",
                "section" => "Раздел",
                _ => "",
            })
        } else {
            it.label()
        };
        let props = Props {
            id: id.into(),
            last: String::new(),
            label: label.into(),
            sizes: [it.w, it.h].map(|v| (v * 10.0).to_string()),
            open: None,
            height: 0.0,
            at: None,
        };
        self.tabs.picked = BTreeSet::from([id.to_string()]);
        self.pop = Pop::Props(props);
    }

    fn props_box(&mut self, ctx: &Context, env: &Env, mut props: Props) {
        let Some(it) = self.tabs.find(&props.id).cloned() else { return };
        let d = it.def();
        let t = &env.tints;
        let most = env.page.height() - 16.0;
        let height = if props.height == 0.0 { 420.0 } else { props.height };
        let size = vec2(WIDTH, height.min(most));
        // The window stays where it opened, but for what it grew.
        let first = props.height == 0.0;
        let by = env.place(Room::of(&it));
        let at = props.at.unwrap_or_else(|| paint::beside(env.page, by, size));
        let at = pos2(at.x, at.y.min(env.page.bottom() - 8.0 - size.y).max(env.page.top() + 8.0));
        let rect = Rect::from_min_size(at, size);
        let mut changes: Vec<(String, Option<Value>)> = Vec::new();
        let mut act = None;
        let mut end = 0.0;
        over(ctx, "desk-props", Order::Foreground, rect, |ui| {
            if first {
                ui.set_invisible();
            }
            ground(ui, rect, 10, t);
            let room = rect.shrink(1.0);
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).id_salt("props"));
            inner.set_clip_rect(room);
            ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| {
                let top = ui.cursor().min;
                let mut sheet = Sheet {
                    t,
                    colors: &env.colors,
                    left: top.x + 14.0,
                    y: top.y + 12.0,
                    open: &mut props.open,
                    out: &mut changes,
                };
                act = sheet.fill(ui, &it, d, &mut props.label, &mut props.sizes);
                end = sheet.y - 7.0 + 14.0 - top.y;
                ui.allocate_rect(Rect::from_min_size(top, vec2(ui.max_rect().width(), end)), Sense::hover());
            });
        });
        if (props.height - end - 2.0).abs() > 0.5 {
            props.height = end + 2.0;
            ctx.request_discard("the settings of an element");
        } else {
            props.at = Some(at);
        }
        for (key, value) in changes {
            if props.last != key {
                self.tabs.note();
                props.last = key.clone();
            }
            self.tabs.alter(&props.id, |it| {
                if key == "t" {
                    if let Some(kind) = value.as_ref().and_then(Value::as_str) {
                        it.t = kind.into();
                    }
                } else {
                    it.set(&key, value);
                }
            });
        }
        let id = props.id.clone();
        match act {
            Some(Act::Close) => {}
            Some(Act::Turn) => {
                if let Some(said) = self.tabs.rotate(&id) {
                    self.say_below(said, false, env.now);
                }
                if let Some(it) = self.tabs.find(&id) {
                    props.sizes = [it.w, it.h].map(|v| (v * 10.0).to_string());
                }
                props.last.clear();
                self.pop = Pop::Props(props);
            }
            Some(Act::Lift(up)) => {
                self.tabs.lift(&id, up);
                props.last.clear();
                self.pop = Pop::Props(props);
            }
            Some(Act::Copy) => {
                if let Some(it) = self.tabs.find(&id).cloned() {
                    self.paste(&[it], env.now);
                }
            }
            Some(Act::Delete) => self.delete(&BTreeSet::from([id]), env.now),
            Some(Act::Size(side, text)) => {
                let least = min_of(&it);
                let typed = text.trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
                let v = self.tabs.snap(typed / 10.0).max(least[side]);
                let mut room = Room::of(&it);
                if side == 0 {
                    room.w = v
                } else {
                    room.h = v
                }
                if !self.tabs.inside(room) || !self.tabs.free(room, &it.t, &BTreeSet::from([id.clone()])) {
                    self.say_below("Не помещается: рядом занято", false, env.now);
                } else if room != Room::of(&it) {
                    self.tabs.resize(&id, room);
                    props.last.clear();
                }
                if let Some(it) = self.tabs.find(&id) {
                    props.sizes = [it.w, it.h].map(|v| (v * 10.0).to_string());
                }
                self.pop = Pop::Props(props);
            }
            None => self.pop = Pop::Props(props),
        }
    }

    // The simulator.

    fn sim_box(&mut self, ctx: &Context, env: &Env, party: &mut dyn FnMut(&mut Ui, &str, bool)) {
        let t = &env.tints;
        let height = if self.panel.fold {
            44.0
        } else if self.panel.height == 0.0 {
            560.0
        } else {
            self.panel.height
        };
        let most = env.page.height() - 24.0;
        let size = vec2(378.0, height.min(most));
        let first = self.panel.height == 0.0 && !self.panel.fold;
        let at = match self.panel.at {
            Some(at) => env.page.min + at,
            None => pos2(env.page.right() - 390.0, env.page.bottom() - size.y - 12.0),
        };
        let at = pos2(
            at.x.min(env.page.right() - 200.0).max(env.page.left()),
            at.y.min(env.page.bottom() - 42.0).max(env.page.top()),
        );
        let rect = Rect::from_min_size(at, size);
        let mut end = 0.0;
        over(ctx, "desk-sim", Order::Middle, rect, |ui| {
            if first {
                ui.set_invisible();
            }
            ground(ui, rect, 10, t);
            let head = Rect::from_min_size(rect.min, vec2(size.x, 43.0));
            let handle = ui.interact(head, ui.scope_id().with("head"), Sense::drag()).on_hover_cursor(CursorIcon::Move);
            if handle.dragged() {
                self.panel.at = Some(at - env.page.min + handle.drag_delta());
            }
            symbol(ui.painter(), pos2(rect.left() + 25.0, head.center().y), paint::FLASK, 20.0, t.text);
            let title = if self.panel.fold {
                format!("{}: {}", self.sim.scene().name, self.sim.now().title)
            } else {
                "Симулятор".into()
            };
            let words = paint::line(ui.painter(), &title, semi(14.0), t.text, size.x - 43.0 - 90.0);
            let middle = head.center().y;
            ui.painter().galley(pos2(rect.left() + 43.0, middle - words.size().y / 2.0), words, t.text);
            let close = pos2(rect.right() - 7.0 - 36.0, middle);
            if Tool::icon(paint::CROSS, "Закрыть панель").show(ui, ui.scope_id().with("x"), close, t).clicked()
            {
                self.panel.open = false;
            }
            if Tool::icon(paint::DOWN, "Свернуть")
                .show(ui, ui.scope_id().with("fold"), close - vec2(44.0, 0.0), t)
                .clicked()
            {
                self.panel.fold = !self.panel.fold;
            }
            if self.panel.fold {
                return;
            }
            ui.painter().hline(head.x_range().shrink(1.0), head.bottom() - 0.5, Stroke::new(1.0, t.line));
            let room = Rect::from_min_max(head.left_bottom() + vec2(1.0, 0.0), rect.max - vec2(1.0, 1.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).id_salt("sim"));
            inner.set_clip_rect(room);
            bar_of_scrolling(&mut inner, t);
            ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| {
                let top = ui.cursor().min;
                let bottom = self.sim_rows(ui, env, top + vec2(14.0, 10.0));
                ui.allocate_rect(
                    Rect::from_min_size(top, vec2(ui.max_rect().width(), bottom + 8.0 - top.y)),
                    Sense::hover(),
                );
                ui.collapsing(versekit_core::language::t("hk_party_sim"), |ui| party(ui, "partySimulator", true));
                end = ui.min_rect().bottom() + 8.0 - top.y;
            });
        });
        if !self.panel.fold && end > 0.0 && (self.panel.height - end - 44.0).abs() > 0.5 {
            self.panel.height = end + 44.0;
            ctx.request_discard("the panel of the simulator");
        }
    }

    fn sim_rows(&mut self, ui: &mut Ui, env: &Env, at: Pos2) -> f32 {
        let t = &env.tints;
        let mut chips = Chips { t, left: at.x, y: at.y };
        let scenes = &data().scenes;
        let mut groups: Vec<&str> = Vec::new();
        for scene in scenes {
            if !groups.contains(&scene.group.as_str()) {
                groups.push(&scene.group);
            }
        }
        for group in groups {
            let own: Vec<usize> = (0..scenes.len()).filter(|at| scenes[*at].group == group).collect();
            let list = own.iter().map(|at| (scenes[*at].name.clone(), *at == self.sim.scene)).collect();
            if let Some(chosen) = chips.group(ui, group, list) {
                self.sim.s.link = true;
                self.sim.set_scene(own[chosen], 0, &mut self.watch);
                self.sim.play = true;
            }
        }
        // Play, repeat and how fast.
        let middle = chips.y + 17.0;
        let mut x = at.x;
        let (icon, name) = if self.sim.play { (paint::PAUSE, "Пауза") } else { (paint::PLAY, "Пуск") };
        if Tool::icon(icon, name).show(ui, ui.scope_id().with("play"), pos2(x, middle), t).clicked() {
            if !self.sim.play && self.sim.t >= self.sim.now().dur {
                self.sim.set_scene(self.sim.scene, 0, &mut self.watch);
            }
            self.sim.play = !self.sim.play;
        }
        x += 42.0;
        let again = Tool { lit: self.sim.repeat, ..Tool::icon(paint::LOOP, "Повторять") };
        if again.show(ui, ui.scope_id().with("repeat"), pos2(x, middle), t).clicked() {
            self.sim.repeat = !self.sim.repeat;
        }
        x += 42.0;
        for rate in [0.25, 0.5, 1.0, 2.0, 4.0] {
            let text = format!("{rate}×").replace('.', if russian() { "," } else { "." });
            let (response, width) = chip(ui, t, pos2(x, middle - 14.0), &text, self.sim.rate == rate);
            if response.clicked() {
                self.sim.rate = rate;
            }
            x += width + 6.0;
        }
        chips.y += 34.0 + 9.0;
        let bar = Rect::from_min_size(pos2(at.x, chips.y), vec2(348.0, 6.0));
        paint::frame(ui.painter(), bar, 3.0, t.line, Stroke::NONE);
        let share = (self.sim.t / self.sim.now().dur).clamp(0.0, 1.0) as f32;
        let done = Rect::from_min_size(bar.min, vec2(bar.width() * share, 6.0));
        ui.painter().with_clip_rect(done.intersect(ui.clip_rect())).rect_filled(bar, CornerRadius::same(3), t.warn);
        chips.y += 6.0 + 9.0;
        // The steps of the scene, at most 150 points high.
        let steps = &self.sim.scene().steps;
        let tall = (steps.len() as f32 * 27.0 - 1.0).min(150.0);
        let place = Rect::from_min_size(pos2(at.x, chips.y), vec2(348.0, tall));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("steps"));
        inner.set_clip_rect(place.intersect(ui.clip_rect()));
        ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| {
            let top = ui.cursor().min;
            for (i, step) in steps.iter().enumerate() {
                let row = Rect::from_min_size(top + vec2(0.0, i as f32 * 27.0), vec2(348.0, 26.0));
                let text = format!("{}. {}", i + 1, step.title);
                let response = paint::area(ui, ui.scope_id().with(i), row, &text, t);
                let on = i == self.sim.step;
                let (fill, ink) = match () {
                    () if on => (Color32::from_rgb(0x3b, 0x2d, 0x10), Color32::from_rgb(0xff, 0xe4, 0xae)),
                    () if response.hovered() => (t.sel, t.mute),
                    () => (Color32::TRANSPARENT, t.mute),
                };
                paint::frame(ui.painter(), row, 5.0, fill, Stroke::NONE);
                let words = paint::line(ui.painter(), &text, medium(13.0), ink, 332.0);
                ui.painter().galley(pos2(row.left() + 8.0, row.center().y - words.size().y / 2.0), words, ink);
                if response.clicked() {
                    self.sim.set_scene(self.sim.scene, i, &mut self.watch);
                }
            }
            ui.allocate_rect(Rect::from_min_size(top, vec2(348.0, steps.len() as f32 * 27.0 - 1.0)), Sense::hover());
        });
        chips.y += tall + 9.0;
        self.sim_events(ui, &mut chips);
        let scene = self.sim.scene();
        let there = self.tabs.saved.tabs.iter().position(|tab| tab.kind == scene.tab);
        if self.tabs.tab().kind != scene.tab
            && let Some(to) = there
        {
            let text = format!("Открыть вкладку «{}»", self.tabs.saved.tabs[to].name);
            let place = Rect::from_min_size(pos2(at.x, chips.y), vec2(348.0, 32.0));
            let response = paint::area(ui, ui.scope_id().with("open"), place, &text, t);
            let fill = if response.hovered() { t.sel2 } else { t.sel };
            paint::frame(ui.painter(), place, 7.0, fill, Stroke::new(1.0, t.line2));
            write(ui.painter(), place.center(), Align2::CENTER_CENTER, &text, medium(14.0), t.text);
            if response.clicked() {
                self.go(to, env.now);
            }
            chips.y += 32.0 + 9.0;
        }
        chips.y - 9.0
    }

    fn sim_events(&mut self, ui: &mut Ui, chips: &mut Chips) {
        let s = &self.sim.s;
        let down = s.n("sf") < 1.0 && s.n("sb") < 1.0;
        let few = s.n("hydrogen") < 15.0;
        let events = [
            ("Захват", s.on("lock")),
            ("Ракета", s.on("missile")),
            ("Сближение", s.on("near")),
            ("Щиты 0 %", down),
            ("Мало топлива", few),
            ("Корпус 100 %", false),
            ("Нет связи", !s.link),
            ("Игра запустилась", self.game_shown),
        ];
        let list = events.iter().map(|(name, on)| (name.to_string(), *on)).collect();
        if let Some(chosen) = chips.group(ui, "События", list) {
            let sim = &mut self.sim;
            let mut flip = |key: &str| {
                let on = !sim.s.on(key);
                sim.s.b.insert(key.into(), on);
            };
            match chosen {
                0 => flip("lock"),
                1 => flip("missile"),
                2 => flip("near"),
                3 => {
                    let to = if down { 100.0 } else { 0.0 };
                    self.watch.on = [true; 4];
                    for key in face_keys(4) {
                        sim.s.n.insert(key.to_string(), to);
                        sim.to.insert(key.to_string(), to);
                    }
                }
                4 => {
                    let to = if few { 90.0 } else { 8.0 };
                    sim.s.n.insert("hydrogen".into(), to);
                    sim.to.insert("hydrogen".into(), to);
                }
                5 => {
                    sim.to.insert("hull".into(), 100.0);
                }
                6 => sim.s.link = !sim.s.link,
                _ => self.game_shown = !self.game_shown,
            }
        }
        if !self.sim.s.in_ship() {
            let list = BODY.iter().zip(self.sim.s.inj).map(|((_, name, ..), tier)| {
                (if tier == 0 { name.to_string() } else { format!("{name} T{tier}") }, tier > 0)
            });
            if let Some(part) = chips.group(ui, "Травма", list.collect()) {
                let tier = &mut self.sim.s.inj[part];
                *tier = if *tier == 0 { 3 } else { *tier - 1 };
            }
        } else {
            let keys = face_keys(self.sim.faces());
            let name = |key: &str| match key {
                _ if keys.len() == 1 => "В щит",
                "sf" => "Спереди",
                "sb" => "Сзади",
                "sl" => "Слева",
                _ => "Справа",
            };
            let list = keys.iter().map(|key| (name(key).to_string(), false)).collect();
            if let Some(side) = chips.group(ui, "Попадание", list) {
                self.sim.strike(keys[side], 25.0, &mut self.watch);
            }
        }
        let faces = [(0, "Как у корабля"), (4, "4 стороны"), (2, "2 стороны"), (1, "Общий")];
        let list = faces.iter().map(|(count, name)| (name.to_string(), self.sim.faces == *count)).collect();
        if let Some(chosen) = chips.group(ui, "Щит", list) {
            self.sim.faces = faces[chosen].0;
        }
        let ships: Vec<Option<usize>> = std::iter::once(None).chain((0..4).map(Some)).collect();
        let name = |ship: &Option<usize>| match ship {
            Some(at) => data().ships[*at].split(' ').next().unwrap_or_default().to_string(),
            None => "По сцене".into(),
        };
        let list = ships.iter().map(|ship| (name(ship), self.sim.ship == *ship)).collect();
        if let Some(chosen) = chips.group(ui, "Корабль", list) {
            self.sim.ship = ships[chosen];
            if let Some(at) = ships[chosen]
                && !self.sim.s.vehicle()
            {
                self.sim.s.board(at);
            }
        }
        let answers = [
            (Answer::Ok, "Обычный"),
            (Answer::Refused, "Отказ"),
            (Answer::Silent, "Нет ответа"),
            (Answer::NoKey, "Нет клавиши"),
        ];
        let list = answers.iter().map(|(answer, name)| (name.to_string(), self.sim.answer == *answer)).collect();
        if let Some(chosen) = chips.group(ui, "Ответ игры", list) {
            self.sim.answer = answers[chosen].0;
        }
    }
}

/// A row of small buttons with its name on the left.
struct Chips<'a> {
    t: &'a Tints,
    left: f32,
    y: f32,
}

impl Chips<'_> {
    fn group(&mut self, ui: &mut Ui, name: &str, list: Vec<(String, bool)>) -> Option<usize> {
        // A long name takes a second line, as in the approved panel.
        let mut line_at = self.y + 6.0;
        for part in name.split(' ') {
            write(ui.painter(), pos2(self.left, line_at + 8.8), Align2::LEFT_CENTER, part, medium(13.0), self.t.mute);
            line_at += 17.5;
        }
        let (from, to) = (self.left + 78.0, self.left + 348.0);
        let mut at = pos2(from, self.y);
        let mut chosen = None;
        for (i, (text, on)) in list.iter().enumerate() {
            let width = wide(ui.painter(), text, medium(13.0)) + 20.0;
            if at.x + width > to && at.x > from {
                at = pos2(from, at.y + 33.0);
            }
            let (response, width) = ui.push_id((name, i), |ui| chip(ui, self.t, at, text, *on)).inner;
            if response.clicked() {
                chosen = Some(i);
            }
            at.x += width + 5.0;
        }
        self.y = (at.y + 28.0).max(line_at) + 9.0;
        chosen
    }
}

fn chip(ui: &Ui, t: &Tints, at: Pos2, text: &str, on: bool) -> (Response, f32) {
    let width = wide(ui.painter(), text, medium(13.0)) + 20.0;
    let place = Rect::from_min_size(at, vec2(width, 28.0));
    let response = paint::area(ui, ui.scope_id().with(text), place, text, t);
    let (fill, edge, ink) = match () {
        () if on => (Color32::from_rgb(0x5a, 0x42, 0x10), t.warn, Color32::from_rgb(0xff, 0xe4, 0xae)),
        () if response.hovered() => (t.sel, t.line2, t.text),
        () => (Color32::TRANSPARENT, t.line2, t.text),
    };
    paint::frame(ui.painter(), place, 6.0, fill, Stroke::new(1.0, edge));
    write(ui.painter(), place.center(), Align2::CENTER_CENTER, text, medium(13.0), ink);
    (response, width)
}

/// A field to write in, its text in the middle of `rect`.
fn written(ui: &mut Ui, rect: Rect, field: TextEdit, name: &str, t: &Tints) -> Response {
    let inner = Rect::from_center_size(rect.center(), vec2(rect.width() - 20.0, rect.height() - 4.0));
    let field = field.frame(egui::Frame::NONE).margin(egui::Margin::ZERO).align(egui::Align2::LEFT_CENTER);
    let response = ui.put(inner, field.desired_width(inner.width()).min_size(inner.size()));
    let spoken = tr(name).to_string();
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(spoken));
    if response.has_focus() {
        let stroke = Stroke::new(2.0, t.acc);
        ui.painter().rect_stroke(rect.expand(1.0), CornerRadius::same(8), stroke, StrokeKind::Outside);
    }
    response
}

/// A bar that stands beside what scrolls, in the colours of the page; how much room it takes.
fn bar_of_scrolling(ui: &mut Ui, t: &Tints) -> f32 {
    let mut style = egui::style::ScrollStyle::solid();
    (style.bar_width, style.bar_inner_margin, style.bar_outer_margin) = (9.0, 3.0, 3.0);
    ui.spacing_mut().scroll = style;
    ui.visuals_mut().extreme_bg_color = Color32::TRANSPARENT;
    let widgets = &mut ui.visuals_mut().widgets;
    for (look, tint) in
        [(&mut widgets.inactive, t.line2), (&mut widgets.hovered, t.line3), (&mut widgets.active, t.line3)]
    {
        look.bg_fill = tint;
    }
    15.0
}

fn select_all(ctx: &Context, id: Id, count: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::widgets::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(count))));
    state.store(ctx, id);
}

enum Act {
    Close,
    Turn,
    Lift(bool),
    Copy,
    Delete,
    Size(usize, String),
}

/// The rows of the settings of an element.
struct Sheet<'a> {
    t: &'a Tints,
    colors: &'a Colors,
    left: f32,
    y: f32,
    /// The list that is open.
    open: &'a mut Option<&'static str>,
    out: &'a mut Vec<(String, Option<Value>)>,
}

const FIELD: f32 = 202.0;

impl Sheet<'_> {
    fn set(&mut self, key: &str, value: Option<Value>) {
        self.out.push((key.into(), value));
    }

    /// The name of a row; gives the room for what belongs to it.
    fn row(&mut self, ui: &Ui, name: &str, height: f32) -> Rect {
        let place = Rect::from_min_size(pos2(self.left + 112.0, self.y), vec2(FIELD, height));
        let at = pos2(self.left, place.center().y);
        write(ui.painter(), at, Align2::LEFT_CENTER, name, medium(13.0), self.t.mute);
        self.y += height + 7.0;
        place
    }

    fn list(&mut self, ui: &mut Ui, name: &'static str, all: &[(&str, &str)], now: &str, off: bool) -> Option<String> {
        let t = self.t;
        let place = self.row(ui, name, 32.0);
        let id = ui.scope_id().with(name);
        let ink = if off { faint(t.text, 0.5) } else { t.text };
        let word = all.iter().find(|(key, _)| *key == now).map_or("", |(_, word)| word);
        let response = paint::area(ui, id, place, &format!("{name}: {word}"), t);
        paint::frame(ui.painter(), place, 6.0, t.field, Stroke::new(1.0, t.line2));
        let words = paint::line(ui.painter(), word, medium(14.0), ink, FIELD - 38.0);
        ui.painter().galley(pos2(place.left() + 14.0, place.center().y - words.size().y / 2.0), words, ink);
        symbol(ui.painter(), pos2(place.right() - 14.0, place.center().y), paint::DOWN, 14.0, ink);
        if response.clicked() && !off {
            *self.open = if *self.open == Some(name) { None } else { Some(name) };
        }
        if *self.open != Some(name) {
            return None;
        }
        let tall = (all.len() as f32 * 28.0 + 8.0).min(260.0);
        let screen = ui.ctx().content_rect();
        let top =
            if place.bottom() + tall + 4.0 > screen.bottom() { place.top() - tall - 2.0 } else { place.bottom() + 2.0 };
        let rect = Rect::from_min_size(pos2(place.left(), top), vec2(FIELD, tall));
        let mut chosen = None;
        over(ui.ctx(), "desk-list", Order::Tooltip, rect, |ui| {
            ui.painter().add(shadow(rect, 6, 6, 18, 0xaa));
            paint::frame(ui.painter(), rect, 6.0, t.field, Stroke::new(1.0, t.line2));
            let room = rect.shrink(4.0);
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).id_salt(name));
            inner.set_clip_rect(room);
            ScrollArea::vertical().id_salt(name).auto_shrink([false, false]).show(&mut inner, |ui| {
                let top = ui.cursor().min;
                for (i, (key, word)) in all.iter().enumerate() {
                    let line = Rect::from_min_size(top + vec2(0.0, i as f32 * 28.0), vec2(room.width(), 28.0));
                    let response = paint::area(ui, ui.scope_id().with(i), line, word, t);
                    if response.hovered() || *key == now {
                        let fill = if response.hovered() { t.sel2 } else { t.sel };
                        paint::frame(ui.painter(), line, 4.0, fill, Stroke::NONE);
                    }
                    let at = pos2(line.left() + 9.0, line.center().y);
                    write(ui.painter(), at, Align2::LEFT_CENTER, word, medium(14.0), t.text);
                    if response.clicked() {
                        chosen = Some(key.to_string());
                    }
                }
                let all = Rect::from_min_size(top, vec2(room.width(), all.len() as f32 * 28.0));
                ui.allocate_rect(all, Sense::hover());
            });
        });
        let outside = ui.input(|i| {
            let at = i.pointer.latest_pos();
            i.pointer.any_pressed() && at.is_some_and(|at| !rect.contains(at) && !place.contains(at))
        });
        if chosen.is_some() || outside {
            *self.open = None;
        }
        chosen.filter(|key| key != now)
    }

    fn color(&mut self, ui: &mut Ui, it: &Item, name: &'static str, key: &str) {
        let t = self.t;
        let place = self.row(ui, name, 30.0);
        let now = it.text(key).map(str::to_string);
        let mut x = place.left();
        for color in std::iter::once(None).chain(PALETTE.map(Some)) {
            let rect = Rect::from_min_size(pos2(x, place.center().y - 11.0), vec2(20.0, 22.0));
            let word = color.unwrap_or("Как в теме");
            let response = paint::area(ui, ui.scope_id().with((name, word)), rect, &format!("{name}: {word}"), t);
            let fill = color.map_or(t.field, tint);
            paint::frame(ui.painter(), rect, 4.0, fill, Stroke::new(1.0, Color32::from_white_alpha(0x33)));
            if color.is_none() {
                let line = [rect.left_bottom() + vec2(2.0, -2.0), rect.right_top() + vec2(-2.0, 2.0)];
                ui.painter().line_segment(line, Stroke::new(2.0, t.bad));
            }
            if now.as_deref() == color {
                let edge = Stroke::new(2.0, Color32::WHITE);
                ui.painter().rect_stroke(rect, CornerRadius::same(4), edge, StrokeKind::Outside);
            }
            if response.on_hover_text(tr(word)).clicked() {
                self.set(key, color.map(Value::from));
            }
            x += 24.0;
        }
        // Any other colour.
        let rect = Rect::from_min_size(pos2(x, place.center().y - 12.0), vec2(26.0, 24.0));
        let mut own = tint(now.as_deref().unwrap_or(&self.colors.acc));
        let response = paint::area(ui, ui.scope_id().with((name, "own")), rect, &format!("{name}: свой цвет"), t);
        let ring = Stroke::new(1.0, Color32::from_white_alpha(0x55));
        paint::frame(ui.painter(), rect.shrink(2.0), 2.0, own, ring);
        if response.on_hover_text(tr("Свой цвет")).clicked() {
            *self.open = if *self.open == Some(name) { None } else { Some(name) };
        }
        if *self.open == Some(name) {
            let screen = ui.ctx().content_rect();
            let y = if rect.bottom() + 280.0 > screen.bottom() { rect.top() - 272.0 } else { rect.bottom() + 4.0 };
            let window = Rect::from_min_size(pos2(rect.right() - 220.0, y), vec2(220.0, 268.0));
            let changed = over(ui.ctx(), "desk-colour", Order::Tooltip, window, |ui| {
                ui.painter().add(shadow(window, 6, 6, 18, 0xaa));
                paint::frame(ui.painter(), window, 6.0, t.field, Stroke::new(1.0, t.line2));
                // Its first row, the numbers of the channels, lies above the edge: it asks for more room than there is.
                let (row, gap) = (18.0, 6.0);
                let room = Rect::from_min_max(window.min + vec2(10.0, 10.0 - row - gap), window.max - vec2(10.0, 10.0));
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
                inner.set_clip_rect(window.shrink2(vec2(1.0, 8.0)));
                inner.style_mut().override_text_style = Some(egui::TextStyle::Small);
                let spacing = inner.spacing_mut();
                (spacing.slider_width, spacing.interact_size.y) = (200.0, row);
                (spacing.item_spacing.y, spacing.button_padding.y) = (gap, 0.0);
                egui::color_picker::color_picker_color32(&mut inner, &mut own, egui::color_picker::Alpha::Opaque)
            });
            if changed {
                let [r, g, b, _] = own.to_array();
                self.set(key, Some(format!("#{r:02x}{g:02x}{b:02x}").into()));
            }
            let outside = ui.input(|i| {
                let at = i.pointer.latest_pos();
                i.pointer.any_pressed() && at.is_some_and(|at| !window.contains(at) && !rect.contains(at))
            });
            if outside {
                *self.open = None;
            }
        }
    }

    /// A value from `low` to `high` in steps, with its unit.
    fn slide(&mut self, ui: &mut Ui, name: &'static str, key: &str, [low, high, step]: [f64; 3], v: f64, unit: &str) {
        let t = self.t;
        let place = self.row(ui, name, 30.0);
        let track = Rect::from_min_size(place.min, vec2(FIELD - 66.0, 30.0));
        let response = ui.interact(track, ui.scope_id().with(name), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::slider(true, v, tr(name)));
        let (from, to) = (track.left() + 8.0, track.right() - 8.0);
        let mut next = v;
        if (response.is_pointer_button_down_on() || response.clicked())
            && let Some(at) = response.interact_pointer_pos()
        {
            let share = f64::from(((at.x - from) / (to - from)).clamp(0.0, 1.0));
            next = low + js_round(share * (high - low) / step) * step;
        }
        if response.has_focus() {
            let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
            next += ui.input(|i| {
                step * (f64::from(i.num_presses(Key::ArrowRight) as u32)
                    - f64::from(i.num_presses(Key::ArrowLeft) as u32))
            });
        }
        next = (next.clamp(low, high) * 100.0).round() / 100.0;
        if (next - v).abs() > 1e-6 {
            self.set(key, Some(if unit == "%" { next / 100.0 } else { next }.into()));
        }
        let middle = track.center().y;
        let share = ((next - low) / (high - low)).clamp(0.0, 1.0) as f32;
        let knob = pos2(from + (to - from) * share, middle);
        let rail = Rect::from_min_max(pos2(track.left(), middle - 4.0), pos2(track.right(), middle + 4.0));
        paint::frame(ui.painter(), rail, 4.0, t.field, Stroke::new(1.0, t.line2));
        let done = Rect::from_min_max(rail.min, pos2(knob.x, rail.bottom()));
        paint::frame(ui.painter(), done, 4.0, t.acc, Stroke::NONE);
        ui.painter().circle_filled(knob, 8.0, if response.hovered() || response.dragged() { t.acc2 } else { t.acc });
        paint::focus_frame(ui, &response, t);
        let text = format!("{next} {unit}").replace('.', if russian() { "," } else { "." });
        write(ui.painter(), pos2(place.right(), middle), Align2::RIGHT_CENTER, &text, medium(13.0), t.text);
    }

    fn tick(&mut self, ui: &mut Ui, name: &str, on: bool) -> bool {
        let t = self.t;
        let place = Rect::from_min_size(pos2(self.left, self.y), vec2(314.0, 19.0));
        let response =
            ui.interact(place, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tr(name)));
        paint::focus_frame(ui, &response, t);
        let square = Rect::from_min_size(pos2(place.left() + 3.0, place.center().y - 6.5), vec2(13.0, 13.0));
        let (fill, edge) = if on { (t.acc, t.acc) } else { (t.field, t.line2) };
        paint::frame(ui.painter(), square, 2.0, fill, Stroke::new(1.0, edge));
        if on {
            symbol(ui.painter(), square.center(), paint::CHECK, 12.0, t.ink);
        }
        let at = pos2(square.right() + 11.0, place.center().y);
        write(ui.painter(), at, Align2::LEFT_CENTER, name, medium(14.0), t.text);
        self.y += 19.0 + 7.0;
        response.clicked()
    }

    fn decor(&mut self, ui: &mut Ui, it: &Item) -> Option<Act> {
        let d = it.def();
        let opts = d.opts.as_ref()?;
        let has = |key: &str| opts.contains_key(key);
        let text = |key: &str| it.text(key).or_else(|| opts.get(key).and_then(Value::as_str)).unwrap_or("").to_string();
        let number = |key: &str| it.number(key).or_else(|| opts.get(key).and_then(Value::as_f64)).unwrap_or(0.0);
        let group = d.group.as_deref().unwrap_or("");
        let kinds: Vec<(&str, &str)> = data()
            .decor
            .iter()
            .filter(|(name, _)| name == group)
            .flat_map(|(_, ids)| ids)
            .map(|id| (id.as_str(), def(id).name.as_str()))
            .collect();
        if let Some(kind) = self.list(ui, "Вид", &kinds, &it.t, false) {
            self.set("t", Some(kind.into()));
        }
        if has("ico") {
            let all: Vec<(&str, &str)> =
                data().dicon.iter().map(|(id, name, _)| (id.as_str(), name.as_str())).collect();
            if let Some(icon) = self.list(ui, "Рисунок", &all, &text("ico"), false) {
                self.set("ico", Some(icon.into()));
            }
        }
        if matches!(it.t.as_str(), "frame" | "panel" | "rect") {
            let all = [("rect", "Прямые"), ("round", "Скруглённые"), ("chamfer", "Скошенные"), ("pill", "Капсула")];
            if let Some(shape) = self.list(ui, "Углы", &all, it.shape(), false) {
                self.set("shape", Some(shape.into()));
            }
        }
        if it.t != "title" {
            self.color(ui, it, "Цвет", "border");
        }
        let pairs = |list: &'static [(String, String)]| -> Vec<(&'static str, &'static str)> {
            list.iter().map(|(key, name)| (key.as_str(), name.as_str())).collect()
        };
        if has("ls") {
            let kind = text("ls");
            if let Some(kind) = self.list(ui, "Линия", &pairs(&data().lines), &kind, false) {
                self.set("ls", Some(kind.into()));
            }
            if matches!(kind.as_str(), "dash" | "dashdot") {
                self.slide(ui, "Штрих", "dl", [0.5, 30.0, 0.5], number("dl"), "мм");
            }
            if matches!(kind.as_str(), "dash" | "dashdot" | "dot") {
                self.slide(ui, "Промежуток", "dg", [0.5, 30.0, 0.5], number("dg"), "мм");
            }
        }
        if has("lw") {
            let low = if it.t == "panel" { 0.0 } else { 0.2 };
            self.slide(ui, "Толщина", "lw", [low, 10.0, 0.2], number("lw"), "мм");
        }
        if has("gap") {
            self.slide(ui, "Шаг", "gap", [1.0, 40.0, 0.5], number("gap"), "мм");
        }
        if has("cs") {
            self.slide(ui, "Длина угла", "cs", [2.0, 60.0, 1.0], number("cs"), "мм");
        }
        if has("sweep") {
            self.slide(ui, "Длина дуги", "sweep", [10.0, 360.0, 5.0], number("sweep"), "°");
        }
        if has("e1") {
            for (name, key) in [("Начало", "e1"), ("Конец", "e2")] {
                if let Some(end) = self.list(ui, name, &pairs(&data().ends), &text(key), false) {
                    self.set(key, Some(end.into()));
                }
            }
        }
        if has("fl") {
            let all = [("none", "Нет"), ("solid", "Сплошная"), ("grad", "Градиент"), ("hatch", "Штриховка")];
            let kind = text("fl");
            if let Some(kind) = self.list(ui, "Заливка", &all, &kind, false) {
                self.set("fl", Some(kind.into()));
            }
            if kind != "none" {
                self.color(ui, it, "Цвет заливки", "bg");
                let usual = if it.t == "panel" { 0.55 } else { 0.25 };
                let now = js_round(it.number("bgA").unwrap_or(usual) * 100.0);
                self.slide(ui, "Плотность", "bgA", [5.0, 100.0, 5.0], now, "%");
            }
        }
        let now = js_round(it.number("op").unwrap_or(1.0) * 100.0);
        self.slide(ui, "Видимость", "op", [5.0, 100.0, 5.0], now, "%");
        let place = self.row(ui, "Слой декора", 32.0);
        let mut act = None;
        let up = paint::push(ui, ui.scope_id().with("up"), place.min, "Выше", Push::default(), self.t);
        if up.clicked() {
            act = Some(Act::Lift(true));
        }
        let at = pos2(up.rect.right() + 8.0, place.top());
        if paint::push(ui, ui.scope_id().with("down"), at, "Ниже", Push::default(), self.t).clicked() {
            act = Some(Act::Lift(false));
        }
        act
    }

    fn fill(&mut self, ui: &mut Ui, it: &Item, d: &Def, label: &mut String, sizes: &mut [String; 2]) -> Option<Act> {
        let t = self.t;
        let mut act = None;
        write(ui.painter(), pos2(self.left, self.y + 17.0), Align2::LEFT_CENTER, &d.name, semi(15.0), t.text);
        let close = pos2(self.left + 314.0 - 36.0, self.y + 17.0);
        if Tool::icon(paint::CROSS, "Закрыть").show(ui, ui.scope_id().with("close"), close, t).clicked() {
            act = Some(Act::Close);
        }
        self.y += 34.0 + 7.0;
        if d.kind != "strip" {
            let place = self.row(ui, "Подпись", 32.0);
            paint::frame(ui.painter(), place, 6.0, t.field, Stroke::new(1.0, t.line2));
            let hint = egui::RichText::new(tr("Без подписи")).font(medium(14.0)).color(t.mute);
            let field =
                TextEdit::singleline(label).char_limit(40).font(medium(14.0)).text_color(t.text).hint_text(hint);
            if written(ui, place, field, "Подпись", self.t).changed() {
                self.set("label", Some(label.clone().into()));
            }
        }
        self.color(ui, it, "Цвет подписи", "labelColor");
        if d.kind == "num" {
            let name = |view: &str| match view {
                "bar" => "Полоса",
                "ring" => "Круг",
                "scale" => "Шкала",
                "graph" => "График",
                "ecg" => "ЭКГ",
                "tape" => "Лента",
                _ => "Число",
            };
            let all: Vec<(&str, &str)> = d.views.iter().map(|view| (view.as_str(), name(view))).collect();
            if let Some(view) = self.list(ui, "Вид", &all, it.text("view").unwrap_or(&d.view), false) {
                self.set("view", Some(view.into()));
            }
        }
        if d.kind == "button" {
            if d.state {
                let now = it.text("look").or(d.look.as_deref()).unwrap_or("button");
                if let Some(look) = self.list(ui, "Вид", &[("button", "Кнопка"), ("toggle", "Тумблер")], now, false)
                {
                    self.set("look", Some(look.into()));
                }
            }
            let now = if d.hold || it.flag("hold") { "1" } else { "" };
            if let Some(hold) = self.list(ui, "Нажатие", &[("", "Щелчок"), ("1", "Удержание")], now, d.hold)
            {
                self.set("hold", Some(hold.into()));
            }
        }
        if d.deco() {
            act = self.decor(ui, it).or(act);
        } else {
            if matches!(d.kind.as_str(), "button" | "strip") {
                let all = [
                    ("rect", "Прямоугольник"),
                    ("round", "Скруглённая"),
                    ("chamfer", "Скошенные углы"),
                    ("pill", "Капсула"),
                    ("circle", "Круг"),
                ];
                if let Some(shape) = self.list(ui, "Форма", &all, it.shape(), false) {
                    self.set("shape", Some(shape.into()));
                }
                self.color(ui, it, "Цвет кнопки", "bg");
                let now = it.number("bgA").unwrap_or(0.5) * 100.0;
                self.slide(ui, "Плотность", "bgA", [5.0, 100.0, 5.0], now, "%");
            }
            self.color(ui, it, "Акцент", "accent");
        }
        let place = self.row(ui, "Поворот", 32.0);
        let turn = Push { icon: Some(paint::TURN), ..Default::default() };
        let button = paint::push(ui, ui.scope_id().with("turn"), place.min, &format!("на {}°", rot_step(it)), turn, t);
        if button.clicked() {
            act = Some(Act::Turn);
        }
        let at = pos2(button.rect.right() + 8.0, place.center().y);
        write(ui.painter(), at, Align2::LEFT_CENTER, &format!("сейчас {}°", it.rot()), medium(14.0), t.text);
        // The size in millimetres.
        let place = self.row(ui, "Размер", 32.0);
        let unit = wide(ui.painter(), "мм", medium(14.0));
        let cross = wide(ui.painter(), "×", medium(14.0));
        let each = (FIELD - unit - cross - 24.0) / 2.0;
        let mut x = place.left();
        for (side, name) in ["Ширина, мм", "Высота, мм"].into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x, place.top()), vec2(each, 32.0));
            paint::frame(ui.painter(), rect, 6.0, t.field, Stroke::new(1.0, t.line2));
            let field = TextEdit::singleline(&mut sizes[side]).char_limit(5).font(medium(14.0)).text_color(t.text);
            if written(ui, rect, field, name, self.t).lost_focus() {
                act = Some(Act::Size(side, sizes[side].clone()));
            }
            x = rect.right() + 8.0;
            let word = if side == 0 { "×" } else { "мм" };
            write(ui.painter(), pos2(x, place.center().y), Align2::LEFT_CENTER, word, medium(14.0), t.text);
            x += cross + 8.0;
        }
        if it.t == "frame" && self.tick(ui, "Двигать вместе с содержимым", it.flag("together"))
        {
            self.set("together", (!it.flag("together")).then(|| true.into()));
        }
        if d.deco() {
            let on = it.more.get("react").and_then(Value::as_bool) != Some(false);
            if self.tick(ui, "Краснеть при тревоге", on) {
                self.set("react", on.then(|| false.into()));
            }
        }
        let at = pos2(self.left, self.y);
        let copy = paint::push(ui, ui.scope_id().with("copy"), at, "Копировать", Push::default(), t);
        if copy.clicked() {
            act = Some(Act::Copy);
        }
        let at = pos2(copy.rect.right() + 8.0, self.y);
        let red = Push { red: true, ..Default::default() };
        if paint::push(ui, ui.scope_id().with("delete"), at, "Удалить", red, t).clicked() {
            act = Some(Act::Delete);
        }
        self.y += 32.0 + 7.0;
        act
    }
}
