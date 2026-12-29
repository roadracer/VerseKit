// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 HoboKit contributors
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

//! The models of the desk, drawn by the graphics card into a picture of their own that lies between the platform and
//! the marks before it; without a graphics card by the processor (`still`). The files are those of
//! [`versekit_core::holo`]; they are read in a thread of their own.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RenderState, plain, wgpu};
use eframe::wgpu::util::DeviceExt as _;
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use versekit_core::hobokit_models;
use versekit_core::holo::{self, POINT};
use versekit_core::outfit::{Kit, Outfit};

use super::draw::{Colors, Model, Solid, rgb};
use super::still;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// A place (3 × f32) and a normal (4 × i8).
pub(super) const STRIDE: usize = 16;
const FORGOTTEN: Duration = Duration::from_secs(10);
/// A model that did not change for so long is drawn in full.
const SETTLED: Duration = Duration::from_millis(150);
/// While it turns it is drawn no more often than this.
const TURNING: Duration = Duration::from_millis(33);
/// How many ships are kept at once.
const SHIPS: usize = 8;

/// What the player wears where nothing else is known.
const PILOT: [&str; 5] = [
    "m_cds_undersuit_armor_01",
    "m_cds_combat_medium_core_03",
    "m_cds_combat_medium_arms_03",
    "m_cds_combat_medium_legs_03",
    "m_cds_combat_medium_helmet_03",
];

/// Points, faces and edges, ready for the graphics card.
#[derive(Clone, Debug, Default)]
pub(super) struct Mesh {
    pub(super) points: Vec<u8>,
    pub(super) faces: Vec<u32>,
    pub(super) lines: Vec<u32>,
    low: [f32; 3],
    high: [f32; 3],
}

fn place(point: &[u8], axis: usize) -> f32 {
    let at = axis * 4;
    f32::from_le_bytes([point[at], point[at + 1], point[at + 2], point[at + 3]])
}

impl Mesh {
    fn of(models: &[holo::Model]) -> Mesh {
        let mut mesh = Mesh { low: [f32::MAX; 3], high: [f32::MIN; 3], ..Mesh::default() };
        for model in models {
            let base = (mesh.points.len() / STRIDE) as u32;
            for point in model.points.as_chunks::<POINT>().0 {
                for axis in 0..3 {
                    mesh.low[axis] = mesh.low[axis].min(place(point, axis));
                    mesh.high[axis] = mesh.high[axis].max(place(point, axis));
                }
                mesh.points.extend(&point[..STRIDE]);
            }
            mesh.faces.extend(model.indices.iter().map(|index| index + base));
        }
        mesh.lines = mesh.edges();
        mesh
    }

    fn at(&self, index: u32) -> [f32; 3] {
        let point = &self.points[index as usize * STRIDE..];
        std::array::from_fn(|axis| place(point, axis))
    }

    /// The edges worth a line: where the model ends and where two faces meet at an angle, but none of the tiny ones.
    fn edges(&self) -> Vec<u32> {
        let size = (0..3).map(|axis| self.high[axis] - self.low[axis]).fold(0.0, f32::max);
        let count = self.points.len() / STRIDE;
        // Points in one place count as one.
        let mut seen: HashMap<[i32; 3], u32> = HashMap::with_capacity(count);
        let step = (size / 60_000.0).max(1e-6);
        let one: Vec<u32> = (0..count as u32)
            .map(|index| *seen.entry(self.at(index).map(|v| (v / step).round() as i32)).or_insert(index))
            .collect();
        #[derive(Clone, Copy)]
        enum Edge {
            Once([f32; 3]),
            Flat,
            Bent,
        }
        let mut edges: HashMap<(u32, u32), Edge> = HashMap::with_capacity(self.faces.len());
        for face in self.faces.as_chunks::<3>().0 {
            let corners = face.map(|index| one[index as usize]);
            let [p, q, r] = corners.map(|index| self.at(index));
            let (a, b): ([f32; 3], [f32; 3]) =
                (std::array::from_fn(|i| q[i] - p[i]), std::array::from_fn(|i| r[i] - p[i]));
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let long = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            let n = if long > 0.0 { n.map(|v| v / long) } else { n };
            for i in 0..3 {
                let (x, y) = (corners[i].min(corners[(i + 1) % 3]), corners[i].max(corners[(i + 1) % 3]));
                if x == y {
                    continue;
                }
                edges
                    .entry((x, y))
                    .and_modify(|edge| {
                        if let Edge::Once(other) = *edge {
                            let same: f32 = (0..3).map(|i| other[i] * n[i]).sum();
                            *edge = if same < 0.82 { Edge::Bent } else { Edge::Flat };
                        }
                    })
                    .or_insert(Edge::Once(n));
            }
        }
        let mut lines: Vec<(u32, u32)> = edges
            .into_iter()
            .filter(|(_, edge)| !matches!(edge, Edge::Flat))
            .map(|(ends, _)| ends)
            .filter(|(x, y)| {
                let (a, b) = (self.at(*x), self.at(*y));
                (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() > size * 0.009
            })
            .collect();
        lines.sort_unstable();
        lines.into_iter().flat_map(|(x, y)| [x, y]).collect()
    }

    /// The middle of the hull: a long aerial or a mast does not move it.
    fn middle(&self) -> [f32; 3] {
        std::array::from_fn(|axis| {
            let mut parts: Vec<(f32, f32)> = self
                .faces
                .as_chunks::<3>()
                .0
                .iter()
                .map(|face| {
                    let [p, q, r] = face.map(|index| self.at(index));
                    let (a, b): ([f32; 3], [f32; 3]) =
                        (std::array::from_fn(|i| q[i] - p[i]), std::array::from_fn(|i| r[i] - p[i]));
                    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                    ((p[axis] + q[axis] + r[axis]) / 3.0, n.iter().map(|v| v * v).sum::<f32>().sqrt())
                })
                .collect();
            parts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let whole: f32 = parts.iter().map(|part| part.1).sum();
            let past = |share: f32| {
                let mut sum = 0.0;
                let end = parts.iter().find(|part| {
                    sum += part.1;
                    sum >= whole * share
                });
                end.map_or((self.low[axis] + self.high[axis]) / 2.0, |part| part.0)
            };
            (past(0.01) + past(0.99)) / 2.0
        })
    }

    /// The same with far fewer points, for the moments it is turned without a graphics card: all points of a small
    /// cube become one.
    fn rough(&self) -> Mesh {
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        for point in self.points.as_chunks::<STRIDE>().0 {
            for axis in 0..3 {
                low[axis] = low[axis].min(place(point, axis));
                high[axis] = high[axis].max(place(point, axis));
            }
        }
        let step = (0..3).map(|axis| high[axis] - low[axis]).fold(1e-6, f32::max) / 130.0;
        let mut mesh = Mesh { low, high, ..Mesh::default() };
        let mut cubes: HashMap<[i32; 3], u32> = HashMap::new();
        let new: Vec<u32> = self
            .points
            .as_chunks::<STRIDE>()
            .0
            .iter()
            .map(|point| {
                let cube = std::array::from_fn(|axis| ((place(point, axis) - low[axis]) / step) as i32);
                *cubes.entry(cube).or_insert_with(|| {
                    mesh.points.extend(point);
                    (mesh.points.len() / STRIDE - 1) as u32
                })
            })
            .collect();
        let mut seen = HashSet::new();
        for face in self.faces.as_chunks::<3>().0 {
            let face = face.map(|index| new[index as usize]);
            let mut key = face;
            key.sort_unstable();
            if key[0] != key[1] && key[1] != key[2] && seen.insert(key) {
                mesh.faces.extend(face);
            }
        }
        let at: Vec<[f32; 3]> = (0..mesh.points.len() / STRIDE).map(|index| mesh.at(index as u32)).collect();
        let outside = still::seen(&at, &mesh.faces);
        let mut open = outside.iter();
        let faces: Vec<[u32; 3]> =
            mesh.faces.as_chunks::<3>().0.iter().copied().filter(|_| open.next() == Some(&true)).collect();
        mesh.faces = faces.into_flattened();
        // Lines inside go with their faces, and so do the points of both.
        let shown: HashSet<u32> = mesh.faces.iter().copied().collect();
        let mut seen = HashSet::new();
        for ends in self.lines.as_chunks::<2>().0 {
            let [a, b] = ends.map(|index| new[index as usize]);
            if a != b && shown.contains(&a) && shown.contains(&b) && seen.insert((a.min(b), a.max(b))) {
                mesh.lines.extend([a, b]);
            }
        }
        let mut places: HashMap<u32, u32> = HashMap::new();
        let mut points = Vec::new();
        for index in mesh.faces.iter_mut().chain(&mut mesh.lines) {
            *index = *places.entry(*index).or_insert_with(|| {
                let first = *index as usize * STRIDE;
                points.extend_from_slice(&mesh.points[first..first + STRIDE]);
                (points.len() / STRIDE - 1) as u32
            });
        }
        mesh.points = points;
        mesh
    }

    /// Moves every point to `(p - middle) * scale`.
    fn settle(&mut self, middle: [f32; 3], scale: f32) {
        for point in self.points.as_chunks_mut::<STRIDE>().0 {
            for (axis, middle) in middle.iter().enumerate() {
                let at = axis * 4;
                let moved = (place(point, axis) - middle) * scale;
                point[at..at + 4].copy_from_slice(&moved.to_le_bytes());
            }
        }
    }

    /// Boxes for the legs of a ship whose model has none, `size` times two metres high.
    fn legs(places: &[[f32; 3]], size: f32) -> Mesh {
        let mut mesh = Mesh::default();
        for [x, z, y] in places.iter().copied() {
            for (middle, half) in [
                ([x, y + 0.12, z], [0.42, 0.1, 0.62]),
                ([x, y + 0.75, z], [0.13, 0.62, 0.13]),
                ([x, y + 1.5, z], [0.22, 0.6, 0.22]),
                ([x, y + 1.05, z + 0.34], [0.08, 0.5, 0.08]),
            ] {
                let from = [x, y, z];
                let middle = std::array::from_fn(|axis| from[axis] + (middle[axis] - from[axis]) * size);
                mesh.cube(middle, half.map(|half| half * size));
            }
        }
        mesh
    }

    fn cube(&mut self, middle: [f32; 3], half: [f32; 3]) {
        for (axis, way) in [(0, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
            let first = (self.points.len() / STRIDE) as u32;
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for (m, n) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut at = middle;
                at[axis] += way * half[axis];
                at[u] += m * half[u];
                at[v] += n * half[v];
                self.points.extend(at.iter().flat_map(|value| value.to_le_bytes()));
                let mut normal = [0u8; 4];
                normal[axis] = (way * 127.0) as i8 as u8;
                self.points.extend(normal);
            }
            self.faces.extend([0, 1, 2, 0, 2, 3].map(|at| first + at));
            self.lines.extend([0, 1, 1, 2, 2, 3, 3, 0].map(|at| first + at));
        }
    }
}

/// A model with its gear, in the units of the platform.
struct Read {
    body: Mesh,
    gear: Option<Mesh>,
    half: [f64; 3],
    /// How far the gear rises into the hull.
    rise: f32,
    /// The body as it is drawn while it turns, once that was asked for.
    rough: OnceLock<Mesh>,
}

impl Read {
    fn pilot(models: &[holo::Model]) -> Option<Read> {
        let mut body = Mesh::of(models);
        if body.faces.is_empty() {
            return None;
        }
        let size: [f32; 3] = std::array::from_fn(|i| body.high[i] - body.low[i]);
        let scale = 18.3 / size[1];
        let middle = [(body.low[0] + body.high[0]) / 2.0, body.low[1], (body.low[2] + body.high[2]) / 2.0];
        body.settle(middle, scale);
        let half = size.map(|v| f64::from(v * scale / 2.0));
        Some(Read { body, gear: None, half, rise: 0.0, rough: OnceLock::new() })
    }

    fn ship(name: &str) -> Option<Read> {
        let mut body = Mesh::of(&[holo::load(name)?]);
        let size: [f32; 3] = std::array::from_fn(|i| body.high[i] - body.low[i]);
        let scale = (21.6 / size[2]).min(18.0 / size[0]);
        // What a ship is turned around.
        let middle = body.middle();
        let (gear, rise);
        if let Some(legs) = legs_of(name) {
            (gear, rise) = (Some(Mesh::legs(legs, 1.0)), 2.0);
        } else if let Some(model) = holo::load(&format!("{name}_gear")) {
            let mut mesh = Mesh::of(&[model]);
            rise = ((body.low[1] - mesh.low[1]) * scale).max(0.6) * 1.1;
            mesh.settle(middle, scale);
            gear = Some(mesh);
        } else {
            // Plain legs under the hull, as large as they are on the ships above.
            let long = 1.0 / scale;
            let (wide, front, back) = (size[0] * 0.12, middle[2] - size[2] * 0.24, middle[2] + size[2] * 0.14);
            let low = body.low[1] - 0.9 * long;
            let mut mesh = Mesh::legs(
                &[[middle[0], front, low], [middle[0] + wide, back, low], [middle[0] - wide, back, low]],
                long,
            );
            mesh.settle(middle, scale);
            (gear, rise) = (Some(mesh), 2.0);
        }
        body.settle(middle, scale);
        let half = std::array::from_fn(|i| f64::from((middle[i] - body.low[i]).max(body.high[i] - middle[i]) * scale));
        Some(Read { body, gear, half, rise, rough: OnceLock::new() })
    }
}

/// Where the legs stand under a model that has none: across, along and how low.
fn legs_of(model: &str) -> Option<&'static [[f32; 3]]> {
    match model {
        "aegs_gladius" => Some(&[[0.0, -4.6, -2.5], [2.0, 2.6, -2.5], [-2.0, 2.6, -2.5]]),
        "rsi_constellation_andromeda" => Some(&[[0.0, -5.6, -2.3], [2.2, 3.4, -2.3], [-2.2, 3.4, -2.3]]),
        _ => None,
    }
}

struct Loaded {
    points: wgpu::Buffer,
    faces: (wgpu::Buffer, u32),
    lines: (wgpu::Buffer, u32),
}

/// Where the points of a model are.
enum Form {
    Card(Box<(Loaded, Option<Loaded>)>),
    Plain(Arc<Read>),
}

struct Thing {
    form: Form,
    geared: bool,
    half: [f64; 3],
    rise: f32,
}

enum Place {
    Reading(Receiver<Option<Read>>),
    Ready(Box<Thing>),
    Missing,
}

struct Kept {
    place: Place,
    used: Instant,
}

struct Target {
    texture: TextureId,
    pixels: [u32; 2],
    picture: wgpu::TextureView,
    samples: wgpu::TextureView,
    depth: wgpu::TextureView,
    shown: Instant,
    scene: Vec<f32>,
}

/// A picture the processor makes; the one before is shown until it is done.
struct Still {
    texture: Option<TextureHandle>,
    coming: Option<Receiver<ColorImage>>,
    pixels: [u32; 2],
    scene: Vec<f32>,
    /// Drawn with one sample a pixel, as the model moves.
    quick: bool,
    /// When the scene changed last.
    moved: Instant,
    shown: Instant,
}

/// What the graphics card draws with.
struct Card {
    state: RenderState,
    faces: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

struct Stage {
    /// `None` where the processor draws.
    card: Option<Card>,
    ships: BTreeMap<String, Kept>,
    pilot: Option<Place>,
    outfit: Outfit,
    /// The next outfit, while it is read; the one before stays until then.
    next: Option<Receiver<Option<Read>>>,
    targets: HashMap<String, Target>,
    stills: HashMap<String, Still>,
    fleet_loading: HashMap<String, Instant>,
    fleet_missing: HashMap<String, Instant>,
    /// The packs of models that had arrived when the last one was looked for.
    arrived: u64,
}

thread_local! {
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
}

/// Lets go of the renderer and all that was drawn with it, before the window ends.
pub fn forget() {
    super::paint::forget_symbols();
    STAGE.with_borrow_mut(|stage| *stage = None);
}

/// Takes the renderer of the window; without one the processor draws.
pub fn remember(state: Option<&RenderState>) {
    STAGE.with_borrow_mut(|stage| {
        if stage.is_none() {
            *stage = Some(Stage::new(state.cloned()));
        }
    });
}

fn reading(ctx: &Context, read: impl FnOnce() -> Option<Read> + Send + 'static) -> Option<Receiver<Option<Read>>> {
    let (ready, coming) = channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("hobokit-model".into())
        .spawn(move || {
            let _gone = ready.send(read());
            ctx.request_repaint();
        })
        .is_ok()
        .then_some(coming)
}

fn pilot_in(outfit: &Outfit) -> Option<Read> {
    if !outfit.is_empty()
        && let Some(read) = Kit::load().and_then(|kit| Read::pilot(&kit.models(outfit)))
    {
        return Some(read);
    }
    let models: Vec<holo::Model> = PILOT.iter().filter_map(|name| holo::load(name)).collect();
    Read::pilot(&models)
}

/// A model that is not here yet is still on its way while the pack of them is fetched.
fn coming(model: Model) -> Model {
    if model == Model::Missing && hobokit_models::progress().is_some() { Model::Reading } else { model }
}

/// The model of the ship `class`; read when it is asked for the first time.
pub fn ship(ctx: &Context, class: &str) -> Model {
    load_model(ctx, class, false, || {
        let class = class.to_owned();
        reading(ctx, move || Read::ship(Kit::load()?.ship(&class)?))
    })
}

pub(super) enum FleetTexture {
    Ready(TextureId),
    Load,
    Wait,
    Missing,
}

/// Reuse the stationary texture after its source mesh leaves the eight-mesh cache.
/// Only two unfinished thumbnails may hold a place while reading or rasterizing.
pub(super) fn fleet_texture(key: &str, pixels: [u32; 2]) -> FleetTexture {
    STAGE.with_borrow_mut(|stage| {
        let Some(stage) = stage else { return FleetTexture::Missing };
        let now = Instant::now();
        if let Some(target) =
            stage.targets.get_mut(key).filter(|target| !target.scene.is_empty() && target.pixels == pixels)
        {
            target.shown = now;
            stage.fleet_loading.remove(key);
            return FleetTexture::Ready(target.texture);
        }
        if let Some(still) =
            stage.stills.get_mut(key).filter(|still| !still.quick && still.coming.is_none() && still.pixels == pixels)
            && let Some(texture) = &still.texture
        {
            still.shown = now;
            stage.fleet_loading.remove(key);
            return FleetTexture::Ready(texture.id());
        }
        stage.fleet_loading.retain(|_, at| now.duration_since(*at) < Duration::from_secs(1));
        stage.fleet_missing.retain(|_, at| now.duration_since(*at) < FORGOTTEN);
        if let Some(at) = stage.fleet_missing.get_mut(key) {
            *at = now;
            return FleetTexture::Missing;
        }
        if stage.fleet_loading.len() >= 2 && !stage.fleet_loading.contains_key(key) {
            return FleetTexture::Wait;
        }
        stage.fleet_loading.insert(key.into(), now);
        FleetTexture::Load
    })
}
pub(super) fn fleet_missing(key: &str) {
    STAGE.with_borrow_mut(|stage| {
        if let Some(stage) = stage {
            stage.fleet_loading.remove(key);
            stage.fleet_missing.insert(key.into(), Instant::now());
        }
    });
}

pub(super) fn fleet_ship(ctx: &Context, key: &str, name: &str) -> Model {
    load_model(ctx, key, true, || {
        let name = name.to_owned();
        reading(ctx, move || Read::ship(Kit::load()?.fleet_ship(&name)?))
    })
}

pub(super) fn fleet_pilot(ctx: &Context, key: &str, outfit: &Outfit) -> Model {
    load_model(ctx, key, true, || {
        let outfit = outfit.clone();
        reading(ctx, move || {
            let kit = Kit::load()?;
            Read::pilot(&kit.models(&kit.fleet_outfit(&outfit)))
        })
    })
}

fn load_model(ctx: &Context, class: &str, fleet: bool, load: impl FnOnce() -> Option<Receiver<Option<Read>>>) -> Model {
    STAGE.with_borrow_mut(|stage| {
        let Some(stage) = stage else { return Model::Missing };
        if fleet {
            stage.refresh_models();
        } else {
            stage.look_for_models(ctx);
        }
        let now = Instant::now();
        if !stage.ships.contains_key(class) {
            if stage.ships.len() >= SHIPS
                && let Some(old) = stage.ships.iter().min_by_key(|(_, kept)| kept.used).map(|(name, _)| name.clone())
            {
                stage.ships.remove(&old);
            }
            let coming = load();
            let place = coming.map_or(Place::Missing, Place::Reading);
            stage.ships.insert(class.into(), Kept { place, used: now });
        }
        let device = stage.device();
        let Some(kept) = stage.ships.get_mut(class) else { return Model::Missing };
        kept.used = now;
        coming(kept.place.look(device.as_ref()))
    })
}

/// The model of the player in `outfit`.
pub fn pilot(ctx: &Context, outfit: &Outfit) -> Model {
    STAGE.with_borrow_mut(|stage| {
        let Some(stage) = stage else { return Model::Missing };
        stage.look_for_models(ctx);
        let device = stage.device();
        if stage.pilot.is_none() || (stage.outfit != *outfit && !outfit.is_empty() && stage.next.is_none()) {
            stage.outfit = outfit.clone();
            let outfit = outfit.clone();
            let coming = reading(ctx, move || pilot_in(&outfit));
            if stage.pilot.is_none() {
                stage.pilot = Some(coming.map_or(Place::Missing, Place::Reading));
            } else {
                stage.next = coming;
            }
        }
        if let Some(read) = stage.next.as_ref().and_then(|next| next.try_recv().ok()) {
            stage.next = None;
            if let Some(read) = read {
                stage.pilot = Some(Place::Ready(Box::new(Thing::new(device.as_ref(), read))));
                stage.targets.values_mut().for_each(|target| target.scene.clear());
                stage.stills.values_mut().for_each(|still| still.scene.clear());
            }
        }
        coming(stage.pilot.as_mut().map_or(Model::Missing, |place| place.look(device.as_ref())))
    })
}

/// Draws `solid` into a picture of `size` with `pixels`; `key` tells the pictures apart.
pub fn draw(
    ctx: &Context,
    key: &str,
    class: &str,
    solid: &Solid,
    colors: &Colors,
    size: [f64; 2],
    pixels: [u32; 2],
) -> Option<TextureId> {
    STAGE.with_borrow_mut(|stage| stage.as_mut()?.draw(ctx, [key, class], solid, colors, size, pixels))
}

impl Place {
    fn look(&mut self, device: Option<&wgpu::Device>) -> Model {
        if let Place::Reading(coming) = self {
            match coming.try_recv() {
                Ok(Some(read)) => *self = Place::Ready(Box::new(Thing::new(device, read))),
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => *self = Place::Missing,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        match self {
            Place::Reading(_) => Model::Reading,
            Place::Ready(thing) => Model::Ready(thing.half),
            Place::Missing => Model::Missing,
        }
    }
}

impl Thing {
    fn new(device: Option<&wgpu::Device>, read: Read) -> Thing {
        let (half, rise, geared) = (read.half, read.rise, read.gear.is_some());
        let Some(device) = device else {
            let read = Arc::new(read);
            // Ready before it is turned for the first time.
            let early = Arc::clone(&read);
            let _made = std::thread::Builder::new().name("hobokit-still".into()).spawn(move || {
                early.rough.get_or_init(|| early.body.rough());
            });
            return Thing { form: Form::Plain(read), geared, half, rise };
        };
        let load = |mesh: &Mesh| {
            let buffer = |contents: &[u8], usage| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("desk"), contents, usage })
            };
            let list = |list: &[u32]| {
                let bytes: Vec<u8> = list.iter().flat_map(|index| index.to_le_bytes()).collect();
                (buffer(&bytes, wgpu::BufferUsages::INDEX), list.len() as u32)
            };
            Loaded {
                points: buffer(&mesh.points, wgpu::BufferUsages::VERTEX),
                faces: list(&mesh.faces),
                lines: list(&mesh.lines),
            }
        };
        Thing { form: Form::Card(Box::new((load(&read.body), read.gear.as_ref().map(load)))), geared, half, rise }
    }
}

impl Card {
    fn new(state: RenderState) -> Card {
        let device = &state.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("desk"),
            source: wgpu::ShaderSource::Wgsl(include_str!("solid.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("desk"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let whole = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("desk"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |topology, solid: bool| {
            let blend = (!solid).then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("desk"),
                layout: Some(&whole),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4],
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(solid),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let faces = pipeline(wgpu::PrimitiveTopology::TriangleList, true);
        let lines = pipeline(wgpu::PrimitiveTopology::LineList, false);
        Card { state, faces, lines, layout }
    }
}

impl Stage {
    /// Has the models fetched when they are not here, and forgets what was looked for in vain once they came.
    fn look_for_models(&mut self, ctx: &Context) {
        let told = ctx.clone();
        hobokit_models::want(move || told.request_repaint());
        self.refresh_models();
    }

    fn refresh_models(&mut self) {
        let arrived = hobokit_models::arrived();
        if self.arrived != arrived {
            self.arrived = arrived;
            self.ships.clear();
            self.pilot = None;
        }
    }

    fn device(&self) -> Option<wgpu::Device> {
        self.card.as_ref().map(|card| card.state.device.clone())
    }

    fn new(state: Option<RenderState>) -> Stage {
        Stage {
            card: state.map(Card::new),
            ships: BTreeMap::new(),
            pilot: None,
            outfit: Outfit::default(),
            next: None,
            targets: HashMap::new(),
            stills: HashMap::new(),
            fleet_loading: HashMap::new(),
            fleet_missing: HashMap::new(),
            arrived: hobokit_models::arrived(),
        }
    }

    fn target(&mut self, state: &RenderState, key: &str, pixels: [u32; 2]) -> &mut Target {
        let now = Instant::now();
        let renderer = &state.renderer;
        self.targets.retain(|name, target| {
            let kept = now.duration_since(target.shown) < FORGOTTEN && (name != key || target.pixels == pixels);
            if !kept {
                renderer.write().free_texture(&target.texture);
            }
            kept
        });
        let device = &state.device;
        let target = self.targets.entry(key.into()).or_insert_with(|| {
            let view = |format, sample_count, usage| {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("desk"),
                    size: wgpu::Extent3d { width: pixels[0], height: pixels[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                });
                texture.create_view(&wgpu::TextureViewDescriptor::default())
            };
            let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let picture = view(FORMAT, 1, drawn | wgpu::TextureUsages::TEXTURE_BINDING);
            let texture = renderer.write().register_native_texture(device, &picture, wgpu::FilterMode::Linear);
            Target {
                texture,
                pixels,
                picture,
                samples: view(FORMAT, SAMPLES, drawn),
                depth: view(DEPTH, SAMPLES, drawn),
                shown: now,
                scene: Vec::new(),
            }
        });
        target.shown = now;
        target
    }

    fn draw(
        &mut self,
        ctx: &Context,
        [key, class]: [&str; 2],
        solid: &Solid,
        colors: &Colors,
        size: [f64; 2],
        pixels: [u32; 2],
    ) -> Option<TextureId> {
        let limit =
            self.card.as_ref().map_or(4096, |card| card.state.device.limits().max_texture_dimension_2d.min(4096));
        if pixels.iter().any(|side| *side == 0 || *side > limit) {
            return None;
        }
        let place = if solid.pilot && !class.starts_with("fleet:fps:") {
            self.pilot.as_ref()
        } else {
            self.ships.get(class).map(|kept| &kept.place)
        };
        let Some(Place::Ready(thing)) = place else { return None };
        // What the shader reads, for a part lifted by `lift`, and its lines or its faces.
        let scene = |lift: f64, lines: bool, warn: bool| -> Vec<f32> {
            let mut out: Vec<f64> = Vec::with_capacity(68);
            for (row, more) in [lift, solid.pivot, solid.k].into_iter().enumerate() {
                out.extend(&solid.rot[row * 3..row * 3 + 3]);
                out.push(more);
            }
            out.extend(thing.half);
            out.push(f64::from(u8::from(lines)));
            out.extend([size[0], size[1], solid.cx, solid.cy]);
            out.extend([solid.tilt[0], solid.tilt[1], if warn { 0.8 } else { 0.0 }, solid.sides as f64]);
            out.extend(solid.heat);
            out.extend(solid.flash);
            for color in [if warn { &colors.warn } else { &colors.bad }, &colors.holo, &colors.rim] {
                out.extend(rgb(color).map(|v| v / 255.0));
                out.push(1.0);
            }
            for part in solid.parts {
                out.extend(part);
                out.push(1.0);
            }
            out.into_iter().map(|v| v as f32).collect()
        };
        let mut parts = vec![(false, 0.0, false)];
        // The legs come out of the hull and go back into it, yellow on their way; gone they are not drawn.
        if thing.geared && solid.gear > 0.01 {
            parts.push((true, (1.0 - solid.gear) * f64::from(thing.rise), solid.gear < 0.99));
        }
        let scenes: Vec<(bool, Vec<f32>, Vec<f32>)> = parts
            .into_iter()
            .map(|(part, lift, warn)| (part, scene(lift, false, warn), scene(lift, true, warn)))
            .collect();
        let whole: Vec<f32> = scenes.iter().flat_map(|(_, faces, _)| faces.iter().copied()).collect();
        let (body, gear) = match &thing.form {
            Form::Card(parts) => (&parts.0, &parts.1),
            Form::Plain(read) => {
                let read = Arc::clone(read);
                return self.still(ctx, key, pixels, whole, move |fine| {
                    let parts: Vec<_> = scenes
                        .into_iter()
                        .filter_map(|(gear, faces, lines)| {
                            let body =
                                if fine == 1 { read.rough.get_or_init(|| read.body.rough()) } else { &read.body };
                            Some((if gear { read.gear.as_ref()? } else { body }, faces, lines))
                        })
                        .collect();
                    still::picture(&parts, pixels, fine)
                });
            }
        };
        let card = self.card.as_ref()?;
        let (state, device) = (card.state.clone(), card.state.device.clone());
        let bind = |values: &[f32]| {
            let contents: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("desk"),
                contents: &contents,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("desk"),
                layout: &card.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            })
        };
        let work: Vec<_> = scenes
            .iter()
            .filter_map(|(geared, faces, lines)| {
                let part = if *geared { gear.as_ref()? } else { body };
                Some((part.points.clone(), part.faces.clone(), bind(faces), part.lines.clone(), bind(lines)))
            })
            .collect();
        let (faces, lines) = (card.faces.clone(), card.lines.clone());
        let target = self.target(&state, key, pixels);
        if target.scene == whole {
            return Some(target.texture);
        }
        target.scene = whole;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("desk"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.samples,
                    resolve_target: Some(&target.picture),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            for (points, face_list, face_scene, line_list, line_scene) in &work {
                pass.set_vertex_buffer(0, points.slice(..));
                for (pipeline, scene, (list, count)) in
                    [(&faces, face_scene, face_list), (&lines, line_scene, line_list)]
                {
                    if *count == 0 {
                        continue;
                    }
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, scene, &[]);
                    pass.set_index_buffer(list.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, 0..1);
                }
            }
        }
        state.queue.submit([encoder.finish()]);
        plain::touch();
        Some(target.texture)
    }

    /// The picture `key` made by `work` beside the window, one after the other; `scene` tells whether it is due.
    fn still(
        &mut self,
        ctx: &Context,
        key: &str,
        pixels: [u32; 2],
        scene: Vec<f32>,
        work: impl FnOnce(usize) -> ColorImage + Send + 'static,
    ) -> Option<TextureId> {
        let now = Instant::now();
        self.stills.retain(|name, still| name == key || now.duration_since(still.shown) < FORGOTTEN);
        let still = self.stills.entry(key.into()).or_insert_with(|| Still {
            texture: None,
            coming: None,
            pixels,
            scene: Vec::new(),
            quick: false,
            moved: now,
            shown: now,
        });
        still.shown = now;
        if let Some(done) = still.coming.as_ref().map(Receiver::try_recv) {
            if let Ok(image) = done {
                match &mut still.texture {
                    Some(texture) => texture.set(image, TextureOptions::LINEAR),
                    none => *none = Some(ctx.load_texture(key, image, TextureOptions::LINEAR)),
                }
                still.coming = None;
            } else if done == Err(std::sync::mpsc::TryRecvError::Disconnected) {
                still.coming = None;
            }
        }
        let fresh = still.scene != scene || still.pixels != pixels;
        // A model that is being turned follows the mouse; once it rests it is drawn again in full.
        let settled = still.quick && now.duration_since(still.moved) >= SETTLED;
        if still.quick && !fresh {
            ctx.request_repaint_after(SETTLED);
        }
        if fresh && still.coming.is_none() && now.duration_since(still.moved) < TURNING && still.texture.is_some() {
            ctx.request_repaint_after(TURNING);
        } else if still.coming.is_none() && (fresh || settled) {
            still.quick = fresh && still.texture.is_some() && now.duration_since(still.moved) < SETTLED;
            if fresh {
                still.moved = now;
            }
            let fine = if still.quick { 1 } else { still::FINE };
            (still.scene, still.pixels) = (scene, pixels);
            let (ready, coming) = channel();
            let ctx = ctx.clone();
            let begun = std::thread::Builder::new().name("hobokit-still".into()).spawn(move || {
                let _gone = ready.send(work(fine));
                ctx.request_repaint();
            });
            still.coming = begun.is_ok().then_some(coming);
        }
        still.texture.as_ref().map(TextureHandle::id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fleet_prepares_two_stationary_textures_and_remembers_unavailable_models() {
        forget();
        remember(None);
        assert!(matches!(fleet_texture("first", [96, 64]), FleetTexture::Load));
        assert!(matches!(fleet_texture("second", [96, 64]), FleetTexture::Load));
        for n in 2..12 {
            assert!(matches!(fleet_texture(&n.to_string(), [96, 64]), FleetTexture::Wait));
        }
        fleet_missing("first");
        assert!(matches!(fleet_texture("first", [96, 64]), FleetTexture::Missing));
        assert!(matches!(fleet_texture("third", [96, 64]), FleetTexture::Load));
        forget();
    }
}
