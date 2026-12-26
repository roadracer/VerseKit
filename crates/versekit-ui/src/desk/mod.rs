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
    let size = egui::vec2(ui.available_width().clamp(72.0, 170.0), 72.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let ctx = ui.ctx();
    let model = solid::fleet_ship(ctx, &key, name);
    if let draw::Model::Ready(half) = model {
        let extent = half.iter().map(|n| n * n).sum::<f64>().sqrt().max(1.0);
        let mesh = draw::Solid {
            pilot: false,
            cx: f64::from(size.x) * 0.5,
            cy: f64::from(size.y) * 0.5,
            k: f64::from(size.y.min(size.x)) * 0.48 / extent,
            rot: holo::home(draw::HOLO),
            pivot: 0.0,
            tilt: [0.94, 0.36],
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
