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

//! The desk on the page of the telemetry, and the window of the connection to the game over it.

use super::*;
use crate::desk::{Asked, Feed};

impl TelemetryBoard {
    /// Draws the desk over the whole room of `ui`; tells which page a button of it opens.
    pub fn show_desk(
        &mut self,
        ui: &mut Ui,
        scheme: &Scheme,
        party: &mut dyn FnMut(&mut Ui, &str, bool),
    ) -> Option<&'static str> {
        self.start(ui.ctx());
        let (state, link) = self.snapshot();
        let now = Instant::now();
        let live = link == Link::Reading;
        let body = {
            let mut body = self.body.lock().unwrap_or_else(PoisonError::into_inner);
            let count = |key: &str| match state.read_key(key, now) {
                Some(Reading::Whole(n)) => Some(n),
                _ => None,
            };
            let health = state.read_key("gesundheit", now).and_then(|r| r.number());
            if self.saves && live {
                body.step(health, count("ereignis_tode"), count("ereignis_erscheinen"));
            }
            body.clone()
        };
        let outfit = self.outfit.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let feed = Feed {
            live: live.then_some((&state, &body)),
            off: link == Link::Off,
            outfit: &outfit,
            paths: self.paths.as_ref().filter(|_| self.saves),
            scheme: scheme.id,
        };
        let asked = self.desk.show(ui, &feed, party);
        if asked == Some(Asked::Connect) {
            self.connect_open = true;
        }
        if self.connect_open {
            self.connection(ui.ctx(), scheme, link);
        }
        match asked {
            Some(Asked::Page(page)) => Some(page),
            _ => None,
        }
    }

    /// How the program reaches the game: the state, the switch of the telemetry and its passphrase.
    fn connection(&mut self, ctx: &egui::Context, scheme: &Scheme, link: Link) {
        let mut open = true;
        let title = t("tm_verbindung");
        egui::Window::new(RichText::new(&title).strong())
            .id(egui::Id::unique("desk-connection"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(520.0);
                widgets::hint(ui, scheme, &t(link.text_key()));
                ui.add_space(GAP);
                if let Some(paths) = self.paths.as_ref().filter(|_| self.saves) {
                    let mut on = versekit_core::telemetry::enabled(paths);
                    ui.horizontal(|ui| {
                        if ui.add(widgets::Toggle::new(&mut on, scheme)).changed() {
                            paths.set_setting(versekit_core::telemetry::SETTING, Value::Bool(on));
                        }
                        ui.label(t("tm_titel"));
                    });
                    ui.add_space(GAP);
                }
                self.passphrase_card(ui, scheme, None);
            });
        self.connect_open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
    }
}
