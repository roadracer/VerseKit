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

//! Several tiles at once: picked with Ctrl and a click or, once the first is picked from its window, with a click or
//! Enter alone. The row above the board does the same to all of them, and takes changes back.

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use versekit_core::language::{Arg, t, tf};
use versekit_core::overlay_tabs::Panes;
use versekit_core::telemetry::board::{Alike, Board, Preset, place_kept};
use versekit_core::theme::Scheme;

use super::TelemetryBoard;
use super::editor::Places;
use super::history::Taken;
use crate::color;
use crate::layout::GAP;
use crate::widgets::{self, ButtonKind};

/// The tiles picked, on which preset.
#[derive(Default)]
pub(super) struct Picked {
    pub on: usize,
    pub ids: BTreeSet<String>,
}

impl Picked {
    /// Picks a tile or lets go of it.
    pub fn toggle(&mut self, id: String) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
    }

    /// Only what still stands on the shown preset stays picked.
    fn keep_to(&mut self, chosen: usize, preset: Option<&Preset>) {
        if self.on != chosen {
            (self.on, self.ids) = (chosen, BTreeSet::new());
        }
        self.ids.retain(|id| preset.is_some_and(|preset| preset.tile(id).is_some_and(|tile| !tile.hidden)));
    }
}

enum Act {
    Alike(Alike),
    Copy,
    Group,
    Pin(bool),
    Hide,
    Remove,
    Send(usize, bool),
    Drop,
}

enum Way {
    Undo,
    Redo,
    Restore,
}

impl TelemetryBoard {
    /// The row above the board: the way back and on, and what can be done to the tiles picked. It is there only once
    /// something was changed or picked.
    pub(super) fn edit_row(&mut self, ui: &mut Ui, scheme: &Scheme) {
        let chosen = self.chosen.min(self.board.presets.len().saturating_sub(1));
        self.picked.keep_to(chosen, self.board.presets.get(chosen));
        let mut way = self.keys(ui);
        let (undo, redo) = (self.history.can_undo(), self.history.can_redo());
        if !undo && !redo && self.picked.ids.is_empty() {
            return;
        }
        let mut act = None;
        ui.horizontal_wrapped(|row| {
            let mut step = |icon: &str, text: &str, on: bool, wanted: Way| {
                let shown = row.add_enabled_ui(on, |row| widgets::icon_button(row, scheme, icon, text)).inner;
                if shown.clicked() {
                    way = Some(wanted);
                }
            };
            step("undo-2", &t("tm_rueckgaengig"), undo, Way::Undo);
            step("rotate-cw", &t("tm_wiederholen"), redo, Way::Redo);
            step("rotate-ccw", &t("tm_alles_zurueck"), undo, Way::Restore);
            if !self.picked.ids.is_empty() {
                act = picked_buttons(row, scheme, &self.board, &self.picked);
            }
        });
        ui.add_space(GAP);
        if let Some(act) = act {
            self.act(act);
        }
        let taken = match way {
            None => return,
            Some(Way::Undo) => self.history.undo(),
            Some(Way::Redo) => self.history.redo(),
            Some(Way::Restore) => {
                let panes = match self.paths.as_ref().filter(|_| self.saves) {
                    Some(paths) => Panes::read(paths),
                    None => self.sample_windows.clone(),
                };
                self.history.restore(|number| panes.group(number))
            }
        };
        if let Some(taken) = taken {
            self.take_over(ui.ctx(), taken);
        }
    }

    /// Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z) outside of text, and Esc, which lets go of the tiles picked.
    fn keys(&mut self, ui: &Ui) -> Option<Way> {
        use egui::{Key, Modifiers};
        if ui.ctx().text_edit_focused() || self.editing.is_some() {
            return None;
        }
        let (undo, redo, escape) = ui.input_mut(|input| {
            let again = input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
            let redo = input.consume_key(Modifiers::COMMAND, Key::Y) || again;
            let undo = input.consume_key(Modifiers::COMMAND, Key::Z);
            (undo, redo, !self.picked.ids.is_empty() && input.consume_key(Modifiers::NONE, Key::Escape))
        });
        if escape {
            self.picked.ids.clear();
        }
        match (undo, redo) {
            (true, _) => Some(Way::Undo),
            (_, true) => Some(Way::Redo),
            _ => None,
        }
    }

    fn act(&mut self, act: Act) {
        let ids: Vec<String> = self.picked.ids.iter().cloned().collect();
        let Some(preset) = self.board.presets.get_mut(self.picked.on) else { return };
        // In the order of the board, not of the names.
        let order: Vec<String> = preset.all_tiles().map(|tile| tile.id()).filter(|id| ids.contains(id)).collect();
        match act {
            Act::Alike(what) => preset.make_alike(&order, what),
            Act::Copy => self.picked.ids = order.iter().filter_map(|id| preset.duplicate(id)).collect(),
            Act::Group => {
                let mut group: Option<String> = None;
                for id in &order {
                    let into = preset.put_in_group(id, group.as_deref());
                    group = group.or(into);
                }
                if let Some(group) = group {
                    self.picked.ids = BTreeSet::from([group]);
                }
            }
            Act::Pin(pinned) => order.iter().for_each(|id| {
                if let Some(tile) = preset.tile_mut(id) {
                    tile.pinned = pinned;
                }
            }),
            Act::Hide => order.iter().for_each(|id| {
                if let Some(tile) = preset.tile_mut(id) {
                    tile.hidden = true;
                }
            }),
            Act::Remove => order.iter().for_each(|id| {
                preset.hide(id);
            }),
            Act::Send(to, keep) => {
                self.board.send(self.picked.on, &order, to, keep);
                self.picked.ids.clear();
            }
            Act::Drop => self.picked.ids.clear(),
        }
    }

    /// The presets as a step of the history has them; the tabs chosen here and in the overlay stay on their presets.
    fn take_over(&mut self, ctx: &egui::Context, taken: Taken) {
        let before = self.board.presets.clone();
        self.board.replace(taken.presets);
        let after = self.board.presets.clone();
        // A preset that comes back by the history does not come back a second time by the line that offers it.
        self.undo = None;
        self.replace(ctx, |place| place_kept(&before, &after, place));
        self.chosen = taken.chosen.min(after.len().saturating_sub(1));
        let paths = self.paths.as_ref().filter(|_| self.saves);
        let mut places = Places::new(paths, &mut self.sample_windows, 0);
        for (number, window) in taken.windows {
            places.set_back(number, window);
        }
    }
}

/// What can be done to the tiles picked.
fn picked_buttons(row: &mut Ui, scheme: &Scheme, board: &Board, picked: &Picked) -> Option<Act> {
    let preset = board.presets.get(picked.on)?;
    let tiles: Vec<_> = picked.ids.iter().filter_map(|id| preset.tile(id)).collect();
    let mut act = None;
    row.add_space(8.0);
    row.label(RichText::new(tf("tm_aw_zahl", &[("0", Arg::from(tiles.len() as i64))])).color(color(scheme.fg)));
    let mut button = |icon: &str, key: &str, wanted: Act| {
        let text = t(key);
        if widgets::icon_button(row, scheme, icon, &text).clicked() {
            act = Some(wanted);
        }
    };
    if tiles.len() > 1 {
        button("move-horizontal", "tm_aw_breite", Act::Alike(Alike::Width));
        button("move-vertical", "tm_aw_hoehe", Act::Alike(Alike::Height));
        button("layout-grid", "tm_aw_reihe", Act::Alike(Alike::Together));
    }
    button("copy", "tm_ed_kopie", Act::Copy);
    if tiles.iter().all(|tile| !tile.is_group()) {
        button("folder", "tm_ed_in_neue", Act::Group);
    }
    if tiles.iter().all(|tile| tile.pinned) {
        button("pin-off", "tm_aw_loesen", Act::Pin(false));
    } else {
        button("pin", "tm_ed_fest", Act::Pin(true));
    }
    button("eye-off", "tm_ed_verstecken", Act::Hide);
    button("trash-2", "tm_ed_weg", Act::Remove);
    if board.presets.len() > 1 {
        for (keep, key) in [(false, "tm_aw_verschieben"), (true, "tm_aw_kopieren")] {
            let word = t(key);
            let combo =
                egui::ComboBox::from_id_salt(("telemetrie-auswahl", keep)).selected_text(&word).show_ui(row, |list| {
                    for (at, preset) in board.presets.iter().enumerate().filter(|(at, _)| *at != picked.on) {
                        if list.selectable_label(false, preset.title()).clicked() {
                            act = Some(Act::Send(at, keep));
                        }
                    }
                });
            widgets::name_combo(&combo.response, &word, "");
        }
    }
    let text = t("tm_aw_ende");
    if row.add(widgets::Button::new(&text, ButtonKind::Normal, scheme)).clicked() {
        act = Some(Act::Drop);
    }
    act
}
