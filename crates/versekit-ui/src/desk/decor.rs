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

//! The decorations: lines, frames, shapes, fills and labels. Strokes, dashes and steps are given in millimetres.

use std::f64::consts::PI;

use serde_json::Value;

use super::draw::{Alarms, Cx, FN, FT, arc, blend, fit, fit_in, n1, rect, shape_path, text, text_in, width};
use super::state::{Item, dicon};

/// What a decoration starts to say.
pub fn starts_with(t: &str) -> &'static str {
    match t {
        "title" => "Заголовок",
        "tag" => "Метка",
        "section" => "Раздел",
        _ => "",
    }
}

/// A property of a decoration: as the player set it, else as it starts.
pub fn prop<'a>(it: &'a Item, key: &str) -> Option<&'a Value> {
    it.more.get(key).or_else(|| it.def().opts.as_ref()?.get(key))
}

fn poly(points: &[[f64; 2]]) -> String {
    let points: Vec<String> = points.iter().map(|[x, y]| format!("{} {}", n1(*x), n1(*y))).collect();
    format!("M{}Z", points.join("L"))
}

impl Cx<'_> {
    pub(super) fn decor(&self, it: &Item, w: f64, h: f64) -> String {
        let c = self.c;
        let word = |key: &str| prop(it, key).and_then(Value::as_str).unwrap_or("");
        let size = |key: &str| prop(it, key).and_then(Value::as_f64).unwrap_or(0.0);
        let k = self.cell.0.min(self.cell.1) / 10.0;
        let t = it.t.as_str();
        let alarm = it.more.get("react").and_then(Value::as_bool) != Some(false)
            && self.alarms != Alarms::Lamps
            && !self.threat().is_empty();
        let quiet = ["frame", "panel", "grid", "bars", "head", "canopy", "section"].contains(&t);
        let border = it.text("border").filter(|color| !color.is_empty());
        let col = if alarm { &c.bad } else { border.unwrap_or(if quiet { &c.quiet } else { &c.acc }) };
        let label = it.text("label").unwrap_or(starts_with(t));
        let loud = matches!(t, "title" | "tag" | "section");
        let ink = it.text("labelColor").unwrap_or(if loud { &c.text } else { &c.mute });
        let lw = if size("lw") > 0.0 { (size("lw") * k).max(0.6) } else { 0.0 };
        let p = lw / 2.0 + 1.0;
        let id = format!("d{}", if it.id.is_empty() { format!("card{t}") } else { it.id.clone() });
        let (cx, cy, x1, y1) = (w / 2.0, h / 2.0, w - p, h - p);
        let mut defs = String::new();
        let ls = word("ls");
        let dash = match ls {
            "dash" => format!("{} {}", n1(size("dl") * k), n1(size("dg") * k)),
            "dot" => format!("0.01 {}", n1(size("dg") * k + lw)),
            "dashdot" => {
                let gap = n1(size("dg") * k + lw);
                format!("{} {gap} 0.01 {gap}", n1(size("dl") * k))
            }
            _ => String::new(),
        };
        let st = |d: &str| match (lw > 0.0, ls) {
            (false, _) => String::new(),
            (_, "double") => format!(
                "<path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{}\" /><path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" />",
                n1(lw * 3.0),
                c.bg,
                n1(lw)
            ),
            _ => format!(
                "<path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{}\"{}{} />",
                n1(lw),
                if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{dash}\"") },
                if matches!(ls, "dot" | "dashdot") { " stroke-linecap=\"round\"" } else { "" }
            ),
        };
        let end = |kind: &str, x: f64, y: f64, a: f64| {
            let r = lw * 1.4 + k * 0.8;
            let (s, q) = a.sin_cos();
            let at = |u: f64, z: f64| format!("{} {}", n1(x + u * q - z * s), n1(y + u * s + z * q));
            let (ex, ey) = (n1(x - r * q), n1(y - r * s));
            match kind {
                "dot" => format!("<circle cx=\"{ex}\" cy=\"{ey}\" r=\"{}\" fill=\"{col}\"/>", n1(r)),
                "ring" => format!(
                    "<circle cx=\"{ex}\" cy=\"{ey}\" r=\"{}\" fill=\"{}\" stroke=\"{col}\" stroke-width=\"{}\"/>",
                    n1(r),
                    c.bg,
                    n1(lw.max(1.0))
                ),
                "arrow" => format!(
                    "<path d=\"M{}L{}L{}Z\" fill=\"{col}\"/>",
                    at(0.0, 0.0),
                    at(-r * 2.6, r * 1.2),
                    at(-r * 2.6, -r * 1.2)
                ),
                "tick" => format!(
                    "<path d=\"M{}L{}\" stroke=\"{col}\" stroke-width=\"{}\"/>",
                    at(-lw / 2.0, -r * 1.4),
                    at(-lw / 2.0, r * 1.4),
                    n1(lw.max(1.0))
                ),
                _ => String::new(),
            }
        };
        let hatched = |defs: &mut String, gap: f64, wide: f64, color: &str| {
            *defs += &format!(
                "<pattern id=\"{id}h\" width=\"{0}\" height=\"{0}\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\"><rect width=\"{1}\" height=\"{0}\" fill=\"{color}\"/></pattern>",
                n1(gap),
                n1(wide)
            );
            format!("url(#{id}h)")
        };
        let panel = t == "panel";
        let mut fill = |d: &str| {
            let color = it.text("bg").unwrap_or(if panel { &c.pan } else { col });
            let cover = it.number("bgA").unwrap_or(if panel { 0.55 } else { 0.25 });
            let ground = match word("fl") {
                "" | "none" => return String::new(),
                "grad" => {
                    defs += &format!(
                        "<linearGradient id=\"{id}g\"><stop stop-color=\"{color}\"/><stop offset=\"1\" stop-color=\"{color}\" stop-opacity=\"0\"/></linearGradient>"
                    );
                    format!("url(#{id}g)")
                }
                "hatch" => hatched(&mut defs, 4.0 * k, 1.2 * k, color),
                _ => color.to_string(),
            };
            format!("<path d=\"{d}\" fill=\"{ground}\" fill-opacity=\"{cover}\"/>")
        };
        let mid = || {
            if label.is_empty() {
                String::new()
            } else {
                text(cx, cy + 5.0, label, fit(label, w * 0.7, 15.0, 8.0), ink, "middle")
            }
        };
        let said = |x: f64, y: f64, room: f64| {
            if label.is_empty() { String::new() } else { text(x, y, label, fit(label, room, 13.0, 9.0), ink, "start") }
        };
        let ell = |rx: f64, ry: f64| {
            let (a, b, d) = (n1(rx), n1(ry), n1(2.0 * rx));
            format!("M{} {}a{a} {b} 0 1 1 {d} 0a{a} {b} 0 1 1 {} 0Z", n1(cx - rx), n1(cy), n1(-2.0 * rx))
        };
        let r = w.min(h) / 2.0 - p;
        let accent = if alarm { &c.bad } else { border.unwrap_or(&c.acc) };
        let (px, py, bx, by) = (n1(p), n1(p), n1(x1), n1(y1));
        let (e1, e2) = (word("e1"), word("e2"));
        let g = match t {
            "line" | "arrow" if h > w && it.rot() == 0 => {
                st(&format!("M{} 2V{}", n1(cx), n1(h - 2.0)))
                    + &end(e1, cx, 2.0, -PI / 2.0)
                    + &end(e2, cx, h - 2.0, PI / 2.0)
            }
            "line" | "arrow" => {
                let over = if !label.is_empty() && h >= 30.0 {
                    text(4.0, cy - lw / 2.0 - 6.0, label, fit(label, w - 8.0, 13.0, 9.0), ink, "start")
                } else {
                    String::new()
                };
                st(&format!("M2 {}H{}", n1(cy), n1(w - 2.0)))
                    + &end(e1, 2.0, cy, PI)
                    + &end(e2, w - 2.0, cy, 0.0)
                    + &over
            }
            "step" => {
                let (a, b) = (w * 0.35, (w * 0.3).min(y1 - p));
                st(&format!("M2 {by}H{}L{} {}H{}", n1(a), n1(a + b), n1(p + 2.0), n1(w - 2.0)))
                    + &end(e1, 2.0, y1, PI)
                    + &end(e2, w - 2.0, p + 2.0, 0.0)
            }
            "leader" => {
                let low = h - p - k;
                let top = if label.is_empty() { p + 2.0 } else { (h / 2.0).min(24.0) };
                let a = (w * 0.5).min((low - top).abs());
                let line = format!("M{} {}L{} {}H{}", n1(p + k), n1(low), n1(p + a), n1(top), n1(w - 2.0));
                let said = if label.is_empty() {
                    String::new()
                } else {
                    text(w - 4.0, top - 6.0, label, fit(label, w - a - 10.0, 15.0, 8.0), ink, "end")
                };
                st(&line) + &end(e1, p + k, low, (low - top).atan2(-a)) + &end(e2, w - 2.0, top, 0.0) + &said
            }
            "wave" => {
                let long = size("gap") * k;
                let mut points = Vec::new();
                let mut x = 2.0;
                while x <= w - 2.0 {
                    points.push(format!("{} {}", n1(x), n1(cy + (x / long * PI * 2.0).sin() * (cy - p))));
                    x += 3.0;
                }
                st(&format!("M{}", points.join("L")))
            }
            "divider" => {
                let z = (h / 2.0 - 1.0).min(k * 2.6);
                st(&format!("M2 {}H{}", n1(cy), n1(cx - z * 2.0)))
                    + &st(&format!("M{} {}H{}", n1(w - 2.0), n1(cy), n1(cx + z * 2.0)))
                    + &format!(
                        "<path d=\"{}\" fill=\"{col}\"/>",
                        poly(&[[cx - z, cy], [cx, cy - z], [cx + z, cy], [cx, cy + z]])
                    )
            }
            "ticks" => {
                let step = (size("gap") * k).max(3.0);
                let (mut d, mut i, mut x) = (String::new(), 0, p);
                while x <= x1 {
                    d += &format!("M{} {by}V{}", n1(x), n1(if i % 5 == 0 { h * 0.15 } else { h * 0.55 }));
                    x += step;
                    i += 1;
                }
                format!("<path d=\"{d}M{px} {by}H{bx}\" stroke=\"{col}\" stroke-width=\"{}\" fill=\"none\"/>", n1(lw))
            }
            "bevel" => {
                let q = (h - 2.0 * p).min(w / 6.0);
                st(&format!(
                    "M2 {by}H{}l{} {}H{}l{} {}H{}",
                    n1(w * 0.22),
                    n1(q),
                    n1(-q),
                    n1(w * 0.78 - q),
                    n1(q),
                    n1(q),
                    n1(w - 2.0)
                ))
            }
            "head" => {
                let (a, q) = ((w * 0.35).min(26.0 * k), (h / 3.0).min(8.0));
                st(&format!("M2 {py}H{}l{} {}H{}", n1(a), n1(q), n1(q), n1(w - 2.0)))
            }
            "section" => {
                let ico = word("ico");
                let pictured = !ico.is_empty() && ico != "none" && w > 60.0;
                let iz = (h * 0.7).min(18.0);
                let x0 = 9.0 + if pictured { iz + 8.0 } else { 0.0 };
                let z = if label.is_empty() {
                    0.0
                } else {
                    fit_in(label, w - x0 - 30.0, (h * 0.62).min(17.0), 9.0, FN, 500)
                };
                let from = x0 + if z > 0.0 { width(label, FN, 500) * z + 12.0 } else { 0.0 };
                let to = w - 30.0;
                let mut g = rect(0.0, h * 0.16, 3.0, h * 0.68, accent, "");
                if pictured {
                    g += &format!(
                        "<path transform=\"translate(9 {}) scale({:.3})\" d=\"{}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.8\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>",
                        n1(cy - iz / 2.0),
                        iz / 24.0,
                        dicon(ico)
                    );
                }
                g += &text_in(x0, cy + z * 0.35, label, z, ink, "start", FN, 500);
                if to - from > 14.0 {
                    g += &rect(from, cy - lw / 2.0, to - from, lw, col, "");
                    for (i, cover) in ["0.9", "0.55", "0.25"].iter().enumerate() {
                        g += &format!(
                            "<path d=\"M{} {}l4 -8h3l-4 8Z\" fill=\"{accent}\" opacity=\"{cover}\"/>",
                            n1(to + 5.0 + i as f64 * 8.0),
                            n1(cy + 4.0)
                        );
                    }
                }
                g
            }
            "canopy" => {
                let q = w.min(h) * 0.07;
                let (a, m, b) = (w * 0.2, h * 0.42, h * 0.16);
                let mut g = st(&format!(
                    "M{0} {py}H{1}L{bx} {2}V{3}L{1} {by}H{0}L{px} {3}V{2}Z",
                    n1(p + q),
                    n1(x1 - q),
                    n1(p + q),
                    n1(y1 - q)
                ));
                g += &format!(
                    "<path d=\"M{px} {0}V{1}L{1} {py}h{2}M{bx} {0}V{1}L{3} {py}h{4}M{px} {5}V{6}L{1} {by}h{7}M{bx} {5}V{6}L{3} {by}h{8}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"{9}\"/>",
                    n1(p + q + b),
                    n1(p + q),
                    n1(a * 0.5),
                    n1(x1 - q),
                    n1(-a * 0.5),
                    n1(y1 - q - b * 0.5),
                    n1(y1 - q),
                    n1(a * 0.3),
                    n1(-a * 0.3),
                    n1((lw * 3.0 * 0.6).max(1.6))
                );
                for i in 0..5 {
                    let (long, at) = (if i % 2 == 0 { 11.0 } else { 6.0 }, m + f64::from(i) * h * 0.035);
                    g += &rect(p + 5.0, at, long, 1.2, accent, "opacity=\".6\"");
                    g += &rect(x1 - 5.0 - long, at, long, 1.2, accent, "opacity=\".6\"");
                }
                if !label.is_empty() {
                    let z = fit_in(label, w * 0.4, 15.0, 9.0, FN, 500);
                    g += &text_in(p + q + 12.0, 22.0, label, z, ink, "start", FN, 500);
                }
                g
            }
            "halo" => {
                let red = blend(&c.bg, &c.bad, 0.7);
                let color = if alarm { red.as_str() } else { border.unwrap_or(&c.halo) };
                defs += &format!(
                    "<radialGradient id=\"{id}g\"><stop stop-color=\"{color}\" stop-opacity=\".42\"/><stop offset=\".55\" stop-color=\"{color}\" stop-opacity=\".13\"/><stop offset=\"1\" stop-color=\"{color}\" stop-opacity=\"0\"/></radialGradient>"
                );
                format!("<ellipse cx=\"{0}\" cy=\"{1}\" rx=\"{0}\" ry=\"{1}\" fill=\"url(#{id}g)\"/>", n1(cx), n1(cy))
            }
            "frame" | "panel" => {
                let path = shape_path(it.shape(), w, h, if panel { p + 2.0 } else { p });
                let z = if label.is_empty() { 0.0 } else { fit(label, w - 40.0, 13.0, 9.5) };
                let mut g = fill(&path) + &st(&path);
                if z > 0.0 {
                    if t == "frame" && lw > 0.0 {
                        let wide = n1(width(label, FT, 600) * z + 12.0);
                        g += &format!("<rect x=\"12\" y=\"-1\" width=\"{wide}\" height=\"20\" fill=\"{}\"/>", c.bg);
                    }
                    g += &text(18.0, 16.0, label, z, ink, "start");
                }
                g
            }
            "corners" => {
                let q = (size("cs") * k).min(w / 2.0 - p).min(h / 2.0 - p);
                let (a, b) = (n1(q), n1(-q));
                fill(&shape_path("rect", w, h, p))
                    + &st(&format!(
                        "M{px} {0}V{py}h{a}M{1} {py}H{bx}v{a}M{bx} {2}V{by}h{b}M{0} {by}H{px}v{b}",
                        n1(p + q),
                        n1(x1 - q),
                        n1(y1 - q)
                    ))
                    + &said(p + 10.0, 20.0, w - 24.0)
            }
            "bracket" => {
                let q = (size("cs") * k).min(w / 2.0 - p);
                fill(&shape_path("rect", w, h, p))
                    + &st(&format!("M{} {py}H{px}V{by}h{}M{} {py}H{bx}V{by}h{}", n1(p + q), n1(q), n1(x1 - q), n1(-q)))
                    + &mid()
            }
            "bars" => {
                fill(&shape_path("rect", w, h, p))
                    + &st(&format!("M2 {py}H{0}M2 {by}H{0}", n1(w - 2.0)))
                    + &said(8.0, 20.0, w - 16.0)
            }
            "corner" => {
                let (a, b) = ((h / 3.0).min(18.0), (w / 3.0).min(18.0));
                st(&format!("M{px} {}V{}L{} {py}H{}", n1(h - 2.0), n1(p + a), n1(p + b), n1(w - 2.0)))
                    + &said(18.0, 24.0, w - 24.0)
            }
            "rect" => {
                let d = shape_path(it.shape(), w, h, p);
                fill(&d) + &st(&d) + &mid()
            }
            "circle" | "ring" => {
                let d = ell(w / 2.0 - p, h / 2.0 - p);
                fill(&d) + &st(&d) + &mid()
            }
            "arcf" => {
                let sweep = size("sweep").min(359.9) * PI / 180.0;
                let a = -PI / 2.0 - sweep / 2.0;
                let b = a + sweep;
                let at = |z: f64| (cx + r * z.cos(), cy + r * z.sin());
                let ((ax, ay), (zx, zy)) = (at(a), at(b));
                st(&arc(cx, cy, r, a, b)) + &end(e1, ax, ay, a - PI / 2.0) + &end(e2, zx, zy, b + PI / 2.0) + &mid()
            }
            "tri" | "diamond" | "hex" => {
                let d = match t {
                    "tri" => poly(&[[cx, p * 1.6], [x1 - p * 0.6, y1], [p * 1.6, y1]]),
                    "diamond" => poly(&[[cx, p * 1.4], [w - p * 1.4, cy], [cx, h - p * 1.4], [p * 1.4, cy]]),
                    _ => poly(&[[w * 0.25, p], [w * 0.75, p], [x1, cy], [w * 0.75, y1], [w * 0.25, y1], [p, cy]]),
                };
                fill(&d) + &st(&d) + &mid()
            }
            "cross" => {
                let (a, b) = (n1(r * 0.65), n1(-r * 0.65));
                st(&ell(r * 0.62, r * 0.62))
                    + &st(&format!(
                        "M{0} {1}v{a}M{0} {2}v{b}M{3} {4}h{a}M{5} {4}h{b}",
                        n1(cx),
                        n1(cy - r),
                        n1(cy + r),
                        n1(cx - r),
                        n1(cy),
                        n1(cx + r)
                    ))
                    + &format!("<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{col}\"/>", n1(cx), n1(cy), n1(lw.max(1.2)))
            }
            "radar" => {
                let rings: String = [1.0, 0.68, 0.36].iter().map(|m| st(&ell(r * m, r * m))).collect();
                rings
                    + &st(&format!("M{0} {1}v{2}M{3} {4}h{2}", n1(cx), n1(cy - r), n1(2.0 * r), n1(cx - r), n1(cy)))
                    + &format!(
                        "<path d=\"M{0} {1}L{0} {2}A{3} {3} 0 0 1 {4} {5}Z\" fill=\"{col}\" opacity=\".18\"/>",
                        n1(cx),
                        n1(cy),
                        n1(cy - r),
                        n1(r),
                        n1(cx + r * 0.707),
                        n1(cy - r * 0.707)
                    )
            }
            "hatch" => {
                let ground = hatched(&mut defs, size("gap").max(size("lw") + 0.4) * k, lw, col);
                rect(0.0, 0.0, w, h, &ground, "")
            }
            "dots" | "grid" => {
                let step = (size("gap") * k).max(3.0);
                let inside = if t == "dots" {
                    let (at, r) = (n1(step / 2.0), n1((step / 2.0).min(lw)));
                    format!("<circle cx=\"{at}\" cy=\"{at}\" r=\"{r}\" fill=\"{col}\"/>")
                } else {
                    let (at, wide) = (n1(step), n1(lw * 2.0));
                    format!("<path d=\"M{at} 0H0V{at}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{wide}\"/>")
                };
                defs += &format!(
                    "<pattern id=\"{id}p\" width=\"{0}\" height=\"{0}\" patternUnits=\"userSpaceOnUse\">{inside}</pattern>",
                    n1(step)
                );
                rect(0.0, 0.0, w, h, &format!("url(#{id}p)"), "")
            }
            "chev" => {
                let step = ((size("gap") + size("lw")) * k).max(4.0);
                let a = (cy - p).min(step * 1.2);
                let (mut d, mut x) = (String::new(), p);
                while x + a < w {
                    let q = n1(a);
                    d += &format!("M{} {}l{q} {q}l{} {q}", n1(x), n1(cy - a), n1(-a));
                    x += step;
                }
                format!("<path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{}\"/>", n1(lw))
            }
            "glow" => {
                defs += &format!(
                    "<linearGradient id=\"{id}g\"><stop stop-color=\"{col}\" stop-opacity=\".7\"/><stop offset=\"1\" stop-color=\"{col}\" stop-opacity=\"0\"/></linearGradient>"
                );
                let said = if label.is_empty() {
                    String::new()
                } else {
                    text(10.0, cy + 5.0, label, fit(label, w - 20.0, 16.0, 8.0), ink, "start")
                };
                rect(0.0, 0.0, w, h, &format!("url(#{id}g)"), "") + &said
            }
            "title" => {
                let z = fit_in(label, w - 12.0, (h * 0.62).min(34.0), 8.0, FN, 500);
                text_in(6.0, cy + z * 0.35, label, z, ink, "start", FN, 500)
            }
            "tag" => {
                let a = (h * 0.35).min(12.0);
                let d = poly(&[[a, 1.0], [w - 1.0, 1.0], [w - 1.0 - a, h - 1.0], [1.0, h - 1.0]]);
                fill(&d)
                    + &format!("<path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"1.2\"/>")
                    + &text(
                        cx,
                        cy + 5.0,
                        label,
                        fit(label, w - a * 2.0 - 10.0, (h * 0.5).min(18.0), 8.0),
                        ink,
                        "middle",
                    )
            }
            "icon" => {
                let z = w.min(h) - 4.0;
                format!(
                    "<g transform=\"translate({} {}) scale({:.3})\"><path d=\"{}\" fill=\"{}\" fill-opacity=\"{}\" stroke=\"{col}\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/></g>",
                    n1(cx - z / 2.0),
                    n1(cy - z / 2.0),
                    z / 24.0,
                    dicon(word("ico")),
                    it.text("bg").unwrap_or("none"),
                    it.number("bgA").unwrap_or(0.35),
                    lw / z * 24.0
                )
            }
            _ => String::new(),
        };
        let defs = if defs.is_empty() { defs } else { format!("<defs>{defs}</defs>") };
        match it.number("op").filter(|cover| *cover < 1.0) {
            Some(cover) => format!("{defs}<g opacity=\"{cover}\">{g}</g>"),
            None => defs + &g,
        }
    }
}
