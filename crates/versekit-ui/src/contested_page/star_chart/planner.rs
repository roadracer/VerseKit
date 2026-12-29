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
    pub(super) fn planned(&mut self) -> std::sync::Arc<[usize]> {
        if self.plan.start != self.start
            || self.plan.finish != self.finish
            || self.plan.stops != self.stops
            || self.plan.avoid != self.avoid
        {
            let path = self.itinerary();
            let blocks: Vec<_> = path.windows(2).map(|p| self.obstruction(p[0], p[1])).collect();
            let mut sum = 0.;
            let mut excluded = Vec::new();
            for (n, pair) in path.windows(2).enumerate() {
                let (a, b) = (&self.objects[pair[0]], &self.objects[pair[1]]);
                // Inter-system gates have unrelated coordinate frames.
                if a.system != b.system {
                    continue;
                }
                let anchor = |o: &Object| matches!(o.kind.as_str(), "JumpPoint" | "OM" | "Manmade");
                if blocks[n].is_some() || !anchor(a) || !anchor(b) {
                    excluded.push((n + 1).to_string());
                    continue;
                }
                sum += distance(a.pos, b.pos) / 1e9;
            }
            let qt_gm = (sum.is_finite() && sum > 0.).then_some(sum);
            let mut chain = path.iter().map(|&i| self.objects[i].system.as_str()).collect::<Vec<_>>();
            chain.dedup();
            let missing = if path.is_empty() && self.start.is_some() && self.finish.is_some() {
                let points = self.start.into_iter().chain(self.stops.iter().copied()).chain(self.finish);
                points.clone().zip(points.skip(1)).find(|&(a, b)| self.gates(a, b).is_empty())
            } else {
                None
            };
            self.plan = Plan {
                chain: chain.join("  →  ").to_uppercase(),
                missing,
                start: self.start,
                finish: self.finish,
                stops: self.stops.clone(),
                avoid: self.avoid.clone(),
                path: path.into(),
                blocks,
                qt_gm,
                excluded: excluded.join(", "),
            };
        }
        self.plan.path.clone()
    }

    pub(super) fn fuel(&self) -> Option<(f64, f64)> {
        let (tank, rate) = *self.drives.get(self.ship.as_ref()?)?;
        let amount = self.plan.qt_gm? * rate;
        let percent = amount / tank * 100.;
        (amount.is_finite() && amount > 0. && percent.is_finite() && percent > 0.).then_some((amount, percent))
    }

    pub(super) fn manual_percent(&self) -> Option<f64> {
        let range = self.range_gm.trim().replace(',', ".").parse::<f64>().ok()?;
        let percent = self.plan.qt_gm? / range * 100.;
        (percent.is_finite() && percent > 0.).then_some(percent)
    }

    pub(super) fn summary(&mut self, ui: &mut Ui, now: f64) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(&self.plan.chain);
            if let (Some(a), Some(b)) = (self.start, self.finish) {
                if ui.link(&self.objects[a].name).clicked() {
                    self.choose(a, true, now);
                }
                ui.label("→");
                if ui.link(&self.objects[b].name).clicked() {
                    self.choose(b, true, now);
                }
            }
            if !self.plan.excluded.is_empty() {
                ui.colored_label(
                    crate::color(current().gold),
                    format!("{} {}", t("s_atlas_excluded"), self.plan.excluded),
                );
            }
            if let Some(gm) = self.plan.qt_gm {
                ui.strong(tf("s_atlas_qt_distance", &[("0", gm.into())]));
                ui.label(t("s_atlas_range"));
                ui.add(egui::TextEdit::singleline(&mut self.range_gm).desired_width(80.).char_limit(12));
                if !self.range_gm.trim().is_empty() {
                    if let Some(percent) = self.manual_percent() {
                        ui.colored_label(
                            if percent > 100. { Color32::LIGHT_RED } else { crate::color(current().accent) },
                            format!("≈ {percent:.1}% · {}", t("s_atlas_manual")),
                        );
                    } else {
                        ui.colored_label(Color32::LIGHT_RED, t("s_atlas_bad_range"));
                    }
                    return;
                }
            }
            if let Some((amount, percent)) = self.fuel() {
                ui.colored_label(
                    if percent > 100. { Color32::LIGHT_RED } else { crate::color(current().accent) },
                    tf(
                        "s_atlas_qt_fuel",
                        &[
                            ("0", amount.into()),
                            ("1", percent.into()),
                            ("2", self.ship.as_deref().unwrap_or_default().into()),
                        ],
                    ),
                );
                ui.small(t("s_atlas_stock"));
            } else {
                ui.small(t(if self.plan.qt_gm.is_none() {
                    "s_atlas_qt_unknown"
                } else if self.ship.is_none() {
                    "s_atlas_no_ship"
                } else if self.pending.is_some() {
                    "s_atlas_qt_loading"
                } else {
                    "s_atlas_no_drive"
                }));
            }
        });
    }
}
