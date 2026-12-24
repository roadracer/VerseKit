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

use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{Context, TextEdit, Ui};
use versekit_core::language::{self, Arg, t, tf};
use versekit_core::public_report::{DESCRIPTION_LIMIT, Report, SendError, TITLE};

use crate::widgets::{Button, ButtonKind};
use versekit_core::theme::Scheme;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) enabled: bool,
    description: String,
    preview: Option<Report>,
    consent: bool,
    pending: Option<Receiver<Result<u32, SendError>>>,
    result: Option<Result<u32, SendError>>,
}

impl State {
    fn send(&mut self, context: &Context) {
        if !self.enabled || !self.consent || self.pending.is_some() {
            return;
        }
        let Some(report) = self.preview.clone() else { return };
        if Report::prepare(&self.description, language::current()).as_ref() != Some(&report) {
            self.consent = false;
            self.preview = None;
            return;
        }
        self.consent = false;
        self.result = None;
        let (tx, rx) = mpsc::channel();
        let context = context.clone();
        std::thread::spawn(move || {
            let _ = tx.send(report.submit(true));
            context.request_repaint();
        });
        self.pending = Some(rx);
    }

    fn receive(&mut self) {
        let Some(pending) = &self.pending else { return };
        self.result = match pending.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Disconnected) => Some(Err(SendError::Unconfirmed)),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        if self.result.is_some_and(|result| result.is_ok()) {
            self.description.clear();
            self.preview = None;
        }
    }
}

pub(crate) fn show(ui: &mut Ui, scheme: &Scheme, state: &mut State) {
    state.receive();
    ui.label(t("h_report_intro"));
    if !state.enabled {
        ui.label(t("h_report_disabled"));
        return;
    }
    ui.add_enabled_ui(state.pending.is_none(), |ui| {
        ui.label(t("h_report_description"));
        if ui
            .add(
                TextEdit::multiline(&mut state.description)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .char_limit(DESCRIPTION_LIMIT),
            )
            .changed()
        {
            state.preview = None;
            state.consent = false;
            state.result = None;
        }
        let report = Report::prepare(&state.description, language::current());
        if state.preview.is_some() && state.preview != report {
            state.preview = None;
            state.consent = false;
        }
        if report.is_none() && !state.description.is_empty() {
            ui.label(tf("h_report_length", &[("max", Arg::from(DESCRIPTION_LIMIT))]));
        }
        if ui.add_enabled(report.is_some(), Button::new(&t("h_report_review"), ButtonKind::Normal, scheme)).clicked() {
            state.preview = report;
            state.consent = false;
        }
        if let Some(report) = &state.preview {
            ui.label(t("h_report_public_preview"));
            ui.strong(TITLE);
            let preview = report.preview();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let height = (preview.lines().count() as f32 * line_height).clamp(120.0, 240.0);
            egui::ScrollArea::vertical()
                .id_salt("hobokit_public_report")
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut preview.as_str()).desired_width(f32::INFINITY));
                });
            ui.checkbox(&mut state.consent, t("h_report_consent"));
            if ui.add_enabled(state.consent, Button::new(&t("h_report_send"), ButtonKind::Strong, scheme)).clicked() {
                state.send(ui.ctx());
            }
        }
    });
    if state.pending.is_some() {
        ui.label(t("h_report_sending"));
    }
    if let Some(result) = state.result {
        ui.label(match result {
            Ok(issue) => tf("h_report_sent", &[("issue", Arg::from(issue as usize))]),
            Err(SendError::ConsentRequired) => t("h_report_consent"),
            Err(SendError::Unavailable) => t("h_report_unavailable"),
            Err(SendError::Invalid) => t("h_report_invalid"),
            Err(SendError::Unconfirmed) => t("h_report_unconfirmed"),
            Err(SendError::RateLimited) => t("h_report_rate"),
        });
    }
}
