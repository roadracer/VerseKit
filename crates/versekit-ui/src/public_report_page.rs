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
use versekit_core::public_report::{DESCRIPTION_LIMIT, EXPECTED_LIMIT, Report, SendError, TITLE_LIMIT, clean_details};
use versekit_core::theme::Scheme;

use crate::diagnose_page::DiagnoseState;
use crate::layout::GAP;
use crate::widgets::{self, Button, ButtonKind};

/// A gap this long between two drawings of the page counts as opening it again: the details are collected anew.
const REOPEN_SECONDS: f64 = 1.0;

/// The details of the tool that go with the report.
#[derive(Default)]
enum Details {
    #[default]
    None,
    Pending(Receiver<String>),
    Ready(String),
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) enabled: bool,
    title: String,
    description: String,
    expected: String,
    details: Details,
    last_shown: f64,
    copied: bool,
    pending: Option<Receiver<Result<u32, SendError>>>,
    result: Option<Result<u32, SendError>>,
}

/// The version alone, where the page has no data to report on.
fn no_details() -> String {
    format!("HoboKit {}", versekit_core::edition::hobokit_version())
}

impl State {
    /// The report as a click would send it; none while a field or the details are missing.
    pub(crate) fn report(&self) -> Option<Report> {
        let Details::Ready(details) = &self.details else { return None };
        Report::prepare(&self.title, &self.description, &self.expected, details, language::current())
    }

    #[cfg(test)]
    pub(crate) fn fill(&mut self, title: &str, description: &str) {
        self.title = title.to_string();
        self.description = description.to_string();
    }

    /// The details once they are put together.
    #[cfg(test)]
    pub(crate) fn details(&self) -> Option<&str> {
        if let Details::Ready(text) = &self.details { Some(text) } else { None }
    }

    /// Sends on the click of the player; the page says beside the button that the report becomes public.
    fn send(&mut self, context: &Context) {
        if !self.enabled || self.pending.is_some() {
            return;
        }
        let Some(report) = self.report() else { return };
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
            self.title.clear();
            self.description.clear();
            self.expected.clear();
        }
    }

    /// Collects the details when the page is opened.
    fn collect(&mut self, ui: &Ui, diagnose: Option<&DiagnoseState>) {
        let now = ui.input(|i| i.time);
        if now - self.last_shown > REOPEN_SECONDS && self.pending.is_none() {
            self.details = Details::None;
            self.copied = false;
        }
        self.last_shown = now;
        match &self.details {
            Details::None => {
                self.details = diagnose.map_or_else(
                    || Details::Ready(no_details()),
                    |page| Details::Pending(page.public_details(ui.ctx())),
                );
            }
            Details::Pending(job) => match job.try_recv() {
                Ok(text) => self.details = Details::Ready(clean_details(&text)),
                Err(TryRecvError::Disconnected) => self.details = Details::Ready(no_details()),
                // The page is drawn on, so that the gap above never comes from waiting.
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
            },
            Details::Ready(_) => {}
        }
    }
}

/// A field with its name above; true when the player changed it.
fn field(ui: &mut Ui, heading: &str, text: &mut String, rows: usize, limit: usize) -> bool {
    ui.label(heading);
    let edit = if rows == 1 { TextEdit::singleline(text) } else { TextEdit::multiline(text).desired_rows(rows) };
    let changed = ui.add(edit.desired_width(f32::INFINITY).char_limit(limit)).changed();
    if text.len() > limit {
        ui.label(tf("h_report_length", &[("max", Arg::from(limit))]));
    }
    ui.add_space(GAP);
    changed
}

pub(crate) fn show(ui: &mut Ui, scheme: &Scheme, state: &mut State, diagnose: Option<&DiagnoseState>) {
    state.receive();
    state.collect(ui, diagnose);
    ui.label(t("h_report_intro"));
    ui.add_space(GAP);
    ui.add_enabled_ui(state.pending.is_none(), |ui| {
        let mut changed = field(ui, &t("h_report_title"), &mut state.title, 1, TITLE_LIMIT);
        changed |= field(ui, &t("h_report_description"), &mut state.description, 5, DESCRIPTION_LIMIT);
        changed |= field(ui, &t("h_report_expected"), &mut state.expected, 2, EXPECTED_LIMIT);
        if changed {
            state.result = None;
        }
        ui.label(t("h_report_details"));
        if let Details::Ready(details) = &state.details {
            egui::ScrollArea::vertical()
                .id_salt("hobokit_public_report")
                .max_height(200.0)
                .min_scrolled_height(200.0)
                .show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut details.as_str()).desired_width(f32::INFINITY));
                });
        } else {
            widgets::loading(ui, scheme, &t("h_report_collecting"));
        }
        ui.add_space(GAP);
        ui.horizontal_wrapped(|row| {
            let ready = state.enabled && state.report().is_some();
            let word = t("h_report_send");
            let send = Button::new(&word, ButtonKind::Strong, scheme).icon("send");
            if row.add_enabled(ready, send).clicked() {
                state.send(row.ctx());
            }
            if let Details::Ready(details) = &state.details
                && row.add(Button::new(&t("s_di_kopieren"), ButtonKind::Normal, scheme).icon("copy")).clicked()
            {
                row.ctx().copy_text(details.clone());
                state.copied = true;
            }
        });
    });
    if !state.enabled {
        ui.label(t("h_report_disabled"));
    }
    if state.copied {
        ui.label(t("s_di_kopiert"));
    }
    if state.pending.is_some() {
        ui.label(t("h_report_sending"));
    }
    if let Some(result) = state.result {
        ui.label(match result {
            Ok(issue) => tf("h_report_sent", &[("issue", Arg::from(issue as usize))]),
            Err(SendError::ConsentRequired | SendError::Unavailable) => t("h_report_unavailable"),
            Err(SendError::Invalid) => t("h_report_invalid"),
            Err(SendError::Unconfirmed) => t("h_report_unconfirmed"),
            Err(SendError::RateLimited) => t("h_report_rate"),
        });
    }
}
