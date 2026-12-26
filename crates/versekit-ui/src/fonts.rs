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

//! Lato in every scheme, with the installed Segoe UI used for the Russian interface on Windows.
//!
//! Source: github.com/google/fonts, `ofl/lato` (Lato 2.0), under the SIL Open
//! Font License 1.1 (`fonts/OFL.txt` ships with it). egui's own fonts stay as
//! fallbacks for characters Lato does not have (emoji, symbols).

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

const REGULAR: &str = "lato";
const BOLD_DATA: &str = "lato-bold";
/// Font family for headings and filled buttons.
pub const BOLD: &str = "lato-bold";

/// The license text of Lato, for the thanks and licenses page.
pub const LICENSE: &str = include_str!("../fonts/OFL.txt");

/// egui's font setup with Lato first.
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert(REGULAR.into(), Arc::new(FontData::from_static(include_bytes!("../fonts/Lato-Regular.ttf"))));
    fonts.font_data.insert(BOLD_DATA.into(), Arc::new(FontData::from_static(include_bytes!("../fonts/Lato-Bold.ttf"))));
    let fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, REGULAR.into());
    let mut bold = vec![BOLD_DATA.to_string()];
    bold.extend(fallbacks);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    // The page of the telemetry writes with Exo 2 in every language.
    let own: [(&str, &[u8]); 2] = [
        (crate::desk::MEDIUM, include_bytes!("../fonts/Exo2-Medium.ttf")),
        (crate::desk::SEMI, include_bytes!("../fonts/Exo2-SemiBold.ttf")),
    ];
    for (name, bytes) in own {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut family = vec![name.to_string(), REGULAR.into()];
        family.extend(fonts.families.get(&FontFamily::Proportional).into_iter().flatten().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
    fonts
}

/// Installs the fonts for the initial language.
pub fn install(ctx: &egui::Context) {
    #[cfg(windows)]
    sync_language(ctx);
    #[cfg(not(windows))]
    ctx.set_fonts(definitions());
}

/// Applies the font selection when the interface language changes.
#[cfg(windows)]
pub(crate) fn sync_language(ctx: &egui::Context) {
    use versekit_core::language::{self, Lang};

    let russian = language::current() == Lang::Ru;
    let id = egui::Id::unique("russian_system_fonts");
    if ctx.data_mut(|data| data.get_temp::<bool>(id)) == Some(russian) {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(id, russian));
    let mut fonts = definitions();
    if russian && let Some((regular, semibold)) = system_fonts() {
        for (name, data, family) in [
            ("segoe-ui", regular, FontFamily::Proportional),
            ("segoe-ui-semibold", semibold, FontFamily::Name(BOLD.into())),
        ] {
            fonts.font_data.insert(name.into(), data.clone());
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(fonts);
}

#[cfg(windows)]
type WindowsFonts = (Arc<FontData>, Arc<FontData>);

#[cfg(windows)]
fn system_fonts() -> Option<&'static WindowsFonts> {
    use std::{path::PathBuf, sync::OnceLock};
    static FONTS: OnceLock<Option<WindowsFonts>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let folder = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
            let read = |file| std::fs::read(folder.join(file)).ok().map(|bytes| Arc::new(FontData::from_owned(bytes)));
            Some((read("segoeui.ttf")?, read("seguisb.ttf")?))
        })
        .as_ref()
}

/// Heading font at `size` points.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lato_comes_first_with_fallbacks() {
        let fonts = definitions();
        let proportional = &fonts.families[&FontFamily::Proportional];
        assert_eq!(proportional[0], REGULAR);
        assert!(proportional.len() > 1, "egui fallbacks kept");
        assert_eq!(fonts.families[&FontFamily::Name(BOLD.into())][0], BOLD_DATA);
        assert!(LICENSE.contains("SIL Open Font License"));
    }

    #[test]
    fn text_is_laid_out_with_lato() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut width = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            width = ui.label(egui::RichText::new("Überschrift ÄÖÜ ß").font(bold(18.0))).rect.width();
        });
        output.textures_delta.clear();
        assert!(width > 0.0);
    }
}
