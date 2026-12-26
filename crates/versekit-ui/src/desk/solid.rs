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
//! the marks before it. The files are those of [`versekit_core::holo`]; they are read in a thread of their own.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RenderState, wgpu};
use eframe::wgpu::util::DeviceExt as _;
use egui::{Context, TextureId};
use versekit_core::hobokit_models;
use versekit_core::holo::{self, POINT};
use versekit_core::outfit::{Kit, Outfit};

use super::draw::{Colors, Model, Solid, rgb};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// A place (3 × f32) and a normal (4 × i8).
const STRIDE: usize = 16;
const FORGOTTEN: Duration = Duration::from_secs(10);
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
struct Mesh {
    points: Vec<u8>,
    faces: Vec<u32>,
    lines: Vec<u32>,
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
        Some(Read { body, gear: None, half, rise: 0.0 })
    }

    fn ship(name: &str) -> Option<Read> {
        let mut body = Mesh::of(&[holo::load(name)?]);
        let size: [f32; 3] = std::array::from_fn(|i| body.high[i] - body.low[i]);
        let scale = (21.6 / size[2]).min(18.0 / size[0]);
        let mut middle: [f32; 3] = std::array::from_fn(|i| (body.low[i] + body.high[i]) / 2.0);
        middle[1] -= 0.3 / scale;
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
        let half = size.map(|v| f64::from(v * scale / 2.0));
        Some(Read { body, gear, half, rise })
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

struct Thing {
    body: Loaded,
    gear: Option<Loaded>,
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

struct Stage {
    state: RenderState,
    faces: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    ships: BTreeMap<String, Kept>,
    pilot: Option<Place>,
    outfit: Outfit,
    /// The next outfit, while it is read; the one before stays until then.
    next: Option<Receiver<Option<Read>>>,
    targets: HashMap<String, Target>,
    /// The packs of models that had arrived when the last one was looked for.
    arrived: u64,
}

thread_local! {
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
}

/// Lets go of the renderer and all that was drawn with it, before the window ends.
pub fn forget() {
    STAGE.with_borrow_mut(|stage| *stage = None);
}

/// Takes the renderer of the window.
pub fn remember(state: &RenderState) {
    STAGE.with_borrow_mut(|stage| {
        if stage.is_none() {
            *stage = Some(Stage::new(state.clone()));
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
    STAGE.with_borrow_mut(|stage| {
        let Some(stage) = stage else { return Model::Missing };
        stage.look_for_models(ctx);
        let now = Instant::now();
        if !stage.ships.contains_key(class) {
            if stage.ships.len() >= SHIPS
                && let Some(old) = stage.ships.iter().min_by_key(|(_, kept)| kept.used).map(|(name, _)| name.clone())
            {
                stage.ships.remove(&old);
            }
            let wanted = class.to_string();
            let coming = reading(ctx, move || Read::ship(Kit::load()?.ship(&wanted)?));
            let place = coming.map_or(Place::Missing, Place::Reading);
            stage.ships.insert(class.into(), Kept { place, used: now });
        }
        let device = stage.state.device.clone();
        let Some(kept) = stage.ships.get_mut(class) else { return Model::Missing };
        kept.used = now;
        coming(kept.place.look(&device))
    })
}

/// The model of the player in `outfit`.
pub fn pilot(ctx: &Context, outfit: &Outfit) -> Model {
    STAGE.with_borrow_mut(|stage| {
        let Some(stage) = stage else { return Model::Missing };
        stage.look_for_models(ctx);
        let device = stage.state.device.clone();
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
                stage.pilot = Some(Place::Ready(Box::new(Thing::new(&device, read))));
                stage.targets.values_mut().for_each(|target| target.scene.clear());
            }
        }
        coming(stage.pilot.as_mut().map_or(Model::Missing, |place| place.look(&device)))
    })
}

/// Draws `solid` into a picture of `size` with `pixels`; `key` tells the pictures apart.
pub fn draw(
    key: &str,
    class: &str,
    solid: &Solid,
    colors: &Colors,
    size: [f64; 2],
    pixels: [u32; 2],
) -> Option<TextureId> {
    STAGE.with_borrow_mut(|stage| stage.as_mut()?.draw(key, class, solid, colors, size, pixels))
}

impl Place {
    fn look(&mut self, device: &wgpu::Device) -> Model {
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
    fn new(device: &wgpu::Device, read: Read) -> Thing {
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
        Thing { body: load(&read.body), gear: read.gear.as_ref().map(load), half: read.half, rise: read.rise }
    }
}

impl Stage {
    /// Has the models fetched when they are not here, and forgets what was looked for in vain once they came.
    fn look_for_models(&mut self, ctx: &Context) {
        let told = ctx.clone();
        hobokit_models::want(move || told.request_repaint());
        let arrived = hobokit_models::arrived();
        if self.arrived != arrived {
            self.arrived = arrived;
            self.ships.clear();
            self.pilot = None;
        }
    }

    fn new(state: RenderState) -> Stage {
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
        Stage {
            state,
            faces,
            lines,
            layout,
            ships: BTreeMap::new(),
            pilot: None,
            outfit: Outfit::default(),
            next: None,
            targets: HashMap::new(),
            arrived: hobokit_models::arrived(),
        }
    }

    fn target(&mut self, key: &str, pixels: [u32; 2]) -> &mut Target {
        let now = Instant::now();
        let renderer = self.state.renderer.clone();
        self.targets.retain(|name, target| {
            let kept = now.duration_since(target.shown) < FORGOTTEN && (name != key || target.pixels == pixels);
            if !kept {
                renderer.write().free_texture(&target.texture);
            }
            kept
        });
        let device = &self.state.device;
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
        key: &str,
        class: &str,
        solid: &Solid,
        colors: &Colors,
        size: [f64; 2],
        pixels: [u32; 2],
    ) -> Option<TextureId> {
        let limit = self.state.device.limits().max_texture_dimension_2d.min(4096);
        if pixels.iter().any(|side| *side == 0 || *side > limit) {
            return None;
        }
        let place = if solid.pilot { self.pilot.as_ref() } else { self.ships.get(class).map(|kept| &kept.place) };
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
        let mut parts = vec![(&thing.body, 0.0, false)];
        // The legs come out of the hull and go back into it, yellow on their way; gone they are not drawn.
        if let Some(gear) = thing.gear.as_ref().filter(|_| solid.gear > 0.01) {
            parts.push((gear, (1.0 - solid.gear) * f64::from(thing.rise), solid.gear < 0.99));
        }
        let scenes: Vec<(&Loaded, Vec<f32>, Vec<f32>)> = parts
            .into_iter()
            .map(|(part, lift, warn)| (part, scene(lift, false, warn), scene(lift, true, warn)))
            .collect();
        let whole: Vec<f32> = scenes.iter().flat_map(|(_, faces, _)| faces.iter().copied()).collect();
        let device = self.state.device.clone();
        let bind = |values: &[f32]| {
            let contents: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("desk"),
                contents: &contents,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("desk"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            })
        };
        let work: Vec<_> = scenes
            .iter()
            .map(|(part, faces, lines)| {
                (part.points.clone(), part.faces.clone(), bind(faces), part.lines.clone(), bind(lines))
            })
            .collect();
        let (faces, lines) = (self.faces.clone(), self.lines.clone());
        let queue = self.state.queue.clone();
        let target = self.target(key, pixels);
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
        queue.submit([encoder.finish()]);
        Some(target.texture)
    }
}
