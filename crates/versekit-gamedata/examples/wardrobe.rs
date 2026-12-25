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

//! Tool run (not part of the app, reads only): everything worn or carried with its model files, for the table
//! `tools/holo/kit.py` makes. One line each: class, attach type, sort, models, with tabs between.
//!
//! With a second file also every ship and ground vehicle: class, file it is built after, variant, box in metres.
//!
//! `wardrobe <Data.p4k> <file to write> [file of the vehicles]`

use versekit_gamedata::{GameData, wardrobe};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(archive), Some(target)) = (args.next(), args.next()) else {
        eprintln!("wardrobe <Data.p4k> <file to write> [file of the vehicles]");
        std::process::exit(2);
    };
    let game = GameData::open_file(&archive).expect("the archive");
    let forge = game.dataforge_bytes().expect("the DataForge");
    let worn = wardrobe::from_dataforge(&forge).expect("readable");
    let lines: Vec<String> =
        worn.iter().map(|w| format!("{}\t{}\t{}\t{}\n", w.class, w.kind, w.sort, w.models.join(" "))).collect();
    std::fs::write(&target, lines.concat()).expect("written");
    println!("{} {:?}", worn.len(), game.version());
    if let Some(target) = args.next() {
        let vehicles = wardrobe::vehicles_from_dataforge(&forge).expect("readable");
        let line = |v: &wardrobe::Vehicle| {
            let [x, y, z] = v.size;
            format!("{}\t{}\t{}\t{x} {y} {z}\n", v.class, v.built_after, v.variant)
        };
        std::fs::write(&target, vehicles.iter().map(line).collect::<String>()).expect("written");
        println!("{} vehicles", vehicles.len());
    }
}
