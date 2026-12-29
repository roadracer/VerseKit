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

use super::panel::{AMBER, CYAN, INK, SOFT};
use super::*;

fn rank(name: &str, query: &str) -> u8 {
    if name == query {
        0
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|word| word == query) {
        1
    } else if name.starts_with(query) {
        2
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(query)) {
        3
    } else if name.contains(query) {
        4
    } else {
        5
    }
}

fn highlighted(name: &str, query: &str, font: egui::FontId) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let lower = name.to_lowercase();
    let mut start = 0;
    let mut append = |text: &str, color| {
        job.append(text, 0., egui::TextFormat { font_id: font.clone(), color, ..Default::default() })
    };
    if !query.is_empty() && lower.len() == name.len() {
        for (i, _) in lower.match_indices(query) {
            let end = i + query.len();
            if name.is_char_boundary(i) && name.is_char_boundary(end) {
                append(&name[start..i], INK);
                append(&name[i..end], AMBER);
                start = end;
            }
        }
    }
    append(&name[start..], INK);
    job
}

impl Atlas {
    pub(super) fn turn(&mut self, angle: f64) {
        if let Some((_, target, _)) = self.transition.take() {
            self.camera = target;
        }
        self.camera.yaw += angle;
    }

    pub(super) fn details(&mut self, ui: &mut Ui, now: f64, height: f32) {
        egui::Frame::NONE
            .fill(Color32::from_rgb(7, 19, 28))
            .stroke((1., Color32::from_rgb(40, 80, 93)))
            .inner_margin(egui::Margin::symmetric(16, 10))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("atlas-card")
                    .auto_shrink([false, false])
                    .max_height((height - 22.).max(100.))
                    .show(ui, |ui| {
                        panel::controls(ui);
                        ui.spacing_mut().item_spacing = vec2(8., 6.);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        if self.selected.is_none() && self.start.is_none() && self.finish.is_none() {
                            ui.heading(t("s_atlas_route"));
                            ui.label(t("s_atlas_pick_start"));
                        }
                        self.card(ui, now);
                    });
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
            (rank(&name, &q), name)
        });
    }

    pub(super) fn places(&mut self, ui: &mut Ui, height: f32, now: f64) {
        egui::Frame::NONE
            .fill(Color32::from_rgb(7, 19, 28))
            .stroke((1., Color32::from_rgb(40, 80, 93)))
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                panel::controls(ui);
                ui.spacing_mut().item_spacing = vec2(6., 5.);
                self.place_list(ui, height - 22., now);
            });
    }

    fn place_list(&mut self, ui: &mut Ui, height: f32, now: f64) {
        let bottom = ui.cursor().top() + height;
        let header = ui
            .horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(5., 16.), Sense::hover());
                ui.painter().rect_filled(r, 0., CYAN);
                ui.colored_label(
                    CYAN,
                    egui::RichText::new(t("s_atlas_objects").to_uppercase()).strong().extra_letter_spacing(1.),
                );
            })
            .response
            .rect;
        let field = ui
            .horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(24., 44.), Sense::hover());
                panel::search_icon(ui.painter(), r.center());
                let width = (ui.available_width() - 50.).max(40.);
                let field = ui.add_sized(
                    [width, 44.],
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(t("s_atlas_search"))
                        .desired_width(width)
                        .align(Align2::LEFT_CENTER),
                );
                if !self.query.is_empty()
                    && ui
                        .add_sized([44., 44.], egui::Button::new("×"))
                        .on_hover_text(t("s_atlas_clear_search"))
                        .clicked()
                {
                    self.query.clear();
                    self.nearby.clear();
                    field.request_focus();
                }
                field
            })
            .inner;
        if field.changed() {
            self.nearby.clear();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.nearby.clear();
            self.query.clear();
        }
        let query = !self.query.trim().is_empty();
        let cluster = !self.nearby.is_empty();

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
        ui.painter().text(
            egui::pos2(ui.max_rect().right() - 5., header.center().y),
            Align2::RIGHT_CENTER,
            rows.len(),
            TextStyle::Monospace.resolve(ui.style()),
            CYAN,
        );
        let max_height = (bottom - ui.cursor().top()).max(54.);
        let needle = self.query.trim().to_lowercase();
        if rows.is_empty() {
            ui.label(t(if query || cluster { "s_atlas_empty" } else { "s_atlas_no_sites" }));
            return;
        }
        let mut endpoint = None;
        let mut chosen = if query && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            rows.first().copied()
        } else {
            None
        };
        let row_height =
            (ui.text_style_height(&TextStyle::Body) + ui.text_style_height(&TextStyle::Heading) + 18.).max(60.);
        egui::ScrollArea::vertical()
            .id_salt(("atlas-places", &self.search_key, cluster))
            .max_height(max_height)
            .show_rows(ui, row_height, rows.len(), |ui, range| {
                for n in range {
                    let i = rows[n];
                    let o = &self.objects[i];
                    let parent = o.parent.map_or(o.system.as_str(), |j| self.objects[j].name.as_str());
                    let kind = t(match o.kind.as_str() {
                        "Moon" => "s_atlas_moon",
                        "Planet" => "s_atlas_planet",
                        "JumpPoint" => "s_atlas_gate",
                        "Clinic" => "s_atlas_clinics",
                        "Manmade" => "s_atlas_station",
                        "LandingZone" => "s_atlas_landing",
                        "Outpost" | "ManmadeOutpost" => "s_atlas_outpost",
                        _ => "s_atlas_location",
                    });
                    let detail = format!("{kind} · {parent}");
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
                            let r = response.rect;
                            let painter = ui.painter_at(r);
                            let hot = response.hovered() || response.has_focus();
                            painter.rect_filled(
                                r,
                                0.,
                                if hot {
                                    Color32::from_rgb(21, 67, 85)
                                } else if selected {
                                    Color32::from_rgb(18, 53, 68)
                                } else {
                                    Color32::from_rgb(11, 28, 40)
                                },
                            );
                            painter.line_segment(
                                [r.left_top(), r.left_bottom()],
                                (
                                    if selected { 4. } else { 2. },
                                    if hot || selected { CYAN } else { Color32::from_rgb(49, 81, 93) },
                                ),
                            );
                            let w = (r.width() - 34.).max(1.);
                            let font = TextStyle::Heading.resolve(ui.style());
                            let name = egui::WidgetText::from(highlighted(&o.name, &needle, font)).into_galley(
                                ui,
                                Some(egui::TextWrapMode::Truncate),
                                w,
                                TextStyle::Heading,
                            );
                            let context = egui::WidgetText::from(detail).into_galley(
                                ui,
                                Some(egui::TextWrapMode::Truncate),
                                w,
                                TextStyle::Body,
                            );
                            let pos = r.left_center() + vec2(11., -(name.size().y + context.size().y + 3.) / 2.);
                            let second = pos + vec2(0., name.size().y + 3.);
                            painter.galley(pos, name, INK);
                            painter.galley(second, context, SOFT);
                            painter.text(
                                r.right_center() - vec2(12., 0.),
                                Align2::CENTER_CENTER,
                                if selected { "◆" } else { "›" },
                                TextStyle::Body.resolve(ui.style()),
                                if selected || hot { CYAN } else { SOFT },
                            );
                            if let Some(start) = panel::endpoint_menu(&response, &o.name) {
                                endpoint = Some((i, start));
                            }
                            response.on_hover_text(format!("{} · {} · {}", o.name, o.system, o.key))
                        })
                        .inner
                        .clicked()
                    {
                        chosen = Some(i);
                    }
                }
            });
        if let Some((i, start)) = endpoint {
            self.endpoint(i, start);
        }
        if let Some(i) = chosen {
            let query = std::mem::take(&mut self.query);
            self.choose(i, true, now);
            self.query = query;
        }
    }
}
