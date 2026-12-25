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

//! The row of the presets on the overview: a tab for each, which is dragged (or moved with Ctrl and the arrow keys)
//! to another place, in the chosen one a gear for its settings and a bin, and the "+" as the last tab. The row wraps
//! where the window is too narrow for it.

use egui::{CursorIcon, Key, Modifiers, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use versekit_core::language::{Arg, t, tf};
use versekit_core::telemetry::board::Kind;
use versekit_core::theme::Scheme;

use crate::widgets;
use crate::{color, icons};

/// The most a tab is wide without its buttons; a longer name ends with an ellipsis and stands whole on hover.
const TAB_MOST: f32 = 220.0;
/// The side of the field of a button in the chosen tab, and of its symbol.
const BUTTON: f32 = 26.0;
const SYMBOL: f32 = 15.0;
/// The room between two tabs, across and down.
const BETWEEN: f32 = 4.0;

/// What the player did with the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Choose(usize),
    /// The gear of the chosen tab.
    Settings,
    /// The bin of the chosen tab.
    Remove,
    /// The tab at the first place moved to the second.
    Move(usize, usize),
    AddOwn,
    /// A shipped preset that is not on the board comes back.
    Bring(Kind),
}

pub struct Row<'a> {
    pub titles: &'a [String],
    pub chosen: usize,
    pub settings_open: bool,
    /// The shipped presets the "+" offers again.
    pub missing: &'a [Kind],
    pub can_add: bool,
}

impl Row<'_> {
    pub fn show(&self, ui: &mut Ui, scheme: &Scheme) -> Option<Act> {
        let mut act = None;
        let base = ui.make_persistent_id("preset-reiter");
        let mut rects: Vec<Rect> = Vec::with_capacity(self.titles.len());
        let mut dragged: Option<(usize, Response)> = None;
        let shown = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(BETWEEN, BETWEEN);
            for (i, title) in self.titles.iter().enumerate() {
                let (response, inner) = self.tab(ui, scheme, base.with(i), i, title);
                act = act.or(inner);
                rects.push(response.rect);
                if response.clicked() && i != self.chosen {
                    act = act.or(Some(Act::Choose(i)));
                }
                if response.has_focus() {
                    let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::CTRL, key));
                    let to = if pressed(Key::ArrowLeft) {
                        i.checked_sub(1)
                    } else if pressed(Key::ArrowRight) {
                        Some(i + 1).filter(|to| *to < self.titles.len())
                    } else {
                        None
                    };
                    if let Some(to) = to {
                        act = Some(Act::Move(i, to));
                        ui.memory_mut(|memory| memory.request_focus(base.with(to)));
                    }
                }
                if response.dragged() || response.drag_stopped() {
                    dragged = Some((i, response));
                }
            }
            if self.can_add {
                act = act.or(self.plus(ui, scheme));
            }
        });
        widgets::tab_row_line(ui, scheme, shown.response.rect, rects.get(self.chosen).copied());
        if let Some((from, response)) = dragged
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let to = place_at(&rects, from, pointer);
            if response.drag_stopped() {
                if to != from {
                    act = Some(Act::Move(from, to));
                }
            } else if to != from {
                // The edge of the tab the dragged one goes before or after.
                let x = if to < from { rects[to].left() - BETWEEN / 2.0 } else { rects[to].right() + BETWEEN / 2.0 };
                ui.painter().vline(x, rects[to].y_range(), Stroke::new(3.0, color(scheme.accent)));
            }
        }
        act
    }

    /// One tab; the chosen one with its two buttons.
    fn tab(&self, ui: &mut Ui, scheme: &Scheme, id: egui::Id, i: usize, title: &str) -> (Response, Option<Act>) {
        let on = i == self.chosen;
        let galley = egui::WidgetText::from(title).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            TAB_MOST - 24.0,
            egui::FontSelection::Style(egui::TextStyle::Button),
        );
        let cut = galley.elided;
        let buttons = if on { BUTTON * 2.0 } else { 0.0 };
        let (_, rect) = ui.allocate_space(vec2(galley.size().x + 24.0 + buttons, (galley.size().y + 14.0).max(BUTTON)));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, title));
        if ui.is_rect_visible(rect) {
            let colors = widgets::tab_colors(scheme, on, response.hovered());
            let radius = crate::control_radius(scheme).nw;
            let corners = egui::CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
            let edge = Stroke::new(1.0, color(colors.border));
            ui.painter().rect(rect, corners, color(colors.fill), edge, StrokeKind::Inside);
            if on {
                let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 2.0));
                ui.painter().rect_filled(top, corners, color(scheme.accent));
            }
            let at = pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, color(colors.text));
        }
        widgets::focus_ring(ui, &response, scheme, crate::control_radius(scheme));
        let mut act = None;
        if on {
            let named = |key: &str| tf(key, &[("0", Arg::from(title.to_string()))]);
            let field = |n: f32| {
                let right = rect.right() - 4.0 - BUTTON * n;
                Rect::from_min_max(pos2(right - BUTTON, rect.top() + 2.0), pos2(right, rect.bottom()))
            };
            let gear = if self.settings_open { t("tm_einstellen_zu") } else { named("tm_einstellen") };
            if self.button(ui, scheme, id.with("gear"), field(1.0), "settings", &gear, None, self.settings_open) {
                act = Some(Act::Settings);
            }
            let last = (self.titles.len() == 1).then(|| t("tm_letztes"));
            let (name, help) = (named("tm_loeschen_name"), last.clone().unwrap_or_else(|| t("tm_loeschen_h")));
            if self.button(ui, scheme, id.with("bin"), field(0.0), "trash-2", &name, Some(&help), false)
                && last.is_none()
            {
                act = Some(Act::Remove);
            }
        }
        let cursor = if response.dragged() { CursorIcon::Grabbing } else { CursorIcon::PointingHand };
        let order = t("tm_reihenfolge_h");
        let help = if cut { format!("{title}\n{order}") } else { order };
        (response.on_hover_cursor(cursor).on_hover_text(help), act)
    }

    /// A button in the chosen tab: only its symbol, on a field while the mouse is over it or while it is `on`.
    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        ui: &mut Ui,
        scheme: &Scheme,
        id: egui::Id,
        rect: Rect,
        icon: &str,
        name: &str,
        help: Option<&str>,
        on: bool,
    ) -> bool {
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
        let lit = response.hovered() || on;
        if lit {
            ui.painter().rect_filled(rect.shrink(2.0), crate::control_radius(scheme), color(scheme.hover));
        }
        if let Some(image) = icons::image(icon, if lit { scheme.accent } else { scheme.sub }, SYMBOL) {
            image.paint_at(ui, Rect::from_center_size(rect.center(), vec2(SYMBOL, SYMBOL)));
        }
        widgets::focus_ring(ui, &response, scheme, crate::control_radius(scheme));
        let said = help.map_or_else(|| name.to_string(), |help| format!("{name}\n{help}"));
        response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(said).clicked()
    }

    /// The "+" as the last tab: a click adds an own preset; while shipped ones are not on the board, it asks which.
    fn plus(&self, ui: &mut Ui, scheme: &Scheme) -> Option<Act> {
        let name = t("tm_neu_h");
        let tall = (ui.text_style_height(&egui::TextStyle::Button) + 14.0).max(BUTTON);
        let (rect, response) = ui.allocate_exact_size(vec2(tall + 6.0, tall), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let colors = widgets::tab_colors(scheme, false, response.hovered());
        let radius = crate::control_radius(scheme).nw;
        let corners = egui::CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
        let edge = Stroke::new(1.0, color(colors.border));
        ui.painter().rect(rect, corners, color(colors.fill), edge, StrokeKind::Inside);
        let tint = if response.hovered() { scheme.accent } else { scheme.sub };
        if let Some(image) = icons::image("plus", tint, SYMBOL) {
            image.paint_at(ui, Rect::from_center_size(rect.center(), vec2(SYMBOL, SYMBOL)));
        }
        widgets::focus_ring(ui, &response, scheme, crate::control_radius(scheme));
        let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&name);
        if self.missing.is_empty() {
            return response.clicked().then_some(Act::AddOwn);
        }
        let mut act = None;
        egui::Popup::menu(&response).show(|menu| {
            if menu.button(t("tm_neu_eigen")).clicked() {
                act = Some(Act::AddOwn);
            }
            for kind in self.missing {
                if menu.button(tf("tm_neu_zurueck", &[("0", Arg::from(t(kind.text_key())))])).clicked() {
                    act = Some(Act::Bring(*kind));
                }
            }
        });
        act
    }
}

/// The place the tab at `from` takes when it is let go at `pointer`: the place of the tab under it, else of the one
/// nearest in the row it is over.
fn place_at(rects: &[Rect], from: usize, pointer: egui::Pos2) -> usize {
    let far = |rect: &Rect| {
        let down = (rect.top() - pointer.y).max(pointer.y - rect.bottom()).max(0.0);
        let across = (rect.left() - pointer.x).max(pointer.x - rect.right()).max(0.0);
        // The row counts before the place in it.
        down * 1000.0 + across
    };
    (0..rects.len()).min_by(|a, b| far(&rects[*a]).total_cmp(&far(&rects[*b]))).unwrap_or(from)
}
