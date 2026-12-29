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

//! The hologram of the ship on its platform and the figure of the player: the sides of the shield, hits, alarms, the
//! start and the landing, the quantum jump, and the hurt parts of the body.

use std::f64::consts::PI;

use super::draw::{
    Alarms, Cx, FIGURE, FN, FT, HOLO, Model, Solid, blend, fit_in, hurt_of, js_round, n1, rect, rgb, severity_color,
    text, text_in, width,
};
use super::state::{BODY, FACE, face, face_keys, shields_up};

/// Where the model goes: what stands before it is behind it.
pub const CUT: &str = "<!--3d-->";

pub type Turned = [f64; 9];

pub fn yaw(a: f64) -> Turned {
    let (s, c) = a.sin_cos();
    [c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c]
}

pub fn mul(a: &Turned, b: &Turned) -> Turned {
    std::array::from_fn(|i| {
        let (y, x) = (i / 3 * 3, i % 3);
        a[y] * b[x] + a[y + 1] * b[x + 3] + a[y + 2] * b[x + 6]
    })
}

pub fn apply(m: &Turned, p: [f64; 3]) -> [f64; 3] {
    [0, 3, 6].map(|i| m[i] * p[0] + m[i + 1] * p[1] + m[i + 2] * p[2])
}

/// The side a model is seen from at first.
pub fn home(kind: &str) -> Turned {
    yaw(if kind == HOLO { 2.2 } else { 0.4 })
}

/// `m` after the player turned it: to the side, over, and around the line of sight.
pub fn turn(m: &Turned, dx: f64, dy: f64, dz: f64) -> Turned {
    let q = mul(&yaw(dx), m);
    let (s, c) = dy.sin_cos();
    let q = mul(&[1.0, 0.0, 0.0, 0.0, c, -s, 0.0, s, c], &q);
    let (s, c) = dz.sin_cos();
    let q = mul(&[c, s, 0.0, -s, c, 0.0, 0.0, 0.0, 1.0], &q);
    // Takes away the error that adds up.
    let unit = |v: [f64; 3]| {
        let long = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        v.map(|x| x / long)
    };
    let a = unit([q[0], q[1], q[2]]);
    let d = a[0] * q[3] + a[1] * q[4] + a[2] * q[5];
    let b = unit(std::array::from_fn(|i| q[3 + i] - d * a[i]));
    let z = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    [a[0], a[1], a[2], b[0], b[1], b[2], z[0], z[1], z[2]]
}

/// How a model stands that nobody turned, at `now` milliseconds.
pub fn resting(kind: &str, now: f64, calm: bool) -> Turned {
    match () {
        () if calm => home(kind),
        () if kind == HOLO => yaw(2.2 + (now / 5000.0).sin() * 0.16),
        () => yaw((now / 4200.0).sin() * 0.55),
    }
}

/// The turn `part` of the way from `a` to `b`, the short way round.
pub fn toward(a: &Turned, b: &Turned, part: f64) -> Turned {
    let back = [a[0], a[3], a[6], a[1], a[4], a[7], a[2], a[5], a[8]];
    let d = mul(b, &back);
    let angle = ((d[0] + d[4] + d[8] - 1.0) / 2.0).clamp(-1.0, 1.0).acos();
    if angle < 1e-4 {
        return *b;
    }
    let mut axis = [d[7] - d[5], d[2] - d[6], d[3] - d[1]];
    if PI - angle < 1e-3 {
        // Half a turn: the axis is in the column with the largest part on the diagonal.
        let at = (0..3).max_by(|i, j| d[i * 4].total_cmp(&d[j * 4])).unwrap_or(1);
        axis = std::array::from_fn(|i| d[i * 3 + at] + f64::from(u8::from(i == at)));
    }
    let long = axis.iter().map(|v| v * v).sum::<f64>().sqrt();
    let [x, y, z] = axis.map(|v| v / long);
    let (s, c) = (angle * part).sin_cos();
    let q = 1.0 - c;
    let step = [
        c + x * x * q,
        x * y * q - z * s,
        x * z * q + y * s,
        y * x * q + z * s,
        c + y * y * q,
        y * z * q - x * s,
        z * x * q - y * s,
        z * y * q + x * s,
        c + z * z * q,
    ];
    mul(&step, a)
}

const SHIP_TILT: [f64; 2] = [0.94, 0.36];

impl Cx<'_> {
    fn own_view(&self, kind: &str) -> Option<Turned> {
        if self.mini { None } else { self.views.get(kind).copied() }
    }

    /// The words over the hologram: how often they blink, and whether they only tell.
    fn banner(&self) -> Option<(String, f64, bool)> {
        let s = self.s;
        match self.threat() {
            "miss" => return Some(("РАКЕТА".into(), 2.0, false)),
            "lock" => return Some(("ЗАХВАТ".into(), 1.2, false)),
            _ => {}
        }
        if s.n("hull") < 35.0 {
            return Some((format!("КОРПУС {} %", js_round(s.n("hull"))), 0.0, false));
        }
        let keys = face_keys(self.faces);
        let lost: Vec<usize> = (0..keys.len()).filter(|k| self.weak(*k, 1.0)).collect();
        if let Some(first) = lost.first() {
            let words = if lost.len() == keys.len() {
                "НЕТ ЩИТОВ".into()
            } else if lost.len() > 1 {
                format!("НЕТ ЩИТА: {} СТОРОНЫ", lost.len())
            } else {
                format!("НЕТ ЩИТА: {}", FACE[*first].1.to_uppercase())
            };
            return Some((words, 0.0, false));
        }
        if s.on("hit") {
            Some(("ПОПАДАНИЕ".into(), 0.0, false))
        } else if s.said("qt") == "охлаждение" {
            Some(("ОХЛАЖДЕНИЕ QT".into(), 0.0, true))
        } else if shields_up(s) && keys.iter().any(|key| !self.watch.on[face(key)] && !s.n(key).is_nan()) {
            Some(("ЩИТЫ ЗАРЯЖАЮТСЯ".into(), 0.0, true))
        } else {
            None
        }
    }

    fn silent(&self, w: f64, h: f64, y0: f64) -> Option<String> {
        if self.on && self.s.link {
            return None;
        }
        let words = if self.on { "Нет связи с игрой" } else { "Игра не запущена" };
        let z = fit_in(words, w - 14.0, 15.0, 9.0, FT, 500);
        Some(text_in(w / 2.0, y0 + (h - y0) / 2.0 + 5.0, words, z, &self.c.mute, "middle", FT, 500))
    }

    pub(super) fn figure(&self, w: f64, h: f64, y0: f64, acc: &str, neck: bool) -> String {
        if let Some(words) = self.silent(w, h, y0) {
            return words;
        }
        let (c, s, below) = (self.c, self.s, h - y0);
        let k = (below / 21.5).min(w / 9.0);
        let (cx, foot) = (w / 2.0, y0 + below / 2.0 + 9.6 * k);
        let turned = self.own_view(FIGURE).unwrap_or_else(|| resting(FIGURE, self.now, self.calm));
        let place = |p: [f64; 3]| {
            let [x, y, z] = apply(&turned, [p[0], p[1] - 9.15, p[2]]);
            (cx + x * k, foot - (y + 9.15) * k + z * k * 0.16)
        };
        let mut g = String::new();
        for m in [1.0, 0.78] {
            g += &format!(
                "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{acc}\" fill-opacity=\".06\" stroke=\"{acc}\" stroke-opacity=\".6\"/>",
                n1(cx),
                n1(foot),
                n1(4.4 * k * m),
                n1(0.95 * k * m)
            );
        }
        match (self.model)(true) {
            Model::Ready(_) => {
                *self.solid.borrow_mut() = Some(Solid {
                    pilot: true,
                    cx,
                    cy: foot,
                    k,
                    rot: mul(&turned, &yaw(PI)),
                    pivot: 9.15,
                    tilt: [1.0, 0.16],
                    sides: 6,
                    gear: 0.0,
                    heat: [0.0; 4],
                    flash: [0.0; 4],
                    parts: s.inj.map(|tier| match tier {
                        0 => [0.0; 3],
                        tier => rgb(&severity_color(c, tier)).map(|v| v / 255.0),
                    }),
                });
                g += CUT;
            }
            Model::Reading => {
                g += &text_in(cx, y0 + below / 2.0, "Загрузка модели", 14.0, &c.mute, "middle", FT, 500);
            }
            Model::Missing => {
                g += &text_in(cx, y0 + below / 2.0, "Нет модели", 14.0, &c.mute, "middle", FT, 500);
            }
        }
        // A mark at each hurt part: its tier is told not only by the colour.
        if !self.mini && k > 9.0 {
            for part in hurt_of(s) {
                let (key, _, x, y) = BODY[part];
                let y = if neck && key == "head" { 15.9 } else { y };
                let (a, b) = place([x, y, 0.0]);
                let color = severity_color(c, s.inj[part]);
                let middle = matches!(key, "torso" | "head");
                let side = if !middle && a < cx { -1.0 } else { 1.0 };
                let off = ((a - cx).abs() + 2.2 * k).max(if key == "head" { 3.4 * k } else { 4.6 * k });
                let e = (cx + side * off).min(w - 24.0).max(24.0);
                let (na, nb) = (n1(a), n1(b));
                g += &format!(
                    "<path d=\"M{na} {nb}L{} {nb}\" stroke=\"{color}\" stroke-width=\"1.4\"/><circle cx=\"{na}\" cy=\"{nb}\" r=\"3\" fill=\"{color}\"/><rect x=\"{}\" y=\"{}\" width=\"34\" height=\"24\" rx=\"4\" fill=\"{}\" stroke=\"{color}\" stroke-width=\"1.6\"/>",
                    n1(e - side * 17.0),
                    n1(e - 17.0),
                    n1(b - 12.0),
                    c.bg
                );
                g += &text_in(e, b + 5.5, &format!("T{}", s.inj[part]), 15.0, &color, "middle", FN, 500);
            }
        }
        g
    }

    fn streaks(&self, w: f64, h: f64, y0: f64, now: f64, acc: &str, front: bool) -> String {
        let mut g = String::from("<g stroke-linecap=\"round\">");
        let ahead = usize::from(front);
        for i in 0..if front { 8usize } else { 20 } {
            let speed = 0.5 + ((i * 37) % 11) as f64 / 14.0;
            let q = (now * speed + i as f64 * 0.618) % 1.0;
            let off = (((i * 53 + ahead * 17) % 100) as f64 / 100.0 - 0.5) * h * 1.5;
            let long = w * (0.08 + speed * 0.14);
            let x = -w * 0.3 + q * w * 1.45;
            let y = y0 + h * 0.5 + off - (x - w / 2.0) * 0.3;
            g += &format!(
                "<path d=\"M{} {}l{} {}\" stroke=\"{}\" stroke-width=\"{}\" opacity=\"{}\"/>",
                n1(x),
                n1(y),
                n1(long),
                n1(-long * 0.3),
                if i % 3 != 0 { acc } else { "#fff" },
                if front { "3" } else { "1.8" },
                n1((q * PI).sin() * if front { 0.9 } else { 0.6 })
            );
        }
        g + "</g>"
    }

    pub(super) fn holo(&self, w: f64, h: f64, y0: f64, acc: &str, neck: bool) -> String {
        if let Some(words) = self.silent(w, h, y0) {
            return words;
        }
        let (c, s) = (self.c, self.s);
        if !s.in_ship() {
            return self.figure(w, h, y0, acc, neck);
        }
        let real = self.now / 1000.0;
        let now = if self.calm { 0.0 } else { real };
        let below = h - y0;
        let cx = w / 2.0;
        let rx = (w * 0.425).min(below * 0.72);
        let (ry, origin) = (rx * 0.36, y0 + below * 0.56);
        // Lower the platform and all its markers together, keeping the ship's pivot and scale.
        // Leave room for the outer rim even in a shallow display.
        let base = (origin + rx * 0.23).min(h - ry * 1.07 - below * 0.05);
        let fx = self.alarms != Alarms::Lamps && !self.mini;
        let (jump, aim) = (s.said("qt") == "в пути", s.said("qt") == "наведение");
        let high = s.n("radarAlt");
        let near = s.said("seat") == "ship" && s.n("alt") > 5.0 && !jump && high < 600.0;
        let threat = if fx { self.threat() } else { "" };
        let lift = if near { (high / 260.0).min(1.0) } else { 0.55 };
        let cy =
            origin - rx * (0.02 + lift * 0.09) + if near || self.calm { 0.0 } else { (now * 1.1).sin() * rx * 0.008 };
        let ell = |m: f64, more: &str| {
            let (a, b) = (n1(rx * m), n1(ry * m));
            format!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"{a}\" ry=\"{b}\" {more}/>", n1(cx), n1(base))
        };
        let model = (self.model)(false);
        let half = if let Model::Ready(half) = model { half } else { [9.0, 3.0, 10.8] };
        let own = self.own_view(HOLO);
        let turned = own.unwrap_or_else(|| resting(HOLO, self.now, self.calm));
        // As large as fits whichever way it is turned: it turns around its own middle, which stays where it is, and
        // keeps its size. No ship fills the corners of its box.
        let far = half.iter().map(|v| v * v).sum::<f64>().sqrt() * 0.82;
        let far = half.iter().fold(far, |far, half| far.max(half * 1.02));
        let steady = origin - rx * (0.02 + 0.55 * 0.09);
        let k = (w * 0.48).min(steady - y0 - 4.0).min(h - 4.0 - steady).max(1.0) / far;
        let place = |p: [f64; 3]| {
            let [x, y, z] = apply(&turned, p);
            (cx + x * k, cy - y * k * SHIP_TILT[0] + z * k * SHIP_TILT[1])
        };
        // The sides of the shield follow the nose; upside down the left and the right change places.
        let nose = (-turned[8]).atan2(-turned[2]);
        let flip = if turned[4] < 0.0 { -1.0 } else { 1.0 };
        let toward = |x: f64, z: f64| {
            if z != 0.0 { if z < 0.0 { nose } else { nose + PI } } else { nose + x * flip * PI / 2.0 }
        };
        let on = |a: f64, r: f64| (cx + rx * r * a.cos(), base + ry * r * a.sin());
        let keys = face_keys(self.faces);
        let (many, up) = (keys.len() > 1, shields_up(s));
        let mut g = String::new();
        if jump {
            g += &self.streaks(w, h, y0, now, acc, false);
        }
        let ground = if threat.is_empty() { acc } else { &c.bad };
        let cover = if threat.is_empty() {
            if jump { 0.03 } else { 0.08 }
        } else {
            n1(0.08 + 0.1 * self.blink(if threat == "miss" { 2.0 } else { 1.2 }))
        };
        g += &ell(0.84, &format!("fill=\"{ground}\" opacity=\"{cover}\""));
        g += &ell(0.62, &format!("fill=\"none\" stroke=\"{acc}\" opacity=\".3\""));
        g += &ell(1.07, &format!("fill=\"none\" stroke=\"{acc}\" opacity=\".35\""));
        if aim {
            let outer = ((h - base - 1.0) / ry).clamp(1.0, 1.6);
            for i in 0..3 {
                let phase = (now * 0.5 + f64::from(i) / 3.0) % 1.0;
                let q = outer - phase * (outer - 1.0);
                let cover = n1(phase * 0.9);
                g += &ell(q, &format!("fill=\"none\" stroke=\"{acc}\" stroke-width=\"1.6\" opacity=\"{cover}\""));
            }
            let n = 48.0;
            let mut i = 0.0;
            while i < n * s.n("spool") / 100.0 {
                let (x, y) = on(-PI / 2.0 + i / n * PI * 2.0, 1.14);
                let r = if rx > 120.0 { 2.4 } else { 1.4 };
                g += &format!("<circle cx=\"{}\" cy=\"{}\" r=\"{r}\" fill=\"{}\"/>", n1(x), n1(y), c.good);
                i += 1.0;
            }
        }
        // The shield: each side loses its own parts.
        let n = 40.0 / keys.len() as f64;
        let mut at = [0.0; 4];
        for key in keys {
            let side = face(key);
            let (_, _, dx, dy) = FACE[side];
            let mid = if many { toward(dx, dy) } else { toward(0.0, -1.0) };
            at[side] = mid;
            let v = if s.n(key).is_nan() { 0.0 } else { s.n(key) };
            let (ghost, wide) = (v.max(self.watch.ghost[side]), PI * 2.0 / keys.len() as f64);
            let fl = if fx { self.flash(side) } else { 0.0 };
            let gone = self.weak(side, 0.5);
            for i in 0..n as usize {
                let i = i as f64;
                let a = mid - wide / 2.0 + (i + 0.12) * wide / n;
                let b = mid - wide / 2.0 + (i + 0.88) * wide / n;
                let rank = if many { ((i + 0.5 - n / 2.0).abs() * 2.0) / n } else { (i * 17.0 % n + 0.5) / n } * 100.0;
                let lit = v > 0.5 && rank > 100.0 - v;
                let lost = !lit && rank > 100.0 - ghost && fl > 0.0;
                let color = if !up {
                    &c.line
                } else if self.weak(side, 50.0) || lost {
                    &c.bad
                } else {
                    acc
                };
                let cover = if lost {
                    0.5 + 0.5 * fl
                } else if lit {
                    0.85
                } else if gone {
                    0.5 + 0.4 * self.blink(1.0)
                } else {
                    0.35
                };
                let points: Vec<String> = [on(a, 1.0), on(b, 1.0), on(b, 0.89), on(a, 0.89)]
                    .iter()
                    .map(|(x, y)| format!("{} {}", n1(*x), n1(*y)))
                    .collect();
                g += &format!(
                    "<path d=\"M{}Z\" fill=\"{}\" stroke=\"{}\" stroke-width=\".8\" opacity=\"{}\"/>",
                    points.join("L"),
                    if lit || lost { color } else { "none" },
                    if gone { &c.bad } else { color },
                    n1(cover)
                );
            }
        }
        if !many && fx && self.flash(0) > 0.0 {
            let fl = self.flash(0);
            let more = format!("fill=\"none\" stroke=\"{}\" stroke-width=\"3\" opacity=\"{}\"", c.bad, n1(fl));
            g += &ell(1.0 + (1.0 - fl) * 0.14, &more);
        }
        // Something is close: the game tells no distance, so the ring is whole and has no number.
        if s.on("near") && fx {
            let o = n1(0.45 + 0.55 * self.blink(1.0));
            g += &ell(0.7, &format!("fill=\"none\" stroke=\"{}\" stroke-width=\"2\" opacity=\"{o}\"", c.warn));
            g += &ell(
                0.78,
                &format!(
                    "fill=\"none\" stroke=\"{}\" stroke-width=\"2.6\" stroke-dasharray=\"1 6\" stroke-linecap=\"round\" opacity=\"{o}\"",
                    c.warn
                ),
            );
        }
        if near && high > 0.5 && high < 260.0 {
            let way = if s.n("vspeed") < -1.0 { -1.0 } else { 1.0 };
            for i in 0..3 {
                let q = ((now * 0.7 * way + f64::from(i) / 3.0) % 1.0 + 1.0) % 1.0;
                let cover = n1((1.0 - q) * 0.9);
                let more = format!("fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\" opacity=\"{cover}\"", c.warn);
                g += &ell(0.2 + q * 0.6, &more);
            }
            for i in 0..12 {
                let i = f64::from(i);
                let q = (now * 1.6 + i * 0.37) % 1.0;
                let (x, y) = (cx + (i - 5.5) * rx * 0.06, cy + (base - cy) * q);
                g += &rect(x, y, 2.0, (rx * 0.04).max(3.0), &c.warn, &format!("opacity=\"{}\"", n1(1.0 - q)));
            }
        }
        if near && high > 0.5 {
            let x = (cx + rx * 1.12).min(w - 26.0);
            g += &format!(
                "<path d=\"M{} {}V{}m-7 0h14\" stroke=\"{}\" stroke-width=\"1.4\" stroke-dasharray=\"4 4\"/>",
                n1(x),
                n1(cy),
                n1(base),
                c.good
            );
            if rx > 90.0 {
                if rx > 170. {
                    g += &text_in(x, cy - 31., "AGL", 12., &c.mute, "middle", FN, 500);
                }
                let said = format!("{} м", js_round(high));
                g += &text_in(x, cy - 8.0, &said, (rx * 0.065).max(12.0), &c.good, "middle", FN, 500);
            }
        }
        if model != Model::Reading && s.on("power") && (s.n("speed") > 5.0 || jump) {
            for e in engines(&s.class) {
                let long = if jump {
                    9.0
                } else {
                    let sway = if self.calm { 0.0 } else { (now * 31.0 + e[0]).sin() * 0.25 };
                    1.2 + (s.n("speed") / 400.0).min(1.0) * 3.6 + sway
                };
                let at = |x: f64, z: f64| {
                    let (x, y) = place([e[0] + x, e[1], e[2] + z]);
                    format!("{},{}", n1(x), n1(y))
                };
                g += &format!(
                    "<path d=\"M{}L{}L{}Z\" fill=\"{}\" opacity=\"{}\"/>",
                    at(-0.6, 0.0),
                    at(0.6, 0.0),
                    at(0.0, long),
                    if jump { "#fff" } else { acc },
                    if jump { "0.8" } else { "0.55" }
                );
            }
        }
        match model {
            Model::Ready(_) => {
                let of = |value: &dyn Fn(usize) -> f64| {
                    let mut out = [0.0; 4];
                    for key in keys {
                        out[face(key)] = value(face(key));
                    }
                    out
                };
                let pulse = 0.55 + 0.45 * self.blink(2.0);
                *self.solid.borrow_mut() = Some(Solid {
                    pilot: false,
                    cx,
                    cy,
                    k,
                    rot: turned,
                    pivot: 0.0,
                    tilt: SHIP_TILT,
                    sides: if many { keys.len() } else { 1 },
                    gear: if s.n("gear").is_nan() { 0.0 } else { s.n("gear") },
                    heat: of(&|side| {
                        if many && up && self.watch.on[side] {
                            ((92.0 - s.n(FACE[side].0)) / 80.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    }),
                    flash: of(&|side| if fx && many { self.flash(side) * pulse } else { 0.0 }),
                    parts: [[0.0; 3]; 6],
                });
                g += CUT;
            }
            Model::Reading => g += &text_in(cx, cy, "Загрузка модели", 14.0, &c.mute, "middle", FT, 500),
            Model::Missing => g += &text_in(cx, cy, "Нет модели", 14.0, &c.mute, "middle", FT, 500),
        }
        if jump {
            g += &self.streaks(w, h, y0, now, acc, true);
        }
        if self.mini {
            return g;
        }
        if !threat.is_empty() {
            let hz = if threat == "miss" { 2.0 } else { 1.2 };
            let b = self.blink(hz);
            let q = if self.calm { 0.0 } else { now * hz % 1.0 };
            let x = rx * (0.86 + 0.12 * (1.0 - q));
            let (y, long) = (x * 0.62, rx * 0.16);
            g += &format!(
                "<g fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" opacity=\"{}\">",
                c.bad,
                if rx > 150.0 { 5 } else { 3 },
                n1(b)
            );
            for (a, d) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                g += &format!(
                    "<path d=\"M{} {}V{}H{}\"/>",
                    n1(cx + a * x),
                    n1(cy + d * (y - long)),
                    n1(cy + d * y),
                    n1(cx + a * (x - long))
                );
            }
            g += "</g>";
            if threat == "miss" {
                g += &ell(
                    1.17,
                    &format!(
                        "fill=\"none\" stroke=\"{}\" stroke-width=\"4\" stroke-dasharray=\"14 9\" stroke-dashoffset=\"{}\" opacity=\"{}\"",
                        c.bad,
                        n1(-now * 40.0),
                        n1(b)
                    ),
                );
                for i in 0..16 {
                    let a = f64::from(i) / 16.0 * PI * 2.0;
                    let t = (now * 1.3 + f64::from(i % 4) * 0.25) % 1.0;
                    let ((ux, uy), (vx, vy)) = (on(a, 1.75 - t * 0.5), on(a, 1.68 - t * 0.5));
                    g += &format!(
                        "<path d=\"M{},{}L{},{}\" stroke=\"{}\" stroke-width=\"3\" opacity=\"{}\"/>",
                        n1(ux),
                        n1(uy),
                        n1(vx),
                        n1(vy),
                        c.bad,
                        n1((t * PI).sin())
                    );
                }
            }
        }
        // The numbers of the sides, their lines to the platform, and where it was hit.
        let big = w > 420.0 && below > 300.0;
        for key in keys {
            let side = face(key);
            let ((px, py), v) = (on(at[side], 1.0), s.n(key));
            let fl = if fx { self.flash(side) } else { 0.0 };
            let bad = self.weak(side, 50.0) || fl > 0.0;
            let color = if !up {
                &c.mute
            } else if bad {
                &c.bad
            } else {
                acc
            };
            if big {
                let (right, low) = if many {
                    [(false, true), (true, false), (true, true), (false, false)][side]
                } else {
                    (false, true)
                };
                let (x, a) = if right { (w - 12.0, -1.0) } else { (12.0, 1.0) };
                let y = if low { h - 62.0 } else { y0 + 66.0 };
                let anchor = if right { "end" } else { "start" };
                let name = if many { FACE[side].1 } else { "Щит" };
                let tx = x + a * 8.0;
                let nw = (width(name, FT, 500) * 14.0).max(52.0);
                let said = match up {
                    true if v.is_nan() => "—".into(),
                    true => format!("{}%", js_round(v)),
                    false => super::state::shield_status(s).to_string(),
                };
                g += &format!(
                    "<path d=\"M{} {}L{} {}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" opacity=\"{}\"/>",
                    n1(tx + a * (nw + 8.0)),
                    y + 30.0,
                    n1(px),
                    n1(py),
                    if fl > 0.0 { 2 } else { 1 },
                    if fl > 0.0 { "1" } else { "0.5" }
                );
                g += &text_in(tx, y + 17.0, name, 14.0, &c.mute, anchor, FT, 500);
                g += &text_in(tx, y + 39.0, &said, 22.0, if bad { &c.bad } else { &c.text }, anchor, FN, 500);
                for i in 0..12 {
                    let i = f64::from(i);
                    let from = x + a * (8.0 + i * 8.0) + if right { -6.0 } else { 0.0 } + 2.0;
                    let lit = up && i < v / 100.0 * 12.0 - 0.01;
                    g += &format!(
                        "<path d=\"M{} {}h5l-2 6h-5Z\" fill=\"{}\"/>",
                        n1(from),
                        y + 46.0,
                        if lit { color } else { &c.dim }
                    );
                }
            }
            if fl > 0.0 && many {
                let (z, d) = (1.0 - fl, (rx * 0.032).max(5.0));
                let left = at[side].cos() < 0.0;
                let (nx, ny) = (n1(px), n1(py));
                g += &format!(
                    "<circle cx=\"{nx}\" cy=\"{ny}\" r=\"{1}\" fill=\"{0}\" opacity=\"{2}\"/><circle cx=\"{nx}\" cy=\"{ny}\" r=\"{3}\" fill=\"none\" stroke=\"{0}\" stroke-width=\"2.5\" opacity=\"{4}\"/>",
                    c.bad,
                    n1(d),
                    n1(0.4 + 0.6 * self.blink(2.0)),
                    n1(d + z * rx * 0.16),
                    n1(fl)
                );
                if rx > 90.0 {
                    let (x, anchor) = if left { (px - d * 2.2, "end") } else { (px + d * 2.2, "start") };
                    g += &text(x, py + 5.0, "Попадание", 14.0, "#ff8f88", anchor);
                }
            }
        }
        if s.on("near") && fx && rx > 90.0 {
            g += &text(cx, base + ry * 0.5 + 5.0, "СБЛИЖЕНИЕ", 14.0, &c.warn, "middle");
        }
        if below > 150.0 {
            let z = fit_in(&s.ship_name, w * 0.6, 26.0, 12.0, FN, 500);
            g += &text_in(cx, y0 + 24.0, &s.ship_name, z, &c.text, "middle", FN, 500);
            if below > 220.0 {
                let z = fit_in(&s.maker, w * 0.5, 14.0, 10.0, FT, 500);
                g += &text_in(cx, y0 + 43.0, &s.maker, z, &c.mute, "middle", FT, 500);
            }
        }
        if fx && let Some((words, hz, calm)) = self.banner() {
            let z = fit_in(&words, w * 0.5, 23.0, 10.0, FN, 500);
            let bw = width(&words, FN, 500) * z + 44.0;
            let by = y0 + if below > 220.0 { 54.0 } else { 8.0 };
            let cover = if hz > 0.0 { n1(self.blink(hz)) } else { 1.0 };
            let ground = if calm { blend(&c.bg, &c.warn, 0.22) } else { "#4a1318".into() };
            g += &format!(
                "<g opacity=\"{cover}\"><path d=\"M{} {by}h{}l10 17l-10 17h{}l-10 -17Z\" fill=\"{ground}\" stroke=\"{}\" stroke-width=\"1.8\"/>{}</g>",
                n1(cx - bw / 2.0 + 10.0),
                n1(bw - 20.0),
                n1(20.0 - bw),
                if calm { &c.warn } else { &c.bad },
                text_in(cx, by + 17.0 + z * 0.36, &words, z, if calm { &c.warn } else { "#ff8f88" }, "middle", FN, 500)
            );
        }
        g
    }
}

/// Where the flames of the engines begin, in the units of the platform. Other models carry no such places.
fn engines(class: &str) -> &'static [[f64; 3]] {
    if class.eq_ignore_ascii_case("AEGS_Gladius") { &[[1.1, 0.0, 9.4], [-1.1, 0.0, 9.4]] } else { &[] }
}
