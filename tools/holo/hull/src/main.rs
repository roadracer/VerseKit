// HoboKit, a fork of VerseKit. SPDX-License-Identifier: GPL-3.0-only
//! Takes out of the model files of ships what nobody outside can see: rooms, seats, engines behind plates.
//! The rest is kept point for point. The layout of the files stands in `tools/holo/convert.py`.
//!
//!     cargo run --release -- <folder with *.holo and kit.json> <out folder>
//!     cargo run --release -- compare <folder> <out folder>
//!
//! A model is looked at from all around, finer than it is ever shown. Every triangle that is nearest in one sample
//! stays, and so does every triangle that touches such a one: no gap opens at an edge. `compare` looks at both from
//! other sides and counts the samples that show something else.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const HEAD: &[u8] = b"HOLO\x01";
/// Samples across and down in a look.
const SIDE: usize = 1600;
const VIEWS: usize = 160;

struct Holo {
    /// The lowest corner and the step, as they stand in the file.
    frame: [u8; 16],
    places: Vec<[u16; 3]>,
    normals: Vec<[u8; 3]>,
    parts: Vec<u8>,
    faces: Vec<[u32; 3]>,
}

fn read(file: &[u8]) -> Option<Holo> {
    let raw = miniz_oxide::inflate::decompress_to_vec(file.strip_prefix(HEAD)?).ok()?;
    let four = |at: usize| Some(u32::from_le_bytes(raw.get(at..at + 4)?.try_into().ok()?) as usize);
    let (count, index_count) = (four(0)?, four(4)?);
    let frame = raw.get(8..24)?.try_into().ok()?;
    let body = raw.get(24..)?;
    let mut places = vec![[0u16; 3]; count];
    for axis in 0..3 {
        let mut last = 0u16;
        for (i, place) in places.iter_mut().enumerate() {
            let at = (axis * count + i) * 2;
            last = last.wrapping_add(u16::from_le_bytes([body[at], body[at + 1]]));
            place[axis] = last;
        }
    }
    let after = count * 6;
    let normals = (0..count).map(|i| [0, 1, 2].map(|axis| body[after + axis * count + i])).collect();
    let parts = body[after + count * 3..after + count * 4].to_vec();
    let mut rest = body[after + count * 4..].iter();
    let mut last = 0i64;
    let mut indices = Vec::with_capacity(index_count);
    for _ in 0..index_count {
        let (mut code, mut shift) = (0i64, 0);
        loop {
            let byte = *rest.next()?;
            code |= i64::from(byte & 127) << shift;
            shift += 7;
            if byte < 128 {
                break;
            }
        }
        last += (code >> 1) ^ -(code & 1);
        indices.push(last as u32);
    }
    Some(Holo { frame, places, normals, parts, faces: indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect() })
}

fn write(holo: &Holo) -> Vec<u8> {
    let mut raw = Vec::new();
    raw.extend((holo.places.len() as u32).to_le_bytes());
    raw.extend((holo.faces.len() as u32 * 3).to_le_bytes());
    raw.extend(holo.frame);
    for axis in 0..3 {
        let mut last = 0u16;
        for place in &holo.places {
            raw.extend(place[axis].wrapping_sub(last).to_le_bytes());
            last = place[axis];
        }
    }
    for axis in 0..3 {
        raw.extend(holo.normals.iter().map(|normal| normal[axis]));
    }
    raw.extend(&holo.parts);
    let mut last = 0i64;
    for index in holo.faces.iter().flatten() {
        let change = i64::from(*index) - last;
        last = i64::from(*index);
        let mut code = ((change << 1) ^ (change >> 63)) as u64;
        while code > 127 {
            raw.push(code as u8 & 127 | 128);
            code >>= 7;
        }
        raw.push(code as u8);
    }
    [HEAD, &miniz_oxide::deflate::compress_to_vec(&raw, 10)].concat()
}

/// The faces nearest to the eye in the look number `view`, and how near they are.
fn look(at: &[[f32; 3]], faces: &[[u32; 3]], view: f32) -> (Vec<u32>, Vec<f32>) {
    // Evenly spread over the ball.
    let up = 1.0 - 2.0 * (view + 0.5) / VIEWS as f32;
    let flat = (1.0 - up * up).sqrt();
    let (s, c) = (view * 2.399_963_2).sin_cos();
    let points: Vec<[f32; 3]> = at
        .iter()
        .map(|p| {
            let (x, z) = (p[0] * c + p[2] * s, p[2] * c - p[0] * s);
            let (y, z) = (p[1] * flat - z * up, z * flat + p[1] * up);
            [(x + 0.5) * SIDE as f32, (y + 0.5) * SIDE as f32, -z]
        })
        .collect();
    let mut depth = vec![f32::MAX; SIDE * SIDE];
    let mut front = vec![u32::MAX; SIDE * SIDE];
    for (index, face) in faces.iter().enumerate() {
        let [a, b, c] = face.map(|point| points[point as usize]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let span = |axis: usize| {
            let (low, high) = (a[axis].min(b[axis]).min(c[axis]), a[axis].max(b[axis]).max(c[axis]));
            ((low - 0.5).ceil().max(0.0) as usize, ((high - 0.5).floor() + 1.0).clamp(0.0, SIDE as f32) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let v = (px * (c[1] - a[1]) - py * (c[0] - a[0])) / area;
                let w = ((b[0] - a[0]) * py - (b[1] - a[1]) * px) / area;
                if v < 0.0 || w < 0.0 || v + w > 1.0 {
                    continue;
                }
                let near = a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2]);
                let at = y * SIDE + x;
                if near < depth[at] {
                    (depth[at], front[at]) = (near, index as u32);
                }
            }
        }
    }
    front.retain(|face| *face != u32::MAX);
    front.sort_unstable();
    front.dedup();
    (front, depth)
}

/// The points within one unit around the middle.
fn placed(holo: &Holo) -> Vec<[f32; 3]> {
    let mut low = [u16::MAX; 3];
    let mut high = [0u16; 3];
    for place in &holo.places {
        for axis in 0..3 {
            low[axis] = low[axis].min(place[axis]);
            high[axis] = high[axis].max(place[axis]);
        }
    }
    let size: [f32; 3] = std::array::from_fn(|i| f32::from(high[i]) - f32::from(low[i]));
    let long = size.iter().map(|v| v * v).sum::<f32>().sqrt().max(1.0) * 1.001;
    let middle = |p: &[u16; 3]| std::array::from_fn(|i| (f32::from(p[i]) - f32::from(low[i]) - size[i] / 2.0) / long);
    holo.places.iter().map(middle).collect()
}

/// How many samples show a face in the first model, and how many of them another depth in the second.
fn differ(whole: &Holo, part: &Holo) -> (usize, usize) {
    let (a, b) = (placed(whole), placed(part));
    let (mut all, mut other) = (0, 0);
    for view in 0..12 {
        let view = view as f32 * 13.0 + 1.47;
        let (one, two) = (look(&a, &whole.faces, view).1, look(&b, &part.faces, view).1);
        all += one.iter().filter(|depth| **depth < f32::MAX).count();
        other += one.iter().zip(&two).filter(|(one, two)| (*one - *two).abs() > 1e-5).count();
    }
    (all, other)
}

fn hull(holo: &Holo) -> Holo {
    let at = placed(holo);
    let mut seen = vec![false; holo.faces.len()];
    for view in 0..VIEWS {
        look(&at, &holo.faces, view as f32).0.into_iter().for_each(|face| seen[face as usize] = true);
    }
    // What touches a face that is seen, at the same place: points that lie on each other count as one.
    let places: std::collections::HashSet<[u16; 3]> = (0..seen.len())
        .filter(|face| seen[*face])
        .flat_map(|face| holo.faces[face].map(|point| holo.places[point as usize]))
        .collect();
    let mut new = vec![u32::MAX; holo.places.len()];
    let mut out = Holo { frame: holo.frame, places: vec![], normals: vec![], parts: vec![], faces: vec![] };
    let mut kept = vec![false; holo.places.len()];
    let stays: Vec<bool> =
        holo.faces.iter().map(|face| face.iter().any(|point| places.contains(&holo.places[*point as usize]))).collect();
    for (face, _) in holo.faces.iter().zip(&stays).filter(|(_, stays)| **stays) {
        face.iter().for_each(|point| kept[*point as usize] = true);
    }
    // The points stay in their order, which packs best.
    for point in (0..kept.len()).filter(|point| kept[*point]) {
        new[point] = out.places.len() as u32;
        out.places.push(holo.places[point]);
        out.normals.push(holo.normals[point]);
        out.parts.push(holo.parts[point]);
    }
    for (face, _) in holo.faces.iter().zip(&stays).filter(|(_, stays)| **stays) {
        out.faces.push(face.map(|point| new[point as usize]));
    }
    out
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let compare = args[0] == "compare";
    if compare {
        args.remove(0);
    }
    let (from, to) = (Path::new(&args[0]), Path::new(&args[1]));
    let only: BTreeSet<&str> = args[2..].iter().map(String::as_str).collect();
    std::fs::create_dir_all(to).expect("the out folder");
    // The ships are the values of "ships": {...} in kit.json. Suits and weapons hide next to nothing and stay as they are.
    let kit = std::fs::read_to_string(from.join("kit.json")).expect("kit.json");
    let start = kit.find("\"ships\"").expect("ships");
    let end = start + kit[start..].find('}').expect("the end of ships");
    let ships: BTreeSet<&str> = kit[start..end].split('"').collect();
    let files: Vec<PathBuf> =
        std::fs::read_dir(from).expect("the folder").map(|file| file.expect("a file").path()).collect();
    let next = AtomicUsize::new(0);
    let sums = [const { AtomicUsize::new(0) }; 4];
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
                    let target = to.join(path.file_name().expect("a name"));
                    let holo = path.extension().is_some_and(|kind| kind == "holo") && ships.contains(name);
                    if !only.is_empty() && !only.contains(name) {
                        continue;
                    }
                    if compare {
                        if holo {
                            let [one, two] =
                                [path, &target].map(|path| read(&std::fs::read(path).expect("read")).expect("a model"));
                            let (all, other) = differ(&one, &two);
                            println!(
                                "{name}: {other} of {all} samples differ, {:.5} %",
                                other as f64 / all as f64 * 100.0
                            );
                            sums[0].fetch_add(all, Ordering::Relaxed);
                            sums[1].fetch_add(other, Ordering::Relaxed);
                        }
                        continue;
                    }
                    if !holo {
                        std::fs::copy(path, target).expect("copied");
                        continue;
                    }
                    let old = std::fs::read(path).expect("read");
                    let whole = read(&old).expect("a model");
                    let part = hull(&whole);
                    let new = write(&part);
                    let back = read(&new).expect("what was written");
                    assert!(back.places == part.places && back.faces == part.faces && back.normals == part.normals);
                    std::fs::write(target, &new).expect("written");
                    for (sum, value) in sums.iter().zip([whole.faces.len(), part.faces.len(), old.len(), new.len()]) {
                        sum.fetch_add(value, Ordering::Relaxed);
                    }
                    println!(
                        "{name}: {} -> {} triangles, {} -> {} KB",
                        whole.faces.len(),
                        part.faces.len(),
                        old.len() / 1024,
                        new.len() / 1024
                    );
                }
            });
        }
    });
    println!("all: {:?}", sums.map(|sum| sum.into_inner()));
}
