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

// Radius measurements (km) and local OM axes for Stanton, from
// https://github.com/Valalol/Star-Citizen-Navigation/blob/5775fd0c4f30e72c946a1dc4ad2b2c2e2926c3b8/Database.json
// MIT License, Copyright (c) 2022 Valalol
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// Pyro radii from VerseTime (GPL-3.0):
// https://github.com/dydrmr/VerseTime/blob/6092b98125d1db6077ba999c2d9bc5ccc3b2ff99/data/bodies.csv
use super::*;

fn pyro_designation(o: &Object) -> Option<&str> {
    let (system, number) = o.name.split_once(' ')?;
    (o.system == "pyro" && system == "Pyro").then_some(number)
}

pub(super) fn dimensions(o: &Object) -> (f64, f64) {
    if !matches!(o.kind.as_str(), "Planet" | "Moon" | "Star") {
        return (0., 0.);
    }
    let (radius, om) = match (o.system.as_str(), o.name.as_str()) {
        ("stanton", "Stanton") => (696000., 0.),
        ("stanton", "Aberdeen") => (274., 402.708),
        ("stanton", "ArcCorp") => (800., 1151.453),
        ("stanton", "Arial") => (344.5, 501.541),
        ("stanton", "Calliope") => (240., 352.246),
        ("stanton", "Cellin") => (260., 380.53),
        ("stanton", "Clio") => (337.17, 489.85),
        ("stanton", "Crusader") => (7450.01, 10758.023),
        ("stanton", "Daymar") => (295., 430.027),
        ("stanton", "Euterpe") => (213., 314.061),
        ("stanton", "Hurston") => (1000., 1436.815),
        ("stanton", "Ita") => (325., 472.454),
        ("stanton", "Lyria") => (223., 328.204),
        ("stanton", "Magda") => (340.83, 494.841),
        ("stanton", "microTech") => (1000., 1439.593),
        ("stanton", "Wala") => (283., 413.056),
        ("stanton", "Yela") => (313., 455.483),
        ("pyro", "Pyro") => (570720., 0.),
        ("pyro", "Monox") => (529.5, 0.),
        ("pyro", "Bloom") => (413.9, 0.),
        ("pyro", "Terminus") => (285., 0.),
        ("pyro", "Ignis") => (393.17, 0.),
        ("pyro", "Vatra") => (365.81, 0.),
        ("pyro", "Adir") => (431., 0.),
        ("pyro", "Fairo") => (392.24, 0.),
        ("pyro", "Fuego") => (465.67, 0.),
        ("pyro", "Vuur") => (452.83, 0.),
        ("pyro", _) => match pyro_designation(o) {
            Some("I") => (411.7, 0.),
            Some("IV") => (321.4, 0.),
            Some("V") => (7812.3, 0.),
            _ => (0., 0.),
        },
        _ => (0., 0.),
    };
    (radius * 1000., om * 1000.)
}

// The local catalogue gives Nyx planet centres but no measured radii.
// Use a schematic globe only for framing and painting, never for navigation.
pub(super) fn display_radius(o: &Object) -> f64 {
    let radius = dimensions(o).0;
    if o.system == "nyx" && o.kind == "Planet" && radius == 0. { 1_000_000. } else { radius }
}

pub(super) fn add_orbits(objects: &mut Vec<Object>) {
    for i in 0..objects.len() {
        let (_, r) = dimensions(&objects[i]);
        if r == 0. {
            continue;
        }
        for (n, axis) in [2, 2, 1, 1, 0, 0].into_iter().enumerate() {
            let mut pos = objects[i].pos;
            pos[axis] += if n % 2 == 0 { r } else { -r };
            let name = format!("{} · OM-{}", objects[i].name, n + 1);
            let j = objects.len();
            objects[i].children.push(j);
            objects.push(Object {
                system: objects[i].system.clone(),
                key: name.clone(),
                search: name.to_lowercase(),
                name,
                kind: "OM".into(),
                parent: Some(i),
                pos,
                children: vec![],
            });
        }
    }
}

// Closest point on the finite segment. Rebase before taking the dot product.
fn crosses(a: [f64; 3], b: [f64; 3], p: [f64; 3], r: f64) -> bool {
    let v: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let vv = v.iter().map(|x| x * x).sum::<f64>();
    if vv == 0. {
        return distance(a, p) < r;
    }
    let u = ((0..3).map(|i| (p[i] - a[i]) * v[i]).sum::<f64>() / vv).clamp(0., 1.);
    distance(std::array::from_fn(|i| a[i] + u * v[i]), p) < r
}

impl Atlas {
    pub(super) fn is_centre(&self, i: usize) -> bool {
        matches!(self.objects[i].kind.as_str(), "Planet" | "Moon" | "Star")
    }
    pub(super) fn obstruction(&self, a: usize, b: usize) -> Option<usize> {
        let (from, to) = (&self.objects[a], &self.objects[b]);
        if from.system != to.system {
            return None;
        }
        // A body record denotes the centre, never a flyable arrival point.
        // This also applies to bodies for which no radius is available.
        if let Some(i) = [a, b].into_iter().find(|&i| self.is_centre(i)) {
            return Some(i);
        }
        self.bodies.iter().copied().chain(self.avoid.iter().copied()).find(|&i| {
            let o = &self.objects[i];
            if o.system != from.system {
                return false;
            }
            let danger = self.avoid.contains(&i);
            let radius = dimensions(o).0;
            let r = if danger { radius + 100_000. } else { radius };
            crosses(from.pos, to.pos, o.pos, r)
        })
    }
    // Expand the visibility graph lazily. Include all known OMs of each
    // blocking body, then minimise total distance across collision-free legs.
    fn detour(&self, a: usize, b: usize) -> Vec<usize> {
        if self.is_centre(a) || self.is_centre(b) || self.obstruction(a, b).is_none() {
            return vec![b];
        }
        let mut nodes = vec![a, b];
        let mut expanded = BTreeSet::new();
        loop {
            let mut costs = vec![f64::INFINITY; nodes.len()];
            let mut prev = vec![0; nodes.len()];
            let mut visited = vec![false; nodes.len()];
            let mut extra = vec![];
            costs[0] = 0.;
            while let Some(i) = (0..nodes.len())
                .filter(|&i| !visited[i] && costs[i].is_finite())
                .min_by(|&i, &j| costs[i].total_cmp(&costs[j]))
            {
                visited[i] = true;
                if i == 1 {
                    let mut path = vec![];
                    let mut k = 1;
                    while k != 0 {
                        path.push(nodes[k]);
                        k = prev[k]
                    }
                    path.reverse();
                    return path;
                }
                for j in 1..nodes.len() {
                    if visited[j] {
                        continue;
                    }
                    let (x, y) = (nodes[i], nodes[j]);
                    if let Some(body) = self.obstruction(x, y) {
                        if expanded.insert(body) {
                            extra.extend(
                                self.objects[body]
                                    .children
                                    .iter()
                                    .copied()
                                    .filter(|&k| self.objects[k].kind == "OM" && !nodes.contains(&k)),
                            );
                        }
                        continue;
                    }
                    let cost = costs[i] + distance(self.objects[x].pos, self.objects[y].pos);
                    if cost < costs[j] {
                        costs[j] = cost;
                        prev[j] = i
                    }
                }
            }
            if extra.is_empty() {
                return vec![b];
            }
            nodes.extend(extra)
        }
    }
    // Keep the requested bodies in the controls. Fly via a known orbital marker
    // near the adjacent legs, never through the centre of a planet.
    pub(super) fn itinerary(&self) -> Vec<usize> {
        let (Some(mut a), Some(b)) = (self.start, self.finish) else { return vec![] };
        let mut waypoints = vec![a];
        for dest in self.stops.iter().copied().chain([b]) {
            let chain = self.gates(a, dest);
            if chain.is_empty() {
                return vec![];
            }
            waypoints.extend(chain.into_iter().skip(1));
            a = dest;
        }
        waypoints.dedup();
        if waypoints.len() < 2 {
            return waypoints;
        }
        for n in 0..waypoints.len() {
            let i = waypoints[n];
            if !self.is_centre(i) {
                continue;
            }
            let neighbours = &waypoints[n.saturating_sub(1)..(n + 2).min(waypoints.len())];
            let cost = |om: usize| {
                neighbours
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| distance(self.objects[om].pos, self.objects[j].pos))
                    .sum::<f64>()
            };
            if let Some(om) = self.objects[i]
                .children
                .iter()
                .copied()
                .filter(|&j| self.objects[j].kind == "OM" && !self.avoid.contains(&j))
                .min_by(|&x, &y| cost(x).total_cmp(&cost(y)))
            {
                waypoints[n] = om;
            }
        }
        waypoints.dedup();
        let mut path = vec![waypoints[0]];
        for pair in waypoints.windows(2) {
            path.extend(self.detour(pair[0], pair[1]));
        }
        path
    }
}

impl Camera {
    pub(super) fn globe(
        &self,
        p: &egui::Painter,
        center: egui::Pos2,
        side: f32,
        o: &Object,
        surfaces: Option<&mut surface::Cache>,
    ) -> bool {
        let r = display_radius(o);
        let px = (r / self.extent) as f32 * side;
        let c = center + self.project(o.pos, side);
        if px < 5. || (o.kind == "Star" && px > side * 4.) || p.clip_rect().distance_to_pos(c) > px {
            return false;
        }
        let tint = match o.name.as_str() {
            name if matches!(name, "Hurston" | "Daymar") || pyro_designation(o) == Some("I") => {
                Color32::from_rgb(227, 152, 90)
            }
            _ if o.system == "nyx" && o.key.eq_ignore_ascii_case("Nyx1") => Color32::from_rgb(183, 166, 218),
            "Bloom" | "microTech" => Color32::from_rgb(104, 207, 189),
            _ if o.kind == "Star" => Color32::from_rgb(255, 200, 100),
            _ => Color32::from_rgb(85, 171, 221),
        };
        let textured = surfaces.is_some_and(|cache| cache.paint(p, &o.name, self, c, px));
        if !textured {
            visual::disk(p, c, px, tint);
        }
        let tint = Color32::from_rgb(148, 216, 239);
        p.circle_stroke(c, px, (1.5, tint.gamma_multiply(0.7)));
        if px < 28. || textured {
            return true;
        }
        // Project meridians and parallels in the body's frame, dim the rear hemisphere.
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        for ring in 0..11 {
            let mut last = None;
            for n in 0..=64 {
                let angle = std::f64::consts::TAU * n as f64 / 64.;
                let (s, c) = angle.sin_cos();
                let (u, v) = (std::f64::consts::PI * (ring as f64 - 8.) / 6.).sin_cos();
                let [x, y, z] = if ring < 6 { [v * c, u * c, s] } else { [v * c, v * s, u] };
                let world = [o.pos[0] + x * r, o.pos[1] + y * r, o.pos[2] + z * r];
                let pos = center + self.project(world, side);
                if let Some(prev) = last {
                    let front = z * cp - (x * sy + y * cy) * sp >= 0.;
                    let (width, color) = if ring == 8 { (1.5, Color32::from_rgb(255, 197, 96)) } else { (1., tint) };
                    p.line_segment([prev, pos], (width, color.gamma_multiply(if front { 0.58 } else { 0.09 })));
                }
                last = Some(pos);
            }
        }
        true
    }
}

impl Atlas {
    pub(super) fn flight_controls(&mut self, ui: &mut Ui, i: usize, now: f64) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("s_atlas_stop")).clicked() {
                self.stops.push(i);
                self.route = true;
            }
            let mut marked = self.avoid.contains(&i);
            if ui.checkbox(&mut marked, t("s_atlas_avoid")).changed() {
                if marked {
                    self.avoid.insert(i);
                } else {
                    self.avoid.remove(&i);
                }
            }
        });
        if self.objects[i].kind == "OM" {
            ui.small(t("s_atlas_direct"));
        }
        ui.collapsing(t("s_atlas_near"), |ui| {
            for medical in [true, false] {
                ui.strong(t(if medical { "s_atlas_clinics" } else { "s_atlas_hubs" }));
                let origin = &self.objects[i];
                let mut nearby: Vec<_> = self
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(j, o)| {
                        *j != i
                            && origin.system == o.system
                            && (if medical {
                                o.kind == "Clinic"
                            } else {
                                o.kind.starts_with("Manmade") || o.kind == "LandingZone"
                            })
                    })
                    .map(|(j, o)| (distance(o.pos, origin.pos), j))
                    .collect();
                let order = |a: &(f64, usize), b: &(f64, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
                if nearby.len() > 3 {
                    nearby.select_nth_unstable_by(3, order);
                    nearby.truncate(3);
                }
                nearby.sort_by(order);
                if nearby.is_empty() {
                    ui.small(t("s_atlas_empty"));
                }
                for (km, j) in nearby {
                    let o = &self.objects[j];
                    if ui.link(format!("{} · {:.1} km", o.name, km / 1000.)).clicked() {
                        self.choose(j, true, now);
                    }
                }
            }
        });
    }
    pub(super) fn mission_controls(&mut self, ui: &mut Ui, now: f64) {
        if self.stops.is_empty() {
            return;
        }
        ui.strong(t("s_atlas_mission"));
        for (n, i) in self.stops.clone().into_iter().enumerate() {
            let mut changed = false;
            ui.push_id(n, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("×").clicked() {
                        self.stops.remove(n);
                        changed = true;
                        return;
                    }
                    if n > 0 && ui.small_button(t("s_atlas_up")).clicked() {
                        self.stops.swap(n, n - 1);
                        changed = true;
                    }
                    if n + 1 < self.stops.len() && ui.small_button(t("s_atlas_down")).clicked() {
                        self.stops.swap(n, n + 1);
                        changed = true;
                    }
                    if ui.link(format!("{}. {}", n + 1, self.objects[i].name)).clicked() {
                        self.choose(i, true, now);
                    }
                })
            });
            if changed {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn system() -> Atlas {
        Atlas::new(parse(br#"{"starmapObjects":[
 {"guid":"a","className":"Stanton1","type":"Planet","name":{"en":"Hurston"},"system":"stanton","position":[10000000000,0,0]},
 {"guid":"b","className":"B","system":"stanton","position":[9998000000,0,0]},
 {"guid":"c","className":"C","system":"stanton","position":[10002000000,0,0]},
 {"guid":"d","className":"D","system":"stanton","position":[10000000000,4000000,0]},
 {"guid":"e","className":"StantonStar","type":"Star","system":"stanton","name":{"en":"Stanton"},"position":[0,0,0]}
 ]}"#).unwrap())
    }
    #[test]
    fn star_chart_focused_hurston_keeps_all_six_markers_outside_the_disk() {
        let mut a = system();
        let body = a.logged("Stanton1").unwrap();
        a.choose(body, true, 0.);
        let camera = a.transition.as_ref().map_or(&a.camera, |(_, target, _)| target);
        let radius = (dimensions(&a.objects[body]).0 / camera.extent) as f32;
        let markers: Vec<_> = a
            .objects
            .iter()
            .filter(|o| o.parent == Some(body) && o.kind == "OM")
            .map(|o| camera.project(o.pos, 1.))
            .collect();
        assert_eq!(markers.len(), 6);
        for (i, p) in markers.iter().enumerate() {
            assert!(p.length() > radius);
            assert!(markers[..i].iter().all(|other| (*p - *other).length() > 0.1));
        }
    }

    #[test]
    fn star_chart_orbit_detour_is_clear_and_stays_in_the_body_frame() {
        let mut a = system();
        let b = a.logged("B").unwrap();
        let c = a.logged("C").unwrap();
        let h = a.logged("Stanton1").unwrap();
        a.start = Some(b);
        a.finish = Some(c);
        assert_eq!(a.obstruction(b, c), Some(h));
        let path = a.itinerary();
        assert!(path.len() > 2);
        assert!(path.windows(2).all(|p| a.obstruction(p[0], p[1]).is_none()));
        let om = &a.objects[path[1]];
        assert_eq!(om.kind, "OM");
        assert_eq!(om.parent, Some(h));
        assert!((distance(om.pos, a.objects[h].pos) - 1436815.).abs() < 0.01);
        assert_eq!(a.logged(&om.name), None);
        let via = a.logged("D").unwrap();
        a.stops.push(via);
        assert_eq!(a.itinerary(), vec![b, via, c]);
        a.avoid.insert(via);
        assert_eq!(a.obstruction(b, via), Some(via));
    }
    #[test]
    fn star_chart_star_blocks_without_an_invented_waypoint() {
        let mut a = system();
        let b = a.logged("B").unwrap();
        let c = a.logged("C").unwrap();
        a.objects[b].pos = [-1e9, 0., 0.];
        a.objects[c].pos = [1e9, 0., 0.];
        assert_eq!(a.obstruction(b, c), a.logged("StantonStar"));
        assert_eq!(a.detour(b, c), vec![c]);
        assert!(!crosses([2., 0., 0.], [3., 0., 0.], [0.; 3], 1.));
    }

    #[test]
    fn star_chart_routes_via_known_oms_and_surface_departures_are_directional() {
        let mut a = system();
        let h = a.logged("Stanton1").unwrap();
        let star = a.logged("StantonStar").unwrap();
        let om5 = a.objects[h].children[4];
        let om6 = a.objects[h].children[5];
        for (start, finish) in [(h, om5), (om5, h), (om5, om5), (h, h)] {
            a.start = Some(start);
            a.finish = Some(finish);
            let path = a.itinerary();
            assert_eq!(path, vec![if start == finish { start } else { om5 }]);
            assert_eq!(a.uses_auto_om(&path), start != finish);
        }
        a.start = Some(om5);
        a.finish = Some(om6);
        a.stops = vec![h];
        let path = a.itinerary();
        assert_eq!(a.stops, vec![h]);
        assert!(!path.contains(&h));
        assert!(path.windows(2).all(|p| a.obstruction(p[0], p[1]).is_none()));
        a.stops = vec![star];
        let path = a.itinerary();
        assert_eq!(path, vec![om5, star, om6]);
        assert!(path.windows(2).all(|p| a.obstruction(p[0], p[1]) == Some(star)));
        a.stops.clear();
        a.start = Some(h);
        a.finish = a.logged("C");
        assert_eq!(a.itinerary(), vec![om5, a.finish.unwrap()]);
        assert_eq!(a.start, Some(h));
        let site = a.logged("C").unwrap();
        a.objects[site].pos = [10001000000., 0., 0.];
        assert_eq!(a.obstruction(site, om5), None);
        assert_eq!(a.obstruction(om6, site), Some(h));
        a.objects[site].pos[0] -= 1.;
        assert_eq!(a.obstruction(site, om5), Some(h));
    }
    #[test]
    fn star_chart_focused_oms_have_separate_pointer_targets() {
        let mut a = system();
        let h = a.logged("Stanton1").unwrap();
        a.choose(h, true, 0.);
        let mut points = vec![Vec2::ZERO];
        for &i in &a.objects[h].children {
            let point = a.camera.project(a.objects[i].pos, 240.);
            assert!(point.length() < 120.);
            assert!(points.iter().all(|other| (point - *other).length() > 24.));
            points.push(point);
        }
        assert_eq!(points.len(), 7);
    }
}
