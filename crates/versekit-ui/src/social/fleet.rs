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

use super::{Operations, Ui, Value, flag, list, live::Live, metrics_line, model_name, readings, role, txt};
use versekit_core::language::{Arg, t, tf};

use versekit_core::outfit::{ARMOR, Outfit, armor_class};

struct Vessel<'a> {
    key: String,
    class: &'a str,
    crew: Vec<&'a Value>,
    pilot: Option<&'a Value>,
}

/// Older snapshots can contain telemetry without a separate presence bit.
/// Demo frames can retain old readings. Live polls expire independently of the slower room snapshot.
fn member_reading<'a>(live: &'a Live, room: &'a Value, member: &Value, demo: bool) -> Option<&'a Value> {
    if demo && member["online"] == false {
        return None;
    }
    readings(live, room, txt(member, "id"), demo)
}

fn vessels<'a>(room: &'a Value, live: &'a Live, demo: bool) -> Vec<Vessel<'a>> {
    let members = list(room, "members");
    let metrics = |s: &Value| member_reading(live, room, s, demo);
    let mut result = Vec::new();
    for (id, model) in room["ships"].as_object().into_iter().flatten() {
        let mut crew: Vec<_> = members
            .iter()
            .filter(|s| s["ship"].as_str() == Some(id.as_str()) && metrics(s).is_none_or(|m| m["seat"] != "foot"))
            .collect();
        let pilot = crew.iter().copied().filter_map(metrics).find(|m| m["role"] == "pilot").or_else(|| {
            crew.iter().copied().find_map(|s| metrics(s).filter(|m| m["role"].is_null() && txt(s, "role") == "pilot"))
        });
        let mut reports = crew.iter().copied().filter_map(metrics).filter_map(|m| m["ship"].as_str());
        let consensus = reports.next().filter(|first| reports.all(|other| other.eq_ignore_ascii_case(first)));
        let class = pilot.and_then(|m| m["ship"].as_str()).or(consensus).or_else(|| model.as_str()).unwrap_or_default();
        // A manual assignment can outlive a transfer to another ship.
        let original = crew.len();
        crew.retain(|member| {
            metrics(member).and_then(|m| m["ship"].as_str()).is_none_or(|s| s.eq_ignore_ascii_case(class))
        });
        if original == 0 || !crew.is_empty() {
            result.push(Vessel { key: format!("room:{id}"), class, crew, pilot });
        }
    }
    for member in members {
        if result.iter().any(|v| v.crew.iter().any(|s| s["id"] == member["id"])) {
            continue;
        }
        if let Some(pilot) = metrics(member)
            && pilot["seat"] != "foot"
            && (pilot["role"] == "pilot"
                || member["ship"].is_string()
                || matches!(pilot["seat"].as_str(), Some("ship" | "vehicle" | "turret")))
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

/// Location is always the reporting member's own live metric.
fn live_place(metrics: Option<&Value>) -> Option<&str> {
    metrics?.get("place")?.as_str().filter(|p| !p.is_empty())
}

pub(super) fn member_outfit(metrics: Option<&Value>) -> Outfit {
    let Some(slots) = metrics.filter(|m| m["seat"] == "foot").and_then(|m| m["armor"].as_array()) else {
        return Outfit::default();
    };
    if slots.len() != ARMOR.len() {
        return Outfit::default();
    }
    let classes: Vec<_> = ARMOR
        .into_iter()
        .zip(slots)
        .filter_map(|(slot, class)| Some((slot, class.as_str().filter(|s| armor_class(s))?)))
        .collect();
    Outfit::of(&classes)
}

struct Object<'a> {
    quantum: bool,
    outfit: Outfit,
    key: String,
    class: Option<&'a str>,
    title: String,
    crew: String,
    place: String,
    alerts: Alerts,
    note: String,
}

fn scene_objects<'a>(ships: &[Vessel<'a>], room: &'a Value, live: &'a Live, demo: bool) -> Vec<Object<'a>> {
    let mut objects: Vec<_> = ships
        .iter()
        .map(|v| {
            let mut crew = Vec::new();
            let mut places = Vec::new();
            let mut alerts = Alerts::default();
            let mut notes = Vec::new();
            let mut quantum = false;
            for s in &v.crew {
                let m = member_reading(live, room, s, demo);
                let who = name(s, m);
                quantum |= in_quantum(m);
                crew.push(who);
                if let Some(place) = live_place(m) {
                    places.push(if v.crew.len() == 1 { place.to_owned() } else { format!("{who} · {place}") });
                }
                let mut personal = Alerts::default();
                personal.include(m);
                if personal.count() > 0 {
                    alerts.include(m);
                    notes.push(format!("{} · {}", name(s, m), personal.detail()));
                }
            }
            Object {
                quantum,
                key: v.key.clone(),
                outfit: Outfit::default(),
                class: Some(v.class),
                title: model_name(v.class),
                crew: crew.join(", "),
                place: places.join(" / "),
                alerts,
                note: notes.join("\n"),
            }
        })
        .collect();
    for m in list(room, "members") {
        let reading = member_reading(live, room, m, demo);
        if ships.iter().any(|v| v.crew.iter().any(|s| s["id"] == m["id"])) {
            continue;
        }
        let mut alerts = Alerts::default();
        alerts.include(reading);
        objects.push(Object {
            key: format!("member:{}", txt(m, "id")),
            quantum: in_quantum(reading),
            outfit: member_outfit(reading),
            class: None,
            title: name(m, reading).to_owned(),
            crew: member_status(m, reading, None),
            place: live_place(reading).unwrap_or_default().into(),
            alerts,
            note: if alerts.count() > 0 {
                format!("{} · {}", name(m, reading), alerts.detail())
            } else {
                String::new()
            },
        });
    }
    objects
}

fn in_quantum(m: Option<&Value>) -> bool {
    m.is_some_and(|m| m["quantum"] == true && matches!(m["seat"].as_str(), Some("ship" | "turret")))
}

fn member_status(member: &Value, m: Option<&Value>, class: Option<&str>) -> String {
    if m.is_none() && !flag(member, "online") {
        return t("hk_party_no_contact");
    }
    if m.is_none() {
        return t("hk_party_no_feed");
    }
    let seat = m.and_then(|m| m["seat"].as_str());
    let foot = seat == Some("foot");
    if foot {
        "FPS".into()
    } else if in_quantum(m) {
        t("hk_party_quantum")
    } else if seat == Some("turret") || m.is_some_and(|m| m["role"] == "gunner") {
        t("hk_party_turret")
    } else if let Some(class) = m.and_then(|m| m["ship"].as_str()).or(class) {
        model_name(class)
    } else if seat == Some("vehicle") {
        t("hk_party_vehicle")
    } else if seat == Some("ship") {
        t("sd_art_gelb")
    } else {
        "—".into()
    }
}

fn percent(value: Option<&Value>, field: &str) -> String {
    value.and_then(|v| v[field].as_u64()).map_or_else(|| "—".into(), |n| format!("{n}%"))
}

fn row_text(ui: &Ui, rect: egui::Rect, text: &str, color: egui::Color32, end: bool) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = rect.width().max(1.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    let x = if end { rect.right() - galley.size().x } else { rect.left() };
    ui.painter_at(rect).galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
}

const ALARMS: [(&str, &str, &str); 4] = [
    ("hit", "hk_party_hit", "hk_party_hit_detail"),
    ("missile", "s_wr_art_missile", "hk_party_missile_detail"),
    ("radar", "he_art_radar", "hk_party_radar_detail"),
    ("injured", "hk_party_injured", "hk_party_injury_detail"),
];

#[derive(Default, Copy, Clone)]
struct Alerts([bool; 4]);

impl Alerts {
    fn include(&mut self, metrics: Option<&Value>) {
        if let Some(m) = metrics {
            let aboard = matches!(m["seat"].as_str(), Some("ship" | "vehicle" | "turret"));
            for (i, (key, _, _)) in ALARMS.iter().enumerate() {
                let valid = if *key == "injured" { m["health"].as_u64().is_some_and(|h| h <= 100) } else { aboard };
                self.0[i] |= valid && m[*key] == true;
            }
        }
    }

    fn count(self) -> usize {
        self.0.iter().filter(|v| **v).count()
    }

    fn columns(width: f32) -> usize {
        ((width / 56.0) as usize).clamp(1, ALARMS.len())
    }

    #[cfg(test)]
    fn height(self, width: f32) -> f32 {
        self.count().div_ceil(Self::columns(width)) as f32 * 15.0
    }

    fn paint(self, ui: &Ui, rect: egui::Rect) {
        let active: Vec<_> = ALARMS.iter().zip(self.0).filter_map(|(alarm, on)| on.then_some(alarm)).collect();
        for (row, group) in active.chunks(Self::columns(rect.width())).enumerate() {
            let w = rect.width() / group.len() as f32;
            for (col, (_, label, _)) in group.iter().enumerate() {
                let cell = egui::Rect::from_min_size(
                    rect.min + egui::vec2(w * col as f32, row as f32 * 15.0),
                    egui::vec2(w, 15.0),
                );
                caption(ui, cell, &t(label), ui.visuals().warn_fg_color);
            }
        }
    }

    fn effects(self, painter: &egui::Painter, pic: egui::Rect, phase: f32, shield: bool) {
        let c = pic.center();
        let r = pic.width().min(pic.height()) * 0.42;
        let tint = egui::Color32::from_rgb;
        if self.0[0] {
            let color = if shield { tint(88, 209, 255) } else { tint(255, 137, 61) };
            if shield {
                painter.add(egui::Shape::ellipse_stroke(
                    c,
                    egui::vec2(r * 1.25, r) * (0.72 + phase * 0.28),
                    egui::Stroke::new(2.0, color),
                ));
            } else {
                for n in 0..8 {
                    let dir = egui::Vec2::angled(n as f32 * std::f32::consts::TAU / 8.0);
                    painter.line_segment(
                        [c + dir * r * (0.2 + phase * 0.5), c + dir * r * (0.4 + phase * 0.6)],
                        egui::Stroke::new(2.0, color),
                    );
                }
            }
        }
        if self.0[2] {
            for x in [-1.0, 1.0] {
                for y in [-1.0, 1.0] {
                    let corner = c + egui::vec2(x, y) * r * (1.0 - phase * 0.35);
                    let stroke = egui::Stroke::new(2.0, tint(255, 188, 58));
                    painter.line_segment([corner, corner - egui::vec2(x * r * 0.3, 0.0)], stroke);
                    painter.line_segment([corner, corner - egui::vec2(0.0, y * r * 0.3)], stroke);
                }
            }
        }
        if self.0[1] {
            let head = c + egui::vec2(r, -r) * (1.0 - phase);
            painter.line_segment([head, head + egui::vec2(r, -r) * 0.45], egui::Stroke::new(2.0, tint(255, 108, 58)));
            painter.circle_filled(head, 3.0, tint(255, 224, 145));
        }
        if self.0[3] {
            let arm = r * (0.25 + phase * 0.16);
            let stroke = egui::Stroke::new(3.0, tint(255, 93, 104));
            for delta in [egui::vec2(arm, 0.0), egui::vec2(0.0, arm)] {
                painter.line_segment([c - delta, c + delta], stroke);
            }
        }
    }

    fn detail(self) -> String {
        ALARMS.iter().zip(self.0).filter(|(_, on)| *on).map(|((_, _, name), _)| t(name)).collect::<Vec<_>>().join(" · ")
    }
}

/// Equal slots read left-to-right. The last row is centred independently.
struct Formation {
    columns: usize,
    count: usize,
    width: f32,
    row_height: f32,
    alert_space: f32,
}

impl Formation {
    fn new(count: usize, available: egui::Vec2, max_alerts: usize, places: bool) -> Self {
        let width = available.x.max(1.0);
        let height = available.y.max(1.0);
        // A slot needs two captions and a small gap. Below 48 points the
        // hologram becomes hard to distinguish; only then allow scrolling.
        const MIN_ROW: f32 = 88.0;
        let max_columns = ((width / 84.0).floor() as usize).clamp(1, count);
        let mut best = Self { columns: 1, count, width, row_height: height, alert_space: 0.0 };
        let mut best_overflow = f32::INFINITY;
        let mut best_picture = 0.0;
        for columns in 1..=max_columns {
            let rows = count.div_ceil(columns) as f32;
            let alert_space =
                (max_alerts.div_ceil(Alerts::columns(width / columns as f32)) + usize::from(places)) as f32 * 15.0;
            let minimum = MIN_ROW + alert_space;
            let row_height = (height / rows).max(minimum);
            let overflow = (rows * minimum - height).max(0.0);
            let candidate = Self { columns, count, width, row_height, alert_space };
            let picture = candidate.picture_size().y;
            if overflow < best_overflow || (overflow == best_overflow && picture > best_picture) {
                best = candidate;
                best_overflow = overflow;
                best_picture = picture;
            }
        }
        best
    }

    fn picture_size(&self) -> egui::Vec2 {
        let height = (self.width / self.columns as f32 * 0.90 * 0.78).min(self.row_height - 40.0 - self.alert_space);
        egui::vec2(height / 0.78, height)
    }

    fn height(&self) -> f32 {
        self.row_height * self.count.div_ceil(self.columns) as f32
    }

    fn slot(&self, index: usize, origin: egui::Pos2) -> egui::Rect {
        let row = index / self.columns;
        let in_row = self.columns.min(self.count - row * self.columns);
        let width = self.width / self.columns as f32;
        let x = (self.width - width * in_row as f32) * 0.5 + width * (index % self.columns) as f32;
        egui::Rect::from_min_size(
            origin + egui::vec2(x, row as f32 * self.row_height),
            egui::vec2(width, self.row_height),
        )
    }
}

pub(super) fn caption(ui: &Ui, rect: egui::Rect, text: &str, color: egui::Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::TextStyle::Small.resolve(ui.style()), color);
    job.wrap.max_width = rect.width().max(1.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    let at = rect.center() - galley.size() * 0.5;
    ui.painter_at(rect).galley(at, galley, color);
}

fn roster_click(ui: &Ui, response: &egui::Response) -> bool {
    if response.has_focus() {
        if response.gained_focus() && !ui.clip_rect().contains_rect(response.rect) {
            response.scroll_to_me(None);
        }
        ui.painter().rect_stroke(
            response.rect,
            2,
            egui::Stroke::new(2., ui.visuals().strong_text_color()),
            egui::StrokeKind::Inside,
        );
    }
    let clicked = response.clicked()
        && (response.clicked_by(egui::PointerButton::Primary) || ui.clip_rect().contains(response.rect.center()));
    if clicked {
        ui.ctx().data_mut(|d| d.insert_temp(crate::desk::roster_selected(), true));
    }
    clicked
}

impl Operations {
    pub(super) fn roster(&mut self, ui: &mut Ui, room: &Value, demo: bool) {
        let members = list(room, "members");
        let ships = vessels(room, &self.live, demo);
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("hk_party_roster"));
            ui.small(tf(
                "hk_party_online_count",
                &[
                    (
                        "0",
                        Arg::from(
                            members
                                .iter()
                                .filter(|s| flag(s, "online") || member_reading(&self.live, room, s, demo).is_some())
                                .count(),
                        ),
                    ),
                    ("1", Arg::from(members.len())),
                ],
            ));
        });
        let width = ui.available_width().max(200.0);
        let font = egui::TextStyle::Small.resolve(ui.style());
        let percent_width = ui.painter().layout_no_wrap("100%".into(), font, ui.visuals().text_color()).size().x;
        // Reserve both cell insets and a pixel of rounding for each percentage.
        let numeric = ((percent_width.ceil() + 5.0) / width).min(0.21);
        let health = 1.0 - numeric.max(0.173);
        let shield = health - numeric.max(0.14);
        let hull = shield - numeric.max(0.152);
        let columns = [0.0, hull * (0.235 / 0.535), hull, shield, health, 1.0];
        let cell = |r: egui::Rect, i: usize| {
            egui::Rect::from_min_max(
                egui::pos2(r.left() + columns[i] * width + 2.0, r.top()),
                egui::pos2(r.left() + columns[i + 1] * width - 2.0, r.bottom()),
            )
        };
        let (header, _) = ui.allocate_exact_size(egui::vec2(width, 16.0), egui::Sense::hover());
        for (i, title) in
            [t("s_mu_sort_name"), t("status"), t("hk_party_hull_col"), t("kat_unter_schild"), t("hk_party_health_col")]
                .iter()
                .enumerate()
        {
            row_text(ui, cell(header, i), title, ui.visuals().weak_text_color(), i >= 2);
        }
        let space = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut health_font = egui::TextStyle::Body.resolve(ui.style());
        if ui.painter().layout_no_wrap("100%".into(), health_font.clone(), ui.visuals().text_color()).size().x
            > cell(header, 4).width()
        {
            health_font = egui::TextStyle::Small.resolve(ui.style());
        }
        for member in members {
            let id = txt(member, "id");
            let m = member_reading(&self.live, room, member, demo);
            let vessel = ships.iter().find(|v| v.crew.iter().any(|s| s["id"] == member["id"]));
            let foot = m.is_some_and(|v| v["seat"] == "foot");
            let status = member_status(member, m, vessel.map(|v| v.class));
            let key = vessel.map_or_else(|| format!("member:{id}"), |v| v.key.clone());
            // Keep each target in place when a location, contact or alarm changes.
            let (card, _) = ui.allocate_exact_size(egui::vec2(width, 46.0), egui::Sense::hover());
            let response = ui.interact(card, ui.scope_id().with(("crew", id)), egui::Sense::click());
            let mut r = card;
            r.max.y = card.top() + 25.;
            let mut alerts = Alerts::default();
            alerts.include(m);
            let selected = if self.scene_frame.is_some() {
                self.patrol_focus == id
            } else if !demo {
                self.patrol_focus == key
            } else {
                self.fleet_ship == key
            };
            if selected {
                ui.painter().rect_filled(card, 2, ui.visuals().selection.bg_fill);
            }
            if roster_click(ui, &response) {
                if self.scene_frame.is_some() || !demo {
                    Self::toggle_patrol_focus(&mut self.patrol_focus, if demo { id } else { &key });
                }
                self.fleet_ship = key;
            }
            let online = flag(member, "online") || m.is_some();
            let dot = if !online {
                ui.visuals().weak_text_color()
            } else if m.is_none() {
                ui.visuals().warn_fg_color
            } else {
                egui::Color32::from_rgb(103, 201, 158)
            };
            ui.painter().circle_filled(egui::pos2(r.left() + 4.0, r.center().y), 2.5, dot);
            let who = name(member, m);
            let mut first = cell(r, 0);
            first.min.x += 7.0;
            row_text(ui, first, who, ui.visuals().strong_text_color(), false);
            row_text(ui, cell(r, 1), &status, ui.visuals().text_color(), false);
            if !foot && m.is_some() {
                for (i, field) in [(2, "hull"), (3, "shields")] {
                    let source = m.filter(|v| v[field].is_u64()).or(vessel.and_then(|v| v.pilot));
                    let color = match source.and_then(|m| m[field].as_u64()) {
                        Some(0..=34) => ui.visuals().error_fg_color,
                        Some(35..=69) => ui.visuals().warn_fg_color,
                        _ => ui.visuals().strong_text_color(),
                    };
                    row_text(ui, cell(r, i), &percent(source, field), color, true);
                }
            }
            let health = percent(m, "health");
            let hp = m.and_then(|m| m["health"].as_u64()).filter(|v| *v <= 100);
            let critical = hp.is_some_and(|h| h <= 34);
            let injury = demo
                && m.is_some_and(|v| {
                    ["arm", "leg"].iter().any(|key| v[*key].as_f64().is_some_and(|severity| severity > 0.))
                });
            let danger = hp.is_some_and(|h| h < 70) || alerts.count() > 0 || injury;
            let ink = if critical {
                ui.visuals().error_fg_color
            } else if danger {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().strong_text_color()
            };
            let hp_cell = cell(r, 4);
            ui.painter_at(hp_cell).text(
                hp_cell.right_center(),
                egui::Align2::RIGHT_CENTER,
                &health,
                health_font.clone(),
                ink,
            );
            if let Some(h) = hp {
                let track = egui::Rect::from_min_size(
                    hp_cell.left_bottom() - egui::vec2(0., 3.),
                    egui::vec2(hp_cell.width(), 3.),
                );
                ui.painter().rect_filled(track, 1., ui.visuals().widgets.inactive.bg_fill);
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(track.min, egui::vec2(track.width() * h as f32 / 100., 3.)),
                    1.,
                    if danger { ink } else { dot },
                );
            }
            if !demo {
                self.live.row(
                    id,
                    online,
                    m,
                    versekit_core::journal::Fields {
                        fps: status == "FPS",
                        health: health != "—",
                        place: live_place(m).is_some(),
                    },
                );
            }
            ui.painter().hline(card.x_range(), card.bottom(), ui.visuals().widgets.noninteractive.bg_stroke);
            let mut line = card;
            line.min.y = r.bottom();
            line.min.x += 8.;
            let place = live_place(m).unwrap_or("—");
            let alarm = if injury { t("hk_party_injured") } else { alerts.detail() };
            let detail = if danger && !alarm.is_empty() { format!("{alarm} · {place}") } else { place.to_owned() };
            let summary = format!("{who} · {status} · {health} · {detail}");
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
            if danger {
                ui.painter().rect_filled(line, 2, ui.visuals().warn_fg_color.gamma_multiply(0.13));
            }
            row_text(ui, line, &detail, if danger { ui.visuals().warn_fg_color } else { dot }, false);
            response.on_hover_text(format!(
                "{summary} · {}",
                if online { t("hk_party_online") } else { t("hk_party_no_contact") }
            ));
        }
        ui.spacing_mut().item_spacing.y = space;
    }

    pub(super) fn fleet_map(&mut self, ui: &mut Ui, room: &Value, theme: &str, demo: bool) {
        if let Some((step, time)) = self.scene_frame {
            self.patrol_map(ui, room, theme, crate::desk::patrol_elapsed(step, time), &room["preview_metrics"]);
            return;
        }
        let ships = vessels(room, &self.live, demo);
        if !demo {
            let objects = scene_objects(&ships, room, &self.live, false);
            let mut cards = Vec::new();
            let mut metrics = serde_json::json!({});
            for obj in objects {
                let vessel = ships.iter().find(|v| v.key == obj.key);
                let member_id = obj.key.strip_prefix("member:");
                let member = list(room, "members").iter().find(|s| Some(txt(s, "id")) == member_id);
                let raw = vessel
                    .and_then(|v| v.pilot)
                    .or_else(|| member.and_then(|s| member_reading(&self.live, room, s, false)));
                let mut m = raw.cloned().unwrap_or_else(|| serde_json::json!({}));
                if let Some(class) = obj.class {
                    m["ship"] = serde_json::json!(class);
                }
                m["quantum"] = serde_json::json!(obj.quantum);
                m["place"] = serde_json::json!(obj.place);
                for ((key, _, _), active) in ALARMS.iter().zip(obj.alerts.0) {
                    m[*key] = serde_json::json!(active);
                }
                let online = if let Some(v) = vessel {
                    v.crew.iter().any(|s| flag(s, "online") || member_reading(&self.live, room, s, false).is_some())
                } else {
                    member.is_some_and(|s| flag(s, "online")) || raw.is_some()
                };
                m["no_feed"] = serde_json::json!(raw.is_none() && vessel.is_none());
                let title = if vessel.is_some() && !obj.crew.is_empty() { &obj.crew } else { &obj.title };
                cards.push(serde_json::json!({"id":obj.key,"name":title,"online":online,"alert_details":obj.note}));
                metrics[&obj.key] = m;
            }
            if cards.is_empty() {
                ui.small(t("hk_party_empty_roster"));
                return;
            }
            let height = if self.patrol_focus.is_empty() {
                ui.available_height().max(cards.len().div_ceil(2) as f32 * 110.0)
            } else {
                ui.available_height()
            }
            .max(1.0);
            let state = serde_json::json!({"members":cards});
            egui::ScrollArea::vertical().id_salt("live-party-map").show(ui, |ui| {
                let width = ui.available_width();
                ui.allocate_ui(egui::vec2(width, height), |ui| {
                    self.patrol_map(ui, &state, theme, ui.input(|s| s.time), &metrics)
                });
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("hk_party_hologram"));
            ui.small(tf("hk_party_ship_count", &[("0", Arg::from(ships.len()))]));
        });
        let objects = scene_objects(&ships, room, &self.live, demo);
        if objects.is_empty() {
            ui.small(t("hk_party_empty_roster"));
            return;
        }
        let index = objects.iter().position(|o| o.key == self.fleet_ship).unwrap_or(0);
        self.fleet_ship.clone_from(&objects[index].key);
        let height = ui.available_height().max(1.0);
        egui::ScrollArea::vertical().id_salt("fleet-rows").auto_shrink([false, false]).show(ui, |ui| {
            let max_alerts = objects.iter().map(|o| o.alerts.count()).max().unwrap_or(0);
            let places = objects.iter().any(|o| !o.place.is_empty());
            let layout = Formation::new(objects.len(), egui::vec2(ui.available_width(), height), max_alerts, places);
            let (area, _) = ui.allocate_exact_size(egui::vec2(layout.width, layout.height()), egui::Sense::hover());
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
            for (i, Object { key, class, title, crew, place, alerts, note, outfit, quantum }) in
                objects.iter().enumerate()
            {
                let mut slot = layout.slot(i, area.min);
                let mut scale = 1.0;
                let mut picture = layout.picture_size();
                let reduced = versekit_core::motion::reduced();
                if let Some((step, time)) = self.scene_frame
                    && matches!(step, 1 | 10)
                {
                    let mut progress = if reduced { 1.0 } else { (time as f32 / 2.0).clamp(0.0, 1.0) };
                    if step == 10 {
                        progress = 1.0 - progress;
                    }
                    if i == 0 {
                        let shift = (progress * 2.0).min(1.0);
                        let solo = Formation::new(1, area.size(), max_alerts, places);
                        let from = solo.slot(0, area.min);
                        slot = egui::Rect::from_min_max(from.min.lerp(slot.min, shift), from.max.lerp(slot.max, shift));
                        picture = solo.picture_size() * (1.0 - shift) + picture * shift;
                    } else {
                        scale = (progress * 2.0 - 1.0).max(0.0);
                        if scale < 0.02 {
                            continue;
                        }
                    }
                }
                if !ui.is_rect_visible(slot) {
                    continue;
                }
                let egui::Vec2 { x: w, y: h } = picture;
                let at = slot.center() - egui::vec2(0.0, 15.0 + layout.alert_space * 0.5);
                let pic = egui::Rect::from_center_size(at, egui::vec2(w, h) * scale);
                if self.fleet_ship == *key {
                    painter.add(egui::Shape::ellipse_stroke(
                        pic.center() + egui::vec2(0.0, h * 0.22),
                        egui::vec2(w * 0.53, h * 0.26),
                        egui::Stroke::new(1.2, tint),
                    ));
                }
                let clock = self.scene_frame.map_or_else(|| ui.input(|s| s.time), |(_, time)| time);
                let phase = if reduced { 0.5 } else { (clock * 1.4).fract() as f32 };
                let level = if reduced { 1.0 } else { 0.62 + 0.38 * (clock * 6.0).cos() };
                let damage = if alerts.0[0] && class.is_some() {
                    if self.scene_frame.is_some_and(|(step, _)| step == 2) {
                        Some(crate::desk::FleetDamage::Shield(level))
                    } else {
                        Some(crate::desk::FleetDamage::Hull(level))
                    }
                } else if alerts.0[3] && class.is_none() && self.scene_frame.is_some_and(|(step, _)| step == 8) {
                    Some(crate::desk::FleetDamage::SimulatedWounds(level, 0.0))
                } else {
                    None
                };
                crate::desk::fleet_picture(ui, pic, key, *class, outfit, theme, damage);
                if alerts.count() > 0 {
                    if !reduced && self.scene_frame.is_none() {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                    }
                    alerts.effects(&painter, pic, phase, self.scene_frame.is_some_and(|(step, _)| step == 2));
                }
                let label = |offset| {
                    egui::Rect::from_min_size(
                        egui::pos2(slot.left(), pic.bottom() + offset),
                        egui::vec2(slot.width(), 15.0),
                    )
                };
                let color = if *key == self.fleet_ship { tint } else { ui.visuals().strong_text_color() };
                if *quantum && class.is_some() {
                    caption(ui, label(0.0), &format!("{} · {title}", t("hk_party_quantum")), color);
                } else {
                    caption(ui, label(0.0), title, color);
                }
                caption(ui, label(15.0), crew, ui.visuals().weak_text_color());
                if !place.is_empty() {
                    caption(ui, label(30.0), place, ui.visuals().text_color());
                }
                alerts.paint(ui, label(if places { 45.0 } else { 30.0 }));
                if ui
                    .interact(slot, ui.scope_id().with(key), egui::Sense::click())
                    .on_hover_text(format!("{title} · {crew}\n{place}\n{note}").trim_end())
                    .clicked()
                {
                    self.fleet_ship.clone_from(key);
                }
            }
        });
    }

    pub(super) fn fleet_details(&self, ui: &mut Ui, room: &Value, demo: bool) {
        if let Some(v) = vessels(room, &self.live, demo).into_iter().find(|v| v.key == self.fleet_ship) {
            ui.small(t("hk_party_selected_ship"));
            ui.strong(model_name(v.class));
            let metrics = metrics_line(v.pilot, v.class, "");
            if !metrics.is_empty() {
                ui.small(metrics);
            }
            for s in v.crew {
                let m = member_reading(&self.live, room, s, demo);
                ui.horizontal_wrapped(|ui| {
                    ui.label(name(s, m));
                    ui.small(role(m.and_then(|r| r["role"].as_str()).unwrap_or(txt(s, "role"))));
                });
            }
        } else if let Some(id) = self.fleet_ship.strip_prefix("member:")
            && let Some(s) = list(room, "members").iter().find(|s| s["id"] == id)
        {
            let m = member_reading(&self.live, room, s, demo);
            ui.strong(name(s, m));
            ui.small(tf(
                "hk_party_status_health",
                &[("0", Arg::from(member_status(s, m, None))), ("1", Arg::from(percent(m, "health")))],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fleet_quantum_follows_crew_reports_and_expires_with_the_snapshot() {
        let now = std::time::Instant::now();
        let mut live = Live::default();
        let room = json!({"ships":{"s":"DRAK_Cutter"},"members":[
            {"id":"p","ship":"s","role":"pilot"},{"id":"g","ship":"s","role":"gunner"}]});
        for (remaining, travel, expected) in [(8, true, true), (8, false, false), (0, true, false)] {
            let mut m = json!({"seat":"turret","missile":true});
            if travel {
                m["quantum"] = json!(true);
            }
            live.receive(&json!({"members":{"g":{"remaining":remaining,"metrics":m}}}), now, now);
            let ships = vessels(&room, &live, false);
            let objects = scene_objects(&ships, &room, &live, false);
            assert_eq!(objects[0].quantum, expected);
            assert_eq!(objects[0].alerts.count(), usize::from(remaining > 0));
            let status = member_status(&room["members"][1], live.metrics("g"), None);
            assert_eq!(status == t("hk_party_quantum"), expected);
        }
        assert!(!in_quantum(Some(&json!({"seat":"foot","quantum":true}))));
    }

    #[test]
    fn live_poll_overrides_old_presence_without_restoring_hidden_fields() {
        let now = std::time::Instant::now();
        let mut live = Live::default();
        let room = json!({"preview_metrics":{"a":{"place":"old","health":5}}});
        let member = json!({"id":"a","online":false});
        live.receive(&json!({"members":{"a":{"remaining":5,"metrics":{"seat":"foot","health":91}}}}), now, now);
        for who in [&member, &json!({"id":"a"})] {
            let m = member_reading(&live, &room, who, false);
            assert_eq!(member_status(who, m, None), "FPS");
            assert_eq!(percent(m, "health"), "91%");
            assert_eq!(live_place(m), None);
        }
        assert!(member_reading(&live, &room, &member, true).is_none());
        live.receive(&json!({"members":{"a":{"remaining":0,"metrics":{"health":91}}}}), now, now);
        assert!(member_reading(&live, &room, &member, false).is_none());
        assert_eq!(member_status(&json!({"id":"a"}), None, None), t("hk_party_no_contact"));
    }

    #[test]
    fn roster_has_one_target_for_the_injured_member_and_ignores_offline_metrics() {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut ops = Operations::default();
        ops.preview_frame(Some((10, 0.)));
        let mut room = ops.data["room"].take();
        room["preview_metrics"]["Arden"] = json!({"health":1,"place":"stale place","injured":true});
        let mut harness = Harness::builder()
            .with_size(egui::vec2(460., 530.))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_context_setup(crate::install)
            .build_ui_state(move |ui, ops: &mut Operations| ops.roster(ui, &room, true), ops);
        harness.run_steps(2);
        {
            let mut rows = harness.query_all_by(|n| n.label().is_some_and(|s| s.contains("Nova") && s.contains("52%")));
            let row = rows.next().expect("injured crew member");
            assert!(rows.next().is_none(), "no duplicate alert row");
            row.click();
        }
        harness.run_steps(2);
        assert_eq!(harness.state().patrol_focus, "Nova");
        assert!(harness.query_all_by(|n| n.label().is_some_and(|s| s.contains("stale place"))).next().is_none());
    }

    #[test]
    fn formation_centres_each_row_and_preserves_readable_height() {
        for (w, h) in [(96.0, 210.0), (576.0, 800.0), (596.0, 872.0), (1100.0, 290.0)] {
            for n in [1, 2, 5, 6, 12] {
                let grid = Formation::new(n, egui::vec2(w, h), 0, false);
                let slots: Vec<_> = (0..n).map(|i| grid.slot(i, egui::Pos2::ZERO)).collect();
                for row in slots.chunks(grid.columns) {
                    assert!((row[0].left() + row.last().unwrap().right() - w).abs() < 0.01);
                }
                for (i, slot) in slots.iter().enumerate() {
                    assert!(slot.height() >= 87.99 && slot.bottom() <= grid.height() + 0.01);
                    assert!(
                        slots[..i].iter().all(
                            |other| slot.intersect(*other).width() < 0.01 || slot.intersect(*other).height() < 0.01
                        )
                    );
                }
                if n == 6 && (570.0..600.0).contains(&w) {
                    assert_eq!(grid.columns, 2);
                }
                if w == 96.0 && n > 2 {
                    assert!(grid.height() > h);
                }
            }
        }
    }

    #[test]
    fn adding_and_removing_members_resizes_models_to_the_available_panel() {
        let window = egui::vec2(596.0, 800.0);
        let sizes = [1, 2, 6, 12, 6, 2, 1].map(|count| {
            let grid = Formation::new(count, window, 0, false);
            assert!((grid.height() - window.y).abs() < 0.01);
            grid.picture_size().y
        });
        assert!(sizes[0] > sizes[1] && sizes[1] > sizes[2] && sizes[2] > sizes[3]);
        assert_eq!(sizes[0..3], [sizes[6], sizes[5], sizes[4]]);
        let narrow = Formation::new(6, egui::vec2(200.0, 285.0), 0, false);
        assert_eq!(narrow.columns, 2);
        assert_eq!(narrow.height(), 285.0);
        assert!(narrow.picture_size().y >= 48.0);
        let crowded = Formation::new(12, egui::vec2(200.0, 285.0), 0, false);
        assert!(crowded.height() > 285.0 && crowded.picture_size().y >= 48.0);
    }

    #[test]
    fn fleet_alarm_details_keep_each_crew_members_events_separate() {
        let room = json!({"ships":{"one":"Hurricane"},"members":[
            {"id":"a","name":"Pilot","ship":"one"},{"id":"b","name":"Gunner","ship":"one"}],
            "preview_metrics":{"a":{"seat":"ship","role":"pilot","missile":true,"hit":true},
                               "b":{"seat":"turret","role":"gunner","health":48,"injured":true}}});
        let live = Live::default();
        let ships = vessels(&room, &live, true);
        let object = scene_objects(&ships, &room, &live, true).remove(0);
        assert_eq!(object.alerts.0, [true, true, false, true]);
        let lines: Vec<_> = object.note.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("Pilot") && lines[0].contains(&t(ALARMS[1].2)) && lines[0].contains(&t(ALARMS[0].2))
        );
        assert!(lines[1].starts_with("Gunner") && lines[1].contains(&t(ALARMS[3].2)));
    }

    #[test]
    fn simultaneous_alerts_fit_below_captions_and_require_real_context() {
        let mut alerts = Alerts::default();
        alerts.include(Some(&json!({"hit":true,"missile":true,"radar":true,"injured":true})));
        assert_eq!(alerts.count(), 0);
        alerts.include(Some(&json!({"seat":"ship","hit":true,"missile":true,"radar":true})));
        alerts.include(Some(&json!({"seat":"foot","health":84,"injured":true})));
        assert_eq!(alerts.count(), 4);
        for width in [84.0, 200.0, 596.0] {
            let grid = Formation::new(6, egui::vec2(width, 285.0), alerts.count(), true);
            let slot = grid.slot(0, egui::Pos2::ZERO);
            assert!(grid.picture_size().y + 45.0 + alerts.height(slot.width()) <= slot.height());
        }
    }

    #[test]
    fn locations_belong_to_the_reporting_member_in_a_ship_and_on_foot() {
        let room = super::super::sample::snapshot()["room"].clone();
        let live = Live::default();
        let ships = vessels(&room, &live, true);
        let objects = scene_objects(&ships, &room, &live, true);
        let place = |key| objects.iter().find(|o| o.key == key).unwrap().place.as_str();
        assert_eq!(place("room:b"), "Arden · Yela");
        assert_eq!(place("member:Rook"), "Lorville");
        assert_eq!(place("member:Vale"), "");
        assert!(scene_objects(&vessels(&room, &live, false), &room, &live, false).iter().all(|o| o.place.is_empty()));
    }

    #[test]
    fn member_status_uses_the_reported_seat_without_a_known_class() {
        use versekit_core::language::{Choice, set_thread_language};
        set_thread_language(Choice::Ru);
        let member = json!({"online":true});
        assert_eq!(member_status(&member, Some(&json!({"seat":"vehicle"})), None), "Техника");
        assert_eq!(member_status(&member, Some(&json!({"seat":"ship"})), None), "Корабль");
        assert_eq!(member_status(&member, None, Some("DRAK_Cutter")), "Нет данных");
        assert_eq!(member_status(&json!({"online":false}), None, None), "Нет связи");
        set_thread_language(Choice::Auto);
    }

    #[test]
    fn unassigned_gunner_and_assigned_walker_each_have_one_personal_display() {
        use versekit_core::language::{Choice, set_thread_language};
        set_thread_language(Choice::Ru);
        let room = json!({"ships":{"assigned":"Gladius"},"members":[
            {"id":"a","name":"Walker","ship":"assigned"},{"id":"b","name":"Gunner"}],"preview_metrics":{
            "a":{"seat":"foot","health":84,"injured":true,"place":"Lorville"},
            "b":{"seat":"turret","missile":true,"place":"Yela"}}});
        let live = Live::default();
        let ships = vessels(&room, &live, true);
        let objects = scene_objects(&ships, &room, &live, true);
        let personal: Vec<_> = objects
            .iter()
            .filter(|o| o.class.is_none())
            .map(|o| (o.title.as_str(), o.crew.as_str(), o.place.as_str(), o.alerts.0))
            .collect();
        assert_eq!(
            personal,
            [
                ("Walker", "FPS", "Lorville", [false, false, false, true]),
                ("Gunner", "На турели", "Yela", [false, true, false, false]),
            ]
        );
        assert!(ships.iter().all(|v| v.crew.is_empty()));
        set_thread_language(Choice::Auto);
    }

    #[test]
    fn fleet_live_classes_override_assignments_and_follow_transfers() {
        let mut room = json!({"ships":{"s":"Old"},"members":[
            {"id":"a","ship":"s"},{"id":"b","ship":"s"},{"id":"c"}],"preview_metrics":{
            "a":{"seat":"turret","ship":"AEGS_Gladius"},
            "c":{"seat":"vehicle","ship":"TMBL_Cyclone"}}});
        let live = Live::default();
        let ships = vessels(&room, &live, true);
        assert_eq!(ships[0].class, "AEGS_Gladius");
        assert_eq!(ships[0].crew.len(), 2);
        assert_eq!(ships[1].class, "TMBL_Cyclone");
        room["preview_metrics"]["b"] = json!({"role":"pilot","seat":"ship","ship":"DRAK_Cutter"});
        let ships = vessels(&room, &live, true);
        assert_eq!(ships[0].class, "DRAK_Cutter");
        assert_eq!(ships[0].crew.len(), 1);
        assert_eq!(ships[1].class, "AEGS_Gladius");
        assert_eq!(ships[1].crew[0]["id"], "a");
    }

    #[test]
    fn fleet_armor_follows_each_member_until_removed_or_expired() {
        use versekit_core::outfit::Slot;
        let mut live = Live::default();
        let now = std::time::Instant::now();
        let room = json!({"members":[{"id":"a"},{"id":"b"},{"id":"old"}]});
        for (helmet, ttl) in [(Some("visor_a"), 8), (Some("visor_b"), 8), (None, 8), (Some("visor_c"), 0)] {
            let mut a = json!({"seat":"foot"});
            if helmet.is_some() {
                a["armor"] = json!([null, null, null, null, helmet, null]);
            }
            live.receive(
                &json!({"members":{
                    "a":{"remaining":ttl,"metrics":a},
                    "b":{"remaining":8,"metrics":{"seat":"foot","armor":[null,"core",null,null,null,null]}},
                    "old":{"remaining":8,"metrics":{"seat":"foot"}}
                }}),
                now,
                now,
            );
            let scene = scene_objects(&[], &room, &live, false);
            assert_eq!(scene[0].outfit.class(Slot::Helmet), helmet.filter(|_| ttl > 0));
            assert_eq!(scene[1].outfit.class(Slot::Torso), Some("core"));
            assert!(scene[2].outfit.is_empty());
        }
    }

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
