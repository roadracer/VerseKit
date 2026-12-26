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

//! Models drawn by the graphics card into a picture of their own that egui shows like any other. A picture is drawn
//! anew only when what it shows changed (the turn, the size, a colour), so a model standing still costs nothing.
//! Without a renderer (tests) or without the model files [`show`] draws nothing and the caller keeps its own drawing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RenderState, wgpu};
use eframe::wgpu::util::DeviceExt as _;
use egui::{Color32, Pos2, Rect, Ui, vec2};
use versekit_core::holo::{self, Model};
use versekit_core::outfit::{Kit, Outfit};

/// What the player wears where nothing else is known: a flight suit and its helmet.
const PILOT: [&str; 2] = ["m_nvs_pilot_flightsuit_01", "m_nvs_pilot_flightsuit_helmet_01"];
/// The parts of the body a model tells apart, in the order of the model files, and what hangs on it.
pub const PARTS: usize = 7;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// How many times finer than the screen a picture is drawn, so small folds do not flicker.
const FINER: f32 = 2.0;
/// How many points on the screen lie from one fine line across to the next.
const LINES: f32 = 3.0;
/// The bytes of `Scene` in the shader.
const SCENE: u64 = 13 * 16;
/// How far the eye is from the middle of the model, in metres (a ship: in units of its size).
const EYE: f32 = 5.0;
/// A picture nobody showed this long is given back.
const FORGOTTEN: Duration = Duration::from_secs(10);

/// How a model is seen: turned to the side and from above, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub side: f32,
    pub above: f32,
}

impl Default for Turn {
    fn default() -> Turn {
        Turn { side: 0.42, above: 0.17 }
    }
}

impl Turn {
    /// How a ship stands at first: seen a little more from above.
    pub const SHIP: Turn = Turn { side: 0.7, above: 0.6 };

    /// The turn after the pointer dragged the model by `by` points.
    pub fn dragged(self, by: egui::Vec2) -> Turn {
        let side = (self.side + by.x * 0.012).rem_euclid(std::f32::consts::TAU);
        Turn { side, above: (self.above + by.y * 0.008).clamp(0.0, 0.8) }
    }

    /// The directions to the right, up and to the eye, in the model. Unturned the figure looks to the eye, so its
    /// right (+x) is on the left of the screen.
    fn axes(self) -> [[f32; 3]; 3] {
        let (s, c) = self.side.sin_cos();
        let (sa, ca) = self.above.sin_cos();
        [[-c, 0.0, -s], [-s * sa, ca, c * sa], [s * ca, sa, -c * ca]]
    }
}

/// The place of the figure in its picture: what of the model is in the middle and how many metres are seen around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub rect: Rect,
    /// The point of the model in the middle of `rect`.
    pub middle: [f32; 3],
    /// How many points on the screen a metre is, at the middle of the model.
    pub metre: f32,
    pub turn: Turn,
}

impl Lens {
    /// Where a point of the model is on the screen.
    pub fn at(&self, point: [f32; 3]) -> Pos2 {
        let from: [f32; 3] = std::array::from_fn(|axis| point[axis] - self.middle[axis]);
        let [x, y, z] = self.turn.axes().map(|axis| axis[0] * from[0] + axis[1] * from[1] + axis[2] * from[2]);
        self.rect.center() + vec2(x, -y) * self.metre / (1.0 - z / EYE)
    }
}

/// The colours of a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inks {
    pub ground: Color32,
    pub light: Color32,
    /// Of each part, and whether it is hurt.
    pub parts: [(Color32, bool); PARTS],
}

struct Loaded {
    points: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// The ship or ground vehicle the player sits in.
struct Ship {
    class: String,
    /// Empty while it is read and where there is no model of it.
    models: Vec<Loaded>,
    /// How far the model reaches from its middle.
    half: [f32; 3],
    coming: Option<Receiver<Option<Settled>>>,
}

/// A model around its middle and how far it reaches from there.
type Settled = (Model, [f32; 3]);

/// What a picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Pilot,
    Ship,
}

struct Picture {
    texture: egui::TextureId,
    size: [u32; 2],
    scene: Vec<u8>,
    /// Which [`Stage::figure`] it shows.
    figure: u64,
    shown: Instant,
}

struct Stage {
    state: RenderState,
    pipeline: wgpu::RenderPipeline,
    pilot: Vec<Loaded>,
    /// Counts up with every other outfit of the pilot.
    figure: u64,
    /// What the pilot wears, or is about to: the models are read in a thread of their own.
    outfit: Outfit,
    coming: Option<Receiver<Vec<Model>>>,
    ship: Option<Ship>,
    pictures: HashMap<egui::Id, Picture>,
}

enum Place {
    /// No window told its renderer yet.
    Unknown,
    /// The renderer is known, nothing was shown yet.
    Known(RenderState),
    /// There are no model files.
    Empty,
    Ready(Box<Stage>),
}

thread_local! {
    static PLACE: RefCell<Place> = const { RefCell::new(Place::Unknown) };
}

/// Notes the renderer of the window; called at the start of each frame.
pub fn remember_renderer(frame: &eframe::Frame) {
    let light = versekit_core::motion::light();
    if light || frame.wgpu_render_state().is_some() {
        crate::desk::remember(frame.wgpu_render_state().filter(|_| !light));
    }
    // Without a graphics card the callers keep their own drawing.
    if light {
        return;
    }
    PLACE.with_borrow_mut(|place| {
        if let (Place::Unknown, Some(state)) = (&*place, frame.wgpu_render_state()) {
            *place = Place::Known(state.clone());
        }
    });
}

/// Dresses the pilot in `outfit`; the one before stays until the models are read. With nothing known the pilot stays
/// as it is.
pub fn wear(ctx: &egui::Context, outfit: &Outfit) {
    PLACE.with_borrow_mut(|place| {
        let Place::Ready(stage) = place else { return };
        if let Some(models) = stage.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
            stage.coming = None;
            if !models.is_empty() {
                stage.pilot = loaded(&stage.state.device, &models);
                stage.figure += 1;
            }
        }
        if stage.coming.is_some() || outfit.is_empty() || stage.outfit == *outfit {
            return;
        }
        stage.outfit = outfit.clone();
        let (ready, coming) = channel();
        let (outfit, ctx) = (outfit.clone(), ctx.clone());
        let begun = std::thread::Builder::new().name("versekit-outfit".into()).spawn(move || {
            // Without the table there is nothing to change; the answer still comes, so the next outfit is tried.
            let _gone = ready.send(Kit::load().map(|kit| kit.models(&outfit)).unwrap_or_default());
            ctx.request_repaint();
        });
        stage.coming = begun.is_ok().then_some(coming);
    });
}

/// Takes the ship or ground vehicle `class` for [`Subject::Ship`], its model read in a thread of its own. Gives how far
/// the model reaches from its middle, in units of its size; `None` until it is there and where there is none.
pub fn board(ctx: &egui::Context, class: &str) -> Option<[f32; 3]> {
    PLACE.with_borrow_mut(|place| {
        let Place::Ready(stage) = place else { return None };
        if stage.ship.as_ref().is_none_or(|ship| ship.class != class) {
            let (ready, coming) = channel();
            let (wanted, ctx) = (class.to_string(), ctx.clone());
            let begun = std::thread::Builder::new().name("versekit-ship".into()).spawn(move || {
                let model = Kit::load().and_then(|kit| holo::load_whole(kit.ship(&wanted)?)).map(|mut model| {
                    let half = model.settle();
                    (model, half)
                });
                let _gone = ready.send(model);
                ctx.request_repaint();
            });
            let coming = begun.is_ok().then_some(coming);
            stage.ship = Some(Ship { class: class.to_string(), models: Vec::new(), half: [0.0; 3], coming });
        }
        let ship = stage.ship.as_mut()?;
        if let Some(read) = ship.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
            ship.coming = None;
            if let Some((model, half)) = read {
                ship.models = loaded(&stage.state.device, &[model]);
                ship.half = half;
                stage.figure += 1;
            }
        }
        (!ship.models.is_empty()).then_some(ship.half)
    })
}

/// Is there a pilot to show? Reads the models the first time.
pub fn ready() -> bool {
    PLACE.with_borrow_mut(|place| {
        if let Place::Known(state) = &*place {
            let models: Option<Vec<Model>> = PILOT.iter().map(|name| holo::load(name)).collect();
            *place = match models {
                Some(models) => Place::Ready(Box::new(Stage::new(state.clone(), &models))),
                None => Place::Empty,
            };
        }
        matches!(place, Place::Ready(_))
    })
}

/// Shows `subject` through `lens`; `id` tells the pictures apart.
pub fn show(ui: &Ui, id: egui::Id, subject: Subject, lens: &Lens, inks: &Inks) {
    PLACE.with_borrow_mut(|place| {
        let Place::Ready(stage) = place else { return };
        let limit = stage.state.device.limits().max_texture_dimension_2d.min(4096) as f32;
        let size = (lens.rect.size() * ui.ctx().pixels_per_point() * FINER).round();
        if !(size.x >= 1.0 && size.y >= 1.0 && size.x <= limit && size.y <= limit) {
            return;
        }
        let texture = stage.draw(
            (id, subject),
            [size.x as u32, size.y as u32],
            scene(lens, inks, LINES * FINER * ui.ctx().pixels_per_point()),
        );
        let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture, lens.rect, whole, Color32::WHITE);
    });
}

/// `Scene` of the shader.
fn scene(lens: &Lens, inks: &Inks, lines: f32) -> Vec<u8> {
    let half = lens.rect.size() / 2.0 / lens.metre;
    let mut values: Vec<f32> = Vec::with_capacity(SCENE as usize / 4);
    for (axis, middle) in lens.turn.axes().iter().zip(lens.middle) {
        values.extend(axis);
        values.push(middle);
    }
    values.extend([half.x, half.y, EYE, lines]);
    let mut ink = |tone: Color32, more: f32| {
        values.extend([tone.r(), tone.g(), tone.b()].map(|part| f32::from(part) / 255.0));
        values.push(more);
    };
    ink(inks.ground, 1.0);
    ink(inks.light, 1.0);
    for (tone, hurt) in inks.parts {
        ink(tone, f32::from(u8::from(hurt)));
    }
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// `models` on the graphics card.
fn loaded(device: &wgpu::Device, models: &[Model]) -> Vec<Loaded> {
    let buffer = |contents: &[u8], usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("projection"), contents, usage })
    };
    models
        .iter()
        .map(|model| Loaded {
            points: buffer(&model.points, wgpu::BufferUsages::VERTEX),
            indices: buffer(
                &model.indices.iter().flat_map(|index| index.to_le_bytes()).collect::<Vec<u8>>(),
                wgpu::BufferUsages::INDEX,
            ),
            count: model.indices.len() as u32,
        })
        .collect()
}

impl Stage {
    fn new(state: RenderState, models: &[Model]) -> Stage {
        let device = &state.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("projection"),
            source: wgpu::ShaderSource::Wgsl(include_str!("projection.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("projection"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: holo::POINT as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Uint32],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(FORMAT.into())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let pilot = loaded(device, models);
        Stage {
            state,
            pipeline,
            pilot,
            figure: 0,
            outfit: Outfit::default(),
            coming: None,
            ship: None,
            pictures: HashMap::new(),
        }
    }

    /// The picture `id` as `scene` wants it, drawn anew only when it changed.
    fn draw(&mut self, (id, subject): (egui::Id, Subject), size: [u32; 2], scene: Vec<u8>) -> egui::TextureId {
        let now = Instant::now();
        let renderer = self.state.renderer.clone();
        self.pictures.retain(|_, picture| {
            let kept = now.duration_since(picture.shown) < FORGOTTEN;
            if !kept {
                renderer.write().free_texture(&picture.texture);
            }
            kept
        });
        if let Some(picture) = self.pictures.get_mut(&id) {
            picture.shown = now;
            if picture.size == size && picture.scene == scene && picture.figure == self.figure {
                return picture.texture;
            }
        }
        let view = self.render(subject, size, &scene);
        let (device, linear) = (&self.state.device, wgpu::FilterMode::Linear);
        let known = self.pictures.get(&id).map(|picture| picture.texture);
        let texture = match known {
            Some(texture) => {
                renderer.write().update_egui_texture_from_wgpu_texture(device, &view, linear, texture);
                texture
            }
            None => renderer.write().register_native_texture(device, &view, linear),
        };
        self.pictures.insert(id, Picture { texture, size, scene, figure: self.figure, shown: now });
        texture
    }

    fn render(&self, subject: Subject, [width, height]: [u32; 2], scene: &[u8]) -> wgpu::TextureView {
        let device = &self.state.device;
        let target = |format, sample_count, usage| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("projection"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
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
        let picture = target(FORMAT, 1, drawn | wgpu::TextureUsages::TEXTURE_BINDING);
        let (samples, depth) = (target(FORMAT, SAMPLES, drawn), target(DEPTH, SAMPLES, drawn));
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projection"),
            contents: scene,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bound = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projection"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("projection"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &samples,
                    resolve_target: Some(&picture),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bound, &[]);
            let models = match subject {
                Subject::Pilot => &self.pilot[..],
                Subject::Ship => self.ship.as_ref().map_or(&[][..], |ship| &ship.models),
            };
            for model in models {
                pass.set_vertex_buffer(0, model.points.slice(..));
                pass.set_index_buffer(model.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..model.count, 0, 0..1);
            }
        }
        self.state.queue.submit([encoder.finish()]);
        eframe::egui_wgpu::plain::touch();
        picture
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens(side: f32) -> Lens {
        let rect = Rect::from_min_size(egui::pos2(100.0, 50.0), vec2(200.0, 400.0));
        Lens { rect, middle: [0.0, 1.0, 0.0], metre: 200.0, turn: Turn { side, above: 0.0 } }
    }

    #[test]
    fn unturned_the_right_of_the_figure_is_on_the_left_and_turned_around_on_the_right() {
        let right_arm = [0.2, 1.2, 0.0];
        assert!(lens(0.0).at(right_arm).x < 200.0);
        assert!(lens(std::f32::consts::PI).at(right_arm).x > 200.0);
        assert!(lens(0.0).at(right_arm).y < 250.0, "up is up");
        assert_eq!(lens(0.0).at([0.0, 1.0, 0.0]), egui::pos2(200.0, 250.0));
    }

    /// The face (-z) is nearer to the eye than the back, so it is drawn larger.
    #[test]
    fn the_figure_looks_to_the_eye() {
        let off = |z: f32| 200.0 - lens(0.0).at([0.2, 1.0, z]).x;
        assert!(off(-0.3) > off(0.3));
    }

    #[test]
    fn the_scene_fills_what_the_shader_reads() {
        let inks = Inks { ground: Color32::BLACK, light: Color32::WHITE, parts: [(Color32::RED, true); PARTS] };
        assert_eq!(scene(&lens(0.3), &inks, 6.0).len() as u64, SCENE);
    }

    #[test]
    fn dragging_never_shows_the_figure_from_below() {
        let turn = Turn::default().dragged(vec2(0.0, -900.0));
        assert_eq!(turn.above, 0.0);
    }

    #[test]
    fn without_a_renderer_there_is_no_model() {
        assert!(!ready());
    }
}
