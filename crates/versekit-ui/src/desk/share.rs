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

//! The tabs of the desk as a file: the player ticks which go into it and which are taken out of it. A file never
//! replaces a tab: what comes from it is added, under a name of its own.

use egui::{Align2, Context, Key, Order, Rect, Sense, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::boxes::{Pop, ground, over};
use super::page::{Desk, Env};
use super::paint::{self, Tool, medium, semi, symbol, write};
use super::tabs::{Tab, Tabs};
use crate::file_dialog::{self, Answer, Pending};

/// What a file of presets says it is.
const MARK: &str = "telemetry-presets";
const VERSION: u32 = 1;
/// A larger file is none of ours.
const MOST: u64 = 8 * 1024 * 1024;
const TABS: usize = 60;
const ITEMS: usize = 2000;
const WIDTH: f32 = 360.0;
const ROW: f32 = 34.0;

#[derive(Serialize, Deserialize)]
struct Pack {
    hobokit: String,
    v: u32,
    tabs: Vec<Tab>,
}

/// The window with the presets to tick.
pub(super) struct Share {
    by: Rect,
    /// Out of a file, not into one.
    import: bool,
    tabs: Vec<(Tab, bool)>,
    details: Option<usize>,
}

/// A dialog that is open: where to write these, or what to read.
pub(super) enum Asking {
    Save(Pending, Vec<Tab>),
    Open(Pending, Rect),
}

/// May `value` stand in a picture? The words of a player are written as words; everything else is a colour, a name
/// or a number.
fn plain(key: &str, value: &Value) -> bool {
    match value {
        Value::String(text) if key == "label" => text.chars().count() <= 60 && !text.chars().any(char::is_control),
        Value::String(text) => {
            text.chars().count() <= 40 && text.chars().all(|ch| ch.is_alphanumeric() || " #._-%,()".contains(ch))
        }
        Value::Array(list) => list.len() <= 40 && list.iter().all(|value| plain("", value)),
        Value::Object(map) => map.len() <= 40 && map.values().all(|value| plain("", value)),
        _ => true,
    }
}

pub(super) fn packed(tabs: Vec<Tab>) -> String {
    let pack = Pack { hobokit: MARK.into(), v: VERSION, tabs };
    serde_json::to_string_pretty(&pack).unwrap_or_default()
}

/// The presets in `text`; `None` when it is no file of presets.
pub(super) fn unpacked(text: &str) -> Option<Vec<Tab>> {
    let mut pack: Pack = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if pack.hobokit != MARK || pack.v > VERSION {
        return None;
    }
    pack.tabs.truncate(TABS);
    for tab in &mut pack.tabs {
        tab.name = tab.name.chars().filter(|ch| !ch.is_control()).take(24).collect::<String>().trim().to_string();
        if tab.name.is_empty() {
            tab.name = "Новая".into();
        }
        tab.vw.clear();
        for items in std::iter::once(&mut tab.items).chain(tab.sit.values_mut()) {
            items.truncate(ITEMS);
            items.iter_mut().for_each(|it| it.more.retain(|key, value| plain(key, value)));
        }
    }
    let tabs = Tabs::checked(pack.tabs);
    (!tabs.is_empty()).then_some(tabs)
}

fn load(path: &str) -> Option<Vec<Tab>> {
    if std::fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    unpacked(&std::fs::read_to_string(path).ok()?)
}

fn save(path: &str, tabs: Vec<Tab>) -> bool {
    use versekit_core::jsonio::{Newline, write_text_atomic};
    write_text_atomic(path, &packed(tabs), Newline::Native).is_ok()
}

impl Desk {
    pub(super) fn share(&mut self, by: Rect) {
        let tabs = self.tabs.saved.tabs.iter().map(|tab| (tab.clone(), true)).collect();
        self.pop = Pop::Share(Share { by, import: false, details: None, tabs });
    }

    pub(super) fn fetch(&mut self, ctx: &Context, by: Rect) {
        let title = super::words::tr("Импорт пресетов");
        let dialog = file_dialog::open_file(ctx, &title, &[("HoboKit", &["json"])], None);
        self.asking = Some(Asking::Open(dialog, by));
    }

    /// Takes the answer of a dialog that was closed.
    pub(super) fn answered(&mut self, env: &Env) {
        let done = match &self.asking {
            Some(Asking::Save(dialog, _) | Asking::Open(dialog, _)) => dialog.take_answer(),
            None => None,
        };
        let Some(answer) = done else { return };
        let Some(asking) = self.asking.take() else { return };
        let path = match answer {
            Answer::Chosen(path) => path,
            Answer::Cancelled => return,
            Answer::Failed => {
                self.say_below("Не удалось открыть окно выбора файла", false, env.now);
                return;
            }
        };
        match asking {
            Asking::Save(_, tabs) => {
                let count = tabs.len();
                let said = if save(&path, tabs) {
                    format!("Экспортировано пресетов: {count}")
                } else {
                    "Не удалось сохранить файл".into()
                };
                self.say_below(said, false, env.now);
            }
            Asking::Open(_, by) => match load(&path) {
                Some(tabs) => {
                    let tabs = tabs.into_iter().map(|tab| (tab, true)).collect();
                    self.pop = Pop::Share(Share { by, import: true, details: None, tabs });
                }
                None => self.say_below("В этом файле нет пресетов HoboKit", false, env.now),
            },
        }
    }

    pub(super) fn share_box(&mut self, ctx: &Context, env: &Env, mut share: Share) {
        let t = &env.tints;
        let title = if share.import { "Импорт пресетов" } else { "Экспорт пресетов" };
        let action = if share.import { "Импортировать" } else { "Экспортировать" };
        let rows = if share.details.is_some() { 8 } else { share.tabs.len() + 1 };
        let shown = (rows as f32 * ROW).min(env.page.height() - 180.0).max(ROW * 2.0);
        let size = vec2(WIDTH, 44.0 + shown + 14.0 + 50.0);
        let x = (share.by.right() - size.x).min(env.page.right() - size.x - 8.0).max(env.page.left() + 8.0);
        let rect = Rect::from_min_size(pos2(x, share.by.bottom() + 6.0), size);
        let (mut close, mut go) = (false, false);
        over(ctx, "desk-share", Order::Foreground, rect, |ui| {
            ground(ui, rect, 10, t);
            let middle = rect.top() + 22.0;
            write(ui.painter(), pos2(rect.left() + 17.0, middle), Align2::LEFT_CENTER, title, semi(15.0), t.text);
            let cross = Tool::icon(paint::CROSS, "Закрыть");
            close = cross.show(ui, ui.scope_id().with("x"), pos2(rect.right() - 43.0, middle), t).clicked();
            ui.painter().hline(rect.x_range().shrink(1.0), rect.top() + 43.5, Stroke::new(1.0, t.line));
            let room = Rect::from_min_size(pos2(rect.left() + 7.0, rect.top() + 50.0), vec2(size.x - 14.0, shown));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).id_salt("list"));
            inner.set_clip_rect(room);
            egui::ScrollArea::vertical().id_salt(share.details).auto_shrink([false, false]).show(&mut inner, |ui| {
                if let Some((tab, _)) = share.details.and_then(|i| share.tabs.get(i)) {
                    ui.strong(&tab.name);
                    for (name, items) in std::iter::once(("Основная раскладка", &tab.items))
                        .chain(tab.sit.iter().map(|(name, items)| (super::state::sit_name(name), items)))
                    {
                        ui.separator();
                        ui.label(format!("{name} · {}", items.len()));
                        for item in items {
                            let kind = &item.def().name;
                            let kind_label = super::words::tr(kind);
                            if item.label() == kind {
                                ui.label(kind_label.as_ref());
                            } else {
                                ui.label(format!("{} · {kind_label}", item.label()));
                            }
                        }
                    }
                    return;
                }
                let top = ui.cursor().min;
                let row = |ui: &egui::Ui, at: usize, name: &str, note: &str, on: bool, details: bool| {
                    let place = Rect::from_min_size(top + vec2(0.0, at as f32 * ROW), vec2(size.x - 14.0, ROW));
                    let id = ui.scope_id().with(at);
                    let response = ui
                        .interact(
                            if details { Rect::from_min_max(place.min, place.max - vec2(80.0, 0.0)) } else { place },
                            id,
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, super::words::tr(name))
                    });
                    paint::focus_frame(ui, &response, t);
                    let painter = ui.painter();
                    if response.hovered() {
                        paint::frame(painter, place, 6.0, t.sel, Stroke::NONE);
                    }
                    let middle = place.center().y;
                    let tick = Rect::from_center_size(pos2(place.left() + 20.0, middle), vec2(18.0, 18.0));
                    let (fill, edge) = if on { (t.acc, t.acc) } else { (t.field, t.line2) };
                    paint::frame(painter, tick, 4.0, fill, Stroke::new(1.0, edge));
                    if on {
                        symbol(painter, tick.center(), paint::CHECK, 16.0, t.ink);
                    }
                    let words = paint::line(painter, name, medium(14.0), t.text, 200.0);
                    painter.galley(pos2(place.left() + 40.0, middle - 1.0 - words.size().y / 2.0), words, t.text);
                    let end = pos2(place.right() - if details { 80.0 } else { 10.0 }, middle - 1.0);
                    write(painter, end, Align2::RIGHT_CENTER, note, medium(12.0), t.mute);
                    response
                };
                let all = share.tabs.iter().all(|(_, on)| *on);
                if row(ui, 0, "Все пресеты", "", all, false).clicked() {
                    share.tabs.iter_mut().for_each(|(_, on)| *on = !all);
                }
                for (at, (tab, on)) in share.tabs.iter_mut().enumerate() {
                    let known = share.import && self.tabs.saved.tabs.iter().any(|own| own.name == tab.name);
                    let response = row(ui, at + 1, &tab.name, if known { "копия" } else { "" }, *on, share.import);
                    if share.import {
                        let corner = top + vec2(size.x - 90.0, (at + 1) as f32 * ROW + 2.0);
                        if ui
                            .put(Rect::from_min_size(corner, vec2(62.0, ROW - 4.0)), egui::Button::new("Состав"))
                            .clicked()
                        {
                            share.details = Some(at);
                        }
                    }
                    if response.clicked() {
                        *on = !*on;
                    }
                }
                ui.allocate_rect(Rect::from_min_size(top, vec2(size.x - 14.0, rows as f32 * ROW)), Sense::hover());
            });
            if share.details.is_some() {
                let at = pos2(rect.left() + 14.0, rect.bottom() - 46.0);
                if paint::push(ui, ui.scope_id().with("back"), at, "Назад", paint::Push::default(), t).clicked() {
                    share.details = None;
                }
                return;
            }
            let none = !share.tabs.iter().any(|(_, on)| *on);
            let look = paint::Push { main: !none, ..paint::Push::default() };
            let wide = paint::push_width(ui.painter(), action, look);
            let at = pos2(rect.right() - 14.0 - wide, rect.bottom() - 46.0);
            ui.add_enabled_ui(!none, |ui| {
                go = paint::push(ui, ui.scope_id().with("go"), at, action, look, t).clicked() && !none;
            });
        });
        let outside = ctx.input(|i| {
            i.key_pressed(Key::Escape)
                || (i.pointer.any_pressed()
                    && i.pointer.latest_pos().is_some_and(|at| !rect.contains(at) && !share.by.contains(at)))
        });
        if go {
            let tabs: Vec<Tab> = share.tabs.into_iter().filter(|(_, on)| *on).map(|(tab, _)| tab).collect();
            if share.import {
                let count = tabs.len();
                self.tabs.take_in(tabs);
                self.quiet_for(env.now, 250.0);
                self.say_below(format!("Импортировано пресетов: {count}"), true, env.now);
            } else {
                let title = super::words::tr("Экспорт пресетов");
                let filters = [("HoboKit", &["json"][..])];
                let dialog = file_dialog::save_file(ctx, &title, &filters, None, "HoboKit-presets.json");
                self.asking = Some(Asking::Save(dialog, tabs));
            }
        } else if !close && !outside {
            self.pop = Pop::Share(share);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_is_read_again() {
        let tabs = Tabs::shipped(true).saved.tabs;
        let mut read = unpacked(&packed(tabs.clone())).expect("a file of presets");
        assert_eq!(read.len(), tabs.len());
        for (tab, own) in read.iter_mut().zip(&tabs) {
            assert_eq!(tab, own, "{}", own.name);
        }
    }

    #[test]
    fn other_files_and_marks_in_them_are_kept_out() {
        assert!(unpacked("{}").is_none());
        assert!(unpacked("no json").is_none());
        assert!(unpacked(&packed(Vec::new())).is_none());
        let mut tabs = Tabs::shipped(true).saved.tabs;
        let it = &mut tabs[0].items[0];
        it.set("bg", Some(Value::String("#000\"/><image href=\"C:/x.png".into())));
        it.set("label", Some(Value::String("<b> & words".into())));
        let read = unpacked(&packed(tabs)).expect("the rest is taken");
        assert!(read[0].items[0].text("bg").is_none());
        assert_eq!(read[0].items[0].text("label"), Some("<b> & words"), "words are written as words");
    }

    #[test]
    fn presets_are_added_and_replace_none() {
        let mut tabs = Tabs::shipped(true);
        let own = tabs.saved.tabs.clone();
        tabs.take_in(vec![own[0].clone(), own[0].clone()]);
        assert_eq!(tabs.saved.tabs[..own.len()], own[..]);
        let names: Vec<&str> = tabs.saved.tabs[own.len()..].iter().map(|tab| tab.name.as_str()).collect();
        assert_eq!(names, [format!("{} 2", own[0].name), format!("{} 3", own[0].name)]);
        let mut ids: Vec<&str> = tabs.saved.tabs.iter().map(|tab| tab.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), own.len() + 2, "each has an id of its own");
        tabs.undo();
        assert_eq!(tabs.saved.tabs, own);
    }
}
