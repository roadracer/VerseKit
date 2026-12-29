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

use super::*;

impl Atlas {
    pub(super) fn turn(&mut self, angle: f64) {
        if let Some((_, target, _)) = self.transition.take() {
            self.camera = target;
        }
        self.camera.yaw += angle;
    }

    pub(super) fn details(&mut self, ui: &mut Ui, now: f64, height: f32) {
        egui::ScrollArea::vertical().id_salt(("atlas-card", self.selected)).max_height(height).show(ui, |ui| {
            if self.selected.is_none() && self.start.is_none() && self.finish.is_none() {
                ui.heading(t("s_atlas_route"));
                ui.label(t("s_atlas_pick_start"));
            }
            self.card(ui, now);
        });
    }

    pub(super) fn update_results(&mut self) {
        let q = self.query.trim().to_lowercase();
        let key = if q.is_empty() {
            (q.clone(), self.system.clone(), self.focus, self.clinics, self.om_markers)
        } else {
            (q.clone(), None, None, false, false)
        };
        if self.search_key.as_ref() == Some(&key) {
            return;
        }
        self.search_key = Some(key);
        self.results = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                if !q.is_empty() {
                    q.split_whitespace().all(|word| o.search.contains(word))
                } else {
                    self.system.as_ref() == Some(&o.system)
                        && o.parent == self.focus
                        && (o.kind != "Clinic" || self.clinics)
                        && (o.kind != "OM" || self.om_markers)
                }
            })
            .map(|(i, _)| i)
            .collect();
        self.results.sort_by_cached_key(|&i| {
            let name = self.objects[i].name.to_lowercase();
            (name != q, !name.starts_with(&q), name)
        });
    }

    pub(super) fn places(&mut self, ui: &mut Ui, height: f32, now: f64) {
        ui.heading(t("s_atlas_objects"));
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text(t("s_atlas_search"))
                .desired_width(ui.available_width()),
        );
        if field.changed() {
            self.nearby.clear();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.nearby.clear();
            self.query.clear();
        }
        let query = !self.query.trim().is_empty();
        let cluster = !self.nearby.is_empty();
        let max_height = (height - field.rect.height() - 52.).max(96.);
        if cluster {
            ui.horizontal_wrapped(|ui| {
                ui.strong(t("s_atlas_overlap"));
                if ui.button("×").clicked() {
                    self.nearby.clear();
                }
            });
        } else if self.system.is_none() && !query {
            for system in self.systems.clone() {
                if ui.add_sized([ui.available_width(), 44.], egui::Button::new(system.to_uppercase())).clicked() {
                    self.navigate(Some(system), None, now);
                }
            }
            return;
        }
        self.update_results();
        let rows = if cluster { &self.nearby } else { &self.results };
        if rows.is_empty() {
            ui.label(t(if query || cluster { "s_atlas_empty" } else { "s_atlas_no_sites" }));
            return;
        }
        let mut chosen = if query && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            rows.first().copied()
        } else {
            None
        };
        let row_height =
            (ui.text_style_height(&TextStyle::Body) + ui.text_style_height(&TextStyle::Small) + 10.).max(44.);
        egui::ScrollArea::vertical()
            .id_salt(("atlas-places", &self.search_key, cluster))
            .max_height(max_height)
            .show_rows(ui, row_height, rows.len(), |ui, range| {
                for n in range {
                    let i = rows[n];
                    let o = &self.objects[i];
                    let parent = o.parent.map_or(o.system.as_str(), |j| self.objects[j].name.as_str());
                    let detail = format!("{} · {}", o.kind, parent);
                    let selected = Some(i) == self.selected;
                    if ui
                        .push_id(i, |ui| {
                            let button = egui::Button::selectable(selected, "");
                            let response = ui.add_sized([ui.available_width(), row_height], button);
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    selected,
                                    format!("{} · {}", o.name, detail),
                                )
                            });
                            let line = |text: &str, style| {
                                egui::WidgetText::from(text).into_galley(
                                    ui,
                                    Some(egui::TextWrapMode::Truncate),
                                    (response.rect.width() - 16.).max(1.),
                                    style,
                                )
                            };
                            let name = line(&o.name, TextStyle::Body);
                            let context = line(&detail, TextStyle::Small);
                            let pos =
                                response.rect.left_center() + vec2(8., -(name.size().y + context.size().y + 2.) / 2.);
                            let second = pos + vec2(0., name.size().y + 2.);
                            let painter = ui.painter_at(response.rect);
                            painter.galley(pos, name, ui.visuals().text_color());
                            painter.galley(second, context, ui.visuals().weak_text_color());
                            response.on_hover_text(format!("{} · {} · {}", o.name, o.system, o.key))
                        })
                        .inner
                        .clicked()
                    {
                        chosen = Some(i);
                    }
                }
            });
        if let Some(i) = chosen {
            let query = std::mem::take(&mut self.query);
            self.choose(i, true, now);
            self.query = query;
        }
    }
}
