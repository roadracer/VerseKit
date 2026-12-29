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
    Check(Result<Option<Box<Release>>, ReleaseError>),
    Prepare(Result<(), ReleaseError>),
}

type Installer = fn(&Release) -> Result<(), ReleaseError>;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) install: Option<Installer>,
    pub(crate) notice: Option<String>,
    offer: Option<Release>,
    enabled: bool,
    startup_notice: Option<String>,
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
        std::thread::spawn(move || {
            let _ = tx.send(task());
            context.request_repaint();
        });
    }

    pub(crate) fn startup(
        &mut self,
        ctx: &Context,
        check: Option<impl FnOnce() -> Result<Option<Release>, ReleaseError> + Send + 'static>,
    ) {
        if !self.enabled {
            self.enabled = true;
            self.startup_notice = self.notice.take();
            if let Some(check) = check {
                self.start(ctx, move || ResultOf::Check(check().map(|offer| offer.map(Box::new))));
            }
        }
    }

    pub(crate) fn version(&self) -> Option<String> {
        self.offer.as_ref().map(Release::version)
    }

    pub(crate) fn poll(&mut self) {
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
                self.offer = offer.map(|release| *release);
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
    if let Some(notice) = &state.startup_notice {
        ui.label(t(notice));
    }
    if state.install.is_none() {
        ui.label(t("h_update_manual"));
    }
    if state.enabled {
        ui.add_enabled_ui(state.pending.is_none(), |ui| {
            if ui.add(Button::new(&t("h_update_check"), ButtonKind::Normal, scheme)).clicked() {
                state.offer = None;
                state.start(ui.ctx(), || ResultOf::Check(releases::check().map(|offer| offer.map(Box::new))));
            }
            if let Some(release) = &state.offer {
                ui.label(tf("h_update_available", &[("version", Arg::from(release.version()))]));
                if let Some(install) = state.install {
                    ui.label(t("h_update_backup"));
                    if ui.add(Button::new(&t("h_update_install"), ButtonKind::Strong, scheme)).clicked() {
                        let release = release.clone();
                        state.preparing = true;
                        state.start(ui.ctx(), move || ResultOf::Prepare(install(&release)));
                    }
                }
            }
        });
    }
    if state.pending.is_some() {
        ui.label(t(if state.preparing { "h_update_downloading" } else { "h_update_checking" }));
    }
    if let Some(notice) = &state.notice {
        ui.label(t(notice));
    }
    ui.separator();
    ui.heading(t("h_update_history"));
    ui.strong(edition::HOBOKIT_PRODUCT_VERSION);
    ui.label(t("h_update_changes"));
    ui.strong("1.0.0");
    ui.label(t("h_update_1_0_0"));
    for (revision, key) in [
        (13, "h_update_r13"),
        (12, "h_update_r12"),
        (11, "h_update_r11"),
        (10, "h_update_r10"),
        (8, "h_update_r8"),
        (7, "h_update_r7"),
        (6, "h_update_r6"),
        (4, "h_update_r4"),
        (1, "h_update_r1"),
    ] {
        ui.strong(format!("5.13.3 r{revision}"));
        ui.label(t(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_keeps_recovery_notice_and_checks_only_once() {
        let ctx = Context::default();
        let mut state = State { notice: Some("h_update_restored".into()), ..State::default() };
        state.startup(&ctx, Some(|| Ok(None)));
        let result = state.pending.take().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(matches!(result, ResultOf::Check(Ok(None))));
        state.startup(&ctx, Some(|| Err(ReleaseError::Network)));
        assert!(state.pending.is_none());
        assert_eq!(state.startup_notice.as_deref(), Some("h_update_restored"));
        assert!(!state.take_close());
    }
}
