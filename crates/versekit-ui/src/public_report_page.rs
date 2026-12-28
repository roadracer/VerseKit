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
use versekit_core::public_report::{
    Action, Conversation, DESCRIPTION_LIMIT, EXPECTED_LIMIT, Inbox, Outcome, Report, SendError, Status, TITLE_LIMIT,
    clean_details,
};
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
    journal: Attachment,
    last_shown: f64,
    last_frame: Option<u64>,
    copied: bool,
    pending: Option<Receiver<(Inbox, Result<Outcome, SendError>)>>,
    inbox: Inbox,
    history: bool,
    selection: Option<usize>,
    page: u32,
    conversation: Option<Conversation>,
    reply: String,
    creating: bool,
    loaded: bool,
    result: Option<Result<u32, SendError>>,
}

/// The version alone, where the page has no data to report on.
fn no_details() -> String {
    format!("HoboKit {}", versekit_core::edition::hobokit_version())
}

#[derive(Default)]
struct Attachment {
    interval: usize,
    preview: versekit_core::journal::Preview,
    consent: bool,
}

impl Attachment {
    fn show(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(t("h_journal_interval"));
            for (i, minutes) in [1, 5, 15, 30].into_iter().enumerate() {
                if ui.selectable_value(&mut self.interval, i, minutes.to_string()).changed() {
                    self.preview = Default::default();
                    self.consent = false;
                }
            }
            if ui.button(t("h_journal_preview")).clicked() {
                self.preview = versekit_core::journal::Preview::new(
                    [1, 5, 15, 30][self.interval],
                    &versekit_core::edition::hobokit_version(),
                );
                self.consent = false;
            }
        });
        if let Some(text) = self.preview.text() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            egui::ScrollArea::vertical().id_salt("journal_preview").max_height(160.0).min_scrolled_height(160.0).show(
                ui,
                |ui| {
                    ui.monospace(text);
                },
            );
            ui.checkbox(&mut self.consent, t("h_journal_consent"));
        }
    }

    fn details(&self, base: &str) -> String {
        if self.consent
            && let Some(text) = self.preview.text()
        {
            clean_details(&format!("{text}\n\n{base}"))
        } else {
            base.to_owned()
        }
    }
}

impl State {
    /// The report as a click would send it; none while a field or the details are missing.
    pub(crate) fn report(&self) -> Option<Report> {
        let Details::Ready(details) = &self.details else { return None };
        Report::prepare(
            &self.title,
            &self.description,
            &self.expected,
            &self.journal.details(details),
            language::current(),
        )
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

    fn start(&mut self, context: &Context, action: Action) {
        if !self.enabled || self.pending.is_some() {
            return;
        }
        self.creating = matches!(action, Action::Create(_));
        self.result = None;
        let (tx, rx) = mpsc::channel();
        let context = context.clone();
        let mut inbox = std::mem::take(&mut self.inbox);
        std::thread::spawn(move || {
            let result = inbox.run(action);
            let _ = tx.send((inbox, result));
            context.request_repaint();
        });
        self.pending = Some(rx);
    }

    fn receive(&mut self, context: &Context) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.try_recv() {
            Ok((inbox, result)) => {
                self.inbox = inbox;
                result
            }
            Err(TryRecvError::Disconnected) => Err(SendError::Unconfirmed),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        match result {
            Ok(Outcome::SelectionChanged) => {
                self.loaded = true;
                self.selection = None;
                self.conversation = None;
                self.reply.clear();
            }
            Ok(Outcome::Rejected(index, draft, reason)) => {
                self.result = Some(Err(reason));
                if reason == SendError::Closed
                    && let Some(thread) = &mut self.conversation
                {
                    thread.status = Status::Closed;
                }
                if let Some(reply) = draft["reply"].as_str() {
                    self.selection = Some(index);
                    self.reply = reply.into();
                } else {
                    if self.creating
                        || (self.title.is_empty() && self.description.is_empty() && self.expected.is_empty())
                    {
                        let report = &draft["report"];
                        self.title = report["title"].as_str().unwrap_or_default().into();
                        self.description = report["description"].as_str().unwrap_or_default().into();
                        self.expected = report["expected"].as_str().unwrap_or_default().into();
                    }
                    self.history = false;
                    self.selection = None;
                    self.conversation = None;
                }
            }
            Ok(Outcome::Loaded) => {
                self.loaded = true;
                if self.history && !self.inbox.tickets.is_empty() {
                    let index = self.selection.unwrap_or(self.inbox.tickets.len() - 1);
                    self.open(context, index);
                }
            }
            Ok(Outcome::Published(index, number)) => {
                self.result = Some(Ok(number));
                if self.creating {
                    self.journal = Attachment::default();
                    self.title.clear();
                    self.description.clear();
                    self.expected.clear();
                }
                self.selection = Some(index);
                self.reply.clear();
                self.conversation = None;
                if self.history {
                    self.open(context, index);
                }
            }
            Ok(Outcome::Page(index, page, thread)) => {
                self.selection = Some(index);
                self.page = page;
                self.conversation = Some(thread);
            }
            Err(error) => self.result = Some(Err(error)),
            Ok(Outcome::Reserved(index, error)) => {
                self.result = Some(Err(error));
                if self.creating {
                    self.history = true;
                    self.selection = Some(index);
                    self.conversation = None;
                    self.journal = Attachment::default();
                    self.title.clear();
                    self.description.clear();
                    self.expected.clear();
                }
            }
        }
    }

    fn open(&mut self, context: &Context, index: usize) {
        if self.selection != Some(index) {
            self.reply.clear();
            self.conversation = None;
        }
        self.selection = Some(index);
        if self.inbox.tickets.get(index).is_some_and(|ticket| ticket.issue.is_some()) {
            self.start(context, Action::Read(index, 0));
        }
    }

    fn history(&mut self, ui: &mut Ui) {
        if self.pending.is_some() {
            return;
        }
        if ui.button(t("h_ticket_refresh")).clicked() {
            self.start(ui.ctx(), Action::Load);
            return;
        }
        if self.inbox.file_storage {
            ui.label(t("h_ticket_file"));
        }
        if self.loaded && self.inbox.tickets.is_empty() {
            ui.label(t("h_ticket_empty"));
        }
        let mut chosen = None;
        for (i, ticket) in self.inbox.tickets.iter().enumerate().rev() {
            let number = ticket.issue.map_or_else(|| t("h_ticket_pending"), |n| format!("#{n}"));
            if ui.selectable_label(self.selection == Some(i), format!("{number} - {}", ticket.title)).clicked() {
                chosen = Some(i);
            }
        }
        if let Some(i) = chosen {
            self.open(ui.ctx(), i);
            return;
        }
        let Some(index) = self.selection else { return };
        let Some(ticket) = self.inbox.tickets.get(index) else { return };
        ui.separator();
        let mut action = None;
        if let Some(preview) = ticket.preview() {
            ui.label(t("h_ticket_pending"));
            ui.label(preview);
            ui.label(t("h_ticket_public"));
            if ui.button(t("h_ticket_retry")).clicked() {
                action = Some(Action::Retry(index));
            }
        }
        if let Some(thread) = &self.conversation {
            ui.heading(&thread.title);
            ui.strong(t(match thread.status {
                Status::Open => "h_ticket_open",
                Status::Closed => "h_ticket_closed",
                Status::NeedsReply => "h_ticket_needs",
            }));
            ui.collapsing(t("h_ticket_original"), |ui| {
                ui.label(&thread.body);
            });
            for message in &thread.messages {
                ui.separator();
                let author = if message.mine { t("h_ticket_me") } else { message.author.clone() };
                ui.strong(format!("{author} - {}", message.date));
                ui.label(&message.body);
            }
            ui.horizontal(|ui| {
                if self.page > 1 && ui.button(t("h_ticket_back")).clicked() {
                    action = Some(Action::Read(index, self.page - 1));
                }
                if thread.more && ui.button(t("h_ticket_next")).clicked() {
                    action = Some(Action::Read(index, self.page + 1));
                }
            });
            if !ticket.pending() && (thread.status != Status::Closed || !self.reply.is_empty()) {
                field(ui, &t("h_ticket_public"), &mut self.reply, 3, DESCRIPTION_LIMIT);
                let ready = thread.status != Status::Closed
                    && !self.reply.trim().is_empty()
                    && self.reply.len() <= DESCRIPTION_LIMIT;
                if ui.add_enabled(ready, egui::Button::new(t("h_ticket_reply"))).clicked() {
                    action = Some(Action::Reply(index, self.reply.clone()));
                }
            }
        }
        if let Some(action) = action {
            self.start(ui.ctx(), action);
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
    let frame = ui.ctx().cumulative_frame_nr();
    let reopened =
        state.last_frame.replace(frame).is_some_and(|last| frame.saturating_sub(last) > 1) && state.pending.is_none();
    state.receive(ui.ctx());
    let previous = state.history;
    ui.add_enabled_ui(state.enabled && state.pending.is_none(), |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.history, false, t("h_ticket_new"));
            ui.selectable_value(&mut state.history, true, t("h_ticket_mine"));
        });
    });
    if reopened || previous != state.history {
        state.journal = Attachment::default();
    }
    if previous != state.history {
        state.result = None;
    }
    if state.history {
        state.last_shown = ui.input(|i| i.time);
        state.details = Details::None;
        if !previous || reopened {
            state.start(ui.ctx(), Action::Load);
        }
        state.history(ui);
    } else {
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
            state.journal.show(ui);
            ui.label(t("h_report_details"));
            if let Details::Ready(details) = &state.details {
                let details = state.journal.details(details);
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
                if row.add_enabled(ready, send).clicked()
                    && let Some(report) = state.report()
                {
                    state.start(row.ctx(), Action::Create(report));
                }
                if let Details::Ready(details) = &state.details
                    && row.add(Button::new(&t("s_di_kopieren"), ButtonKind::Normal, scheme).icon("copy")).clicked()
                {
                    row.ctx().copy_text(state.journal.details(details));
                    state.copied = true;
                }
            });
        });
    }
    if !state.enabled {
        ui.label(t("h_report_disabled"));
    }
    if state.copied && !state.history {
        ui.label(t("s_di_kopiert"));
    }
    if state.pending.is_some() {
        ui.label(t(if state.history { "h_ticket_wait" } else { "h_report_sending" }));
    }
    if let Some(result) = state.result {
        ui.label(match result {
            Ok(issue) => tf("h_report_sent", &[("issue", Arg::from(issue as usize))]),
            Err(SendError::Closed) => t("h_ticket_closed"),
            Err(SendError::RateLimited) => t("h_report_rate"),
            Err(_) if state.history => t("h_ticket_error"),
            Err(SendError::ConsentRequired | SendError::Unavailable) => t("h_report_unavailable"),
            Err(SendError::Invalid) => t("h_report_invalid"),
            Err(SendError::Unconfirmed) => t("h_report_unconfirmed"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_report_journal_requires_consent_and_can_be_removed() {
        let mut state = State { details: Details::Ready(no_details()), ..State::default() };
        state.fill("Title", "Description");
        let plain = state.report().unwrap();
        state.journal.preview = versekit_core::journal::Preview::new(1, "r13");
        assert_eq!(state.report().unwrap(), plain);
        state.journal.consent = true;
        assert_ne!(state.report().unwrap(), plain);
        let full = state.journal.details(&"x".repeat(32000));
        assert!(full.starts_with("HoboKit r13") && full.len() == 32000);
        state.journal.consent = false;
        assert_eq!(state.report().unwrap(), plain);
    }

    #[test]
    fn public_report_rejected_retry_restores_only_into_an_empty_form() {
        for reason in [SendError::Invalid, SendError::Closed] {
            for (before, after) in [("", "old"), ("new", "new")] {
                let mut state =
                    State { history: true, selection: Some(0), description: before.into(), ..State::default() };
                let draft = serde_json::json!({"report":{"title":"A","description":"old","expected":"expected"}});
                let (tx, rx) = mpsc::channel();
                state.pending = Some(rx);
                assert!(tx.send((Inbox::default(), Ok(Outcome::Rejected(0, draft, reason)))).is_ok());
                state.receive(&Context::default());
                assert_eq!(state.description, after);
                assert_eq!(state.title, if before.is_empty() { "A" } else { "" });
                assert_eq!(state.expected, if before.is_empty() { "expected" } else { "" });
                assert!(!state.history && state.selection.is_none());
            }
        }
    }

    #[test]
    fn public_report_old_pending_does_not_consume_a_new_draft() {
        let mut state = State { creating: true, title: "new".into(), ..State::default() };
        let mut inbox = Inbox::default();
        inbox.tickets.push(serde_json::from_str(r#"{"key":"old","title":"old","pending":{"report":{}}}"#).unwrap());
        let (tx, rx) = mpsc::channel();
        state.pending = Some(rx);
        assert!(tx.send((inbox, Err(SendError::Unavailable))).is_ok());
        state.receive(&Context::default());
        assert_eq!(state.title, "new");
        assert!(!state.history);
    }
}
