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

//! The consoles: presets with the buttons and the values of one job. A value that a button on the same console tells
//! already does not stand beside it. No button fires, ejects or destroys: the list of the controls has none.

use super::board::{Kind, Tile};
use super::controls::{self, Control};

/// The tiles of a console, each with its size in cells; nothing for any other kind.
fn content(kind: Kind) -> &'static [(&'static str, (u8, u8))] {
    const ONE: (u8, u8) = (1, 1);
    const WIDE: (u8, u8) = (2, 1);
    const LARGE: (u8, u8) = (2, 2);
    match kind {
        Kind::ConsolePilot => &[
            ("tempo", LARGE),
            ("zustand", ONE),
            ("schilde", ONE),
            ("wasserstoff", ONE),
            ("quantum", ONE),
            ("warn_tafel", WIDE),
            ("@v_flightready", ONE),
            ("@v_toggle_landing_system", ONE),
            ("@v_atc_request", ONE),
            ("@v_lights", ONE),
            ("@v_master_mode_cycle", ONE),
            ("@v_toggle_quantum_mode", ONE),
            ("@v_ifcs_vector_decoupling_toggle", ONE),
            ("@v_vtol_toggle", ONE),
            ("@v_toggle_docking_request", ONE),
            ("@v_toggle_all_doors", ONE),
            ("radarhoehe", ONE),
            ("g_kraft", ONE),
        ],
        Kind::ConsoleAvionics => &[
            ("warn_tafel", WIDE),
            ("strom_kuehler", ONE),
            ("strom_lebenserhaltung", ONE),
            ("strom_sensoren", ONE),
            ("@v_power_toggle", ONE),
            ("@v_power_toggle_weapons", ONE),
            ("@v_power_toggle_shields", ONE),
            ("@v_power_toggle_thrusters", ONE),
            ("@v_engineering_assignment_reset", ONE),
            ("@v_ifcs_speed_limiter_toggle", ONE),
            ("@v_ifcs_gravity_compensation_toggle", ONE),
            ("@v_ifcs_proximity_assist_toggle", ONE),
            ("@v_toggle_scan_mode", ONE),
            ("@v_invoke_ping", ONE),
            ("@v_mfd_interact_cycle_backwards_short", ONE),
            ("@v_mfd_interact_cycle_forwards_short", ONE),
            ("@v_mfd_select_view_resource_network_short", ONE),
            ("@v_mfd_select_view_diagnostics_short", ONE),
        ],
        Kind::ConsoleCombat => &[
            ("schilde", LARGE),
            ("schild_vorn", ONE),
            ("schild_hinten", ONE),
            ("schild_links", ONE),
            ("schild_rechts", ONE),
            ("zustand", ONE),
            ("tempo", ONE),
            ("waffen_bereit", ONE),
            ("taeuschkoerper", ONE),
            ("stoerer", ONE),
            ("warn_tafel", WIDE),
            ("@v_toggle_guns_mode", ONE),
            ("@v_weapon_gimbals_state_toggle", ONE),
            ("@v_power_toggle_weapons", ONE),
            ("@v_shield_raise_level_forward", ONE),
            ("@v_shield_raise_level_back", ONE),
            ("@v_shield_raise_level_left", ONE),
            ("@v_shield_raise_level_right", ONE),
            ("@v_shield_reset_level", ONE),
        ],
        Kind::ConsoleMining => &[
            ("zustand", WIDE),
            ("schilde", ONE),
            ("wasserstoff", ONE),
            ("tempo", ONE),
            ("radarhoehe", ONE),
            ("aussentemperatur", ONE),
            ("warn_tafel", WIDE),
            ("@v_toggle_mining_mode", ONE),
            ("@v_toggle_scan_mode", ONE),
            ("@v_invoke_ping", ONE),
            ("@v_lights", ONE),
            ("@v_ifcs_vector_decoupling_toggle", ONE),
            ("@v_toggle_landing_system", ONE),
            ("@v_atc_request", ONE),
            ("ort", WIDE),
        ],
        Kind::ConsoleSalvage => &[
            ("zustand", WIDE),
            ("schilde", ONE),
            ("wasserstoff", ONE),
            ("tempo", ONE),
            ("quantum", ONE),
            ("warn_tafel", WIDE),
            ("@v_toggle_salvage_mode", ONE),
            ("@v_toggle_scan_mode", ONE),
            ("@v_lights", ONE),
            ("@v_ifcs_vector_decoupling_toggle", ONE),
            ("@v_ifcs_proximity_assist_toggle", ONE),
            ("@v_toggle_all_doors", ONE),
            ("@v_toggle_landing_system", ONE),
            ("ort", WIDE),
        ],
        Kind::ConsoleGround => &[
            ("tempo", LARGE),
            ("zustand", ONE),
            ("schilde", ONE),
            ("wasserstoff", ONE),
            ("kompass", ONE),
            ("warn_tafel", WIDE),
            ("@v_power_toggle", ONE),
            ("@v_lights", ONE),
            ("@v_toggle_all_doors", ONE),
            ("@v_toggle_all_doorlocks", ONE),
            ("aussentemperatur", ONE),
            ("atemluft", ONE),
            ("ort", WIDE),
        ],
        Kind::ConsoleEva => &[
            ("sauerstoff", WIDE),
            ("gesundheit", WIDE),
            ("puls", ONE),
            ("koerpertemperatur", ONE),
            ("@toggle_flashlight", ONE),
            ("@mobiglas", ONE),
            ("aussentemperatur", ONE),
            ("druck", ONE),
            ("schwerkraft", ONE),
            ("atemluft", ONE),
            ("strahlung", ONE),
            ("ort", WIDE),
        ],
        _ => &[],
    }
}

pub(super) fn tiles(kind: Kind) -> Vec<Tile> {
    let tile = |(key, cells): &(&str, (u8, u8))| Tile {
        cells: *cells,
        guard: controls::of_key(key).map(Control::guard).unwrap_or_default(),
        ..Tile::new(key)
    };
    content(kind).iter().map(tile).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::board::{Board, Preset};

    #[test]
    fn a_console_holds_buttons_and_values_and_tells_nothing_twice() {
        for kind in Kind::CONSOLES {
            let tiles = tiles(kind);
            assert!(tiles.iter().any(|tile| tile.control().is_some()), "{kind:?}: buttons");
            assert!(tiles.iter().any(|tile| tile.entry().is_some()), "{kind:?}: values");
            let mut seen = std::collections::HashSet::new();
            for tile in &tiles {
                assert!(tile.entry().is_some() != tile.control().is_some(), "{kind:?}: {}", tile.key);
                assert!(seen.insert(&tile.key), "{kind:?}: {} twice", tile.key);
                let told = tile.control().and_then(Control::value);
                assert!(!tiles.iter().any(|other| Some(other.key.as_str()) == told), "{kind:?}: {told:?} twice");
            }
        }
    }

    /// Nobody gets a console without asking for it; one taken is a preset like any other, kept with its changes.
    #[test]
    fn a_console_is_only_offered_and_changes_no_other_preset() {
        let shipped = Board::shipped();
        assert!(!shipped.presets.iter().any(|preset| preset.kind.is_console()));
        assert_eq!(shipped.consoles(), Kind::CONSOLES);
        let mut board = shipped.clone();
        board.presets[1].tiles.remove(0);
        board.presets[1].name = "Мой".into();
        let before = board.presets.clone();
        let at = board.add_shipped(Kind::ConsolePilot).expect("room");
        assert_eq!(board.presets[..at], before);
        assert!(board.presets[at].is_shipped() && board.presets[at].overlay);
        assert_eq!(board.add_shipped(Kind::ConsolePilot), None, "it stands there already");
        board.presets[at].tiles.remove(3);
        let read = Board::of_value(Some(&board.to_value()));
        assert_eq!(read, board);
        assert!(!read.consoles().contains(&Kind::ConsolePilot));
        assert!(board.reset(at));
        assert_eq!(board.presets[at], Preset::shipped(Kind::ConsolePilot));
        assert!(board.remove(at));
        assert_eq!(Board::of_value(Some(&board.to_value())).presets, before);
    }
}
