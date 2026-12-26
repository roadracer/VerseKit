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

//! The model files of the projections (`*.holo`): points with a normal and the part of the body each belongs to, and
//! the triangles between them. `tools/holo/convert.py` makes them and tells the layout. They come beside the
//! program ([`crate::hobokit_models`]): without the files the displays show their drawn figures.

use std::path::PathBuf;

/// What a file starts with: its name and the version of the layout.
const HEAD: &[u8] = b"HOLO\x01";
/// The most a file may unpack to.
const MAX_UNPACKED: usize = 64 << 20;
/// The bytes of a point in [`Model::points`]: the place (3 x f32), the normal (4 x i8), the part (u32).
pub const POINT: usize = 20;

/// A model, laid out as a graphics card reads it (little endian).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// [`POINT`] bytes each. In metres, up is +y, the figure looks to -z.
    pub points: Vec<u8>,
    /// Three for each triangle.
    pub indices: Vec<u32>,
}

/// The part of the points of what hangs on the figure: no part of the body.
pub const HANGING: u32 = 6;

impl Model {
    /// Moves the model to `place` (a matrix in columns that turns and moves) as something hanging on the figure.
    pub fn hang(&mut self, place: &[f32; 16]) {
        let turned = |v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|row| (0..3).map(|column| place[column * 4 + row] * v[column]).sum())
        };
        for point in self.points.as_chunks_mut::<POINT>().0 {
            let at = turned(std::array::from_fn(|axis| {
                let at = axis * 4;
                f32::from_le_bytes([point[at], point[at + 1], point[at + 2], point[at + 3]])
            }));
            let normal = turned(std::array::from_fn(|axis| f32::from(point[12 + axis] as i8)));
            for axis in 0..3 {
                point[axis * 4..axis * 4 + 4].copy_from_slice(&(at[axis] + place[12 + axis]).to_le_bytes());
                point[12 + axis] = normal[axis].round().clamp(-127.0, 127.0) as i8 as u8;
            }
            point[16..].copy_from_slice(&HANGING.to_le_bytes());
        }
    }

    /// Moves the middle of the model to the origin and scales it so its box reaches one unit from there: a buggy and a
    /// frigate fill the same place. Gives how far the model then reaches to the right, up and back.
    pub fn settle(&mut self) -> [f32; 3] {
        let place = |point: &[u8; POINT], axis: usize| {
            let at = axis * 4;
            f32::from_le_bytes([point[at], point[at + 1], point[at + 2], point[at + 3]])
        };
        let points = self.points.as_chunks_mut::<POINT>().0;
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for point in points.iter() {
            for axis in 0..3 {
                low[axis] = low[axis].min(place(point, axis));
                high[axis] = high[axis].max(place(point, axis));
            }
        }
        let half: [f32; 3] = std::array::from_fn(|axis| (high[axis] - low[axis]) / 2.0);
        let reach = half.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !(reach.is_finite() && reach > 0.0) {
            return [0.0; 3];
        }
        for point in points {
            for axis in 0..3 {
                let settled = (place(point, axis) - low[axis] - half[axis]) / reach;
                point[axis * 4..axis * 4 + 4].copy_from_slice(&settled.to_le_bytes());
            }
        }
        half.map(|v| v / reach)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn four(&mut self) -> Option<[u8; 4]> {
        self.take(4)?.try_into().ok()
    }

    /// A number in LEB128.
    fn number(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.take(1)?[0];
            value |= u64::from(byte & 127) << shift;
            if byte < 128 {
                return Some(value);
            }
        }
        None
    }
}

/// Reads a model; `None` for a file that is cut off, damaged or of another layout.
pub fn read(file: &[u8]) -> Option<Model> {
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(file.strip_prefix(HEAD)?, MAX_UNPACKED).ok()?;
    let mut reader = Reader(&raw);
    let count = u32::from_le_bytes(reader.four()?) as usize;
    let index_count = u32::from_le_bytes(reader.four()?) as usize;
    let mut low = [0.0; 3];
    for value in &mut low {
        *value = f32::from_le_bytes(reader.four()?);
    }
    let step = f32::from_le_bytes(reader.four()?);
    if count == 0 || !index_count.is_multiple_of(3) || !step.is_finite() || low.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut points = vec![0; count.checked_mul(POINT).filter(|size| *size <= MAX_UNPACKED)?];
    let places = [reader.take(count * 2)?, reader.take(count * 2)?, reader.take(count * 2)?];
    let normals = [reader.take(count)?, reader.take(count)?, reader.take(count)?];
    let parts = reader.take(count)?;
    let mut at = [0u16; 3];
    for (number, point) in points.as_chunks_mut::<POINT>().0.iter_mut().enumerate() {
        for axis in 0..3 {
            let change = &places[axis][number * 2..number * 2 + 2];
            at[axis] = at[axis].wrapping_add(u16::from_le_bytes([change[0], change[1]]));
            let place = low[axis] + f32::from(at[axis]) * step;
            point[axis * 4..axis * 4 + 4].copy_from_slice(&place.to_le_bytes());
            point[12 + axis] = normals[axis][number];
        }
        point[16..].copy_from_slice(&u32::from(parts[number]).to_le_bytes());
    }
    if index_count > reader.0.len() {
        return None;
    }
    let mut indices = Vec::with_capacity(index_count);
    let mut last = 0i64;
    for _ in 0..index_count {
        let code = reader.number()? as i64;
        last += (code >> 1) ^ -(code & 1);
        indices.push(u32::try_from(last).ok().filter(|index| (*index as usize) < count)?);
    }
    Some(Model { points, indices })
}

/// Where the model files are looked for: the folder the variable names, `holo` beside the program, `holo` in the
/// data folder.
pub fn folders() -> Vec<PathBuf> {
    let named = crate::envvars::process_var(crate::envvars::ENV_HOLO).filter(|folder| !folder.is_empty());
    let beside = std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join("holo")));
    let data = PathBuf::from(crate::paths::global().app_folder()).join(crate::hobokit_models::FOLDER);
    named.map(PathBuf::from).into_iter().chain(beside).chain([data]).collect()
}

/// The model called `name`, from the first of [`folders`] with a readable file.
pub fn load(name: &str) -> Option<Model> {
    folders().iter().find_map(|folder| read(&std::fs::read(folder.join(format!("{name}.holo"))).ok()?))
}

/// The ship called `name` with its landing gear, which lies in a file of its own (`<name>_gear`).
pub fn load_whole(name: &str) -> Option<Model> {
    let mut whole = load(name)?;
    if let Some(gear) = load(&format!("{name}_gear")) {
        let first = (whole.points.len() / POINT) as u32;
        whole.points.extend(gear.points);
        whole.indices.extend(gear.indices.iter().map(|index| first + index));
    }
    Some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of one triangle: two points of part 3, one of part 5.
    fn file(last_index: u8) -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend(3u32.to_le_bytes());
        raw.extend(3u32.to_le_bytes());
        for value in [-1.0f32, 0.0, 2.0, 0.5] {
            raw.extend(value.to_le_bytes());
        }
        // x: 0, 4, 2 (the last step goes back); y: 0, 0, 6; z: 1, 1, 1.
        for change in [0u16, 4, 0xFFFE, 0, 0, 6, 1, 0, 0] {
            raw.extend(change.to_le_bytes());
        }
        raw.extend([0, 0, 0, 0, 0, 0, 127, 127, 129]);
        raw.extend([3, 3, 5]);
        // 0, 2, then back to 1.
        raw.extend([0, 4, last_index]);
        [HEAD, &miniz_oxide::deflate::compress_to_vec(&raw, 6)].concat()
    }

    #[test]
    fn a_model_is_read_with_its_places_normals_and_parts() {
        let model = read(&file(1)).expect("a whole file");
        assert_eq!(model.indices, [0, 2, 1]);
        let place = |point: usize, axis: usize| {
            let at = point * POINT + axis * 4;
            f32::from_le_bytes(model.points[at..at + 4].try_into().unwrap())
        };
        assert_eq!([place(1, 0), place(1, 1), place(1, 2)], [1.0, 0.0, 2.5]);
        assert_eq!([place(2, 0), place(2, 1), place(2, 2)], [0.0, 3.0, 2.5]);
        assert_eq!(model.points[2 * POINT + 14] as i8, -127);
        assert_eq!(model.points[2 * POINT + 16], 5);
    }

    #[test]
    fn a_hanging_model_is_turned_and_moved() {
        let mut model = read(&file(1)).expect("a whole file");
        // A quarter turn around y: x goes to -z, z to x.
        model.hang(&[0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 10.0, 0.0, 1.0]);
        let place = |axis: usize| f32::from_le_bytes(model.points[POINT + axis * 4..][..4].try_into().unwrap());
        assert_eq!([place(0), place(1), place(2)], [2.5, 10.0, -1.0]);
        assert_eq!(model.points[POINT + 12] as i8, 127);
        assert_eq!(model.points[POINT + 16], 6);
    }

    #[test]
    fn a_settled_model_stands_around_the_origin_and_reaches_one_unit() {
        let mut model = read(&file(1)).expect("a whole file");
        let half = model.settle();
        assert!((half.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-5);
        let place = |point: usize, axis: usize| {
            f32::from_le_bytes(model.points[point * POINT + axis * 4..][..4].try_into().unwrap())
        };
        assert!((place(0, 0) + half[0]).abs() < 1e-5 && (place(1, 0) - half[0]).abs() < 1e-5);
        assert_eq!(Model::default().settle(), [0.0; 3]);
    }

    #[test]
    fn a_damaged_file_gives_nothing() {
        assert_eq!(read(b""), None);
        assert_eq!(read(b"HOLO\x02abc"), None);
        assert_eq!(read(&file(1)[..30]), None);
        assert_eq!(read(&file(8)), None, "an index past the points");
        assert_eq!(read(&file(5)), None, "an index below zero");
    }
}
