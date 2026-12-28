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

//! The pictures of the elements as SVG, for the exact size of each: a text is fitted to its room and never cut off.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use std::sync::OnceLock;

use super::state::{self, BODY, Def, FACE, Item, S, Trails, Watch, def, dicon, face, face_keys, shields_up};
use super::words::{russian, short, tr};

/// The writing of numbers and names, and the one of everything else.
pub const FN: &str = "Tektur";
pub const FT: &str = "Exo 2";

#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    pub bg: String,
    pub text: String,
    pub mute: String,
    pub acc: String,
    pub good: String,
    pub warn: String,
    pub bad: String,
    pub line: String,
    pub dim: String,
    pub btn: String,
    pub pan: String,
    pub quiet: String,
    pub halo: String,
    pub low: String,
    pub holo: String,
    pub rim: String,
    // The colours of the page around the elements.
    pub pop: String,
    pub line1: String,
    pub line2: String,
    pub line3: String,
    pub field: String,
    pub hov: String,
    pub sel: String,
    pub sel2: String,
    pub glow: String,
    pub ink: String,
    pub acc2: String,
}

pub fn rgb(color: &str) -> [f64; 3] {
    std::array::from_fn(|i| {
        let at = 1 + i * 2;
        color.get(at..at + 2).and_then(|part| u8::from_str_radix(part, 16).ok()).map_or(0.0, f64::from)
    })
}

pub fn blend(a: &str, b: &str, share: f64) -> String {
    let (a, b) = (rgb(a), rgb(b));
    let [r, g, b] = std::array::from_fn(|i| js_round(a[i] + (b[i] - a[i]) * share) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

impl Colors {
    /// The colours of the desk under a colour scheme of the program.
    pub fn of(scheme: &str) -> Colors {
        let [bg, sur, bar, text, mute, acc, line, field, bad, warn, good] = match scheme {
            "krt" => [
                "#0d0f12", "#1a1e24", "#14171c", "#d7dade", "#9aa1ab", "#e77e23", "#2a3038", "#14171c", "#fe3d51",
                "#eeb64b", "#4ade80",
            ],
            "eis" => [
                "#0b1219", "#111b25", "#15212d", "#e3f1f7", "#a4bac8", "#38d6f5", "#1d2c3a", "#081017", "#fe3d51",
                "#d8a03a", "#9ce430",
            ],
            "nebel" => [
                "#131020", "#1a1629", "#201b32", "#ece8f5", "#9a93ad", "#a78bfa", "#2a2440", "#0e0c18", "#fe3d51",
                "#d8a03a", "#9ce430",
            ],
            "glut" => [
                "#151515", "#1c1c1d", "#222223", "#ebe6e4", "#9d9592", "#ff5a4f", "#2c2a2a", "#0f0f0f", "#ff4a7a",
                "#d8a03a", "#5cd65c",
            ],
            "kontrast" => [
                "#000000", "#0d0d0d", "#141414", "#ffffff", "#c8c8c8", "#ffd400", "#5a5a5a", "#000000", "#ff3b3b",
                "#ffb000", "#00ff66",
            ],
            _ => [
                "#10141c", "#161c28", "#1b2230", "#e6edf3", "#8b98a5", "#9ce430", "#232c3d", "#0c1017", "#fe3d51",
                "#d8a03a", "#9ce430",
            ],
        };
        let own = |ice: &str, ember: &str| match scheme {
            "eis" => ice.to_string(),
            "glut" => ember.to_string(),
            _ => acc.to_string(),
        };
        Colors {
            bg: bg.into(),
            text: text.into(),
            mute: mute.into(),
            acc: acc.into(),
            good: good.into(),
            warn: warn.into(),
            bad: bad.into(),
            line: blend(line, acc, 0.16),
            dim: blend(line, bg, 0.25),
            btn: blend(sur, acc, 0.14),
            pan: blend(sur, acc, 0.13),
            quiet: blend(line, acc, 0.38),
            halo: blend(bg, acc, 0.62),
            low: blend(bg, acc, 0.12),
            holo: own("#3399f7", "#8f8a88"),
            rim: own("#409ed9", "#c9c3c0"),
            pop: bar.into(),
            line1: blend(line, acc, 0.06),
            line2: blend(line, acc, 0.3),
            line3: blend(line, acc, 0.5),
            field: field.into(),
            hov: blend(sur, acc, 0.06),
            sel: blend(sur, acc, 0.16),
            sel2: blend(sur, acc, 0.28),
            glow: blend(bg, acc, 0.06),
            ink: blend("#000000", acc, 0.12),
            acc2: blend(acc, "#ffffff", 0.25),
        }
    }

    pub fn level<'a>(&'a self, level: &str, plain: &'a str) -> &'a str {
        match level {
            "bad" => &self.bad,
            "warn" => &self.warn,
            "good" => &self.good,
            _ => plain,
        }
    }
}

/// Rounds as the page did: a half goes up, also below zero.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A number with one place after the point, written without a needless one.
pub fn n1(v: f64) -> f64 {
    js_round(v * 10.0) / 10.0 + 0.0
}

const FONTS: [&[u8]; 3] = [
    include_bytes!("../../fonts/Tektur-Medium.ttf"),
    include_bytes!("../../fonts/Exo2-Medium.ttf"),
    include_bytes!("../../fonts/Exo2-SemiBold.ttf"),
];

pub fn font_files() -> [&'static [u8]; 3] {
    FONTS
}

/// How wide `text` is at a size of 1.
pub fn width(text: &str, font: &str, weight: u16) -> f64 {
    let text = &*tr(text);
    thread_local! {
        static KNOWN: RefCell<HashMap<(usize, String), f64>> = RefCell::default();
    }
    let file = if font == FN {
        0
    } else if weight >= 600 {
        2
    } else {
        1
    };
    KNOWN.with_borrow_mut(|known| {
        if known.len() > 6000 {
            known.clear();
        }
        *known.entry((file, text.to_string())).or_insert_with(|| {
            // The approved page keeps Cyrillic and Latin in separate files, so no pair is drawn closer across the two.
            let cyrillic = |ch: char| matches!(ch, '\u{400}'..='\u{52f}' | '№');
            let mut runs: Vec<String> = Vec::new();
            for ch in text.chars() {
                match runs.last_mut() {
                    Some(run) if run.chars().last().is_some_and(|last| cyrillic(last) == cyrillic(ch)) => run.push(ch),
                    _ => runs.push(ch.into()),
                }
            }
            runs.iter().map(|run| run_width(run, file)).sum()
        })
    })
}

/// The advance of one run; a sign the file lacks is taken from the font the picture falls back to.
fn run_width(run: &str, file: usize) -> f64 {
    static FALLBACK: OnceLock<Option<harfrust::Font>> = OnceLock::new();
    let shaped = |font: &harfrust::Font, text: &str| -> Option<Vec<(u32, i32)>> {
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        harfrust::shape(&harfrust::ShaperFont::new(font), &mut buffer, harfrust::ShapeOptions::new()).ok()?;
        let glyphs = buffer.glyph_infos().iter().zip(buffer.glyph_positions());
        Some(glyphs.map(|(info, at)| (info.glyph_id, at.x_advance)).collect())
    };
    let Some(font) = harfrust::Font::new(FONTS[file].to_vec(), 0) else { return 0.0 };
    let Some(glyphs) = shaped(&font, run) else { return 0.0 };
    // All three files count a thousand units to the size.
    let known: i32 = glyphs.iter().filter(|glyph| glyph.0 != 0).map(|glyph| glyph.1).sum();
    let mut width = f64::from(known) / 1000.0;
    if glyphs.iter().any(|glyph| glyph.0 == 0) {
        let other = FALLBACK.get_or_init(|| harfrust::Font::new(super::raster::system_font()?, 0));
        for ch in run.chars() {
            let one = ch.to_string();
            if shaped(&font, &one).is_some_and(|glyphs| glyphs.iter().any(|glyph| glyph.0 == 0)) {
                // Arial counts 2048 units to the size.
                let units = other.as_ref().and_then(|other| shaped(other, &one));
                width += units.map_or(1.0, |list| f64::from(list.iter().map(|glyph| glyph.1).sum::<i32>()) / 2048.0);
            }
        }
    }
    width
}
fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The size at which `text` fills `room`, at most `most`; 0 where it would be smaller than `least`.
pub fn fit(text: &str, room: f64, most: f64, least: f64) -> f64 {
    fit_in(text, room, most, least, FT, 600)
}

pub fn fit_in(text: &str, room: f64, most: f64, least: f64, font: &str, weight: u16) -> f64 {
    let size = most.min(room / width(text, font, weight).max(0.01));
    if size >= least { size } else { 0.0 }
}

pub fn text(x: f64, y: f64, words: &str, size: f64, color: &str, anchor: &str) -> String {
    text_in(x, y, words, size, color, anchor, FT, 600)
}

#[allow(clippy::too_many_arguments)]
pub fn text_in(x: f64, y: f64, words: &str, z: f64, color: &str, anchor: &str, font: &str, weight: u16) -> String {
    if z == 0.0 || z.is_nan() {
        return String::new();
    }
    let family = if font == FN { "Tektur" } else { "\"Exo 2\"" };
    format!(
        "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{color}\" text-anchor=\"{anchor}\" font-family='{family}' font-weight=\"{weight}\">{}</text>",
        n1(x),
        n1(y),
        n1(z),
        esc(&tr(words))
    )
}

pub fn rect(x: f64, y: f64, w: f64, h: f64, color: &str, more: &str) -> String {
    format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{color}\" {more}/>",
        n1(x),
        n1(y),
        n1(w.max(0.0)),
        n1(h.max(0.0))
    )
}

pub fn arc(cx: f64, cy: f64, r: f64, a: f64, b: f64) -> String {
    let at = |t: f64| (n1(cx + r * t.cos()), n1(cy + r * t.sin()));
    let ((x, y), (u, v)) = (at(a), at(b));
    let long = u8::from(b - a > PI);
    format!("M{x} {y}A{} {} 0 {long} 1 {u} {v}", n1(r), n1(r))
}

/// `text` in at most `lines` lines of `room`; `None` where it does not go in.
fn wrap(text: &str, room: f64, z: f64, lines: usize) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut now = String::new();
    for word in tr(text).split(' ') {
        let longer = if now.is_empty() { word.to_string() } else { format!("{now} {word}") };
        if width(&longer, FT, 500) * z > room && !now.is_empty() {
            out.push(std::mem::replace(&mut now, word.to_string()));
        } else {
            now = longer;
        }
    }
    out.push(now);
    (out.len() <= lines && out.iter().all(|line| width(line, FT, 500) * z <= room)).then_some(out)
}

pub fn shape_path(shape: &str, w: f64, h: f64, p: f64) -> String {
    let (x, y, r, b, m) = (p, p, w - p, h - p, w.min(h));
    if shape == "circle" {
        let (q, cx, cy) = (m / 2.0 - p, w / 2.0, h / 2.0);
        return format!("M{} {cy}a{q} {q} 0 1 1 {} 0a{q} {q} 0 1 1 {} 0Z", cx - q, 2.0 * q, -2.0 * q);
    }
    let q = match shape {
        "round" => (m / 3.0).min(10.0),
        "pill" => m / 2.0 - p,
        _ => 0.0,
    };
    if q != 0.0 {
        return format!(
            "M{} {y}H{}A{q} {q} 0 0 1 {r} {}V{}A{q} {q} 0 0 1 {} {b}H{}A{q} {q} 0 0 1 {x} {}V{}A{q} {q} 0 0 1 {} {y}Z",
            x + q,
            r - q,
            y + q,
            b - q,
            r - q,
            x + q,
            b - q,
            y + q,
            x + q
        );
    }
    if shape == "chamfer" {
        let c = (m / 3.0).min(14.0);
        return format!("M{} {y}H{r}V{}L{} {b}H{x}V{}Z", x + c, b - c, r - c, y + c);
    }
    format!("M{x} {y}H{r}V{b}H{x}Z")
}

/// How loud the alarms are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alarms {
    #[default]
    Full,
    NoGlow,
    Lamps,
}

/// What a button says for a moment after a press.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub word: String,
    pub bad: bool,
    /// In milliseconds of the desk; endless while an answer is awaited.
    pub until: f64,
    pub switch: Option<SwitchCheck>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchCheck {
    WaitingForReply { wanted: Option<bool>, sent: std::time::Instant },
    WaitingForState { wanted: bool, sent: std::time::Instant },
}

impl Pending {
    /// Once the input is accepted, show whether the game actually reported the requested state.
    pub fn verify(&mut self, current: Option<bool>, now: f64) -> bool {
        if let Some(SwitchCheck::WaitingForState { wanted, .. }) = self.switch {
            if current == Some(wanted) {
                return false;
            }
            if now >= self.until {
                let word =
                    if current.is_some() { "Без изменений" } else { "Нет подтверждения" };
                *self = Self { word: word.into(), bad: true, until: now + 1800.0, switch: None };
            }
        }
        self.until > now
    }
}

/// The heartbeat as a line. The game sends only the beats in a minute; the waves are drawn at that rate, not measured.
#[derive(Clone, Debug)]
pub struct Ecg {
    pub t: f64,
    since: f64,
    between: f64,
    pub beat: f64,
    pub a: Vec<f64>,
    left: f64,
    seed: u32,
}

const ECG_RATE: f64 = 250.0;

impl Default for Ecg {
    fn default() -> Ecg {
        let mut ecg = Ecg { t: 0.0, since: 0.0, between: 0.8, beat: -9.0, a: Vec::new(), left: 0.0, seed: 7 };
        ecg.tick(8.0, 72.0);
        ecg
    }
}

impl Ecg {
    fn chance(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.seed >> 8) / f64::from(1u32 << 24) - 0.5
    }

    pub fn tick(&mut self, dt: f64, beats: f64) {
        let wave = |t: f64, c: f64, w: f64| (-((t - c) * (t - c)) / (2.0 * w * w)).exp();
        self.left += dt;
        while self.left >= 1.0 / ECG_RATE {
            self.left -= 1.0 / ECG_RATE;
            self.t += 1.0 / ECG_RATE;
            let mut v = 0.0;
            if beats > 1.0 {
                self.since += 1.0 / ECG_RATE;
                if self.since >= self.between {
                    self.since -= self.between;
                    self.between = 60.0 / beats * (1.0 + self.chance() * 0.05);
                    self.beat = self.t;
                }
                let q = self.between.min(1.0).sqrt();
                for t in [self.since, self.since - self.between] {
                    v += 0.13 * wave(t, -0.16 * q, 0.021) - 0.13 * wave(t, -0.026, 0.009) + wave(t, 0.0, 0.0105)
                        - 0.27 * wave(t, 0.028, 0.011)
                        + 0.27 * wave(t, 0.27 * q, 0.042 * q);
                }
                v += self.chance() * 0.008 + (self.t * 1.5).sin() * 0.018;
            }
            self.a.push(v);
        }
        if self.a.len() > 2000 {
            self.a.drain(..self.a.len() - 2000);
        }
    }

    /// The beam runs from left to right as on a monitor, with a wiped gap before it.
    fn path(&self, x: f64, y: f64, w: f64, h: f64, color: &str) -> String {
        let all = js_round((w / 95.0).clamp(2.0, 7.0) * ECG_RATE) as i64;
        let n = all.min(self.a.len() as i64);
        let head = js_round(self.t * ECG_RATE) as i64;
        let gap = js_round(all as f64 * 0.06) as i64;
        let at = |v: f64| y + h * (0.76 - v * 0.66);
        let (mut d, mut pen, mut px, mut py, mut was) = (String::new(), false, x, at(0.0), -1);
        for i in (n - all + gap).max(0)..n {
            let s = (head - n + 1 + i) % all;
            let (to, v) = (x + s as f64 / (all - 1) as f64 * w, self.a[(self.a.len() as i64 - n + i) as usize]);
            if s < was {
                pen = false;
            }
            d += &format!("{}{} {}", if pen { 'L' } else { 'M' }, n1(to), n1(at(v)));
            (pen, was, px, py) = (true, s, to, at(v));
        }
        let (px, py) = (n1(px), n1(py));
        format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"5\" stroke-opacity=\".14\" stroke-linejoin=\"round\"/><path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.7\" stroke-linejoin=\"round\"/><circle cx=\"{px}\" cy=\"{py}\" r=\"3\" fill=\"#fff\"/><circle cx=\"{px}\" cy=\"{py}\" r=\"7\" fill=\"{color}\" opacity=\".28\"/>"
        )
    }
}

/// Whether the model of a ship or of the pilot can be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model {
    Missing,
    Reading,
    /// How far it reaches from its middle, in the units of the platform.
    Ready([f64; 3]),
}

/// A model to be drawn between the back and the front of a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub pilot: bool,
    pub cx: f64,
    pub cy: f64,
    pub k: f64,
    pub rot: [f64; 9],
    pub pivot: f64,
    pub tilt: [f64; 2],
    /// 1, 2 or 4 sides of the shield, 6 for the parts of the body.
    pub sides: usize,
    pub gear: f64,
    pub heat: [f64; 4],
    pub flash: [f64; 4],
    pub parts: [[f64; 3]; 6],
}

pub const HOLO: &str = "holo";
pub const FIGURE: &str = "figure";
/// How the player turned the models of a tab.
pub type Views = BTreeMap<String, [f64; 9]>;

/// Everything a picture is made from.
pub struct Cx<'a> {
    pub c: &'a Colors,
    pub s: &'a S,
    /// Values come: from the game or from the simulator.
    pub on: bool,
    /// They come from the simulator.
    pub sim: bool,
    /// Whether an action has no way into the game.
    pub unavailable: &'a dyn Fn(&str) -> Option<&'static str>,
    pub faces: usize,
    pub watch: &'a Watch,
    pub pending: &'a BTreeMap<String, Pending>,
    pub trails: &'a Trails,
    pub ecg: &'a Ecg,
    /// Milliseconds of the desk.
    pub now: f64,
    /// Nothing moves.
    pub calm: bool,
    pub alarms: Alarms,
    /// The size of a square of 10 mm.
    pub cell: (f64, f64),
    pub edit: bool,
    pub mini: bool,
    pub views: &'a Views,
    pub model: &'a dyn Fn(bool) -> Model,
    pub solid: RefCell<Option<Solid>>,
    pub clock: &'a str,
}

/// What a button shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub word: String,
    pub on: Option<bool>,
    pub off: bool,
    pub moving: bool,
    pub wait: bool,
    pub bad: bool,
}

/// The place of an action in an element.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub act: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub path: String,
}

#[derive(Default)]
struct Button<'a> {
    acc: &'a str,
    label: Option<&'a str>,
    label_color: Option<&'a str>,
    path: &'a str,
    shape: &'a str,
    toggle: bool,
    plain: bool,
    foot: bool,
}

pub fn low_bad(v: f64, warn: f64, bad: f64) -> &'static str {
    if v <= bad {
        "bad"
    } else if v <= warn {
        "warn"
    } else {
        ""
    }
}

pub fn severity_color(c: &Colors, tier: u8) -> String {
    match tier {
        1 => c.bad.clone(),
        2 => blend(&c.warn, &c.bad, 0.5),
        _ => c.warn.clone(),
    }
}

fn severity(tier: u8) -> &'static str {
    ["", "Тяжёлая", "Средняя", "Лёгкая"][usize::from(tier.min(3))]
}

fn bed(tier: u8) -> &'static str {
    ["", "T1", "T2 или T1", "T3, T2 или T1"][usize::from(tier.min(3))]
}

/// The hurt parts, the worst first.
pub fn hurt_of(s: &S) -> Vec<usize> {
    let mut parts: Vec<usize> = (0..6).filter(|k| s.inj[*k] > 0).collect();
    parts.sort_by_key(|k| s.inj[*k]);
    parts
}

fn decimal(v: f64) -> String {
    format!("{:.1}", js_round(v * 10.0) / 10.0).replace('.', if russian() { "," } else { "." })
}

fn whole(v: f64) -> String {
    format!("{}", js_round(v) + 0.0)
}

/// Groups of three digits, as the language writes them.
fn grouped(v: f64) -> String {
    let digits = whole(v);
    let (sign, digits) = digits.strip_prefix('-').map_or(("", digits.as_str()), |rest| ("-", rest));
    let mut out = String::from(sign);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push(if russian() { '\u{a0}' } else { ',' });
        }
        out.push(digit);
    }
    out
}

impl Cx<'_> {
    pub fn blink(&self, hz: f64) -> f64 {
        if self.calm { 1.0 } else { 0.35 + 0.65 * (0.5 + 0.5 * (self.now / 1000.0 * hz * PI * 2.0).cos()) }
    }

    pub fn flash(&self, k: usize) -> f64 {
        self.watch.flash(k, self.now)
    }

    pub fn weak(&self, k: usize, below: f64) -> bool {
        self.watch.weak(self.s, k, below)
    }

    pub fn threat(&self) -> &'static str {
        let s = self.s;
        match () {
            () if !(self.on && s.link && s.in_ship()) => "",
            () if s.on("missile") => "miss",
            () if s.on("lock") => "lock",
            () => "",
        }
    }

    pub(super) fn value(&self, id: &str) -> f64 {
        let s = self.s;
        let above_ground = |v: f64| if s.n("alt") > 0.0 { v } else { f64::NAN };
        match id {
            "shields" => state::shield_avg(s, self.faces),
            // A ground vehicle has no quantum drive: the game sends nothing for it.
            "quantum" | "spool" | "calib" if s.vehicle() => f64::NAN,
            "alt" | "radarAlt" => above_ground(s.n(id)),
            _ => s.n(id),
        }
    }

    pub(super) fn level(&self, id: &str, v: f64) -> &'static str {
        match id {
            "hull" | "health" => low_bad(v, 60.0, 30.0),
            "shields" if !(0..face_keys(self.faces).len()).all(|k| self.watch.on[k]) => "",
            "shields" | "hydrogen" | "quantum" | "boost" | "o2" | "hunger" | "thirst" => low_bad(v, 35.0, 15.0),
            "decoys" => low_bad(v, 10.0, 4.0),
            "noise" => low_bad(v, 3.0, 1.0),
            "g" if v > 7.0 => "bad",
            "g" if v > 5.0 => "warn",
            "pulse" if v > 155.0 => "bad",
            "pulse" if v > 125.0 => "warn",
            _ => "",
        }
    }

    fn written(&self, id: &str, v: f64) -> String {
        match id {
            "g" | "temp" => decimal(v),
            "qtEta" if v < 0.5 => "—".into(),
            "qtDist" if v < 0.05 => "—".into(),
            "qtDist" => decimal(v),
            _ => whole(v),
        }
    }

    fn words(&self, id: &str) -> String {
        let s = self.s;
        let known = |word: &str| if word.is_empty() { "—".to_string() } else { word.to_string() };
        match id {
            "shipname" if s.in_ship() => known(&s.ship_name),
            "shipname" | "qtState" | "weapons" | "wpset" if !s.in_ship() => "Не в корабле".into(),
            "qtState" if s.vehicle() => "Нет привода".into(),
            "qtState" => {
                let mut chars = s.said("qt").chars();
                chars.next().map_or("—".into(), |first| first.to_uppercase().chain(chars).collect())
            }
            "qtTarget" if matches!(s.said("qt"), "наведение" | "в пути") => known(s.said("qtTarget")),
            "qtTarget" => "—".into(),
            "weapons" if s.b("pwW") == Some(false) => "Нет питания".into(),
            "weapons" if s.n("guns").is_nan() => "—".into(),
            "weapons" => {
                let all = s.n("gunsAll");
                let all = if all.is_nan() { if s.said("seat") == "turret" { 4.0 } else { 3.0 } } else { all };
                format!("{} из {all}", s.n("guns"))
            }
            "wpset" => s.t.get("wpset").map_or("Все орудия".into(), |set| known(set)),
            "safe" => s.b("safe").map_or("—", |safe| if safe { "Да" } else { "Нет" }).into(),
            "clock" => self.clock.into(),
            "link" if self.sim => if !self.on {
                "Нет игры"
            } else if s.link {
                "Симулятор"
            } else {
                "Нет связи"
            }
            .into(),
            "link" => if !self.on {
                "Нет игры"
            } else if s.link {
                "На связи"
            } else {
                "Нет связи"
            }
            .into(),
            "uec" if s.n("uec").is_nan() => "—".into(),
            "uec" => format!("{} aUEC", grouped(s.n("uec"))),
            _ => known(s.said(id)),
        }
    }

    /// Whether the drive cools down: its line runs.
    fn busy(&self, id: &str) -> bool {
        id == "qtState" && self.s.in_ship() && self.s.said("qt") == "охлаждение"
    }

    fn tone(&self, id: &str) -> &'static str {
        match id {
            "qtState" if self.busy(id) => "warn",
            "safe" if self.s.on("safe") => "good",
            "link" if !self.sim && self.on && self.s.link => "good",
            "link" => "warn",
            _ => "",
        }
    }

    /// What the game tells of the state of `act`.
    pub(super) fn told(&self, act: &str) -> Look {
        let s = self.s;
        let named = |on: Option<bool>, yes: &str, no: &str| match on {
            Some(on) => Look { word: if on { yes } else { no }.into(), on: Some(on), ..Look::default() },
            None => Look::default(),
        };
        let switch = |on: Option<bool>| named(on, "Вкл.", "Выкл.");
        let powered = |key: &str| switch(if s.b("power") == Some(false) { Some(false) } else { s.b(key) });
        let moving = |key: &str, [out, home, going, coming]: [&str; 4]| match s.n(key) {
            v if v.is_nan() => Look::default(),
            1.0 => Look { word: out.into(), on: Some(true), ..Look::default() },
            0.0 => Look { word: home.into(), on: Some(false), ..Look::default() },
            _ => {
                let word = if s.n(&format!("{key}To")) > 0.0 { going } else { coming };
                Look { word: word.into(), moving: true, ..Look::default() }
            }
        };
        match act {
            "gear" => moving("gear", ["Выпущено", "Убрано", "Выпускается", "Убирается"]),
            "vtol" => moving("vtol", ["Выпущен", "Убран", "Выпускается", "Убирается"]),
            "doors" => named(s.b("doors"), "Открыты", "Закрыты"),
            "locks" => named(s.b("locks"), "Заперты", "Отперты"),
            "gimbal" => named(s.b("gimbal"), "Свободный", "Закреплён"),
            "mode" => Look { word: s.said("mode").into(), ..Look::default() },
            "lights" | "power" | "stagger" | "lines" | "onepip" | "fade" | "lag" | "big" | "hud" => switch(s.b(act)),
            "lightamp" => switch(s.b("amp")),
            "eWT" => switch(s.b("pwW")),
            "eST" => switch(s.b("pwS")),
            "eTT" => switch(s.b("pwT")),
            "limiter" | "decoupled" | "gravity" | "prox" | "gsafe" | "esp" | "stab" | "core" | "wind" | "aero" => {
                powered(act)
            }
            _ => match state::oper_of(act) {
                Some(oper) => switch((!s.said("oper").is_empty()).then(|| s.said("oper") == oper)),
                None => Look::default(),
            },
        }
    }

    /// Whether `act` can be pressed, what stands on it and in which colour.
    pub fn look(&self, act: &str) -> Look {
        let (d, s) = (def(act), self.s);
        let off = |word: &str| Look { word: word.into(), off: true, ..Look::default() };
        if let Some(said) = self.pending.get(act) {
            return Look { word: said.word.clone(), wait: true, bad: said.bad, ..Look::default() };
        }
        if d.page {
            return Look::default();
        }
        if !self.on {
            return off("");
        }
        if !s.link {
            return off("Нет связи");
        }
        if d.ctx == "ship" && !s.in_ship() {
            return off("Не в корабле");
        }
        const NOT_ON_WHEELS: [&str; 21] = [
            "gear",
            "vtol",
            "doors",
            "locks",
            "mode",
            "decoupled",
            "gravity",
            "docking",
            "modeQt",
            "atc",
            "gimbal",
            "gsafe",
            "esp",
            "stab",
            "core",
            "wind",
            "aero",
            "limiter",
            "cruise",
            "prox",
            "hud",
        ];
        if s.vehicle() && NOT_ON_WHEELS.contains(&act) {
            return off("Нет");
        }
        if let Some(word) = (self.unavailable)(act) {
            return off(word);
        }
        if d.state { self.told(act) } else { Look::default() }
    }

    fn button(&self, w: f64, h: f64, act: &str, o: &Button) -> String {
        let (d, q, c) = (def(act), self.look(act), self.c);
        let label = o.label.unwrap_or(&d.name);
        let on = q.on == Some(true);
        let color = if q.moving {
            &c.warn
        } else if q.bad {
            &c.bad
        } else {
            o.acc
        };
        let mut g = String::new();
        // A button has no frame: it is itself the place to press. Frames are decorations.
        if (on || q.moving || q.wait || q.bad) && !o.plain {
            g += &format!("<path d=\"{}\" fill=\"{color}\" opacity=\"{}\"/>", o.path, if on { ".38" } else { ".24" });
        }
        let ink = if q.off { &c.mute } else { o.label_color.unwrap_or(&c.text) };
        let pad = if matches!(o.shape, "pill" | "circle") { h * 0.28 } else { 9.0 };
        let (cx, cy) = (w / 2.0, h / 2.0);
        let said = |z: f64| if z == 0.0 { 10.5 } else { z };
        if o.toggle && d.state && w >= 112.0 && h >= if o.plain { 20.0 } else { 30.0 } {
            let (lw, lh) = (40.0, (h - 4.0).min(20.0));
            let (lx, ly) = (w - pad - lw, cy - lh / 2.0);
            if q.wait || q.bad {
                let z = said(fit(label, w - pad * 2.0 - 100.0, 16.0, 10.5));
                let tone = if q.bad { &c.bad } else { o.acc };
                return g
                    + &text(pad, cy + z * 0.35, label, z, ink, "start")
                    + &text_in(w - pad, cy + 4.5, &q.word, 13.0, tone, "end", FT, 500);
            }
            if o.plain && q.off && !q.word.is_empty() {
                let z = said(fit(label, w - pad * 2.0 - 48.0, 16.0, 10.5));
                let word = if q.word == "Нет" { "Нет" } else { "—" };
                return g
                    + &text(pad, cy + 5.0, label, z, &c.mute, "start")
                    + &text_in(w - pad, cy + 4.5, word, 13.0, &c.mute, "end", FT, 500);
            }
            let tone = if on { color } else { &c.mute };
            let knob = if on {
                lx + lw - 10.0
            } else if q.on == Some(false) {
                lx + 10.0
            } else {
                lx + lw / 2.0
            };
            g += &format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{lw}\" height=\"{lh}\" rx=\"{}\" fill=\"{}\" fill-opacity=\".35\" stroke=\"{tone}\" stroke-width=\"1.3\"/><circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{tone}\"/>",
                n1(lx),
                n1(ly),
                lh / 2.0,
                if on { color } else { "none" },
                n1(knob),
                n1(cy),
                lh / 2.0 - 3.5
            );
            let (room, two) = (w - pad * 2.0 - lw - 8.0, h >= 42.0 && !q.word.is_empty());
            let z = fit(label, room, 16.0, 10.5);
            if !label.is_empty() && z > 0.0 {
                g += &text(pad, if two { cy - 2.0 } else { cy + z * 0.35 }, label, z, ink, "start");
            }
            if two {
                let z = fit_in(&q.word, room, 13.0, 10.0, FT, 500);
                g += &text_in(pad, cy + 15.0, &q.word, z, &c.mute, "start", FT, 500);
            }
            return g;
        }
        let (room, two) = (w - pad * 2.0, !q.word.is_empty() && h >= 40.0);
        let word_z = if two { fit_in(&q.word, room, 13.0, 10.0, FT, 500) } else { 0.0 };
        let mut z = if label.is_empty() { 0.0 } else { fit(label, room, (h * 0.5).min(17.0), 10.5) };
        let letters = short(&d.ab, &d.name);
        let mut shown = label;
        if q.wait && !two && fit(&q.word, room, 13.0, 9.5) > 0.0 {
            shown = &q.word;
            z = fit(&q.word, room, 13.0, 9.5);
        }
        if z == 0.0 && !label.is_empty() && o.foot && act.starts_with("em") {
            // Keep a readable verb on narrow on-foot buttons. Do not rewrite custom labels.
            if label == d.name && super::words::russian() {
                shown = match act {
                    "em10" => "Хлопать",
                    "em20" => "Привет",
                    "em32" => "Махнуть",
                    _ => label,
                };
            }
            z = fit(shown, w - 4.0, (h * 0.5).min(15.0), 8.0);
        }
        if z == 0.0 && !label.is_empty() {
            shown = &letters;
            z = fit(shown, w - 6.0, (h * 0.5).min(16.0), 7.0);
        }
        if !shown.is_empty() {
            g += &text(cx, if word_z > 0.0 { cy - 2.0 } else { cy + z * 0.35 }, shown, z, ink, "middle");
        }
        if word_z > 0.0 {
            let tone = if q.bad {
                &c.bad
            } else if q.moving {
                &c.warn
            } else if on {
                &c.text
            } else {
                &c.mute
            };
            let y = cy + 14.0 + if z > 15.0 { 1.0 } else { 0.0 };
            g += &text_in(cx, y, &q.word, word_z, tone, "middle", FT, 500);
        }
        g
    }

    /// The name of an element at its top, and where what is below begins.
    fn head(&self, it: &Item, label: &str, w: f64, h: f64, reserve: f64) -> (String, f64) {
        if label.is_empty() || h < 46.0 || w < 40.0 {
            return (String::new(), if h < 46.0 { 0.0 } else { 4.0 });
        }
        let z = fit(label, w - 16.0 - reserve, 13.0, 10.5);
        (text(8.0, 17.0, label, z, it.text("labelColor").unwrap_or(&self.c.mute), "start"), 23.0)
    }

    fn note(&self, w: f64, h: f64, y0: f64, words: &str) -> String {
        let z = fit_in(words, w - 14.0, 15.0, 9.0, FT, 500);
        text_in(w / 2.0, y0 + (h - y0) / 2.0 + 5.0, words, z, &self.c.mute, "middle", FT, 500)
    }

    /// The parts of a bar, leaning.
    fn bricks(&self, [x, y, h]: [f64; 3], count: usize, step: f64, lit: f64, color: &str) -> String {
        (0..count)
            .map(|i| {
                format!(
                    "<path d=\"M{} {}h{}l-3 {}h{}Z\" fill=\"{}\"/>",
                    n1(x + i as f64 * step + 3.0),
                    n1(y),
                    n1(step - 4.0),
                    n1(h),
                    n1(4.0 - step),
                    if (i as f64) < lit - 0.01 { color } else { &self.c.dim }
                )
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn number(&self, it: &Item, d: &Def, x: f64, y: f64, w: f64, h: f64, v: f64, acc: &str, live: bool) -> String {
        let c = self.c;
        let live = live && !v.is_nan();
        let mut v = if v.is_nan() { 0.0 } else { v };
        let max = if d.id == "speed" && v > d.max { (v / 500.0).ceil() * 500.0 } else { d.max };
        if d.unit == "%" && v < 0.5 {
            v = 0.0;
        }
        let off = live && d.id == "shields" && !shields_up(self.s);
        let shown = if off {
            "Выкл.".into()
        } else if live {
            self.written(&d.id, v)
        } else {
            "—".to_string()
        };
        let unit = if live && !off && shown != "—" { d.unit.as_str() } else { "" };
        let level = if live && !off { self.level(&d.id, v) } else { "" };
        let color = c.level(level, acc);
        let ink = if level.is_empty() { &c.text } else { color };
        let f = if live { ((v - d.lo) / (max - d.lo)).clamp(0.0, 1.0) } else { 0.0 };
        let mut view = it.text("view").unwrap_or(&d.view);
        view = match view {
            "ring" if w.min(h) < 46.0 => "number",
            "bar" | "scale" if h < 26.0 || w < 46.0 => "number",
            "graph" | "ecg" if h < 34.0 || w < 90.0 => "number",
            "tape" if h < 34.0 || w < 120.0 => "number",
            view => view,
        };
        let put = |px: f64, py: f64, room: f64, mh: f64, middle: bool| {
            let uz = (mh * 0.34).clamp(12.0, 15.0);
            let us = if unit.is_empty() { 0.0 } else { width(unit, FT, 500) * uz + 4.0 };
            let both = fit_in(&shown, room - us, mh, 11.0, FN, 500);
            let z = if both > 0.0 { both } else { fit_in(&shown, room, mh, 8.0, FN, 500) };
            if z == 0.0 {
                return String::new();
            }
            let nw = width(&shown, FN, 500) * z;
            let sx = if middle { px - (nw + if both > 0.0 { us } else { 0.0 }) / 2.0 } else { px };
            let mut out = text_in(sx, py + z * 0.36, &shown, z, ink, "start", FN, 500);
            if both > 0.0 && !unit.is_empty() {
                out += &text_in(sx + nw + 4.0, py + z * 0.36, unit, uz, &c.mute, "start", FT, 500);
            }
            out
        };
        let mut g = String::new();
        match view {
            "ecg" => {
                let nw = (w * 0.32).min(118.0);
                let tone = if level.is_empty() { it.text("accent").unwrap_or(&c.good) } else { color };
                let nz = (h * 0.46).min(40.0).min(nw / 2.6);
                let beats = live && self.ecg.t - self.ecg.beat < 0.16;
                let (hz, cy) = ((h * 0.26).min(22.0), y + h / 2.0);
                g += &text_in(x + 8.0, cy + nz * 0.28, &shown, nz, ink, "start", FN, 500);
                g += &format!(
                    "<path transform=\"translate({} {}) scale({:.2})\" d=\"{}\" fill=\"{tone}\" fill-opacity=\"{}\" stroke=\"{tone}\" stroke-width=\"1.6\"/>",
                    n1(x + 8.0),
                    n1(cy + nz * 0.42),
                    hz / 24.0,
                    dicon("heart"),
                    if beats { "1" } else { "0.15" }
                );
                if nw > 80.0 {
                    let (ux, uy) = (x + 12.0 + hz, cy + nz * 0.42 + hz * 0.72);
                    g += &text_in(ux, uy, "уд/мин", (hz * 0.7).min(13.0), &c.mute, "start", FT, 500);
                }
                let (gx, gw) = (x + nw + 6.0, w - nw - 16.0);
                g + &if live {
                    self.ecg.path(gx, y + 4.0, gw, h - 10.0, tone)
                } else {
                    rect(gx, y + 4.0 + (h - 10.0) * 0.76, gw, 1.5, &c.line, "")
                }
            }
            "tape" => {
                let (cx, span) = (x + w / 2.0, 100.0);
                let (pp, by, z) = ((w - 16.0) / span, y + h * 0.52, (h * 0.28).min(13.0));
                if !live {
                    return text(cx, y + h / 2.0 + 5.0, "—", 15.0, &c.mute, "middle");
                }
                let mut a = ((v - span / 2.0) / 5.0).ceil() * 5.0;
                while a <= v + span / 2.0 {
                    let (off, m) = (a - v, a.rem_euclid(360.0));
                    let (at, big) = (cx + off * pp, m % 15.0 == 0.0);
                    let o = n1((1.0 - off.abs() / (span / 2.0) * 0.85).max(0.0));
                    let long = if big { 9.0 } else { 5.0 };
                    g += &rect(at - 0.6, by - long, 1.2, long, &c.mute, &format!("opacity=\"{o}\""));
                    if big && off.abs() > 8.0 {
                        let wind = match m as i32 {
                            0 => "С",
                            45 => "СВ",
                            90 => "В",
                            135 => "ЮВ",
                            180 => "Ю",
                            225 => "ЮЗ",
                            270 => "З",
                            315 => "СЗ",
                            _ => "",
                        };
                        let said = if wind.is_empty() { format!("{m}") } else { wind.into() };
                        let tone = if wind.is_empty() { &c.mute } else { &c.text };
                        g += &format!("<g opacity=\"{o}\">{}</g>", text(at, by + z + 4.0, &said, z, tone, "middle"));
                    }
                    a += 5.0;
                }
                let said = format!("{:03}°", js_round(v) as i64 % 360);
                let z = (h * 0.36).min(18.0);
                let bw = width(&said, FN, 500) * z + 14.0;
                g + &rect(cx - bw / 2.0, by + 1.0, bw, z + 6.0, &c.low, "")
                    + &format!("<path d=\"M{} {}h12l-6 9Z\" fill=\"{acc}\"/>", n1(cx - 6.0), n1(by - 14.0))
                    + &text_in(cx, by + z + 0.5, &said, z, &c.text, "middle", FN, 500)
            }
            "ring" => {
                let r = w.min(h * 1.08) / 2.0 - 5.0;
                let cx = x + w / 2.0;
                let cy = y + r + 5.0 + ((h - r * 1.86 - 8.0) / 2.0).max(0.0);
                let (a0, a1, n, tk) = (PI * 0.75, PI * 2.25, 24.0, (r * 0.15).max(4.0));
                for i in 0..24 {
                    let i = f64::from(i);
                    let a = a0 + (a1 - a0) * i / n;
                    g += &format!(
                        "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"/>",
                        arc(cx, cy, r - tk / 2.0, a, a + (a1 - a0) / n * 0.78),
                        if i < f * n && live { color } else { &c.dim },
                        n1(tk)
                    );
                }
                if r > 40.0 {
                    let line = &c.line;
                    g += &format!(
                        "<path d=\"{}\" fill=\"none\" stroke=\"{line}\" stroke-width=\"1\"/><path d=\"{}\" fill=\"none\" stroke=\"{line}\" stroke-width=\"1\"/><path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.6\"/>",
                        arc(cx, cy, r + 3.5, a0, a1),
                        arc(cx, cy, r - tk - 4.0, a0, a1),
                        arc(cx, cy, r + 3.5, a0, a0 + (a1 - a0) * f.max(0.002))
                    );
                }
                if r > 58.0 && d.unit != "%" {
                    for (at, end) in [(-0.5, d.lo), (0.5, max)] {
                        let (ex, ey) = (cx + r * at, cy + r * 0.84);
                        g += &text_in(ex, ey, &format!("{end}"), 11.0, &c.mute, "middle", FT, 500);
                    }
                }
                let z = fit_in(&shown, r * 1.25, r * 0.62, 9.0, FN, 500);
                g += &text_in(cx, cy + z * 0.34, &shown, z, ink, "middle", FN, 500);
                if !unit.is_empty() && r > 34.0 {
                    let uz = (r * 0.18).max(10.0);
                    g += &text_in(cx, cy + z * 0.34 + r * 0.3, unit, uz, &c.mute, "middle", FT, 500);
                }
                g
            }
            "bar" => {
                let bh = (h * 0.22).clamp(5.0, 11.0);
                let by = y + h - bh - 3.0;
                let n = ((w - 16.0) / 12.0).floor().max(6.0);
                put(x + 8.0, y + (h - bh - 5.0) / 2.0, w - 16.0, (h - bh - 9.0).min(28.0), false)
                    + &self.bricks(
                        [x + 8.0, by, bh],
                        n as usize,
                        (w - 16.0) / n,
                        if live { f * n } else { -1.0 },
                        color,
                    )
            }
            "scale" => {
                let y0 = y + h - 12.0;
                g += &put(x + 8.0, y + (h - 20.0) / 2.0, w - 16.0, (h * 0.36).min(42.0).min(h - 22.0), false);
                for i in 0..=20 {
                    let big = i % 5 == 0;
                    let at = x + 9.0 + (w - 18.0) * f64::from(i) / 20.0;
                    let (up, long) = if big { (4.0, 10.0) } else { (0.0, 6.0) };
                    g += &rect(at, y0 - up, 1.0, long, &c.mute, "opacity=\".6\"");
                }
                if live {
                    let px = x + 9.0 + (w - 18.0) * f;
                    g += &rect(x + 9.0, y0 + 7.0, (w - 18.0) * f, 2.0, color, "");
                    g += &format!("<path d=\"M{} {}h10l-5 8Z\" fill=\"{color}\"/>", n1(px - 5.0), n1(y0 - 11.0));
                }
                g
            }
            "graph" => {
                let nw = (w * 0.42).min(130.0);
                g += &put(x + 8.0, y + h / 2.0, nw - 10.0, (h * 0.5).min(38.0), false);
                let trail = self.trails.get(&it.t).map_or(&[][..], Vec::as_slice);
                let (gx, gw) = (x + nw + 4.0, w - nw - 12.0);
                let lo = trail.iter().copied().fold(v, f64::min) - 2.0;
                let hi = trail.iter().copied().fold(v, f64::max) + 2.0;
                if live && trail.len() > 2 {
                    let points: Vec<String> = trail
                        .iter()
                        .enumerate()
                        .map(|(i, q)| {
                            let at = y + 6.0 + (h - 14.0) * (1.0 - (q - lo) / (hi - lo));
                            format!("{} {}", n1(gx + gw * i as f64 / 89.0), n1(at))
                        })
                        .collect();
                    g += &format!(
                        "<path d=\"M{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.6\"/>",
                        points.join("L")
                    );
                }
                g + &rect(gx, y + h - 5.0, gw, 1.0, &c.line, "")
            }
            _ => {
                let most = (h * 0.78).min(38.0).min(if h > 70.0 { h * 0.42 } else { 99.0 });
                if y != 0.0 && !it.label().is_empty() {
                    put(x + 8.0, y + h / 2.0, w - 14.0, most, false)
                } else {
                    put(x + w / 2.0, y + h / 2.0, w - 12.0, most, true)
                }
            }
        }
    }

    /// The picture of `it` at `w` × `h`.
    pub fn render(&self, it: &Item, w: f64, h: f64) -> String {
        self.render_foot(it, w, h, None, false)
    }

    pub(super) fn render_foot(&self, it: &Item, w: f64, h: f64, foot: Option<&[(u8, String)]>, neck: bool) -> String {
        let (d, c, s) = (it.def(), self.c, self.s);
        let acc = it.text("accent").unwrap_or(&c.acc);
        let (shape, own_bg) = (it.shape(), it.text("bg"));
        let path = shape_path(shape, w, h, 1.0);
        let kind = d.kind.as_str();
        let mut g = String::new();
        if let (Some(bg), "button" | "strip") = (own_bg, kind) {
            let cover = it.number("bgA").unwrap_or(0.5);
            g += &format!("<path d=\"{path}\" fill=\"{bg}\" fill-opacity=\"{cover}\"/>");
        }
        let ground = |path: &str| format!("<path d=\"{path}\" fill=\"{}\" fill-opacity=\".72\"/>", c.btn);
        let label_color = it.text("labelColor");
        match kind {
            "button" => {
                if own_bg.is_none() {
                    g += &ground(&path);
                }
                let toggle = it.text("look").or(d.look.as_deref()) == Some("toggle");
                let label = Some(it.label());
                let look =
                    Button { acc, label, label_color, path: &path, shape, toggle, plain: false, foot: foot.is_some() };
                return g + &self.button(w, h, &it.t, &look);
            }
            "strip" => {
                for hit in hits_of(it, w, h) {
                    let look = Button { acc, label_color, path: &hit.path, shape, ..Button::default() };
                    g += &format!(
                        "<g transform=\"translate({} 0)\">{}{}</g>",
                        n1(hit.x),
                        if own_bg.is_some() { String::new() } else { ground(&hit.path) },
                        self.button(hit.w, h, &hit.act, &look)
                    );
                }
                return g;
            }
            "decor" => return self.decor(it, w, h),
            _ => {}
        }
        let label = it.label();
        let tools = self.edit && it.rot() == 0 && w >= 170.0 && h >= 60.0;
        let (head, y) = self.head(it, label, w, h, if tools { 88.0 } else { 0.0 });
        g += &head;
        if kind == "party" {
            return g;
        }
        let dead = !d.always && (!self.on || !s.link);
        let ship_only = d.ctx == "ship";
        if kind == "num" && it.text("view").unwrap_or(&d.view) == "bar" && !label.is_empty() && h >= 32.0 && w >= 86.0 {
            let v = self.value(&d.id);
            let live = !dead && !(ship_only && !s.in_ship()) && !v.is_nan();
            let v = if live { v } else { 0.0 };
            let off = live && d.id == "shields" && !shields_up(s);
            let level = if live && !off { self.level(&d.id, v) } else { "" };
            let color = c.level(level, acc);
            let shown = match (live, off) {
                (false, _) => "—".into(),
                (_, true) => "Выкл.".into(),
                _ if d.unit == "%" => format!("{}%", self.written(&d.id, v)),
                _ if !d.unit.is_empty() => format!("{} {}", self.written(&d.id, v), d.unit),
                _ => self.written(&d.id, v),
            };
            let room = if self.edit && w >= 170.0 && h >= 60.0 { 60.0 } else { 0.0 };
            let bh = (h * 0.15).clamp(5.0, 12.0);
            let vz = (h * 0.4).min(30.0).min(w * 0.2);
            let y0 = ((h - vz - bh - 7.0) / 2.0).max(1.0);
            let n = ((w - 16.0) / 11.0).floor().max(8.0);
            let f = if live && !off { ((v - d.lo) / (d.max - d.lo)).clamp(0.0, 1.0) } else { 0.0 };
            let z = fit(label, w - 26.0 - width(&shown, FN, 500) * vz - room, 14.0, 9.5);
            let ink = if level.is_empty() { &c.text } else { color };
            return text(8.0, y0 + vz * 0.82, label, z, label_color.unwrap_or(&c.mute), "start")
                + &text_in(w - 8.0 - room, y0 + vz * 0.86, &shown, vz, ink, "end", FN, 500)
                + &self.bricks([8.0, y0 + vz + 6.0, bh], n as usize, (w - 16.0) / n, f * n, color);
        }
        let below = h - y;
        let away = ship_only && !dead && !s.in_ship();
        match kind {
            "holo" => return g + &self.holo(w, h, y, acc, neck),
            "figure" => return g + &self.figure(w, h, y, acc, neck),
            _ if away => return g + &self.note(w, h, y, "Не в корабле"),
            "switches" => {
                let hits = hits_of(it, w, h);
                for hit in &hits {
                    let rule = if hit.y > hits[0].y + 1.0 {
                        let end = n1(hit.w - 8.0);
                        format!("<path d=\"M8 0H{end}\" stroke=\"{}\" stroke-width=\"1\"/>", c.line)
                    } else {
                        String::new()
                    };
                    let look =
                        Button { acc, label_color, path: &hit.path, plain: true, toggle: true, ..Button::default() };
                    g += &format!(
                        "<g transform=\"translate({} {})\">{rule}{}</g>",
                        n1(hit.x),
                        n1(hit.y),
                        self.button(hit.w, hit.h, &hit.act, &look)
                    );
                }
            }
            "num" => {
                let v = if dead { 0.0 } else { self.value(&d.id) };
                g += &self.number(it, d, 0.0, y, w, below, v, acc, !dead);
            }
            "text" => g += &self.words_view(it, d, w, h, y, dead),
            "fuel" => g += &self.fuel(w, y, below, acc, dead),
            "sides" => g += &self.sides(w, y, below, acc, dead),
            "pwr" => g += &self.supply(w, y, below, dead),
            "injuries" => g += &self.injuries(w, y, below, dead, foot),
            "vitals" => g += &self.vitals(w, y, below, acc, dead, foot.is_some()),
            "alarms" => g += &self.lamps(w, y, below, dead),
            "contract" => g += &self.contract(w, h, y, acc, dead),
            _ => {}
        }
        g
    }

    fn words_view(&self, it: &Item, d: &Def, w: f64, h: f64, y: f64, dead: bool) -> String {
        let (c, below) = (self.c, h - y);
        let v = if dead { "—".into() } else { self.words(&d.id) };
        let z = fit(&v, w - 14.0, (below * 0.7).min(24.0), 9.5);
        let mid = if it.label().is_empty() { below / 2.0 } else { (below / 2.0).min(26.0) };
        let mut g = String::new();
        if !dead && self.busy(&d.id) {
            let n = ((w - 16.0) / 9.0).floor().max(6.0);
            let p = if self.calm { -1.0 } else { self.now / 90.0 % (n + 6.0) };
            for i in 0..n as usize {
                let i = i as f64;
                let o = if self.calm {
                    0.6
                } else {
                    (1.0 - (p - i).max(0.0) / 6.0).max(0.2) * if i > p { 0.2 } else { 1.0 }
                };
                g += &format!(
                    "<path d=\"M{} {}h6l-2 5h-6Z\" fill=\"{}\" opacity=\"{}\"/>",
                    n1(10.0 + i * 9.0),
                    n1(h - 9.0),
                    c.warn,
                    n1(o)
                );
            }
        }
        if z >= 13.0 || below < 44.0 {
            let tone = if v == "—" || v == "Не в корабле" {
                &c.mute
            } else {
                c.level(if dead { "" } else { self.tone(&d.id) }, &c.text)
            };
            return g + &text(8.0, y + mid + z * 0.35, &v, z, tone, "start");
        }
        match wrap(&v, w - 16.0, 13.0, (below / 17.0).floor() as usize) {
            Some(lines) => {
                for (i, line) in lines.iter().enumerate() {
                    let at = y + below / 2.0 + 5.0 + (i as f64 - (lines.len() - 1) as f64 / 2.0) * 17.0;
                    g += &text(8.0, at, line, 13.0, &c.text, "start");
                }
                g
            }
            None => g + &text(8.0, y + below / 2.0 + 4.0, &v, z, &c.text, "start"),
        }
    }

    fn fuel(&self, w: f64, y: f64, h: f64, acc: &str, dead: bool) -> String {
        let (c, s, cw) = (self.c, self.s, w / 3.0);
        let cap = h > 78.0 && cw > 54.0;
        let mut g = String::new();
        for (i, (name, key)) in
            [("Водород", "hydrogen"), ("Топливо QT", "quantum"), ("Форсаж", "boost")].iter().enumerate()
        {
            let r = (cw * 0.42).min((h - if cap { 20.0 } else { 4.0 }) / 2.0);
            let (cx, cy) = (cw * (i as f64 + 0.5), y + r + 4.0);
            let none = dead || *key == "quantum" && s.vehicle() || s.n(key).is_nan();
            let v = if none { 0.0 } else { s.n(key) };
            let color = if none { acc } else { c.level(low_bad(v, 35.0, 15.0), acc) };
            let said = if none { "—".into() } else { format!("{}%", whole(v)) };
            for j in 0..16 {
                let j = f64::from(j);
                let q = PI * 0.75 + PI * 1.5 * j / 16.0;
                g += &format!(
                    "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"/>",
                    arc(cx, cy, r * 0.88, q, q + PI * 1.5 / 16.0 * 0.75),
                    if j < v / 100.0 * 16.0 { color } else { &c.dim },
                    n1(r * 0.2)
                );
            }
            let z = fit_in(&said, r * 1.3, r * 0.42, 7.0, FN, 500);
            g += &text_in(cx, cy + r * 0.13, &said, z, &c.text, "middle", FN, 500);
            if cap {
                let z = fit_in(name, cw - 6.0, 12.5, 9.5, FT, 500);
                g += &text_in(cx, cy + r + 13.0, name, z, &c.mute, "middle", FT, 500);
            }
        }
        g
    }

    fn sides(&self, w: f64, y: f64, h: f64, acc: &str, dead: bool) -> String {
        let (c, s) = (self.c, self.s);
        let (cx, cy, r) = (w / 2.0, y + h / 2.0, (w * 0.3).min(h * 0.36));
        let keys = face_keys(self.faces);
        let n = keys.len();
        let (up, half) = (!dead && shields_up(s), PI / n as f64 - 0.12);
        let q = |v: f64| n1(r * v);
        let mut g = format!(
            "<path d=\"M{} {}l{} {}l{} {}l{} {}l{} {}h{}l{} {}l{} {}l{} {}Z\" fill=\"{acc}\" fill-opacity=\".1\" stroke=\"{acc}\"/>",
            n1(cx),
            n1(cy - r * 0.62),
            q(0.2),
            q(0.45),
            q(0.42),
            q(0.5),
            q(-0.42),
            q(-0.02),
            q(-0.06),
            q(0.24),
            q(-0.28),
            q(-0.06),
            q(-0.24),
            q(-0.42),
            q(0.02),
            q(0.42),
            q(-0.5)
        );
        for key in keys {
            let k = face(key);
            let (_, _, dx, dy) = FACE[k];
            let v = if up && !s.n(key).is_nan() { s.n(key) } else { 0.0 };
            let fl = if up && self.alarms != Alarms::Lamps { self.flash(k) } else { 0.0 };
            let weak = self.weak(k, 50.0);
            let bad = up && (weak || fl > 0.0);
            let mid = dy.atan2(dx);
            let ghost = if fl > 0.0 { v.max(self.watch.ghost[k]) } else { v };
            let ring = |a: f64, b: f64, color: &str, more: &str| {
                format!(
                    "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"8\"{more}/>",
                    arc(cx, cy, r, mid + half * a, mid + half * b)
                )
            };
            g += &ring(-1.0, 1.0, &c.dim, "");
            if n > 1 && ghost > v + 1.0 {
                g += &ring(v / 100.0 - 1.0, 1.0 - v / 100.0, &c.bad, &format!(" opacity=\"{}\"", n1(fl)));
            }
            if v > 1.0 {
                let spans: Vec<(f64, f64)> = if v > 99.0 {
                    vec![(-1.0, 1.0)]
                } else if n == 1 {
                    vec![(0.0, v / 50.0 - if v > 50.0 { 0.001 } else { 0.0 })]
                } else {
                    vec![(-1.0, v / 100.0 - 1.0), (1.0 - v / 100.0, 1.0)]
                };
                for (a, b) in spans {
                    g += &ring(a, b, if weak { &c.bad } else { acc }, "");
                }
            }
            if fl > 0.0 && n > 1 {
                let (hx, hy) = (n1(cx + r * dx), n1(cy + r * dy));
                g += &format!(
                    "<circle cx=\"{hx}\" cy=\"{hy}\" r=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2.5\" opacity=\"{}\"/><circle cx=\"{hx}\" cy=\"{hy}\" r=\"5\" fill=\"{}\"/>",
                    n1(6.0 + (1.0 - fl) * 12.0),
                    c.bad,
                    n1(fl),
                    c.bad
                );
            }
            let said = if dead || up && s.n(key).is_nan() {
                "—".into()
            } else if up {
                format!("{}%", whole(v))
            } else {
                "Выкл.".to_string()
            };
            let z = (h * 0.11).min(20.0).min(w * 0.09);
            if z < 9.0 {
                continue;
            }
            let ink = if bad { &c.bad } else { &c.text };
            g += &if dx != 0.0 {
                let size = fit_in("100%", w / 2.0 - r - 16.0, z, 8.0, FN, 500);
                let anchor = if dx > 0.0 { "start" } else { "end" };
                text_in(cx + dx * (r + 13.0), cy + z * 0.35, &said, size, ink, anchor, FN, 500)
            } else {
                let at = cy + dy * (r + 10.0) + if dy > 0.0 { z * 0.75 } else { 0.0 };
                text_in(cx, at, &said, z, ink, "middle", FN, 500)
            };
        }
        g
    }

    fn supply(&self, w: f64, y: f64, h: f64, dead: bool) -> String {
        let c = self.c;
        // The simulator knows one switch for what the game tells apart.
        let of = |key: &str| self.s.b(key).or_else(|| self.sim.then(|| self.s.on("power")));
        let list = [
            ("Реактор", of("power")),
            ("Двигатели", of("pwT")),
            ("Оружие", of("pwW")),
            ("Щиты", of("pwS")),
            ("Охлаждение", of("pwCool")),
            ("Сенсоры", of("pwSens")),
            ("Кислород", of("pwLife")),
            ("Гравитация", of("pwGrav")),
        ];
        let cols = if w > 300.0 { 4 } else { 2 };
        let (cw, rh) = (w / cols as f64, h / (8 / cols) as f64);
        list.iter()
            .enumerate()
            .map(|(i, (name, on))| {
                let (x, at) = ((i % cols) as f64 * cw + 8.0, y + ((i / cols) as f64 + 0.5) * rh);
                let on = *on == Some(true) && !dead;
                let color = if dead {
                    &c.line
                } else if on {
                    &c.good
                } else {
                    &c.mute
                };
                let ink = if on { &c.text } else { &c.mute };
                format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"4\" fill=\"{}\" stroke=\"{color}\" stroke-width=\"1.4\"/>{}",
                    n1(x + 4.0),
                    n1(at),
                    if on { color } else { "none" },
                    text_in(
                        x + 14.0,
                        at + 4.5,
                        name,
                        fit_in(name, cw - 24.0, 13.0, 8.0, FT, 500),
                        ink,
                        "start",
                        FT,
                        500
                    )
                )
            })
            .collect()
    }

    fn injuries(&self, w: f64, y: f64, h: f64, dead: bool, foot: Option<&[(u8, String)]>) -> String {
        let (c, s) = (self.c, self.s);
        let fallback;
        let hurt = if let Some(parts) = foot {
            parts
        } else {
            fallback = hurt_of(s).into_iter().map(|k| (s.inj[k], BODY[k].1.to_string())).collect::<Vec<_>>();
            &fallback
        };
        let Some(&(worst, _)) = hurt.first().filter(|_| !dead) else {
            let words = if dead || foot.is_some() && !s.n("health").is_finite() {
                "—"
            } else {
                "Травм не отмечено"
            };
            return text(8.0, y + h / 2.0 + 5.0, words, 16.0, &c.mute, "start");
        };
        let hz = (h * 0.2).min(20.0).min(fit("Кровать T3, T2 или T1", w - 20.0, 20.0, 9.0));
        let y0 = y + hz + 6.0;
        let two = hurt.len() > 3 && w > 300.0;
        let rows = if two { hurt.len().div_ceil(2) } else { hurt.len() };
        let rh = ((h - hz - 12.0) / rows as f64).min(30.0);
        let cw = if two { w / 2.0 } else { w };
        // A short card can run out of vertical space even with only four injuries.
        if foot.is_some() && rh * 0.72 < 9.0 {
            let cols = if w >= 220.0 && hurt.len() >= 4 { 2 } else { 1 };
            let rows = hurt.len().div_ceil(cols);
            let row = (h / (rows + 1) as f64).min(18.0);
            let cw = w / cols as f64;
            let z = (row * 0.93).min(14.0);
            let mut list =
                text(4.0, y + row * 0.82, &format!("Кровать {}", bed(worst)), z, &severity_color(c, worst), "start");
            for (i, (tier, name)) in hurt.iter().enumerate() {
                let x = (i / rows) as f64 * cw;
                let base = y + row * ((i % rows) as f64 + 1.82);
                list += &text(x + 4.0, base, name, z, &c.text, "start");
                list += &text(x + cw - 4.0, base, &format!("T{tier}"), z, &severity_color(c, *tier), "end");
            }
            return list;
        }
        let mut g = text(8.0, y + hz + 1.0, &format!("Кровать {}", bed(worst)), hz, &severity_color(c, worst), "start");
        for (i, &(tier, ref name)) in hurt.iter().enumerate() {
            let color = severity_color(c, tier);
            let x = if two { (i / rows) as f64 } else { 0.0 } * cw + 8.0;
            let at = y0 + (i % rows) as f64 * rh + rh * 0.5 + 7.0;
            let said =
                if foot.is_some() && cw < 210.0 { format!("T{tier}") } else { format!("{}, T{tier}", severity(tier)) };
            let z = (rh * 0.72).min(14.0);
            let rz = fit(&said, cw * 0.48, z, 8.0);
            let nz = fit(name, cw - 30.0 - width(&said, FT, 600) * rz, z, 8.0);
            g += &rect(x, at - z * 0.75, 4.0, z * 0.9, &color, "");
            g += &text(x + 11.0, at, name, nz, &c.text, "start");
            g += &text(x + cw - 18.0, at, &said, rz, &color, "end");
        }
        g
    }

    fn vitals(&self, w: f64, y: f64, h: f64, acc: &str, dead: bool, foot: bool) -> String {
        let (c, s) = (self.c, self.s);
        let cols = if w > 230.0 { 2 } else { 1 };
        let (rh, cw) = (h / (4 / cols) as f64, w / cols as f64);
        let thick = if rh > 34.0 { 7.0 } else { 4.0 };
        let list = [
            ("Здоровье", "health", 60.0, 30.0),
            ("Кислород", "o2", 35.0, 15.0),
            ("Голод", "hunger", 35.0, 15.0),
            ("Жажда", "thirst", 35.0, 15.0),
        ];
        let mut g = String::new();
        for (i, (name, key, warn, bad)) in list.iter().enumerate() {
            let (x, at) = ((i % cols) as f64 * cw + 8.0, y + (i / cols) as f64 * rh);
            let none = dead || s.n(key).is_nan();
            let v = if none { 0.0 } else { s.n(key) };
            let level = if none { "" } else { low_bad(v, *warn, *bad) };
            let color = c.level(level, acc);
            let said = if none { "—".into() } else { format!("{}%", whole(v)) };
            let bw = cw - 16.0;
            if foot && rh < 25.0 {
                let ink = if level.is_empty() { &c.text } else { color };
                let z = (rh * 0.75).min(14.0);
                let base = at + rh * 0.75;
                g += &text_in(x, base, name, fit(name, bw * 0.6, z, 8.0), &c.mute, "start", FT, 500);
                g += &text_in(x + bw, base, &said, z, ink, "end", FN, 500);
                continue;
            }
            let vz = (rh * 0.5).min(24.0).min(bw * 0.3);
            let ink = if level.is_empty() { &c.text } else { color };
            let z = fit_in(name, bw - width(&said, FN, 500) * vz - 6.0, 14.0, 9.5, FT, 500);
            g += &text_in(x + bw, at + rh * 0.56, &said, vz, ink, "end", FN, 500);
            g += &text_in(x, at + rh * 0.56, name, z, &c.mute, "start", FT, 500);
            g += &rect(x, at + rh * 0.56 + 6.0, bw, thick, &c.dim, "");
            g += &rect(x, at + rh * 0.56 + 6.0, bw * v / 100.0, thick, color, "");
        }
        g
    }

    /// The ten warnings: told, loud, how often it blinks, and whether the system behind it is off.
    fn lamps(&self, w: f64, y: f64, h: f64, dead: bool) -> String {
        let (c, s) = (self.c, self.s);
        let out = |key: &str| s.b(key) == Some(false);
        let lit = |key: &str, own: bool| s.b(key).unwrap_or(own);
        let low = (0..face_keys(self.faces).len()).any(|k| self.weak(k, 1.0));
        let near = s.on("near") || s.n("radarAlt") > 2.0 && s.n("radarAlt") < 30.0;
        let drive = !s.vehicle() && s.on("power") && s.n("quantum") < 15.0;
        let list = [
            ("PWR", lit("wPwr", false), false, 0.0, out("power")),
            ("WPN", lit("wWpn", false), false, 0.0, out("pwW")),
            ("THR", lit("wThr", false), false, 0.0, out("pwT")),
            ("SHLD", low || s.on("wShld"), true, 0.0, out("pwS")),
            ("COOL", lit("wCool", false), false, 0.0, out("power")),
            ("QDRV", drive || s.on("wQdrv"), false, 0.0, out("power") || s.vehicle()),
            ("RADR", s.on("lock"), true, 1.2, out("power")),
            ("PROX", near, false, 0.0, false),
            ("HIT", s.on("hit"), true, 2.0, false),
            ("MISL", s.on("missile"), true, 2.0, false),
        ];
        let rows = if w < 380.0 { 2 } else { 1 };
        let n = list.len() / rows;
        let (cw, rh) = (w / n as f64, h / rows as f64);
        let mut g = String::new();
        for (i, (name, on, loud, hz, off)) in list.iter().enumerate() {
            let (x, at) = ((i % n) as f64 * cw + 2.0, y + (i / n) as f64 * rh + 2.0);
            let act = *on && !dead;
            let bh = (rh - 4.0).min(34.0);
            g += &if act {
                let cover = n1(0.12 + 0.5 * if *hz > 0.0 { self.blink(*hz) } else { 0.5 });
                let color = if *loud { &c.bad } else { &c.warn };
                rect(x, at + (rh - 4.0 - bh) / 2.0, cw - 4.0, bh, color, &format!("fill-opacity=\"{cover}\""))
            } else {
                let color = if dead || *off { c.line.clone() } else { blend(&c.good, &c.bg, 0.5) };
                rect(x + cw / 2.0 - 12.0, at + (rh - 4.0) / 2.0 + 9.0, 20.0, 2.0, &color, "")
            };
            let ink = if act {
                "#fff".into()
            } else if *off {
                blend(&c.mute, &c.bg, 0.45)
            } else {
                c.mute.clone()
            };
            let z = fit(name, cw - 10.0, 13.0, 7.0);
            g += &text(x + cw / 2.0 - 2.0, at + (rh - 4.0) / 2.0 + 4.5, name, z, &ink, "middle");
        }
        g
    }

    fn contract(&self, w: f64, h: f64, y0: f64, acc: &str, dead: bool) -> String {
        let (c, s) = (self.c, self.s);
        if dead {
            return self.note(w, h, y0, "—");
        }
        let title = s.said("contract");
        if title.is_empty() {
            return self.note(w, h, y0, "Нет контракта");
        }
        let below = h - y0;
        let mut y = y0 + 18.0;
        let mut g = String::new();
        match wrap(title, w - 16.0, 16.0, 2).filter(|lines| below >= lines.len() as f64 * 19.0 + 4.0) {
            Some(lines) => {
                for line in lines {
                    g += &text(8.0, y, &line, 16.0, &c.text, "start");
                    y += 19.0;
                }
            }
            None => {
                let z = fit(title, w - 16.0, 14.0, 8.0);
                return text(8.0, y0 + below / 2.0 + z * 0.35, title, z, &c.text, "start");
            }
        }
        if h - y > 14.0 && !s.n("prog").is_nan() {
            g += &rect(8.0, y - 6.0, w - 16.0, 5.0, &c.dim, "");
            g += &rect(8.0, y - 6.0, (w - 16.0) * s.n("prog") / 100.0, 5.0, acc, "");
            y += 18.0;
        }
        if let Some(lines) = wrap(s.said("goal"), w - 16.0, 14.0, 2)
            && h - y > lines.len() as f64 * 17.0 - 14.0
        {
            for line in lines {
                g += &text_in(8.0, y, &line, 14.0, &c.mute, "start", FT, 500);
                y += 17.0;
            }
        }
        g
    }
}

/// Where an element can be pressed: a button everywhere, a block in each of its cells.
pub fn hits_of(it: &Item, w: f64, h: f64) -> Vec<Hit> {
    let d = it.def();
    match d.kind.as_str() {
        "button" => {
            vec![Hit { act: it.t.clone(), x: 0.0, y: 0.0, w, h, path: shape_path(it.shape(), w, h, 1.0) }]
        }
        "switches" => {
            let n = d.acts.len();
            let y0 = if !it.label().is_empty() && h >= 46.0 && w >= 40.0 { 23.0 } else { 4.0 };
            let room = h - y0 - 2.0;
            let cols = if room / (n as f64) < 26.0 && w >= 340.0 { 2 } else { 1 };
            let rows = n.div_ceil(cols);
            let (rh, cw) = ((room / rows as f64).min(50.0), w / cols as f64);
            let place = |(i, act): (usize, &String)| Hit {
                act: act.clone(),
                x: (i / rows) as f64 * cw,
                y: y0 + (i % rows) as f64 * rh,
                w: cw,
                h: rh,
                path: shape_path("rect", cw, rh, 1.0),
            };
            d.acts.iter().enumerate().map(place).collect()
        }
        "strip" => {
            let shares = d.ratio.clone().unwrap_or_else(|| vec![1.0; d.acts.len()]);
            let (sum, gap) = (shares.iter().sum::<f64>(), 3.0);
            let mut x = 0.0;
            let place = |(act, share): (&String, &f64)| {
                let cw = (w - gap * (shares.len() - 1) as f64) * share / sum;
                let hit = Hit { act: act.clone(), x, y: 0.0, w: cw, h, path: shape_path(it.shape(), cw, h, 1.0) };
                x += cw + gap;
                hit
            };
            d.acts.iter().zip(&shares).map(place).collect()
        }
        _ => Vec::new(),
    }
}
