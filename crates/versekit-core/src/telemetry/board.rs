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

//! The presets of the telemetry: tabs of the dashboard page and of the overlay, each a list of values from the
//! catalogue in the order the player chose. Several ship with HoboKit as a suggestion ([`Kind::SHIPPED`]); the player
//! changes, renames, moves or removes them and adds own ones.
//!
//! Saved as one setting, `telemetrie_presets`: a list of `{"art", "name", "werte", "overlay"}`, where `werte` holds
//! catalogue keys, a size after a colon where it is not the small one (`"tempo:breit"`), and in the same order the
//! buttons of the ship by their action (`"@v_lights:breit"`, see [`controls`]). A shipped preset the player
//! removed leaves `{"geloescht": "<art>"}` in the list, so a kind that is new in a version is told apart from one
//! that was removed: the new one is added for everybody, the removed one never comes back by itself.

use super::catalog::{self, CATALOG, Entry};
use super::controls::{self, Control};
use crate::jsonio::Value;
use crate::language;
use crate::paths::Paths;

/// The setting holding every preset.
pub const SETTING: &str = "telemetrie_presets";
/// The setting holding the tab chosen on the dashboard page.
pub const SETTING_TAB: &str = "telemetrie_reiter";
/// The setting holding the tab chosen in the overlay.
pub const SETTING_OVERLAY_TAB: &str = "overlay_telemetrie_reiter";
/// The setting of the switch that leaves out the tiles whose value the game does not send.
pub const SETTING_HIDE_EMPTY: &str = "telemetrie_leere_ausblenden";
/// The setting of the switch that lets the chosen preset follow the seat of the player.
pub const SETTING_FOLLOW_SEAT: &str = "telemetrie_preset_sitz";
/// The field of an entry of [`SETTING`] that names a shipped preset the player removed.
const REMOVED: &str = "geloescht";
/// The most presets a player can have.
pub const MOST: usize = 20;

/// The sizes a tile has by name, in cells of the board across and down; the first one is saved without a name.
/// Other sizes are saved as `<across>x<down>` in cells.
pub const SIZES: [(&str, (u8, u8)); 4] = [("klein", (1, 1)), ("breit", (2, 1)), ("hoch", (1, 2)), ("gross", (2, 2))];
/// The cells a tile can take across and down.
pub const CELLS: std::ops::RangeInclusive<u8> = 1..=4;

/// Which preset it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    General,
    Flight,
    OnFoot,
    /// Driving a ground vehicle.
    Ground,
    /// Fighting in a ship, and the seat of a gunner.
    Combat,
    /// Travelling by quantum drive.
    Travel,
    /// Mining and salvage: the ship around the work (the game sends no values of the laser or the rock).
    Mining,
    Own,
}

impl Kind {
    /// The kinds HoboKit ships, in the order of the tabs of a new player.
    pub const SHIPPED: [Kind; 7] =
        [Kind::General, Kind::Flight, Kind::OnFoot, Kind::Ground, Kind::Combat, Kind::Travel, Kind::Mining];
    /// The kinds that came after the first three: a list saved before them gets them once.
    const LATER: [Kind; 4] = [Kind::Ground, Kind::Combat, Kind::Travel, Kind::Mining];

    fn saved(self) -> &'static str {
        match self {
            Kind::General => "generell",
            Kind::Flight => "flug",
            Kind::OnFoot => "zu_fuss",
            Kind::Ground => "boden",
            Kind::Combat => "kampf",
            Kind::Travel => "reise",
            Kind::Mining => "bergbau",
            Kind::Own => "eigen",
        }
    }

    fn of(saved: &str) -> Option<Kind> {
        Kind::SHIPPED.into_iter().chain([Kind::Own]).find(|k| k.saved() == saved)
    }

    /// The text key of the name of a shipped preset.
    pub fn text_key(self) -> &'static str {
        match self {
            Kind::General => "tm_preset_generell",
            Kind::Flight => "tm_preset_flug",
            Kind::OnFoot => "tm_preset_zu_fuss",
            Kind::Ground => "tm_preset_boden",
            Kind::Combat => "tm_preset_kampf",
            Kind::Travel => "tm_preset_reise",
            Kind::Mining => "tm_preset_bergbau",
            Kind::Own => "tm_preset_eigen",
        }
    }

    /// The values a shipped preset starts with.
    pub fn shipped_values(self) -> &'static [&'static str] {
        match self {
            Kind::General => &[
                "konto",
                "gesundheit",
                "sauerstoff",
                "hunger",
                "durst",
                "aussentemperatur",
                "straftat",
                "hoheitsgebiet",
                "schutzzone",
            ],
            Kind::Flight => &[
                "tempo",
                "zustand",
                "schilde",
                "wasserstoff",
                "quantum",
                "g_kraft",
                "modus",
                "taeuschkoerper",
                "stoerer",
                "warn_tafel",
                "quantum_ziel",
                "quantum_status",
                "quantum_ankunft",
                "radarhoehe",
            ],
            Kind::OnFoot => &[
                "gesundheit",
                "sauerstoff",
                "puls",
                "koerpertemperatur",
                "aussentemperatur",
                "ort",
                "hunger",
                "durst",
                "druck",
                "schwerkraft",
                "atemluft",
                "strahlung",
            ],
            Kind::Ground => &[
                "tempo",
                "zustand",
                "schilde",
                "wasserstoff",
                "kompass",
                "licht",
                "waffen",
                "aussentemperatur",
                "atemluft",
                "warn_tafel",
                "ort",
            ],
            Kind::Combat => &[
                "schilde",
                "schild_vorn",
                "schild_hinten",
                "schild_links",
                "schild_rechts",
                "zustand",
                "tempo",
                "g_kraft",
                "boost_vorrat",
                "waffen_bereit",
                "taeuschkoerper",
                "stoerer",
                "warn_tafel",
            ],
            Kind::Travel => &[
                "quantum",
                "quantum_status",
                "quantum_strecke",
                "quantum_ankunft",
                "quantum_kalibrierung",
                "quantum_aufladen",
                "wasserstoff",
                "modus",
                "tempo",
                "quantum_ziel",
                "ort",
                "hoheitsgebiet",
            ],
            Kind::Mining => &[
                "zustand",
                "schilde",
                "tempo",
                "radarhoehe",
                "modus",
                "wasserstoff",
                "quantum",
                "strom_alle",
                "aussentemperatur",
                "warn_tafel",
                "arbeitsmodus",
                "ort",
                "konto",
            ],
            Kind::Own => &[],
        }
    }

    /// The cells a value of a shipped preset starts with. Beside the biometrics card as shipped, on a window of usual
    /// width, each preset fills three whole rows: the speed large, what matters most wide, the rest on one cell.
    fn shipped_cells(self, key: &str) -> (u8, u8) {
        match (self, key) {
            (Kind::Flight, "tempo") => (2, 2),
            (Kind::Flight, "warn_tafel" | "quantum_ziel") | (Kind::General, _) => (2, 1),
            (Kind::OnFoot, "gesundheit" | "sauerstoff" | "puls" | "koerpertemperatur" | "aussentemperatur" | "ort") => {
                (2, 1)
            }
            (Kind::Ground, "tempo") | (Kind::Combat, "schilde") | (Kind::Travel, "quantum") => (2, 2),
            (Kind::Ground | Kind::Combat | Kind::Mining, "warn_tafel")
            | (Kind::Ground | Kind::Travel | Kind::Mining, "ort")
            | (Kind::Travel, "quantum_ziel" | "hoheitsgebiet")
            | (Kind::Mining, "zustand" | "arbeitsmodus" | "konto") => (2, 1),
            _ => SIZES[0].1,
        }
    }

    /// The values the shipped preset had before: a preset saved exactly so was never changed by the player and gets
    /// the values it ships with now. Each list holds only values the list of now still has.
    fn earlier_values(self) -> &'static [&'static [&'static str]] {
        match self {
            Kind::General => &[
                &["konto", "gesundheit", "sauerstoff", "hunger", "durst", "aussentemperatur"],
                &[
                    "konto",
                    "gesundheit",
                    "sauerstoff",
                    "hunger",
                    "durst",
                    "aussentemperatur",
                    "straftat",
                    "hoheitsgebiet",
                    "schutzzone",
                ],
            ],
            Kind::Flight => &[
                &["tempo", "radarhoehe", "zustand", "schilde", "wasserstoff", "quantum", "g_kraft", "modus"],
                &[
                    "tempo",
                    "radarhoehe",
                    "zustand",
                    "schilde",
                    "wasserstoff",
                    "quantum",
                    "g_kraft",
                    "modus",
                    "warn_tafel",
                    "taeuschkoerper",
                    "stoerer",
                    "quantum_status",
                    "quantum_ankunft",
                    "quantum_ziel",
                ],
            ],
            Kind::OnFoot => &[
                &["gesundheit", "sauerstoff", "puls", "koerpertemperatur", "aussentemperatur", "druck", "atemluft"],
                &[
                    "gesundheit",
                    "sauerstoff",
                    "puls",
                    "koerpertemperatur",
                    "aussentemperatur",
                    "druck",
                    "atemluft",
                    "strahlung",
                ],
            ],
            Kind::Ground | Kind::Combat | Kind::Travel | Kind::Mining | Kind::Own => &[],
        }
    }
}

/// One value or one button on a preset, with the size of its tile. A value only shows, a button acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    /// The key of the catalogue, or the one of a button ([`Control::key`]).
    pub key: String,
    /// Cells of the board across and down, each within [`CELLS`].
    pub cells: (u8, u8),
}

impl Tile {
    pub fn new(key: &str) -> Tile {
        Tile { key: key.to_string(), cells: SIZES[0].1 }
    }

    pub fn entry(&self) -> Option<&'static Entry> {
        catalog::entry(&self.key)
    }

    /// The button it is; `None` for a value.
    pub fn control(&self) -> Option<&'static Control> {
        controls::of_key(&self.key)
    }

    fn saved(&self) -> String {
        match SIZES.iter().position(|(_, cells)| *cells == self.cells) {
            Some(0) => self.key.clone(),
            Some(at) => format!("{}:{}", self.key, SIZES[at].0),
            None => format!("{}:{}x{}", self.key, self.cells.0, self.cells.1),
        }
    }

    fn of(saved: &str) -> Option<Tile> {
        let (key, size) = saved.split_once(':').unwrap_or((saved, SIZES[0].0));
        if !known(key) {
            return None;
        }
        let named = SIZES.iter().find(|(name, _)| *name == size).map(|(_, cells)| *cells);
        let counted = size.split_once('x').and_then(|(across, down)| {
            let cell = |n: &str| n.parse::<u8>().ok().filter(|n| CELLS.contains(n));
            Some((cell(across)?, cell(down)?))
        });
        Some(Tile { key: key.to_string(), cells: named.or(counted).unwrap_or(SIZES[0].1) })
    }
}

/// Whether a tile can stand for `key`: a value of the catalogue or a button.
fn known(key: &str) -> bool {
    catalog::entry(key).is_some() || controls::of_key(key).is_some()
}

/// One tab: a name and the values it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub kind: Kind,
    /// The name the player gave; empty for a preset that keeps the name of its kind.
    pub name: String,
    pub tiles: Vec<Tile>,
    /// Whether the overlay shows this preset as a tab.
    pub overlay: bool,
}

impl Preset {
    pub fn shipped(kind: Kind) -> Preset {
        Preset {
            kind,
            name: String::new(),
            tiles: kind
                .shipped_values()
                .iter()
                .map(|key| Tile { key: (*key).to_string(), cells: kind.shipped_cells(key) })
                .collect(),
            overlay: kind != Kind::Own,
        }
    }

    /// The name shown on the tab.
    pub fn title(&self) -> String {
        if self.name.trim().is_empty() { language::t(self.kind.text_key()) } else { self.name.clone() }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.tiles.iter().any(|t| t.key == key)
    }

    /// Adds a value or a button at the end; `false` when it is already there or not known.
    pub fn show(&mut self, key: &str) -> bool {
        if self.contains(key) || !known(key) {
            return false;
        }
        self.tiles.push(Tile::new(key));
        true
    }

    /// Takes a value away; `false` when it was not there.
    pub fn hide(&mut self, key: &str) -> bool {
        let before = self.tiles.len();
        self.tiles.retain(|t| t.key != key);
        self.tiles.len() != before
    }

    /// The buttons that can take the place of a value on this preset, each with the key of that value: both tell the
    /// same, the button also switches it. Only ever an offer to the player.
    pub fn replaceable(&self) -> Vec<(&'static str, &'static Control)> {
        controls::all()
            .filter_map(|control| Some((control.value()?, control)))
            .filter(|(value, control)| self.contains(value) && !self.contains(&control.key()))
            .collect()
    }

    /// Puts the button in the place of the value, in its size; `false` where the value is not there or the button is.
    pub fn replace(&mut self, value: &str, control: &Control) -> bool {
        let key = control.key();
        if self.contains(&key) {
            return false;
        }
        let Some(tile) = self.tiles.iter_mut().find(|tile| tile.key == value) else { return false };
        tile.key = key;
        true
    }

    /// Moves the value at `from` to `to`.
    pub fn move_tile(&mut self, from: usize, to: usize) {
        if from < self.tiles.len() && to < self.tiles.len() && from != to {
            let tile = self.tiles.remove(from);
            self.tiles.insert(to, tile);
        }
    }

    /// The values of the catalogue this preset does not show, in catalogue order.
    pub fn hidden(&self) -> Vec<&'static Entry> {
        CATALOG.iter().filter(|e| !self.contains(e.key)).collect()
    }

    /// Whether it is still as shipped.
    pub fn is_shipped(&self) -> bool {
        *self == Preset::shipped(self.kind)
    }

    fn to_value(&self) -> Value {
        Value::Object(vec![
            ("art".into(), Value::str(self.kind.saved())),
            ("name".into(), Value::str(self.name.clone())),
            ("werte".into(), Value::Array(self.tiles.iter().map(|t| Value::str(t.saved())).collect())),
            ("overlay".into(), Value::Bool(self.overlay)),
        ])
    }

    fn of(value: &Value) -> Option<Preset> {
        let kind = Kind::of(value.get("art")?.as_str()?)?;
        let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let mut tiles: Vec<Tile> = Vec::new();
        if let Some(Value::Array(values)) = value.get("werte") {
            for tile in values.iter().filter_map(Value::as_str).filter_map(Tile::of) {
                if !tiles.iter().any(|t| t.key == tile.key) {
                    tiles.push(tile);
                }
            }
        }
        let overlay = !matches!(value.get("overlay"), Some(Value::Bool(false)));
        let preset = Preset { kind, name, tiles, overlay };
        // A shipped preset the player never touched, saved with the values of an earlier version, gets the values of
        // now; one the player changed in any way stays as it is.
        let untouched = kind.earlier_values().iter().any(|earlier| {
            preset == Preset { tiles: earlier.iter().map(|k| Tile::new(k)).collect(), ..Preset::shipped(kind) }
        });
        Some(if untouched { Preset::shipped(kind) } else { preset })
    }
}

/// Every preset of the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub presets: Vec<Preset>,
    /// The shipped kinds the player removed.
    removed: Vec<Kind>,
    /// A tile whose value the game does not send is left out (saved in [`SETTING_HIDE_EMPTY`]).
    pub hide_empty: bool,
    /// Sitting down chooses the preset of the seat, getting up the one on foot (saved in [`SETTING_FOLLOW_SEAT`]).
    pub follow_seat: bool,
}

impl Default for Board {
    fn default() -> Self {
        Board::shipped()
    }
}

impl Board {
    /// The presets HoboKit ships.
    pub fn shipped() -> Board {
        Board::with(Kind::SHIPPED.into_iter().map(Preset::shipped).collect(), Vec::new())
    }

    /// These presets, with both switches on as shipped.
    fn with(presets: Vec<Preset>, removed: Vec<Kind>) -> Board {
        Board { presets, removed, hide_empty: true, follow_seat: true }
    }

    /// The presets as saved; the shipped ones where nothing usable is saved. A kind that is newer than the saved list
    /// comes at its end, once: the next list saved holds it or tells that it was removed.
    pub fn of_value(value: Option<&Value>) -> Board {
        let items: &[Value] = match value {
            Some(Value::Array(items)) => items,
            _ => &[],
        };
        let mut presets: Vec<Preset> = items.iter().filter_map(Preset::of).take(MOST).collect();
        if presets.is_empty() {
            return Board::shipped();
        }
        let mut removed: Vec<Kind> = Vec::new();
        for kind in items.iter().filter_map(|item| Kind::of(item.get(REMOVED)?.as_str()?)) {
            if kind != Kind::Own && !removed.contains(&kind) && !presets.iter().any(|p| p.kind == kind) {
                removed.push(kind);
            }
        }
        for kind in Kind::LATER {
            if presets.len() < MOST && !removed.contains(&kind) && !presets.iter().any(|p| p.kind == kind) {
                presets.push(Preset::shipped(kind));
            }
        }
        Board::with(presets, removed)
    }

    /// The presets and the two switches as saved.
    pub fn read(paths: &Paths) -> Board {
        let mut board = Board::of_value(paths.settings_value(SETTING).as_ref());
        board.hide_empty = paths.setting_bool(SETTING_HIDE_EMPTY, true);
        board.follow_seat = paths.setting_bool(SETTING_FOLLOW_SEAT, true);
        board
    }

    /// The preset to choose for a page of the seat the player took or left, or of the working mode of the ship. Where
    /// the player removed the preset made for it, the flight preset serves any seat; `None` where that one is gone too.
    pub fn preset_for_seat(&self, page: crate::streamdeck::DevicePage) -> Option<usize> {
        use crate::streamdeck::DevicePage;
        let kind = match page {
            DevicePage::Vehicle => Kind::Ground,
            DevicePage::Turret | DevicePage::Combat => Kind::Combat,
            DevicePage::Mining | DevicePage::Salvage => Kind::Mining,
            DevicePage::Flight | DevicePage::Scanning | DevicePage::Ship => Kind::Flight,
            DevicePage::OnFoot | DevicePage::Back => Kind::OnFoot,
        };
        let at = |kind: Kind| self.presets.iter().position(|preset| preset.kind == kind);
        at(kind).or_else(|| if kind == Kind::OnFoot { None } else { at(Kind::Flight) })
    }

    pub fn to_value(&self) -> Value {
        let removed = self.removed.iter().map(|k| Value::Object(vec![(REMOVED.into(), Value::str(k.saved()))]));
        Value::Array(self.presets.iter().map(Preset::to_value).chain(removed).collect())
    }

    /// Adds an own preset with this name and no values; its place, `None` at [`MOST`].
    pub fn add_own(&mut self, name: &str) -> Option<usize> {
        self.add(Preset { kind: Kind::Own, name: name.to_string(), tiles: Vec::new(), overlay: true })
    }

    /// Brings back a shipped preset that is not on the board, as it comes; its place, `None` where it stands already
    /// or at [`MOST`].
    pub fn add_shipped(&mut self, kind: Kind) -> Option<usize> {
        if kind == Kind::Own || self.presets.iter().any(|p| p.kind == kind) {
            return None;
        }
        self.add(Preset::shipped(kind))
    }

    fn add(&mut self, preset: Preset) -> Option<usize> {
        if self.presets.len() >= MOST {
            return None;
        }
        self.insert(self.presets.len(), preset);
        Some(self.presets.len() - 1)
    }

    /// Puts a preset at `index` (at the end where that is beyond it), such as one whose removal is taken back.
    pub fn insert(&mut self, index: usize, preset: Preset) {
        self.removed.retain(|kind| *kind != preset.kind);
        self.presets.insert(index.min(self.presets.len()), preset);
    }

    /// The shipped presets that are not on the board, to offer them again.
    pub fn missing(&self) -> Vec<Kind> {
        Kind::SHIPPED.into_iter().filter(|kind| !self.presets.iter().any(|p| p.kind == *kind)).collect()
    }

    /// Removes a preset, own or shipped; the last one stays.
    pub fn remove(&mut self, index: usize) -> bool {
        if self.presets.len() <= 1 || index >= self.presets.len() {
            return false;
        }
        let kind = self.presets.remove(index).kind;
        if kind != Kind::Own && !self.presets.iter().any(|p| p.kind == kind) {
            self.removed.push(kind);
        }
        true
    }

    /// Moves the preset at `from` to `to`; `false` when that changes nothing.
    pub fn move_preset(&mut self, from: usize, to: usize) -> bool {
        if from >= self.presets.len() || to >= self.presets.len() || from == to {
            return false;
        }
        let preset = self.presets.remove(from);
        self.presets.insert(to, preset);
        true
    }

    /// Puts a shipped preset back as it came.
    pub fn reset(&mut self, index: usize) -> bool {
        match self.presets.get_mut(index) {
            Some(preset) if preset.kind != Kind::Own => {
                *preset = Preset::shipped(preset.kind);
                true
            }
            _ => false,
        }
    }

    /// The preset the overlay shows while `tab` is chosen: the first one shown there where that one is not.
    pub fn overlay_choice(&self, tab: usize) -> usize {
        let shown = |at: usize| self.presets.get(at).is_some_and(|preset| preset.overlay);
        if shown(tab) { tab } else { (0..self.presets.len()).find(|at| shown(*at)).unwrap_or(0) }
    }

    /// The presets the overlay shows, with their places on the board.
    pub fn in_overlay(&self) -> Vec<(usize, &Preset)> {
        self.presets.iter().enumerate().filter(|(_, p)| p.overlay).collect()
    }
}

/// The place of a tab after the preset at `from` moved to `to`.
pub fn place_after_move(place: usize, from: usize, to: usize) -> usize {
    if place == from {
        to
    } else if from < place && place <= to {
        place - 1
    } else if to <= place && place < from {
        place + 1
    } else {
        place
    }
}

/// The place of a tab after the preset at `at` was removed: the chosen one gives way to the one before it.
pub fn place_after_removal(place: usize, at: usize) -> usize {
    if place >= at { place.saturating_sub(1) } else { place }
}

/// The place of a tab after a preset was put in at `at`.
pub fn place_after_insertion(place: usize, at: usize) -> usize {
    if place >= at { place + 1 } else { place }
}
