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

//! The tiles of a preset on the board of the main window, the frame of a group with the tiles it holds, and the
//! window in which the player changes one tile: its label, its size, its group. Mouse and keyboard reach the same.

use std::time::Instant;

use super::history::Placed;
use egui::{RichText, Sense, Ui, Vec2, pos2, vec2};
use versekit_core::language::{Arg, t, tf};
use versekit_core::overlay::{GRID, Rect};
use versekit_core::overlay_tabs::{MIN_SIZE, Panes, Window, group_key};
use versekit_core::paths::Paths;
use versekit_core::telemetry::State;
use versekit_core::telemetry::board::{self, CELLS, Form, LABEL_MOST, Preset, Tile};
use versekit_core::telemetry::controls::Guard;
use versekit_core::telemetry::screen::Page;
use versekit_core::telemetry::warnings::Limits;
use versekit_core::telemetry::when::When;
use versekit_core::theme::Scheme;

use super::{CELL, DIMMED, value_tile_named};
use crate::control_tile::{self, Reach};
use crate::layout::GAP;
use crate::tiles::{self, TileTexts};
use crate::widgets::{self, ButtonKind};
use crate::{color, icons};

/// The line of a group with its title.
const HEAD: f32 = 22.0;
/// The least width of a cell in a group: its tiles shrink down to it before the group grows.
const INNER_LEAST: f32 = 96.0;

/// What the tiles are drawn with.
pub(super) struct Drawing<'a> {
    pub scheme: &'a Scheme,
    pub texts: &'a TileTexts<'a>,
    pub state: &'a State,
    pub now: Instant,
    /// The telemetry comes; without it the values stand dimmed.
    pub live: bool,
    /// A value the game does not send shows no tile.
    pub hide_empty: bool,
    /// The tiles picked, framed.
    pub picked: &'a std::collections::BTreeSet<String>,
    pub limits: Limits,
}

/// What a board of tiles gave back: the tiles as the player left them, and the one whose window is asked for.
pub(super) struct Drawn {
    pub tiles: Vec<Tile>,
    pub asked: Option<String>,
}

impl Drawing<'_> {
    /// Whether a tile stands on the board now; one that does not keeps its place on the preset.
    pub(super) fn shows(&self, tile: &Tile) -> bool {
        !tile.hidden
            && (!self.hide_empty || tile.entry().is_none_or(|entry| self.state.read(entry, self.now).is_some()))
    }

    /// The tiles on a board of square cells at least `least` wide; `corner` stays free at the top left.
    pub(super) fn board(
        &self,
        ui: &mut Ui,
        salt: &str,
        before: &[Tile],
        texts: &TileTexts,
        corner: Option<Vec2>,
        least: f32,
    ) -> Drawn {
        let shown: Vec<bool> = before.iter().map(|tile| self.shows(tile)).collect();
        let mut list: Vec<tiles::Tile> =
            before.iter().zip(&shown).filter(|(_, shown)| **shown).map(|(tile, _)| on_board(tile)).collect();
        let find = |id: &str| before.iter().find(|tile| tile.id() == id);
        // What was changed in the groups: the group, whether it was folded or opened, its tiles.
        let mut inner: Vec<(String, bool, Option<Vec<Tile>>)> = Vec::new();
        // The screens turned.
        let mut turned: Vec<(String, Page)> = Vec::new();
        let mut asked = None;
        let mut add = |ui: &mut Ui, id: &str| {
            let Some(tile) = find(id) else { return };
            if self.picked.contains(id) {
                let line = egui::Stroke::new(3.0, color(self.scheme.accent));
                let frame = ui.max_rect().expand(5.0);
                let painter = ui.painter().with_clip_rect(ui.clip_rect().expand(8.0));
                painter.rect_stroke(frame, crate::control_radius(self.scheme), line, egui::StrokeKind::Inside);
            }
            if tile.is_screen() {
                turned.extend(self.screen(ui, salt, tile).map(|page| (id.to_string(), page)));
            } else if tile.is_group() {
                let (fold, drawn) = self.group(ui, salt, tile);
                let tiles = drawn.map(|drawn| {
                    if drawn.asked.is_some() {
                        asked = drawn.asked;
                    }
                    drawn.tiles
                });
                inner.push((id.to_string(), fold, tiles));
            } else {
                self.content(ui, tile);
            }
        };
        let title = |id: &str| find(id).map(Tile::title).unwrap_or_default();
        tiles::board_beside(ui, self.scheme, salt, &mut list, texts, &mut add, &title, corner, Some(least));
        let asked = asked.or_else(|| tiles::clicked_tile(ui, salt));
        // The tiles left out keep their places; the shown ones fill the places of the shown ones in their new order.
        let mut changed = list.iter().filter_map(|tile| {
            let mut kept = find(&tile.key)?.clone();
            if tile.hidden && !kept.is_frame() {
                return None;
            }
            // Taken off by its X, a frame with all it holds is only hidden: the settings bring it back.
            kept.hidden = tile.hidden;
            if !kept.folded {
                kept.cells = cells_of(tile);
            }
            Some(kept)
        });
        let mut tiles: Vec<Tile> = before
            .iter()
            .zip(&shown)
            .filter_map(|(tile, shown)| if *shown { changed.next() } else { Some(tile.clone()) })
            .collect();
        for (id, fold, held) in inner {
            if let Some(group) = tiles.iter_mut().find(|tile| tile.id() == id) {
                group.folded ^= fold;
                if let Some(held) = held {
                    group.inside = held;
                }
            }
        }
        for (id, page) in turned {
            if let Some(screen) = tiles.iter_mut().find(|tile| tile.id() == id) {
                screen.page = page;
            }
        }
        Drawn { tiles, asked }
    }

    /// A screen: its head with the arrows and the list of the pages, and the tiles of its page, which stand still.
    /// The page the player turned to.
    fn screen(&self, ui: &mut Ui, salt: &str, screen: &Tile) -> Option<Page> {
        let id = ui.make_persistent_id((salt, "schirm", screen.id()));
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2((width - tiles::HIDE_ROOM).max(HEAD * 3.0), HEAD), Sense::hover());
        let title = screen.own_label().unwrap_or_default();
        let (page, listed) = crate::screen_head::head(ui, self.scheme, head, id, screen.page, title);
        ui.add_space(2.0);
        let room = ui.available_rect_before_wrap();
        if listed {
            return page.or(crate::screen_head::list(ui, self.scheme, room, id, screen.page));
        }
        let held = screen.held();
        let across = screen.page.columns();
        let down = held.len().div_ceil(across).max(1);
        let gap = GAP / 2.0;
        let side = |room: f32, count: usize| ((room - gap * (count - 1) as f32) / count as f32).max(1.0);
        // As wide as the screen, as tall as it has room for, at most square.
        let wide = side(room.width(), across);
        let cell = vec2(wide, side(room.height(), down).min(wide));
        for (at, tile) in held.iter().enumerate() {
            let place = vec2((at % across) as f32 * (cell.x + gap), (at / across) as f32 * (cell.y + gap));
            let rect = egui::Rect::from_min_size(room.min + place, cell);
            let line = egui::Stroke::new(1.0, color(self.scheme.line));
            let radius = crate::control_radius(self.scheme);
            if tile.entry().is_some() {
                ui.painter().rect_stroke(rect, radius, line, egui::StrokeKind::Inside);
            }
            let inner = if tile.entry().is_some() { rect.shrink(4.0) } else { rect };
            let mut inside = ui.new_child(egui::UiBuilder::new().id_salt((id, at)).max_rect(inner));
            self.content(&mut inside, tile);
        }
        ui.allocate_rect(room, Sense::hover());
        page
    }

    /// A value or a button in its tile.
    fn content(&self, ui: &mut Ui, tile: &Tile) {
        if let Some(entry) = tile.entry() {
            if !self.live {
                ui.set_opacity(DIMMED);
            }
            let named = (tile.own_label(), tile.form);
            value_tile_named(ui, self.scheme, entry, named, self.state, self.now, &self.limits);
        } else if let Some(control) = tile.control() {
            let status = control.status(self.state, self.now);
            let shown = control_tile::Shown {
                control,
                status,
                reach: Reach::Elsewhere,
                guard: tile.guard,
                switch: tile.form == Form::Switch,
            };
            let usual = control.name();
            control_tile::tile(ui, self.scheme, &shown, tile.own_label().unwrap_or(&usual), &tile.id());
        }
    }

    /// The frame of a group: its title, which folds and opens it, and its tiles. Whether it was folded or opened, and
    /// its tiles where they show.
    fn group(&self, ui: &mut Ui, salt: &str, group: &Tile) -> (bool, Option<Drawn>) {
        let scheme = self.scheme;
        let id = group.id();
        let width = ui.available_width();
        let room = ui.available_height() - HEAD - 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, HEAD), Sense::hover());
        // The arrow alone folds: the rest of the line takes hold of the group, as on any tile.
        let button = egui::Rect::from_min_size(rect.min, Vec2::splat(HEAD));
        let fold = ui.interact(button, ui.make_persistent_id((salt, "fold", &id)), Sense::click());
        let word = t(if group.folded { "tm_ed_auf" } else { "tm_ed_zu" });
        fold.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word}: {}", group.title())));
        let tint = if fold.hovered() || fold.has_focus() { scheme.accent } else { scheme.sub };
        if let Some(icon) = icons::image(if group.folded { "chevron-right" } else { "chevron-down" }, tint, 16.0) {
            icon.paint_at(ui, egui::Rect::from_center_size(button.center(), Vec2::splat(16.0)));
        }
        let pressed = fold.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&word).clicked();
        let usual = group.usual_name();
        let title = group.own_label().unwrap_or(&usual);
        let title = if group.folded { format!("{title} · {}", group.inside.len()) } else { title.to_string() };
        if !title.is_empty() {
            let font = crate::fonts::bold(egui::TextStyle::Body.resolve(ui.style()).size);
            // The X of the tile stands at the right.
            let wide = (rect.width() - HEAD - tiles::HIDE_ROOM).max(1.0);
            let line = crate::text_fit::in_rows(ui.painter(), &title, font, color(scheme.fg), wide, 1);
            let at = pos2(button.right() + 2.0, rect.center().y - line.size().y / 2.0);
            ui.painter().galley(at, line, color(scheme.fg));
        }
        if group.folded {
            return (pressed, None);
        }
        ui.add_space(2.0);
        if group.inside.is_empty() {
            ui.add(egui::Label::new(RichText::new(t("tm_gruppe_leer")).small().color(color(scheme.sub))).wrap());
            return (pressed, None);
        }
        let spans: Vec<(usize, usize)> =
            group.inside.iter().filter(|tile| self.shows(tile)).map(|tile| on_board(tile).cells()).collect();
        let least = inner_cell(&spans, usize::from(group.cells.0), vec2(width, room)) - 0.5;
        let texts = TileTexts { keys: "", ..*self.texts };
        (pressed, Some(self.board(ui, &format!("{salt}-{id}"), &group.inside, &texts, None, least)))
    }
}

/// The width of the cells in a group `across` cells wide: as wide as those of the board, or smaller where its tiles
/// need more rows than `room` has, down to [`INNER_LEAST`].
fn inner_cell(spans: &[(usize, usize)], across: usize, room: Vec2) -> f32 {
    let width = |columns: usize| (room.x - GAP * (columns - 1) as f32) / columns as f32;
    let first = across.max(1);
    let fits = |columns: &usize| {
        let cell = width(*columns);
        let places = tiles::layout(spans, *columns);
        let rows = places.iter().zip(spans).map(|((_, row), (_, h))| row + h).max().unwrap_or(1);
        rows as f32 * (cell + GAP) - GAP <= room.y
    };
    let columns = (first..=first * 2).take_while(|n| *n == first || width(*n) >= INNER_LEAST).find(fits);
    width(columns.unwrap_or(first))
}

/// A tile of a preset as one of the board of square cells; a folded group takes one row.
fn on_board(tile: &Tile) -> tiles::Tile {
    let down = if tile.folded { 1 } else { usize::from(tile.cells.1) };
    let mut on_board = tiles::Tile::in_cells(&tile.id(), (usize::from(tile.cells.0), down));
    on_board.fixed = tile.pinned;
    on_board
}

fn cells_of(tile: &tiles::Tile) -> (u8, u8) {
    let clamp = |n: usize| (n.min(255) as u8).clamp(*CELLS.start(), *CELLS.end());
    let (across, down) = tile.cells();
    (clamp(across), clamp(down))
}

/// Where the windows of the groups are kept: the overlay moves them, the window of a group here puts them exactly.
pub(super) struct Places<'a> {
    /// The settings; `None` on the sample.
    pub paths: Option<&'a Paths>,
    pub sample: &'a mut Panes,
    /// A number no group has yet.
    pub free: u16,
    /// What was changed: the number, the place before and the one after.
    pub changed: Vec<Placed>,
    /// The player wants to pick several tiles, this one first.
    pub pick: bool,
}

impl<'a> Places<'a> {
    pub fn new(paths: Option<&'a Paths>, sample: &'a mut Panes, free: u16) -> Places<'a> {
        Places { paths, sample, free, changed: Vec::new(), pick: false }
    }

    /// Puts a window back where it was; one that had no place goes into the overlay.
    pub fn set_back(&mut self, number: u16, window: Option<Window>) {
        let window = window.or_else(|| self.get(number).map(|now| Window { out: false, ..now }));
        if let Some(window) = window {
            self.write(number, window);
        }
    }

    fn put(&mut self, number: u16, window: Window) {
        self.changed.push((number, self.get(number), window));
        self.write(number, window);
    }

    fn get(&self, number: u16) -> Option<Window> {
        match self.paths {
            Some(paths) => Panes::read(paths).group(number),
            None => self.sample.group(number),
        }
    }

    fn write(&mut self, number: u16, window: Window) {
        match self.paths {
            Some(paths) => {
                paths.set_setting(&group_key(number), window.value());
            }
            None => {
                self.sample.set_group(number, window);
            }
        }
    }
}

/// Where the window of a group first stands: on the main screen, each number a little further down, as large as its
/// tiles take in the overlay.
fn first_place(group: &Tile, number: u16) -> Rect {
    let (x, y, ..) = versekit_core::screen::primary_area(true).unwrap_or((0, 0, 1920, 1080));
    let step = i32::from(number % 10) * GRID * 4;
    let across = i32::from(group.cells.0.max(2));
    let tall = if group.is_screen() { 40 * GRID } else { 160 };
    let size = (((across * 92 + 24) / GRID * GRID).max(MIN_SIZE.0), tall.max(MIN_SIZE.1));
    Rect::new(x + 80 + step, y + 80 + step, size.0, size.1)
}

/// Whether the group stands in a window of its own over the game, and where exactly.
fn window_rows(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile, places: &mut Places) {
    let kept = if edited.window > 0 { places.get(edited.window) } else { None };
    let mut out = kept.is_some_and(|window| window.out);
    if widgets::switch_row_help(ui, scheme, &t("tm_ed_fenster"), &t("tm_ed_fenster_h"), &mut out).changed() {
        if edited.window == 0 {
            edited.window = places.free;
        }
        let rect = kept.map_or_else(|| first_place(edited, edited.window), |window| window.rect);
        places.put(edited.window, Window { rect, out });
        return;
    }
    let Some(window) = kept.filter(|window| window.out) else { return };
    let mut rect = window.rect;
    ui.horizontal_wrapped(|row| {
        for (word, value, least) in [
            ("X".to_string(), &mut rect.x, -100_000),
            ("Y".to_string(), &mut rect.y, -100_000),
            (t("tm_ed_breite"), &mut rect.w, MIN_SIZE.0),
            (t("tm_ed_hoehe"), &mut rect.h, MIN_SIZE.1),
        ] {
            row.label(RichText::new(&word).color(color(scheme.sub)));
            let field = row.add(egui::DragValue::new(value).range(least..=100_000).speed(1.0));
            field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, format!("{word}, px")));
        }
    });
    if rect != window.rect {
        places.put(edited.window, Window { rect, out: true });
    }
}

/// What the window of a tile asks for.
enum Act {
    Copy,
    NewGroup,
    Into(String),
    Out,
    Apart,
    Pick,
    Hide,
    Remove,
}

/// The window of the tile `id` of `preset`; the tile it shows next, `None` once it is closed.
pub(super) fn window(
    ctx: &egui::Context,
    scheme: &Scheme,
    preset: &mut Preset,
    id: &str,
    places: &mut Places,
) -> Option<String> {
    let tile = preset.tile(id)?.clone();
    let groups: Vec<(String, String)> =
        preset.tiles.iter().filter(|tile| tile.is_group()).map(|group| (group.id(), group.title())).collect();
    let home = preset.group_of(id).map(Tile::id);
    let mut edited = tile.clone();
    let (mut act, mut done) = (None, false);
    let width = (ctx.content_rect().width() - 48.0).clamp(260.0, 460.0);
    let modal = egui::Modal::new(egui::Id::unique("telemetrie-element")).frame(egui::Frame::NONE).show(ctx, |ui| {
        ui.set_width(width);
        // On a low screen the window rolls, so its last buttons stay in reach.
        let tall = (ctx.content_rect().height() - 48.0).max(160.0);
        let area = egui::ScrollArea::vertical().id_salt("telemetrie-element").max_height(tall);
        area.auto_shrink([false, true]).show(ui, |ui| {
            widgets::card(ui, scheme, |ui| {
                ui.set_width(ui.available_width());
                widgets::card_title(ui, scheme, &tf("tm_ed_titel", &[("0", Arg::from(tile.usual_name()))]));
                ui.add_space(4.0);
                label_row(ui, scheme, &tile, &mut edited);
                size_row(ui, scheme, &mut edited);
                form_row(ui, scheme, &mut edited);
                if tile.control().is_some() {
                    guard_row(ui, scheme, &mut edited);
                }
                when_row(ui, scheme, &mut edited);
                let mut pinned = edited.pinned;
                if widgets::switch_row_help(ui, scheme, &t("tm_ed_fest"), &t("tm_ed_fest_h"), &mut pinned).changed() {
                    edited.pinned = pinned;
                }
                if tile.is_screen() {
                    page_row(ui, scheme, &mut edited);
                }
                if tile.is_frame() {
                    window_rows(ui, scheme, &mut edited, places);
                }
                ui.add_space(GAP / 2.0);
                ui.horizontal_wrapped(|row| {
                    let mut button = |icon: &str, text: String, wanted: Act| {
                        if row.add(widgets::Button::new(&text, ButtonKind::Normal, scheme).icon(icon)).clicked() {
                            act = Some(wanted);
                        }
                    };
                    button("copy", t("tm_ed_kopie"), Act::Copy);
                    if tile.is_group() {
                        button("layers", t("tm_ed_aufloesen"), Act::Apart);
                    } else if !tile.is_screen() {
                        button("folder", t("tm_ed_in_neue"), Act::NewGroup);
                        for (group, title) in groups.iter().filter(|(group, _)| home.as_ref() != Some(group)) {
                            button(
                                "folder-open",
                                tf("tm_ed_in", &[("0", Arg::from(title.as_str()))]),
                                Act::Into(group.clone()),
                            );
                        }
                        if home.is_some() {
                            button("log-out", t("tm_ed_heraus"), Act::Out);
                        }
                    }
                    button("list-checks", t("tm_aw_mehr"), Act::Pick);
                    button("eye-off", t("tm_ed_verstecken"), Act::Hide);
                    button("trash-2", t("tm_ed_weg"), Act::Remove);
                });
                ui.add_space(GAP / 2.0);
                let text = t("tm_ed_fertig");
                done = ui.add(widgets::Button::new(&text, ButtonKind::Strong, scheme)).clicked();
            })
        });
    });
    if edited != tile
        && let Some(slot) = preset.tile_mut(id)
    {
        *slot = edited;
    }
    let same = Some(id.to_string());
    let next = match act {
        None => same,
        Some(Act::Copy) => preset.duplicate(id).or(same),
        Some(Act::NewGroup) => preset.put_in_group(id, None).or(same),
        Some(Act::Into(group)) => preset.put_in_group(id, Some(&group)).and(same),
        Some(Act::Out) => {
            preset.take_out(id);
            same
        }
        Some(Act::Apart) => {
            preset.ungroup(id);
            None
        }
        Some(Act::Pick) => {
            places.pick = true;
            None
        }
        Some(Act::Hide) => {
            if let Some(tile) = preset.tile_mut(id) {
                tile.hidden = true;
            }
            None
        }
        Some(Act::Remove) => {
            preset.hide(id);
            None
        }
    };
    if done || modal.should_close() { None } else { next }
}

/// The label of the player: the field, the switch that shows any label, and the way back to the usual one.
fn label_row(ui: &mut Ui, scheme: &Scheme, tile: &Tile, edited: &mut Tile) {
    ui.horizontal_wrapped(|row| {
        let wide = (row.available_width() - 120.0).clamp(120.0, 260.0);
        let field = widgets::text_field(&mut edited.label, &tile.usual_name(), scheme);
        let field = row.add(field.desired_width(wide).char_limit(LABEL_MOST)).on_hover_text(t("tm_ed_name"));
        let named = t("tm_ed_name");
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &named));
        if !edited.label.is_empty() && widgets::icon_button(row, scheme, "undo-2", &t("tm_ed_standard")).clicked() {
            edited.label.clear();
        }
    });
    let mut shown = !edited.unlabelled;
    if widgets::switch_row(ui, scheme, &t("tm_ed_zeigen"), &mut shown).changed() {
        edited.unlabelled = !shown;
    }
}

/// How a button is pressed, and what that means.
fn guard_row(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile) {
    ui.add_space(4.0);
    ui.label(RichText::new(t("tm_druck")).color(color(scheme.sub)));
    ui.horizontal_wrapped(|row| {
        for guard in Guard::ALL {
            row.selectable_value(&mut edited.guard, guard, t(guard.text_key()));
        }
    });
    let meaning = t(&format!("{}_h", edited.guard.text_key()));
    ui.label(RichText::new(meaning).small().color(color(scheme.sub)));
    ui.add_space(4.0);
}

/// What the tile looks like, where there is a choice.
fn form_row(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile) {
    let forms = edited.forms();
    if forms.len() < 2 {
        return;
    }
    let control = edited.control().is_some();
    ui.horizontal_wrapped(|row| {
        row.label(RichText::new(t("tm_form")).color(color(scheme.sub)));
        for form in forms {
            row.selectable_value(&mut edited.form, *form, t(form.text_key(control)));
        }
    });
    ui.add_space(4.0);
}

/// When the tile shows in the overlay.
fn when_row(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile) {
    let word = t("tm_wenn");
    ui.horizontal_wrapped(|row| {
        row.label(RichText::new(&word).color(color(scheme.sub)));
        let picked = edited.when.name();
        let combo =
            egui::ComboBox::from_id_salt("telemetrie-wenn").selected_text(&picked).width(200.0).show_ui(row, |list| {
                for when in When::ALL {
                    list.selectable_value(&mut edited.when, when, when.name());
                }
            });
        widgets::name_combo(&combo.response, &word, &picked);
    });
    if edited.when != When::Always {
        ui.label(RichText::new(t("tm_wenn_h")).small().color(color(scheme.sub)));
    }
    ui.add_space(4.0);
}

/// The page a screen is turned to.
fn page_row(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile) {
    ui.horizontal_wrapped(|row| {
        row.label(RichText::new(t("tm_schirm_seite")).color(color(scheme.sub)));
        for page in Page::ALL {
            row.selectable_value(&mut edited.page, page, page.name());
        }
    });
    ui.add_space(4.0);
}

/// The exact size in cells.
fn size_row(ui: &mut Ui, scheme: &Scheme, edited: &mut Tile) {
    let (least, most) = (*CELLS.start(), *CELLS.end());
    ui.horizontal_wrapped(|row| {
        for (key, cells) in [("tm_ed_breite", &mut edited.cells.0), ("tm_ed_hoehe", &mut edited.cells.1)] {
            let word = t(key);
            row.label(RichText::new(&word).color(color(scheme.sub)));
            if widgets::icon_button(row, scheme, "minus", &format!("{word} −")).clicked() {
                *cells = cells.saturating_sub(1).max(least);
            }
            row.label(RichText::new(cells.to_string()).color(color(scheme.fg)));
            if widgets::icon_button(row, scheme, "plus", &format!("{word} +")).clicked() {
                *cells = (*cells + 1).min(most);
            }
            row.add_space(8.0);
        }
    });
}

/// The frames the menu "Add" offers, and the tiles the player hid, each a button that shows it again.
pub(super) fn frames_and_hidden(ui: &mut Ui, scheme: &Scheme, preset: &mut board::Preset, fits: bool) -> bool {
    let hidden: Vec<(String, String)> =
        preset.all_tiles().filter(|tile| tile.hidden).map(|tile| (tile.id(), tile.title())).collect();
    if !hidden.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(t("tm_versteckt")).strong().color(color(scheme.fg)));
        ui.horizontal_wrapped(|row| {
            for (id, title) in hidden {
                let button = widgets::Button::new(&title, ButtonKind::Normal, scheme).icon("eye");
                if row.add(button).clicked()
                    && let Some(tile) = preset.tile_mut(&id)
                {
                    tile.hidden = false;
                }
            }
        });
    }
    if fits {
        ui.add_space(4.0);
        ui.label(RichText::new(t("tm_add_rahmen")).strong().color(color(scheme.fg)));
        ui.horizontal_wrapped(|row| {
            let text = t("tm_gruppe");
            let button = widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("folder");
            if row.add(button).on_hover_text(t("tm_gruppe_h")).clicked() {
                preset.add_group();
            }
            let text = t("tm_schirm");
            let reason = t("tm_schirm_voll");
            let button = widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("monitor");
            let fits = preset.takes_screen();
            let button = if fits { button } else { button.blocked(Some(&reason)) };
            let about = if fits { t("tm_schirm_h") } else { reason.clone() };
            if row.add(button).on_hover_text(about).clicked() && fits {
                preset.add_screen();
            }
        });
    }
    fits
}

/// The cells of the board of a preset.
pub(super) const BOARD_CELL: f32 = CELL;
