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

//! The head of a screen, the same in the main window and over the game: an arrow to the page before, the name of the
//! page, which opens the list of all, and an arrow to the page after. It only turns pages, the game gets nothing.

use egui::{Rect, Role, Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, pos2, vec2};
use versekit_core::language::{Arg, t, tf};
use versekit_core::telemetry::screen::Page;
use versekit_core::theme::Scheme;

use crate::{color, icons};

/// Draws the head into `rect`: the page asked for, and whether the list of the pages is open.
pub(crate) fn head(ui: &Ui, s: &Scheme, rect: Rect, id: egui::Id, page: Page, title: &str) -> (Option<Page>, bool) {
    let mut asked = None;
    let side = vec2(rect.height().max(18.0), rect.height());
    let mut arrow = |rect: Rect, icon: &str, key: &str, on: bool| {
        let meaning = t(key);
        let response = ui.interact(rect, id.with(icon), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &meaning));
        let tint = if response.hovered() || response.has_focus() { s.accent } else { s.sub };
        if let Some(icon) = icons::image(icon, tint, 14.0) {
            icon.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(14.0)));
        }
        if response.on_hover_text(&meaning).clicked() {
            asked = Some(page.turned(on));
        }
    };
    arrow(Rect::from_min_size(rect.min, side), "chevron-left", "tm_schirm_vor", false);
    let right = Rect::from_min_size(pos2(rect.right() - side.x, rect.top()), side);
    arrow(right, "chevron-right", "tm_schirm_weiter", true);

    let open_id = id.with("liste");
    let mut open = ui.data(|data| data.get_temp::<bool>(open_id)).unwrap_or(false);
    let middle = Rect::from_min_max(pos2(rect.left() + side.x, rect.top()), pos2(right.left(), rect.bottom()));
    let response = ui.interact(middle, open_id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = if title.is_empty() { page.name() } else { format!("{title} · {}", page.name()) };
    let said = tf("tm_schirm_liste", &[("0", Arg::from(name.as_str()))]);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &said));
    if response.clicked() {
        open = !open;
    }
    let ink = color(if response.hovered() || response.has_focus() || open { s.accent } else { s.fg });
    let font = TextStyle::Small.resolve(ui.style());
    let line = crate::text_fit::in_rows(ui.painter(), &name, font, ink, (middle.width() - 14.0).max(1.0), 1);
    let left = middle.center().x - (line.size().x + 14.0) / 2.0;
    let end = left + line.size().x + 2.0;
    ui.painter().galley(pos2(left, middle.center().y - line.size().y / 2.0), line, ink);
    if let Some(icon) = icons::image("chevron-down", s.sub, 12.0) {
        icon.paint_at(ui, Rect::from_min_size(pos2(end, middle.center().y - 6.0), Vec2::splat(12.0)));
    }
    if asked.is_some() {
        open = false;
    }
    ui.data_mut(|data| data.insert_temp(open_id, open));
    (asked, open)
}

/// The list of the pages in place of the tiles; the one asked for, which closes it.
pub(crate) fn list(ui: &Ui, s: &Scheme, rect: Rect, id: egui::Id, page: Page) -> Option<Page> {
    let mut asked = None;
    let gap = 4.0;
    let tall = ((rect.height() - gap * 3.0) / Page::ALL.len() as f32).clamp(12.0, 32.0);
    for (at, other) in Page::ALL.into_iter().enumerate() {
        let top = rect.top() + at as f32 * (tall + gap);
        let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), tall));
        let response = ui.interact(row, id.with(("seite", at)), Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let name = other.name();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let edge = if other == page || response.hovered() || response.has_focus() { s.accent } else { s.line };
        let radius = crate::control_radius(s);
        ui.painter().rect(row, radius, color(s.field), Stroke::new(1.0, color(edge)), StrokeKind::Inside);
        let ink = color(if other == page { s.accent } else { s.fg });
        let font = TextStyle::Small.resolve(ui.style());
        let line = crate::text_fit::in_rows(ui.painter(), &name, font, ink, row.width() - 12.0, 1);
        ui.painter().galley(row.center() - line.size() / 2.0, line, ink);
        if response.clicked() {
            asked = Some(other);
        }
    }
    if asked.is_some() {
        ui.data_mut(|data| data.insert_temp(id.with("liste"), false));
    }
    asked
}
