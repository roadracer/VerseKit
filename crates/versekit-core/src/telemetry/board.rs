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
//! buttons of the ship by their action (`"@v_lights:breit"`, see [`controls`]). A further copy of one carries its
//! number (`"tempo#2:breit"`). A tile the player labelled, pinned or hid, and a group that holds other tiles, is an
//! object in the same list: `{"wert": "tempo:breit", "titel": "…"}`, `{"wert": "+gruppe:3x2", "titel": "…",
//! "inhalt": [...]}`. A field beside `wert` is left out where it is as usual. A shipped preset the player
//! removed leaves `{"geloescht": "<art>"}` in the list, so a kind that is new in a version is told apart from one
//! that was removed: the new one is added for everybody, the removed one never comes back by itself.

use super::catalog::{self, CATALOG, Entry};
use super::consoles;
use super::controls::{self, Control, Guard};
use super::look;
use super::screen::Page;
use super::when::When;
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
    /// Four screens beside each other.
    Cockpit,
    /// The consoles: buttons and values for one job, there for the player who takes one ([`Kind::CONSOLES`]).
    ConsolePilot,
    ConsoleAvionics,
    ConsoleCombat,
    ConsoleMining,
    ConsoleSalvage,
    ConsoleGround,
    ConsoleEva,
    Own,
}

impl Kind {
    /// The kinds HoboKit ships, in the order of the tabs of a new player.
    pub const SHIPPED: [Kind; 8] = [
        Kind::General,
        Kind::Flight,
        Kind::OnFoot,
        Kind::Ground,
        Kind::Combat,
        Kind::Travel,
        Kind::Mining,
        Kind::Cockpit,
    ];
    /// The kinds that came after the first three: a list saved before them gets them once.
    const LATER: [Kind; 5] = [Kind::Ground, Kind::Combat, Kind::Travel, Kind::Mining, Kind::Cockpit];

    /// The consoles, only offered: none comes to a player by itself.
    pub const CONSOLES: [Kind; 7] = [
        Kind::ConsolePilot,
        Kind::ConsoleAvionics,
        Kind::ConsoleCombat,
        Kind::ConsoleMining,
        Kind::ConsoleSalvage,
        Kind::ConsoleGround,
        Kind::ConsoleEva,
    ];

    pub fn is_console(self) -> bool {
        Kind::CONSOLES.contains(&self)
    }

    fn saved(self) -> &'static str {
        match self {
            Kind::General => "generell",
            Kind::Flight => "flug",
            Kind::OnFoot => "zu_fuss",
            Kind::Ground => "boden",
            Kind::Combat => "kampf",
            Kind::Travel => "reise",
            Kind::Mining => "bergbau",
            Kind::Cockpit => "kabine",
            Kind::ConsolePilot => "pult_pilot",
            Kind::ConsoleAvionics => "pult_avionik",
            Kind::ConsoleCombat => "pult_kampf",
            Kind::ConsoleMining => "pult_bergbau",
            Kind::ConsoleSalvage => "pult_bergung",
            Kind::ConsoleGround => "pult_boden",
            Kind::ConsoleEva => "pult_eva",
            Kind::Own => "eigen",
        }
    }

    fn of(saved: &str) -> Option<Kind> {
        Kind::SHIPPED.into_iter().chain(Kind::CONSOLES).chain([Kind::Own]).find(|k| k.saved() == saved)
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
            Kind::Cockpit => "tm_preset_kabine",
            Kind::ConsolePilot => "tm_pult_pilot",
            Kind::ConsoleAvionics => "tm_pult_avionik",
            Kind::ConsoleCombat => "tm_pult_kampf",
            Kind::ConsoleMining => "tm_pult_bergbau",
            Kind::ConsoleSalvage => "tm_pult_bergung",
            Kind::ConsoleGround => "tm_pult_boden",
            Kind::ConsoleEva => "tm_pult_eva",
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
            // The cockpit and the consoles hold tiles of their own ([`Kind::shipped_tiles`]).
            _ => &[],
        }
    }

    /// The tiles of a shipped preset.
    fn shipped_tiles(self) -> Vec<Tile> {
        if self == Kind::Cockpit {
            let screen = |(copy, page)| Tile { copy, page, ..Tile::screen() };
            return (0..).zip(Page::ALL).map(screen).collect();
        }
        if self.is_console() {
            return consoles::tiles(self);
        }
        let tile = |key: &&str| Tile { cells: self.shipped_cells(key), ..Tile::new(key) };
        self.shipped_values().iter().map(tile).collect()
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
            _ => &[],
        }
    }
}

/// The key of a group: a frame with a title around other tiles.
pub const GROUP: &str = "+gruppe";
/// The key of a screen: a frame that turns pages of values and buttons.
pub const SCREEN: &str = "+schirm";
/// The most screens of a preset.
pub const SCREENS_MOST: usize = 4;
/// The most letters of a label of the player.
pub const LABEL_MOST: usize = 40;
/// The most tiles of a preset, those in its groups with them.
pub const TILES_MOST: usize = 300;

/// One tile of a preset: a value, which only shows, a button, which acts, or a frame around other tiles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    /// The key of the catalogue, the one of a button ([`Control::key`]), [`GROUP`] or [`SCREEN`].
    pub key: String,
    /// Which one it is of those with this key on the preset; the first is 0.
    pub copy: u16,
    /// Cells of the board across and down, each within [`CELLS`].
    pub cells: (u8, u8),
    /// The label the player gave; empty for the usual name.
    pub label: String,
    /// No label is shown.
    pub unlabelled: bool,
    /// It cannot be moved, resized or taken away by a slip.
    pub pinned: bool,
    /// The player hid it; it stays on the preset.
    pub hidden: bool,
    /// Only the title of the group shows.
    pub folded: bool,
    /// The number of the window of a frame that ever stood in one ([`crate::overlay_tabs::group_key`]), else 0. No two
    /// frames of a board have the same. Whether it stands there now is kept with the place of the window.
    pub window: u16,
    /// The page a screen is turned to.
    pub page: Page,
    /// How the player presses a button.
    pub guard: Guard,
    /// When it shows in the overlay.
    pub when: When,
    /// What it looks like.
    pub form: Form,
    /// The tiles of a group.
    pub inside: Vec<Tile>,
}

impl Tile {
    pub fn new(key: &str) -> Tile {
        Tile { key: key.to_string(), cells: SIZES[0].1, ..Tile::default() }
    }

    /// A group of these tiles, large enough for them.
    fn group(copy: u16, inside: Vec<Tile>) -> Tile {
        let mut group = Tile { copy, inside, ..Tile::new(GROUP) };
        group.fit();
        group
    }

    /// A screen turned to its first page.
    fn screen() -> Tile {
        Tile { cells: (3, 3), ..Tile::new(SCREEN) }
    }

    pub fn is_group(&self) -> bool {
        self.key == GROUP
    }

    pub fn is_screen(&self) -> bool {
        self.key == SCREEN
    }

    /// Whether it holds other tiles and does nothing itself.
    pub fn is_frame(&self) -> bool {
        self.is_group() || self.is_screen()
    }

    /// The tiles in a frame: those the player put into a group, those of the page of a screen.
    pub fn held(&self) -> &[Tile] {
        if self.is_screen() { self.page.tiles() } else { &self.inside }
    }

    /// The size that shows the tiles of a group on cells about as large as those of the board.
    pub fn fit(&mut self) {
        let cells: usize = self.inside.iter().map(|t| usize::from(t.cells.0) * usize::from(t.cells.1)).sum();
        let widest = self.inside.iter().map(|t| t.cells.0).max().unwrap_or(1);
        let most = *CELLS.end();
        let across = match cells {
            0..=2 => 2,
            3..=6 => 3,
            _ => 4,
        };
        let across = widest.max(across).min(most);
        let down = cells.div_ceil(usize::from(across)).clamp(1, usize::from(most)) as u8;
        self.cells = (across, down);
    }

    /// What names it on its preset: the key, with the number of the copy after the first.
    pub fn id(&self) -> String {
        if self.copy == 0 { self.key.clone() } else { format!("{}#{}", self.key, u32::from(self.copy) + 1) }
    }

    /// The label to write in place of the usual one: that of the player, or an empty one where none is shown.
    pub fn own_label(&self) -> Option<&str> {
        if self.unlabelled { Some("") } else { Some(self.label.trim()).filter(|label| !label.is_empty()) }
    }

    /// Its name in the language of this thread: the label of the player, else the usual one.
    pub fn title(&self) -> String {
        let own = self.label.trim();
        if own.is_empty() { self.usual_name() } else { own.to_string() }
    }

    /// The name it has without a label of the player.
    pub fn usual_name(&self) -> String {
        if let Some(entry) = self.entry() {
            entry.name()
        } else if let Some(control) = self.control() {
            control.name()
        } else {
            language::t(if self.is_screen() { "tm_schirm" } else { "tm_gruppe" })
        }
    }

    pub fn entry(&self) -> Option<&'static Entry> {
        catalog::entry(&self.key)
    }

    /// The looks it can have; only the usual one where there is no choice.
    pub fn forms(&self) -> &'static [Form] {
        let gauge = |entry: &Entry| look::has_gauge(entry) && entry.key != "kompass";
        if self.control().is_some() {
            &[Form::Usual, Form::Switch]
        } else if self.entry().is_some_and(gauge) {
            &[Form::Usual, Form::Number, Form::Bar, Form::Ring]
        } else {
            &[Form::Usual]
        }
    }

    /// The button it is; `None` for a value.
    pub fn control(&self) -> Option<&'static Control> {
        controls::of_key(&self.key)
    }

    /// The key, the copy and the size in one word.
    fn word(&self) -> String {
        let id = self.id();
        match SIZES.iter().position(|(_, cells)| *cells == self.cells) {
            Some(0) => id,
            Some(at) => format!("{id}:{}", SIZES[at].0),
            None => format!("{id}:{}x{}", self.cells.0, self.cells.1),
        }
    }

    /// One word as ever where the tile has nothing of its own, else an object.
    fn saved(&self) -> Value {
        let word = Value::str(self.word());
        let mut fields: Vec<(String, Value)> = Vec::new();
        if !self.label.trim().is_empty() {
            fields.push(("titel".into(), Value::str(self.label.trim())));
        }
        for (name, on) in
            [("ohne_titel", self.unlabelled), ("fest", self.pinned), ("versteckt", self.hidden), ("zu", self.folded)]
        {
            if on {
                fields.push((name.into(), Value::Bool(true)));
            }
        }
        if self.form != Form::Usual {
            fields.push(("form".into(), Value::str(self.form.saved())));
        }
        if self.when != When::Always {
            fields.push(("wenn".into(), Value::str(self.when.saved())));
        }
        if self.guard != Guard::Click {
            fields.push(("druck".into(), Value::str(self.guard.saved())));
        }
        if self.is_frame() && self.window > 0 {
            fields.push(("fenster".into(), Value::int(i64::from(self.window))));
        }
        if self.is_screen() {
            fields.push(("seite".into(), Value::str(self.page.saved())));
        }
        if self.is_group() {
            fields.push(("inhalt".into(), Value::Array(self.inside.iter().map(Tile::saved).collect())));
        }
        if fields.is_empty() {
            return word;
        }
        fields.insert(0, ("wert".into(), word));
        Value::Object(fields)
    }

    /// A saved tile; `None` for one this version does not know. A group holds no frames.
    fn of_value(saved: &Value, in_group: bool) -> Option<Tile> {
        if let Some(word) = saved.as_str() {
            return Tile::of(word).filter(|tile| !tile.is_frame());
        }
        let mut tile = Tile::of(saved.get("wert")?.as_str()?)?;
        if tile.is_frame() && in_group {
            return None;
        }
        let is = |name: &str| matches!(saved.get(name), Some(Value::Bool(true)));
        let label = saved.get("titel").and_then(Value::as_str).unwrap_or("").trim();
        tile.label = label.chars().filter(|c| !c.is_control()).take(LABEL_MOST).collect();
        tile.unlabelled = is("ohne_titel");
        tile.pinned = is("fest");
        tile.hidden = is("versteckt");
        tile.when = saved.get("wenn").and_then(Value::as_str).map_or(When::Always, When::of);
        tile.form = saved.get("form").and_then(Value::as_str).map_or(Form::Usual, Form::of);
        if !tile.forms().contains(&tile.form) {
            tile.form = Form::Usual;
        }
        if tile.control().is_some() {
            tile.guard = saved.get("druck").and_then(Value::as_str).map_or(Guard::Click, Guard::of);
        }
        if tile.is_frame() {
            tile.window = match saved.get("fenster") {
                Some(Value::Int(number)) => number.parse().unwrap_or(0),
                _ => 0,
            };
        }
        if tile.is_screen() {
            tile.page = saved.get("seite").and_then(Value::as_str).map(Page::of).unwrap_or_default();
        }
        if tile.is_group() {
            tile.folded = is("zu");
            if let Some(Value::Array(inside)) = saved.get("inhalt") {
                tile.inside = inside.iter().filter_map(|tile| Tile::of_value(tile, true)).collect();
            }
        }
        Some(tile)
    }

    fn of(saved: &str) -> Option<Tile> {
        let (id, size) = saved.split_once(':').unwrap_or((saved, SIZES[0].0));
        let (key, copy) = match id.split_once('#') {
            Some((key, number)) => (key, number.parse::<u16>().ok().filter(|n| *n >= 2)? - 1),
            None => (id, 0),
        };
        if !known(key) && key != GROUP && key != SCREEN {
            return None;
        }
        let named = SIZES.iter().find(|(name, _)| *name == size).map(|(_, cells)| *cells);
        let counted = size.split_once('x').and_then(|(across, down)| {
            let cell = |n: &str| n.parse::<u8>().ok().filter(|n| CELLS.contains(n));
            Some((cell(across)?, cell(down)?))
        });
        Some(Tile { copy, cells: named.or(counted).unwrap_or(SIZES[0].1), ..Tile::new(key) })
    }
}

/// Whether a tile can stand for `key`: a value of the catalogue or a button.
fn known(key: &str) -> bool {
    catalog::entry(key).is_some() || controls::of_key(key).is_some()
}

/// The look of a tile. It changes neither its place nor its size nor its label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// As the room allows; a button for a control.
    #[default]
    Usual,
    Number,
    Bar,
    Ring,
    /// A control as a switch.
    Switch,
}

impl Form {
    pub fn saved(self) -> &'static str {
        match self {
            Form::Usual => "",
            Form::Number => "zahl",
            Form::Bar => "balken",
            Form::Ring => "ring",
            Form::Switch => "schalter",
        }
    }

    pub fn of(word: &str) -> Form {
        [Form::Number, Form::Bar, Form::Ring, Form::Switch]
            .into_iter()
            .find(|form| form.saved() == word)
            .unwrap_or_default()
    }

    /// The text key of its name on a control or on a value.
    pub fn text_key(self, control: bool) -> &'static str {
        match self {
            Form::Usual if control => "tm_form_knopf",
            Form::Usual => "tm_form_auto",
            Form::Number => "tm_form_zahl",
            Form::Bar => "tm_form_balken",
            Form::Ring => "tm_form_ring",
            Form::Switch => "tm_form_schalter",
        }
    }
}

/// What several tiles are made alike in ([`Preset::make_alike`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alike {
    Width,
    Height,
    /// They stand side by side.
    Together,
}

/// Where the preset at `place` of `before` stands in `after`; the nearest place where it is gone.
pub fn place_kept(before: &[Preset], after: &[Preset], place: usize) -> usize {
    let same = before.get(place).and_then(|preset| {
        // Unchanged in its place it is that one, although another looks the same.
        if after.get(place) == Some(preset) { Some(place) } else { after.iter().position(|other| other == preset) }
    });
    same.unwrap_or(place).min(after.len().saturating_sub(1))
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
        Preset { kind, name: String::new(), tiles: kind.shipped_tiles(), overlay: kind != Kind::Own }
    }

    /// The name shown on the tab.
    pub fn title(&self) -> String {
        if self.name.trim().is_empty() { language::t(self.kind.text_key()) } else { self.name.clone() }
    }

    /// Every tile, those in a group after their group.
    pub fn all_tiles(&self) -> impl Iterator<Item = &Tile> {
        self.tiles.iter().flat_map(|tile| std::iter::once(tile).chain(tile.inside.iter()))
    }

    /// The tiles that show, without the frames: neither hidden nor in a group that is.
    pub fn shown_tiles(&self) -> impl Iterator<Item = &Tile> {
        let open = self.tiles.iter().filter(|tile| !tile.hidden);
        open.flat_map(|tile| std::iter::once(tile).chain(tile.held())).filter(|tile| !tile.hidden && !tile.is_frame())
    }

    /// Whether a value or a button with this key stands on the preset, in a group or not.
    pub fn contains(&self, key: &str) -> bool {
        self.all_tiles().any(|t| t.key == key)
    }

    /// The tile called `id` ([`Tile::id`]).
    pub fn tile(&self, id: &str) -> Option<&Tile> {
        self.all_tiles().find(|tile| tile.id() == id)
    }

    pub fn tile_mut(&mut self, id: &str) -> Option<&mut Tile> {
        let (group, at) = self.place(id)?;
        match group {
            None => self.tiles.get_mut(at),
            Some(group) => self.tiles.get_mut(group)?.inside.get_mut(at),
        }
    }

    /// Where a tile stands: the place of its group, where it is in one, and its place there.
    fn place(&self, id: &str) -> Option<(Option<usize>, usize)> {
        if let Some(at) = self.tiles.iter().position(|tile| tile.id() == id) {
            return Some((None, at));
        }
        self.tiles
            .iter()
            .enumerate()
            .find_map(|(group, tile)| Some((Some(group), tile.inside.iter().position(|tile| tile.id() == id)?)))
    }

    /// The group a tile stands in.
    pub fn group_of(&self, id: &str) -> Option<&Tile> {
        self.tiles.get(self.place(id)?.0?)
    }

    /// The first copy of `key` that is free.
    fn free_copy(&self, key: &str) -> u16 {
        (0..u16::MAX).find(|copy| !self.all_tiles().any(|t| t.key == key && t.copy == *copy)).unwrap_or(u16::MAX)
    }

    /// Whether the preset takes `more` tiles.
    fn has_room(&self, more: usize) -> bool {
        self.all_tiles().count() + more <= TILES_MOST
    }

    fn take(&mut self, id: &str) -> Option<Tile> {
        let (group, at) = self.place(id)?;
        let list = match group {
            None => &mut self.tiles,
            Some(group) => &mut self.tiles.get_mut(group)?.inside,
        };
        Some(list.remove(at))
    }

    /// Adds an empty group at the end; its id, `None` where the preset is full.
    pub fn add_group(&mut self) -> Option<String> {
        if !self.has_room(1) {
            return None;
        }
        let group = Tile::group(self.free_copy(GROUP), Vec::new());
        let id = group.id();
        self.tiles.push(group);
        Some(id)
    }

    /// Whether another screen has room.
    pub fn takes_screen(&self) -> bool {
        self.tiles.iter().filter(|tile| tile.is_screen()).count() < SCREENS_MOST && self.has_room(1)
    }

    /// Adds a screen at the end; its id, `None` where there are [`SCREENS_MOST`].
    pub fn add_screen(&mut self) -> Option<String> {
        if !self.takes_screen() {
            return None;
        }
        // The first page no screen shows yet.
        let shown = |page: &Page| self.tiles.iter().any(|tile| tile.is_screen() && tile.page == *page);
        let page = Page::ALL.into_iter().find(|page| !shown(page)).unwrap_or_default();
        let screen = Tile { copy: self.free_copy(SCREEN), page, ..Tile::screen() };
        let id = screen.id();
        self.tiles.push(screen);
        Some(id)
    }

    /// Puts a tile into the group `into`, or into a new one in its place; the id of the group. A frame goes into none.
    pub fn put_in_group(&mut self, id: &str, into: Option<&str>) -> Option<String> {
        let (from, at) = self.place(id)?;
        if self.tile(id)?.is_frame() {
            return None;
        }
        let Some(into) = into else {
            if !self.has_room(1) {
                return None;
            }
            let copy = self.free_copy(GROUP);
            let group = Tile::group(copy, vec![self.take(id)?]);
            let new = group.id();
            // In its own place, or right after the group it left.
            self.tiles.insert(from.map_or(at, |group| group + 1), group);
            return Some(new);
        };
        let to = self.tiles.iter().position(|tile| tile.is_group() && tile.id() == into)?;
        if from == Some(to) {
            return None;
        }
        let tile = self.take(id)?;
        // Taking one before it away moved the group.
        let to = if from.is_none() && at < to { to - 1 } else { to };
        let group = self.tiles.get_mut(to)?;
        let fitted = {
            let mut fitted = group.clone();
            fitted.fit();
            fitted.cells == group.cells
        };
        group.inside.push(tile);
        // A size the player chose stays.
        if fitted {
            group.fit();
        }
        Some(into.to_string())
    }

    /// Takes a tile out of its group, right after it; `false` where it is in none.
    pub fn take_out(&mut self, id: &str) -> bool {
        let Some((Some(group), _)) = self.place(id) else { return false };
        let Some(tile) = self.take(id) else { return false };
        self.tiles.insert(group + 1, tile);
        true
    }

    /// Takes a group apart: its tiles stand in its place, in their order.
    pub fn ungroup(&mut self, id: &str) -> bool {
        let Some(at) = self.tiles.iter().position(|tile| tile.is_group() && tile.id() == id) else { return false };
        let group = self.tiles.remove(at);
        self.tiles.splice(at..at, group.inside);
        true
    }

    /// A copy of a tile right after it, a group with all it holds; the id of the copy.
    pub fn duplicate(&mut self, id: &str) -> Option<String> {
        let (group, at) = self.place(id)?;
        let copy = self.numbered(self.tile(id)?.clone())?;
        let new = copy.id();
        match group {
            None => self.tiles.insert(at + 1, copy),
            Some(group) => self.tiles.get_mut(group)?.inside.insert(at + 1, copy),
        }
        Some(new)
    }

    /// The tile and all it holds as copies that are free on this preset; `None` where it has no room for them.
    fn numbered(&self, mut tile: Tile) -> Option<Tile> {
        if !self.has_room(1 + tile.inside.len()) || tile.is_screen() && !self.takes_screen() {
            return None;
        }
        let mut taken: std::collections::HashSet<String> = self.all_tiles().map(Tile::id).collect();
        tile.copy = self.free_copy(&tile.key);
        // A copy has a window of its own once the player gives it one.
        tile.window = 0;
        taken.insert(tile.id());
        for inner in &mut tile.inside {
            inner.copy = 0;
            while !taken.insert(inner.id()) {
                inner.copy += 1;
            }
        }
        Some(tile)
    }

    /// Makes the tiles `ids` like the first of them, or puts them side by side after it. Tiles of another group than
    /// the first stay where they are; a pinned one stays as it is.
    pub fn make_alike(&mut self, ids: &[String], what: Alike) {
        let Some((first, rest)) = ids.split_first() else { return };
        let Some(cells) = self.tile(first).map(|tile| tile.cells) else { return };
        let mut beside = 0;
        for id in rest {
            if self.tile(id).is_none_or(|tile| tile.pinned) {
                continue;
            }
            match what {
                Alike::Width | Alike::Height => {
                    if let Some(tile) = self.tile_mut(id) {
                        tile.cells =
                            if what == Alike::Width { (cells.0, tile.cells.1) } else { (tile.cells.0, cells.1) };
                    }
                }
                Alike::Together => {
                    let (Some((home, _)), Some((group, _))) = (self.place(first), self.place(id)) else { continue };
                    if home != group {
                        continue;
                    }
                    let Some(tile) = self.take(id) else { continue };
                    let Some((group, place)) = self.place(first) else { continue };
                    let list = match group.and_then(|group| self.tiles.get_mut(group)) {
                        Some(group) => &mut group.inside,
                        None => &mut self.tiles,
                    };
                    beside += 1;
                    list.insert((place + beside).min(list.len()), tile);
                }
            }
        }
    }

    /// Adds a value or a button at the end; `false` when it is already there or not known.
    pub fn show(&mut self, key: &str) -> bool {
        if self.contains(key) || !known(key) || !self.has_room(1) {
            return false;
        }
        let guard = controls::of_key(key).map(Control::guard).unwrap_or_default();
        self.tiles.push(Tile { guard, ..Tile::new(key) });
        true
    }

    /// Takes a tile away, a group with all it holds; `false` when it was not there.
    pub fn hide(&mut self, id: &str) -> bool {
        self.take(id).is_some()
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
        let Some(id) = self.all_tiles().find(|tile| tile.key == value).map(Tile::id) else { return false };
        let Some(tile) = self.tile_mut(&id) else { return false };
        (tile.key, tile.copy, tile.guard) = (key, 0, control.guard());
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

    /// The same tiles as an own preset with the name it shows, whatever kind it was.
    pub fn as_own(&self) -> Preset {
        Preset { kind: Kind::Own, name: self.title(), ..self.clone() }
    }

    pub(super) fn to_value(&self) -> Value {
        Value::Object(vec![
            ("art".into(), Value::str(self.kind.saved())),
            ("name".into(), Value::str(self.name.clone())),
            ("werte".into(), Value::Array(self.tiles.iter().map(Tile::saved).collect())),
            ("overlay".into(), Value::Bool(self.overlay)),
        ])
    }

    pub(super) fn of(value: &Value) -> Option<Preset> {
        let kind = Kind::of(value.get("art")?.as_str()?)?;
        let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let mut tiles: Vec<Tile> = Vec::new();
        if let Some(Value::Array(values)) = value.get("werte") {
            // Each id stands once, in the groups too: the first one stays.
            let mut seen = std::collections::HashSet::new();
            let mut screens = 0;
            for mut tile in values.iter().filter_map(|value| Tile::of_value(value, false)) {
                if seen.len() >= TILES_MOST || !seen.insert(tile.id()) {
                    continue;
                }
                screens += usize::from(tile.is_screen());
                if tile.is_screen() && screens > SCREENS_MOST {
                    continue;
                }
                tile.inside.retain(|inner| seen.len() < TILES_MOST && seen.insert(inner.id()));
                tiles.push(tile);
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
        // Two groups never share a window.
        let mut windows = std::collections::HashSet::new();
        for tile in presets.iter_mut().flat_map(|preset| &mut preset.tiles) {
            if tile.window > 0 && !windows.insert(tile.window) {
                tile.window = 0;
            }
        }
        Board::with(presets, removed)
    }

    /// Moves the tiles `ids` of the preset at `from` to the end of the one at `to`, or copies them (`keep`), each group
    /// with all it holds; the ids they have there. One without room there stays.
    pub fn send(&mut self, from: usize, ids: &[String], to: usize, keep: bool) -> Vec<String> {
        let mut new = Vec::new();
        if from == to || to >= self.presets.len() {
            return new;
        }
        for id in ids {
            let Some(tile) = self.presets.get(from).and_then(|preset| preset.tile(id)).cloned() else { continue };
            let window = tile.window;
            let Some(mut copy) = self.presets[to].numbered(tile) else { continue };
            if !keep {
                copy.window = window;
                self.presets[from].hide(id);
            }
            new.push(copy.id());
            self.presets[to].tiles.push(copy);
        }
        new
    }

    /// Takes over other presets of the same player, as a step back has them; a shipped one gone with it is removed.
    pub fn replace(&mut self, presets: Vec<Preset>) {
        let before = std::mem::replace(&mut self.presets, presets);
        for kind in before.into_iter().map(|preset| preset.kind).filter(|kind| *kind != Kind::Own) {
            if !self.removed.contains(&kind) && !self.presets.iter().any(|preset| preset.kind == kind) {
                self.removed.push(kind);
            }
        }
        let presets = &self.presets;
        self.removed.retain(|kind| !presets.iter().any(|preset| preset.kind == *kind));
    }

    /// The first number no group has for its window.
    pub fn free_window(&self) -> u16 {
        let taken: std::collections::HashSet<u16> =
            self.presets.iter().flat_map(|preset| &preset.tiles).map(|tile| tile.window).collect();
        (1..u16::MAX).find(|number| !taken.contains(number)).unwrap_or(u16::MAX)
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

    /// Adds a preset out of a file as another own one, under a name that no preset has yet; `None` at [`MOST`].
    pub fn add_found(&mut self, preset: Preset) -> Option<usize> {
        let name = preset.title();
        let taken = |name: &str| self.presets.iter().any(|preset| preset.title() == name);
        let free = (2..).map(|n| format!("{name} {n}")).find(|name| !taken(name));
        let name = if taken(&name) { free? } else { name };
        self.add(Preset { name, ..preset.as_own() })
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

    /// The consoles that are not on the board, to offer them.
    pub fn consoles(&self) -> Vec<Kind> {
        Kind::CONSOLES.into_iter().filter(|kind| !self.presets.iter().any(|p| p.kind == *kind)).collect()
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

/// The page of every screen: the place of its preset, its id, the page.
pub type Pages = Vec<(usize, String, Page)>;

impl Board {
    /// What every screen is turned to.
    pub fn pages(&self) -> Pages {
        let screens = self.presets.iter().enumerate().flat_map(|(at, preset)| {
            preset.tiles.iter().filter(|tile| tile.is_screen()).map(move |tile| (at, tile.id(), tile.page))
        });
        screens.collect()
    }

    /// The pages as saved now: the overlay turns them too. `None` where no presets are saved.
    pub fn pages_saved(paths: &Paths) -> Option<Pages> {
        paths.settings_value(SETTING).map(|value| Board::of_value(Some(&value)).pages())
    }

    /// The presets as saved with one screen turned, to save them again: whatever else changed in the file stays. Where
    /// none are saved, those of this board. `None` where that screen is not there any more.
    pub fn with_page(&self, paths: &Paths, preset: usize, id: &str, page: Page) -> Option<Value> {
        let mut board = match paths.settings_value(SETTING) {
            Some(value) => Board::of_value(Some(&value)),
            None => self.clone(),
        };
        turn(&mut board.presets, preset, id, page).then(|| board.to_value())
    }
}

/// Turns the screen `id` of the preset at `preset` to `page`; `false` where it is not there.
pub fn turn(presets: &mut [Preset], preset: usize, id: &str, page: Page) -> bool {
    let tile = presets.get_mut(preset).and_then(|preset| preset.tile_mut(id)).filter(|tile| tile.is_screen());
    tile.map(|tile| tile.page = page).is_some()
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
