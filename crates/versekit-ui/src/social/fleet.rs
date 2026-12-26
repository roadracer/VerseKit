// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

use super::{Operations, Ui, Value, flag, list, live::Live, metrics_line, model_name, readings, role, txt};

struct Vessel<'a> {
    key: String,
    class: &'a str,
    crew: Vec<&'a Value>,
    pilot: Option<&'a Value>,
}

fn vessels<'a>(room: &'a Value, live: &'a Live, demo: bool) -> Vec<Vessel<'a>> {
    let members = list(room, "members");
    let metrics = |s: &Value| readings(live, room, txt(s, "id"), demo);
    let mut result = Vec::new();
    for (id, model) in room["ships"].as_object().into_iter().flatten() {
        let crew: Vec<_> = members.iter().filter(|s| s["ship"].as_str() == Some(id.as_str())).collect();
        let pilot = crew.iter().copied().filter_map(metrics).find(|m| m["role"] == "pilot").or_else(|| {
            crew.iter().copied().find_map(|s| metrics(s).filter(|m| m["role"].is_null() && txt(s, "role") == "pilot"))
        });
        let class = pilot.and_then(|m| m["ship"].as_str()).or_else(|| model.as_str()).unwrap_or_default();
        result.push(Vessel { key: format!("room:{id}"), class, crew, pilot });
    }
    for member in members.iter().filter(|m| !m["ship"].is_string()) {
        if let Some(pilot) = metrics(member)
            && pilot["role"] == "pilot"
            && let Some(class) = pilot["ship"].as_str()
        {
            result.push(Vessel {
                key: format!("pilot:{}", txt(member, "id")),
                class,
                crew: vec![member],
                pilot: Some(pilot),
            });
        }
    }
    result
}

fn name<'a>(member: &'a Value, m: Option<&'a Value>) -> &'a str {
    m.and_then(|m| m["character"].as_str()).unwrap_or_else(|| txt(member, "name"))
}

fn percent(value: Option<&Value>, field: &str) -> String {
    value.and_then(|v| v[field].as_u64()).map_or_else(|| "—".into(), |n| format!("{n}%"))
}

fn row_text(ui: &Ui, rect: egui::Rect, text: &str, color: egui::Color32, end: bool) {
    let font = egui::FontId::proportional(11.0);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = rect.width().max(1.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    let x = if end { rect.right() - galley.size().x } else { rect.left() };
    ui.painter_at(rect).galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
}

impl Operations {
    pub(super) fn roster(&mut self, ui: &mut Ui, room: &Value, demo: bool) {
        let members = list(room, "members");
        let ships = vessels(room, &self.live, demo);
        ui.horizontal_wrapped(|ui| {
            ui.strong("Состав");
            ui.small(format!("{} из {} на связи", members.iter().filter(|s| flag(s, "online")).count(), members.len()));
        });
        let width = ui.available_width().max(222.0);
        let columns = [0.0, 0.235, 0.535, 0.687, 0.827, 1.0];
        let cell = |r: egui::Rect, i: usize| {
            egui::Rect::from_min_max(
                egui::pos2(r.left() + columns[i] * width + 2.0, r.top()),
                egui::pos2(r.left() + columns[i + 1] * width - 2.0, r.bottom()),
            )
        };
        let (header, _) = ui.allocate_exact_size(egui::vec2(width, 16.0), egui::Sense::hover());
        for (i, title) in ["Имя", "Статус", "Корп.", "Щит", "Здор."].iter().enumerate() {
            row_text(ui, cell(header, i), title, ui.visuals().weak_text_color(), i >= 2);
        }
        let space = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        for member in members {
            let id = txt(member, "id");
            let m = readings(&self.live, room, id, demo);
            let vessel = ships.iter().find(|v| v.crew.iter().any(|s| s["id"] == member["id"]));
            let seat = m.and_then(|m| m["seat"].as_str());
            let foot = seat == Some("foot");
            let status = if foot {
                "FPS".into()
            } else if seat == Some("turret") || m.is_some_and(|m| m["role"] == "gunner") {
                "На турели".into()
            } else if let Some(class) = m.and_then(|m| m["ship"].as_str()).or(vessel.map(|v| v.class)) {
                model_name(class)
            } else if !flag(member, "online") {
                "Нет связи".into()
            } else {
                "—".into()
            };
            let key = if foot { format!("foot:{id}") } else { vessel.map_or_else(String::new, |v| v.key.clone()) };
            let (r, response) = ui.allocate_exact_size(egui::vec2(width, 21.0), egui::Sense::click());
            if !key.is_empty() && key == self.fleet_ship {
                ui.painter().rect_filled(r, 2, ui.visuals().selection.bg_fill);
            }
            if response.clicked() && !key.is_empty() {
                self.fleet_ship = key;
            }
            let online = flag(member, "online");
            let dot =
                if online { egui::Color32::from_rgb(103, 201, 158) } else { egui::Color32::from_rgb(207, 163, 91) };
            ui.painter().circle_filled(egui::pos2(r.left() + 4.0, r.center().y), 2.5, dot);
            let who = name(member, m);
            let mut first = cell(r, 0);
            first.min.x += 7.0;
            row_text(ui, first, who, ui.visuals().strong_text_color(), false);
            row_text(ui, cell(r, 1), &status, ui.visuals().text_color(), false);
            if !foot {
                for (i, field) in [(2, "hull"), (3, "shields")] {
                    let source = m.filter(|v| v[field].is_u64()).or(vessel.and_then(|v| v.pilot));
                    row_text(ui, cell(r, i), &percent(source, field), ui.visuals().text_color(), true);
                }
            }
            row_text(ui, cell(r, 4), &percent(m, "health"), ui.visuals().text_color(), true);
            ui.painter().hline(r.x_range(), r.bottom(), ui.visuals().widgets.noninteractive.bg_stroke);
            response.on_hover_text(format!("{who} · {status} · {}", if online { "На связи" } else { "Нет связи" }));
        }
        ui.spacing_mut().item_spacing.y = space;
    }

    pub(super) fn fleet_map(&mut self, ui: &mut Ui, room: &Value, theme: &str, demo: bool) {
        let ships = vessels(room, &self.live, demo);
        ui.horizontal_wrapped(|ui| {
            ui.strong(room["title"].as_str().unwrap_or("Голограмма пати"));
            ui.small(format!("Корабли · {} · условная схема", ships.len()));
        });
        let mut objects: Vec<_> = ships
            .iter()
            .map(|v| {
                let crew = v
                    .crew
                    .iter()
                    .map(|s| name(s, readings(&self.live, room, txt(s, "id"), demo)))
                    .collect::<Vec<_>>()
                    .join(", ");
                (v.key.clone(), Some(v.class), model_name(v.class), crew)
            })
            .collect();
        for m in list(room, "members") {
            let reading = readings(&self.live, room, txt(m, "id"), demo);
            if reading.is_some_and(|v| v["seat"] == "foot") {
                objects.push((format!("foot:{}", txt(m, "id")), None, name(m, reading).to_owned(), "FPS".into()));
            }
        }
        if objects.is_empty() {
            ui.small("Нет данных о составе");
            return;
        }
        let index = objects.iter().position(|o| o.0 == self.fleet_ship).unwrap_or(0);
        self.fleet_ship.clone_from(&objects[index].0);
        // Keep the number of concurrently displayed models within the renderer's resident model budget.
        let page = index / 7;
        if objects.len() > 7 {
            ui.horizontal(|ui| {
                if ui.add_enabled(page > 0, egui::Button::new("‹")).clicked() {
                    self.fleet_ship.clone_from(&objects[(page - 1) * 7].0);
                }
                ui.small(format!("{}/{}", page + 1, objects.len().div_ceil(7)));
                if ui.add_enabled((page + 1) * 7 < objects.len(), egui::Button::new("›")).clicked() {
                    self.fleet_ship.clone_from(&objects[(page + 1) * 7].0);
                }
            });
        }
        let shown = &objects[page * 7..((page + 1) * 7).min(objects.len())];
        let (area, _) = ui.allocate_exact_size(ui.available_size().max(egui::vec2(1.0, 1.0)), egui::Sense::hover());
        let painter = ui.painter_at(area);
        let center = area.center();
        let size = area.size();
        let tint = ui.visuals().selection.stroke.color;
        let orbit = egui::vec2(size.x * 0.405, size.y * 0.34);
        let line = egui::Stroke::new(1.0, tint.gamma_multiply(0.20));
        for fraction in [0.42, 0.72, 1.0] {
            painter.add(egui::Shape::ellipse_stroke(center, orbit * fraction, line));
        }
        for step in -6..=6 {
            let y = step as f32 * size.y / 14.0;
            for dy in [-1.0, 1.0] {
                painter.line_segment(
                    [
                        center + egui::vec2(-size.x * 0.46, y - dy * size.y * 0.18),
                        center + egui::vec2(size.x * 0.46, y + dy * size.y * 0.18),
                    ],
                    egui::Stroke::new(0.5, tint.gamma_multiply(0.08)),
                );
            }
        }
        let n = shown.len();
        for (i, (key, class, title, crew)) in shown.iter().enumerate() {
            let (at, scale) = if n == 1 {
                (center, 0.72)
            } else if i == 0 {
                (center - egui::vec2(0.0, size.y * 0.20), 0.47)
            } else {
                let fraction = (i - 1) as f32 / (n - 1) as f32;
                let angle = std::f32::consts::TAU * fraction + if n == 2 { std::f32::consts::FRAC_PI_2 } else { 0.0 };
                (
                    center + egui::vec2(size.x * 0.325 * angle.cos(), size.y * (0.14 + 0.27 * angle.sin())),
                    if n < 5 { 0.29 } else { 0.22 },
                )
            };
            let w = (size.x * scale).max(1.0);
            let h = (size.y * scale * 0.72).min(w * 0.78).max(1.0);
            let pic = egui::Rect::from_center_size(at, egui::vec2(w, h));
            if self.fleet_ship == *key {
                painter.add(egui::Shape::ellipse_stroke(
                    pic.center() + egui::vec2(0.0, h * 0.22),
                    egui::vec2(w * 0.53, h * 0.26),
                    egui::Stroke::new(1.2, tint),
                ));
            }
            crate::desk::fleet_picture(ui, pic, *class, theme);
            let labels =
                egui::Rect::from_min_size(egui::pos2(at.x - w * 0.68, pic.bottom()), egui::vec2(w * 1.36, 30.0))
                    .intersect(area);
            let color = if *key == self.fleet_ship { tint } else { ui.visuals().strong_text_color() };
            painter.text(labels.center_top(), egui::Align2::CENTER_TOP, title, egui::FontId::proportional(12.0), color);
            let detail = ui.painter().layout_no_wrap(
                crew.clone(),
                egui::FontId::proportional(10.0),
                ui.visuals().weak_text_color(),
            );
            ui.painter_at(labels).galley(
                egui::pos2(at.x - detail.size().x * 0.5, labels.top() + 14.0),
                detail,
                ui.visuals().weak_text_color(),
            );
            if ui
                .interact(pic.union(labels).intersect(area), ui.id().with(key), egui::Sense::click())
                .on_hover_text(crew)
                .clicked()
            {
                self.fleet_ship.clone_from(key);
            }
        }
    }

    pub(super) fn fleet_details(&self, ui: &mut Ui, room: &Value, demo: bool, me: &str, cmd: &mut Option<Value>) {
        if let Some(v) = vessels(room, &self.live, demo).into_iter().find(|v| v.key == self.fleet_ship) {
            ui.small("Выбранный корабль");
            ui.strong(model_name(v.class));
            let metrics = metrics_line(v.pilot, v.class, "");
            if !metrics.is_empty() {
                ui.small(metrics);
            }
            for s in v.crew {
                let m = readings(&self.live, room, txt(s, "id"), demo);
                ui.horizontal_wrapped(|ui| {
                    ui.label(name(s, m));
                    ui.small(role(m.and_then(|r| r["role"].as_str()).unwrap_or(txt(s, "role"))));
                    if room["leader"] == me && s["id"] != me {
                        super::action(ui, "Исключить", cmd, serde_json::json!({"action":"kick","member":s["id"]}));
                    }
                });
            }
        } else if let Some(id) = self.fleet_ship.strip_prefix("foot:")
            && let Some(s) = list(room, "members").iter().find(|s| s["id"] == id)
        {
            let m = readings(&self.live, room, id, demo);
            ui.strong(name(s, m));
            ui.small(format!("FPS · здоровье {}", percent(m, "health")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn one_vessel_per_assigned_crew_and_per_unassigned_known_pilot() {
        let room = json!({"ships":{"assigned":"Old manual name"},"members":[
            {"id":"b","ship":"assigned","role":"pilot"},{"id":"a","ship":"assigned","role":"gunner"},
            {"id":"c"},{"id":"d"},{"id":"e"}],"preview_metrics":{
            "a":{"role":"pilot","ship":"AEGS_Gladius"},"c":{"role":"pilot","ship":"AEGS_Gladius"},
            "d":{"role":"pilot","ship":"AEGS_Gladius"},"e":{"role":"gunner","ship":"AEGS_Gladius"}}});
        let live = Live::default();
        let shown = vessels(&room, &live, true);
        assert_eq!(
            shown.iter().map(|v| (&*v.key, v.class, v.crew.len())).collect::<Vec<_>>(),
            [("room:assigned", "AEGS_Gladius", 2), ("pilot:c", "AEGS_Gladius", 1), ("pilot:d", "AEGS_Gladius", 1)]
        );
        let real = vessels(&room, &live, false);
        assert_eq!(real.len(), 1);
        assert_eq!(real[0].class, "Old manual name");
    }
}
