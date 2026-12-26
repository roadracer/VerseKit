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

//! The desk: the page of the game telemetry, built from elements the player places, turns and presses.

mod boxes;
mod decor;
mod draw;
mod edit;
mod holo;
mod live;
mod page;
mod paint;
#[cfg(test)]
mod parity;
mod raster;
mod reach;
mod share;
mod solid;
mod state;
mod still;
mod tabs;
#[cfg(test)]
mod tests;
mod words;

pub use page::{Asked, Desk, Feed};
pub(crate) use paint::{MEDIUM, SEMI};
pub use solid::{forget, remember};
pub use tabs::SETTING;

/// Draw one stationary, identified ship using the same mesh and projection as the desk.
pub(crate) fn fleet_picture(ui: &mut egui::Ui, name: &str, theme: &str) {
    let key = format!("fleet:{name}");
    let width = ui.available_width();
    let size = egui::vec2((width * 0.58).min(174.0), (width * 0.35).min(96.0));
    let (row, _) = ui.allocate_exact_size(egui::vec2(width, size.y), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(row.center(), size);
    let ctx = ui.ctx();
    let model = solid::fleet_ship(ctx, &key, name);
    if let draw::Model::Ready(half) = model {
        let rot = holo::home(draw::HOLO);
        let tilt = [0.94, 0.36];
        // Project the bounding box through the same view as the fleet mesh.
        let half_width: f64 = (0..3).map(|i| half[i] * rot[i].abs()).sum();
        let half_height: f64 = (0..3).map(|i| half[i] * (rot[6 + i] * tilt[1] - rot[3 + i] * tilt[0]).abs()).sum();
        let fit = (f64::from(size.x) / half_width.max(0.01)).min(f64::from(size.y) / half_height.max(0.01));
        let mesh = draw::Solid {
            pilot: false,
            cx: f64::from(size.x) * 0.5,
            cy: f64::from(size.y) * 0.5,
            k: fit * 0.48,
            rot,
            pivot: 0.0,
            tilt,
            sides: 1,
            gear: 0.0,
            heat: [0.0; 4],
            flash: [0.0; 4],
            parts: [[0.0; 3]; 6],
        };
        let pixels = size * ctx.pixels_per_point();
        if let Some(texture) = solid::draw(
            ctx,
            &key,
            &key,
            &mesh,
            &draw::Colors::of(theme),
            [size.x.into(), size.y.into()],
            [pixels.x.ceil() as u32, pixels.y.ceil() as u32],
        ) {
            ui.painter().image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            return;
        }
    }
    let label = if model == draw::Model::Reading {
        "Загрузка модели"
    } else {
        "Модель недоступна"
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        ui.visuals().weak_text_color(),
    );
}
