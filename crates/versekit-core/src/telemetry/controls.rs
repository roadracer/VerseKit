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

//! The controls of the ship: the one list of actions the ship panel and the buttons on the tabs of the telemetry offer,
//! with what the telemetry tells of the state of each. It only names and reads; nothing here reaches the game.

use std::time::Instant;

use super::State;
use super::catalog::{self, Reading};

/// What stands before the action where a preset saves a control, so none is taken for a value of the catalogue.
pub const MARK: char = '@';

/// How the state of a control is told.
#[derive(Clone, Copy, Debug)]
enum Told {
    /// The game does not tell it.
    Not,
    /// The switch of the catalogue with this key.
    On(&'static str),
    /// The opposite of that switch.
    Off(&'static str),
    /// A choice of the catalogue: its key, the word that counts as on and the one that counts as off.
    Word(&'static str, &'static str, &'static str),
    /// On while the working mode of the seat is this one.
    Mode(&'static str),
}

/// How the player presses a button of a tab before its action goes to the game: once in every case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guard {
    /// A click.
    #[default]
    Click,
    /// Held until a bar is full.
    Hold,
    /// A cover the first click opens.
    Cover,
    /// The key stays down as long as the button does.
    Down,
}

impl Guard {
    pub const ALL: [Guard; 4] = [Guard::Click, Guard::Hold, Guard::Cover, Guard::Down];

    /// How a preset saves it; a click saves nothing.
    pub fn saved(self) -> &'static str {
        match self {
            Guard::Click => "",
            Guard::Hold => "halten",
            Guard::Cover => "klappe",
            Guard::Down => "gedrueckt",
        }
    }

    /// The one saved as `word`; a word of a later version asks for more than a click, so the cover stands for it.
    pub fn of(word: &str) -> Guard {
        Guard::ALL.into_iter().find(|guard| guard.saved() == word).unwrap_or(Guard::Cover)
    }

    pub fn text_key(self) -> &'static str {
        match self {
            Guard::Click => "tm_druck_klick",
            Guard::Hold => "tm_druck_halten",
            Guard::Cover => "tm_druck_klappe",
            Guard::Down => "tm_druck_unten",
        }
    }
}

/// The state of a control as the telemetry tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// The text key of the word for it.
    pub word: &'static str,
    /// `None` where it is neither on nor off: a gear on its way, a mode with a name of its own.
    pub on: Option<bool>,
}

/// One control: an action of the ship, and the reading that tells its state.
#[derive(Clone, Copy, Debug)]
pub struct Control {
    /// The action whose key is pressed; presets save it, so it never changes.
    pub action: &'static str,
    /// The action triggered through the telemetry of the game where `action` has no key that can be pressed.
    pub direct: &'static str,
    /// The text key of its name.
    pub label: &'static str,
    state: Told,
}

const fn button(action: &'static str, label: &'static str) -> Control {
    Control { action, direct: action, label, state: Told::Not }
}

const fn mode(action: &'static str, direct: &'static str, label: &'static str) -> Control {
    Control { action, direct, label, state: Told::Not }
}

/// The groups of the controls with the text key of their name. No button fires, ejects or destroys.
pub const GROUPS: [(&str, &[Control]); 7] = [
    (
        "ov_ga_g_basic",
        &[
            button("v_lights", "ov_ga_lights").told(Told::On("licht")),
            button("v_toggle_landing_system", "ov_ga_gear").told(Told::Word(
                "fahrwerk",
                "tm_c_ausgefahren",
                "tm_c_eingefahren",
            )),
            button("v_atc_request", "ov_ga_atc"),
            button("v_toggle_docking_request", "ov_ga_docking"),
            button("v_toggle_all_doors", "ov_ga_doors").told(Told::Word("tueren", "tm_c_offen", "tm_c_zu")),
            button("v_toggle_all_doorlocks", "ov_ga_door_locks").told(Told::Word(
                "tuerschloss",
                "tm_c_verriegelt",
                "tm_c_entriegelt",
            )),
            button("v_flightready", "ov_ga_flightready").told(Told::On("strom_alle")),
        ],
    ),
    (
        "ov_ga_g_power",
        &[
            button("v_power_toggle", "ov_ga_power").told(Told::On("strom_kraftwerke")),
            button("v_power_toggle_weapons", "ov_ga_power_weapons").told(Told::On("strom_waffen")),
            button("v_power_toggle_shields", "ov_ga_power_shields").told(Told::On("strom_schildgeneratoren")),
            button("v_power_toggle_thrusters", "ov_ga_power_thrusters").told(Told::On("strom_triebwerke")),
            button("v_engineering_assignment_weapons_increase", "ov_ga_weapons_more"),
            button("v_engineering_assignment_weapons_decrease", "ov_ga_weapons_less"),
            button("v_engineering_assignment_weapons_max", "ov_ga_weapons_max"),
            button("v_engineering_assignment_shields_increase", "ov_ga_shields_more"),
            button("v_engineering_assignment_shields_decrease", "ov_ga_shields_less"),
            button("v_engineering_assignment_shields_max", "ov_ga_shields_max"),
            button("v_engineering_assignment_engine_increase", "ov_ga_engines_more"),
            button("v_engineering_assignment_engine_decrease", "ov_ga_engines_less"),
            button("v_engineering_assignment_engine_max", "ov_ga_engines_max"),
            button("v_engineering_assignment_reset", "ov_ga_assignment_reset"),
        ],
    ),
    (
        "ov_ga_g_shields",
        &[
            button("v_shield_raise_level_forward", "ov_ga_shield_front"),
            button("v_shield_raise_level_back", "ov_ga_shield_back"),
            button("v_shield_raise_level_left", "ov_ga_shield_left"),
            button("v_shield_raise_level_right", "ov_ga_shield_right"),
            button("v_shield_raise_level_up", "ov_ga_shield_top"),
            button("v_shield_raise_level_down", "ov_ga_shield_bottom"),
            button("v_shield_reset_level", "ov_ga_shield_reset"),
        ],
    ),
    (
        "ov_ga_g_modes",
        &[
            button("v_master_mode_cycle", "ov_ga_master_mode").told(Told::Word("modus", "", "")),
            mode("v_toggle_flight_mode", "v_set_flight_mode", "ov_ga_mode_flight").told(Told::Mode("tm_c_am_flug")),
            mode("v_toggle_guns_mode", "v_set_guns_mode", "ov_ga_mode_guns").told(Told::Mode("tm_c_am_kampf")),
            mode("v_toggle_scan_mode", "v_set_scan_mode", "ov_ga_mode_scan").told(Told::Mode("tm_c_am_scan")),
            mode("v_toggle_quantum_mode", "v_set_quantum_mode", "ov_ga_mode_quantum")
                .told(Told::Mode("tm_c_am_quantennav")),
            mode("v_toggle_mining_mode", "v_set_mining_mode", "ov_ga_mode_mining").told(Told::Mode("tm_c_am_bergbau")),
            mode("v_toggle_salvage_mode", "v_set_salvage_mode", "ov_ga_mode_salvage")
                .told(Told::Mode("tm_c_am_bergung")),
            mode("v_toggle_refuel_mode", "v_set_refuel_mode", "ov_ga_mode_refuel").told(Told::Mode("tm_c_am_tanken")),
        ],
    ),
    (
        "ov_ga_g_flight",
        &[
            button("v_vtol_toggle", "ov_ga_vtol").told(Told::Word("vtol", "tm_c_ausgefahren", "tm_c_eingefahren")),
            button("v_transform_cycle", "ov_ga_transform").told(Told::Word(
                "umbau",
                "tm_c_ausgefahren",
                "tm_c_eingefahren",
            )),
            button("v_ifcs_vector_decoupling_toggle", "ov_ga_decoupled").told(Told::Off("ifcs_gekoppelt")),
            button("v_ifcs_speed_limiter_toggle", "ov_ga_limiter").told(Told::On("ifcs_tempolimit")),
            button("v_ifcs_gravity_compensation_toggle", "ov_ga_gravity").told(Told::On("ifcs_schwerkraft")),
            button("v_ifcs_proximity_assist_toggle", "ov_ga_proximity").told(Told::On("ifcs_naehe")),
            button("v_weapon_gimbals_state_toggle", "ov_ga_gimbals").told(Told::Off("gimbal_sperre")),
            button("v_invoke_ping", "ov_ga_ping"),
        ],
    ),
    (
        "ov_ga_g_mfd",
        &[
            button("v_mfd_interact_cycle_backwards_short", "ov_ga_mfd_previous"),
            button("v_mfd_interact_cycle_forwards_short", "ov_ga_mfd_next"),
            button("v_mfd_soft_select_mfd_primary_short", "ov_ga_mfd_primary"),
            button("v_mfd_soft_select_cast_left_short", "ov_ga_mfd_cast_left"),
            button("v_mfd_soft_select_cast_right_short", "ov_ga_mfd_cast_right"),
            button("v_mfd_select_view_self_status_short", "ov_ga_mfd_self"),
            button("v_mfd_select_view_target_status_short", "ov_ga_mfd_target"),
            button("v_mfd_select_view_resource_network_short", "ov_ga_mfd_power"),
            button("v_mfd_select_view_diagnostics_short", "ov_ga_mfd_diagnostics"),
            button("v_mfd_select_view_configuration_short", "ov_ga_mfd_configuration"),
            button("v_mfd_select_view_ifcs_short", "ov_ga_mfd_ifcs"),
            button("v_mfd_select_view_scanning_short", "ov_ga_mfd_scanning"),
            button("v_mfd_select_view_comms_short", "ov_ga_mfd_comms"),
            button("v_mfd_movement_up_short", "ov_ga_mfd_up"),
            button("v_mfd_movement_down_short", "ov_ga_mfd_down"),
            button("v_mfd_movement_left_short", "ov_ga_mfd_left"),
            button("v_mfd_movement_right_short", "ov_ga_mfd_right"),
            button("v_mfd_quick_action_repair_all", "ov_ga_mfd_repair"),
        ],
    ),
    // What a player does with the suit, not the ship.
    ("ov_ga_g_person", &[button("toggle_flashlight", "ov_ga_flashlight"), button("mobiglas", "ov_ga_mobiglas")]),
];

impl Control {
    const fn told(self, state: Told) -> Control {
        Control { state, ..self }
    }

    /// The state now; `None` where the game does not tell it or its last word is too old.
    pub fn status(&self, state: &State, now: Instant) -> Option<Status> {
        let switch = |on: bool| Status { word: if on { "tm_c_an" } else { "tm_c_aus" }, on: Some(on) };
        let read = |key: &str| match state.read_key(key, now)? {
            Reading::Flag(on) => Some(on),
            Reading::Choice("tm_c_an") => Some(true),
            Reading::Choice("tm_c_aus") => Some(false),
            _ => None,
        };
        match self.state {
            Told::Not => None,
            Told::On(key) => read(key).map(switch),
            Told::Off(key) => read(key).map(|on| switch(!on)),
            Told::Word(key, on, off) => match state.read_key(key, now)? {
                Reading::Choice(word) if word == on => Some(Status { word, on: Some(true) }),
                Reading::Choice(word) if word == off => Some(Status { word, on: Some(false) }),
                Reading::Choice(word) => Some(Status { word, on: None }),
                _ => None,
            },
            Told::Mode(mode) => match state.read_key("arbeitsmodus", now)? {
                Reading::Choice(word) => Some(switch(word == mode)),
                _ => None,
            },
        }
    }

    /// The value of the catalogue this control tells itself, so a tile for it can give way to the control.
    pub fn value(&self) -> Option<&'static str> {
        match self.state {
            Told::On(key) | Told::Off(key) | Told::Word(key, ..) => Some(key),
            Told::Not | Told::Mode(_) => None,
        }
    }

    /// The guard a new button of it starts with: what can end a flight or a life by a slip is held.
    pub fn guard(&self) -> Guard {
        match self.action {
            "v_power_toggle" | "v_toggle_all_doors" => Guard::Hold,
            _ if self.held() => Guard::Down,
            _ => Guard::Click,
        }
    }

    /// The game does it only while its key is held; the same key pressed shortly is another action.
    pub fn held(&self) -> bool {
        self.action.ends_with("_max")
    }

    /// The short name on a tile.
    pub fn name(&self) -> String {
        crate::language::t(&format!("{}_k", self.label))
    }

    /// How a preset names it: [`MARK`] and the action.
    pub fn key(&self) -> String {
        format!("{MARK}{}", self.action)
    }

    /// Its symbol: that of the value it tells, else a plain button.
    pub fn icon(&self) -> &'static str {
        self.value().and_then(catalog::entry).map_or("circle-dot", catalog::icon)
    }
}

/// Every control, group by group.
pub fn all() -> impl Iterator<Item = &'static Control> {
    GROUPS.iter().flat_map(|(_, controls)| controls.iter())
}

/// The control a preset names `key` (with its [`MARK`]).
pub fn of_key(key: &str) -> Option<&'static Control> {
    let action = key.strip_prefix(MARK)?;
    all().find(|control| control.action == action)
}
