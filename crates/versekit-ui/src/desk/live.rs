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

//! The readings of the game as the desk shows them. What the game does not tell stays missing; nothing is guessed from
//! a press.

use std::time::Instant;

use versekit_core::streamdeck::Seat;
use versekit_core::telemetry::State;
use versekit_core::telemetry::biometrics::{Body, Part};
use versekit_core::telemetry::catalog::{PLACE_SEPARATOR, Reading};

use super::state::S;

/// How many seconds the gear and the VTOL take, for the picture on their way.
const TRAVEL: f64 = 2.4;

/// What is remembered between two readings: how far the moving parts are.
#[derive(Clone, Debug, Default)]
pub struct Live {
    moved: [Option<f64>; 2],
}

const MOVING: [(&str, &str); 2] = [("gear", "fahrwerk"), ("vtol", "vtol")];

/// Numbers: the key of the desk, the key of the telemetry, the factor.
const NUMBERS: [(&str, &str, f64); 33] = [
    ("hull", "zustand", 100.0),
    ("shield", "schilde", 100.0),
    ("faces", "schild_seiten", 1.0),
    ("sf", "schild_vorn", 100.0),
    ("sb", "schild_hinten", 100.0),
    ("sl", "schild_links", 100.0),
    ("sr", "schild_rechts", 100.0),
    ("hydrogen", "wasserstoff", 100.0),
    ("quantum", "quantum", 100.0),
    ("speed", "tempo", 1.0),
    ("alt", "hoehe", 1.0),
    ("radarAlt", "radarhoehe", 1.0),
    ("vspeed", "steigrate", 1.0),
    ("g", "g_kraft", 1.0),
    ("boost", "boost_vorrat", 100.0),
    ("heading", "kurs", 1.0),
    ("spool", "quantum_aufladen", 100.0),
    ("calib", "quantum_kalibrierung", 100.0),
    ("qtEta", "quantum_ankunft", 1.0),
    // Metres; the desk counts millions of kilometres.
    ("qtDist", "quantum_strecke", 1e-9),
    ("decoys", "taeuschkoerper", 1.0),
    ("noise", "stoerer", 1.0),
    ("guns", "waffen_bereit", 1.0),
    ("gunsAll", "waffen", 1.0),
    ("health", "gesundheit", 100.0),
    ("pulse", "puls", 1.0),
    ("o2", "sauerstoff", 100.0),
    ("temp", "koerpertemperatur", 1.0),
    ("hunger", "hunger", 100.0),
    ("thirst", "durst", 100.0),
    ("fps", "fps", 1.0),
    ("ping", "ping", 1.0),
    ("uec", "konto", 1.0),
];

/// Switches: on, off, or not told.
const SWITCHES: [(&str, &str); 31] = [
    ("lights", "licht"),
    ("power", "strom_kraftwerke"),
    ("pwW", "strom_waffen"),
    ("pwS", "strom_schildgeneratoren"),
    ("pwT", "strom_triebwerke"),
    ("pwEmit", "strom_schildemitter"),
    ("pwCool", "strom_kuehler"),
    ("pwSens", "strom_sensoren"),
    ("pwLife", "strom_lebenserhaltung"),
    ("pwGrav", "strom_gravitation"),
    ("amp", "lichtverstaerkung"),
    ("limiter", "ifcs_tempolimit"),
    ("gravity", "ifcs_schwerkraft"),
    ("prox", "ifcs_naehe"),
    ("gsafe", "ifcs_gsafe"),
    ("esp", "ifcs_esp"),
    ("stab", "ifcs_stabilitaet"),
    ("core", "ifcs_kern"),
    ("wind", "ifcs_wind"),
    ("aero", "ifcs_befehl"),
    ("coupled", "ifcs_gekoppelt"),
    ("stagger", "versetztes_feuer"),
    ("lines", "praezisionslinien"),
    ("onepip", "einzel_pips"),
    ("fade", "verblassende_pips"),
    ("lag", "vorhalte_pips"),
    ("big", "grosse_anzeige"),
    ("gimbalLock", "gimbal_sperre"),
    ("hudScm", "hud_scm"),
    ("hudNav", "hud_nav"),
    ("safe", "schutzzone"),
];

pub(super) fn switch_enabled(state: &State, act: &str, now: Instant) -> Option<bool> {
    let act = match act {
        "eWT" => "pwW",
        "eST" => "pwS",
        "eTT" => "pwT",
        _ => act,
    };
    let (_, from) = SWITCHES.iter().find(|(key, _)| *key == act)?;
    read_switch(state, from, now)
}

fn read_switch(state: &State, from: &str, now: Instant) -> Option<bool> {
    match state.read_key(from, now) {
        Some(Reading::Flag(on)) => Some(on),
        Some(Reading::Choice("tm_c_an")) => Some(true),
        Some(Reading::Choice("tm_c_aus")) => Some(false),
        _ => None,
    }
}

/// The lamps of the ship: lit or not.
const LAMPS: [(&str, &str); 10] = [
    ("wPwr", "warn_pwr"),
    ("wWpn", "warn_wpn"),
    ("wThr", "warn_thr"),
    ("wShld", "warn_shld"),
    ("wCool", "warn_cool"),
    ("wQdrv", "warn_qdrv"),
    ("lock", "warn_radr"),
    ("near", "warn_prox"),
    ("hit", "warn_hit"),
    ("missile", "warn_misl"),
];

const TEXTS: [(&str, &str); 6] = [
    ("law", "hoheitsgebiet"),
    ("qtTarget", "quantum_ziel"),
    ("wpset", "waffen_preset"),
    ("contract", "auftrag"),
    ("goal", "auftrag_ziel"),
    ("progress", "auftrag_fortschritt"),
];

fn oper(word: &str) -> &'static str {
    match word {
        "tm_c_am_flug" => "Полёт",
        "tm_c_am_kampf" => "Орудия",
        "tm_c_am_turm" => "Турель",
        "tm_c_am_rakete" => "Ракеты",
        "tm_c_am_scan" => "Сканирование",
        "tm_c_am_bergbau" => "Добыча",
        "tm_c_am_quantennav" => "Quantum",
        "tm_c_am_tanken" => "Заправка",
        "tm_c_am_bergung" => "Утилизация",
        "tm_c_am_inaktiv" => "Нет",
        _ => "",
    }
}

fn drive(word: &str) -> &'static str {
    match word {
        "tm_c_q_aus" => "выключен",
        "tm_c_q_bereit" => "в ожидании",
        "tm_c_q_ausrichten" => "наведение",
        "tm_c_q_reise" => "в пути",
        "tm_c_q_abkuehlen" => "охлаждение",
        _ => "",
    }
}

/// `RSI_Constellation_Andromeda` as a player reads it.
fn ship_name(class: &str) -> String {
    match class.split_once('_') {
        Some((maker, name)) if maker.len() <= 5 && !name.is_empty() => name.replace('_', " "),
        _ => class.replace('_', " "),
    }
}

/// The parts the game names for each part of the figure, as [`super::state::BODY`] lists them.
const PARTS: [&[Part]; 6] = [
    &[Part::Head, Part::Neck],
    &[Part::Chest, Part::Belly],
    &[Part::LeftArm],
    &[Part::RightArm],
    &[Part::LeftLeg],
    &[Part::RightLeg],
];

impl Live {
    /// What the game tells now; `dt` seconds went by since the last time.
    pub fn read(&mut self, state: &State, body: &Body, now: Instant, dt: f64) -> S {
        let read = |key: &str| state.read_key(key, now);
        let choice = |key: &str| match read(key) {
            Some(Reading::Choice(word)) if !word.is_empty() => Some(word),
            _ => None,
        };
        let text = |key: &str| match read(key) {
            Some(Reading::Text(text)) if !text.trim().is_empty() => Some(text),
            _ => None,
        };
        let mut s = S { link: true, weapons: state.weapons(now).unwrap_or_default(), ..S::default() };
        let seat = match Seat::of(state, now) {
            Some(Seat::Ship) => "ship",
            Some(Seat::Gunner) => "turret",
            Some(Seat::Ground) => "vehicle",
            _ => "foot",
        };
        s.t.insert("seat".into(), seat.into());
        for (key, from, factor) in NUMBERS {
            // A missing proto3 float may decode as zero. Never use that default for an approach.
            let value = if matches!(key, "radarAlt" | "vspeed") {
                state.received_number(from, now)
            } else {
                read(from).and_then(|reading| reading.number())
            };
            if let Some(value) = value.filter(|value| value.is_finite()) {
                s.n.insert(key.into(), value * factor);
            }
        }
        for (key, from) in SWITCHES {
            let on = read_switch(state, from, now);
            s.b.extend(on.map(|on| (key.to_string(), on)));
        }
        for (key, from) in LAMPS {
            let lit = choice(from).map(|word| word.starts_with("tm_c_klein") || word.starts_with("tm_c_gross"));
            s.b.extend(lit.map(|lit| (key.to_string(), lit)));
        }
        for (key, from) in TEXTS {
            s.t.extend(text(from).map(|text| (key.to_string(), text)));
        }
        // The other way round than the game counts them.
        for (key, from) in [("decoupled", "coupled"), ("gimbal", "gimbalLock")] {
            s.b.extend(s.b(from).map(|on| (key.to_string(), !on)));
        }
        for (key, from, yes) in [("doors", "tueren", "tm_c_offen"), ("locks", "tuerschloss", "tm_c_verriegelt")] {
            s.b.extend(choice(from).map(|word| (key.to_string(), word == yes)));
        }
        let mode = choice("modus").map(|word| match word {
            "tm_c_nav" => "NAV",
            "tm_c_scm" => "SCM",
            _ => "Стелс",
        });
        s.t.extend(mode.map(|mode| ("mode".to_string(), mode.to_string())));
        let hud = s.b(if mode == Some("NAV") { "hudNav" } else { "hudScm" });
        s.b.extend(hud.map(|on| ("hud".to_string(), on)));
        s.t.extend(choice("arbeitsmodus").map(|word| ("oper".to_string(), oper(word).to_string())));
        s.t.extend(choice("quantum_status").map(|word| ("qt".to_string(), drive(word).to_string())));
        // How far is left comes only while the ship jumps.
        if s.said("qt") != "в пути" {
            s.n.insert("qtEta".into(), 0.0);
            s.n.insert("qtDist".into(), 0.0);
        }
        if let Some(path) = text("ort") {
            let places: Vec<&str> =
                path.split(PLACE_SEPARATOR).map(str::trim).filter(|place| !place.is_empty()).collect();
            if let (Some(system), Some(place)) = (places.first(), places.last()) {
                s.t.insert("system".into(), system.to_string());
                s.t.insert("place".into(), place.to_string());
            }
        }
        if let Some((done, all)) = s.said("progress").split_once('/')
            && let (Ok(done), Ok(all)) = (done.trim().parse::<f64>(), all.trim().parse::<f64>())
            && all > 0.0
        {
            s.n.insert("prog".into(), (done / all * 100.0).clamp(0.0, 100.0));
        }
        if let Some(class) = text("schiff_klasse") {
            s.ship_name = ship_name(&class);
            s.class = class;
        }
        s.maker = text("hersteller").unwrap_or_default();
        // Without sides of its own the shield counts as one.
        s.faces = match s.n("faces") {
            count if count >= 3.0 => 4,
            2.0 => 2,
            _ => 1,
        };
        if s.faces == 1 && s.n("sf").is_nan() && !s.n("shield").is_nan() {
            s.n.insert("sf".into(), s.n("shield"));
        }
        for ((key, from), moved) in MOVING.into_iter().zip(&mut self.moved) {
            let on_the_way = |from: f64, way: f64| (moved.unwrap_or(from) + way * dt / TRAVEL).clamp(0.02, 0.98);
            let (value, to) = match choice(from) {
                Some("tm_c_ausgefahren") => (1.0, 1.0),
                Some("tm_c_eingefahren") => (0.0, 0.0),
                Some("tm_c_faehrt_aus") => (on_the_way(0.0, 1.0), 1.0),
                Some("tm_c_faehrt_ein") => (on_the_way(1.0, -1.0), 0.0),
                _ => {
                    *moved = None;
                    continue;
                }
            };
            *moved = Some(value);
            s.n.insert(key.into(), value);
            s.n.insert(format!("{key}To"), to);
        }
        // Tier 1 is the worst.
        s.inj = PARTS.map(|parts| parts.iter().filter_map(|part| body.tier(*part)).min().unwrap_or(0));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use versekit_core::telemetry::Reader;

    #[test]
    fn nothing_is_told_without_the_game_and_the_sample_reaches_the_desk() {
        let mut live = Live::default();
        let s = live.read(&State::default(), &Body::default(), Instant::now(), 0.1);
        assert!(s.n("hull").is_nan() && s.b("lights").is_none() && s.n("gear").is_nan());
        assert!(!s.in_ship());
        let (state, _) = Reader::sample().snapshot();
        let s = live.read(&state, &Body::default(), Instant::now(), 0.1);
        assert!(s.in_ship(), "{s:?}");
        assert!(!s.class.is_empty() && (0.0..=100.0).contains(&s.n("hull")), "{s:?}");
    }

    #[test]
    fn missile_mode_and_emitter_power_are_independent_of_weapon_readiness() {
        use versekit_core::telemetry::wire::Writer;
        let now = Instant::now();
        let (mut state, _) = Reader::sample().snapshot();
        let actor = Writer::new().message(2, Writer::new().int(1, 3).int(5, 5));
        assert!(state.take(&Writer::new().message(6, actor).finish(), now));
        let mut live = Live::default();
        let s = live.read(&state, &Body::default(), now, 0.1);
        assert_eq!(s.said("oper"), "Ракеты");
        assert_eq!(s.b("pwEmit"), Some(true));
        assert_eq!(s.weapons.len(), 4);
        let stale = live.read(&state, &Body::default(), now + std::time::Duration::from_secs(2), 0.1);
        assert!(stale.weapons.is_empty());
        assert_eq!(stale.b("pwEmit"), None);
        assert!(stale.said("oper").is_empty());
    }

    #[test]
    fn approach_does_not_invent_zero_or_reuse_previous_group() {
        use versekit_core::telemetry::wire::Writer;
        let now = Instant::now();
        let mut state = State::default();
        let mut live = Live::default();
        let packet = |gauges: Writer| {
            Writer::new()
                .message(3, Writer::new().message(2, Writer::new().message(8, Writer::new().message(3, gauges))))
                .finish()
        };
        state.take(&packet(Writer::new().float(7, 60.).float(8, -3.)), now);
        let s = live.read(&state, &Body::default(), now, 0.1);
        assert_eq!((s.n("radarAlt"), s.n("vspeed")), (60., -3.));
        state.take(&packet(Writer::new().float(8, 0.)), now);
        let s = live.read(&state, &Body::default(), now, 0.1);
        assert!(s.n("radarAlt").is_nan());
        assert_eq!(s.n("vspeed"), 0.);
        let s = live.read(&state, &Body::default(), now + std::time::Duration::from_secs(2), 0.1);
        assert!(s.n("vspeed").is_nan());
    }

    #[test]
    fn a_ship_is_named_without_its_maker() {
        assert_eq!(ship_name("RSI_Constellation_Andromeda"), "Constellation Andromeda");
        assert_eq!(ship_name("Gladius"), "Gladius");
    }

    #[test]
    fn the_worst_injury_of_a_part_counts() {
        let mut body = Body::default();
        body.hurt(Part::Chest, 3, None);
        body.hurt(Part::Belly, 1, None);
        body.hurt(Part::LeftLeg, 2, None);
        let s = Live::default().read(&State::default(), &body, Instant::now(), 0.1);
        assert_eq!(s.inj, [0, 1, 0, 0, 2, 0]);
    }
}
