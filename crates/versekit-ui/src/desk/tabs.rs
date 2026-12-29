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

//! The tabs of the desk: what lies where, for which situation, and every change the player makes to it. Places and
//! sizes are counted in steps of 10 mm; nothing here draws or reaches the game.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::FRAC_1_SQRT_2;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::state::{Item, data, def, known};

/// The setting the desk is saved in, as text.
pub const SETTING: &str = "telemetrie_pult";
const VERSION: u32 = 2;
const COLS: f64 = 50.0;
const ROWS: f64 = 27.0;
/// How many changes can be taken back.
const STEPS: usize = 80;
const SHIPPED: [&str; 5] = ["flight", "panel", "turret", "foot", "party"];
/// The situation every tab has.
pub const BASE: &str = "base";
/// The layout is chosen by what happens in the game.
pub const AUTO: &str = "auto";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub id: String,
    /// The shipped tab it came from, or `own`.
    pub kind: String,
    pub name: String,
    pub cols: f64,
    pub rows: f64,
    pub items: Vec<Item>,
    /// The layouts of the situations that have one of their own.
    #[serde(default)]
    pub sit: BTreeMap<String, Vec<Item>>,
    /// The situation it is pinned to, or [`AUTO`].
    #[serde(default = "auto")]
    pub pin: String,
    /// How the player turned the models; not kept, or every movement of the mouse would write the settings.
    #[serde(skip)]
    pub vw: BTreeMap<String, [f64; 9]>,
}

fn auto() -> String {
    AUTO.into()
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

fn full() -> String {
    "full".into()
}

/// What is saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub v: u32,
    pub tabs: Vec<Tab>,
    #[serde(default)]
    pub at: usize,
    #[serde(default = "one")]
    pub snap: f64,
    /// How loud the alarms are: `full`, `noglow` or `lamps`.
    #[serde(default = "full")]
    pub fx: String,
    /// The tab follows the seat of the player.
    #[serde(default = "yes")]
    pub auto: bool,
    /// The menu of the window is folded to its symbols.
    #[serde(default)]
    pub min: bool,
    /// Optional so older layouts and unknown display names keep their original tabs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub displays: BTreeMap<usize, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_instruments: BTreeMap<usize, BTreeSet<String>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Step {
    displays: BTreeMap<usize, String>,
    hidden_instruments: BTreeMap<usize, BTreeSet<String>>,
    tabs: Vec<Tab>,
    at: usize,
    sit: String,
}

/// A place in steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Room {
    pub fn of(it: &Item) -> Room {
        Room { x: it.x, y: it.y, w: it.w, h: it.h }
    }

    pub fn hits(self, b: Room) -> bool {
        self.x < b.x + b.w - 0.01
            && b.x < self.x + self.w - 0.01
            && self.y < b.y + b.h - 0.01
            && b.y < self.y + self.h - 0.01
    }

    fn put(self, it: &mut Item) {
        (it.x, it.y, it.w, it.h) = (self.x, self.y, self.w, self.h);
    }
}

pub struct Tabs {
    pub saved: Saved,
    pub edit: bool,
    /// The situation being edited.
    pub sit: String,
    /// The situation of now.
    pub auto: String,
    pub picked: BTreeSet<String>,
    /// The decoration picked by a second click, which now takes the clicks on it.
    pub deep: String,
    back: Vec<Step>,
    forth: Vec<Step>,
    next: u64,
}

impl Tabs {
    /// The tabs as shipped.
    pub fn shipped(follow: bool) -> Tabs {
        let saved = Saved {
            v: VERSION,
            tabs: Vec::new(),
            at: 0,
            snap: 1.0,
            fx: full(),
            auto: follow,
            displays: BTreeMap::new(),
            hidden_instruments: BTreeMap::new(),
            min: false,
        };
        let mut tabs = Tabs::with(saved);
        tabs.saved.tabs = SHIPPED.iter().map(|kind| tabs.fresh(kind)).collect();
        tabs
    }

    fn with(saved: Saved) -> Tabs {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Tabs {
            saved,
            edit: false,
            sit: BASE.into(),
            auto: BASE.into(),
            picked: BTreeSet::new(),
            deep: String::new(),
            back: Vec::new(),
            forth: Vec::new(),
            next: since.map_or(1, |since| since.as_micros() as u64),
        }
    }

    /// The tabs as saved; those shipped where nothing usable is saved. What a later version added is left out.
    pub fn read(text: Option<&str>, follow: bool) -> Tabs {
        let Some(mut saved) = text.and_then(|text| serde_json::from_str::<Saved>(text).ok()) else {
            return Tabs::shipped(follow);
        };
        saved.tabs = Tabs::checked(saved.tabs);
        if saved.tabs.is_empty() {
            return Tabs::shipped(follow);
        }
        saved.at = saved.at.min(saved.tabs.len() - 1);
        saved.snap = if saved.snap == 0.5 { 0.5 } else { 1.0 };
        let mut tabs = Tabs::with(saved);
        if tabs.saved.v < VERSION {
            if !tabs.saved.tabs.iter().any(|tab| tab.kind == "party") {
                let party = tabs.fresh("party");
                tabs.saved.tabs.push(party);
            }
            tabs.saved.v = VERSION;
        }
        tabs
    }

    /// `tabs` without what cannot be shown.
    pub fn checked(mut tabs: Vec<Tab>) -> Vec<Tab> {
        tabs.retain(|tab| (1.0..=200.0).contains(&tab.cols) && (1.0..=200.0).contains(&tab.rows));
        for tab in &mut tabs {
            let (cols, rows) = (tab.cols, tab.rows);
            let fits = |it: &Item| {
                known(&it.t).is_some()
                    && [it.x, it.y, it.w, it.h].iter().all(|v| v.is_finite())
                    && it.x >= -0.01
                    && it.y >= -0.01
                    && it.w >= 0.5
                    && it.h >= 0.5
                    && it.x + it.w <= cols + 0.01
                    && it.y + it.h <= rows + 0.01
            };
            tab.items.retain(fits);
            tab.sit.retain(|key, _| data().sits.iter().any(|(id, _)| id == key));
            tab.sit.values_mut().for_each(|items| items.retain(fits));
        }
        tabs
    }

    /// Adds `tabs` that came from a file and opens the first; a name already there gets a number.
    pub fn take_in(&mut self, tabs: Vec<Tab>) {
        self.note();
        let first = self.saved.tabs.len();
        for mut tab in tabs {
            tab.id = self.id();
            for items in std::iter::once(&mut tab.items).chain(tab.sit.values_mut()) {
                items.iter_mut().for_each(|it| it.id = self.id());
            }
            let taken = |name: &str| self.saved.tabs.iter().any(|own| own.name == name);
            if taken(&tab.name) {
                let free = (2..).map(|n| format!("{} {n}", tab.name)).find(|name| !taken(name));
                tab.name = free.unwrap_or_default();
            }
            self.saved.tabs.push(tab);
        }
        self.choose(first);
    }

    pub fn text(&self) -> String {
        serde_json::to_string(&self.saved).unwrap_or_default()
    }

    fn id(&mut self) -> String {
        self.next += 1;
        format!("{:x}", self.next)
    }

    fn fresh(&mut self, kind: &str) -> Tab {
        let preset = &data().presets[kind];
        let mut named =
            |items: &[Item]| -> Vec<Item> { items.iter().map(|it| Item { id: self.id(), ..it.clone() }).collect() };
        let items = named(&preset.items);
        let sit = preset.sit.iter().map(|(key, items)| (key.clone(), named(items))).collect();
        let mut tab = self.empty(kind, &preset.name);
        (tab.items, tab.sit) = (items, sit);
        tab
    }

    fn empty(&mut self, kind: &str, name: &str) -> Tab {
        Tab {
            id: self.id(),
            kind: kind.into(),
            name: name.into(),
            cols: COLS,
            rows: ROWS,
            items: Vec::new(),
            sit: BTreeMap::new(),
            pin: AUTO.into(),
            vw: BTreeMap::new(),
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.saved.tabs[self.saved.at]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.saved.tabs[self.saved.at]
    }

    /// The situation whose layout shows.
    pub fn shown(&self) -> &str {
        let tab = self.tab();
        let key = if self.edit {
            &self.sit
        } else if tab.pin == AUTO {
            &self.auto
        } else {
            &tab.pin
        };
        if tab.sit.contains_key(key) { key } else { BASE }
    }

    pub fn list(&self) -> &[Item] {
        let tab = self.tab();
        tab.sit.get(self.shown()).unwrap_or(&tab.items)
    }

    pub fn find(&self, id: &str) -> Option<&Item> {
        self.list().iter().find(|it| it.id == id)
    }

    /// The layout being edited; one of its own begins as the usual one.
    fn own(&mut self) -> &mut Vec<Item> {
        let sit = self.sit.clone();
        let tab = self.tab_mut();
        if sit == BASE {
            return &mut tab.items;
        }
        let usual = tab.items.clone();
        tab.sit.entry(sit).or_insert(usual)
    }

    fn step(&self) -> Step {
        Step {
            displays: self.saved.displays.clone(),
            hidden_instruments: self.saved.hidden_instruments.clone(),
            tabs: self.saved.tabs.clone(),
            at: self.saved.at,
            sit: self.sit.clone(),
        }
    }

    /// Notes how it is now, before a change.
    pub fn note(&mut self) {
        let step = self.step();
        self.back.push(step);
        if self.back.len() > STEPS {
            self.back.remove(0);
        }
        self.forth.clear();
    }

    fn commit(&mut self, change: impl FnOnce(&mut Vec<Item>)) {
        self.note();
        change(self.own());
    }

    /// Changes one element without a new step back.
    pub fn alter(&mut self, id: &str, change: impl FnOnce(&mut Item)) {
        if let Some(it) = self.own().iter_mut().find(|it| it.id == id) {
            change(it);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forth.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(step) = self.back.pop() {
            self.forth.push(self.step());
            self.go_to(step);
        }
    }

    pub fn redo(&mut self) {
        if let Some(step) = self.forth.pop() {
            self.back.push(self.step());
            self.go_to(step);
        }
    }

    fn go_to(&mut self, step: Step) {
        self.saved.displays = step.displays;
        self.saved.hidden_instruments = step.hidden_instruments;
        (self.saved.tabs, self.saved.at, self.sit) = (step.tabs, step.at, step.sit);
        self.picked.clear();
        self.deep.clear();
    }

    pub fn set_edit(&mut self, on: bool) {
        self.sit = if on { self.shown().to_string() } else { BASE.into() };
        self.edit = on;
        self.deep.clear();
        self.picked.clear();
        if !on {
            self.back.clear();
            self.forth.clear();
        }
    }

    pub fn choose(&mut self, at: usize) -> bool {
        if at == self.saved.at || at >= self.saved.tabs.len() {
            return false;
        }
        self.saved.at = at;
        self.sit = BASE.into();
        self.picked.clear();
        self.deep.clear();
        true
    }

    // The tabs themselves.

    pub fn add_tab(&mut self) {
        self.note();
        let tab = self.empty("own", "Новая");
        self.saved.tabs.push(tab);
        self.choose(self.saved.tabs.len() - 1);
    }

    pub fn copy_tab(&mut self, at: usize) {
        self.note();
        let id = self.id();
        let tab = &self.saved.tabs[at];
        let copy = Tab { id, name: format!("{} 2", tab.name), ..tab.clone() };
        self.saved.tabs.insert(at + 1, copy);
        self.choose(at + 1);
    }

    pub fn remove_tab(&mut self, at: usize) {
        if self.saved.tabs.len() < 2 {
            return;
        }
        self.note();
        self.saved.tabs.remove(at);
        self.saved.at = at.saturating_sub(1);
        self.sit = BASE.into();
        self.picked.clear();
    }

    pub fn rename(&mut self, at: usize, name: &str) {
        let name = name.trim();
        if !name.is_empty() && self.saved.tabs[at].name != name {
            self.note();
            self.saved.tabs[at].name = name.into();
        }
    }

    /// Puts the tabs into `order`, their places of now.
    pub fn reorder(&mut self, order: &[usize]) {
        self.note();
        let open = self.tab().id.clone();
        self.saved.tabs = order.iter().map(|at| self.saved.tabs[*at].clone()).collect();
        self.saved.at = self.saved.tabs.iter().position(|tab| tab.id == open).unwrap_or(0);
    }

    pub fn is_shipped(&self, at: usize) -> bool {
        data().presets.contains_key(&self.saved.tabs[at].kind)
    }

    /// The whole tab with the layouts of its situations as it was shipped. Other tabs stay.
    pub fn restore(&mut self, at: usize) {
        if !self.is_shipped(at) {
            return;
        }
        self.note();
        let fresh = self.fresh(&self.saved.tabs[at].kind.clone());
        let tab = &mut self.saved.tabs[at];
        (tab.items, tab.sit) = (fresh.items, fresh.sit);
        tab.vw.clear();
        self.picked.clear();
    }

    /// The edited situation takes the usual layout again.
    pub fn drop_sit(&mut self) {
        self.note();
        let sit = self.sit.clone();
        self.tab_mut().sit.remove(&sit);
        self.picked.clear();
    }

    // Places.

    pub fn snap(&self, v: f64) -> f64 {
        (v / self.saved.snap + 0.5).floor() * self.saved.snap
    }

    /// Whether an element of `kind` may lie there; decorations lie anywhere.
    pub fn free(&self, room: Room, kind: &str, skip: &BTreeSet<String>) -> bool {
        def(kind).deco()
            || !self.list().iter().any(|o| !skip.contains(&o.id) && !o.def().deco() && room.hits(Room::of(o)))
    }

    pub fn inside(&self, room: Room) -> bool {
        let tab = self.tab();
        room.x >= 0.0 && room.y >= 0.0 && room.x + room.w <= tab.cols && room.y + room.h <= tab.rows
    }

    /// The first free place for something of this size.
    pub fn spot(&self, w: f64, h: f64) -> Option<(f64, f64)> {
        let (cols, rows, step) = (self.tab().cols, self.tab().rows, self.saved.snap);
        let mut y = 0.0;
        while y + h <= rows {
            let mut x = 0.0;
            while x + w <= cols {
                if !self.list().iter().any(|o| !o.def().deco() && Room { x, y, w, h }.hits(Room::of(o))) {
                    return Some((x, y));
                }
                x += step;
            }
            y += step;
        }
        None
    }

    pub fn add(&mut self, kind: &str, room: Room) {
        let id = self.id();
        let mut it = Item { t: kind.into(), id: id.clone(), ..Item::default() };
        room.put(&mut it);
        self.deep = if it.def().deco() { id.clone() } else { String::new() };
        self.commit(|list| list.push(it));
        self.picked = BTreeSet::from([id]);
    }

    pub fn remove(&mut self, ids: &BTreeSet<String>) {
        self.commit(|list| list.retain(|it| !ids.contains(&it.id)));
        self.picked.retain(|id| !ids.contains(id));
    }

    /// Puts copies into free places; false where some had none.
    pub fn paste(&mut self, copies: &[Item]) -> bool {
        self.note();
        let mut placed = BTreeSet::new();
        for it in copies {
            let Some((x, y)) = self.spot(it.w, it.h) else { continue };
            let it = Item { id: self.id(), x, y, ..it.clone() };
            placed.insert(it.id.clone());
            self.own().push(it);
        }
        let all = placed.len() == copies.len();
        self.picked = placed;
        all
    }

    /// Moves a decoration to the top or to the bottom.
    pub fn lift(&mut self, id: &str, up: bool) {
        self.commit(|list| {
            if let Some(at) = list.iter().position(|it| it.id == id) {
                let it = list.remove(at);
                if up { list.push(it) } else { list.insert(0, it) }
            }
        });
    }

    /// What moves with the picked ones: a frame can take its content along.
    pub fn moved_along(&self) -> BTreeSet<String> {
        let mut all = self.picked.clone();
        let takes = |it: &&Item| self.picked.contains(&it.id) && it.t == "frame" && it.flag("together");
        for frame in self.list().iter().filter(takes) {
            let holds = |o: &&Item| {
                o.x >= frame.x - 0.01
                    && o.y >= frame.y - 0.01
                    && o.x + o.w <= frame.x + frame.w + 0.01
                    && o.y + o.h <= frame.y + frame.h + 0.01
            };
            all.extend(self.list().iter().filter(holds).map(|o| o.id.clone()));
        }
        all
    }

    pub fn shift(&mut self, ids: &BTreeSet<String>, dx: f64, dy: f64) {
        self.commit(|list| {
            for it in list.iter_mut().filter(|it| ids.contains(&it.id)) {
                it.x += dx;
                it.y += dy;
            }
        });
    }

    pub fn resize(&mut self, id: &str, room: Room) {
        self.note();
        self.alter(id, |it| {
            room.put(it);
            it.set("keep", None);
        });
    }

    /// An arrow key: one step aside, or one step larger with Shift.
    pub fn nudge(&mut self, dx: f64, dy: f64, grow: bool) {
        let step = self.saved.snap;
        let moved = |it: &Item| {
            let mut room = Room::of(it);
            if grow {
                (room.w, room.h) = (room.w + dx * step, room.h + dy * step);
            } else {
                (room.x, room.y) = (room.x + dx * step, room.y + dy * step);
            }
            room
        };
        let picked: Vec<(&Item, Room)> =
            self.list().iter().filter(|it| self.picked.contains(&it.id)).map(|it| (it, moved(it))).collect();
        let fits = picked.iter().all(|(it, room)| {
            let least = min_of(it);
            self.inside(*room) && room.w >= least[0] && room.h >= least[1] && self.free(*room, &it.t, &self.picked)
        });
        let solid: Vec<Room> = picked.iter().filter(|(it, _)| !it.def().deco()).map(|(_, room)| *room).collect();
        let apart = solid.iter().enumerate().all(|(i, a)| solid[i + 1..].iter().all(|b| !a.hits(*b)));
        if picked.is_empty() || !fits || !apart {
            return;
        }
        let next: HashMap<String, Room> = picked.into_iter().map(|(it, room)| (it.id.clone(), room)).collect();
        self.commit(|list| {
            for it in list {
                if let Some(room) = next.get(&it.id) {
                    room.put(it);
                }
            }
        });
    }

    /// Turns an element clockwise: a decoration by 45°, everything else by 90°. Tells what to say about it.
    pub fn rotate(&mut self, id: &str) -> Option<&'static str> {
        let it = self.find(id)?.clone();
        let (cols, rows, snap) = (self.tab().cols, self.tab().rows, self.saved.snap);
        let from = it.rot();
        let to = (from + rot_step(&it)) % 360;
        let (iw, ih) = if from % 90 != 0 {
            let (iw, ih) = (it.number("iw").unwrap_or(it.w), it.number("ih").unwrap_or(it.h));
            let mut k = it.w.min(it.h) / ((iw + ih) * FRAC_1_SQRT_2);
            if k > 0.99 && k < 1.35 {
                k = 1.0;
            }
            (self.snap(iw * k).max(snap), self.snap(ih * k).max(snap))
        } else if from % 180 != 0 {
            (it.h, it.w)
        } else {
            (it.w, it.h)
        };
        let (mut w, mut h) = if to % 180 != 0 { (ih, iw) } else { (iw, ih) };
        let mut next = it.clone();
        next.set("rot", (to != 0).then(|| Value::from(to)));
        next.set("iw", None);
        next.set("ih", None);
        if to % 90 != 0 {
            w = (((iw + ih) * FRAC_1_SQRT_2 / snap - 0.05).ceil() * snap).max(2.0).min(cols).min(rows);
            h = w;
            next.set("iw", Some(iw.into()));
            next.set("ih", Some(ih.into()));
        }
        if it.def().deco() {
            (w, h) = (w.min(cols), h.min(rows));
        }
        // The middle is remembered from the first turn, so a full turn brings the element back to its place.
        let kept: Vec<f64> =
            it.more.get("rc").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect();
        let same = kept.len() == 6 && kept[2..] == [it.x, it.y, it.w, it.h];
        let (cx, cy) = if same { (kept[0], kept[1]) } else { (it.x + it.w / 2.0, it.y + it.h / 2.0) };
        let alone = BTreeSet::from([id.to_string()]);
        let mut place = None;
        if !it.flag("keep") && w <= cols && h <= rows {
            let (x0, y0) = (self.snap(cx - w / 2.0), self.snap(cy - h / 2.0));
            let mut tries: Vec<(i32, i32)> = (-5..=5).flat_map(|i| (-5..=5).map(move |j| (i, j))).collect();
            tries.sort_by_key(|(i, j)| i * i + j * j);
            place = tries
                .into_iter()
                .map(|(i, j)| Room {
                    x: (x0 + f64::from(i) * snap).min(cols - w).max(0.0),
                    y: (y0 + f64::from(j) * snap).min(rows - h).max(0.0),
                    w,
                    h,
                })
                .find(|room| self.free(*room, &it.t, &alone));
        }
        let mut said = None;
        let room = if let Some(room) = place {
            room
        } else {
            let least = min_of(&next);
            if it.w < least[0] || it.h < least[1] {
                return Some("Рядом нет места для поворота");
            }
            if !it.flag("keep") {
                said = Some("Рядом тесно: повёрнуто на своём месте");
            }
            next.set("keep", Some(true.into()));
            Room::of(&it)
        };
        room.put(&mut next);
        next.set("rc", Some(vec![cx, cy, room.x, room.y, room.w, room.h].into()));
        self.commit(|list| {
            if let Some(slot) = list.iter_mut().find(|it| it.id == id) {
                *slot = next;
            }
        });
        self.picked = alone;
        said
    }

    /// The largest free places, none smaller than 20 × 10 mm.
    pub fn zones(&self) -> Vec<Room> {
        let (tab, s) = (self.tab(), self.saved.snap);
        let (cols, rows) = ((tab.cols / s).round() as usize, (tab.rows / s).round() as usize);
        let mut taken = vec![vec![false; cols]; rows];
        for o in self.list().iter().filter(|o| !o.def().deco() || o.t == "section") {
            let from = |v: f64, most: usize| ((v / s + 0.01).floor().max(0.0) as usize).min(most);
            let to = |v: f64, most: usize| ((v / s - 0.01).ceil().max(0.0) as usize).min(most);
            for row in &mut taken[from(o.y, rows)..to(o.y + o.h, rows)] {
                row[from(o.x, cols)..to(o.x + o.w, cols)].fill(true);
            }
        }
        let mut out = Vec::new();
        for _ in 0..14 {
            let mut best: Option<(usize, [usize; 4])> = None;
            let mut height = vec![0usize; cols];
            for (y, row) in taken.iter().enumerate() {
                for (tall, taken) in height.iter_mut().zip(row) {
                    *tall = if *taken { 0 } else { *tall + 1 };
                }
                for x in 0..cols {
                    let mut h = height[x];
                    for (q, tall) in height.iter().enumerate().skip(x) {
                        if *tall == 0 {
                            break;
                        }
                        h = h.min(*tall);
                        let w = q - x + 1;
                        let fits = w as f64 * s >= 2.0 && h as f64 * s >= 1.0;
                        if fits && best.is_none_or(|(most, _)| w * h > most) {
                            best = Some((w * h, [x, y + 1 - h, w, h]));
                        }
                    }
                }
            }
            let Some((_, [x, y, w, h])) = best else { break };
            for row in &mut taken[y..y + h] {
                row[x..x + w].fill(true);
            }
            out.push(Room { x: x as f64 * s, y: y as f64 * s, w: w as f64 * s, h: h as f64 * s });
        }
        out
    }
}

pub fn rot_step(it: &Item) -> i32 {
    if it.def().deco() { 45 } else { 90 }
}

/// The least room of an element as it is turned.
pub fn min_of(it: &Item) -> [f64; 2] {
    let [w, h] = it.def().min;
    match it.rot() {
        a if a % 90 != 0 => [2.0, 2.0],
        a if a % 180 != 0 => [h, w],
        _ => [w, h],
    }
}

/// The size an element is drawn in inside a room of `w` × `h` points, before it is turned.
pub fn inner_of(it: &Item, w: f64, h: f64, cell: (f64, f64)) -> (f64, f64) {
    match it.rot() {
        a if a % 90 != 0 => {
            let (iw, ih) = (it.number("iw").unwrap_or(it.w) * cell.0, it.number("ih").unwrap_or(it.h) * cell.1);
            let k = w.min(h) / ((iw + ih) * FRAC_1_SQRT_2);
            (iw * k, (ih * k).max(4.0))
        }
        a if a % 180 != 0 => (h, w),
        _ => (w, h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editing() -> Tabs {
        let mut tabs = Tabs::shipped(true);
        tabs.set_edit(true);
        tabs
    }

    fn overlaps(tabs: &Tabs) -> usize {
        let solid: Vec<Room> = tabs.list().iter().filter(|it| !it.def().deco()).map(Room::of).collect();
        solid.iter().enumerate().map(|(i, a)| solid[i + 1..].iter().filter(|b| a.hits(**b)).count()).sum()
    }

    #[test]
    fn what_is_saved_is_read_again_and_nonsense_gives_the_shipped_tabs() {
        let mut tabs = editing();
        tabs.add("clock", Room { x: 0.0, y: 0.0, w: 4.0, h: 2.0 });
        tabs.saved.fx = "lamps".into();
        assert_eq!(Tabs::read(Some(&tabs.text()), true).saved, tabs.saved);
        for text in [None, Some(""), Some("{}"), Some(r#"{"v":1,"tabs":[]}"#)] {
            let kinds: Vec<String> = Tabs::read(text, false).saved.tabs.into_iter().map(|tab| tab.kind).collect();
            assert_eq!(kinds, SHIPPED);
        }
        // An element this version does not know, and one that lies outside.
        let text = r#"{"v":9,"at":7,"tabs":[{"id":"a","kind":"own","name":"X","cols":50,"rows":27,"items":[
            {"t":"later","x":0,"y":0,"w":2,"h":2},{"t":"clock","x":49,"y":0,"w":9,"h":2},{"t":"clock","x":1,"y":0,"w":9,"h":2}]}]}"#;
        let tabs = Tabs::read(Some(text), true);
        assert_eq!((tabs.saved.at, tabs.list().len()), (0, 1));
    }

    #[test]
    fn old_layout_gains_party_once_and_keeps_user_tabs_and_active_selection() {
        let mut old = Tabs::shipped(false).saved;
        old.tabs.retain(|t| t.kind != "party");
        old.tabs[1].name = "Мой пульт".into();
        old.at = 1;
        old.v = 1;
        let mut loaded = Tabs::read(Some(&serde_json::to_string(&old).unwrap()), true);
        assert_eq!(&loaded.saved.tabs[..old.tabs.len()], &old.tabs);
        assert_eq!(loaded.saved.at, 1);
        let party = loaded.saved.tabs.last().unwrap();
        assert_eq!(
            party.items.iter().map(|it| it.t.as_str()).collect::<Vec<_>>(),
            ["partyRoster", "partyScene", "partyManage"]
        );
        let pack = super::super::share::packed(vec![party.clone()]);
        assert_eq!(super::super::share::unpacked(&pack).unwrap(), std::slice::from_ref(party));
        loaded.saved.tabs.pop();
        assert_eq!(Tabs::read(Some(&loaded.text()), true).saved, loaded.saved);
    }

    #[test]
    fn four_turns_bring_every_shipped_element_back_and_none_covers_another() {
        for at in 0..SHIPPED.len() {
            let mut tabs = editing();
            tabs.choose(at);
            let ids: Vec<String> = tabs.list().iter().map(|it| it.id.clone()).collect();
            for id in ids {
                let before = tabs.find(&id).unwrap().clone();
                let turns = 360 / rot_step(&before);
                let mut tight = false;
                let mut done = 0;
                for _ in 0..turns {
                    let steps = tabs.back.len();
                    tight |= tabs.rotate(&id).is_some();
                    done += tabs.back.len() - steps;
                    assert_eq!(overlaps(&tabs), 0, "{}", before.t);
                    assert!(tabs.inside(Room::of(tabs.find(&id).unwrap())), "{}", before.t);
                }
                let after = tabs.find(&id).unwrap();
                if !tight && !before.def().deco() {
                    assert_eq!((Room::of(after), after.rot()), (Room::of(&before), 0), "{}", before.t);
                }
                for _ in 0..done {
                    tabs.undo();
                }
                assert_eq!(tabs.find(&id), Some(&before));
            }
        }
    }

    #[test]
    fn a_situation_gets_a_layout_of_its_own_with_the_first_change_and_loses_it_again() {
        let mut tabs = editing();
        tabs.choose(1);
        tabs.sit = "combat".into();
        assert_eq!(tabs.shown(), BASE);
        let first = BTreeSet::from([tabs.list()[0].id.clone()]);
        let count = tabs.list().len();
        tabs.remove(&first);
        assert_eq!((tabs.shown(), tabs.list().len(), tabs.tab().items.len()), ("combat", count - 1, count));
        tabs.drop_sit();
        assert_eq!((tabs.shown(), tabs.list().len()), (BASE, count));
    }

    #[test]
    fn the_shipped_tab_comes_back_alone_and_can_be_taken_back() {
        let mut tabs = editing();
        let all: BTreeSet<String> = tabs.list().iter().map(|it| it.id.clone()).collect();
        tabs.remove(&all);
        tabs.choose(2);
        let gone = BTreeSet::from([tabs.list()[0].id.clone()]);
        tabs.remove(&gone);
        let other = tabs.tab().items.len();
        tabs.choose(0);
        tabs.restore(0);
        assert_eq!(tabs.tab().items.len(), data().presets["flight"].items.len());
        assert_eq!(tabs.saved.tabs[2].items.len(), other);
        tabs.undo();
        assert!(tabs.tab().items.is_empty());
        tabs.add_tab();
        assert!(!tabs.is_shipped(tabs.saved.at));
    }

    #[test]
    fn a_removed_tab_stays_away_and_only_undo_brings_it_back() {
        let mut tabs = editing();
        tabs.remove_tab(1);
        let again = Tabs::read(Some(&tabs.text()), true);
        assert!(again.saved.tabs.iter().all(|tab| tab.kind != "panel"));
        tabs.undo();
        assert_eq!(tabs.saved.tabs[1].kind, "panel");
    }

    #[test]
    fn the_free_places_are_free_and_the_arrows_push_nothing_over_another() {
        let mut tabs = editing();
        let one = tabs.list().iter().find(|it| it.t == "speed").unwrap().id.clone();
        tabs.remove(&BTreeSet::from([one]));
        let zones = tabs.zones();
        assert!(!zones.is_empty());
        for zone in &zones {
            assert!(tabs.inside(*zone) && tabs.free(*zone, "speed", &BTreeSet::new()));
        }
        let ids: Vec<String> = tabs.list().iter().map(|it| it.id.clone()).collect();
        for id in ids {
            tabs.picked = BTreeSet::from([id]);
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                for grow in [false, true] {
                    tabs.nudge(dx, dy, grow);
                    assert_eq!(overlaps(&tabs), 0);
                }
            }
        }
    }
}
