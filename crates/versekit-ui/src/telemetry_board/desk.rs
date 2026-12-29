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

#[derive(Default, Debug, PartialEq)]
pub(crate) struct FooterRates {
    pub client: Option<f64>,
    pub server: Option<f64>,
    pub ping: Option<f64>,
    pub shard: Option<String>,
    pub debug_missing: bool,
}

fn live_rates(state: &State, link: Link, now: Instant) -> FooterRates {
    if link != Link::Reading {
        return FooterRates::default();
    }
    let metric = |key| state.received_number(key, now).filter(|n| n.is_finite() && *n >= 0.0);
    let shard = match state.read_key("shard", now) {
        Some(Reading::Text(id)) if !id.trim().is_empty() => Some(versekit_core::shard::Shard { id }.short()),
        _ => None,
    };
    FooterRates {
        client: metric("fps"),
        server: metric("server_fps"),
        ping: metric("ping"),
        shard,
        debug_missing: state.has_group(9, now) && !state.has_debug(now),
    }
}

#[test]
fn footer_rates_require_explicit_fresh_values_and_a_live_link() {
    let now = Instant::now();
    let mut state = State::default();
    // Game → debug → ping contains a real 0, server FPS wrapper lacks its float.
    assert!(state.take(&[74, 11, 42, 9, 58, 5, 13, 0, 0, 0, 0, 66, 0], now));
    assert_eq!(live_rates(&state, Link::Reading, now), FooterRates { ping: Some(0.0), ..Default::default() });
    // A replacement packet reports only server FPS (30.0).
    assert!(state.take(&[74, 9, 42, 7, 66, 5, 13, 0, 0, 240, 65], now));
    assert_eq!(live_rates(&state, Link::Reading, now), FooterRates { server: Some(30.0), ..Default::default() });
    assert!(state.take(&[74, 7, 42, 5, 13, 0, 0, 112, 66], now));
    assert_eq!(live_rates(&state, Link::Reading, now), FooterRates { client: Some(60.0), ..Default::default() });
    assert_eq!(live_rates(&state, Link::Waiting, now), FooterRates::default());
    assert_eq!(live_rates(&state, Link::Reading, now + std::time::Duration::from_secs(60)), FooterRates::default());
    assert!(state.take(&[74, 2, 8, 1], now));
    assert!(live_rates(&state, Link::Reading, now).debug_missing);
}

#[test]
fn footer_keeps_the_region_and_leading_zeroes_until_disconnect() {
    let mut shard = None;
    follow_shard(&mut shard, "<Join PU> shard[pub_euw1b_12345678_030]");
    assert_eq!(shard.as_ref().unwrap().short(), "euw1b · 030");
    follow_shard(&mut shard, "<Join PU> shard[pub_use1a_12345678_004]");
    assert_eq!(shard.as_ref().unwrap().short(), "use1a · 004");
    follow_shard(&mut shard, "<Channel Disconnection>");
    assert!(shard.is_none());
}

impl TelemetryBoard {
    /// Share the desk reader. An absent stream must never display preview data.
    pub(crate) fn footer_rates(&mut self, ctx: &egui::Context, running: bool) -> FooterRates {
        if !self.saves {
            return Default::default();
        }
        self.start_reader(ctx);
        let (state, link) = self.snapshot();
        let mut rates = live_rates(&state, link, Instant::now());
        rates.debug_missing = rates.debug_missing && self.debug_switch_missing();
        if versekit_core::streamer::active()
            || matches!(state.read_key("spielzustand", Instant::now()), Some(Reading::Choice("tm_c_spiel_menue")))
        {
            rates.shard = None;
        } else if running && rates.shard.is_none() {
            rates.shard = self.log_shard.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|s| s.short());
        }
        rates
    }

    /// Draws the desk over the whole room of `ui`; tells which page a button of it opens.
    pub fn show_desk(
        &mut self,
        ui: &mut Ui,
        scheme: &Scheme,
        party: &mut crate::desk::PartyPanel<'_>,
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
