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

//! What the player wears and carries, from the lines of the Game.log, and the models that show it.
//!
//! The log names every item that comes to a port of the player: `<AttachmentReceived> Player[…] Attachment[id, class,
//! number] Status[…] Port[…]`. After a new body (`Body_ItemPort`) it names all of them anew. It says nothing when a
//! piece is taken off and put away: such a piece stays until the next body.
//!
//! Which model belongs to a class and where the backpack, the weapons and the helmet at the belt hang is told by
//! `kit.json` beside the models (`tools/holo/kit.py`).

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use crate::holo::{self, Model};

const MARK: &str = "<AttachmentReceived>";
const BODY_PORT: &str = "Body_ItemPort";
/// What the game puts into a port for a moment until the real thing is there.
const STAND_IN: &str = "Default";

static LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<AttachmentReceived> Player\[[^\]]*\] Attachment\[[^,\]]*, ([^,\]]*), (\d+)\].*?Port\[([^\]]*)\]")
        .expect("a fixed expression")
});

/// A place on the figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Suit,
    Torso,
    Arms,
    Legs,
    Helmet,
    /// The helmet hanging at the belt.
    Hook,
    Backpack,
    /// The two weapons on the back and the one at the thigh.
    BackRight,
    BackLeft,
    Side,
}

const SLOTS: usize = 10;

/// Party armor v1 wire order. No weapons, item numbers or belt hook.
pub const ARMOR: [Slot; 6] = [Slot::Suit, Slot::Torso, Slot::Arms, Slot::Legs, Slot::Helmet, Slot::Backpack];

pub fn armor_class(class: &str) -> bool {
    (1..=96).contains(&class.len()) && class.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

impl Slot {
    fn of(port: &str) -> Option<Slot> {
        Some(match port {
            "Armor_Undersuit" => Slot::Suit,
            "Armor_Torso" => Slot::Torso,
            "Armor_Arms" => Slot::Arms,
            "Armor_Legs" => Slot::Legs,
            "Armor_Helmet" => Slot::Helmet,
            "helmethook_attach" => Slot::Hook,
            "backpack" => Slot::Backpack,
            "wep_stocked_2" => Slot::BackRight,
            "wep_stocked_3" => Slot::BackLeft,
            "wep_sidearm" => Slot::Side,
            _ => return None,
        })
    }

    const fn weapon(self) -> bool {
        matches!(self, Slot::BackRight | Slot::BackLeft | Slot::Side)
    }
}

/// The class and the number of the item in each slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outfit([Option<(String, String)>; SLOTS]);

impl Outfit {
    /// An outfit of these classes, for samples.
    pub fn of(classes: &[(Slot, &str)]) -> Outfit {
        let mut outfit = Outfit::default();
        for (slot, class) in classes {
            outfit.0[*slot as usize] = Some((class.to_ascii_lowercase(), String::new()));
        }
        outfit
    }

    pub fn class(&self, slot: Slot) -> Option<&str> {
        self.0[slot as usize].as_ref().map(|(class, _)| class.as_str())
    }

    /// A snapshot replaces all six slots, including those just emptied.
    pub fn party_armor(&self) -> [Option<&str>; 6] {
        ARMOR.map(|slot| self.class(slot).filter(|class| armor_class(class)))
    }

    /// Does the log tell of nothing worn?
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn clear(&mut self) {
        *self = Outfit::default();
    }

    /// Takes a line of the Game.log.
    pub fn take_line(&mut self, line: &str) {
        if !line.contains(MARK) {
            return;
        }
        let Some(found) = LINE.captures(line) else { return };
        let (class, number, port) = (&found[1], &found[2], &found[3]);
        if port == BODY_PORT {
            self.clear();
            return;
        }
        if class == STAND_IN {
            return;
        }
        let to = Slot::of(port);
        for (at, held) in self.0.iter_mut().enumerate() {
            // A weapon drawn keeps its place on the figure, everything else is where it went last.
            let weapon = [Slot::BackRight, Slot::BackLeft, Slot::Side].iter().any(|slot| *slot as usize == at);
            if held.as_ref().is_some_and(|(_, known)| known == number) && (!weapon || to.is_some_and(Slot::weapon)) {
                *held = None;
            }
        }
        if let Some(slot) = to {
            self.0[slot as usize] = Some((class.to_ascii_lowercase(), number.to_string()));
        }
    }

    /// Takes every line of a Game.log.
    pub fn take_log(&mut self, log: &Path) {
        let Ok(file) = File::open(log) else { return };
        let mut lines = BufReader::with_capacity(1 << 20, file);
        let mut line = Vec::new();
        while lines.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
            self.take_line(&String::from_utf8_lossy(&line));
            line.clear();
        }
    }
}

/// A place and a turn: x, y, z in metres, then a quaternion x, y, z, w.
type Pose = [f32; 7];

/// Where the weapons hang on something, by the slot.
#[derive(Clone, Debug, Default, Deserialize)]
struct Hangers<T> {
    #[serde(rename = "2")]
    back_right: Option<T>,
    #[serde(rename = "3")]
    back_left: Option<T>,
    side: Option<T>,
}

impl<T: Copy> Hangers<T> {
    const fn at(&self, slot: Slot) -> Option<T> {
        match slot {
            Slot::BackRight => self.back_right,
            Slot::BackLeft => self.back_left,
            Slot::Side => self.side,
            _ => None,
        }
    }
}

/// `kit.json`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Kit {
    /// By the class in small letters: the kind and the model.
    worn: HashMap<String, (String, String)>,
    backpack_at: HashMap<String, Pose>,
    gear_at: HashMap<String, Hangers<Pose>>,
    hook_at: HashMap<String, Pose>,
    on_backpack: HashMap<String, Hangers<[f32; 16]>>,
    right: HashMap<String, [f32; 16]>,
    /// The model of a ship or a ground vehicle, by its class in small letters.
    #[serde(default)]
    ships: HashMap<String, String>,
}

/// A model of the figure; what hangs on it has a place of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub model: String,
    pub place: Option<[f32; 16]>,
}

/// The suit below armour alone, the suit whose places serve where a suit has none, and the head without a helmet.
const BASE: &str = "m_clothing_undersuit_01";
const PLACES: [&str; 2] = ["m_kap_combat_light_core_02_01", "m_qrt_mantis_undersuit_01"];
const HEAD: &str = "body_head";
/// The middle of a worn helmet, and how it hangs from the hook at the belt.
const HELMET: [f32; 3] = [0.0, 1.70, -0.02];
const HANGING: Pose = [-0.14, -0.01, 0.07, 0.0, 0.0, 0.0, 0.0];

/// `a * b` of matrices in columns.
fn times(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    std::array::from_fn(|at| (0..4).map(|k| a[k * 4 + at % 4] * b[at / 4 * 4 + k]).sum())
}

fn matrix([tx, ty, tz, x, y, z, w]: Pose) -> [f32; 16] {
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        0.0,
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        0.0,
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
        0.0,
        tx,
        ty,
        tz,
        1.0,
    ]
}

fn kind_of(slot: Slot) -> &'static str {
    match slot {
        Slot::Suit => "suit",
        Slot::Torso => "torso",
        Slot::Arms => "arms",
        Slot::Legs => "legs",
        Slot::Helmet | Slot::Hook => "helmet",
        Slot::Backpack => "backpack",
        Slot::BackRight | Slot::BackLeft | Slot::Side => "weapon",
    }
}

impl Kit {
    /// The table beside the models.
    pub fn load() -> Option<Kit> {
        holo::folders()
            .iter()
            .find_map(|folder| serde_json::from_slice(&std::fs::read(folder.join("kit.json")).ok()?).ok())
    }

    /// The model of `class`. A class newer than the table gets the model of the one of its kind that is called most
    /// alike, at least with the same maker and one more word.
    fn model(&self, slot: Slot, class: &str) -> Option<&str> {
        if let Some((_, model)) = self.worn.get(class) {
            return Some(model);
        }
        let alike = |known: &str| known.split('_').zip(class.split('_')).take_while(|(a, b)| a == b).count();
        self.worn
            .iter()
            .filter(|(_, (kind, _))| kind == kind_of(slot))
            .map(|(known, (_, model))| (alike(known), std::cmp::Reverse(known), model))
            .filter(|(same, ..)| *same >= 2)
            .max()
            .map(|(.., model)| model.as_str())
    }

    /// Never substitute a similar class or an item from another slot for a party member.
    pub fn fleet_outfit(&self, reported: &Outfit) -> Outfit {
        let mut worn = Outfit::default();
        for slot in ARMOR {
            if let Some(class) = reported.class(slot)
                && self.worn.get(class).is_some_and(|(kind, _)| kind == kind_of(slot))
            {
                worn.0[slot as usize] = Some((class.to_owned(), String::new()));
            }
        }
        worn
    }

    /// Exact class or unique model name without the manufacturer's prefix.
    pub fn fleet_ship(&self, name: &str) -> Option<&str> {
        let name = name.trim().replace(' ', "_").to_ascii_lowercase();
        if let Some(model) = self.ships.get(&name) {
            return Some(model);
        }
        let mut matches =
            self.ships.iter().filter(|(class, _)| class.split_once('_').is_some_and(|(_, model)| model == name));
        let (_, model) = matches.next()?;
        matches.next().is_none().then_some(model.as_str())
    }

    /// The model of the ship or ground vehicle `class`. One newer than the table gets the model of the one called most
    /// alike, at least with the same maker and series.
    pub fn ship(&self, class: &str) -> Option<&str> {
        let class = class.to_ascii_lowercase();
        if let Some(model) = self.ships.get(&class) {
            return Some(model);
        }
        let alike = |known: &str| known.split('_').zip(class.split('_')).take_while(|(a, b)| a == b).count();
        self.ships
            .iter()
            .map(|(known, model)| (alike(known), std::cmp::Reverse((known.len(), known)), model))
            .filter(|(same, ..)| *same >= 2)
            .max()
            .map(|(.., model)| model.as_str())
    }

    /// The models of `outfit`: first what covers the body, then what hangs on it.
    pub fn shown(&self, outfit: &Outfit) -> Vec<Shown> {
        let model = |slot| outfit.class(slot).and_then(|class| self.model(slot, class));
        let suit = model(Slot::Suit).unwrap_or(BASE);
        let (core, legs) = (model(Slot::Torso), model(Slot::Legs));
        let mut shown: Vec<Shown> = [Some(suit), core, model(Slot::Arms), legs]
            .into_iter()
            .flatten()
            .chain([model(Slot::Helmet).unwrap_or(HEAD)])
            .map(|model| Shown { model: model.to_string(), place: None })
            .collect();
        let bearers: Vec<&str> = core.into_iter().chain([suit]).chain(PLACES).collect();
        let pack = model(Slot::Backpack).and_then(|model| {
            let pose = bearers.iter().find_map(|bearer| self.backpack_at.get(*bearer))?;
            Some((model, matrix(*pose)))
        });
        if let Some((model, place)) = pack {
            shown.push(Shown { model: model.to_string(), place: Some(place) });
        }
        for slot in [Slot::BackRight, Slot::BackLeft, Slot::Side] {
            let Some(weapon) = model(slot) else { continue };
            let on_pack = pack.and_then(|(pack, place)| Some(times(&place, &self.on_backpack.get(pack)?.at(slot)?)));
            // The holster sits on the legs.
            let holster = legs.filter(|_| slot == Slot::Side);
            let on_body = || holster.iter().chain(&bearers).find_map(|b| self.gear_at.get(*b)?.at(slot)).map(matrix);
            let Some(mut place) = on_pack.or_else(on_body) else { continue };
            if slot == Slot::BackRight
                && let Some(turn) = self.right.get(weapon)
            {
                place = times(&place, turn);
            }
            shown.push(Shown { model: weapon.to_string(), place: Some(place) });
        }
        if let Some(helmet) = model(Slot::Hook)
            && let Some(hook) = [suit].into_iter().chain(core).chain(PLACES).find_map(|b| self.hook_at.get(b))
        {
            // Turned to the side and tilted a little, around its own middle.
            let half = std::f32::consts::FRAC_PI_4;
            let turned = times(
                &matrix([0.0, 0.0, 0.0, 0.0, 0.0, 0.125_f32.sin(), 0.125_f32.cos()]),
                &matrix([0.0, 0.0, 0.0, 0.0, half.sin(), 0.0, half.cos()]),
            );
            let mut away = matrix([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
            away[12..15].copy_from_slice(&HELMET.map(|v| -v));
            let mut place = times(&turned, &away);
            for axis in 0..3 {
                place[12 + axis] += hook[axis] + HANGING[axis];
            }
            shown.push(Shown { model: helmet.to_string(), place: Some(place) });
        }
        shown
    }

    /// The models of `outfit` as they stand on the figure; a missing file leaves its piece out.
    pub fn models(&self, outfit: &Outfit) -> Vec<Model> {
        self.shown(outfit)
            .iter()
            .filter_map(|shown| {
                let mut model = holo::load(&shown.model)?;
                if let Some(place) = &shown.place {
                    model.hang(place);
                }
                Some(model)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(class: &str, number: u64, port: &str) -> String {
        format!(
            "<2026-12-20T10:00:00.000Z> [Notice] <AttachmentReceived> Player[Testpilot] Attachment[{class}_{number}, \
             {class}, {number}] Status[persistent] Port[{port}] Elapsed[1.0]"
        )
    }

    fn after(lines: &[(&str, u64, &str)]) -> Outfit {
        let mut outfit = Outfit::default();
        lines.iter().for_each(|(class, number, port)| outfit.take_line(&line(class, *number, port)));
        outfit
    }

    #[test]
    fn a_new_body_begins_the_outfit_anew() {
        let outfit = after(&[
            ("cds_armor_heavy_core_01", 1, "Armor_Torso"),
            ("body_01", 2, "Body_ItemPort"),
            ("RSI_Suit_01", 3, "Armor_Undersuit"),
            ("Default", 4, "Armor_Legs"),
        ]);
        assert_eq!(outfit, {
            let mut known = Outfit::default();
            known.0[Slot::Suit as usize] = Some(("rsi_suit_01".into(), "3".into()));
            known
        });
    }

    #[test]
    fn the_helmet_moves_to_the_belt_and_a_drawn_weapon_keeps_its_place() {
        let start = [("a_helmet", 1, "Armor_Helmet"), ("a_rifle", 2, "wep_stocked_2")];
        let mut outfit = after(&start);
        outfit.take_line(&line("a_helmet", 1, "weapon_attach_hand_left"));
        assert_eq!((outfit.class(Slot::Helmet), outfit.class(Slot::Hook)), (None, None));
        outfit.take_line(&line("a_helmet", 1, "helmethook_attach"));
        assert_eq!(outfit.class(Slot::Hook), Some("a_helmet"));
        outfit.take_line(&line("a_rifle", 2, "weapon_attach_hand_right"));
        assert_eq!(outfit.class(Slot::BackRight), Some("a_rifle"));
        outfit.take_line(&line("a_rifle", 2, "wep_stocked_3"));
        assert_eq!((outfit.class(Slot::BackRight), outfit.class(Slot::BackLeft)), (None, Some("a_rifle")));
    }

    #[test]
    fn a_ship_newer_than_the_table_looks_like_its_series() {
        let kit = kit();
        assert_eq!(kit.ship("AEGS_Gladius_Valiant"), Some("valiant"));
        assert_eq!(kit.ship("AEGS_Gladius_Collector_New"), Some("gladius"));
        assert_eq!(kit.ship("AEGS_Nautilus"), None);
    }

    fn kit() -> Kit {
        serde_json::from_str(
            r#"{
                "worn": {
                    "cds_armor_heavy_core_01_01_01": ["torso", "core"],
                    "cds_armor_light_core_01_01_01": ["torso", "light"],
                    "cds_armor_heavy_arms_01_01_01": ["arms", "arms"],
                    "cds_backpack_01": ["backpack", "pack"],
                    "cds_armor_heavy_legs_01_01_01": ["legs", "legs"],
                    "behr_rifle_01": ["weapon", "rifle"]
                },
                "backpack_at": {"core": [1, 2, 3, 0, 0, 0, 1]},
                "gear_at": {"core": {"2": [5, 0, 0, 0, 0, 0, 1], "3": [6, 0, 0, 0, 0, 0, 1], "side": [7, 0, 0, 0, 0, 0, 1]},
                            "legs": {"side": [8, 0, 0, 0, 0, 0, 1]}},
                "hook_at": {},
                "ships": {"aegs_gladius": "gladius", "aegs_gladius_valiant": "valiant", "aegs_sabre": "sabre"},
                "on_backpack": {"pack": {"2": [1,0,0,0, 0,1,0,0, 0,0,1,0, 10,0,0,1]}},
                "right": {"rifle": [-1,0,0,0, 0,-1,0,0, 0,0,1,0, 0,1,0,1]}
            }"#,
        )
        .expect("a table")
    }

    #[test]
    fn party_armor_excludes_weapons_item_numbers_and_removed_gear() {
        let mut worn = after(&[
            ("Armor_Helmet_01", 123, "Armor_Helmet"),
            ("rifle", 456, "wep_stocked_2"),
            ("pack", 789, "backpack"),
        ]);
        assert_eq!(worn.party_armor(), [None, None, None, None, Some("armor_helmet_01"), Some("pack")]);
        worn.take_line(&line("Armor_Helmet_01", 123, "helmethook_attach"));
        assert_eq!(worn.party_armor(), [None, None, None, None, None, Some("pack")]);
        worn.clear();
        assert_eq!(worn.party_armor(), [None; 6]);
        assert_eq!(Outfit::of(&[(Slot::Torso, "../log")]).party_armor(), [None; 6]);
        assert_eq!(kit().fleet_ship("AEGS_Gladius_Collector_New"), None);
    }

    #[test]
    fn fleet_outfit_only_uses_exact_armor_for_each_slot() {
        let worn = kit().fleet_outfit(&Outfit::of(&[
            (Slot::Torso, "cds_armor_heavy_core_01_01_01"),
            (Slot::Legs, "cds_armor_heavy_legs_99"),
            (Slot::Arms, "behr_rifle_01"),
            (Slot::BackRight, "behr_rifle_01"),
        ]));
        assert_eq!(worn, Outfit::of(&[(Slot::Torso, "cds_armor_heavy_core_01_01_01")]));
    }

    #[test]
    fn a_class_newer_than_the_table_gets_the_nearest_of_its_kind() {
        let kit = kit();
        assert_eq!(kit.model(Slot::Torso, "cds_armor_heavy_core_01_01_01"), Some("core"));
        assert_eq!(kit.model(Slot::Torso, "cds_armor_light_core_09_01_01"), Some("light"));
        assert_eq!(kit.model(Slot::Arms, "cds_armor_light_arms_09"), Some("arms"));
        assert_eq!(kit.model(Slot::Torso, "vgl_armor_heavy_core_01"), None, "another maker");
    }

    #[test]
    fn a_weapon_hangs_on_the_backpack_where_there_is_one() {
        let rifle = (Slot::BackRight, "behr_rifle_01");
        let core = (Slot::Torso, "cds_armor_heavy_core_01_01_01");
        let place = |outfit: &Outfit| kit().shown(outfit).last().and_then(|shown| shown.place).expect("hanging");
        assert_eq!(place(&Outfit::of(&[core, rifle]))[12..15], [5.0, 1.0, 0.0]);
        let packed = Outfit::of(&[core, rifle, (Slot::Backpack, "cds_backpack_01")]);
        assert_eq!(place(&packed)[12..15], [11.0, 3.0, 3.0]);
        let names: Vec<String> = kit().shown(&packed).into_iter().map(|shown| shown.model).collect();
        assert_eq!(names, [BASE, "core", HEAD, "pack", "rifle"]);
        let side = (Slot::Side, "behr_rifle_01");
        assert_eq!(place(&Outfit::of(&[core, side]))[12], 7.0);
        assert_eq!(place(&Outfit::of(&[core, (Slot::Legs, "cds_armor_heavy_legs_01_01_01"), side]))[12], 8.0);
    }
}
