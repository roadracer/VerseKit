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

//! A model of the desk drawn by the processor, for windows without a graphics card: the same as `solid.wgsl` draws,
//! four samples a pixel. It takes a moment, so it is done beside the window and only when the picture changes.

use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{Color32, ColorImage};

use super::solid::{Mesh, STRIDE};

type V3 = [f32; 3];

/// Samples across and down in a pixel, for a model that stands still.
pub const FINE: usize = 2;
/// No more threads than this draw at once, so the game keeps the rest.
const HANDS: usize = 4;
/// The rows of pixels drawn as one piece of work.
const BAND: usize = 24;

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn mix(a: V3, b: V3, part: f32) -> V3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}

fn soft(v: f32) -> f32 {
    let t = (v * 2.4 + 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn part_of(b: V3) -> usize {
    let (x, y) = (b[0], b[1] * 0.5);
    let a = x.abs();
    let z = ((y - 0.6) / 0.15).clamp(0.0, 1.0);
    match () {
        () if y > 0.86 && a < 0.38 => 0,
        () if y > 0.42 && a > 0.67 - 0.17 * z => 3 - usize::from(x < 0.0),
        () if y < 0.5 => 5 - usize::from(x < 0.0),
        () => 1,
    }
}

/// What the shader reads, in its order.
struct Scene<'a>(&'a [f32]);

impl Scene<'_> {
    fn three(&self, row: usize) -> V3 {
        [self.0[row * 4], self.0[row * 4 + 1], self.0[row * 4 + 2]]
    }

    fn four(&self, row: usize) -> [f32; 4] {
        [self.0[row * 4], self.0[row * 4 + 1], self.0[row * 4 + 2], self.0[row * 4 + 3]]
    }
}

/// A point of the model: its place in samples with its depth, where on the model it is, and its normal.
#[derive(Clone, Copy, Default)]
struct Point {
    x: f32,
    y: f32,
    near: f32,
    at: V3,
    normal: V3,
    /// Its colour, where that is not worked out for every sample.
    color: [f32; 4],
}

fn points(mesh: &Mesh, scene: &Scene<'_>, size: [f32; 2], quick: bool) -> Vec<Point> {
    let rows = [scene.three(0), scene.three(1), scene.three(2)];
    let [lift, pivot, k] = [scene.0[3], scene.0[7], scene.0[11]];
    let (half, room, tilt) = (scene.four(3), scene.four(4), scene.four(5));
    let read = |at: &[u8]| f32::from_le_bytes([at[0], at[1], at[2], at[3]]);
    mesh.points
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .map(|raw| {
            let mut p = [read(&raw[0..]), read(&raw[4..]) + lift, read(&raw[8..])];
            let at = [p[0] / half[0], p[1] / half[1], p[2] / half[2]];
            p[1] -= pivot;
            let mut p = rows.map(|row| dot(row, p));
            p[1] += pivot;
            let normal: V3 = std::array::from_fn(|i| (f32::from(raw[12 + i] as i8) / 127.0).max(-1.0));
            let normal = rows.map(|row| dot(row, normal));
            let (x, y) = (room[2] + p[0] * k, room[3] - p[1] * k * tilt[0] + p[2] * k * tilt[1]);
            let near = -(p[2] * tilt[0] + p[1] * tilt[1]) / 40.0 - 0.0025 * half[3];
            Point {
                x: x / room[0] * size[0],
                y: y / room[1] * size[1],
                near: near * 0.5 + 0.5,
                at,
                normal,
                color: if quick { shade(scene, at, normal) } else { [0.0; 4] },
            }
        })
        .collect()
}

fn shade(scene: &Scene<'_>, q: V3, normal: V3) -> [f32; 4] {
    let tilt = scene.four(5);
    let sides = (tilt[3] + 0.5) as i32;
    let (mut hot, mut all) = (scene.three(8), tilt[2]);
    if sides == 6 {
        hot = scene.three(11 + part_of(q));
        all = if hot.iter().any(|part| *part > 0.01) { 1.0 } else { 0.0 };
    }
    let back = soft(q[2]);
    let side = soft(q[0].abs() * 1.25 - q[2].abs());
    let r = soft(q[0] * 3.0);
    let m = match sides {
        4 => [(1.0 - side) * (1.0 - back), (1.0 - side) * back, side * (1.0 - r), side * r],
        2 => [1.0 - back, back, 0.0, 0.0],
        _ => [0.0; 4],
    };
    let sum = |by: [f32; 4]| (0..4).map(|i| m[i] * by[i]).sum::<f32>();
    let h = (sum(scene.four(6)).max(sum(scene.four(7))) + all).clamp(0.0, 1.0);
    let long = dot(normal, normal).sqrt();
    let n = if long > 0.05 { normal.map(|v| v / long) } else { [0.0, 0.4, 0.9] };
    let f = dot(n, [0.0, tilt[1], tilt[0]]).abs();
    let up = n[1] * 0.5 + 0.5;
    let rim = (1.0 - f).clamp(0.0, 1.0).powf(2.2);
    let (tint, edge) = (scene.three(9), scene.three(10));
    if scene.0[15] > 0.5 {
        let c = mix(mix(edge, [1.0; 3], 0.55), hot, h * 0.85);
        let cover = 0.1 + 0.3 * up * up + 0.1 * h;
        return [c[0] * cover, c[1] * cover, c[2] * cover, cover];
    }
    let c = mix(tint.map(|v| v * 0.15), tint.map(|v| v * 0.6), up * 0.75 + f * 0.2);
    let c: V3 = std::array::from_fn(|i| c[i] + edge[i] * rim * 0.55);
    let hot = hot.map(|v| v * (0.22 + 0.6 * up * up + 0.7 * rim));
    let c = mix(c, hot, h * if sides == 6 { 0.9 } else { 0.66 });
    [c[0] * 0.93, c[1] * 0.93, c[2] * 0.93, 0.93]
}

/// The rows `top..top + high` of the picture, in samples, from the column `left` on.
struct Board {
    left: usize,
    top: usize,
    wide: usize,
    high: usize,
    colors: Vec<[f32; 4]>,
    depth: Vec<f32>,
    /// The face nearest to the eye that has no colour yet.
    front: Vec<u32>,
}

const NONE: u32 = u32::MAX;

/// A part of the model where it stands in the picture.
struct Part<'a> {
    mesh: &'a Mesh,
    faces: Scene<'a>,
    lines: Scene<'a>,
    face_points: Vec<Point>,
    line_points: Vec<Point>,
    /// Which faces and which lines touch each band.
    in_band: Vec<(Vec<u32>, Vec<u32>)>,
}

fn corners(faces: &[u32], points: &[Point], index: u32) -> [Point; 3] {
    [0, 1, 2].map(|i| points[faces[index as usize * 3 + i] as usize])
}

/// How much of the second and the third corner a place has.
fn shares([a, b, c]: &[Point; 3], x: f32, y: f32) -> (f32, f32) {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let v = ((x - a.x) * (c.y - a.y) - (y - a.y) * (c.x - a.x)) / area;
    let w = ((b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)) / area;
    (v, w)
}

/// The samples of `from..to` whose middle lies between the least and the most of `v`.
fn span(v: [f32; 3], from: usize, to: usize) -> (usize, usize) {
    let least = v.iter().copied().fold(f32::MAX, f32::min);
    let most = v.iter().copied().fold(f32::MIN, f32::max);
    ((least - 0.5).ceil().max(from as f32) as usize, ((most - 0.5).floor() + 1.0).clamp(0.0, to as f32) as usize)
}

impl Board {
    fn new([left, right]: [usize; 2], [top, bottom]: [usize; 2]) -> Board {
        let (wide, high) = (right - left, bottom - top);
        let size = wide * high;
        let (colors, depth, front) = (vec![[0.0; 4]; size], vec![1.0; size], vec![NONE; size]);
        Board { left, top, wide, high, colors, depth, front }
    }

    /// Finds the face nearest to the eye for every sample.
    fn cover(&mut self, faces: &[u32], points: &[Point], which: impl Iterator<Item = u32>) {
        for index in which {
            let [a, b, c] = corners(faces, points, index);
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if area.abs() < 1e-6 || !area.is_finite() {
                continue;
            }
            let (x0, x1) = span([a.x, b.x, c.x], self.left, self.left + self.wide);
            let (y0, y1) = span([a.y, b.y, c.y], self.top, self.top + self.high);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            // How the shares change from one sample to the next.
            let (v_x, v_y) = ((c.y - a.y) / area, (a.x - c.x) / area);
            let (w_x, w_y) = ((a.y - b.y) / area, (b.x - a.x) / area);
            let (near_x, near_y) =
                (v_x * (b.near - a.near) + w_x * (c.near - a.near), v_y * (b.near - a.near) + w_y * (c.near - a.near));
            let across = x0 as f32 + 0.5 - a.x;
            for y in y0..y1 {
                let down = y as f32 + 0.5 - a.y;
                let (v, w) = (across * v_x + down * v_y, across * w_x + down * w_y);
                // The samples of the row that lie inside, counted from the first one.
                let (mut from, mut to) = (0.0f32, (x1 - x0 - 1) as f32);
                for (first, by) in [(v, v_x), (w, w_x), (1.0 - v - w, -v_x - w_x)] {
                    if by > 0.0 {
                        from = from.max((-first / by).ceil());
                    } else if by < 0.0 {
                        to = to.min((-first / by).floor());
                    } else if first < 0.0 {
                        to = -1.0;
                    }
                }
                if from > to {
                    continue;
                }
                let (from, to) = (from as usize, to as usize + 1);
                let near = a.near + across * near_x + down * near_y;
                let row = (y - self.top) * self.wide + x0 - self.left;
                let depth = &mut self.depth[row + from..row + to];
                for ((step, depth), front) in (from..to).zip(depth).zip(&mut self.front[row + from..row + to]) {
                    let near = near + step as f32 * near_x;
                    if near >= 0.0 && near <= *depth {
                        *depth = near;
                        *front = index;
                    }
                }
            }
        }
    }

    fn faces(&mut self, part: &Part<'_>, band: usize, quick: bool) {
        self.cover(&part.mesh.faces, &part.face_points, part.in_band[band].0.iter().copied());
        // Only what is seen gets a colour.
        for at in 0..self.front.len() {
            if self.front[at] == NONE {
                continue;
            }
            let face = corners(&part.mesh.faces, &part.face_points, std::mem::replace(&mut self.front[at], NONE));
            let (x, y) = (self.left + at % self.wide, self.top + at / self.wide);
            let (v, w) = shares(&face, x as f32 + 0.5, y as f32 + 0.5);
            let [a, b, c] = face;
            if quick {
                self.colors[at] = std::array::from_fn(|i| (1.0 - v - w) * a.color[i] + v * b.color[i] + w * c.color[i]);
                continue;
            }
            let mid = |a: V3, b: V3, c: V3| std::array::from_fn(|i| (1.0 - v - w) * a[i] + v * b[i] + w * c[i]);
            self.colors[at] = shade(&part.faces, mid(a.at, b.at, c.at), mid(a.normal, b.normal, c.normal));
        }
    }

    fn lines(&mut self, part: &Part<'_>, band: usize, fine: usize, quick: bool) {
        for index in &part.in_band[band].1 {
            let [a, b] = [0, 1].map(|end| part.line_points[part.mesh.lines[*index as usize * 2 + end] as usize]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let flat = dx.abs() >= dy.abs();
            let (from, to, long) = if flat { (a.x, b.x, dx) } else { (a.y, b.y, dy) };
            if long.abs() < 1e-3 || !long.is_finite() {
                continue;
            }
            let (least, limit) =
                if flat { (self.left, self.left + self.wide) } else { (self.top, self.top + self.high) };
            let first = (from.min(to) - 0.5).ceil().max(least as f32) as usize;
            let last = ((from.max(to) - 0.5).ceil()).clamp(0.0, limit as f32) as usize;
            for step in first..last {
                let share = (step as f32 + 0.5 - from) / long;
                let across = if flat { a.y + dy * share } else { a.x + dx * share };
                let near = a.near + (b.near - a.near) * share;
                if !(0.0..=1.0).contains(&near) {
                    continue;
                }
                let start = (across - fine as f32 / 2.0 + 0.5).floor();
                let mut color = None;
                for beside in 0..fine {
                    let at = start + beside as f32;
                    let (x, y) = if flat { (step as f32, at) } else { (at, step as f32) };
                    let (x, y) = (x - self.left as f32, y - self.top as f32);
                    if x < 0.0 || y < 0.0 || x >= self.wide as f32 || y >= self.high as f32 {
                        continue;
                    }
                    let index = y as usize * self.wide + x as usize;
                    if near <= self.depth[index] {
                        let color = *color.get_or_insert_with(|| {
                            if quick {
                                return a.color;
                            }
                            shade(&part.lines, mix(a.at, b.at, share), mix(a.normal, b.normal, share))
                        });
                        let under = self.colors[index];
                        self.colors[index] = std::array::from_fn(|i| color[i] + under[i] * (1.0 - color[3]));
                    }
                }
            }
        }
    }
}

/// Does `work` for every number below `count` with a few threads; the results in order.
fn shared<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, HANDS);
    let next = AtomicUsize::new(0);
    let one = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= count {
                return done;
            }
            done.push((at, work(at)));
        }
    };
    let mut all = std::thread::scope(|scope| {
        let others: Vec<_> = (1..hands).map(|_| scope.spawn(one)).collect();
        let mut all = one();
        others.into_iter().for_each(|other| all.extend(other.join().unwrap_or_default()));
        all
    });
    all.sort_unstable_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, done)| done).collect()
}

/// Which `faces` between the points `at` can be seen from anywhere outside. Many models have rooms inside.
pub fn seen(at: &[V3], faces: &[u32]) -> Vec<bool> {
    const SIDE: usize = 420;
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for p in at {
        for axis in 0..3 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    }
    let middle: V3 = std::array::from_fn(|i| (low[i] + high[i]) / 2.0);
    let size: V3 = std::array::from_fn(|i| high[i] - low[i]);
    let long = dot(size, size).sqrt().max(1e-6);
    // From all around at three heights, from above and from below.
    let quarter = std::f32::consts::FRAC_PI_2;
    let around = (0..36).map(|i| ((i % 12) as f32 * quarter / 3.0, (i / 12) as f32 * quarter / 2.0 - quarter / 2.0));
    let views: Vec<(f32, f32)> = around.chain([(0.0, quarter), (0.0, -quarter)]).collect();
    let found = shared(views.len(), |view| {
        let ((s, c), (up, flat)) = (views[view].0.sin_cos(), views[view].1.sin_cos());
        let points: Vec<Point> = at
            .iter()
            .map(|p| {
                let p: V3 = std::array::from_fn(|i| (p[i] - middle[i]) / long);
                let (x, z) = (p[0] * c + p[2] * s, p[2] * c - p[0] * s);
                let (y, z) = (p[1] * flat - z * up, z * flat + p[1] * up);
                let place = |v: f32| (v + 0.5) * SIDE as f32;
                Point { x: place(x), y: place(y), near: 0.5 - z * 0.9, ..Point::default() }
            })
            .collect();
        let mut board = Board::new([0, SIDE], [0, SIDE]);
        board.cover(faces, &points, 0..faces.len() as u32 / 3);
        board.front.retain(|face| *face != NONE);
        board.front.sort_unstable();
        board.front.dedup();
        board.front
    });
    let mut seen = vec![false; faces.len() / 3];
    found.into_iter().flatten().for_each(|face| seen[face as usize] = true);
    seen
}

/// The parts of a model, each with what the shader reads for its faces and for its lines, as `pixels`; with `fine` ×
/// `fine` samples a pixel. With a single one the light is worked out for the points of the model only.
pub fn picture(parts: &[(&Mesh, Vec<f32>, Vec<f32>)], pixels: [u32; 2], fine: usize) -> ColorImage {
    let size = pixels.map(|v| v as usize);
    let room = size.map(|v| (v * fine) as f32);
    let quick = fine == 1;
    let points: Vec<Vec<Point>> = shared(parts.len() * 2, |at| {
        let (mesh, faces, lines) = &parts[at / 2];
        points(mesh, &Scene(if at % 2 == 0 { faces } else { lines }), room, quick)
    });
    // Only the place the model takes is drawn.
    let (mut low, mut most) = ([f32::MAX; 2], [f32::MIN; 2]);
    for point in points.iter().flatten().filter(|point| point.x.is_finite() && point.y.is_finite()) {
        for (axis, v) in [point.x, point.y].into_iter().enumerate() {
            low[axis] = low[axis].min(v);
            most[axis] = most[axis].max(v);
        }
    }
    let mut image = vec![Color32::TRANSPARENT; size[0] * size[1]];
    let edge = |axis: usize| {
        let least = ((low[axis] / fine as f32).floor() - 2.0).clamp(0.0, size[axis] as f32) as usize;
        let end = ((most[axis] / fine as f32).ceil() + 2.0).clamp(0.0, size[axis] as f32) as usize;
        [least, end]
    };
    let ([left, right], [top, bottom]) = (edge(0), edge(1));
    if left >= right || top >= bottom {
        return ColorImage::new(size, image);
    }
    let bands = (bottom - top).div_ceil(BAND);
    let touched = |low: f32, high: f32| {
        let band = |v: f32| ((v / fine as f32 - top as f32) / BAND as f32).floor();
        let (first, last) = (band(low - 1.5).max(0.0), band(high + 1.5));
        if last < first { 0..0 } else { first as usize..(last as usize + 1).min(bands) }
    };
    let mut points = points.into_iter();
    let mut placed = Vec::new();
    for (mesh, faces, lines) in parts {
        let (face_points, line_points) = (points.next().unwrap_or_default(), points.next().unwrap_or_default());
        let mut in_band = vec![(Vec::new(), Vec::new()); bands];
        for (index, face) in mesh.faces.as_chunks::<3>().0.iter().enumerate() {
            let [a, b, c] = face.map(|point| face_points[point as usize].y);
            touched(a.min(b).min(c), a.max(b).max(c)).for_each(|band| in_band[band].0.push(index as u32));
        }
        for (index, ends) in mesh.lines.as_chunks::<2>().0.iter().enumerate() {
            let [a, b] = ends.map(|point| line_points[point as usize].y);
            touched(a.min(b), a.max(b)).for_each(|band| in_band[band].1.push(index as u32));
        }
        placed.push(Part { mesh, faces: Scene(faces), lines: Scene(lines), face_points, line_points, in_band });
    }
    let across = right - left;
    let done = shared(bands, |band| {
        let (from, to) = (top + band * BAND, (top + (band + 1) * BAND).min(bottom));
        let mut board = Board::new([left * fine, right * fine], [from * fine, to * fine]);
        for part in &placed {
            board.faces(part, band, quick);
            board.lines(part, band, fine, quick);
        }
        let pixel = |at: usize| {
            let first = at / across * fine * board.wide + at % across * fine;
            let mut sum = [0.0f32; 4];
            for (down, over) in (0..fine).flat_map(|down| (0..fine).map(move |over| (down, over))) {
                let color = board.colors[first + down * board.wide + over];
                (0..4).for_each(|i| sum[i] += color[i]);
            }
            let [r, g, b, a] = sum.map(|v| (v / (fine * fine) as f32 * 255.0).round().clamp(0.0, 255.0) as u8);
            Color32::from_rgba_premultiplied(r, g, b, a)
        };
        (0..(to - from) * across).map(pixel).collect::<Vec<_>>()
    });
    for (row, line) in done.iter().flat_map(|band| band.chunks_exact(across)).enumerate() {
        let first = (top + row) * size[0] + left;
        image[first..first + across].copy_from_slice(line);
    }
    ColorImage::new(size, image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_inside_a_box_is_not_seen() {
        let mut at = Vec::new();
        let mut faces = Vec::new();
        for size in [1.0f32, 0.5] {
            let first = at.len() as u32;
            at.extend((0..8).map(|i| [0, 1, 2].map(|axis| if i >> axis & 1 == 0 { -size } else { size })));
            for [a, b, c, d] in [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]] {
                faces.extend([a, b, c, a, c, d].map(|corner| first + corner));
            }
        }
        let seen = seen(&at, &faces);
        assert_eq!(seen, [vec![true; 12], vec![false; 12]].concat());
    }

    #[test]
    fn a_square_before_the_eye_covers_its_place_and_nothing_else() {
        let mut mesh = Mesh::default();
        for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            mesh.points.extend([x, y, 0.0].iter().flat_map(|v| v.to_le_bytes()));
            mesh.points.extend([0, 0, 127, 0]);
        }
        mesh.faces = vec![0, 1, 2, 0, 2, 3];
        let mut scene = vec![0.0f32; 68];
        (scene[0], scene[5], scene[10]) = (1.0, 1.0, 1.0);
        scene[11] = 5.0;
        scene[12..15].fill(1.0);
        scene[16..20].copy_from_slice(&[20.0, 20.0, 10.0, 10.0]);
        scene[20] = 1.0;
        scene[23] = 1.0;
        scene[36..39].fill(1.0);
        let image = picture(&[(&mesh, scene.clone(), scene)], [20, 20], FINE);
        for y in 0..20 {
            for x in 0..20 {
                let inside = (5..15).contains(&x) && (5..15).contains(&y);
                assert_eq!(image[(x, y)].a() > 0, inside, "{x} {y}");
            }
        }
        assert_eq!(image[(10, 10)].a(), 237, "as opaque as the shader leaves it");
    }
}
