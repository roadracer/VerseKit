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

//! The pages of a screen on a tab of the telemetry. A page is a list of the same values and buttons the tabs hold;
//! nothing here has a value or an action of its own.

use std::sync::OnceLock;

use super::board::Tile;
use super::controls::{self, Control};
use crate::language::{self, Lang};

/// A page a screen turns to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    State,
    Power,
    Settings,
    Weapons,
}

impl Page {
    /// In the order the arrows turn them.
    pub const ALL: [Page; 4] = [Page::State, Page::Power, Page::Settings, Page::Weapons];

    /// How a preset saves it.
    pub fn saved(self) -> &'static str {
        match self {
            Page::State => "zustand",
            Page::Power => "energie",
            Page::Settings => "einstellungen",
            Page::Weapons => "waffen",
        }
    }

    /// The one saved as `word`; the first where this version does not know it.
    pub fn of(word: &str) -> Page {
        Page::ALL.into_iter().find(|page| page.saved() == word).unwrap_or_default()
    }

    /// Its name in the language of this thread.
    pub fn name(self) -> String {
        language::t(&format!("tm_seite_{}", self.saved()))
    }

    /// The page after this one, or before it, round and round.
    pub fn turned(self, on: bool) -> Page {
        let count = Page::ALL.len();
        let at = Page::ALL.iter().position(|page| *page == self).unwrap_or(0);
        Page::ALL[(at + if on { 1 } else { count - 1 }) % count]
    }

    /// How many tiles stand side by side: the page of the power has a system and its three steps in a row.
    pub fn columns(self) -> usize {
        match self {
            Page::Power => 4,
            _ => 3,
        }
    }

    /// The values (by their key) and buttons (with their mark), and the label where the usual one is too long for the
    /// place: the steps stand beside the system they belong to.
    fn content(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Page::State => &[
                ("zustand", ""),
                ("schilde", ""),
                ("tempo", ""),
                ("wasserstoff", ""),
                ("quantum", ""),
                ("warn_tafel", ""),
                ("@v_toggle_landing_system", ""),
                ("@v_toggle_all_doors", ""),
                ("@v_lights", ""),
            ],
            Page::Power => &[
                ("@v_power_toggle", ""),
                ("@v_flightready", ""),
                ("@v_engineering_assignment_reset", ""),
                ("strom_kuehler", ""),
                ("@v_power_toggle_weapons", ""),
                ("@v_engineering_assignment_weapons_decrease", "−"),
                ("@v_engineering_assignment_weapons_increase", "+"),
                ("@v_engineering_assignment_weapons_max", MOST),
                ("@v_power_toggle_thrusters", ""),
                ("@v_engineering_assignment_engine_decrease", "−"),
                ("@v_engineering_assignment_engine_increase", "+"),
                ("@v_engineering_assignment_engine_max", MOST),
                ("@v_power_toggle_shields", ""),
                ("@v_engineering_assignment_shields_decrease", "−"),
                ("@v_engineering_assignment_shields_increase", "+"),
                ("@v_engineering_assignment_shields_max", MOST),
            ],
            Page::Settings => &[
                ("@v_master_mode_cycle", ""),
                ("@v_ifcs_vector_decoupling_toggle", ""),
                ("@v_ifcs_speed_limiter_toggle", ""),
                ("@v_ifcs_gravity_compensation_toggle", ""),
                ("@v_ifcs_proximity_assist_toggle", ""),
                ("@v_vtol_toggle", ""),
                ("@v_transform_cycle", ""),
                ("@v_toggle_all_doorlocks", ""),
                ("@v_lights", ""),
            ],
            Page::Weapons => &[
                ("@v_toggle_guns_mode", ""),
                ("@v_weapon_gimbals_state_toggle", ""),
                ("@v_power_toggle_weapons", ""),
                ("waffen_bereit", ""),
                ("waffen_strom", ""),
                ("waffen_preset", ""),
                ("taeuschkoerper", ""),
                ("stoerer", ""),
                ("schilde", ""),
            ],
        }
    }

    /// The tiles of the page, their short labels in the language of this thread. They stand still: the player changes
    /// the screen, not what is on it.
    pub fn tiles(self) -> &'static [Tile] {
        static PAGES: OnceLock<[Vec<Tile>; 12]> = OnceLock::new();
        let langs = [Lang::De, Lang::En, Lang::Ru];
        let pages = PAGES.get_or_init(|| {
            std::array::from_fn(|at| {
                let most = language::text_in(langs[at / 4], "tm_seite_max").unwrap_or_default();
                let tile = |(key, label): &(&str, &str)| Tile {
                    pinned: true,
                    label: (if *label == MOST { most } else { *label }).to_string(),
                    guard: controls::of_key(key).map(Control::guard).unwrap_or_default(),
                    ..Tile::new(key)
                };
                Page::ALL[at % 4].content().iter().map(tile).collect()
            })
        });
        let lang = langs.iter().position(|lang| *lang == language::current()).unwrap_or(1);
        let page = Page::ALL.iter().position(|page| *page == self).unwrap_or(0);
        &pages[lang * 4 + page]
    }
}

/// Stands for the short label of the step that gives a system all it can take.
const MOST: &str = "max";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_hold_only_what_the_tabs_can_hold_and_tell_nothing_twice() {
        for page in Page::ALL {
            assert_eq!(Page::of(page.saved()), page);
            assert_eq!((page.turned(true).turned(false), page.turned(false).turned(true)), (page, page));
            let tiles = page.tiles();
            assert_eq!(tiles.len(), page.content().len());
            assert_eq!(tiles.len() % page.columns(), 0, "{page:?}: whole rows");
            for tile in tiles {
                assert!(tile.entry().is_some() != tile.control().is_some(), "{page:?}: {}", tile.key);
                // No instrument beside a button that tells the same.
                let told = tile.control().and_then(|control| control.value());
                assert!(!tiles.iter().any(|other| Some(other.key.as_str()) == told), "{page:?}: {told:?}");
            }
            for lang in [Lang::De, Lang::En, Lang::Ru] {
                assert!(language::text_in(lang, &format!("tm_seite_{}", page.saved())).is_some());
            }
        }
        assert_eq!(Page::of("spaeter"), Page::State);
    }

    /// Weapons, engines and shields each stand in a row of their own: the system, less, more, all of it.
    #[test]
    fn a_row_of_the_power_page_is_one_system() {
        let rows: Vec<Vec<&str>> =
            Page::Power.tiles().chunks(4).map(|row| row.iter().map(|tile| tile.key.as_str()).collect()).collect();
        for (row, (power, steps)) in
            rows[1..].iter().zip([("weapons", "weapons"), ("thrusters", "engine"), ("shields", "shields")])
        {
            let step = |what: &str| format!("@v_engineering_assignment_{steps}_{what}");
            assert_eq!(*row, [format!("@v_power_toggle_{power}"), step("decrease"), step("increase"), step("max")]);
        }
    }
}
