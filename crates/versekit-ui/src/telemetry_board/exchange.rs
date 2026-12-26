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

//! A preset into a file and out of one. What a file holds is shown first; only the button there adds it, as another
//! own preset.

use egui::{RichText, Ui};
use versekit_core::language::{Arg, t, tf};
use versekit_core::telemetry::board::{Preset, Tile};
use versekit_core::telemetry::console_file::{self, ENDING, Found, Refused};
use versekit_core::theme::Scheme;

use super::TelemetryBoard;
use crate::color;
use crate::file_dialog::{self, Filters, Pending};
use crate::layout::GAP;
use crate::widgets::{self, ButtonKind};

const FILES: Filters = &[("HoboKit", &["json"])];

#[derive(Default)]
pub(super) struct Exchange {
    /// The preset to write, with the dialog that asks where.
    saving: Option<(Box<Preset>, Pending)>,
    opening: Option<Pending>,
    pub(super) shown: Option<Shown>,
}

/// What the window says.
pub(super) enum Shown {
    /// What the file holds.
    Look(Box<Found>),
    Refused(Refused),
    /// Written to this place, or not.
    Saved(Result<String, ()>),
}

impl Exchange {
    /// Asks where to write the preset.
    pub(super) fn save(&mut self, ctx: &egui::Context, preset: &Preset) {
        let bad = |c: char| c.is_control() || r#"<>:"/\|?*."#.contains(c);
        let name: String = preset.title().chars().map(|c| if bad(c) { '_' } else { c }).collect();
        let pending =
            file_dialog::save_file(ctx, &t("tm_datei_speichern"), FILES, None, &format!("{}.{ENDING}", name.trim()));
        self.saving = Some((Box::new(preset.clone()), pending));
    }

    pub(super) fn open(&mut self, ctx: &egui::Context) {
        self.opening = Some(file_dialog::open_file(ctx, &t("tm_datei_oeffnen"), FILES, None));
    }

    #[cfg(test)]
    pub(super) fn answer_save(&mut self, preset: &Preset, answer: Pending) {
        self.saving = Some((Box::new(preset.clone()), answer));
    }

    #[cfg(test)]
    pub(super) fn answer_open(&mut self, answer: Pending) {
        self.opening = Some(answer);
    }

    /// Takes the answers of the dialogs.
    pub(super) fn step(&mut self) {
        if let Some((preset, pending)) = &self.saving
            && let Some(answer) = pending.take()
        {
            if let Some(mut path) = answer.filter(|path| !path.is_empty()) {
                if !path.to_lowercase().ends_with(".json") {
                    path.push_str(&format!(".{ENDING}"));
                }
                let written = console_file::write(preset, &path).map(|()| path).map_err(drop);
                self.shown = Some(Shown::Saved(written));
            }
            self.saving = None;
        }
        if let Some(answer) = self.opening.as_ref().and_then(Pending::take) {
            self.opening = None;
            if let Some(path) = answer.filter(|path| !path.is_empty()) {
                self.shown = Some(match console_file::read(&path) {
                    Ok(found) => Shown::Look(Box::new(found)),
                    Err(refused) => Shown::Refused(refused),
                });
            }
        }
    }
}

/// How a tile stands in the list: its real name, so a label cannot pass a button off as another, then the label.
fn listed(tile: &Tile) -> String {
    let usual = tile.usual_name();
    let label = tile.label.trim();
    let name = if label.is_empty() || label == usual { usual } else { format!("{usual} ({label})") };
    let held = if tile.is_group() { &tile.inside[..] } else { &[] };
    if held.is_empty() {
        return name;
    }
    format!("{name}: {}", held.iter().map(listed).collect::<Vec<_>>().join(", "))
}

impl TelemetryBoard {
    /// The window of what was read or written.
    pub(super) fn show_exchange(&mut self, ui: &mut Ui, scheme: &Scheme) {
        self.exchange.step();
        let Some(shown) = &self.exchange.shown else { return };
        let ctx = ui.ctx();
        let width = (ctx.content_rect().width() - 48.0).clamp(260.0, 480.0);
        let full = self.board.presets.len() >= versekit_core::telemetry::board::MOST;
        let (mut add, mut close) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("telemetrie-datei")).frame(egui::Frame::NONE).show(ctx, |ui| {
            ui.set_width(width);
            widgets::card(ui, scheme, |ui| {
                ui.set_width(ui.available_width());
                let say = |ui: &mut Ui, text: &str, tone| {
                    ui.add(egui::Label::new(RichText::new(text).color(color(tone))).wrap());
                    ui.add_space(4.0);
                };
                match shown {
                    Shown::Look(found) => {
                        let title = tf("tm_datei_titel", &[("0", Arg::from(found.preset.title()))]);
                        widgets::card_title(ui, scheme, &title);
                        look(ui, scheme, found);
                        say(ui, &t(if full { "tm_datei_voll" } else { "tm_datei_neu" }), scheme.sub);
                    }
                    Shown::Refused(refused) => {
                        widgets::card_title(ui, scheme, &t("tm_datei_nicht"));
                        say(ui, &t(refused.text_key()), scheme.fg);
                    }
                    Shown::Saved(Ok(path)) => {
                        widgets::card_title(ui, scheme, &t("tm_datei_fertig"));
                        say(ui, path, scheme.sub);
                    }
                    Shown::Saved(Err(())) => {
                        widgets::card_title(ui, scheme, &t("tm_datei_nicht"));
                        say(ui, &t("tm_datei_schreiben"), scheme.fg);
                    }
                }
                ui.add_space(GAP / 2.0);
                ui.horizontal_wrapped(|row| {
                    let looks = matches!(shown, Shown::Look(_));
                    if looks && !full {
                        let text = t("tm_datei_dazu");
                        add = row.add(widgets::Button::new(&text, ButtonKind::Strong, scheme).icon("plus")).clicked();
                    }
                    let text = t(if looks { "tm_datei_doch_nicht" } else { "tm_ed_fertig" });
                    close = row.add(widgets::Button::new(&text, ButtonKind::Normal, scheme)).clicked();
                });
            })
        });
        let close = close || modal.should_close();
        if !add && !close {
            return;
        }
        if let Some(Shown::Look(found)) = self.exchange.shown.take()
            && add
            && let Some(at) = self.board.add_found(found.preset)
        {
            self.chosen = at;
        }
    }
}

/// The content of a file: the buttons and the values by their names, what is left out.
fn look(ui: &mut Ui, scheme: &Scheme, found: &Found) {
    let area = egui::ScrollArea::vertical().id_salt("telemetrie-datei-inhalt").max_height(260.0);
    area.auto_shrink([false, true]).show(ui, |ui| {
        for (key, wanted) in [("tm_add_steuerung", 0), ("tm_add_geraete", 1), ("tm_add_rahmen", 2)] {
            let kind = |tile: &&Tile| if tile.is_frame() { 2 } else { usize::from(tile.control().is_none()) };
            let names: Vec<String> =
                found.preset.tiles.iter().filter(|tile| kind(tile) == wanted).map(listed).collect();
            if names.is_empty() {
                continue;
            }
            ui.label(RichText::new(t(key)).strong().color(color(scheme.fg)));
            ui.add(egui::Label::new(RichText::new(names.join(", ")).color(color(scheme.sub))).wrap());
            ui.add_space(4.0);
        }
    });
    if found.unknown > 0 {
        let text = tf("tm_datei_unbekannt", &[("0", Arg::from(found.unknown as i64))]);
        ui.add(egui::Label::new(RichText::new(text).color(color(scheme.accent))).wrap());
        ui.add_space(4.0);
    }
}
