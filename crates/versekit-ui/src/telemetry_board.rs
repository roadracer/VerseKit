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

//! The values of the game telemetry on the overview: a row of tabs with the presets, to move, and a "+" as the last
//! one, the values of the chosen preset as tiles to drag, resize and hide, and the settings, which the gear in the
//! chosen tab opens: the preset, the whole board, and every value of the catalogue the preset does not show, to add. It shows only while the game serves the telemetry; without
//! it the overview stays as it was.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use egui::{RichText, Sense, Stroke, Ui, pos2, vec2};
#[cfg(not(test))]
use versekit_core::injuries::Phrases;
use versekit_core::jsonio::Value;
use versekit_core::language::{Arg, t, tf};
#[cfg(not(test))]
use versekit_core::logsource::LogSource;
use versekit_core::outfit::{Outfit, Slot};
use versekit_core::overlay_tabs::Panes;
use versekit_core::paths::Paths;
use versekit_core::streamdeck::{self, Seat, SeatWatch, WorkWatch};
#[cfg(not(test))]
use versekit_core::telemetry;
#[cfg(not(test))]
use versekit_core::telemetry::biometrics::Tail;
use versekit_core::telemetry::biometrics::{self, Body, Card};
use versekit_core::telemetry::board::{self, Board, Form, Kind};
use versekit_core::telemetry::catalog::{self, Entry, Group, Reading};
use versekit_core::telemetry::controls::{self, Control};
use versekit_core::telemetry::look::{self, Gauge, Tone};
use versekit_core::telemetry::warnings::Limits;
use versekit_core::telemetry::{Link, Reader, State};
use versekit_core::theme::{Color, Scheme};

mod desk;
mod editor;
mod exchange;
mod history;
mod passphrase_card;
mod selection;
mod tabs;

use crate::control_tile::{self, Reach};
use crate::layout::GAP;
use crate::tiles::{self, TileTexts};
use crate::widgets::{self, ButtonKind};
use crate::{color, icons};

/// How long after the overview was drawn the reader still wakes the window.
#[cfg_attr(test, allow(dead_code))]
const WAKE_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);
/// How often the overview looks whether the telemetry came, while it does not.
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// The values of the game telemetry on the overview.
pub struct TelemetryBoard {
    /// Started when the overview is first drawn on real data, so a window that never shows it reads nothing.
    reader: Option<Reader>,
    /// The data folder, for the setting the reader asks before each connection.
    #[cfg_attr(test, allow(dead_code))]
    paths: Option<Paths>,
    /// The window the reader wakes when new values come, and when it drew the board last: only a window that shows
    /// the overview is woken.
    window: Arc<Mutex<Option<(egui::Context, Instant)>>>,
    pub board: Board,
    pub chosen: usize,
    /// Saved to the settings (real data); the sample keeps its changes to itself.
    saves: bool,
    /// The last preset deleted or reset, to take it back: its place, how it was, and what happened.
    undo: Option<(usize, board::Preset, Undo)>,
    /// The thresholds of the warnings, which colour the rings of the supplies.
    pub limits: Limits,
    /// The biometrics card: shown or not, and the values beside the figure.
    pub card: Card,
    /// The injuries the Game.log told of; on real data a thread of its own reads them.
    body: Arc<Mutex<Body>>,
    /// What the pilot wears, by the Game.log.
    outfit: Arc<Mutex<Outfit>>,
    log_shard: Arc<Mutex<Option<versekit_core::shard::Shard>>>,
    outfit_requested: Arc<std::sync::atomic::AtomicBool>,
    /// The thread reading the Game.log is started.
    #[cfg_attr(test, allow(dead_code))]
    body_read: bool,
    /// Follows the seat of the player, for the preset that follows it.
    seat: SeatWatch,
    /// Follows the working mode of the ship (fight, mining), as the seat.
    work: WorkWatch,
    /// The settings of the chosen preset and of the board are open.
    pub settings_open: bool,
    /// The field of the name takes the keyboard in the next frame (a preset was just added).
    name_wanted: bool,
    /// The tile whose window is open.
    editing: Option<String>,
    /// The tiles picked, for what is done to several at once.
    picked: selection::Picked,
    /// What was changed on the presets, to take it back.
    history: history::History,
    /// A preset on its way into a file or out of one.
    exchange: exchange::Exchange,
    /// The pages of the screens as the settings had them last, and when they were read: the overlay turns them too.
    pages_read: Option<(Instant, board::Pages)>,
    /// The windows of the groups on the sample, which keeps its changes to itself.
    sample_windows: Panes,
    /// The tab of the overlay in the settings, moved along when the presets changed their places, and the frame it
    /// was moved in: only that frame writes it, the overlay chooses it itself otherwise.
    overlay_tab: Option<(u64, usize)>,
    /// That tab as last moved here, and when.
    last_overlay_tab: Option<(Instant, usize)>,
    /// The passphrase of the telemetry: the field to paste it and which one counts.
    key: passphrase_card::PassphraseCard,
    local_only: bool,
    /// The debug switch of the game profile as last read and when: read at most every [`DEBUG_SWITCH_EVERY`].
    debug_switch: Option<(Instant, Option<bool>)>,
    /// The desk: the page of the telemetry.
    pub desk: crate::desk::Desk,
    /// The window of the connection to the game is open.
    connect_open: bool,
}

/// The time between two looks at the pages the overlay turned.
const PAGES_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// The time between two looks at the debug switch of the game profile.
const DEBUG_SWITCH_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// The text key of the hint that the game sends no debug values: its switch is off.
pub const DEBUG_OFF_HINT: &str = "tm_hinweis_debug_aus";

/// What can be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    Removed,
    Reset,
}

impl TelemetryBoard {
    pub(crate) fn with_local_only(mut self, local_only: bool) -> Self {
        self.local_only = local_only;
        self
    }

    /// The sample of the preview: the values of a flight, shown always.
    pub fn sample() -> Self {
        TelemetryBoard {
            reader: Some(Reader::sample()),
            paths: None,
            window: Arc::default(),
            board: Board::shipped(),
            chosen: 0,
            saves: false,
            undo: None,
            limits: Limits::default(),
            card: Card::default(),
            body: Arc::new(Mutex::new(crate::biometrics_card::sample_body())),
            outfit: Arc::new(Mutex::new(sample_outfit())),
            log_shard: Arc::default(),
            outfit_requested: Arc::default(),
            body_read: true,
            seat: SeatWatch::default(),
            work: WorkWatch::default(),
            settings_open: false,
            name_wanted: false,
            editing: None,
            picked: Default::default(),
            history: Default::default(),
            exchange: Default::default(),
            pages_read: None,
            sample_windows: Panes::default(),
            overlay_tab: None,
            last_overlay_tab: None,
            key: Default::default(),
            local_only: false,
            debug_switch: None,
            desk: crate::desk::Desk::new(None, true),
            connect_open: false,
        }
    }

    /// The sample of the preview while the game serves no telemetry: the tiles of the presets stand empty and dimmed.
    pub fn sample_waiting() -> Self {
        TelemetryBoard { reader: Some(Reader::quiet(Link::Waiting)), ..Self::sample() }
    }

    /// Under test: as while the player has the telemetry turned off.
    #[cfg(test)]
    pub(crate) fn turn_off(&mut self) {
        self.reader = Some(Reader::quiet(Link::Off));
    }

    /// On real data: the saved presets, and a reader that waits for the game.
    pub fn with_files(paths: &Paths) -> Self {
        let board = Board::read(paths);
        let chosen = paths.setting_int(board::SETTING_TAB, 0, Some(0), None) as usize;
        let chosen = chosen.min(board.presets.len().saturating_sub(1));
        let saved = paths.setting(crate::desk::SETTING).map(|v| v.as_str().to_string());
        // The tab follows the seat as the presets did before.
        let follow = board.follow_seat;
        TelemetryBoard {
            reader: None,
            paths: Some(Paths::new(paths.host.clone())),
            window: Arc::default(),
            board,
            chosen,
            saves: true,
            undo: None,
            limits: Limits::read(paths),
            card: Card::read(paths),
            body: Arc::default(),
            outfit: Arc::default(),
            log_shard: Arc::default(),
            outfit_requested: Arc::default(),
            body_read: false,
            seat: SeatWatch::default(),
            work: WorkWatch::default(),
            settings_open: false,
            name_wanted: false,
            editing: None,
            picked: Default::default(),
            history: Default::default(),
            exchange: Default::default(),
            pages_read: None,
            sample_windows: Panes::default(),
            overlay_tab: None,
            last_overlay_tab: None,
            key: Default::default(),
            local_only: false,
            debug_switch: None,
            desk: crate::desk::Desk::new(saved.as_deref(), follow),
            connect_open: false,
        }
    }

    /// Starts the reader on real data at the first drawing; the unit tests never connect.
    fn start(&mut self, ctx: &egui::Context) {
        self.outfit_requested.store(true, std::sync::atomic::Ordering::Relaxed);
        self.start_reader(ctx);
    }

    fn start_reader(&mut self, ctx: &egui::Context) {
        *self.window.lock().unwrap_or_else(PoisonError::into_inner) = Some((ctx.clone(), Instant::now()));
        if !self.saves
            && let Some(reader) = &self.reader
        {
            reader.refresh_sample(Instant::now());
        }
        #[cfg(not(test))]
        if self.saves
            && self.reader.is_none()
            && let Some(paths) = &self.paths
        {
            let own = Paths::new(paths.host.clone());
            let wake = Arc::clone(&self.window);
            self.reader = Some(Reader::start(
                telemetry::passphrase_of(Paths::new(paths.host.clone())),
                move || telemetry::enabled(&own),
                move || {
                    if let Some((ctx, drawn)) = wake.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
                        && drawn.elapsed() < WAKE_WITHIN
                    {
                        // A delay, however short: egui draws two pictures for a request without one.
                        ctx.request_repaint_after(std::time::Duration::from_millis(1));
                    }
                },
            ));
        }

        #[cfg(not(test))]
        if self.saves
            && !self.body_read
            && let Some(paths) = &self.paths
        {
            self.body_read = true;
            read_injuries(
                Paths::new(paths.host.clone()),
                Arc::downgrade(&self.body),
                Arc::downgrade(&self.outfit),
                Arc::clone(&self.log_shard),
                Arc::clone(&self.outfit_requested),
            );
        }
    }

    /// Only the real SDK reader can supply values for a voluntary group share.
    pub(crate) fn party_metrics(
        &mut self,
        ctx: &egui::Context,
        place: bool,
        armor_v1: bool,
        quantum_v1: bool,
        since: &mut Instant,
    ) -> serde_json::Value {
        use serde_json::{Value as Json, json};
        if !self.saves || !self.desk.party_live_allowed() {
            return Json::Null;
        }
        if self.reader.is_none() {
            self.start_reader(ctx);
        }
        let (state, link) = self.snapshot();
        if link != Link::Reading {
            return Json::Null;
        }
        let now = Instant::now();
        let text = |key| party_text(key, state.read_key(key, now)?);
        let number = |key| state.received_number(key, now).filter(|n| n.is_finite());
        let percent = |key| number(key).filter(|n| (0.0..=1.0).contains(n)).map(|n| (n * 100.0).round() as u8);
        let role = match state.read_key("rolle", now) {
            Some(Reading::Choice("tm_c_pilot")) => Some("pilot"),
            Some(Reading::Choice("tm_c_schuetze")) => Some("gunner"),
            Some(Reading::Choice("tm_c_besatzung")) => Some("crew"),
            _ => None,
        };
        let motion = state.read_key("fortbewegung", now);
        let foot = matches!(motion, Some(Reading::Choice("tm_c_zu_fuss" | "tm_c_eva")));
        let seat = match (foot, versekit_core::streamdeck::Seat::of(&state, now)) {
            (true, _) => Some("foot"),
            (_, Some(versekit_core::streamdeck::Seat::Gunner)) => Some("turret"),
            (_, Some(versekit_core::streamdeck::Seat::Ground)) => Some("vehicle"),
            (_, Some(versekit_core::streamdeck::Seat::Ship)) => Some("ship"),
            _ => None,
        };
        let aboard = seat.is_some() && !foot;
        let mut metrics = json!({"character":text("spielername"),"health":percent("gesundheit"),"seat":seat,
            "ship":aboard.then(||text("schiff_klasse")).flatten(),"role":aboard.then_some(role).flatten(),
            "shields":aboard.then(||percent("schilde")).flatten(),
            "hull":aboard.then(||percent("zustand")).flatten(),"speed":aboard.then(||number("tempo")).flatten().filter(|n| (0.0..=u32::MAX as f64).contains(n)).map(|n| n.round() as u32),
            "place":if place {text("ort")} else {None}});
        if quantum_v1 && party_quantum(seat, state.read_key("quantum_status", now)) {
            metrics["quantum"] = Json::Bool(true);
        }
        if foot && armor_v1 && self.body_read {
            self.outfit_requested.store(true, std::sync::atomic::Ordering::Relaxed);
            let outfit = self.outfit.lock().unwrap_or_else(PoisonError::into_inner);
            let slots = outfit.party_armor();
            if slots.iter().any(Option::is_some) {
                metrics["armor"] = json!(slots);
            }
        }
        let alerts = state.take_party_vehicle_alerts(since, now);
        if aboard {
            for (key, active) in ["hit", "missile", "radar"].into_iter().zip(alerts) {
                if active {
                    metrics[key] = Json::Bool(true);
                }
            }
        }
        // Only the established live biometrics monitor supplies injuries. A
        // missing health frame cannot attest that the cached body is current.
        if metrics["health"].is_number() && self.body_read {
            let count = |key| match state.read_key(key, now) {
                Some(Reading::Whole(n)) => Some(n),
                _ => None,
            };
            let mut body = self.body.lock().unwrap_or_else(PoisonError::into_inner);
            body.step(number("gesundheit"), count("ereignis_tode"), count("ereignis_erscheinen"));
            if body.any() {
                metrics["injured"] = Json::Bool(true);
            }
        }
        if metrics.as_object().is_some_and(|v| v.values().any(|n| !n.is_null())) { metrics } else { Json::Null }
    }

    pub(crate) fn chart_location(&mut self, ctx: &egui::Context) -> versekit_core::telemetry::ChartLocation {
        if !self.saves {
            return Default::default();
        }
        if self.reader.is_none() {
            self.start_reader(ctx);
        }
        ctx.request_repaint_after(versekit_core::telemetry::FRESH / 3);
        self.reader.as_ref().map(Reader::chart_location).unwrap_or_default()
    }

    pub(crate) fn chart_ship(&mut self, ctx: &egui::Context) -> Option<String> {
        if !self.saves {
            return None;
        }
        if self.reader.is_none() {
            self.start_reader(ctx);
        }
        self.reader.as_ref()?.chart_ship()
    }

    fn snapshot(&self) -> (State, Link) {
        self.reader.as_ref().map(Reader::snapshot).unwrap_or((State::default(), Link::Waiting))
    }

    /// Whether to say that the game's debug switch is off: the stream is live, the chosen preset shows debug values,
    /// none of them is in the stream, and the profile does not say the switch is on.
    fn debug_hint_due(&mut self, state: &State, now: Instant) -> bool {
        let wants_debug = self
            .board
            .presets
            .get(self.chosen)
            .is_some_and(|preset| preset.shown_tiles().filter_map(board::Tile::entry).any(Entry::is_debug));
        if !wants_debug || state.has_debug(now) {
            return false;
        }
        self.debug_switch_missing()
    }

    fn debug_switch_missing(&mut self) -> bool {
        let Some(paths) = self.paths.as_ref() else { return false };
        let switch = match self.debug_switch {
            Some((at, switch)) if at.elapsed() < DEBUG_SWITCH_EVERY => switch,
            _ => {
                let switch = versekit_core::telemetry::game_switch::debug_read(paths, None);
                self.debug_switch = Some((Instant::now(), switch));
                switch
            }
        };
        switch != Some(true)
    }

    /// The settings as the board holds them; nothing on the sample.
    pub fn setting_values(&self) -> Vec<(&'static str, Value)> {
        if !self.saves {
            return Vec::new();
        }
        let mut values = vec![
            (board::SETTING, self.board.to_value()),
            (board::SETTING_TAB, Value::int(self.chosen as i64)),
            (biometrics::SETTING, self.card.to_value()),
            (board::SETTING_HIDE_EMPTY, Value::Bool(self.board.hide_empty)),
            (board::SETTING_FOLLOW_SEAT, Value::Bool(self.board.follow_seat)),
            (crate::desk::SETTING, Value::str(self.desk.text())),
        ];
        values.extend(self.overlay_tab.map(|(_, tab)| (board::SETTING_OVERLAY_TAB, Value::int(tab as i64))));
        values
    }

    /// The injuries now.
    pub fn injuries(&self) -> Body {
        self.body.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether the board shows: while the game serves the telemetry.
    pub fn showing(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| r.link() == Link::Reading)
    }

    /// Whether the board stands on the page: once the reader runs (the first drawing starts it), unless the player
    /// turned the telemetry off. While the game serves nothing its tiles stand dimmed with a dash.
    pub fn visible(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| r.link() != Link::Off)
    }

    /// Draws the biometrics card and the tiles of the chosen preset; the tiles dimmed and empty while the game serves
    /// no telemetry, nothing while the telemetry is off.
    pub fn show(&mut self, ui: &mut Ui, scheme: &Scheme, texts: &TileTexts) {
        if !self.visible() {
            return;
        }
        let (state, link) = self.snapshot();
        let live = link == Link::Reading;
        // Values left over from a game that ended do not show: the tiles stand empty until it sends again.
        let state = if live { state } else { State::default() };
        let now = Instant::now();
        crate::settings::setting_group(ui, scheme, &t("tm_titel"));
        if !live {
            widgets::hint(ui, scheme, &t(link.text_key()));
        } else if self.debug_hint_due(&state, now) {
            widgets::hint(ui, scheme, &t(DEBUG_OFF_HINT));
        }
        // Where the game asks or refuses, the field to paste into stands right here.
        if matches!(link, Link::NoPassphrase | Link::WrongPassphrase) {
            self.passphrase_card(ui, scheme, None);
        }
        // The injuries follow the telemetry: a death, a spawn or a full health again clears them.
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
        crate::projection::wear(ui.ctx(), &self.outfit.lock().unwrap_or_else(PoisonError::into_inner));
        // One card for the whole board: its tiles stand apart from the tiles of the overview below. The cells of the
        // board are room the tiles are dragged into and grown over, so the card is noted as a board.
        self.edit_row(ui, scheme);
        let shown = widgets::card(ui, scheme, |ui| {
            ui.set_width(ui.available_width());
            self.body(ui, scheme, texts, &state, &body, now, live);
            if live && let Some(preset) = self.board.presets.get(self.chosen) {
                status_line(ui, scheme, preset, &state, &body, now, &self.limits);
            }
        });
        widgets::drawn_cards::note_board(shown.response.rect);
        ui.add_space(GAP);
        // The values change about twenty times a second; the page shows them five times a second.
        if live {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// Turns the screens the overlay turned since the last look. Only what changed in the settings counts: a page
    /// turned here a moment ago is not saved yet.
    fn follow_pages(&mut self, now: Instant) {
        let Some(paths) = self.paths.as_ref().filter(|_| self.saves) else { return };
        if self.pages_read.as_ref().is_some_and(|(at, _)| now.saturating_duration_since(*at) < PAGES_EVERY) {
            return;
        }
        let Some(saved) = Board::pages_saved(paths) else { return };
        let known = self.pages_read.replace((now, saved.clone())).map(|(_, pages)| pages);
        // The first look compares with what this window began with.
        let known = known.unwrap_or_else(|| self.board.pages());
        for (preset, id, page) in saved.iter().filter(|page| !known.contains(page)) {
            board::turn(&mut self.board.presets, *preset, id, *page);
            self.history.follow(|presets| {
                board::turn(presets, *preset, id, *page);
            });
        }
    }

    /// The tiles of the chosen preset, and the biometrics card at their top left while it is shown.
    #[allow(clippy::too_many_arguments)]
    fn body(
        &mut self,
        ui: &mut Ui,
        scheme: &Scheme,
        texts: &TileTexts,
        state: &State,
        body: &Body,
        now: Instant,
        live: bool,
    ) {
        self.follow_pages(now);
        let chosen = self.chosen.min(self.board.presets.len().saturating_sub(1));
        // The card stands at the top left of the board; the board keeps that corner free.
        let origin = ui.cursor().min;
        let card_size = (self.card.on && live).then(|| card_size(&self.card, ui.available_width()));
        // Without the game every tile stands, so each can be taken off the preset.
        let hide_empty = self.board.hide_empty && live;
        let free_window = if self.editing.is_some() { self.board.free_window() } else { 0 };
        let Some(preset) = self.board.presets.get_mut(chosen) else { return };
        // A value the game does not send shows no tile while the switch leaves those out; it stays on the preset.
        let picked = &self.picked.ids;
        let drawing = editor::Drawing { scheme, texts, state, now, live, hide_empty, picked, limits: self.limits };
        let mut placed = Vec::new();
        let empty = if preset.tiles.is_empty() {
            Some("tm_leer")
        } else if !preset.tiles.iter().any(|tile| drawing.shows(tile)) {
            Some("tm_leer_wartet")
        } else {
            None
        };
        if card_size.is_some() || empty.is_none() {
            let salt = format!("telemetrie-{chosen}");
            // What the board changed: order, sizes, hidden values, the groups.
            let drawn = drawing.board(ui, &salt, &preset.tiles, texts, card_size, editor::BOARD_CELL);
            preset.tiles = drawn.tiles;
            if let Some(id) = drawn.asked {
                // With one picked, or with Ctrl, a click picks; else it opens the window of the tile.
                if !self.picked.ids.is_empty() || ui.input(|input| input.modifiers.command) {
                    self.picked.toggle(id);
                } else {
                    self.editing = Some(id);
                }
            }
        }
        if let Some(key) = empty {
            widgets::hint(ui, scheme, &t(key));
        }
        if let Some(id) = self.editing.take() {
            let paths = self.paths.as_ref().filter(|_| self.saves);
            let mut places = editor::Places::new(paths, &mut self.sample_windows, free_window);
            self.editing = editor::window(ui.ctx(), scheme, preset, &id, &mut places);
            if places.pick {
                self.picked.toggle(id);
            }
            placed = places.changed;
        }
        self.history.look(&self.board.presets, chosen, placed, now);
        if let Some(size) = card_size {
            let limits = self.limits;
            let rect = egui::Rect::from_min_size(origin, size);
            // Before its content, so the button and the figure in it lie on top and get their clicks.
            let card = ui.interact(rect, ui.make_persistent_id("biometrie-karte"), Sense::click());
            crate::biometrics_card::tile(ui, scheme, rect, body, state, now, &limits);
            self.card_handle(ui, scheme, &card, texts);
        }
    }

    /// The biometrics card can be resized like a tile: its bottom right corner is dragged (snapping to halves of a
    /// cell across and down), or Shift and the arrow keys change it while it is selected.
    fn card_handle(&mut self, ui: &mut Ui, scheme: &Scheme, card: &egui::Response, texts: &TileTexts) {
        let rect = card.rect;
        let width = ui.max_rect().width();
        let name = format!("{}, {}", t("tm_bio_titel"), card_size_name(&self.card));
        card.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if card.has_focus() {
            let step = |ui: &Ui, key: egui::Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, key));
            let (w, h) = (&mut self.card.width_halves, &mut self.card.height_halves);
            if step(ui, egui::Key::ArrowRight) {
                *w = (*w + 1).min(*biometrics::WIDTHS.end());
            }
            if step(ui, egui::Key::ArrowLeft) {
                *w = w.saturating_sub(1).max(*biometrics::WIDTHS.start());
            }
            if step(ui, egui::Key::ArrowDown) {
                *h = (*h + 1).min(*biometrics::HEIGHTS.end());
            }
            if step(ui, egui::Key::ArrowUp) {
                *h = h.saturating_sub(1).max(*biometrics::HEIGHTS.start());
            }
            let ring = egui::Stroke::new(2.0, color(scheme.accent));
            ui.painter().rect_stroke(rect.shrink(1.0), crate::box_radius(scheme), ring, egui::StrokeKind::Inside);
        }
        let corner = egui::Rect::from_min_max(rect.max - egui::Vec2::splat(tiles::RESIZE_CORNER), rect.max);
        let handle = ui
            .interact(corner, ui.make_persistent_id("biometrie-ecke"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
            .on_hover_text(texts.size);
        if ui.rect_contains_pointer(rect) || handle.dragged() {
            let stroke = Stroke::new(1.5, color(scheme.accent));
            for step in [5.0, 9.0, 13.0] {
                let a = pos2(rect.right() - step, rect.bottom() - 3.0);
                let b = pos2(rect.right() - 3.0, rect.bottom() - step);
                ui.painter().line_segment([a, b], stroke);
            }
        }
        if let Some(pointer) = ui.ctx().pointer_interact_pos().filter(|_| handle.dragged() || handle.drag_stopped()) {
            let snapped = snapped_card(rect.min, pointer, width);
            let preview = egui::Rect::from_min_size(rect.min, card_size_of(snapped, width));
            ui.painter().rect_stroke(
                preview,
                crate::box_radius(scheme),
                Stroke::new(2.0, color(scheme.accent)),
                egui::StrokeKind::Outside,
            );
            if handle.drag_stopped() {
                (self.card.width_halves, self.card.height_halves) = snapped;
            }
        }
    }

    /// Whether the telemetry comes, so the chosen preset takes values, buttons and frames; starts the reader on real
    /// data and looks again while it waits for the game.
    pub fn hides_values(&mut self, ctx: &egui::Context) -> bool {
        self.start(ctx);
        if self.reader.as_ref().is_some_and(|r| r.link().looks_again()) {
            ctx.request_repaint_after(LOOK_EVERY);
        }
        self.visible() && !self.board.presets.is_empty()
    }

    /// The values the chosen preset does not show, by group below the name of the preset, each a button that adds it;
    /// whether there were any. Nothing while no telemetry comes.
    pub fn show_hidden(&mut self, ui: &mut Ui, scheme: &Scheme) -> bool {
        if !self.hides_values(ui.ctx()) {
            return false;
        }
        let chosen = self.chosen.min(self.board.presets.len().saturating_sub(1));
        let Some(preset) = self.board.presets.get_mut(chosen) else { return false };
        crate::settings::setting_group(ui, scheme, &t("s_ub_telemetrie"));
        hidden_values(ui, scheme, preset);
        true
    }

    /// The tabs of the presets with the "+" at their end, at the top of the overview, and the way back after a preset
    /// was deleted or reset; nothing without telemetry.
    pub fn show_tabs(&mut self, ui: &mut Ui, scheme: &Scheme) {
        self.start(ui.ctx());
        if self.reader.as_ref().is_some_and(|r| r.link().looks_again()) {
            ui.ctx().request_repaint_after(LOOK_EVERY);
        }
        // The tab of the overlay was written with the frame that moved it.
        self.overlay_tab = self.overlay_tab.filter(|(frame, ..)| *frame == ui.ctx().cumulative_frame_nr());
        if !self.visible() {
            return;
        }
        let (state, _) = self.snapshot();
        let now = Instant::now();
        let seat = Seat::of(&state, now);
        self.follow_seat(seat, now);
        self.follow_work(streamdeck::work_page(&state, now), seat, now);
        self.chosen = self.chosen.min(self.board.presets.len().saturating_sub(1));
        let titles: Vec<String> = self.board.presets.iter().map(board::Preset::title).collect();
        let row = tabs::Row {
            titles: &titles,
            chosen: self.chosen,
            settings_open: self.settings_open,
            missing: &self.board.missing(),
            consoles: &self.board.consoles(),
            can_add: titles.len() < board::MOST,
        };
        match row.show(ui, scheme) {
            None => {}
            Some(tabs::Act::Choose(at)) => self.chosen = at,
            Some(tabs::Act::Settings) => self.settings_open = !self.settings_open,
            Some(tabs::Act::Remove) => self.remove_chosen(ui.ctx()),
            Some(tabs::Act::Move(from, to)) => {
                if self.board.move_preset(from, to) {
                    self.replace(ui.ctx(), |place| board::place_after_move(place, from, to));
                }
            }
            Some(tabs::Act::AddOwn) => {
                let taken = |name: &String| titles.contains(name);
                let name = (1..).map(|n: i64| tf("tm_preset_neu", &[("0", Arg::from(n))])).find(|name| !taken(name));
                if let Some(at) = self.board.add_own(&name.unwrap_or_default()) {
                    // An empty preset: its settings give the name and hold the values to add.
                    (self.chosen, self.settings_open, self.name_wanted) = (at, true, true);
                }
            }
            Some(tabs::Act::Open) => self.exchange.open(ui.ctx()),
            Some(tabs::Act::Bring(kind)) => {
                if let Some(at) = self.board.add_shipped(kind) {
                    self.chosen = at;
                }
            }
        }
        ui.add_space(GAP);
        self.undo_row(ui, scheme);
        self.show_exchange(ui, scheme);
    }

    /// The presets changed their places: the chosen tab here and the one of the overlay stay on their presets.
    fn replace(&mut self, ctx: &egui::Context, place: impl Fn(usize) -> usize) {
        self.chosen = place(self.chosen);
        self.undo = self.undo.take().map(|(at, preset, what)| match what {
            Undo::Removed => (at, preset, what),
            Undo::Reset => (place(at), preset, what),
        });
        let Some(paths) = self.paths.as_ref().filter(|_| self.saves) else { return };
        // Settings are written by a thread of their own: a second change right after the first builds on that one.
        let before = match self.last_overlay_tab {
            Some((at, tab)) if at.elapsed() < std::time::Duration::from_secs(1) => tab,
            _ => paths.setting_int(board::SETTING_OVERLAY_TAB, 0, Some(0), None) as usize,
        };
        let after = place(before);
        self.last_overlay_tab = Some((Instant::now(), after));
        self.overlay_tab = Some((ctx.cumulative_frame_nr(), after));
    }

    fn remove_chosen(&mut self, ctx: &egui::Context) {
        let at = self.chosen;
        let Some(before) = self.board.presets.get(at).cloned() else { return };
        if self.board.remove(at) {
            self.replace(ctx, |place| board::place_after_removal(place, at));
            self.undo = Some((at, before, Undo::Removed));
            self.settings_open = false;
        }
    }

    /// The settings the gear of the chosen tab opens: the preset (its name, the overlay, back to how it came), the
    /// switches of the whole board, the passphrase. Whether they are open; nothing is drawn without telemetry.
    pub fn show_settings(&mut self, ui: &mut Ui, scheme: &Scheme) -> bool {
        if !self.visible() || !self.settings_open {
            return false;
        }
        let chosen = self.chosen.min(self.board.presets.len().saturating_sub(1));
        let title = self.board.presets.get(chosen).map(board::Preset::title).unwrap_or_default();
        crate::settings::setting_group(ui, scheme, &tf("tm_einstellen", &[("0", Arg::from(title))]));
        widgets::card(ui, scheme, |ui| {
            ui.set_width(ui.available_width());
            self.preset_row(ui, scheme);
        });
        ui.add_space(GAP);
        crate::settings::setting_group(ui, scheme, &t("s_ub_allgemein"));
        widgets::card(ui, scheme, |ui| {
            ui.set_width(ui.available_width());
            self.board_switches(ui, scheme);
        });
        ui.add_space(GAP);
        let link = self.snapshot().1;
        let refused = matches!(link, Link::NoPassphrase | Link::WrongPassphrase).then(|| t(link.text_key()));
        // Where the game asks or refuses, the field stands above the tiles already.
        if refused.is_none() {
            self.passphrase_card(ui, scheme, None);
        }
        true
    }

    fn passphrase_card(&mut self, ui: &mut Ui, scheme: &Scheme, refused: Option<&str>) {
        let paths = self.paths.as_ref().filter(|_| self.saves);
        self.key.show(ui, scheme, paths, refused, self.local_only);
    }

    /// The seat at `now` (`None` without telemetry): when it changed and the switch is on, the preset of the new seat
    /// is chosen. A preset the player chose stays until the seat changes again.
    fn follow_seat(&mut self, seat: Option<Seat>, now: Instant) {
        if let Some(page) = self.seat.step(seat, now)
            && self.board.follow_seat
            && let Some(at) = self.board.preset_for_seat(page)
        {
            self.chosen = at;
        }
    }

    /// The same for the working mode in a seat of a ship, where the game tells it: fight and mining have a preset.
    fn follow_work(&mut self, page: Option<Option<streamdeck::DevicePage>>, seat: Option<Seat>, now: Instant) {
        if let Some(page) = self.work.step(page, now)
            && seat == Some(Seat::Ship)
            && self.board.follow_seat
            && let Some(at) = self.board.preset_for_seat(page)
        {
            self.chosen = at;
        }
    }

    fn preset_row(&mut self, ui: &mut Ui, scheme: &Scheme) {
        let Some(preset) = self.board.presets.get_mut(self.chosen) else { return };
        let wants_name = std::mem::take(&mut self.name_wanted);
        let (mut reset, mut save) = (false, false);
        let writes = self.saves && self.paths.is_some();
        ui.horizontal_wrapped(|row| {
            // A preset without a name of its own shows the one of its kind.
            let (label, usual) = (t("tm_name"), t(preset.kind.text_key()));
            let width = row.text_style_height(&egui::TextStyle::Body) * 12.0;
            let field =
                widgets::text_field(&mut preset.name, &usual, scheme).desired_width(width).char_limit(NAME_MOST);
            let field = row.add(field).on_hover_text(&label);
            if wants_name {
                field.request_focus();
            }
            let mut overlay = preset.overlay;
            let label = t("tm_im_overlay");
            if widgets::switch_row_help(row, scheme, &label, &t("tm_im_overlay_h"), &mut overlay).changed() {
                preset.overlay = overlay;
            }
            if preset.kind != Kind::Own {
                let text = t("tm_zuruecksetzen");
                let shipped = preset.is_shipped();
                let reason = t("tm_zuruecksetzen_h");
                let button = widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("rotate-ccw");
                let button = if shipped { button.blocked(Some(&reason)) } else { button };
                reset = row.add(button).on_hover_text(&reason).clicked() && !shipped;
            }
            // The sample writes nothing.
            if writes {
                let text = t("tm_datei_speichern");
                save = row.add(widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("download")).clicked();
            }
        });
        if save && let Some(preset) = self.board.presets.get(self.chosen) {
            self.exchange.save(ui.ctx(), preset);
        }
        let before = self.board.presets.get(self.chosen).cloned();
        if reset && self.board.reset(self.chosen) {
            self.undo = before.map(|p| (self.chosen, p, Undo::Reset));
        }
    }

    /// The switches of the whole board, the same on every tab.
    fn board_switches(&mut self, ui: &mut Ui, scheme: &Scheme) {
        // The biometrics card above the tiles belongs to no preset.
        let label = t("tm_bio_zeigen");
        widgets::switch_row_help(ui, scheme, &label, &t("tm_bio_zeigen_h"), &mut self.card.on);
        // Two switches of the whole board, also for the dashboard of the overlay.
        let label = t("tm_leere_aus");
        widgets::switch_row_help(ui, scheme, &label, &t("tm_leere_aus_h"), &mut self.board.hide_empty);
        let label = t("tm_sitz_folgen");
        widgets::switch_row_help(ui, scheme, &label, &t("tm_sitz_folgen_h"), &mut self.board.follow_seat);
    }

    /// The line after a delete or a reset: what happened, and the way back.
    fn undo_row(&mut self, ui: &mut Ui, scheme: &Scheme) {
        let Some((at, preset, what)) = self.undo.clone() else { return };
        let key = if what == Undo::Removed { "tm_geloescht" } else { "tm_zurueckgesetzt" };
        let said = tf(key, &[("0", Arg::from(preset.title()))]);
        let (mut back, mut close) = (false, false);
        ui.horizontal_wrapped(|row| {
            row.label(RichText::new(&said).color(color(scheme.sub)));
            let text = t("tm_rueckgaengig");
            back = row.add(widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("undo-2")).clicked();
            close = widgets::icon_button(row, scheme, "x", &t("tm_hinweis_zu")).clicked();
        });
        ui.add_space(GAP);
        if back {
            match what {
                Undo::Removed => {
                    let at = at.min(self.board.presets.len());
                    self.board.insert(at, preset);
                    self.replace(ui.ctx(), |place| board::place_after_insertion(place, at));
                    self.chosen = at;
                }
                Undo::Reset => {
                    if let Some(slot) = self.board.presets.get_mut(at) {
                        *slot = preset;
                    }
                    self.chosen = at;
                }
            }
        }
        if back || close {
            self.undo = None;
        }
    }
}

/// The least room of a ring the player chose, smaller than one the tile takes by itself.
const RING_SMALL: f32 = 20.0;

/// The most letters the name of a preset has.
const NAME_MOST: usize = 40;

/// Heavy armour with a backpack and three weapons, for the preview.
fn sample_outfit() -> Outfit {
    Outfit::of(&[
        (Slot::Suit, "qrt_mantis_undersuit_01_05_01"),
        (Slot::Torso, "rrs_specialist_heavy_core_06_01_01"),
        (Slot::Arms, "rrs_specialist_heavy_arms_06_01_01"),
        (Slot::Legs, "rrs_specialist_heavy_legs_06_01_01"),
        (Slot::Helmet, "qrt_combat_heavy_helmet_04_01_01"),
        (Slot::Backpack, "rrs_combat_heavy_backpack_01_04_01"),
        (Slot::BackRight, "ksar_sniper_ballistic_01"),
        (Slot::BackLeft, "hdgw_rifle_ballistic_01"),
        (Slot::Side, "crlf_medgun_01_msn_rwd02"),
    ])
}

// Only keep the current shard. A new log or a disconnect invalidates the last join.
fn follow_shard(current: &mut Option<versekit_core::shard::Shard>, line: &str) {
    if let Some(join) = versekit_core::shard::join_in(line) {
        versekit_core::shard::keep_private(&join.shard);
        *current = Some(join.shard);
    } else if line.contains("<Channel Disconnection>") || line.contains("<Leave PU>") {
        *current = None;
    }
}

/// Reads the injuries the Game.log tells of into `body`, once a second in a thread of its own, from now on; a new
/// Game.log (the game started again) clears them. What the pilot wears is read from the whole Game.log. The thread ends with the board.
#[cfg(not(test))]
fn read_injuries(
    paths: Paths,
    body: std::sync::Weak<Mutex<Body>>,
    outfit: std::sync::Weak<Mutex<Outfit>>,
    log_shard: Arc<Mutex<Option<versekit_core::shard::Shard>>>,
    outfit_requested: Arc<std::sync::atomic::AtomicBool>,
) {
    // Without the thread the figure stays unhurt; nothing else depends on it.
    let _detached = std::thread::Builder::new().name("versekit-verletzungen".into()).spawn(move || {
        let phrases = Phrases::of(&LogSource::sources_of(&paths));
        let mut tail: Option<(String, Tail)> = None;
        let mut outfit_loaded = false;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let (Some(body), Some(outfit)) = (body.upgrade(), outfit.upgrade()) else { return };
            let Some(log) = paths.game_log(None) else {
                tail = None;
                outfit.lock().unwrap_or_else(PoisonError::into_inner).clear();
                *log_shard.lock().unwrap_or_else(PoisonError::into_inner) = None;
                continue;
            };
            // Another game folder chosen: its log is followed from its end.
            if tail.as_ref().is_none_or(|(path, _)| *path != log) {
                outfit.lock().unwrap_or_else(PoisonError::into_inner).clear();
                let mut from_now = Tail::new(&log);
                from_now.lines();
                // Joining may predate opening HoboKit. Scan once off the UI thread, then reuse the existing tail.
                let mut current = None;
                if let Ok(file) = std::fs::File::open(&log) {
                    use std::io::{BufRead, BufReader};
                    for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
                        follow_shard(&mut current, &String::from_utf8_lossy(&line));
                    }
                }
                *log_shard.lock().unwrap_or_else(PoisonError::into_inner) = current;
                outfit_loaded = false;
                body.lock().unwrap_or_else(PoisonError::into_inner).clear();
                tail = Some((log.clone(), from_now));
            }
            // Load once when local biometrics or an enabled party share needs the outfit.
            if !outfit_loaded && outfit_requested.load(std::sync::atomic::Ordering::Relaxed) {
                let mut worn = Outfit::default();
                worn.take_log(std::path::Path::new(&log));
                *outfit.lock().unwrap_or_else(PoisonError::into_inner) = worn;
                outfit_loaded = true;
            }
            let Some((_, tail)) = tail.as_mut() else { continue };
            let (lines, restarted) = tail.lines();
            if restarted || !lines.is_empty() {
                let mut current = log_shard.lock().unwrap_or_else(PoisonError::into_inner);
                if restarted {
                    *current = None;
                }
                for line in &lines {
                    follow_shard(&mut current, line);
                }
            }
            let mut body = body.lock().unwrap_or_else(PoisonError::into_inner);
            let mut outfit = outfit.lock().unwrap_or_else(PoisonError::into_inner);
            if restarted {
                body.clear();
                outfit.clear();
            }
            for line in &lines {
                body.take_line(&phrases, line, None);
                outfit.take_line(line);
            }
        }
    });
}

/// The least width of a square cell of the board of the telemetry: about the small tiles of the overlay, five to
/// eight of them in a row of a usual window.
pub const CELL: f32 = 130.0;

/// How strongly the tiles show while the game serves no telemetry.
const DIMMED: f32 = 0.45;

/// The ring of a value, where it has one, with the thresholds of the warnings.
pub(crate) fn gauge_of(entry: &Entry, reading: Option<&Reading>, limits: &Limits) -> Option<Gauge> {
    reading.and_then(|r| look::gauge(entry, r, limits))
}

/// The orange between the yellow and the red of the warnings; the same in every scheme.
pub const ORANGE: Color = versekit_core::theme::WARNING_ORANGE;

/// The colour of a tone of a ring in `scheme`: a value that is well and the green of a scale in the good green of the
/// scheme, the warnings in yellow, orange and red.
pub fn tone_colour(scheme: &Scheme, tone: Tone) -> Color {
    match tone {
        Tone::Accent | Tone::Green => scheme.good,
        Tone::Yellow => scheme.yellow,
        Tone::Orange => ORANGE,
        Tone::Red => scheme.red,
        Tone::Blue => scheme.blue,
    }
}

/// The colour of a scale at `place` (0 to 1), mixed between its two stops.
pub fn scale_colour(scheme: &Scheme, scale: &look::Scale, place: f32) -> Color {
    let (a, b, share) = scale.between(place);
    tone_colour(scheme, a).mix(tone_colour(scheme, b), f64::from(share))
}

/// The ring of a value, or the rose of the compass, around `center`.
fn ring_or_rose(
    ui: &Ui,
    scheme: &Scheme,
    entry: &Entry,
    reading: Option<&Reading>,
    center: egui::Pos2,
    radius: f32,
    gauge: Option<Gauge>,
) {
    if entry.key == "kompass" {
        let heading = reading.and_then(Reading::number).filter(|v| v.is_finite());
        crate::compass_band::rose(ui, scheme, center, radius, heading);
    } else {
        ring(ui, scheme, center, radius, gauge);
    }
}

/// Where the ring of three quarters starts (lower left) and how far it turns.
const RING_START: f32 = std::f32::consts::PI * 0.75;
const RING_TURN: f32 = std::f32::consts::PI * 1.5;
/// The mark on a scale: its radius and the edge in the ground around it.
const MARK_RADIUS: f32 = 4.0;
const MARK_EDGE: f32 = 1.0;
/// How far beyond its radius a ring reaches, at most: its mark with the edge (the line of a fill reaches 2).
pub(crate) const RING_REACH: f32 = MARK_RADIUS + MARK_EDGE / 2.0 + 0.5;

/// A ring of three quarters around the symbol: filled to its share in the colour of its level, or the colour scale
/// over the whole ring with a mark where the value stands.
pub(crate) fn ring(ui: &Ui, scheme: &Scheme, center: egui::Pos2, radius: f32, gauge: Option<Gauge>) {
    let point = |share: f32| {
        let a = RING_START + RING_TURN * share;
        pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
    };
    let arc = |from: f32, to: f32| -> Vec<egui::Pos2> {
        let steps = 40;
        (0..=steps).map(|i| point(from + (to - from) * i as f32 / steps as f32)).collect()
    };
    match gauge {
        Some(Gauge::Range { at, scale }) => {
            // The scale in short pieces, each in the colour of its middle.
            let steps = 36;
            for i in 0..steps {
                let (from, to) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
                let tint = scale_colour(scheme, &scale, (from + to) / 2.0);
                ui.painter().line_segment([point(from), point(to)], Stroke::new(3.0, color(tint)));
            }
            // The mark: a dot in the colour of the text, ringed in the ground, with the colour under it in its middle,
            // so it stands out of the scale on any ground.
            let mark = point(at);
            ui.painter().circle(mark, MARK_RADIUS, color(scheme.fg), Stroke::new(MARK_EDGE, color(scheme.bg)));
            ui.painter().circle_filled(mark, MARK_RADIUS / 2.0, color(scale_colour(scheme, &scale, at)));
        }
        fill => {
            let track = Stroke::new(4.0, color(tiles::bar_track(scheme)));
            ui.painter().add(egui::Shape::line(arc(0.0, 1.0), track));
            if let Some(Gauge::Fill { share, tone }) =
                fill.filter(|g| matches!(g, Gauge::Fill { share, .. } if *share > 0.0))
            {
                let lit = Stroke::new(4.0, color(tone_colour(scheme, tone)));
                ui.painter().add(egui::Shape::line(arc(0.0, share), lit));
            }
        }
    }
}

fn party_quantum(seat: Option<&str>, status: Option<Reading>) -> bool {
    matches!(seat, Some("ship" | "turret")) && matches!(status, Some(Reading::Choice("tm_c_q_reise")))
}

fn party_text(key: &str, reading: Reading) -> Option<String> {
    let value = match reading {
        ref r if key == "ort" => catalog::place_of(catalog::entry(key)?, r)?,
        Reading::Text(s) => s,
        _ => return None,
    };
    (!value.is_empty() && value.chars().count() <= 120 && !value.chars().any(char::is_control)).then_some(value)
}

/// What the lamps of the board of warnings carry on them, in the order of [`catalog::LAMPS`]: the names of the
/// board of the ship, the same in every language.
const LAMP_LABELS: [&str; 10] = ["PWR", "WPN", "THR", "SHLD", "COOL", "QDRV", "RADR", "PROX", "HIT", "MISL"];
/// Room between the lamps of the board.
const LAMP_GAP: f32 = 3.0;
/// The most a lamp is tall.
const LAMP_TALL: f32 = 30.0;
/// How long a blinking lamp stays lit and dark, in seconds.
const LAMP_BLINK: f64 = 0.5;

/// The fill and the writing of a lamp in `state` (see [`catalog::lamp_states`]); a blinking lamp has two looks,
/// `lit` says which. The colours are those of the scheme: the yellow of a small warning, the red of a large one, the
/// good colour of one that is well.
fn lamp_look(scheme: &Scheme, state: u8, lit: bool) -> (Color, Color) {
    let faint = |tone: Color| tone.mix(scheme.surface, 0.8);
    match state {
        1 => (faint(scheme.good), scheme.good),
        3..=6 => {
            let tone = if state >= 5 { scheme.red } else { scheme.yellow };
            if state == 4 || state == 6 || lit { (tone, scheme.bg) } else { (faint(tone), tone) }
        }
        _ => (faint(scheme.sub), scheme.sub.mix(scheme.surface, 0.4)),
    }
}

/// Whether a blinking lamp is in its lit half at `time`; with motion reduced it stays lit.
pub(crate) fn lamp_lit(time: f64) -> bool {
    versekit_core::motion::reduced() || (time / LAMP_BLINK) as i64 % 2 == 0
}

/// The grid of lamps in `rect` that makes the lamps largest: two columns of five or five columns of two.
fn lamp_grid(rect: egui::Rect) -> (usize, usize) {
    let size = |columns: usize, rows: usize| {
        let across = (rect.width() - LAMP_GAP * (columns - 1) as f32) / columns as f32;
        let down = ((rect.height() - LAMP_GAP * (rows - 1) as f32) / rows as f32).min(LAMP_TALL);
        across.min(down)
    };
    if size(5, 2) > size(2, 5) { (5, 2) } else { (2, 5) }
}

/// The board of the ten warning lamps in `rect`, each in the look of its state; `labels` writes the name of the
/// lamp on it where it fits whole. Blinking lamps change with `time` and ask for a new frame.
pub(crate) fn lamp_board(ui: &Ui, scheme: &Scheme, rect: egui::Rect, states: [u8; 10], time: f64, labels: bool) {
    let (columns, rows) = lamp_grid(rect);
    let across = ((rect.width() - LAMP_GAP * (columns - 1) as f32) / columns as f32).max(1.0);
    let down = ((rect.height() - LAMP_GAP * (rows - 1) as f32) / rows as f32).clamp(1.0, LAMP_TALL);
    let used = vec2(
        across * columns as f32 + LAMP_GAP * (columns - 1) as f32,
        down * rows as f32 + LAMP_GAP * (rows - 1) as f32,
    );
    let origin = rect.center() - used / 2.0;
    let font = egui::TextStyle::Small.resolve(ui.style());
    let fits = labels
        && LAMP_LABELS.iter().all(|label| {
            let size = ui.painter().layout_no_wrap((*label).to_string(), font.clone(), egui::Color32::WHITE).size();
            size.x + 6.0 <= across && size.y + 2.0 <= down
        });
    let still = versekit_core::motion::reduced();
    let lit = lamp_lit(time);
    let radius = crate::control_radius(scheme);
    for (i, state) in states.into_iter().enumerate() {
        let (column, row) = (i % columns, i / columns);
        let at = origin + vec2(column as f32 * (across + LAMP_GAP), row as f32 * (down + LAMP_GAP));
        let lamp = egui::Rect::from_min_size(at, vec2(across, down));
        let (fill, ink) = lamp_look(scheme, state, lit);
        let edge = if state == 2 { Stroke::new(1.0, color(scheme.line)) } else { Stroke::NONE };
        ui.painter().rect(lamp, radius, color(fill), edge, egui::StrokeKind::Inside);
        if fits {
            ui.painter().text(lamp.center(), egui::Align2::CENTER_CENTER, LAMP_LABELS[i], font.clone(), color(ink));
        }
    }
    if !still && states.iter().any(|state| matches!(state, 3 | 5)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// The ten lamps in one row in `rect`, for the line that closes the board.
fn lamp_strip(ui: &Ui, scheme: &Scheme, rect: egui::Rect, states: [u8; 10], time: f64) {
    let across = (rect.width() - LAMP_GAP * 9.0) / 10.0;
    let font = egui::TextStyle::Small.resolve(ui.style());
    let lit = lamp_lit(time);
    for (i, state) in states.into_iter().enumerate() {
        let left = rect.left() + i as f32 * (across + LAMP_GAP);
        let lamp = egui::Rect::from_min_size(pos2(left, rect.top()), vec2(across, rect.height()));
        let (fill, ink) = lamp_look(scheme, state, lit);
        ui.painter().rect_filled(lamp, crate::control_radius(scheme), color(fill));
        ui.painter().text(lamp.center(), egui::Align2::CENTER_CENTER, LAMP_LABELS[i], font.clone(), color(ink));
    }
    if !versekit_core::motion::reduced() && states.iter().any(|state| matches!(state, 3 | 5)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// The lamps of the text of a reading of the board (all dark without one).
pub(crate) fn lamp_states_of(reading: Option<&Reading>) -> [u8; 10] {
    match reading {
        Some(Reading::Text(codes)) => catalog::lamp_states(codes),
        _ => [0; 10],
    }
}

/// What the board of lamps says on hover: every lamp with its state.
pub(crate) fn lamp_help(name: &str, whole: &str, states: &[u8; 10]) -> String {
    let mut said = format!("{name}: {whole}");
    for (key, state) in catalog::LAMPS.iter().zip(states) {
        let lamp = catalog::entry(key).map(Entry::name).unwrap_or_default();
        let word = catalog::ANNUNCIATOR
            .get(usize::from(*state))
            .filter(|k| !k.is_empty())
            .map_or_else(|| "–".to_string(), |k| t(k));
        said.push_str(&format!("\n{lamp}: {word}"));
    }
    said
}

/// The tile of the board of warning lamps: its name small above where it fits, the lamps, the number that light
/// below.
fn lamp_tile(ui: &mut Ui, scheme: &Scheme, entry: &Entry, label: Option<&str>, reading: Option<Reading>) {
    let name = said_name(entry, label);
    let whole = reading.as_ref().map_or_else(|| "–".to_string(), |r| catalog::shown(entry, r));
    let states = lamp_states_of(reading.as_ref());
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let mut room = rect.shrink(TILE_GAP * 2.0);
    let line = ui.text_style_height(&egui::TextStyle::Small);
    if room.height() >= 60.0
        && let Some(named) = head(ui, scheme, entry, label, room.width() - HEAD_ICON - HEAD_GAP)
    {
        let tall = named.size().y.max(HEAD_ICON);
        if let Some(icon) = icons::image(catalog::icon_of(entry, reading.as_ref()), scheme.accent, HEAD_ICON) {
            icon.paint_at(ui, egui::Rect::from_min_size(room.min, vec2(HEAD_ICON, HEAD_ICON)));
        }
        let top = room.top() + ((HEAD_ICON - line) / 2.0).max(0.0);
        ui.painter().galley(pos2(room.left() + HEAD_ICON + HEAD_GAP, top), named, color(scheme.sub));
        room.min.y += tall + TILE_GAP;
    }
    let valued =
        ui.painter().layout_no_wrap(whole.clone(), egui::TextStyle::Small.resolve(ui.style()), color(scheme.fg));
    if room.height() >= 60.0 && valued.size().x <= room.width() {
        room.max.y -= line + TILE_GAP;
        ui.painter().galley(pos2(room.left(), room.max.y + TILE_GAP), valued, color(scheme.fg));
    }
    let time = ui.input(|i| i.time);
    lamp_board(ui, scheme, room, states, time, true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name}: {whole}")));
    response.on_hover_text(lamp_help(&name, &whole, &states));
}

/// The ring of a tall tile at most, across, and at least; a tile with less room for it shows the bar alone.
const RING_MOST: f32 = 150.0;
const RING_LEAST: f32 = 84.0;
/// The rose of the compass at least: it says more than the number, so it also stands in a small tile.
const ROSE_LEAST: f32 = 34.0;
/// Room between the name, the ring, the value and the bar of a tile.
const TILE_GAP: f32 = 3.0;
/// The symbol before the name of a tile, and the room after it.
const HEAD_ICON: f32 = 15.0;
const HEAD_GAP: f32 = 5.0;
/// How tall the bar of a value is, and the segments of the bar of an armour or a shield.
const GAUGE_TALL: f32 = 5.0;
const GAUGE_SEGMENTS: usize = 10;
const GAUGE_SEGMENT_GAP: f32 = 2.0;
/// How much of a row of writing lies below its line (the tails of its letters).
const TAIL_OF_ROW: f32 = 0.17;
/// A tile at least this tall names the ends of its scale below the bar.
const ENDS_FROM: f32 = 100.0;

/// Whether the bar of a value stands in segments: the hull and the shields, which go down in hits.
fn in_segments(key: &str) -> bool {
    key == "zustand" || key == "schilde" || key.starts_with("schild_")
}

/// The number and the unit of a shown value (`"123 m/s"`), so the unit is written smaller; the whole text as the
/// number where there is no unit to split off.
fn number_and_unit<'a>(entry: &Entry, reading: Option<&Reading>, shown: &'a str) -> (&'a str, &'a str) {
    let number = matches!(reading, Some(Reading::Number(_) | Reading::Whole(_)));
    if !number || matches!(entry.unit, catalog::Unit::Duration | catalog::Unit::Moment) {
        return (shown, "");
    }
    let Some((at, _)) = shown.char_indices().rfind(|(_, c)| c.is_whitespace()) else { return (shown, "") };
    let (head, tail) = shown.split_at(at);
    let digit = |text: &str| text.chars().any(|c| c.is_ascii_digit());
    if digit(head) && !digit(tail) { (head, tail) } else { (shown, "") }
}

/// The ground of a value to act on (a supply below its warning, a scale at its red end) in `rect`: tinted, with a mark
/// at the left edge; the writing keeps the colour of the text. Nothing for a value that is well.
pub(crate) fn alert_ground(ui: &Ui, scheme: &Scheme, rect: egui::Rect, gauge: Option<Gauge>) {
    let Some(tone @ (Tone::Orange | Tone::Red)) = gauge.map(|g| g.tone()) else { return };
    let tone = tone_colour(scheme, tone);
    ui.painter().rect_filled(rect, crate::control_radius(scheme), color(scheme.surface.mix(tone, 0.12)));
    let edge = egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    ui.painter().rect_filled(edge, 1.0, color(tone));
}

/// The bar of a value in `rect`: a supply filled to its share, in segments for hull and shields; a value with a good
/// middle as its colour scale with a mark where it stands.
pub(crate) fn gauge_bar(ui: &Ui, scheme: &Scheme, rect: egui::Rect, gauge: Gauge, segments: bool) {
    let painter = ui.painter();
    let radius = if scheme.square || scheme.flat_gauges { 0.0 } else { rect.height() / 2.0 };
    match gauge {
        Gauge::Fill { share, tone } => {
            let (track, lit) = (color(tiles::bar_track(scheme)), color(tone_colour(scheme, tone)));
            let share = share.clamp(0.0, 1.0);
            if segments {
                let across = (rect.width() - GAUGE_SEGMENT_GAP * (GAUGE_SEGMENTS - 1) as f32) / GAUGE_SEGMENTS as f32;
                for at in 0..GAUGE_SEGMENTS {
                    let left = rect.left() + at as f32 * (across + GAUGE_SEGMENT_GAP);
                    let segment = egui::Rect::from_min_size(pos2(left, rect.top()), vec2(across, rect.height()));
                    painter.rect_filled(segment, radius.min(1.0), track);
                    // The last lit segment is filled in part: the bar says the same as the number.
                    let part = (share * GAUGE_SEGMENTS as f32 - at as f32).clamp(0.0, 1.0);
                    if part > 0.0 {
                        let filled = egui::Rect::from_min_size(segment.min, vec2(across * part, rect.height()));
                        painter.rect_filled(filled, radius.min(1.0), lit);
                    }
                }
            } else {
                painter.rect_filled(rect, radius, track);
                if share > 0.0 {
                    let across = (rect.width() * share).max(rect.height().min(rect.width()));
                    painter.rect_filled(egui::Rect::from_min_size(rect.min, vec2(across, rect.height())), radius, lit);
                }
            }
        }
        Gauge::Range { at, scale } => {
            let line = rect.shrink2(vec2(0.0, 1.0));
            let mut mesh = egui::Mesh::default();
            for (i, place) in (0..=36).map(|i| i as f32 / 36.0).enumerate() {
                let tint = color(scale_colour(scheme, &scale, place));
                let x = line.left() + line.width() * place;
                mesh.colored_vertex(pos2(x, line.top()), tint);
                mesh.colored_vertex(pos2(x, line.bottom()), tint);
                if i > 0 {
                    let v = i as u32 * 2;
                    mesh.add_triangle(v - 2, v - 1, v);
                    mesh.add_triangle(v - 1, v, v + 1);
                }
            }
            painter.add(egui::Shape::mesh(mesh));
            // The mark: an upright bar in the colour of the text, edged in the ground, inside the ends of the scale.
            let x = (rect.left() + rect.width() * at.clamp(0.0, 1.0)).clamp(rect.left() + 2.0, rect.right() - 2.0);
            let (top, bottom) = (rect.top() - 4.0, rect.bottom() + 4.0);
            let lean = if scheme.square { 0.0 } else { 2.0 };
            let mark = [pos2(x + lean, top), pos2(x - lean, bottom)];
            painter.line_segment(mark, Stroke::new(6.0, color(scheme.surface)));
            painter.line_segment(mark, Stroke::new(3.0, color(scheme.fg)));
        }
    }
}

/// One value in its tile, in any size of the tile: its symbol and its name small at the top left, the value large
/// below with its unit smaller, the bar of its share or scale along the bottom. The value is never cut with "…" where
/// the short one or smaller writing fits; a name that does not fit takes its short form or two rows, else it stands on
/// hover with the value. A tall tile shows the ring in place of the bar, the compass its rose. A value that runs low or
/// leaves its good range tints the tile.
#[cfg(test)]
pub(crate) fn value_tile(ui: &mut Ui, scheme: &Scheme, entry: &Entry, state: &State, now: Instant, limits: &Limits) {
    value_tile_named(ui, scheme, entry, (None, Form::Usual), state, now, limits);
}

/// [`value_tile`] with the label of the player in place of the name, an empty one for none.
fn value_tile_named(
    ui: &mut Ui,
    scheme: &Scheme,
    entry: &Entry,
    named: (Option<&str>, Form),
    state: &State,
    now: Instant,
    limits: &Limits,
) {
    let reading = state.read(entry, now);
    note_trail(ui, entry, reading.as_ref());
    reading_tile_named(ui, scheme, entry, named, reading, limits);
}

/// The name said of a tile: the label of the player, or the usual one also where none is shown.
fn said_name(entry: &Entry, label: Option<&str>) -> String {
    label.filter(|label| !label.is_empty()).map_or_else(|| entry.name(), str::to_string)
}

/// The writing at the head of a tile: the label of the player in up to two rows, cut where it is longer; else the name
/// ([`head_name`]).
fn head(
    ui: &Ui,
    scheme: &Scheme,
    entry: &Entry,
    label: Option<&str>,
    width: f32,
) -> Option<std::sync::Arc<egui::Galley>> {
    match label {
        None => head_name(ui, scheme, entry, width),
        Some("") => None,
        Some(label) => {
            let font = egui::TextStyle::Small.resolve(ui.style());
            Some(crate::text_fit::in_rows(ui.painter(), label, font, color(scheme.sub), width.max(1.0), 2))
        }
    }
}

/// How long the trail of a value reaches back, how often a point is noted, both in seconds, and the least height that
/// shows a trail.
const TRAIL_SECONDS: f64 = 60.0;
const TRAIL_EVERY: f64 = 0.5;
const TRAIL_LEAST: f32 = 22.0;

fn trail_id(entry: &Entry) -> egui::Id {
    egui::Id::unique(("telemetrie-spur", entry.key))
}

/// Notes a number for the trail of its tile, for the last minute; kept in memory alone, begun anew after a pause.
fn note_trail(ui: &Ui, entry: &Entry, reading: Option<&Reading>) {
    let Some(Reading::Number(value)) = reading else { return };
    if !value.is_finite() {
        return;
    }
    let time = ui.input(|i| i.time);
    ui.data_mut(|data| {
        let trail = data.get_temp_mut_or_default::<Vec<(f64, f32)>>(trail_id(entry));
        match trail.last() {
            Some((last, _)) if time - last < TRAIL_EVERY && time >= *last => return,
            Some((last, _)) if time - last > 10.0 || time < *last => trail.clear(),
            _ => {}
        }
        trail.push((time, *value as f32));
        trail.retain(|(at, _)| time - at <= TRAIL_SECONDS);
    });
}

/// The last minute of a value without a bar in `rect`: a fine line over a faint ground, now at the right. Nothing
/// before there are two points.
fn paint_trail(ui: &Ui, scheme: &Scheme, entry: &Entry, rect: egui::Rect) {
    let trail = ui.data(|data| data.get_temp::<Vec<(f64, f32)>>(trail_id(entry))).unwrap_or_default();
    let (Some(first), Some(last)) = (trail.first(), trail.last()) else { return };
    if last.0 - first.0 < TRAIL_EVERY {
        return;
    }
    let (low, high) = trail.iter().fold((f32::MAX, f32::MIN), |(a, b), (_, v)| (a.min(*v), b.max(*v)));
    // A value that hardly moves stays a flat line: its small jitter is not blown up to the whole height.
    let span = (high - low).max(high.abs() * 0.1).max(0.1);
    let middle = (high + low) / 2.0;
    let point = |(at, value): &(f64, f32)| {
        let x = rect.right() - rect.width() * ((last.0 - at) / TRAIL_SECONDS) as f32;
        pos2(x, rect.center().y - (value - middle) / span * (rect.height() - 4.0))
    };
    let line: Vec<egui::Pos2> = trail.iter().map(point).collect();
    let tint = color(scheme.accent);
    let mut ground = egui::Mesh::default();
    for (i, at) in line.iter().enumerate() {
        ground.colored_vertex(*at, tint.gamma_multiply(0.16));
        ground.colored_vertex(pos2(at.x, rect.bottom()), tint.gamma_multiply(0.01));
        if i > 0 {
            let v = i as u32 * 2;
            ground.add_triangle(v - 2, v - 1, v);
            ground.add_triangle(v - 1, v, v + 1);
        }
    }
    let end = line[line.len() - 1];
    ui.painter().add(egui::Shape::mesh(ground));
    ui.painter().add(egui::Shape::line(line, Stroke::new(1.5, tint)));
    ui.painter().circle_filled(end, 2.5, tint);
}

/// The names of what a preset shows that needs the player: values at a warning, then the lamps that light; and whether
/// one of them is red. Second, whether anything was there to judge.
fn attention(preset: &board::Preset, state: &State, now: Instant, limits: &Limits) -> (Vec<(String, bool)>, bool) {
    let mut found: Vec<(String, bool)> = Vec::new();
    let mut judged = false;
    for entry in preset.shown_tiles().filter_map(board::Tile::entry) {
        let reading = state.read(entry, now);
        let Some(gauge) = gauge_of(entry, reading.as_ref(), limits) else { continue };
        judged = true;
        if let tone @ (Tone::Orange | Tone::Red) = gauge.tone() {
            found.push((entry.name(), tone == Tone::Red));
        }
    }
    if let Some(reading) = state.read_key("warn_tafel", now) {
        judged = true;
        for (key, lamp) in catalog::LAMPS.iter().zip(lamp_states_of(Some(&reading))) {
            if catalog::lamp_is_lit(lamp)
                && let Some(entry) = catalog::entry(key)
            {
                found.push((entry.name(), lamp >= 5));
            }
        }
    }
    // The red ones first.
    found.sort_by_key(|(_, red)| !red);
    (found, judged)
}

/// The line that closes the board: a dot and one sentence on how things stand, the injuries first; at the right the
/// warning lamps, where the preset has no tile for them and the ship sends them.
fn status_line(
    ui: &mut Ui,
    scheme: &Scheme,
    preset: &board::Preset,
    state: &State,
    body: &Body,
    now: Instant,
    limits: &Limits,
) {
    let (found, judged) = attention(preset, state, now, limits);
    let hurt = body.worst().map(|tier| {
        let line = tf("tm_bio_bett", &[("0", Arg::from(i64::from(tier)))]);
        (line, crate::biometrics_card::tier_tone(tier))
    });
    if !judged && hurt.is_none() {
        return;
    }
    let warned = (!found.is_empty()).then(|| {
        let names: Vec<&str> = found.iter().take(3).map(|(name, _)| name.as_str()).collect();
        let more = found.len().saturating_sub(3);
        let more = if more > 0 { format!(" +{more}") } else { String::new() };
        tf("tm_lage_achtung", &[("0", Arg::from(format!("{}{more}", names.join(", "))))])
    });
    let tone = if found.iter().any(|(_, red)| *red) || hurt.as_ref().is_some_and(|(_, tone)| *tone == Tone::Red) {
        scheme.red
    } else if !found.is_empty() || hurt.is_some() {
        ORANGE
    } else {
        scheme.good
    };
    let said = match (hurt, warned) {
        (Some((hurt, _)), Some(warned)) => format!("{hurt} · {warned}"),
        (Some((hurt, _)), None) => hurt,
        (None, Some(warned)) => warned,
        (None, None) => t("tm_lage_gut"),
    };
    ui.add_space(4.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, color(scheme.line)));
    let middle = rect.center().y + 2.0;
    let dot = pos2(rect.left() + 7.0, middle);
    ui.painter().circle_filled(dot, 7.0, color(tone).gamma_multiply(0.22));
    ui.painter().circle_filled(dot, 3.5, color(tone));
    let lamps = state.read_key("warn_tafel", now).filter(|_| !preset.contains("warn_tafel") && rect.width() >= 800.0);
    let lamps_wide = if lamps.is_some() { 430.0 } else { 0.0 };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let room = rect.width() - 22.0 - lamps_wide;
    let line = crate::text_fit::in_rows(ui.painter(), &said, font, color(tone), room, 1);
    ui.painter().galley(pos2(rect.left() + 20.0, middle - line.size().y / 2.0), line, color(tone));
    if let Some(reading) = lamps {
        let time = ui.input(|i| i.time);
        let place =
            egui::Rect::from_min_max(pos2(rect.right() - 420.0, middle - 9.0), pos2(rect.right(), middle + 9.0));
        lamp_strip(ui, scheme, place, lamp_states_of(Some(&reading)), time);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
    response.on_hover_text(&said);
}

/// The name of a value at the top of its tile, in at most `width`: whole in one row, its short form, or whole in two
/// rows; `None` where none of them stands without "…".
fn head_name(ui: &Ui, scheme: &Scheme, entry: &Entry, width: f32) -> Option<std::sync::Arc<egui::Galley>> {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let (name, short) = (entry.name(), entry.short_name_in(versekit_core::language::current()));
    let one_row = |text: &str| ui.painter().layout_no_wrap(text.to_string(), font.clone(), color(scheme.sub));
    [&name, &short].into_iter().map(|text| one_row(text)).find(|g| g.size().x <= width).or_else(|| {
        // A word wider than the room would break inside: such a name stays on hover.
        [&name, &short]
            .into_iter()
            .filter(|text| text.split_whitespace().all(|word| one_row(word).size().x <= width))
            // A name a hair wider than the room can still be laid on one row that is too wide: a little less room parts it.
            .flat_map(|text| [(text, width), (text, width - 2.0)])
            .map(|(text, width)| {
                crate::text_fit::in_rows(ui.painter(), text, font.clone(), color(scheme.sub), width.max(1.0), 2)
            })
            .find(|g| !g.elided && g.size().x <= width)
    })
}

/// The value of a tile in `room`: the largest writing in which the whole one stands in one row, else the short one,
/// else smaller writing; a text that fits no row takes two.
fn value_galley(
    ui: &Ui,
    scheme: &Scheme,
    entry: &Entry,
    reading: Option<&Reading>,
    (whole, short): (&str, &str),
    room: egui::Vec2,
) -> std::sync::Arc<egui::Galley> {
    let size_of = |style: egui::TextStyle| style.resolve(ui.style()).size;
    let (heading, body) = (size_of(egui::TextStyle::Heading), size_of(egui::TextStyle::Body));
    let small = egui::TextStyle::Small.resolve(ui.style());
    let lay = |text: &str, size: f32| {
        let (number, unit) = number_and_unit(entry, reading, text);
        let mut job = egui::text::LayoutJob::default();
        let format = |font_id, tint| egui::TextFormat {
            font_id,
            color: color(tint),
            valign: egui::Align::BOTTOM,
            ..Default::default()
        };
        let number_font = crate::fonts::bold(size);
        job.append(number, 0.0, format(number_font.clone(), scheme.fg));
        if !unit.is_empty() {
            let unit_font = small.clone();
            // Raised by what the tails of the large writing reach deeper, so both stand on one line.
            let tall = |font: &egui::FontId| {
                ui.painter().layout_no_wrap("0".to_string(), font.clone(), egui::Color32::WHITE).size().y
            };
            let (large, low) = (tall(&number_font), tall(&unit_font));
            let mut unit_format = format(unit_font, scheme.sub);
            unit_format.line_height = Some(low + (large - low).max(0.0) * 2.0 * TAIL_OF_ROW);
            job.append(unit, 0.0, unit_format);
        }
        job.wrap.max_width = f32::INFINITY;
        ui.painter().layout_job(job)
    };
    let large = [heading, body * crate::widgets::CARD_TITLE_SCALE];
    let tries = large
        .into_iter()
        .map(|size| (whole, size))
        .chain(large.into_iter().map(|size| (short, size)))
        .chain([(whole, body), (short, body)]);
    for (text, size) in tries {
        let laid = lay(text, size);
        if laid.size().x <= room.x && (laid.size().y <= room.y || size <= body) {
            return laid;
        }
    }
    // What fits no row of the usual writing: a text in two rows of it, else in two rows of the small writing (one row
    // where the tile is too low for two); a number in one row of the small writing. What still does not fit ends in "…".
    let rows_in = |text: &str, font: egui::FontId, rows: usize| {
        crate::text_fit::in_rows(ui.painter(), text, font, color(scheme.fg), room.x, rows)
    };
    if !matches!(reading, Some(Reading::Text(_))) {
        // A tile too narrow for the number with its unit writes the number whole; the unit stands on hover.
        let (number, _) = number_and_unit(entry, reading, short);
        let narrow = [(short, small.size), (number, body), (number, small.size)];
        let fitting = narrow.into_iter().map(|(text, size)| lay(text, size)).find(|laid| laid.size().x <= room.x);
        return fitting.unwrap_or_else(|| rows_in(short, small, 1));
    }
    let usual = rows_in(whole, egui::TextStyle::Body.resolve(ui.style()), 2);
    if !usual.elided && usual.size().y <= room.y {
        return usual;
    }
    let row = ui.text_style_height(&egui::TextStyle::Small);
    rows_in(whole, small, if room.y >= 2.0 * row { 2 } else { 1 })
}

/// A tile of [`value_tile`] for `reading` itself, `None` while the game sends nothing.
pub fn reading_tile(ui: &mut Ui, scheme: &Scheme, entry: &Entry, reading: Option<Reading>, limits: &Limits) {
    reading_tile_named(ui, scheme, entry, (None, Form::Usual), reading, limits);
}

fn reading_tile_named(
    ui: &mut Ui,
    scheme: &Scheme,
    entry: &Entry,
    (label, form): (Option<&str>, Form),
    reading: Option<Reading>,
    limits: &Limits,
) {
    if entry.source == catalog::Source::Lamps {
        lamp_tile(ui, scheme, entry, label, reading);
        return;
    }
    let name = said_name(entry, label);
    let whole = reading.as_ref().map_or_else(|| "–".to_string(), |r| catalog::shown(entry, r));
    let short = reading.as_ref().map_or_else(|| "–".to_string(), |r| short_value(entry, r));
    // A path of names (the location) writes its place alone; the whole path stands on hover.
    let (whole_main, short_main) = match reading.as_ref().and_then(|r| catalog::place_of(entry, r)) {
        Some(place) => (place.clone(), place),
        None => (whole.clone(), short),
    };
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let gauge = gauge_of(entry, reading.as_ref(), limits);
    let compass = entry.key == "kompass";
    alert_ground(ui, scheme, rect.expand(TILE_GAP), gauge);
    // A number alone still warns by its ground.
    let gauge = gauge.filter(|_| form != Form::Number);
    let room = rect.shrink2(vec2((rect.width() * 0.04).min(5.0), 1.0));
    let unchecked = (!entry.checked).then(|| icons::image("circle-question-mark", scheme.sub, 12.0)).flatten();
    let mark_room = if unchecked.is_some() { 16.0 } else { 0.0 };
    let named = head(ui, scheme, entry, label, room.width() - HEAD_ICON - HEAD_GAP - mark_room);
    let mut head = named.as_ref().map_or(HEAD_ICON, |g| g.size().y.max(HEAD_ICON)) + TILE_GAP;
    let barred = gauge.is_some() && !compass && form != Form::Ring;
    let mut foot = if barred { GAUGE_TALL + TILE_GAP * 2.0 } else { 0.0 };
    let value_in = |tall: f32| {
        let forms = (whole_main.as_str(), short_main.as_str());
        value_galley(ui, scheme, entry, reading.as_ref(), forms, vec2(room.width(), tall.max(1.0)))
    };
    let mut value = value_in(room.height() - head - foot);
    // A tile too low for all of them keeps the value: the name goes first, then the bar.
    if head + value.size().y + foot > room.height() {
        head = 0.0;
        value = value_in(room.height() - foot);
        if value.size().y + foot > room.height() {
            foot = 0.0;
            value = value_in(room.height());
        }
    }
    if head > 0.0 {
        if let Some(icon) = icons::image(catalog::icon_of(entry, reading.as_ref()), scheme.accent, HEAD_ICON) {
            icon.paint_at(ui, egui::Rect::from_min_size(room.min, vec2(HEAD_ICON, HEAD_ICON)));
        }
        if let Some(named) = named {
            let row = ui.text_style_height(&egui::TextStyle::Small);
            let top = room.top() + ((HEAD_ICON - row) / 2.0).max(0.0);
            ui.painter().galley(pos2(room.left() + HEAD_ICON + HEAD_GAP, top), named, color(scheme.sub));
        }
        if let Some(mark) = &unchecked {
            mark.paint_at(ui, egui::Rect::from_min_size(pos2(room.right() - 12.0, room.top() + 1.0), vec2(12.0, 12.0)));
        }
    }
    let ring_room = (room.height() - head - value.size().y - TILE_GAP * 2.0).min(room.width()).min(RING_MOST);
    let ring_least = match form {
        _ if compass => ROSE_LEAST,
        Form::Ring => RING_SMALL,
        _ => RING_LEAST,
    };
    let ringed = head > 0.0 || form == Form::Ring;
    if ringed && form != Form::Bar && ring_room >= ring_least && (compass || gauge.is_some()) {
        // Tall: the ring in the middle, the value below it.
        let block = ring_room + TILE_GAP + value.size().y;
        let top = room.top() + head + ((room.height() - head - block) / 2.0).max(0.0);
        let center = pos2(room.center().x, top + ring_room / 2.0);
        let radius = (ring_room / 2.0 - RING_REACH).max(4.0);
        ring_or_rose(ui, scheme, entry, reading.as_ref(), center, radius, gauge);
        let symbol = (ring_room * 0.34).clamp(12.0, 44.0);
        if let Some(icon) = icons::image(catalog::icon_of(entry, reading.as_ref()), scheme.accent, symbol) {
            icon.paint_at(ui, egui::Rect::from_center_size(center, vec2(symbol, symbol)));
        }
        let at = pos2(room.center().x - value.size().x / 2.0, top + ring_room + TILE_GAP);
        ui.painter().galley(at, value, color(scheme.fg));
    } else {
        let small = egui::TextStyle::Small.resolve(ui.style());
        let row = ui.text_style_height(&egui::TextStyle::Small);
        let ends = match gauge {
            Some(Gauge::Range { scale, .. })
                if foot > 0.0
                    && rect.height() >= ENDS_FROM
                    && head + value.size().y + foot + row + TILE_GAP <= room.height() =>
            {
                scale.stops.first().zip(scale.stops.last()).map(|(first, last)| [first.0, last.0])
            }
            Some(Gauge::Fill { .. })
                if foot > 0.0
                    && rect.height() >= ENDS_FROM
                    && entry.unit == catalog::Unit::Share
                    && head + value.size().y + foot + row + TILE_GAP <= room.height() =>
            {
                Some([0.0, 100.0])
            }
            _ => None,
        };
        let ends_room = if ends.is_some() { row + TILE_GAP } else { 0.0 };
        if foot > 0.0
            && let Some(gauge) = gauge
        {
            let bottom = room.bottom() - 2.0 - ends_room;
            let bar = egui::Rect::from_min_max(pos2(room.left(), bottom - GAUGE_TALL), pos2(room.right(), bottom));
            gauge_bar(ui, scheme, bar, gauge, in_segments(entry.key));
            if let Some([first, last]) = ends {
                let at = |x: f32| pos2(x, bar.bottom() + TILE_GAP);
                let text = |value: f64| format!("{value:.0}");
                let ink = color(scheme.sub);
                ui.painter().text(at(room.left()), egui::Align2::LEFT_TOP, text(first), small.clone(), ink);
                ui.painter().text(at(room.right()), egui::Align2::RIGHT_TOP, text(last), small, ink);
            }
        }
        // A roomy tile keeps the value right below the name, a low one in the middle of what name and bar leave. Below
        // a number without a bar stands its last minute.
        let (top, bottom) = (room.top() + head, room.bottom() - foot - ends_room);
        let roomy = head > 0.0 && rect.height() >= ENDS_FROM;
        let middle = ((top + bottom - value.size().y) / 2.0).max(top);
        let at = pos2(room.left(), if roomy { middle.min(top + TILE_GAP) } else { middle });
        let below = at.y + value.size().y + TILE_GAP * 2.0;
        let timed = matches!(entry.unit, catalog::Unit::Duration | catalog::Unit::Moment);
        if roomy && gauge.is_none() && !compass && !timed && room.bottom() - below >= TRAIL_LEAST {
            let place =
                egui::Rect::from_min_max(pos2(room.left(), below), pos2(room.right() - 2.0, room.bottom() - 2.0));
            paint_trail(ui, scheme, entry, place);
        }
        ui.painter().galley(at, value, color(scheme.fg));
    }
    let mut said = format!("{name}: {whole}");
    if let Some(full) = reading.as_ref().and_then(|r| catalog::whole_text(entry, r)) {
        said = format!("{said}\n{full}");
    }
    if unchecked.is_some() {
        said = format!("{said}\n{}", t("tm_ungeprueft"));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name}: {whole}")));
    response.on_hover_text(&said);
}

/// Half a cell of a board `width` wide, with half the room between cells: the step the card snaps to, across and
/// down alike (the cells are square).
fn card_units(width: f32) -> (f32, f32) {
    let columns = tiles::square_columns(width, CELL);
    let cell = (width - GAP * (columns - 1) as f32) / columns as f32;
    ((cell + GAP) / 2.0, (cell + GAP) / 2.0)
}

/// The size of a card of `across` and `down` halves on a board `width` wide: two halves are one cell, and never wider
/// than the board.
fn card_size_of((across, down): (u8, u8), width: f32) -> egui::Vec2 {
    let (step_across, step_down) = card_units(width);
    vec2((f32::from(across) * step_across - GAP).min(width), f32::from(down) * step_down - GAP)
}

/// The size of the biometrics card on a board `width` wide.
fn card_size(card: &Card, width: f32) -> egui::Vec2 {
    card_size_of((card.width_halves, card.height_halves), width)
}

/// The size of the card whose top left is at `min` when its bottom right corner is dragged to `pointer`, in the
/// steps of [`biometrics::WIDTHS`] and [`biometrics::HEIGHTS`].
fn snapped_card(min: egui::Pos2, pointer: egui::Pos2, width: f32) -> (u8, u8) {
    let (across, down) = card_units(width);
    let steps = |distance: f32, unit: f32, range: std::ops::RangeInclusive<u8>| {
        ((distance + GAP) / unit).round().clamp(f32::from(*range.start()), f32::from(*range.end())) as u8
    };
    (steps(pointer.x - min.x, across, biometrics::WIDTHS), steps(pointer.y - min.y, down, biometrics::HEIGHTS))
}

/// The size of the card in tiles and rows, for the name a screen reader says: "1 × 2", "0.5 × 0.5".
fn card_size_name(card: &Card) -> String {
    let tiles = f32::from(card.width_halves) / 2.0;
    let rows = f32::from(card.height_halves) / 2.0;
    let shown =
        |n: f32| if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.2}").trim_end_matches('0').to_string() };
    format!("{} × {}", shown(tiles), shown(rows))
}

/// What the player can add: the instruments and the controls the preset does not show, each kind under its own
/// heading and by group, narrowed by the search; above them the buttons that can take the place of a value.
fn hidden_values(ui: &mut Ui, scheme: &Scheme, preset: &mut board::Preset) {
    let mut add: Option<String> = None;
    let height = mini_height(ui);
    let mut swap = None;
    ui.horizontal_wrapped(|row| {
        for (value, control) in preset.replaceable() {
            let text = tf("tm_ersetzen", &[("0", Arg::from(control.name()))]);
            let button = widgets::Button::new(&text, ButtonKind::Normal, scheme).icon("rotate-ccw");
            if row.add(button).on_hover_text(t("tm_ersetzen_h")).clicked() {
                swap = Some((value, control));
            }
        }
    });
    let id = egui::Id::unique("telemetrie-suche");
    let mut search = ui.data(|data| data.get_temp::<String>(id)).unwrap_or_default();
    let hint = t("tm_add_suche");
    if ui.add(widgets::text_field(&mut search, &hint, scheme).desired_width(260.0)).on_hover_text(&hint).changed() {
        ui.data_mut(|data| data.insert_temp(id, search.clone()));
    }
    let wanted = search.trim().to_lowercase();
    let fits = |names: &[String]| wanted.is_empty() || names.iter().any(|name| name.to_lowercase().contains(&wanted));
    let mut found = false;
    let kind = |ui: &mut Ui, key: &str| {
        ui.add_space(4.0);
        ui.label(RichText::new(t(key)).strong().color(color(scheme.fg)));
    };
    let mut headed = false;
    for group in Group::ALL {
        let entries: Vec<&Entry> =
            catalog::of_group(group).filter(|e| !preset.contains(e.key) && fits(&[e.name()])).collect();
        if entries.is_empty() {
            continue;
        }
        if !std::mem::replace(&mut headed, true) {
            kind(ui, "tm_add_geraete");
        }
        found = true;
        ui.label(RichText::new(t(group.text_key())).small().color(color(scheme.sub)));
        ui.horizontal_wrapped(|row| {
            for entry in entries {
                if mini_tile(row, scheme, entry, height).clicked() {
                    add = Some(entry.key.to_string());
                }
            }
        });
    }
    let mut headed = false;
    for (group, buttons) in controls::GROUPS {
        let buttons: Vec<&'static Control> = buttons
            .iter()
            .filter(|control| !preset.contains(&control.key()) && fits(&[control.name(), t(control.label)]))
            .collect();
        if buttons.is_empty() {
            continue;
        }
        if !std::mem::replace(&mut headed, true) {
            kind(ui, "tm_add_steuerung");
        }
        found = true;
        ui.label(RichText::new(t(group)).small().color(color(scheme.sub)));
        ui.horizontal_wrapped(|row| {
            for control in buttons {
                let name = control.name();
                let button = widgets::Button::new(&name, ButtonKind::Normal, scheme).icon(control.icon());
                if row.add(button).on_hover_text(t(control.label)).clicked() {
                    add = Some(control.key());
                }
            }
        });
    }
    found |= editor::frames_and_hidden(ui, scheme, preset, fits(&[t("tm_gruppe"), t("tm_add_rahmen")]));
    if !found {
        widgets::hint(ui, scheme, &t("tm_add_nichts"));
    }
    if let Some(key) = add {
        preset.show(&key);
    }
    if let Some((value, control)) = swap {
        preset.replace(value, control);
    }
}

/// Room between the symbol, the name and the edge of a small tile.
const MINI_PAD: f32 = 6.0;
/// The symbol of a small tile.
const MINI_ICON: f32 = 16.0;

/// The height of a small tile: two lines, the name above the example.
fn mini_height(ui: &Ui) -> f32 {
    let lines = ui.text_style_height(&egui::TextStyle::Small) + ui.text_style_height(&egui::TextStyle::Body);
    lines + MINI_PAD * 2.0 + 2.0
}

/// What a small tile says on hover: the name, what the value shows, an example and whether LIVE sends it.
fn mini_help(entry: &Entry, example: &str) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        entry.name(),
        t(&entry.help_key()),
        tf("tm_beispiel", &[("0", Arg::from(example.to_string()))]),
        t(entry.live().text_key())
    )
}

/// A value of the catalogue the preset does not show, as a small tile: its symbol, its name and an example reading;
/// a click is the answer. A value LIVE does not send (yet) stands dimmer.
fn mini_tile(ui: &mut Ui, scheme: &Scheme, entry: &Entry, height: f32) -> egui::Response {
    let name = entry.name();
    let example = short_value(entry, &catalog::usual(entry));
    let waits = entry.live() != catalog::Live::Sends;
    let small = egui::TextStyle::Small.resolve(ui.style());
    let body = egui::TextStyle::Body.resolve(ui.style());
    let named = ui.painter().layout_no_wrap(name.clone(), small, egui::Color32::PLACEHOLDER);
    let valued = ui.painter().layout_no_wrap(example.clone(), body, egui::Color32::PLACEHOLDER);
    // As wide as the longer of the two lines asks.
    let width = MINI_PAD * 3.0 + MINI_ICON + named.size().x.max(valued.size().x);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let radius = crate::box_radius(scheme);
    let lit = response.hovered() || response.has_focus();
    let (fill, edge) = if lit { (scheme.hover, scheme.accent) } else { (scheme.surface, scheme.line) };
    ui.painter().rect(rect, radius, color(fill), Stroke::new(1.0, color(edge)), egui::StrokeKind::Inside);
    let tint = |own: Color| if waits { own.mix(fill, 0.45) } else { own };
    let inner = rect.shrink(MINI_PAD);
    let usual = catalog::usual(entry);
    if let Some(icon) = icons::image(catalog::icon_of(entry, Some(&usual)), tint(scheme.accent), MINI_ICON) {
        icon.paint_at(ui, egui::Rect::from_min_size(inner.min, vec2(MINI_ICON, MINI_ICON)));
    }
    let left = inner.min.x + MINI_ICON + MINI_PAD;
    ui.painter().galley(pos2(left, inner.min.y), named, color(tint(scheme.sub)));
    let value_at = pos2(left, inner.max.y - valued.size().y);
    ui.painter().galley(value_at, valued, color(tint(scheme.fg)));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(mini_help(entry, &example))
}

/// The dashboard of the overlay: the presets that show there, the chosen one (`tab`, the first one shown where it
/// is not among them) with its values as small tiles (without those whose condition does not hold, which all show while
/// no telemetry comes, so the player keeps his buttons; without the values the game does not send, while the board
/// leaves those out); while no telemetry comes, the state of the link and every tile of the preset with "–", so the
/// player sees the board waiting; `names` writes the name of each value on its tile.
pub fn dashboard_of(
    board: &Board,
    tab: usize,
    state: &State,
    link: Link,
    now: Instant,
    limits: &Limits,
    names: bool,
) -> crate::overlay::Dashboard {
    let presets: Vec<(usize, String)> = board.in_overlay().into_iter().map(|(i, p)| (i, p.title())).collect();
    let chosen = board.overlay_choice(tab);
    let waiting = (link != Link::Reading).then(|| t(link.text_key()));
    let mut groups: Vec<crate::overlay::DashGroup> = Vec::new();
    let mut placed: Vec<(&board::Tile, Option<usize>)> = Vec::new();
    let shows = |tile: &&board::Tile| !tile.hidden && (waiting.is_some() || tile.when.holds(state, now));
    for tile in board.presets.get(chosen).into_iter().flat_map(|preset| &preset.tiles).filter(shows) {
        if tile.is_frame() {
            let usual = tile.usual_name();
            groups.push(crate::overlay::DashGroup {
                page: tile.is_screen().then_some(tile.page),
                titled: !tile.unlabelled && !tile.label.trim().is_empty(),
                id: tile.id(),
                title: tile.own_label().unwrap_or(&usual).to_string(),
                folded: tile.folded,
                window: tile.window,
                pinned: tile.pinned,
            });
            let group = Some(groups.len() - 1);
            placed.extend(tile.held().iter().filter(shows).map(|tile| (tile, group)));
        } else {
            placed.push((tile, None));
        }
    }
    let tiles = placed
        .into_iter()
        .filter_map(|(tile, group)| {
            let own = !tile.label.trim().is_empty();
            let decor = crate::overlay::Decor { group, own, unlabelled: tile.unlabelled, form: tile.form };
            if let Some(control) = tile.control() {
                let status = if waiting.is_some() { None } else { control.status(state, now) };
                let shown = control_tile::Shown {
                    control,
                    status,
                    reach: Reach::Elsewhere,
                    guard: tile.guard,
                    switch: tile.form == Form::Switch,
                };
                return Some(crate::overlay::DashTile {
                    icon: control.icon(),
                    name: tile.title(),
                    decor,
                    value: shown.word(),
                    gauge: None,
                    lamps: None,
                    whole: None,
                    text: false,
                    control: Some(shown),
                });
            }
            let entry = tile.entry()?;
            let reading = if waiting.is_some() { None } else { state.read(entry, now) };
            // A value the game does not send shows no tile while the switch leaves those out; on the page of a screen
            // every tile keeps its place.
            let on_page = group.and_then(|group| groups.get(group)).is_some_and(|group| group.page.is_some());
            if waiting.is_none() && board.hide_empty && reading.is_none() && !on_page {
                return None;
            }
            // A path of names shows its place alone, the tile takes the forms of it that fit; the whole path
            // stands on hover.
            let place = reading.as_ref().and_then(|r| catalog::place_of(entry, r));
            Some(crate::overlay::DashTile {
                icon: catalog::icon_of(entry, reading.as_ref()),
                name: tile.title(),
                decor,
                value: place
                    .clone()
                    .or_else(|| reading.as_ref().map(|r| short_value(entry, r)))
                    .unwrap_or_else(|| "–".to_string()),
                gauge: gauge_of(entry, reading.as_ref(), limits),
                lamps: (entry.source == catalog::Source::Lamps).then(|| lamp_states_of(reading.as_ref())),
                whole: reading.as_ref().and_then(|r| {
                    place.as_ref().map(|_| catalog::shown(entry, r)).or_else(|| catalog::whole_text(entry, r))
                }),
                text: matches!(reading, Some(Reading::Text(_))),
                control: None,
            })
        })
        .collect();
    crate::overlay::Dashboard { presets, chosen, tiles, groups, waiting, names, rows: false, lock: None, columns: None }
}

/// A value short enough for a small tile, in the language of this thread.
pub fn short_value(entry: &Entry, reading: &Reading) -> String {
    catalog::short_in(versekit_core::language::current(), entry, reading)
}
#[cfg(test)]
mod tests;
