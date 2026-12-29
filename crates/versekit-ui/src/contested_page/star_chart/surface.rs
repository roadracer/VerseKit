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
use std::{io::Read, sync::Arc};

pub(super) mod live;

const RGB: usize = 2048 * 1024 * 3;
const HEIGHT: usize = 256 * 128;

struct Surface {
    image: egui::ColorImage,
    heights: Vec<u8>,
}

fn read(name: &str) -> Option<Surface> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-')) {
        return None;
    }
    let dir = std::env::var_os("HOBOKIT_SURFACES").map(std::path::PathBuf::from).or_else(|| {
        let beside = std::env::current_exe().ok()?.parent()?.join("surfaces");
        Some(if beside.is_dir() { beside } else { std::env::current_dir().ok()?.join("surfaces") })
    })?;
    let resource = name.to_ascii_lowercase();
    let mut file = std::fs::File::open(dir.join(format!("{resource}.surface")))
        .ok()
        .or_else(|| if resource == "nyx i" { std::fs::File::open(dir.join("nyx1.surface")).ok() } else { None })?;
    if file.metadata().ok()?.len() != (RGB + HEIGHT) as u64 {
        return None;
    }
    let mut pixels = vec![0; RGB];
    let mut heights = vec![0; HEIGHT];
    file.read_exact(&mut pixels).ok()?;
    file.read_exact(&mut heights).ok()?;
    Some(Surface { image: egui::ColorImage::from_rgb([2048, 1024], &pixels), heights })
}

#[derive(Default)]
pub(super) struct Cache {
    pub(super) archive: Option<String>,
    stamp: Option<String>,
    lifetime: Arc<()>,
    pub(super) preparing: bool,
    retry: Option<(String, Instant)>,
    pending: Option<(String, Receiver<live::Load>)>,
    absent: BTreeSet<String>,
    ready: Option<(String, Globe)>,
}

struct Globe {
    texture: egui::TextureHandle,
    heights: Vec<u8>,
    grid: Vec<([f32; 3], egui::Pos2)>,
    slices: u32,
    projected: Option<([f32; 5], Arc<egui::Mesh>)>,
}

impl Cache {
    pub(super) fn new(stamp: Option<String>) -> Self {
        Self { stamp, ..Self::default() }
    }

    #[cfg(test)]
    pub(super) fn wait_for_upload(&mut self) {
        if let Some((name, rx)) = self.pending.take() {
            let result = rx.recv_timeout(Duration::from_secs(90)).unwrap();
            assert!(matches!(result, Ok(Some(_))), "no surface for {name}");
            let (send, recv) = mpsc::channel();
            send.send(result).unwrap();
            self.pending = Some((name, recv));
        }
    }

    #[cfg(test)]
    pub(super) fn loaded(&self, name: &str) -> bool {
        self.ready.as_ref().is_some_and(|(key, _)| key == name)
    }

    pub(super) fn missing(&self, name: &str) -> bool {
        self.absent.contains(name)
    }

    pub(super) fn paint(
        &mut self,
        p: &egui::Painter,
        name: &str,
        class: &str,
        cam: &Camera,
        center: egui::Pos2,
        radius: f32,
    ) -> bool {
        if let Some((key, rx)) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    if let Ok(Err(live::Deferred)) = result {
                        self.retry = Some((key.clone(), Instant::now() + archive_lock::POLL));
                        p.ctx().request_repaint_after(archive_lock::POLL);
                    } else if let Ok(Ok(Some(data))) = result {
                        // A late B must never evict A after returning to A.
                        if key == name {
                            let texture = p.ctx().load_texture(key.clone(), data.image, egui::TextureOptions::LINEAR);
                            self.ready = Some((
                                key.clone(),
                                Globe { texture, heights: data.heights, grid: vec![], slices: 0, projected: None },
                            ));
                        }
                    } else {
                        self.absent.insert(key.clone());
                        // Select another visible body even when the camera is stationary.
                        p.ctx().request_repaint();
                    }
                    self.pending = None;
                }
            }
        }
        if let Some((_, globe)) = self.ready.as_mut().filter(|(k, _)| k == name) {
            globe.draw(p, cam, center, radius);
            return true;
        }
        if self.pending.is_none() && !self.absent.contains(name) {
            if let Some((key, until)) = &self.retry
                && key == name
                && *until > Instant::now()
            {
                p.ctx().request_repaint_after(until.saturating_duration_since(Instant::now()));
                return false;
            }
            self.retry = None;
            // One reader at a time, with an optional local surface for schematic bodies.
            let (tx, rx) = mpsc::channel();
            let ctx = p.ctx().clone();
            let key = name.to_owned();
            let class = class.to_owned();
            let archive = self.archive.clone();
            let stamp = self.stamp.clone();
            let lifetime = Arc::downgrade(&self.lifetime);
            let preparing = self.preparing;
            if std::thread::Builder::new()
                .name("chart-surface".into())
                .spawn_with_language(move || {
                    let _ = tx.send(
                        live::load(&class, archive.as_deref().zip(stamp.as_deref()), preparing, || {
                            lifetime.upgrade().is_some()
                        })
                        .map(|data| data.or_else(|| read(&key))),
                    );
                    ctx.request_repaint();
                })
                .is_ok()
            {
                self.pending = Some((name.to_owned(), rx));
            } else {
                self.absent.insert(name.to_owned());
                p.ctx().request_repaint();
            }
        }
        false
    }
}

impl Globe {
    fn draw(&mut self, p: &egui::Painter, cam: &Camera, center: egui::Pos2, radius: f32) {
        let view = [center.x, center.y, radius, cam.yaw as f32, cam.pitch as f32];
        if let Some((prev, mesh)) = &self.projected
            && *prev == view
        {
            p.add(Arc::clone(mesh));
            return;
        }
        let slices = if radius < 100. {
            48
        } else if radius < 400. {
            96
        } else {
            192
        };
        if self.slices != slices {
            self.slices = slices;
            self.grid.clear();
            self.grid.reserve(((slices + 1) * (slices / 2 + 1)) as usize);
            for row in 0..=slices / 2 {
                let v = row as f32 * 2. / slices as f32;
                let (z, r) = ((0.5 - v) * std::f32::consts::PI).sin_cos();
                for col in 0..=slices {
                    let u = col as f32 / slices as f32;
                    let (y, x) = ((u - 0.5) * std::f32::consts::TAU).sin_cos();
                    let ix = (u * 256.) as usize % 256;
                    let iy = ((v * 128.) as usize).min(127);
                    // Relative relief only. Keep the navigational radius unchanged.
                    let h = 1. + 0.006 * f32::from(self.heights[iy * 256 + ix]) / 255.;
                    self.grid.push(([x * r * h, y * r * h, z * h], egui::pos2(u, v)));
                }
            }
        }
        let (s, c) = (cam.yaw as f32).sin_cos();
        let (a, b) = (cam.pitch as f32).sin_cos();
        let mut mesh = self
            .projected
            .take()
            .and_then(|(_, mesh)| Arc::try_unwrap(mesh).ok())
            .unwrap_or_else(|| egui::Mesh::with_texture(self.texture.id()));
        mesh.vertices.clear();
        mesh.indices.clear();
        mesh.vertices.reserve(self.grid.len());
        mesh.indices.reserve(self.grid.len() * 3);
        for &([x, y, z], uv) in &self.grid {
            let t = x * s + y * c;
            let n = vec2(x * c - y * s, -(t * b + z * a));
            let depth = z * b - t * a;
            let light = (0.68 * depth - 0.48 * n.x - 0.49 * n.y).clamp(0., 1.);
            let ix = (uv.x * 256.) as usize % 256;
            let iy = ((uv.y * 128.) as usize).min(127);
            let height = |x: usize, y: usize| f32::from(self.heights[y * 256 + x]);
            let slope = height((ix + 255) % 256, iy) - height((ix + 1) % 256, iy) + height(ix, iy.saturating_sub(1))
                - height(ix, (iy + 1).min(127));
            let color = Color32::from_gray((115. + 140. * light + (slope * 0.48).clamp(-40., 40.)) as u8);
            mesh.vertices.push(egui::epaint::Vertex { pos: center + n * radius, uv, color });
        }
        // Orthographic front faces only. Duplicate UV seam, shared grid everywhere else.
        for row in 0..slices / 2 {
            for col in 0..slices {
                let i = row * (slices + 1) + col;
                let j = i + slices + 1;
                for [i, j, k] in [[i, i + 1, j], [j, i + 1, j + 1]] {
                    let [x, y, z] = [i, j, k].map(|idx| mesh.vertices[idx as usize].pos);
                    if (y - x).rot90().dot(z - x) < 0. {
                        mesh.add_triangle(i, j, k)
                    }
                }
            }
        }
        let mesh = Arc::new(mesh);
        p.add(Arc::clone(&mesh));
        self.projected = Some((view, mesh));
    }
}

#[test]
fn star_chart_surface_culls_far_side_and_reuses_stationary_view() {
    let ctx = egui::Context::default();
    let mut globe = Globe {
        texture: ctx.load_texture(
            "fixture",
            egui::ColorImage::filled([2, 1], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        ),
        heights: vec![0; HEIGHT],
        grid: vec![],
        slices: 0,
        projected: None,
    };
    let mut cam = Camera::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let p = ui.painter();
        let center = egui::pos2(100., 100.);
        globe.draw(p, &cam, center, 80.);
        let first = Arc::clone(&globe.projected.as_ref().unwrap().1);
        assert!(first.is_valid() && !first.indices.is_empty());
        // Looking down +Z, all visible vertices lie north of the equator.
        assert!(first.indices.iter().all(|&i| first.vertices[i as usize].uv.y <= 0.501));
        globe.draw(p, &cam, center, 80.);
        assert!(Arc::ptr_eq(&first, &globe.projected.as_ref().unwrap().1));
        cam.pitch = std::f64::consts::FRAC_PI_2;
        globe.draw(p, &cam, center, 500.);
        let second = &globe.projected.as_ref().unwrap().1;
        assert!(second.is_valid() && second.vertices.len() > first.vertices.len());
        assert!(second.indices.iter().any(|&i| second.vertices[i as usize].uv.y > 0.75));
    });
    output.textures_delta.clear();
}

#[test]
fn star_chart_surface_retries_after_temporary_lock_without_spinning() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    ctx.run_ui(Default::default(), |ui| {
        let (tx, rx) = mpsc::channel();
        tx.send(Err(live::Deferred)).unwrap();
        cache.pending = Some(("Hurston".into(), rx));
        let paint = |cache: &mut Cache| {
            cache.paint(ui.painter(), "Hurston", "Stanton1", &Camera::default(), egui::pos2(50., 50.), 80.)
        };
        assert!(!paint(&mut cache));
        assert!(!cache.missing("Hurston"));
        assert!(!paint(&mut cache));
        assert!(cache.pending.is_none());
        cache.retry.as_mut().unwrap().1 = Instant::now();
        assert!(!paint(&mut cache));
        assert!(cache.pending.is_some());
    })
    .textures_delta
    .clear();
}

#[test]
fn star_chart_surface_rejects_late_uploads_and_remembers_misses() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut receive = |key: &str, found: bool| {
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(found.then(|| Surface {
                image: egui::ColorImage::filled([2, 1], Color32::WHITE),
                heights: vec![0; HEIGHT],
            })))
            .unwrap();
            cache.pending = Some((key.into(), rx));
            assert!(cache.paint(ui.painter(), "A", "A", &Camera::default(), egui::pos2(50., 50.), 80.));
            cache.ready.as_ref().unwrap().1.texture.id()
        };
        let id = receive("A", true);
        assert_eq!(receive("B", true), id);
        assert_eq!(receive("C", false), id);
        assert!(cache.missing("C"));
        assert!(!cache.missing("B"));
        assert!(cache.pending.is_none());
    });
    output.textures_delta.clear();
}

#[test]
#[ignore = "run from the worktree root with local surface files"]
fn star_chart_local_surfaces() {
    assert!(std::env::var_os("HOBOKIT_SURFACES").is_none());
    for name in ["Pyro IV", "microTech"] {
        let data = read(name).unwrap();
        assert!(data.heights.iter().any(|&v| v > 0));
    }
}
