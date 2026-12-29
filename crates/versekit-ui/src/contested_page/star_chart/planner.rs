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
}
