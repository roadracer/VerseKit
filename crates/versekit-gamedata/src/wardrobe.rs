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

//! Which model files the game puts on a person for each thing worn or carried: by the class the Game.log names, the
//! files named in its record. The figure of the biometrics card is dressed after it. And every ship and ground vehicle,
//! for the hologram of the one the player sits in.

use p4kx_dataforge::{DataForge, StructValue, Value};

use crate::Error;
use crate::catalog::starts_with_ignore_case;
use crate::fields::{Trees, class_name, component, number, structure, text};

/// The record path prefix of the items.
const ITEM_PREFIX: &str = "libs/foundry/records/entities/scitem/";
/// The record path prefixes of the ships and the ground vehicles.
const VEHICLES: [&str; 2] =
    ["libs/foundry/records/entities/spaceships/", "libs/foundry/records/entities/groundvehicles/"];
/// What the attach type of everything worn or carried starts with.
const KINDS: [&str; 4] = ["Char_Armor", "Char_Clothing", "WeaponPersonal", "Gadget"];
/// The endings of the model files.
const MODELS: [&str; 5] = [".skin", ".chr", ".cdf", ".cga", ".cgf"];

/// A thing worn or carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worn {
    /// The class, as the Game.log names it.
    pub class: String,
    /// The attach type, e.g. `Char_Armor_Torso`.
    pub kind: String,
    /// Light, Medium, Heavy and so on.
    pub sort: String,
    /// The names of its model files in small letters, without folder and ending, in the order of the record.
    pub models: Vec<String>,
}

fn models(value: &StructValue<'_>, found: &mut Vec<String>) {
    fn one(value: &Value<'_>, found: &mut Vec<String>) {
        match value {
            Value::String(path) => {
                let path = path.to_ascii_lowercase().replace('\\', "/");
                let name = path.rsplit('/').next().unwrap_or_default();
                if let Some(name) = MODELS.iter().find_map(|ending| name.strip_suffix(ending))
                    && !found.iter().any(|known| known == name)
                {
                    found.push(name.to_string());
                }
            }
            Value::Struct(value) => models(value, found),
            Value::Array(values) => values.iter().for_each(|value| one(value, found)),
            _ => {}
        }
    }
    value.fields().iter().for_each(|field| one(field.value(), found));
}

/// A ship or a ground vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vehicle {
    /// The class, as the telemetry names it.
    pub class: String,
    /// The name of the file it is built after, in small letters, without folder and ending; variants share one.
    pub built_after: String,
    /// The variant of that file, often none.
    pub variant: String,
    /// The box around it, in metres, in the order of the record.
    pub size: [f64; 3],
}

/// Every ship and ground vehicle in the DataForge `bytes`, ordered by class.
///
/// # Errors
///
/// The error of the DataForge.
pub fn vehicles_from_dataforge(bytes: &[u8]) -> Result<Vec<Vehicle>, Error> {
    let forge = opened(bytes)?;
    let mut trees = Trees::new(&forge);
    let records = forge.records().filter(|record| {
        record.type_name().is_ok_and(|name| name == "EntityClassDefinition")
            && record.record_path().is_ok_and(|path| VEHICLES.iter().any(|start| starts_with_ignore_case(path, start)))
    });
    let mut found = Vec::new();
    for record in records {
        let Some(tree) = trees.once(record.guid()) else { continue };
        let Some(params) = component(&tree, "VehicleComponentParams") else { continue };
        let file = text(Some(params), "vehicleDefinition").unwrap_or_default().to_ascii_lowercase().replace('\\', "/");
        let size = structure(Some(params), "maxBoundingBoxSize");
        found.push(Vehicle {
            class: class_name(&tree).to_string(),
            built_after: file.rsplit('/').next().unwrap_or_default().trim_end_matches(".xml").to_string(),
            variant: text(Some(params), "modification").unwrap_or_default().to_ascii_lowercase(),
            size: ["x", "y", "z"].map(|axis| number(size, axis).unwrap_or_default()),
        });
    }
    found.sort_by(|a, b| a.class.cmp(&b.class));
    Ok(found)
}

fn opened(bytes: &[u8]) -> Result<DataForge<'_>, Error> {
    DataForge::open(bytes)
        .map_err(|source| Error::DataForge { entry: "Data\\Game2.dcb".to_string(), source: Box::new(source) })
}

/// Everything worn or carried in the DataForge `bytes`, ordered by class.
///
/// # Errors
///
/// The error of the DataForge.
pub fn from_dataforge(bytes: &[u8]) -> Result<Vec<Worn>, Error> {
    let forge = opened(bytes)?;
    let mut trees = Trees::new(&forge);
    let items = forge.records().filter(|record| {
        record.type_name().is_ok_and(|name| name == "EntityClassDefinition")
            && record.record_path().is_ok_and(|path| starts_with_ignore_case(path, ITEM_PREFIX))
    });
    let mut found = Vec::new();
    for record in items {
        let Some(tree) = trees.once(record.guid()) else { continue };
        let definition = structure(component(&tree, "SAttachableComponentParams"), "AttachDef");
        let Some(kind) = text(definition, "Type").filter(|kind| KINDS.iter().any(|k| kind.starts_with(k))) else {
            continue;
        };
        let mut names = Vec::new();
        models(tree.root(), &mut names);
        found.push(Worn {
            class: class_name(&tree).to_string(),
            kind: kind.to_string(),
            sort: text(definition, "SubType").unwrap_or_default().to_string(),
            models: names,
        });
    }
    found.sort_by(|a, b| a.class.cmp(&b.class));
    Ok(found)
}
