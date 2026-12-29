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

const SNAPSHOT_AGE: Duration = Duration::from_secs(60);

fn coordinates(text: &str) -> Option<[f64; 3]> {
    if text.len() > 160 {
        return None;
    }
    let mut fields = text.split_ascii_whitespace();
    if fields.next()? != "Coordinates:" {
        return None;
    }
    let mut point = [0.; 3];
    for (value, axis) in point.iter_mut().zip(["x:", "y:", "z:"]) {
        let field = fields.next()?.strip_prefix(axis)?;
        let unsigned = field.strip_prefix('-').unwrap_or(field);
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        let valid = unsigned.split_once('.').map_or_else(|| digits(unsigned), |(a, b)| digits(a) && digits(b));
        if !valid {
            return None;
        }
        *value = field.parse::<f64>().ok()?;
        if !value.is_finite() || value.abs() > 1e13 {
            return None;
        }
    }
    (fields.next().is_none() && point != [0.; 3]).then_some(point)
}

impl Atlas {
    fn live_site(&self, id: &str) -> Option<usize> {
        let i = self.aliases.get(&id.trim().to_ascii_lowercase()).copied().flatten()?;
        let o = &self.objects[i];
        let exact =
            o.key.eq_ignore_ascii_case(id) || o.entity.as_deref().is_some_and(|key| key.eq_ignore_ascii_case(id));
        (exact && o.pos != [0.; 3] && !matches!(o.kind.as_str(), "Star" | "Planet" | "Moon" | "System")).then_some(i)
    }

    fn remove_snapshot(&mut self) {
        let Some((i, _)) = self.snapshot.take() else { return };
        // A pasted point is always the last object. Discard every reference before reusing its index.
        debug_assert_eq!(i + 1, self.objects.len());
        self.objects.pop();
        if self.focus == Some(i) {
            self.hide_logged_view();
            self.focus = None;
            self.camera = Camera::default();
            self.transition = None;
        }
        if self.selected == Some(i) {
            self.selected = None;
        }
        if self.start == Some(i) {
            self.start = None;
            self.manual = false;
        }
        if self.finish == Some(i) {
            self.finish = None;
        }
        self.menu_target = None;
        self.position = None;
        self.stops.retain(|&j| j != i);
        self.nearby.retain(|&j| j != i);
        self.pins.remove(&i);
        self.avoid.remove(&i);
        self.search_key = None;
        self.results.clear();
        self.plan = Plan::default();
        self.preview.clear();
    }

    // A route reversal or a click on a leg can turn the live origin into an
    // ordinary destination or selection. Drop navigation once on entry.
    pub(super) fn enter_streamer(&mut self) {
        self.clear_position();
        self.ship = None;
        self.system = None;
        self.return_system = None;
        self.from_log = false;
        self.selected = None;
        self.focus = None;
        self.camera = Camera::default();
        self.transition = None;
        self.overview_zoom = 1.;
        self.overview_pan = Vec2::ZERO;
        self.menu_target = None;
        self.query.clear();
        self.search_key = None;
        self.results.clear();
        self.nearby.clear();
        self.pins.clear();
        self.avoid.clear();
        self.manual = false;
        self.start = None;
        self.finish = None;
        self.stops.clear();
        self.plan = Plan::default();
        self.preview.clear();
        self.leg = 0;
    }

    pub(super) fn clear_position(&mut self) {
        self.remove_snapshot();
        if !self.manual {
            self.start = None;
        }
        self.position = None;
        self.paste_error = false;
    }

    pub(super) fn position_input(
        &mut self,
        ui: &mut Ui,
        location: &versekit_core::telemetry::ChartLocation,
        streamer: bool,
    ) {
        // Handle explicit game coordinate pastes before a text edit can retain the private payload.
        let paste = ui.input_mut(|input| {
            let at = input.events.iter().position(
                |event| matches!(event, egui::Event::Paste(text) if text.trim_start().starts_with("Coordinates:")),
            )?;
            let egui::Event::Paste(text) = input.events.remove(at) else { return None };
            Some(text)
        });
        if streamer || location.travelling {
            self.clear_position();
            return;
        }
        let root = location.root.as_ref().and_then(|id| self.systems.get(&id.to_ascii_lowercase()));
        let site = location
            .site
            .as_deref()
            .and_then(|key| self.live_site(key))
            .filter(|&i| root.is_none_or(|system| self.objects[i].system == *system));
        let player_system = root.or_else(|| site.map(|i| &self.objects[i].system)).cloned();
        // Browsing another system to pick a destination must keep the original frame.
        if self.snapshot.is_some_and(|(i, at)| {
            at.elapsed() >= SNAPSHOT_AGE
                || location.last_travel.is_some_and(|travel| travel >= at)
                || player_system.as_ref().is_some_and(|system| self.objects[i].system != *system)
        }) {
            self.remove_snapshot();
        }
        let system = match (&self.system, player_system) {
            (Some(view), Some(actual)) if *view != actual => None,
            (_, Some(actual)) => Some(actual),
            (Some(view), None) if !self.from_log && self.systems.contains(view) => Some(view.clone()),
            _ => None,
        };
        if let Some(text) = paste {
            self.paste_error = true;
            if let (Some(system), Some(pos)) = (system, coordinates(&text)) {
                self.remove_snapshot();
                let i = self.objects.len();
                self.objects.push(Object {
                    system,
                    name: t("s_atlas_point"),
                    key: String::new(),
                    entity: None,
                    kind: "Snapshot".into(),
                    pos,
                    parent: None,
                    children: vec![],
                    search: String::new(),
                });
                self.snapshot = Some((i, Instant::now()));
                self.search_key = None;
                self.paste_error = false;
                self.player = true;
            }
        }
        if let Some((_, at)) = self.snapshot {
            ui.ctx().request_repaint_after(SNAPSHOT_AGE.saturating_sub(at.elapsed()));
        }
        self.position = self.snapshot.map(|(i, _)| i).or(site);
        if !self.manual {
            self.start = self.position;
        }
        if self.paste_error {
            ui.colored_label(panel::AMBER, t("s_atlas_wrong_point"));
        } else if self.system.is_some() && self.snapshot.is_none() {
            ui.small(t("s_atlas_paste"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::coordinates;

    #[test]
    fn star_chart_rejects_malformed_coordinate_pastes() {
        for s in [
            "x:1 y:2 z:3",
            "Coordinates: x:1 y:2 z:3 extra",
            "Coordinates: x:NaN y:2 z:3",
            "Coordinates: x:1 y:2 z:1e2",
            "Coordinates: x:0 y:0 z:0",
            "Coordinates: x:10000000000001 y:2 z:3",
            "Coordinates: x:1 z:3 y:2",
        ] {
            assert!(coordinates(s).is_none());
        }
    }
}
