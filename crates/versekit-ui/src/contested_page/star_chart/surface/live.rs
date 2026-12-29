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

use super::*;
use std::path::Path;
use versekit_core::jsonio::{replace_file, temp_name, write_new};
use versekit_gamedata::{GameData, quality_goods::archive_stamp};

struct Map {
    color: String,
    level: usize,
    size: [usize; 2],
    elevation: Option<String>,
}

fn map(id: &str) -> Option<Map> {
    let (system, n) = id.split_at_checked(id.find(|c: char| c.is_ascii_digit()).unwrap_or(id.len()))?;
    let suffix = match id {
        "delamar" => {
            return Some(Map {
                color: "Data/Textures/planets/global/nyx/delamar/delamar_global_starmap_diff.dds".into(),
                level: 3,
                size: [128, 128],
                elevation: Some("Data/Textures/planets/global/nyx/delamar/delamar_global_displ.r16".into()),
            });
        }
        "ellis3" => {
            return Some(Map {
                color: "Data/Textures/planets/global/ellis/ellis3/ellis3_starmap_diff.dds".into(),
                level: 6,
                size: [1024, 1024],
                elevation: Some("Data/Textures/planets/global/ellis/ellis3/ellis3_elev.dds".into()),
            });
        }
        "stanton1" => "_hurston",
        "stanton1a" => "_hurston_arial",
        "stanton1b" => "_hurston_aberdeen",
        "stanton1c" => "_hurston_magda",
        "stanton1d" => "_hurston_ita",
        "stanton2" => "_crusader",
        "stanton2a" => "_crusader_cellin",
        "stanton2b" => "_crusader_daymar",
        "stanton2c" => "_crusader_yela",
        "stanton3" => "_arccorp",
        "stanton3a" => "_arccorp_lyria",
        "stanton3b" => "_arccorp_wala",
        "stanton4" => "_microtech",
        "stanton4a" => "_microtech_calliope",
        "stanton4b" => "_microtech_clio",
        "stanton4c" => "_microtech_euterpe",
        "nyx1" | "nyx2" | "nyx3" | "pyro1" | "pyro2" | "pyro3" | "pyro4" | "pyro5" | "pyro6" | "pyro5a" | "pyro5b"
        | "pyro5c" | "pyro5d" | "pyro5e" | "pyro5f" => "",
        _ => return None,
    };
    let global = if system == "stanton" && !n.starts_with('4') { "_global" } else { "" };
    Some(Map {
        color: format!("Data/UI/starmap/textures/{system}/ui_sm_{system}_{n}{suffix}.dds"),
        level: 6,
        size: [2048, 1024],
        elevation: (!matches!(id, "nyx3" | "pyro5" | "stanton2" | "stanton3"))
            .then(|| format!("Data/Textures/planets/global/{system}/{id}/{id}{global}_elev.dds")),
    })
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn relief(bytes: &[u8], raw: bool) -> Option<Vec<u8>> {
    let (pixels, w, h) = if raw {
        (bytes, 128, 128)
    } else {
        if image::guess_format(bytes).ok()? != image::ImageFormat::Dds
            || word(bytes, 88)? != 16
            || word(bytes, 92)? != 65535
        {
            return None;
        }
        (bytes.get(128..)?, word(bytes, 16)?, word(bytes, 12)?)
    };
    if !(1..=4096).contains(&w) || !(1..=2048).contains(&h) || pixels.len() != w * h * 2 {
        return None;
    }
    let mut values = Vec::with_capacity(HEIGHT);
    for y in 0..128 {
        for x in 0..256 {
            let at = 2 * ((y * h / 128) * w + x * w / 256);
            values.push(u16::from_le_bytes([pixels[at], pixels[at + 1]]));
        }
    }
    let low = *values.iter().min()?;
    let span = u32::from((*values.iter().max()? - low).max(1));
    Some(values.into_iter().map(|v| (u32::from(v - low) * 255 / span) as u8).collect())
}

impl Map {
    fn len(&self) -> usize {
        let [w, h] = self.size;
        128 + w * h / if self.size == [1024, 1024] { 1 } else { 2 } + HEIGHT
    }

    fn extract(&self, game: &GameData) -> Option<Vec<u8>> {
        let mut dds = game.entry_bytes(&self.color).ok()?;
        let [w, h] = self.size;
        let scale = if w == 2048 { 2 } else { 1 };
        if image::guess_format(&dds).ok()? != image::ImageFormat::Dds
            || word(&dds, 16)? != w * scale
            || word(&dds, 12)? != h * scale
            || dds.get(84..88)? != if self.size == [1024, 1024] { b"DXT5" } else { b"DXT1" }
        {
            return None;
        }
        // LIVE stores the small mip tail in the base DDS and one larger level per sibling.
        dds.truncate(128);
        dds[12..16].copy_from_slice(&(h as u32).to_le_bytes());
        dds[16..20].copy_from_slice(&(w as u32).to_le_bytes());
        dds[28..32].copy_from_slice(&1u32.to_le_bytes());
        dds.extend(game.entry_bytes(&format!("{}.{}", self.color, self.level)).ok()?);
        if dds.len() + HEIGHT != self.len() {
            return None;
        }
        let heights =
            self.elevation.as_deref().and_then(|path| relief(&game.entry_bytes(path).ok()?, path.ends_with(".r16")));
        dds.extend(heights.unwrap_or_else(|| vec![0; HEIGHT]));
        Some(dds)
    }

    fn decode(&self, bytes: &[u8]) -> Option<Surface> {
        if bytes.len() != self.len() || [word(bytes, 16)?, word(bytes, 12)?] != self.size {
            return None;
        }
        let (dds, heights) = bytes.split_at(bytes.len() - HEIGHT);
        let rgb = image::load_from_memory_with_format(dds, image::ImageFormat::Dds).ok()?.into_rgb8();
        let mut image = egui::ColorImage::from_rgb(self.size, &rgb);
        // Green's LIVE colour level is entirely empty. Show the elevation
        // as a hypsometric tint rather than an opaque black disk.
        if self.size == [1024, 1024] && dds[128..].iter().all(|&b| b == 0) {
            for (i, color) in image.pixels_mut().iter_mut().enumerate() {
                let h = heights[(i / 1024 / 8) * 256 + (i % 1024) / 4];
                *color = Color32::from_rgb(42 + h / 2, 80 + h / 2, 105 + h / 3);
            }
        }
        Some(Surface { image, heights: heights.to_vec() })
    }
}

fn cache_path(id: &str) -> String {
    versekit_core::paths::global().app_file(&format!("chart-map-v1-{id}.bin"))
}

fn cached(path: &str, stamp: &str, len: usize) -> Option<std::fs::File> {
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != (stamp.len() + len) as u64 {
        return None;
    }
    let mut key = vec![0; stamp.len()];
    file.read_exact(&mut key).ok()?;
    (key == stamp.as_bytes()).then_some(file)
}

fn save(path: &str, stamp: &str, bytes: &[u8]) {
    let tmp = temp_name(path);
    if write_new(&tmp, &[stamp.as_bytes(), bytes].concat()).is_ok() && replace_file(&tmp, path).is_err() {
        let _ = std::fs::remove_file(tmp);
    }
}

// Populate compact split levels while the archive is available. The next
// flight can use these even when the game owns Data.p4k. Never decode a
// full colour image here, and release the archive when the chart closes.
pub(in super::super) fn prepare(
    file: &Path,
    catalog: &Catalog,
    mut game: Option<GameData>,
    stamp: &str,
    alive: impl Fn() -> bool,
) {
    for record in &catalog.objects {
        let id = record.class_name.to_ascii_lowercase();
        let Some(map) = map(&id) else { continue };
        let path = cache_path(&id);
        if cached(&path, stamp, map.len()).is_some() {
            continue;
        }
        let access = || {
            (alive() && archive_stamp(file).as_deref() == Some(stamp))
                .then(|| archive_lock::may_read_archive(versekit_core::paths::global(), file))
        };
        if game.is_none() {
            game = GameData::open_file_until_cancelled(file, &access, archive_lock::POLL).ok().flatten();
        } else if access() != Some(true) {
            break;
        }
        let Some(game) = game.as_ref() else { break };
        if let Some(bytes) = map.extract(game)
            && alive()
            && archive_stamp(file).as_deref() == Some(stamp)
        {
            save(&path, stamp, &bytes);
        }
    }
}

#[derive(Debug)]
pub(super) struct Deferred;
pub(super) type Load = Result<Option<Surface>, Deferred>;

pub(super) fn load(class: &str, source: Option<(&str, &str)>, preparing: bool, alive: impl Fn() -> bool) -> Load {
    let id = class.to_ascii_lowercase();
    if matches!(id.as_str(), "pyrostar" | "nyxstar" | "stantonstar") {
        return Ok(Some(star(&id)));
    }
    let (Some(map), Some((file, stamp))) = (map(&id), source) else { return Ok(None) };
    let file = Path::new(file);
    let valid = || alive() && archive_stamp(file).as_deref() == Some(stamp);
    if !valid() {
        return Err(Deferred);
    }
    let path = cache_path(&id);
    if let Some(mut f) = cached(&path, stamp, map.len()) {
        let mut bytes = vec![0; map.len()];
        if f.read_exact(&mut bytes).is_ok()
            && let Some(data) = map.decode(&bytes)
        {
            return Ok(Some(data));
        }
    }
    // Leave the worker free for another body's cached map during a flight.
    let access = || {
        (!preparing && valid() && archive_lock::may_read_archive(versekit_core::paths::global(), file)).then_some(true)
    };
    let Some(game) = GameData::open_file_until_cancelled(file, &access, archive_lock::POLL).ok().flatten() else {
        return Err(Deferred);
    };
    let bytes = map.extract(&game);
    drop(game);
    if !valid() {
        return Err(Deferred);
    }
    let Some(bytes) = bytes else { return Ok(None) };
    save(&path, stamp, &bytes);
    Ok(map.decode(&bytes))
}

fn star(id: &str) -> Surface {
    let mut image = egui::ColorImage::filled([512, 256], Color32::BLACK);
    let mut seed = 71249u32;
    for (i, pixel) in image.pixels_mut().iter_mut().enumerate() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = (i % 512) as f32 * std::f32::consts::TAU / 512.;
        let y = (i / 512) as f32 * 0.11;
        let grain = (seed >> 26) as f32;
        let heat = (118. + grain + 32. * (y + 2. * (x * 5.).sin()).sin() + 20. * (x * 17. + y).cos()) as u8;
        *pixel = match id {
            "nyxstar" => Color32::from_rgb(heat, heat.saturating_add(38), 255),
            "pyrostar" => Color32::from_rgb(255, heat, heat / 4),
            _ => Color32::from_rgb(255, heat.saturating_add(38), heat / 2),
        };
    }
    Surface { image, heights: vec![0; HEIGHT] }
}

#[test]
fn star_chart_surface_rejects_bad_headers_and_normalizes_u16() {
    assert!(map("../bad").is_none());
    assert!(relief(&[0; 128], false).is_none());
    let mut raw = vec![0; 128 * 128 * 2];
    raw[2..4].copy_from_slice(&400u16.to_le_bytes());
    raw[4..6].copy_from_slice(&200u16.to_le_bytes());
    assert_eq!(&relief(&raw, true).unwrap()[..6], &[0, 0, 255, 255, 127, 127]);
    let map = map("stanton1").unwrap();
    assert!(map.decode(&vec![0; map.len()]).is_none());
}

#[test]
#[ignore = "installed LIVE required"]
fn star_chart_live_surface_inventory() {
    let game = GameData::open_file(std::env::var("HOBOKIT_ATLAS_P4K").unwrap()).unwrap();
    let mut count = 0;
    let mut relief_count = 0;
    for (system, numbers) in [
        ("stanton", "1 1a 1b 1c 1d 2 2a 2b 2c 3 3a 3b 4 4a 4b 4c"),
        ("pyro", "1 2 3 4 5 5a 5b 5c 5d 5e 5f 6"),
        ("nyx", "1 2 3"),
        ("", "delamar ellis3"),
    ] {
        for n in numbers.split_whitespace() {
            let id = format!("{system}{n}");
            let m = map(&id).unwrap();
            let bytes = m.extract(&game).unwrap_or_else(|| panic!("read {id}"));
            let data = m.decode(&bytes).unwrap_or_else(|| panic!("decode {id}"));
            let pixels = data.image.pixels();
            assert!(pixels.iter().any(|p| *p != pixels[0]), "{id} uniform texture");
            let relief = data.heights.iter().any(|v| *v != 0);
            println!("{id} relief={relief}");
            assert_eq!(relief, m.elevation.is_some(), "{id}");
            relief_count += usize::from(relief);
            count += 1;
        }
    }
    assert_eq!((count, relief_count), (33, 29));
}
