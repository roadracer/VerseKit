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
    ui.set_max_width(ui.available_width().min(880.));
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
    ui.add_space(12.);
    history(ui, scheme);
}

fn history(ui: &mut Ui, scheme: &Scheme) {
    let accent = crate::color(scheme.accent);
    ui.heading(t("h_update_history"));
    ui.add_space(6.);
    egui::Frame::new()
        .inner_margin(12)
        .fill(crate::color(scheme.surface))
        .stroke(egui::Stroke::new(1., accent.gamma_multiply(0.55)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.heading(egui::RichText::new(edition::HOBOKIT_PRODUCT_VERSION).color(accent));
                ui.label(t("h_update_installed"));
            });
            for line in t("h_update_changes").lines() {
                ui.add_space(4.);
                ui.horizontal_top(|ui| {
                    ui.colored_label(accent, "•");
                    ui.add(egui::Label::new(line).wrap());
                });
            }
        });
    ui.add_space(6.);
    for (number, title, notes) in [
        ("1.0.0", "h_update_title_1_0_0", "h_update_1_0_0"),
        ("5.13.3 r13", "h_update_title_r13", "h_update_r13"),
        ("5.13.3 r12", "h_update_title_r12", "h_update_r12"),
        ("5.13.3 r11", "h_update_title_r11", "h_update_r11"),
        ("5.13.3 r10", "h_update_title_r10", "h_update_r10"),
        ("5.13.3 r8", "h_update_title_r8", "h_update_r8"),
        ("5.13.3 r7", "h_update_title_r7", "h_update_r7"),
        ("5.13.3 r6", "h_update_title_r6", "h_update_r6"),
        ("5.13.3 r4", "h_update_title_r4", "h_update_r4"),
        ("5.13.3 r1", "h_update_title_r1", "h_update_r1"),
    ] {
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = ui.spacing().interact_size.y.max(44.);
            ui.visuals_mut().collapsing_header_frame = true;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = crate::color(scheme.bar);
            egui::CollapsingHeader::new(egui::RichText::new(format!("{number}    ·    {}", t(title))).strong())
                .id_salt(number)
                .show(ui, |ui| {
                    ui.add_space(4.);
                    ui.add(egui::Label::new(t(notes)).wrap());
                    ui.add_space(8.);
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_fits_the_window_and_keeps_the_installed_version_visible() {
        use versekit_core::language::{Lang, with_language};
        for language in [Lang::Ru, Lang::En, Lang::De] {
            with_language(language, || {
                for width in [340., 880.] {
                    let ctx = Context::default();
                    crate::install(&ctx);
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1800.))),
                        ..Default::default()
                    };
                    let mut frame = ctx.run_ui(input, |ui| {
                        history(ui, versekit_core::theme::current());
                        assert!(ui.min_rect().width() <= width + 1.);
                    });
                    frame.textures_delta.clear();
                    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(label)
                        if label.galley.text() == edition::HOBOKIT_PRODUCT_VERSION)));
                }
            });
        }
    }

    #[test]
    #[ignore = "local release history preview"]
    fn history_preview() {
        versekit_core::language::with_language(versekit_core::language::Lang::Ru, || {
            let ctx = Context::default();
            crate::install(&ctx);
            let scheme = versekit_core::theme::current();
            let mut state = State { enabled: true, ..Default::default() };
            let image = crate::test_picture::frame(&ctx, scheme, egui::vec2(920., 1050.), 1., |ui| {
                egui::Frame::new().inner_margin(16).show(ui, |ui| show(ui, scheme, &mut state));
            });
            crate::test_picture::keep(&image, "history.png").unwrap();
        });
    }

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
