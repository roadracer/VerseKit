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

//! When a tile of the telemetry shows: a list to choose from, each one read from the telemetry. A condition only shows
//! or hides; it never sends anything to the game.

use std::time::Instant;

use super::State;
use super::catalog::Reading;

/// The condition of a tile or a group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Always,
    Pilot,
    Gunner,
    Crew,
    Seated,
    Foot,
    Eva,
    Ship,
    Ground,
    Landed,
    Flying,
    Scm,
    Nav,
    Fight,
    Mining,
    Salvage,
    Scan,
    Refuel,
}

/// What a condition asks of a value of the catalogue.
enum Asked {
    Nothing,
    /// The choice is one of these words.
    Word(&'static str, &'static [&'static str]),
    /// The switch stands so.
    Flag(&'static str, bool),
}

impl When {
    pub const ALL: [When; 18] = [
        When::Always,
        When::Pilot,
        When::Gunner,
        When::Crew,
        When::Seated,
        When::Foot,
        When::Eva,
        When::Ship,
        When::Ground,
        When::Landed,
        When::Flying,
        When::Scm,
        When::Nav,
        When::Fight,
        When::Mining,
        When::Salvage,
        When::Scan,
        When::Refuel,
    ];

    /// How a preset saves it; "always" saves nothing.
    pub fn saved(self) -> &'static str {
        match self {
            When::Always => "",
            When::Pilot => "pilot",
            When::Gunner => "schuetze",
            When::Crew => "besatzung",
            When::Seated => "sitzend",
            When::Foot => "zu_fuss",
            When::Eva => "eva",
            When::Ship => "raumschiff",
            When::Ground => "bodenfahrzeug",
            When::Landed => "gelandet",
            When::Flying => "im_flug",
            When::Scm => "scm",
            When::Nav => "nav",
            When::Fight => "kampf",
            When::Mining => "bergbau",
            When::Salvage => "bergung",
            When::Scan => "scan",
            When::Refuel => "tanken",
        }
    }

    /// The one saved as `word`; one of a later version hides nothing.
    pub fn of(word: &str) -> When {
        When::ALL.into_iter().find(|when| when.saved() == word).unwrap_or_default()
    }

    /// Its name in the language of this thread.
    pub fn name(self) -> String {
        let key = if self == When::Always { "immer" } else { self.saved() };
        crate::language::t(&format!("tm_wenn_{key}"))
    }

    fn asked(self) -> Asked {
        match self {
            When::Always => Asked::Nothing,
            When::Pilot => Asked::Word("rolle", &["tm_c_pilot"]),
            When::Gunner => Asked::Word("rolle", &["tm_c_schuetze"]),
            When::Crew => Asked::Word("rolle", &["tm_c_besatzung"]),
            When::Seated => Asked::Word("fortbewegung", &["tm_c_sitzend"]),
            When::Foot => Asked::Word("fortbewegung", &["tm_c_zu_fuss"]),
            When::Eva => Asked::Word("fortbewegung", &["tm_c_eva"]),
            When::Ship => Asked::Word("schiff_art", &["tm_c_raumschiff"]),
            When::Ground => Asked::Word("schiff_art", &["tm_c_bodenfahrzeug", "tm_c_gravlev"]),
            When::Landed => Asked::Flag("gelandet", true),
            When::Flying => Asked::Flag("gelandet", false),
            When::Scm => Asked::Word("modus", &["tm_c_scm"]),
            When::Nav => Asked::Word("modus", &["tm_c_nav"]),
            When::Fight => Asked::Word("arbeitsmodus", &["tm_c_am_kampf"]),
            When::Mining => Asked::Word("arbeitsmodus", &["tm_c_am_bergbau"]),
            When::Salvage => Asked::Word("arbeitsmodus", &["tm_c_am_bergung"]),
            When::Scan => Asked::Word("arbeitsmodus", &["tm_c_am_scan"]),
            When::Refuel => Asked::Word("arbeitsmodus", &["tm_c_am_tanken"]),
        }
    }

    /// Whether the game says now that it holds; what the game does not say, or said too long ago, does not hold.
    pub fn holds(self, state: &State, now: Instant) -> bool {
        match self.asked() {
            Asked::Nothing => true,
            Asked::Word(key, words) => {
                matches!(state.read_key(key, now), Some(Reading::Choice(word)) if words.contains(&word))
            }
            Asked::Flag(key, wanted) => state.read_key(key, now) == Some(Reading::Flag(wanted)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::{Lang, text_in};
    use crate::telemetry::{FRESH, catalog, sample};

    #[test]
    fn every_condition_has_a_name_and_asks_for_what_the_catalogue_holds() {
        let mut seen = std::collections::HashSet::new();
        for when in When::ALL {
            assert_eq!(When::of(when.saved()), when);
            assert!(seen.insert(when.saved()));
            let key = format!("tm_wenn_{}", if when == When::Always { "immer" } else { when.saved() });
            for lang in [Lang::De, Lang::En, Lang::Ru] {
                assert!(text_in(lang, &key).is_some(), "{key}");
            }
            match when.asked() {
                Asked::Nothing => assert_eq!(when, When::Always),
                Asked::Word(key, words) => {
                    let Some(catalog::Source::Choice(_, choices)) = catalog::entry(key).map(|e| e.source) else {
                        panic!("{key} is no choice")
                    };
                    assert!(words.iter().all(|word| choices.contains(word)), "{key}: {words:?}");
                }
                Asked::Flag(key, _) => {
                    assert!(matches!(catalog::entry(key).map(|e| e.source), Some(catalog::Source::Flag(_))), "{key}");
                }
            }
        }
        assert_eq!(When::of("spaeter"), When::Always);
    }

    #[test]
    fn a_condition_holds_only_while_the_game_says_so() {
        let now = Instant::now();
        let mut state = State::default();
        let holding = |state: &State, at| When::ALL.into_iter().filter(|w| w.holds(state, at)).collect::<Vec<_>>();
        assert_eq!(holding(&state, now), [When::Always], "nothing is known yet");
        for message in sample::flying() {
            state.take(&message, now);
        }
        let flying = holding(&state, now);
        assert!(flying.contains(&When::Seated) && flying.contains(&When::Flying), "{flying:?}");
        assert!(!flying.contains(&When::Landed) && !flying.contains(&When::Foot), "{flying:?}");
        let later = now + FRESH + std::time::Duration::from_millis(1);
        assert_eq!(holding(&state, later), [When::Always], "old words count no more");
    }
}
