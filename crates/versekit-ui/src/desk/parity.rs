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

//! The pictures of the desk against those of the approved page: the same words, colours and shapes, and every number
//! the same but for the last place. `HOBOKIT_DESK_GOLD` names the pictures the page wrote.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use versekit_core::language::{Choice, set_thread_language};

use super::draw::{Alarms, Colors, Cx, Ecg, Model, Pending};
use super::state::{Item, S, Trails, Watch, data};

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().into_iter().flatten().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()
}

/// Splits a picture into its words and its numbers.
fn parts(svg: &str) -> (String, Vec<f64>) {
    let (mut words, mut found, mut number) = (String::new(), Vec::new(), String::new());
    let mut colour = 0;
    for ch in svg.chars().chain([' ']) {
        if ch == '#' {
            colour = 7;
        }
        let numeric = ch.is_ascii_digit() || ch == '.' || (ch == '-' && number.is_empty());
        if colour == 0 && numeric && !(ch == '.' && number.contains('.')) {
            number.push(ch);
            continue;
        }
        colour = i32::max(colour - 1, 0);
        if !number.is_empty() {
            match number.parse::<f64>() {
                Ok(value) => {
                    found.push(value);
                    words.push('§');
                }
                Err(_) => words += &number,
            }
            number.clear();
            if colour == 0 && (ch == '.' || ch == '-') {
                number.push(ch);
                continue;
            }
        }
        words.push(ch);
    }
    (words, found)
}

#[test]
fn every_element_is_drawn_as_on_the_approved_page() {
    let Ok(path) = std::env::var("HOBOKIT_DESK_GOLD") else { return };
    let gold: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut ecg = Ecg::default();
    ecg.a = numbers(&gold["ecg"]["a"]);
    (ecg.t, ecg.beat) = (9.5, 9.4);
    let trails: Trails = gold["hist"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), numbers(v))).collect();
    let cell = numbers(&gold["cell"]);
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut count = 0;
    let mut russian: BTreeSet<String> = BTreeSet::new();
    set_thread_language(Choice::Ru);
    let clock = clock_of(&gold);
    let mut before = (usize::MAX, None);
    for case in gold["cases"].as_array().unwrap() {
        let at = case[0].as_u64().unwrap() as usize;
        if before.0 != at {
            before = (at, Some(State::read(&gold["states"][at])));
        }
        let state = before.1.as_ref().unwrap();
        let mut raw = case[1].clone();
        for side in ["x", "y", "w", "h"] {
            raw.as_object_mut().unwrap().entry(side).or_insert(Value::from(0.0));
        }
        let item: Item = serde_json::from_value(raw).unwrap();
        let (w, h) = (case[2].as_f64().unwrap(), case[3].as_f64().unwrap());
        let nokey = state.reply == "nokey";
        let half = |key: &str| {
            let half = numbers(&gold["half"][key]);
            Model::Ready([half[0], half[1], half[2]])
        };
        let ship = ["gladius", "cutter", "andromeda", "idris", "cyclone"][state.s.ship];
        let faces = if state.faces == 0 { state.s.faces } else { state.faces };
        let cx = Cx {
            c: &state.colors,
            s: &state.s,
            on: state.on,
            sim: true,
            unavailable: &|act| (nokey && !super::state::def(act).direct).then_some("Нет клавиши"),
            faces,
            watch: &state.watch,
            pending: &state.pending,
            trails: &trails,
            ecg: &ecg,
            now: state.now,
            calm: false,
            alarms: state.alarms,
            cell: (cell[0], cell[1]),
            edit: case[4].as_bool().unwrap(),
            mini: case[5].as_bool().unwrap(),
            views: &state.views,
            model: &|pilot| half(if pilot { "pilot" } else { ship }),
            solid: RefCell::default(),
            clock: &clock,
        };
        let (mine, theirs) = (parts(&cx.render(&item, w, h)), parts(case[6].as_str().unwrap()));
        count += 1;
        set_thread_language(Choice::En);
        // What the player wrote stays: these are the labels of the page the cases come from.
        let own = ["Проба", "Своя подпись", "Метка раздела"];
        let english = cx.render(&item, w, h);
        set_thread_language(Choice::Ru);
        let texts = english.split(['<', '>']).filter(|text| text.chars().any(|ch| matches!(ch, 'а'..='я' | 'А'..='Я')));
        russian.extend(texts.filter(|text| !own.contains(text)).map(|text| format!("{}: {text}", item.t)));
        let same = mine.0 == theirs.0
            && mine.1.len() == theirs.1.len()
            && mine.1.iter().zip(&theirs.1).all(|(a, b)| (a - b).abs() <= 0.11 + b.abs() * 1e-9);
        if !same {
            let name = &gold["states"][at]["name"];
            let from = mine.0.chars().zip(theirs.0.chars()).position(|(a, b)| a != b);
            let cut =
                |text: &str| -> String { text.chars().skip(from.unwrap_or(0).saturating_sub(60)).take(170).collect() };
            let apart: Vec<_> =
                mine.1.iter().zip(&theirs.1).filter(|(a, b)| (**a - **b).abs() > 0.11).take(4).collect();
            let told = format!(
                "{name} {} {w:.0}x{h:.0} words {:?}\n  mine   {}\n  theirs {}\n  {apart:?}",
                serde_json::to_string(&case[1]).unwrap(),
                from,
                cut(&mine.0),
                cut(&theirs.0)
            );
            let entry = wrong.entry(item.t.clone()).or_insert((0, told));
            entry.0 += 1;
        }
        // The model between the two halves of the picture.
        if let Some(theirs) = case[7].as_object() {
            let solid = cx.solid.borrow().clone().expect("a model");
            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
            let list = |key: &str| theirs.get(key).map(numbers).unwrap_or_default();
            let ok = near(solid.cx, theirs["cx"].as_f64().unwrap())
                && near(solid.cy, theirs["cy"].as_f64().unwrap())
                && near(solid.k, theirs["k"].as_f64().unwrap())
                && solid.sides as u64 == theirs["sides"].as_u64().unwrap()
                && solid.rot.iter().zip(list("rot")).all(|(a, b)| near(*a, b))
                && solid.heat.iter().zip(list("heat")).all(|(a, b)| near(*a, b))
                && solid.flash.iter().zip(list("fls")).all(|(a, b)| near(*a, b));
            if !ok {
                wrong.entry(format!("3d {}", item.t)).or_insert((0, format!("{solid:?}\n{theirs:?}"))).0 += 1;
            }
        }
    }
    assert!(russian.is_empty(), "still Russian in English: {russian:#?}");
    let list: Vec<String> = wrong.iter().map(|(t, (n, told))| format!("{t} ×{n}: {told}")).collect();
    assert!(wrong.is_empty(), "{count} pictures, apart:\n{}", list.join("\n"));
    println!("{count} pictures are the same");
}

/// The clock stood at one minute while the page wrote its pictures; the picture tells which.
fn clock_of(gold: &Value) -> String {
    let case = gold["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case[1]["t"] == "clock" && case[6].as_str().is_some_and(|svg| svg.contains(':')))
        .unwrap();
    let svg = case[6].as_str().unwrap();
    let at = svg.rfind(':').unwrap();
    svg[at - 2..at + 3].into()
}

struct State {
    s: S,
    on: bool,
    reply: String,
    faces: usize,
    watch: Watch,
    colors: Colors,
    alarms: Alarms,
    now: f64,
    pending: BTreeMap<String, Pending>,
    views: BTreeMap<String, [f64; 9]>,
}

impl State {
    fn read(value: &Value) -> State {
        let mut s = S::default();
        for (key, value) in value["s"].as_object().unwrap() {
            s.put(key, value);
        }
        let dm = &value["dm"];
        let sides = ["sf", "sb", "sl", "sr"];
        let mut watch = Watch::default();
        for (k, side) in sides.iter().enumerate() {
            watch.on[k] = dm["on"][side].as_bool() == Some(true);
            watch.hit_at[k] = dm["fl"][side].as_f64();
            watch.ghost[k] = dm["ghost"][side].as_f64().unwrap_or(0.0);
        }
        let said = |value: &Value| Pending {
            word: value["word"].as_str().unwrap().into(),
            bad: value["tone"] == "bad",
            until: f64::MAX,
            switch: None,
        };
        State {
            s,
            on: value["on"] == true,
            reply: value["reply"].as_str().unwrap().into(),
            faces: value["faces"].as_u64().unwrap() as usize,
            watch,
            colors: Colors::of(value["theme"].as_str().unwrap()),
            alarms: if value["fx"] == "lamps" { Alarms::Lamps } else { Alarms::Full },
            now: value["now"].as_f64().unwrap(),
            pending: value["pending"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), said(v))).collect(),
            views: value["vw"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), numbers(v).try_into().unwrap()))
                .collect(),
        }
    }
}

#[test]
fn every_shipped_tab_names_known_elements() {
    for preset in data().presets.values() {
        for item in preset.items.iter().chain(preset.sit.values().flatten()) {
            assert!(super::state::known(&item.t).is_some(), "{}", item.t);
            assert!(item.x + item.w <= 50.0 && item.y + item.h <= 27.0, "{item:?}");
        }
    }
}
