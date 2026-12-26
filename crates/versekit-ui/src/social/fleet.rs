// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

use super::{Operations, Ui, Value, flag, list, metrics_line, role, txt};

impl Operations {
    pub(super) fn fleet_map(&mut self, ui: &mut Ui, room: &Value, theme: &str) {
        let members = list(room, "members");
        ui.horizontal(|ui| {
            ui.strong("Условная схема");
            ui.small(format!(
                "На связи · {} из {}",
                members.iter().filter(|s| flag(s, "online")).count(),
                members.len()
            ));
        });
        let Some(ships) = room["ships"].as_object() else { return };
        if !ships.contains_key(&self.fleet_ship) {
            self.fleet_ship = ships.keys().next().cloned().unwrap_or_default();
        }
        if ships.is_empty() {
            ui.small("Корабли ещё не назначены");
        }
        let count = if ui.available_width() >= 320.0 { 2 } else { 1 };
        let items: Vec<_> = ships.iter().collect();
        for row in items.chunks(count) {
            ui.columns(count, |cols| {
                for ((id, model), col) in row.iter().copied().zip(cols) {
                    let name = model.as_str().unwrap_or_default();
                    let crew: Vec<_> = members.iter().filter(|s| s["ship"].as_str() == Some(id.as_str())).collect();
                    let pilot = crew.iter().find(|s| txt(s, "role") == "pilot").copied();
                    let metrics = pilot.and_then(|s| self.live.metrics(txt(s, "id")));
                    let stroke = if &self.fleet_ship == id {
                        col.visuals().selection.stroke
                    } else {
                        col.visuals().widgets.noninteractive.bg_stroke
                    };
                    let frame = egui::Frame::group(col.style()).stroke(stroke).show(col, |ui| {
                        ui.set_width(ui.available_width());
                        crate::desk::fleet_picture(ui, metrics.and_then(|v| v["ship"].as_str()).unwrap_or(name), theme);
                        ui.strong(name);
                        ui.small(format!("Экипаж · {}", crew.len()));
                        let summary = metrics_line(metrics, name, "");
                        ui.small(if summary.is_empty() { "Нет телеметрии" } else { &summary });
                    });
                    if col.interact(frame.response.rect, col.id().with(id), egui::Sense::click()).clicked() {
                        self.fleet_ship = id.clone();
                    }
                }
            });
        }
        let unassigned: Vec<_> = members.iter().filter(|s| !s["ship"].is_string()).map(|s| txt(s, "name")).collect();
        if !unassigned.is_empty() {
            ui.small(format!("Без корабля · {}", unassigned.join(", ")));
        }
    }

    pub(super) fn fleet_details(&self, ui: &mut Ui, room: &Value) {
        if let Some(name) = room["ships"][&self.fleet_ship].as_str() {
            ui.group(|ui| {
                ui.small("Выбранный корабль");
                ui.heading(name);
                for s in list(room, "members").iter().filter(|s| s["ship"].as_str() == Some(self.fleet_ship.as_str())) {
                    let metrics = self.live.metrics(txt(s, "id"));
                    let seat = metrics.and_then(|v| v["role"].as_str()).unwrap_or(txt(s, "role"));
                    ui.label(format!(
                        "{} · {} · {}",
                        txt(s, "name"),
                        role(seat),
                        if flag(s, "online") { "На связи" } else { "Нет связи" }
                    ));
                    let line = metrics_line(metrics, name, txt(s, "place"));
                    if !line.is_empty() {
                        ui.small(line);
                    }
                }
            });
        }
    }
}
