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

#[derive(Clone, Copy)]
pub(crate) enum FleetDamage {
    Shield(f64),
    Hull(f64),
    Impact(f64),
    Injury(f64),
    SimulatedWounds(f64, f64),
}

/// Draw one stationary, identified ship using the same mesh and projection as the desk.
pub(crate) fn fleet_picture(
    ui: &egui::Ui,
    rect: egui::Rect,
    object: &str,
    name: Option<&str>,
    outfit: &versekit_core::outfit::Outfit,
    theme: &str,
    damage: Option<FleetDamage>,
) {
    let size = rect.size();
    let ctx = ui.ctx();
    let key = match name {
        Some(class) => format!("fleet:ship:{class}"),
        None => format!("fleet:fps:{outfit:?}"),
    };
    let pixels = (size * ctx.pixels_per_point()).ceil();
    let pixels = [pixels.x as u32, pixels.y as u32];
    let texture_key = format!(
        "fleet-picture:{:?}:{object}:{key}:{theme}:{}:{}",
        ui.scope_id(),
        damage.is_some(),
        versekit_core::hobokit_models::arrived()
    );
    let image = |texture| {
        ui.painter().image(
            texture,
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        )
    };
    let status = |label| {
        ui.painter_at(rect).text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::TextStyle::Small.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        )
    };
    match solid::fleet_texture(&texture_key, pixels) {
        solid::FleetTexture::Ready(texture) if damage.is_none() => {
            image(texture);
            return;
        }
        solid::FleetTexture::Missing => {
            status(versekit_core::language::t("hk_party_no_model"));
            return;
        }
        solid::FleetTexture::Wait => {
            status(versekit_core::language::t("hk_party_load_model"));
            return;
        }
        solid::FleetTexture::Ready(_) | solid::FleetTexture::Load => {}
    }
    let pilot = name.is_none();
    let model = match name {
        Some(name) => solid::fleet_ship(ctx, &key, name),
        None => solid::fleet_pilot(ctx, &key, outfit),
    };
    if let draw::Model::Ready(half) = model {
        let rot = if pilot {
            holo::mul(&holo::home(draw::FIGURE), &holo::yaw(std::f64::consts::PI))
        } else {
            holo::home(draw::HOLO)
        };
        let tilt = if pilot { [1.0, 0.16] } else { [0.94, 0.36] };
        // Project the bounding box through the same view as the fleet mesh.
        let half_width: f64 = (0..3).map(|i| half[i] * rot[i].abs()).sum();
        let half_height: f64 = (0..3).map(|i| half[i] * (rot[6 + i] * tilt[1] - rot[3 + i] * tilt[0]).abs()).sum();
        let fit = (f64::from(size.x) / half_width.max(0.01)).min(f64::from(size.y) / half_height.max(0.01));
        let mut mesh = draw::Solid {
            pilot,
            cx: f64::from(size.x) * 0.5,
            cy: f64::from(size.y) * if pilot { 0.94 } else { 0.5 },
            k: if pilot { (f64::from(size.y) / 21.5).min(f64::from(size.x) / 9.0) } else { fit * 0.48 },
            rot,
            pivot: if pilot { 9.15 } else { 0.0 },
            tilt,
            sides: 1,
            gear: 0.0,
            heat: [0.0; 4],
            flash: [0.0; 4],
            parts: [[0.0; 3]; 6],
        };
        let mut colors = draw::Colors::of(theme);
        match damage {
            Some(FleetDamage::Shield(level)) => {
                mesh.sides = 2;
                mesh.flash = [level, 0.0, 0.0, 0.0];
                colors.bad = "#ff2844".into();
            }
            Some(FleetDamage::Impact(level)) => {
                // A live hit reports contact, without a damage location or severity.
                let brightness = (160.0 + 95.0 * level.clamp(0.0, 1.0)).round() as u8;
                colors.holo = format!("#{brightness:02x}{brightness:02x}{brightness:02x}");
                colors.rim = colors.holo.clone();
            }
            Some(FleetDamage::Hull(level)) => {
                mesh.sides = 4;
                mesh.heat = [level; 4];
            }
            Some(FleetDamage::Injury(level)) => {
                mesh.sides = 6;
                mesh.parts = [[level, level * 0.18, level * 0.08]; 6];
            }
            Some(FleetDamage::SimulatedWounds(arm, leg)) => {
                mesh.sides = 6;
                mesh.parts[2] = [arm, arm * 0.18, arm * 0.08];
                mesh.parts[5] = [leg, leg * 0.60, leg * 0.03];
            }
            None => {}
        }
        if let Some(texture) =
            solid::draw(ctx, &texture_key, &key, &mesh, &colors, [size.x.into(), size.y.into()], pixels)
        {
            image(texture);
        }
    } else if model == draw::Model::Missing {
        solid::fleet_missing(&texture_key);
        status(versekit_core::language::t("hk_party_no_model"));
    } else {
        status(versekit_core::language::t("hk_party_load_model"));
    }
}

/// Draw the offline party panels used by the desk screenshot tool.
#[doc(hidden)]
pub fn preview_party(ui: &mut egui::Ui, panel: &str, frame: Option<(usize, f64)>, scheme: &str) {
    crate::social::preview_party(ui, panel, frame, scheme);
}

pub(crate) fn roster_selected() -> egui::Id {
    egui::Id::unique("desk-roster-selected")
}

/// Paints a party panel with the simulator step and elapsed seconds when selected.
pub type PartyPanel<'a> = dyn FnMut(&mut egui::Ui, &str, bool, Option<(usize, f64)>) + 'a;

pub(crate) fn patrol_elapsed(step: usize, time: f64) -> f64 {
    let scene = state::data().scenes.iter().find(|s| s.id == "party").expect("party scene");
    scene.steps.iter().take(step).map(|s| s.dur).sum::<f64>() + time
}
