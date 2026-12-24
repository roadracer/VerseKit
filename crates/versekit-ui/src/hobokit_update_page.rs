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

use egui::{Context, Ui};
use versekit_core::hobokit_release::{self as releases, Release, ReleaseError};
use versekit_core::language::{Arg, t, tf};
use versekit_core::theme::Scheme;
use versekit_core::{browser, edition, hobosec};

use crate::widgets::{self, Button, ButtonKind};

enum ResultOf {
    Check(Result<Option<Release>, ReleaseError>),
    Prepare(Result<(), ReleaseError>),
}

type Installer = fn(&Release) -> Result<(), ReleaseError>;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) install: Option<Installer>,
    pub(crate) notice: Option<String>,
    offer: Option<Release>,
    confirmed: bool,
    pending: Option<Receiver<ResultOf>>,
    preparing: bool,
    close: bool,
}

impl State {
    fn start(&mut self, context: &Context, task: impl FnOnce() -> ResultOf + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let context = context.clone();
        self.pending = Some(rx);
        self.notice = None;
        self.confirmed = false;
        std::thread::spawn(move || {
            let _ = tx.send(task());
            context.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => ResultOf::Prepare(Err(ReleaseError::Install)),
        };
        self.pending = None;
        self.preparing = false;
        let error = match result {
            ResultOf::Check(Ok(offer)) => {
                self.notice = offer.is_none().then(|| "h_update_current".to_owned());
                self.offer = offer;
                return;
            }
            ResultOf::Prepare(Ok(())) => {
                self.close = true;
                return;
            }
            ResultOf::Check(Err(error)) | ResultOf::Prepare(Err(error)) => error,
        };
        self.notice = Some(
            match error {
                ReleaseError::Network => "h_update_unavailable",
                ReleaseError::Invalid => "h_update_invalid",
                ReleaseError::GameRunning => "h_update_close_game",
                ReleaseError::Backup => "h_update_backup_failed",
                ReleaseError::Install => "h_update_failed",
            }
            .into(),
        );
    }

    pub(crate) fn take_close(&mut self) -> bool {
        self.poll();
        std::mem::take(&mut self.close)
    }
}

pub(crate) fn show(ui: &mut Ui, scheme: &Scheme, state: &mut State) {
    state.poll();
    ui.label(tf("h_update_version", &[("version", Arg::from(edition::hobokit_version()))]));
    ui.label(t("h_update_about"));
    if widgets::external_link(ui, scheme, &t("h_update_releases")).clicked() {
        browser::open_in_browser(hobosec::RELEASES);
    }
    let Some(install) = state.install else {
        ui.label(t("h_update_manual"));
        return;
    };
    ui.add_enabled_ui(state.pending.is_none(), |ui| {
        let check = t("h_update_check");
        if ui.add(Button::new(&check, ButtonKind::Normal, scheme)).clicked() {
            state.offer = None;
            state.start(ui.ctx(), || ResultOf::Check(releases::check()));
        }
        if let Some(release) = &state.offer {
            ui.label(tf("h_update_available", &[("version", Arg::from(release.version()))]));
            ui.checkbox(&mut state.confirmed, t("h_update_consent"));
            if ui
                .add_enabled(state.confirmed, Button::new(&t("h_update_install"), ButtonKind::Strong, scheme))
                .clicked()
            {
                let release = release.clone();
                state.preparing = true;
                state.start(ui.ctx(), move || ResultOf::Prepare(install(&release)));
            }
        }
    });
    if state.pending.is_some() {
        ui.label(t(if state.preparing { "h_update_downloading" } else { "h_update_checking" }));
    }
    if let Some(notice) = &state.notice {
        ui.label(t(notice));
    }
}
