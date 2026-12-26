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
