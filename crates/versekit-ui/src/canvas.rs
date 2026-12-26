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

//! Draws the windows without a graphics card. The software renderer of Windows can take hundreds of nanoseconds for
//! a single pixel and fills every pixel of the window in every frame; here the picture is kept and only the tiles
//! whose content changed are drawn again. A frame that shows the same as the one before draws and presents nothing.

use std::collections::HashMap;

use eframe::egui_wgpu::plain;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive};
use egui::{TextureFilter, TextureId, TextureWrapMode, ViewportId, ViewportIdSet};

/// The side of a tile, in pixels.
const TILE: usize = 64;
/// No more threads than this draw at once, so the game keeps the rest.
const HANDS: usize = 4;
/// So many tiles are worth a further thread.
const EACH: usize = 48;
/// Parts of a pixel the corners are rounded to, as graphics cards do.
const SUB: i64 = 256;

/// Has the windows drawn here where only a software renderer is there, with motion reduced.
pub fn offer() {
    plain::offer(|| {
        versekit_core::motion::set_light(true);
        Box::<Canvas>::default()
    });
}

struct Texture {
    size: [usize; 2],
    pixels: Vec<u32>,
    nearest: bool,
    wrap: TextureWrapMode,
    /// Another one whenever pixels that may be on screen change.
    version: u64,
}

/// A corner: its place in pixels, its place in the texture in texels and its colour from 0 to 255.
#[derive(Clone, Copy, Default)]
struct Corner {
    at: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

struct Triangle {
    corners: [Corner; 3],
    texture: TextureId,
    /// Left, top, right, bottom; right and bottom lie outside.
    room: [i32; 4],
    /// The one colour of a triangle that has no other.
    flat: Option<u32>,
    /// All corners have the same colour.
    even: bool,
}

#[derive(Default)]
struct Picture {
    size: [usize; 2],
    /// The bytes as the window takes them.
    pixels: Vec<u32>,
    tiles: Vec<u64>,
}

#[derive(Default)]
struct Canvas {
    textures: HashMap<TextureId, Texture>,
    pictures: HashMap<ViewportId, Picture>,
    versions: u64,
}

fn pack(color: [u8; 4]) -> u32 {
    u32::from_le_bytes(color)
}

/// `a * b / 255` for each of the four parts.
fn times(a: u32, b: u32) -> u32 {
    let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
    pack(std::array::from_fn(|i| ((u32::from(a[i]) * u32::from(b[i]) + 127) / 255) as u8))
}

/// `under` with `over` on it, both premultiplied.
#[inline(always)]
fn over(under: u32, over: u32) -> u32 {
    let rest = 255 - (over >> 24);
    let shrink = |two: u32| {
        let t = two * rest + 0x0080_0080;
        ((t + ((t >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
    };
    let (a, b) = (shrink(under & 0x00ff_00ff), shrink((under >> 8) & 0x00ff_00ff));
    // Colours brighter than their cover (light that is added) must not run over into the next part.
    let (a, b) = (a + (over & 0x00ff_00ff), b + ((over >> 8) & 0x00ff_00ff));
    let full = |two: u32| {
        let more = two & 0x0100_0100;
        (two | (more - (more >> 8))) & 0x00ff_00ff
    };
    full(a) | (full(b) << 8)
}

/// Between `a` and `b`, `part` of 256.
#[inline(always)]
fn between(a: u32, b: u32, part: u32) -> u32 {
    let mix = |a: u32, b: u32| ((a * (256 - part) + b * part + 0x0080_0080) >> 8) & 0x00ff_00ff;
    mix(a & 0x00ff_00ff, b & 0x00ff_00ff) | (mix((a >> 8) & 0x00ff_00ff, (b >> 8) & 0x00ff_00ff) << 8)
}

impl Texture {
    #[inline(always)]
    fn index(&self, at: i32, axis: usize) -> usize {
        let size = self.size[axis] as i32;
        match self.wrap {
            TextureWrapMode::ClampToEdge => at.clamp(0, size - 1) as usize,
            TextureWrapMode::Repeat => at.rem_euclid(size) as usize,
            TextureWrapMode::MirroredRepeat => {
                let at = at.rem_euclid(2 * size);
                at.min(2 * size - 1 - at) as usize
            }
        }
    }

    /// The colour at `u`, `v`, in texels.
    #[inline(always)]
    fn at(&self, u: f32, v: f32) -> u32 {
        let texel = |x: i32, y: i32| self.pixels[self.index(y, 1) * self.size[0] + self.index(x, 0)];
        if self.nearest {
            return texel(u.floor() as i32, v.floor() as i32);
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (u.floor(), v.floor());
        let (right, down) = (((u - x) * 256.0) as u32, ((v - y) * 256.0) as u32);
        let (x, y) = (x as i32, y as i32);
        let above = between(texel(x, y), texel(x + 1, y), right);
        if down == 0 {
            return above;
        }
        between(above, between(texel(x, y + 1), texel(x + 1, y + 1), right), down)
    }
}

fn mixed(hash: u64, value: u64) -> u64 {
    (hash.rotate_left(23) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

impl Triangle {
    fn hash(&self, version: u64) -> u64 {
        let mut hash = mixed(0x5bd1, version);
        for corner in &self.corners {
            let [r, g, b, a] = corner.color.map(|part| part as u8);
            for (x, y) in [
                (corner.at[0].to_bits(), corner.at[1].to_bits()),
                (corner.uv[0].to_bits(), corner.uv[1].to_bits()),
                (pack([r, g, b, a]), 0),
            ] {
                hash = mixed(hash, u64::from(x) << 32 | u64::from(y));
            }
        }
        for side in self.room {
            hash = mixed(hash, side as u64);
        }
        hash
    }

    /// Draws what lies in the tile at `left`, `top` into `tile`.
    fn draw(&self, texture: &Texture, tile: &mut [u32], left: i32, top: i32) {
        let side = TILE as i32;
        let [x0, y0, x1, y1] = [
            self.room[0].max(left),
            self.room[1].max(top),
            self.room[2].min(left + side),
            self.room[3].min(top + side),
        ];
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let mut corners = self.corners;
        let fixed = |corner: &Corner| corner.at.map(|v| (f64::from(v) * SUB as f64).round() as i64);
        let area = |c: &[Corner; 3]| {
            let [a, b, c] = [fixed(&c[0]), fixed(&c[1]), fixed(&c[2])];
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let mut whole = area(&corners);
        if whole == 0 {
            return;
        }
        if whole < 0 {
            corners.swap(1, 2);
            whole = -whole;
        }
        let points = [fixed(&corners[0]), fixed(&corners[1]), fixed(&corners[2])];
        // How a value changes from pixel to pixel, across and down, and what it is at the middle of (x0, y0).
        let slope = |of: &dyn Fn(&Corner) -> f32| {
            let [a, b, c] = [of(&corners[0]), of(&corners[1]), of(&corners[2])].map(f64::from);
            let [p, q, r] = points.map(|p| p.map(|v| v as f64 / SUB as f64));
            let size = whole as f64 / (SUB * SUB) as f64;
            let across = ((b - a) * (r[1] - p[1]) - (c - a) * (q[1] - p[1])) / size;
            let down = ((c - a) * (q[0] - p[0]) - (b - a) * (r[0] - p[0])) / size;
            let first = a + across * (f64::from(x0) + 0.5 - p[0]) + down * (f64::from(y0) + 0.5 - p[1]);
            (first, across, down)
        };
        let textured = self.flat.is_none().then(|| (slope(&|c| c.uv[0]), slope(&|c| c.uv[1])));
        let colored =
            (self.flat.is_none() && !self.even).then(|| [0, 1, 2, 3].map(|part| slope(&move |c| c.color[part])));
        let tint = pack(corners[0].color.map(|part| part as u8));
        for y in y0..y1 {
            // The pixels of the row whose middle lies inside; one on an edge belongs to one of its two triangles.
            let middle = i64::from(y) * SUB + SUB / 2;
            let (mut from, mut to) = (i64::from(x0), i64::from(x1));
            for i in 0..3 {
                let (a, b) = (points[i], points[(i + 1) % 3]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let ours = dy < 0 || (dy == 0 && dx > 0);
                let c = dx * (middle - a[1]) + dy * a[0] - i64::from(!ours);
                if dy == 0 {
                    if c < 0 {
                        to = from;
                    }
                } else if dy > 0 {
                    to = to.min((c.div_euclid(dy) - SUB / 2).div_euclid(SUB) + 1);
                } else {
                    let least = -c.div_euclid(-dy);
                    from = from.max(-(-(least - SUB / 2)).div_euclid(SUB));
                }
            }
            if from >= to {
                continue;
            }
            let start = (y - top) as usize * TILE;
            let row = &mut tile[start + (from - i64::from(left)) as usize..start + (to - i64::from(left)) as usize];
            if let Some(color) = self.flat {
                if color >> 24 == 255 {
                    row.fill(color);
                } else {
                    row.iter_mut().for_each(|pixel| *pixel = over(*pixel, color));
                }
                continue;
            }
            let (skip, line) = ((from - i64::from(x0)) as f64, f64::from(y - y0));
            let begin = |(first, across, down): (f64, f64, f64)| (first + across * skip + down * line, across);
            let Some((u, v)) = textured else { continue };
            let ((u, du), (v, dv)) = (begin(u), begin(v));
            if let Some(colored) = colored {
                let parts = colored.map(begin).map(|(first, by)| (first as f32, by as f32));
                let (u, du, v, dv) = (u as f32, du as f32, v as f32, dv as f32);
                let same = (du == 0.0 && dv == 0.0).then(|| texture.at(u, v));
                for (i, pixel) in row.iter_mut().enumerate() {
                    let i = i as f32;
                    let texel = same.unwrap_or_else(|| texture.at(u + du * i, v + dv * i));
                    let color = pack(parts.map(|(first, by)| (first + by * i + 0.5) as u8));
                    *pixel = over(*pixel, if texel == u32::MAX { color } else { times(color, texel) });
                }
                continue;
            }
            // Text and pictures mostly lie texel on pixel.
            let near = |v: f64| (v - v.round()).abs() < 1.0 / 128.0;
            let (x, line) = ((u - 0.5).round() as i64, (v - 0.5).round() as i64);
            let inside =
                x >= 0 && line >= 0 && x as usize + row.len() <= texture.size[0] && (line as usize) < texture.size[1];
            if inside && (du - 1.0).abs() < 1e-4 && dv.abs() < 1e-4 && near(u - 0.5) && near(v - 0.5) {
                let first = line as usize * texture.size[0] + x as usize;
                let texels = &texture.pixels[first..first + row.len()];
                if tint == u32::MAX {
                    row.iter_mut().zip(texels).for_each(|(pixel, texel)| *pixel = over(*pixel, *texel));
                } else {
                    for (pixel, texel) in row.iter_mut().zip(texels) {
                        if *texel != 0 {
                            *pixel = over(*pixel, times(tint, *texel));
                        }
                    }
                }
                continue;
            }
            let (u, du, v, dv) = (u as f32, du as f32, v as f32, dv as f32);
            for (i, pixel) in row.iter_mut().enumerate() {
                let texel = texture.at(u + du * i as f32, v + dv * i as f32);
                *pixel = over(*pixel, if tint == u32::MAX { texel } else { times(tint, texel) });
            }
        }
    }
}

impl Canvas {
    fn learn(&mut self, frame: &mut plain::Frame<'_>) {
        for (id, deltas) in frame.textures.set.drain() {
            for delta in deltas {
                let ImageData::Color(image) = &delta.image;
                let pixels = image.pixels().iter().map(|color| pack(color.to_array()));
                self.versions += 1;
                match (delta.pos, self.textures.get_mut(&id)) {
                    (Some([x, y]), Some(texture)) => {
                        let wide = image.resolution()[0];
                        let pixels: Vec<u32> = pixels.collect();
                        for (row, line) in pixels.chunks_exact(wide.max(1)).enumerate() {
                            let first = (y + row) * texture.size[0] + x;
                            texture.pixels[first..first + wide].copy_from_slice(line);
                        }
                        // New letters go where none was shown yet.
                        if id != TextureId::default() {
                            texture.version = self.versions;
                        }
                    }
                    (Some(_), None) => {}
                    (None, _) => {
                        let texture = Texture {
                            size: image.resolution(),
                            pixels: pixels.collect(),
                            nearest: delta.options.magnification == TextureFilter::Nearest,
                            wrap: delta.options.wrap_mode,
                            version: self.versions,
                        };
                        self.textures.insert(id, texture);
                    }
                }
            }
        }
    }

    fn triangles(&self, primitives: &[ClippedPrimitive], scale: f32, size: [usize; 2]) -> Vec<Triangle> {
        let mut all = Vec::new();
        for ClippedPrimitive { clip_rect, primitive } in primitives {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let Some(texture) = self.textures.get(&mesh.texture_id).filter(|texture| !texture.pixels.is_empty()) else {
                continue;
            };
            let edge = |v: f32, limit: usize| ((v * scale).round() as i32).clamp(0, limit as i32);
            let clip = [
                edge(clip_rect.min.x, size[0]),
                edge(clip_rect.min.y, size[1]),
                edge(clip_rect.max.x, size[0]),
                edge(clip_rect.max.y, size[1]),
            ];
            let [wide, high] = texture.size.map(|v| v as f32);
            for face in mesh.indices.as_chunks::<3>().0 {
                let Some(vertices) = face
                    .iter()
                    .map(|index| mesh.vertices.get(*index as usize))
                    .collect::<Option<Vec<_>>>()
                    .and_then(|list| <[_; 3]>::try_from(list).ok())
                else {
                    continue;
                };
                let corners = vertices.map(|vertex| Corner {
                    at: [vertex.pos.x * scale, vertex.pos.y * scale],
                    uv: [vertex.uv.x * wide, vertex.uv.y * high],
                    color: vertex.color.to_array().map(f32::from),
                });
                if corners.iter().any(|corner| !corner.at.iter().all(|v| v.abs() < 1e6)) {
                    continue;
                }
                let least = |axis: usize| corners.iter().map(|c| c.at[axis]).fold(f32::MAX, f32::min).floor() as i32;
                let most = |axis: usize| corners.iter().map(|c| c.at[axis]).fold(f32::MIN, f32::max).ceil() as i32;
                let room = [least(0).max(clip[0]), least(1).max(clip[1]), most(0).min(clip[2]), most(1).min(clip[3])];
                if room[0] >= room[2] || room[1] >= room[3] {
                    continue;
                }
                let even = vertices.iter().all(|vertex| vertex.color == vertices[0].color);
                let flat = (even && vertices.iter().all(|vertex| vertex.uv == vertices[0].uv))
                    .then(|| times(pack(vertices[0].color.to_array()), texture.at(corners[0].uv[0], corners[0].uv[1])));
                if flat == Some(0) {
                    continue;
                }
                all.push(Triangle { corners, texture: mesh.texture_id, room, flat, even });
            }
        }
        all
    }
}

impl plain::Canvas for Canvas {
    fn paint(&mut self, mut frame: plain::Frame<'_>) -> Option<&[u8]> {
        self.learn(&mut frame);
        let size = frame.size.map(|v| v as usize);
        if size.contains(&0) {
            return None;
        }
        let triangles = self.triangles(frame.primitives, frame.pixels_per_point, size);
        let textures = &self.textures;
        let picture = self.pictures.entry(frame.viewport).or_default();
        let [across, down] = size.map(|v| v.div_ceil(TILE));
        if picture.size != size {
            *picture = Picture { size, pixels: vec![0; size[0] * size[1]], tiles: vec![0; across * down] };
        }
        let clear = pack(frame.clear.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8));
        let mut hashes = vec![mixed(1, u64::from(clear) << 1 | u64::from(frame.bgra)); across * down];
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); across * down];
        for (index, triangle) in triangles.iter().enumerate() {
            let hash = triangle.hash(textures.get(&triangle.texture).map_or(0, |texture| texture.version));
            let [x0, y0, x1, y1] = triangle.room.map(|v| v as usize);
            for y in y0 / TILE..=(y1 - 1) / TILE {
                for x in x0 / TILE..=(x1 - 1) / TILE {
                    let at = y * across + x;
                    hashes[at] = mixed(hashes[at], hash);
                    lists[at].push(index as u32);
                }
            }
        }
        let again = frame.again || frame.window.is_some_and(show::torn);
        let due: Vec<usize> = (0..hashes.len()).filter(|at| hashes[*at] != picture.tiles[*at]).collect();
        picture.tiles = hashes;
        if due.is_empty() {
            if !again {
                return None;
            }
            if let Some(window) = frame.window {
                show::put(window, &picture.pixels, size, &[[0, 0, size[0], size[1]]]);
            }
            return Some(bytes(&picture.pixels));
        }
        let draw = |at: usize| {
            let mut tile = vec![clear; TILE * TILE];
            let (left, top) = ((at % across * TILE) as i32, (at / across * TILE) as i32);
            for index in &lists[at] {
                let triangle = &triangles[*index as usize];
                if let Some(texture) = textures.get(&triangle.texture) {
                    triangle.draw(texture, &mut tile, left, top);
                }
            }
            if frame.bgra {
                for pixel in &mut tile {
                    *pixel = (*pixel & 0xff00_ff00) | ((*pixel & 0xff) << 16) | ((*pixel >> 16) & 0xff);
                }
            }
            tile
        };
        let free = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, HANDS);
        let hands = due.len().div_ceil(EACH).min(free);
        let tiles: Vec<Vec<u32>> = if hands < 2 {
            due.iter().map(|at| draw(*at)).collect()
        } else {
            std::thread::scope(|scope| {
                let work: Vec<_> = due
                    .chunks(due.len().div_ceil(hands))
                    .map(|part| scope.spawn(|| part.iter().map(|at| draw(*at)).collect::<Vec<_>>()))
                    .collect();
                work.into_iter().flat_map(|part| part.join().unwrap_or_default()).collect()
            })
        };
        for (at, tile) in due.iter().zip(tiles) {
            let (left, top) = (at % across * TILE, at / across * TILE);
            let wide = TILE.min(size[0] - left);
            for (row, line) in tile.as_chunks::<TILE>().0.iter().take(size[1] - top).enumerate() {
                let first = (top + row) * size[0] + left;
                picture.pixels[first..first + wide].copy_from_slice(&line[..wide]);
            }
        }
        if let Some(window) = frame.window {
            let parts = if again { vec![[0, 0, size[0], size[1]]] } else { runs(&due, across, size) };
            show::put(window, &picture.pixels, size, &parts);
        }
        for id in frame.textures.free.drain() {
            self.textures.remove(&id);
        }
        Some(bytes(&picture.pixels))
    }

    fn keep(&mut self, viewports: &ViewportIdSet) {
        self.pictures.retain(|id, _| viewports.contains(id));
    }
}

/// The tiles `due` as parts of the picture (left, top, right, bottom), those side by side as one.
fn runs(due: &[usize], across: usize, size: [usize; 2]) -> Vec<[usize; 4]> {
    let mut parts: Vec<[usize; 4]> = Vec::new();
    for at in due {
        let (left, top) = (at % across * TILE, at / across * TILE);
        let right = (left + TILE).min(size[0]);
        match parts.last_mut() {
            Some(last) if last[1] == top && last[2] == left => last[2] = right,
            _ => parts.push([left, top, right, (top + TILE).min(size[1])]),
        }
    }
    parts
}

/// Puts a picture into a window without the software renderer, which takes as long for the copy as for a drawing.
#[cfg(windows)]
mod show {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetUpdateRect, ReleaseDC, SetDIBitsToDevice,
    };

    /// Has Windows asked for the content of the window again?
    pub(super) fn torn(window: isize) -> bool {
        // SAFETY: a plain question about a window of this thread; without a place for it no rectangle is written.
        unsafe { GetUpdateRect(window as HWND, std::ptr::null_mut(), 0) != 0 }
    }

    /// Copies `parts` (left, top, right, bottom) of the picture to the same places of the window.
    pub(super) fn put(window: isize, pixels: &[u32], size: [usize; 2], parts: &[[usize; 4]]) {
        if pixels.len() < size[0] * size[1] {
            return;
        }
        // SAFETY: the context is given back below; each part lies within the picture, whose rows from `top` on are
        // what the header describes.
        unsafe {
            let screen = GetDC(window as HWND);
            if screen.is_null() {
                return;
            }
            for &[left, top, right, bottom] in parts {
                let (wide, high) = (right.min(size[0]) - left, bottom.min(size[1]) - top);
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size[0] as i32,
                        // From the top down.
                        biHeight: -(high as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    },
                    ..std::mem::zeroed()
                };
                let rows = pixels[top * size[0]..].as_ptr().cast();
                let (x, y, w, h) = (left as i32, top as i32, wide as u32, high as u32);
                SetDIBitsToDevice(screen, x, y, w, h, x, 0, 0, h, rows, &raw const info, DIB_RGB_COLORS);
            }
            ReleaseDC(window as HWND, screen);
        }
    }
}

#[cfg(not(windows))]
mod show {
    pub(super) fn torn(_: isize) -> bool {
        false
    }

    pub(super) fn put(_: isize, _: &[u32], _: [usize; 2], _: &[[usize; 4]]) {}
}

fn bytes(pixels: &[u32]) -> &[u8] {
    // SAFETY: every bit pattern of a u32 is four valid bytes, and the slice covers exactly the same memory.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), std::mem::size_of_val(pixels)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui_wgpu::plain::Canvas as _;
    use egui::epaint::textures::TexturesDelta;
    use egui::epaint::{ImageDelta, Mesh};
    use egui::{Color32, ColorImage, Pos2, Rect, TextureOptions, pos2, vec2};

    const SIZE: usize = 200;

    struct Test {
        canvas: Canvas,
        delta: TexturesDelta,
    }

    impl Test {
        fn new() -> Test {
            let mut delta = TexturesDelta::default();
            let white = ColorImage::filled([2, 2], Color32::WHITE);
            delta.set.entry(TextureId::default()).or_default().push(ImageDelta::full(white, TextureOptions::LINEAR));
            Test { canvas: Canvas::default(), delta }
        }

        fn paint(&mut self, meshes: Vec<Mesh>) -> Option<Vec<u32>> {
            let clip_rect = Rect::from_min_size(Pos2::ZERO, vec2(SIZE as f32, SIZE as f32));
            let primitives: Vec<ClippedPrimitive> = meshes
                .into_iter()
                .map(|mesh| ClippedPrimitive { clip_rect, primitive: Primitive::Mesh(mesh) })
                .collect();
            let frame = plain::Frame {
                viewport: ViewportId::ROOT,
                size: [SIZE as u32; 2],
                pixels_per_point: 1.0,
                clear: [0.0, 0.0, 0.0, 1.0],
                primitives: &primitives,
                textures: &mut self.delta,
                bgra: false,
                again: false,
                window: None,
            };
            let drawn = self.canvas.paint(frame)?;
            Some(drawn.as_chunks::<4>().0.iter().map(|part| u32::from_le_bytes(*part)).collect())
        }
    }

    fn filled(rect: Rect, color: Color32) -> Mesh {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(rect, color);
        mesh
    }

    #[test]
    fn a_rectangle_covers_its_pixels_once_and_no_others() {
        let mut test = Test::new();
        let half = Color32::from_rgba_premultiplied(100, 50, 0, 128);
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(150.0, 90.0));
        let drawn = test.paint(vec![filled(rect, half)]).expect("the first frame is drawn");
        for y in 0..SIZE {
            for x in 0..SIZE {
                let inside = (10..150).contains(&x) && (20..90).contains(&y);
                let want = if inside { [100, 50, 0, 255] } else { [0, 0, 0, 255] };
                assert_eq!(drawn[y * SIZE + x].to_le_bytes(), want, "{x} {y}: the seam of both triangles is no line");
            }
        }
    }

    #[test]
    fn a_frame_that_shows_the_same_draws_nothing() {
        let mut test = Test::new();
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(150.0, 90.0));
        assert!(test.paint(vec![filled(rect, Color32::RED)]).is_some());
        assert!(test.paint(vec![filled(rect, Color32::RED)]).is_none(), "nothing changed");
        let drawn = test.paint(vec![filled(rect, Color32::GREEN)]).expect("another colour is drawn");
        assert_eq!(drawn[30 * SIZE + 30], pack([0, 255, 0, 255]));
        let drawn = test.paint(Vec::new()).expect("what is gone is wiped out");
        assert_eq!(drawn[30 * SIZE + 30], pack([0, 0, 0, 255]));
    }

    #[test]
    fn a_picture_that_changes_is_drawn_again_texel_on_pixel() {
        let mut test = Test::new();
        let id = TextureId::Managed(7);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shown = || {
            let mut mesh = Mesh::with_texture(id);
            mesh.add_rect_with_uv(Rect::from_min_size(pos2(5.0, 6.0), vec2(4.0, 4.0)), whole, Color32::WHITE);
            vec![mesh]
        };
        for shift in [0u8, 40] {
            let pixels: Vec<Color32> = (0..16).map(|i| Color32::from_rgb(i * 10 + shift, 3, 200)).collect();
            let image = ColorImage::new([4, 4], pixels.clone());
            test.delta.set.entry(id).or_default().push(ImageDelta::full(image, TextureOptions::LINEAR));
            let drawn = test.paint(shown()).expect("drawn");
            for (i, color) in pixels.iter().enumerate() {
                assert_eq!(drawn[(6 + i / 4) * SIZE + 5 + i % 4], pack(color.to_array()), "{i}");
            }
        }
    }

    #[test]
    fn tiles_side_by_side_go_into_the_window_as_one() {
        let parts = runs(&[0, 1, 3, 5, 7], 4, [250, 100]);
        assert_eq!(parts, [[0, 0, 128, 64], [192, 0, 250, 64], [64, 64, 128, 100], [192, 64, 250, 100]]);
    }

    #[test]
    fn light_that_is_added_stays_within_its_part() {
        let glow = pack([200, 10, 255, 0]);
        assert_eq!(over(pack([100, 20, 30, 255]), glow), pack([255, 30, 255, 255]));
        assert_eq!(over(pack([100, 20, 30, 255]), 0), pack([100, 20, 30, 255]));
        assert_eq!(over(pack([100, 20, 30, 255]), pack([1, 2, 3, 255])), pack([1, 2, 3, 255]));
    }
}
