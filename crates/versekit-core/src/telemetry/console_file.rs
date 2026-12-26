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

//! A preset as a file, to give it to another player: `{"hobokit": "pult", "fassung": 1, "preset": {…}}` with the
//! preset as the settings keep it. The file holds no keys, no places on the screen and nothing about the player. One
//! that is read only ever becomes another own preset: nothing of the player gives way to it.

use std::io::Read as _;

use super::board::{LABEL_MOST, Preset};
use super::controls::{Control, Guard};
use crate::jsonio::{self, Value};

/// The ending of such a file.
pub const ENDING: &str = "hobokit.json";
/// What the field `hobokit` says.
const WHAT: &str = "pult";
/// The version of the form.
const VERSION: i64 = 1;
/// The largest file that is read, in bytes.
const MOST: usize = 512 * 1024;

/// Why a file is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It cannot be opened.
    Closed,
    TooLarge,
    /// It is damaged, or no text at all.
    Damaged,
    /// Another file, not a preset of HoboKit.
    Other,
    /// Written by a later version.
    Later,
    /// It holds nothing this version knows.
    Empty,
}

impl Refused {
    pub const ALL: [Refused; 6] =
        [Refused::Closed, Refused::TooLarge, Refused::Damaged, Refused::Other, Refused::Later, Refused::Empty];

    pub fn text_key(self) -> &'static str {
        match self {
            Refused::Closed => "tm_datei_zu",
            Refused::TooLarge => "tm_datei_gross",
            Refused::Damaged => "tm_datei_kaputt",
            Refused::Other => "tm_datei_andere",
            Refused::Later => "tm_datei_spaeter",
            Refused::Empty => "tm_datei_leer",
        }
    }
}

/// What a file holds, to look at before it is added.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// As an own preset with the name it had.
    pub preset: Preset,
    /// So many tiles of it this version does not know; they are left out.
    pub unknown: usize,
}

/// The preset as the text of a file.
pub fn text(preset: &Preset) -> String {
    let mut own = preset.as_own();
    // Where the windows stood is of no use on another screen.
    own.tiles.iter_mut().for_each(|tile| tile.window = 0);
    let file = Value::Object(vec![
        ("hobokit".into(), Value::str(WHAT)),
        ("fassung".into(), Value::int(VERSION)),
        ("preset".into(), own.to_value()),
    ]);
    jsonio::dumps(&file, Some(2), false)
}

pub fn write(preset: &Preset, path: &str) -> std::io::Result<()> {
    jsonio::write_text_atomic(path, &text(preset), jsonio::Newline::Keep)
}

pub fn read(path: &str) -> Result<Found, Refused> {
    let file = std::fs::File::open(path).map_err(|_| Refused::Closed)?;
    let mut bytes = Vec::new();
    // One more than allowed tells a file that is too large without reading all of it.
    file.take(MOST as u64 + 1).read_to_end(&mut bytes).map_err(|_| Refused::Closed)?;
    if bytes.len() > MOST {
        return Err(Refused::TooLarge);
    }
    let text = String::from_utf8(bytes).map_err(|_| Refused::Damaged)?;
    of_text(text.trim_start_matches('\u{feff}'))
}

pub fn of_text(text: &str) -> Result<Found, Refused> {
    let file = jsonio::loads(text).map_err(|_| Refused::Damaged)?;
    if file.get("hobokit").and_then(Value::as_str) != Some(WHAT) {
        return Err(Refused::Other);
    }
    match file.get("fassung") {
        Some(Value::Int(version)) if version.parse::<i64>().is_ok_and(|version| version <= VERSION) => {}
        Some(Value::Int(_)) => return Err(Refused::Later),
        _ => return Err(Refused::Damaged),
    }
    let saved = file.get("preset").ok_or(Refused::Damaged)?;
    let mut preset = Preset::of(saved).ok_or(Refused::Damaged)?.as_own();
    preset.name = preset.name.chars().filter(|c| !c.is_control()).take(LABEL_MOST).collect();
    preset.overlay = true;
    for tile in preset.tiles.iter_mut().flat_map(|tile| std::iter::once(&mut tile.window)) {
        *tile = 0;
    }
    let ids: Vec<String> = preset.all_tiles().map(super::board::Tile::id).collect();
    for id in &ids {
        // What is guarded here as it ships stays guarded, whatever the file says.
        if let Some(tile) = preset.tile_mut(id)
            && tile.guard == Guard::Click
            && let Some(guard) = tile.control().map(Control::guard)
        {
            tile.guard = guard;
        }
    }
    if ids.is_empty() {
        return Err(Refused::Empty);
    }
    Ok(Found { unknown: count(saved.get("werte")).saturating_sub(ids.len()), preset })
}

/// The tiles a saved list names, those in groups with them.
fn count(list: Option<&Value>) -> usize {
    let Some(Value::Array(list)) = list else { return 0 };
    list.iter().map(|tile| 1 + count(tile.get("inhalt"))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::board::{Board, Kind};

    fn console() -> Preset {
        let mut preset = Preset::shipped(Kind::ConsolePilot);
        let group = preset.put_in_group("@v_lights", None).expect("a group");
        preset.put_in_group("tempo", Some(&group));
        let tile = preset.tile_mut(&group).expect("the group");
        (tile.label, tile.window) = ("Мой".into(), 5);
        preset.add_screen();
        preset
    }

    #[test]
    fn a_preset_goes_through_a_file_and_only_ever_adds_an_own_one() {
        let preset = console();
        let written = text(&preset);
        let found = of_text(&written).expect("a preset");
        assert_eq!((found.unknown, found.preset.kind), (0, Kind::Own));
        assert_eq!(found.preset.name, preset.title());
        let mut same = preset.clone();
        same.tiles.iter_mut().for_each(|tile| tile.window = 0);
        assert_eq!(found.preset.tiles, same.tiles);
        // Nothing of the player changes, also where he has the same one.
        let mut board = Board::shipped();
        let before = board.presets.clone();
        let at = board.add_found(found.preset.clone()).expect("room");
        assert_eq!((at, &board.presets[..at]), (before.len(), &before[..]));
        let again = board.add_found(found.preset).expect("room");
        assert_ne!(board.presets[at].title(), board.presets[again].title());
        while board.add_own("x").is_some() {}
        assert_eq!(board.add_found(preset), None);
    }

    #[test]
    fn a_strange_file_is_refused_with_its_reason() {
        let good = text(&console());
        let refused = |text: &str| of_text(text).expect_err("refused");
        assert_eq!(refused(""), Refused::Damaged);
        assert_eq!(refused(&good[..good.len() / 2]), Refused::Damaged);
        assert_eq!(refused("[1, 2]"), Refused::Other);
        assert_eq!(refused(r#"{"telemetrie_presets": []}"#), Refused::Other);
        assert_eq!(refused(&good.replace("\"fassung\": 1", "\"fassung\": 2")), Refused::Later);
        assert_eq!(refused(&good.replace("\"fassung\": 1", "\"fassung\": \"x\"")), Refused::Damaged);
        assert_eq!(refused(r#"{"hobokit": "pult", "fassung": 1}"#), Refused::Damaged);
        let empty = r#"{"hobokit": "pult", "fassung": 1, "preset": {"art": "eigen", "name": "", "werte": ["neu"]}}"#;
        assert_eq!(refused(empty), Refused::Empty);
        assert_eq!(refused(&"[".repeat(100_000)), Refused::Damaged);

        // What is not known is counted, and a guard the file took away comes back.
        let odd = r#"{"hobokit": "pult", "fassung": 1, "preset": {"art": "eigen", "name": "A\u0007B",
            "werte": ["neu", "@v_power_toggle", {"wert": "+gruppe", "fenster": 3, "inhalt": ["auch_neu", "tempo"]}]}}"#;
        let found = of_text(odd).expect("a preset");
        assert_eq!((found.unknown, found.preset.name.as_str()), (2, "AB"));
        assert_eq!(found.preset.tiles[0].guard, Guard::Hold);
        assert_eq!(found.preset.tiles[1].window, 0);

        let folder = crate::testdir::Dir::new("pult");
        let path = folder.path().join("a.hobokit.json").to_string_lossy().into_owned();
        assert_eq!(read(&path), Err(Refused::Closed));
        write(&console(), &path).expect("written");
        assert!(read(&path).is_ok());
        std::fs::write(&path, vec![b' '; MOST + 1]).expect("written");
        assert_eq!(read(&path), Err(Refused::TooLarge));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).expect("written");
        assert_eq!(read(&path), Err(Refused::Damaged));
    }
}
