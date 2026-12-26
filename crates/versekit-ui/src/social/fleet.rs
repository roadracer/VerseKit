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

fn gauges(ui: &mut Ui, metrics: Option<&Value>) {
    if let Some(m) = metrics {
        for (field, label, tint) in [
            ("shields", "Щиты", egui::Color32::from_rgb(44, 139, 170)),
            ("hull", "Корпус", egui::Color32::from_rgb(42, 130, 100)),
        ] {
            if let Some(value) = m[field].as_u64() {
                ui.small(format!("{label} · {value} %"));
                ui.add(egui::ProgressBar::new(value as f32 / 100.0).desired_height(4.0).fill(tint));
            }
        }
    }
}

impl Operations {
    pub(super) fn fleet_map(&mut self, ui: &mut Ui, room: &Value, theme: &str, demo: bool) {
        let members = list(room, "members");
        ui.horizontal_wrapped(|ui| {
            ui.strong("Условная схема");
            ui.small(format!(
                "На связи · {} из {}",
                members.iter().filter(|s| flag(s, "online")).count(),
                members.len()
            ));
        });
        let ships = vessels(room, &self.live, demo);
        if ships.is_empty() {
            self.fleet_ship.clear();
            ui.small("Корабли ещё не назначены");
        }
        let count = if ui.available_width() >= 320.0 { 2 } else { 1 };
        const PAGE_SIZE: usize = 6;
        let pages = ships.len().div_ceil(PAGE_SIZE);
        self.fleet_page = self.fleet_page.min(pages.saturating_sub(1));
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui.add_enabled(self.fleet_page > 0, egui::Button::new("‹")).clicked() {
                    self.fleet_page -= 1;
                }
                ui.label(format!("{} / {}", self.fleet_page + 1, pages));
                if ui.add_enabled(self.fleet_page + 1 < pages, egui::Button::new("›")).clicked() {
                    self.fleet_page += 1;
                }
            });
        }
        let visible = ships.chunks(PAGE_SIZE).nth(self.fleet_page).unwrap_or_default();
        if let Some(first) = visible.first()
            && !visible.iter().any(|v| v.key == self.fleet_ship)
        {
            self.fleet_ship = first.key.clone();
        }
        for row in visible.chunks(count) {
            ui.columns(count, |cols| {
                for (v, col) in row.iter().zip(cols) {
                    let stroke = if self.fleet_ship == v.key {
                        col.visuals().selection.stroke
                    } else {
                        col.visuals().widgets.noninteractive.bg_stroke
                    };
                    let frame = egui::Frame::group(col.style()).stroke(stroke).show(col, |ui| {
                        ui.set_width(ui.available_width());
                        crate::desk::fleet_picture(ui, v.class, theme);
                        ui.add(egui::Label::new(egui::RichText::new(model_name(v.class)).strong()).truncate());
                        let crew = v.crew.iter().map(|s| txt(s, "name")).collect::<Vec<_>>().join(", ");
                        ui.add(egui::Label::new(egui::RichText::new(&crew).small()).truncate());
                        ui.scope(|ui| {
                            let line = ui.text_style_height(&egui::TextStyle::Small);
                            ui.set_min_height(2.0 * (line + 4.0) + 3.0 * ui.spacing().item_spacing.y);
                            if v.pilot.is_some_and(|m| m["shields"].is_u64() || m["hull"].is_u64()) {
                                gauges(ui, v.pilot);
                            } else {
                                ui.small("Нет телеметрии");
                            }
                        });
                    });
                    if col.interact(frame.response.rect, col.scope_id().with(&v.key), egui::Sense::click()).clicked() {
                        self.fleet_ship = v.key.clone();
                    }
                }
            });
        }
        let unassigned = members
            .iter()
            .filter(|s| {
                !s["ship"].is_string() && !ships.iter().any(|v| v.crew.iter().any(|other| other["id"] == s["id"]))
            })
            .map(|s| txt(s, "name"))
            .collect::<Vec<_>>();
        if !unassigned.is_empty() {
            ui.small(format!("Без корабля · {}", unassigned.join(", ")));
        }
    }

    pub(super) fn fleet_details(&self, ui: &mut Ui, room: &Value, demo: bool) {
        if let Some(v) = vessels(room, &self.live, demo).into_iter().find(|v| v.key == self.fleet_ship) {
            ui.group(|ui| {
                ui.small("Выбранный корабль");
                ui.heading(model_name(v.class));
                gauges(ui, v.pilot);
                for s in &v.crew {
                    let m = readings(&self.live, room, txt(s, "id"), demo);
                    let seat = m.and_then(|v| v["role"].as_str()).unwrap_or(txt(s, "role"));
                    ui.label(format!(
                        "{} · {} · {}",
                        txt(s, "name"),
                        role(seat),
                        if flag(s, "online") { "На связи" } else { "Нет связи" }
                    ));
                    let line = metrics_line(m, v.class, txt(s, "place"));
                    if !line.is_empty() {
                        ui.small(line);
                    }
                }
            });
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
