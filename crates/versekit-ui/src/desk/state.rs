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

//! What the desk shows: the elements it knows (`data.json`), the readings of one moment, how the sides of the shield
//! are followed, and the simulator that plays its scenes instead of the game.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One element of the desk.
#[derive(Clone, Debug, Deserialize)]
pub struct Def {
    pub id: String,
    pub cat: String,
    pub name: String,
    pub kind: String,
    pub min: [f64; 2],
    pub size: [f64; 2],
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub view: String,
    #[serde(default)]
    pub views: Vec<String>,
    #[serde(default)]
    pub lo: f64,
    #[serde(default)]
    pub max: f64,
    #[serde(default)]
    pub acts: Vec<String>,
    pub ratio: Option<Vec<f64>>,
    #[serde(default)]
    pub ctx: String,
    #[serde(default)]
    pub direct: bool,
    #[serde(default)]
    pub hold: bool,
    pub look: Option<String>,
    #[serde(default)]
    pub ab: String,
    pub say: Option<String>,
    #[serde(default)]
    pub page: bool,
    #[serde(default)]
    pub always: bool,
    /// The game tells its state.
    #[serde(default)]
    pub state: bool,
    pub help: Option<String>,
    /// The properties a decoration starts with.
    pub opts: Option<Map<String, Value>>,
    pub group: Option<String>,
}

impl Def {
    pub fn deco(&self) -> bool {
        self.opts.is_some()
    }

    /// Its name where it stands alone: "Оружие +" instead of "+".
    pub fn said(&self) -> &str {
        self.say.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Step {
    pub title: String,
    pub dur: f64,
    pub set: Map<String, Value>,
    pub hits: Vec<(f64, String, f64)>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Scene {
    pub id: String,
    pub group: String,
    pub name: String,
    pub tab: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Preset {
    pub name: String,
    pub items: Vec<Item>,
    #[serde(default)]
    pub sit: BTreeMap<String, Vec<Item>>,
}

/// One element placed on a tab. What the player set on it stands in `more`, under the names the shipped tabs use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub t: String,
    #[serde(default)]
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl Item {
    pub fn text(&self, key: &str) -> Option<&str> {
        self.more.get(key)?.as_str()
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.more.get(key)?.as_f64()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.more.get(key).is_some_and(|v| v.as_bool() == Some(true) || v.as_str().is_some_and(|s| !s.is_empty()))
    }

    pub fn def(&self) -> &'static Def {
        def(&self.t)
    }

    /// Turned clockwise by so many degrees.
    pub fn rot(&self) -> i32 {
        self.number("rot").unwrap_or(0.0) as i32
    }

    pub fn set(&mut self, key: &str, value: Option<Value>) {
        match value {
            Some(value) => self.more.insert(key.into(), value),
            None => self.more.remove(key),
        };
    }

    pub fn label(&self) -> &str {
        self.text("label").unwrap_or(&self.def().name)
    }

    pub fn shape(&self) -> &str {
        match self.def().kind.as_str() {
            "button" | "strip" => self.text("shape").unwrap_or("round"),
            "decor" => self.text("shape").unwrap_or("rect"),
            _ => "rect",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Data {
    defs: Vec<Def>,
    pub fit: BTreeMap<String, Vec<String>>,
    pub cats: Vec<(String, String)>,
    pub sits: Vec<(String, String)>,
    pub decor: Vec<(String, Vec<String>)>,
    pub dicon: Vec<(String, String, String)>,
    pub lines: Vec<(String, String)>,
    pub ends: Vec<(String, String)>,
    pub presets: BTreeMap<String, Preset>,
    pub scenes: Vec<Scene>,
    base: Map<String, Value>,
    pub ships: Vec<String>,
    makers: Vec<String>,
    faces: Vec<usize>,
    num: Vec<String>,
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("data.json")).expect("data.json of the desk"))
}

/// Every element, in the order they are offered.
pub fn defs() -> &'static [Def] {
    &data().defs
}

pub fn known(id: &str) -> Option<&'static Def> {
    static INDEX: OnceLock<BTreeMap<&'static str, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| defs().iter().enumerate().map(|(at, def)| (def.id.as_str(), at)).collect());
    index.get(id).map(|at| &defs()[*at])
}

/// The element `id`. What a saved tab names is checked with [`known`] when it is read.
pub fn def(id: &str) -> &'static Def {
    known(id).unwrap_or_else(|| panic!("unknown element {id}"))
}

pub fn sit_name(id: &str) -> &'static str {
    data().sits.iter().find(|(key, _)| key == id).map_or("", |(_, name)| name)
}

/// The path of a small picture for a decoration.
pub fn dicon(id: &str) -> &'static str {
    data().dicon.iter().find(|(key, ..)| key == id).map_or("", |(_, _, path)| path)
}

pub const BODY: [(&str, &str, f64, f64); 6] = [
    ("head", "Голова", 0.0, 17.2),
    ("torso", "Корпус", 0.0, 13.0),
    ("la", "Левая рука", 3.0, 10.6),
    ("ra", "Правая рука", -3.0, 10.6),
    ("ll", "Левая нога", 1.7, 5.0),
    ("rl", "Правая нога", -1.7, 5.0),
];

/// The readings of one moment. What nobody told is missing: numbers read as NaN, switches as `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct S {
    pub n: BTreeMap<String, f64>,
    pub b: BTreeMap<String, bool>,
    pub t: BTreeMap<String, String>,
    /// The tier of the injury of each part of [`BODY`], 0 for none.
    pub inj: [u8; 6],
    pub weapons: Vec<versekit_core::telemetry::Weapon>,
    pub link: bool,
    /// The number of the ship in the simulator.
    pub ship: usize,
    pub ship_name: String,
    pub maker: String,
    /// The class the model of the ship is looked up by.
    pub class: String,
    /// How many sides the shield has.
    pub faces: usize,
}

/// The classes of the ships of the simulator.
const CLASSES: [&str; 5] =
    ["AEGS_Gladius", "DRAK_Cutter", "RSI_Constellation_Andromeda", "AEGS_Idris_P_FW_25", "TMBL_Cyclone"];

impl S {
    pub fn n(&self, key: &str) -> f64 {
        self.n.get(key).copied().unwrap_or(f64::NAN)
    }

    pub fn b(&self, key: &str) -> Option<bool> {
        self.b.get(key).copied()
    }

    pub fn on(&self, key: &str) -> bool {
        self.b(key) == Some(true)
    }

    pub fn said(&self, key: &str) -> &str {
        self.t.get(key).map_or("", String::as_str)
    }

    pub fn in_ship(&self) -> bool {
        matches!(self.said("seat"), "ship" | "turret" | "vehicle")
    }

    pub fn vehicle(&self) -> bool {
        self.said("seat") == "vehicle"
    }

    pub fn put(&mut self, key: &str, value: &Value) {
        match (key, value) {
            ("link", Value::Bool(on)) => self.link = *on,
            ("ship", Value::Number(n)) => self.board(n.as_u64().unwrap_or(0) as usize),
            ("inj", Value::Object(parts)) => {
                self.inj = BODY.map(|(part, ..)| parts.get(part).and_then(Value::as_u64).unwrap_or(0) as u8);
            }
            (_, Value::Number(n)) => {
                self.n.insert(key.into(), n.as_f64().unwrap_or(f64::NAN));
            }
            (_, Value::Bool(on)) => {
                self.b.insert(key.into(), *on);
            }
            (_, Value::String(text)) => {
                self.t.insert(key.into(), text.clone());
            }
            _ => {}
        }
    }

    /// Sits in a ship of the simulator.
    pub fn board(&mut self, ship: usize) {
        let data = data();
        let ship = ship.min(data.ships.len() - 1);
        self.ship = ship;
        self.ship_name = data.ships[ship].clone();
        self.maker = data.makers[ship].clone();
        self.class = CLASSES[ship].into();
        self.faces = data.faces[ship];
    }

    /// The state the simulator starts with.
    pub fn base() -> S {
        let mut s = S::default();
        for (key, value) in &data().base {
            s.put(key, value);
        }
        s
    }
}

pub const FACE: [(&str, &str, f64, f64); 4] = [
    ("sf", "Перед", 0.0, -1.0),
    ("sb", "Зад", 0.0, 1.0),
    ("sl", "Левый борт", -1.0, 0.0),
    ("sr", "Правый борт", 1.0, 0.0),
];

pub fn face(key: &str) -> usize {
    FACE.iter().position(|(id, ..)| *id == key).unwrap_or(0)
}

/// The keys of the sides a shield with `count` of them has.
pub fn face_keys(count: usize) -> &'static [&'static str] {
    match count {
        1 => &["sf"],
        2 => &["sf", "sb"],
        _ => &["sf", "sb", "sl", "sr"],
    }
}

pub fn shield_avg(s: &S, faces: usize) -> f64 {
    let keys = face_keys(faces);
    keys.iter().map(|key| s.n(key)).sum::<f64>() / keys.len() as f64
}

pub fn shields_up(s: &S) -> bool {
    s.on("pwS") && s.said("mode") != "NAV" && s.said("qt") != "в пути"
}

/// Caption when shield readings are unavailable. Missing power telemetry is not a shutdown.
pub fn shield_status(s: &S) -> &'static str {
    if s.b("pwS").is_none() { "—" } else { "Выкл." }
}

/// Follows the shield: which side was charged, which one was just hit and what it held before.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub on: [bool; 4],
    prev: Option<(String, f64, [f64; 4])>,
    /// When a side was hit last, in milliseconds of the desk.
    pub hit_at: [Option<f64>; 4],
    pub ghost: [f64; 4],
    last: Option<usize>,
}

impl Watch {
    pub fn track(&mut self, s: &S, faces: usize, now: f64) {
        let keys = 0..face_keys(faces).len();
        let value = |k: usize| s.n(FACE[k].0);
        let same = self.prev.as_ref().is_some_and(|(ship, ..)| *ship == s.class);
        if self.prev.is_some() && !same {
            self.on = [false; 4];
        }
        for k in keys.clone() {
            // A side counts as lost only if it was charged before: after the start it fills from nothing.
            if !shields_up(s) {
                self.on[k] = false;
            } else if value(k) >= 50.0 {
                self.on[k] = true;
            }
        }
        if let Some((_, hull, before)) = self.prev.as_ref().filter(|_| same && s.link) {
            for k in keys.clone() {
                if s.on("hit") && before[k] - value(k) > 0.12 {
                    self.hit_at[k] = Some(now);
                    self.last = Some(k);
                    if self.ghost[k] <= before[k] {
                        self.ghost[k] = before[k];
                    }
                }
                if self.hit_at[k].is_none_or(|at| now - at > 500.0) && self.ghost[k] > value(k) {
                    self.ghost[k] = value(k).max(self.ghost[k] - 9.0);
                }
            }
            if s.on("hit") && hull - s.n("hull") > 0.06 && faces > 1 {
                let gone: Vec<usize> = keys.filter(|k| value(*k) < 1.0).collect();
                let side = if gone.len() == 1 { Some(gone[0]) } else { self.last.filter(|k| gone.contains(k)) };
                if let Some(side) = side {
                    self.hit_at[side] = Some(now);
                }
            }
        } else {
            self.hit_at = [None; 4];
            self.ghost = [0.0; 4];
            self.last = None;
        }
        self.prev = Some((s.class.clone(), s.n("hull"), std::array::from_fn(value)));
    }

    pub fn weak(&self, s: &S, k: usize, below: f64) -> bool {
        shields_up(s) && self.on[k] && s.n(FACE[k].0) < below
    }

    /// 1 the moment a side is hit, 0 a second later.
    pub fn flash(&self, k: usize, now: f64) -> f64 {
        self.hit_at[k].map_or(0.0, |at| (1.0 - (now - at) / 1000.0).max(0.0))
    }
}

/// Which layout of a tab fits what happens now.
pub fn situation(s: &S, on: bool) -> &'static str {
    if !on || !s.link || !s.in_ship() {
        "base"
    } else if s.on("lock") || s.on("missile") || s.on("hit") {
        "combat"
    } else if matches!(s.said("qt"), "в пути" | "наведение" | "охлаждение") || s.said("mode") == "NAV"
    {
        "nav"
    } else if s.said("seat") == "ship" && s.n("alt") > 5.0 && (s.n("gear") > 0.0 || s.n("radarAlt") < 300.0) {
        "landing"
    } else {
        "base"
    }
}

/// The last values of what can be drawn as a line.
pub type Trails = BTreeMap<String, Vec<f64>>;
pub const TRAILS: [&str; 5] = ["pulse", "speed", "g", "fps", "ping"];

pub fn note_trail(trails: &mut Trails, key: &str, value: f64) {
    if value.is_finite() {
        let trail = trails.entry(key.into()).or_default();
        trail.push(value);
        if trail.len() > 90 {
            trail.remove(0);
        }
    }
}

/// What the game answers in the simulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Ok,
    Refused,
    Silent,
    NoKey,
}

/// The simulator: plays the scenes. It never reaches the game.
#[derive(Clone, Debug)]
pub struct Sim {
    pub on: bool,
    pub play: bool,
    pub repeat: bool,
    pub rate: f64,
    pub scene: usize,
    pub step: usize,
    pub t: f64,
    pub answer: Answer,
    pub ship: Option<usize>,
    /// The sides of the shield, 0 as the ship has them.
    pub faces: usize,
    hit_left: f64,
    pub s: S,
    /// Where the numbers move to.
    pub to: BTreeMap<String, f64>,
    seed: u32,
}

impl Default for Sim {
    fn default() -> Sim {
        let mut sim = Sim {
            on: false,
            play: true,
            repeat: true,
            rate: 1.0,
            scene: 0,
            step: 0,
            t: 0.0,
            answer: Answer::Ok,
            ship: None,
            faces: 0,
            hit_left: 0.0,
            s: S::base(),
            to: BTreeMap::new(),
            seed: 1,
        };
        let flight = data().scenes.iter().position(|scene| scene.id == "flight").unwrap_or(0);
        sim.set_scene(flight, 0, &mut Watch::default());
        sim
    }
}

impl Sim {
    pub fn scene(&self) -> &'static Scene {
        &data().scenes[self.scene]
    }

    pub fn now(&self) -> &'static Step {
        &self.scene().steps[self.step]
    }

    pub fn faces(&self) -> usize {
        if self.faces == 0 { self.s.faces } else { self.faces }
    }

    pub fn set_scene(&mut self, scene: usize, step: usize, watch: &mut Watch) {
        self.scene = scene;
        self.t = 0.0;
        self.to.clear();
        *watch = Watch::default();
        self.s = S { link: self.s.link, ..S::base() };
        if let Some(ship) = self.ship {
            self.s.board(ship);
        }
        for i in 0..=step {
            let now = &data().scenes[scene].steps[i];
            self.apply(&now.set, i == 0 || i < step);
            if i < step {
                for (_, side, damage) in &now.hits {
                    self.strike(side, *damage, watch);
                }
                for key in ["sf", "sb", "sl", "sr", "hull"] {
                    if let Some(to) = self.to.get(key) {
                        self.s.n.insert(key.into(), *to);
                    }
                }
            }
        }
        // The numbers of the first step stand from the beginning.
        self.s.b.insert("hit".into(), false);
        self.hit_left = 0.0;
        self.step = step;
    }

    /// A hit: first the shield of that side, then the hull.
    pub fn strike(&mut self, side: &str, damage: f64, watch: &mut Watch) {
        let keys = face_keys(self.faces());
        watch.on[..keys.len()].fill(true);
        let side = if keys.contains(&side) { side } else { "sf" };
        let value = self.to.get(side).copied().unwrap_or_else(|| self.s.n(side));
        if value > 0.5 && shields_up(&self.s) {
            self.to.insert(side.into(), (value - damage).max(0.0));
        } else {
            let hull = self.to.get("hull").copied().unwrap_or_else(|| self.s.n("hull"));
            self.to.insert("hull".into(), (hull - damage * 0.4).max(4.0));
        }
        self.s.b.insert("hit".into(), true);
        self.hit_left = 1.3;
    }

    fn apply(&mut self, set: &Map<String, Value>, now: bool) {
        for (key, value) in set {
            if key == "ship" && self.ship.is_some() && set.get("seat").and_then(Value::as_str) != Some("vehicle") {
                continue;
            }
            if data().num.contains(key) {
                self.to.insert(key.clone(), value.as_f64().unwrap_or(0.0));
                if now {
                    self.s.put(key, value);
                }
            } else {
                self.s.put(key, value);
                if now && key == "gearTo" {
                    self.s.put("gear", value);
                }
            }
        }
    }

    fn chance(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.seed >> 8) / f64::from(1u32 << 24) - 0.5
    }

    pub fn tick(&mut self, dt: f64, watch: &mut Watch, trails: &mut Trails) {
        let share = (dt * 1.6 * self.rate).min(1.0);
        if self.play {
            let was = self.t;
            self.t += dt * self.rate;
            for (at, side, damage) in &self.now().hits {
                if *at > was && *at <= self.t {
                    self.strike(side, *damage, watch);
                }
            }
            if self.t >= self.now().dur {
                if self.step + 1 < self.scene().steps.len() {
                    self.step += 1;
                    self.t = 0.0;
                    self.apply(&self.now().set, false);
                } else if self.repeat {
                    self.step = 0;
                    self.t = 0.0;
                    self.apply(&self.now().set, false);
                } else {
                    self.play = false;
                    self.t = self.now().dur;
                }
            }
        }
        for (key, to) in &self.to {
            let now = self.s.n(key);
            let off = to - now;
            let fast = matches!(key.as_str(), "sf" | "sb" | "sl" | "sr" | "hull");
            let share = if fast { (share * 2.4).min(1.0) } else { share };
            self.s.n.insert(key.clone(), if off.abs() < 0.02 { *to } else { now + off * share });
        }
        // As in the game: how far is left comes only during the jump.
        let left = if self.s.said("qt") == "в пути" { (1.0 - self.t / self.now().dur).max(0.0) } else { 0.0 };
        self.s.n.insert("qtEta".into(), left * 54.0);
        self.s.n.insert("qtDist".into(), left * 28.4);
        if self.hit_left > 0.0 {
            self.hit_left -= dt;
            if self.hit_left <= 0.0 {
                self.s.b.insert("hit".into(), false);
            }
        }
        for (key, to) in [("gear", "gearTo"), ("vtol", "vtolTo")] {
            let (now, to) = (self.s.n(key), self.s.n(to));
            let off = to - now;
            if off != 0.0 {
                let step = dt / 2.4;
                self.s.n.insert(key.into(), if off.abs() < step { to } else { now + off.signum() * step });
            }
        }
        for key in TRAILS {
            let sway = match key {
                "pulse" => 3.0,
                "speed" if self.s.n("speed") > 5.0 => 3.0,
                "speed" => 0.0,
                "g" => 0.12,
                "fps" => 6.0,
                _ => 8.0,
            };
            let value = self.s.n(key) + self.chance() * sway;
            note_trail(trails, key, value);
        }
    }

    /// What a press of `act` changes in the simulator; false where it changes nothing it could show.
    pub fn run(&mut self, act: &str) -> bool {
        let s = &mut self.s;
        let mut flip = |key: &str| {
            let on = !s.on(key);
            s.b.insert(key.into(), on);
        };
        match act {
            "gear" | "vtol" => {
                let key = format!("{act}To");
                let to = if s.n(&key) > 0.0 { 0.0 } else { 1.0 };
                s.n.insert(key, to);
            }
            "doors" | "locks" | "lights" | "limiter" | "decoupled" | "gravity" | "prox" | "gsafe" | "esp" | "stab"
            | "core" | "wind" | "aero" | "stagger" | "lines" | "onepip" | "fade" | "lag" | "big" | "hud" | "gimbal"
            | "flash" | "helmet" => flip(act),
            "lightamp" => flip("amp"),
            "eWT" => flip("pwW"),
            "eST" => flip("pwS"),
            "eTT" => flip("pwT"),
            "power" => {
                let on = !s.on("power");
                for key in ["power", "pwW", "pwS", "pwT"] {
                    s.b.insert(key.into(), on);
                }
            }
            "ready" => {
                for key in ["ready", "power", "pwW", "pwS", "pwT"] {
                    s.b.insert(key.into(), true);
                }
            }
            "mode" => {
                let nav = s.said("mode") == "SCM";
                s.t.insert("mode".into(), if nav { "NAV" } else { "SCM" }.into());
                for key in ["sf", "sb", "sl", "sr"] {
                    self.to.insert(key.into(), if nav { 0.0 } else { 100.0 });
                }
            }
            _ => match oper_of(act) {
                Some(oper) => {
                    s.t.insert("oper".into(), oper.into());
                }
                None => return false,
            },
        }
        true
    }
}

/// The working mode a button sets.
pub fn oper_of(act: &str) -> Option<&'static str> {
    Some(match act {
        "modeFly" => "Полёт",
        "modeQt" => "Quantum",
        "modeGuns" => "Орудия",
        "modeScan" => "Сканирование",
        "modeMine" => "Добыча",
        "modeSalv" => "Утилизация",
        "modeFuel" => "Заправка",
        _ => return None,
    })
}
