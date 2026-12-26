// HoboKit — companion for Star Citizen, a fork of VerseKit.
// SPDX-License-Identifier: GPL-3.0-only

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
mod solid;
mod state;
mod tabs;
#[cfg(test)]
mod tests;

pub use page::{Asked, Desk, Feed};
pub(crate) use paint::{MEDIUM, SEMI};
pub use solid::{forget, remember};
pub use tabs::SETTING;
