// HoboKit — companion for Star Citizen, a fork of VerseKit.
// SPDX-License-Identifier: GPL-3.0-only

//! The desk of the telemetry in the scenes of its simulator, to lay beside the drafts of it: one picture for each
//! tab and scene, at one pixel for each point. The models come from the folder `VERSEKIT_HOLO` names.
//!
//! From this folder: `cargo run --release --bin pult -- <folder> [scheme [ship …]]`

use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
use versekit_core::outfit::Outfit;
use versekit_ui::desk::{Desk, Feed};

const SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);

/// (name, tab, edited, scene, step)
const SCENES: [(&str, usize, bool, &str, usize); 12] = [
    ("polet", 0, false, "flight", 0),
    ("boj", 0, false, "combat", 2),
    ("posadka", 0, false, "landing", 2),
    ("kvant", 0, false, "quantum", 1),
    ("mfd", 1, false, "flight", 0),
    ("turel", 2, false, "turret", 3),
    ("peshkom", 3, false, "hurt", 1),
    ("polet-pravka", 0, true, "flight", 0),
    ("mfd-pravka", 1, true, "flight", 0),
    ("turel-pravka", 2, true, "turret", 0),
    ("peshkom-pravka", 3, true, "hurt", 0),
    ("rover", 0, false, "rover", 1),
];

fn main() {
    let mut words = std::env::args().skip(1);
    let dir = words.next().expect("usage: pult <folder> [scheme]");
    let scheme = words.next().unwrap_or_else(|| "eis".into());
    // Nothing moves, so that two pictures can be laid over each other.
    versekit_core::motion::set_reduced(std::env::var_os("PULT_BEWEGT").is_none());
    let ships: Vec<String> = words.collect();
    let state = create_render_state(default_wgpu_setup(), egui_wgpu::RendererOptions::default());
    versekit_ui::desk::remember(&state);
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_pixels_per_point(1.0)
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_context_setup(versekit_ui::install)
        .renderer(WgpuTestRenderer::from_render_state(state))
        .build_ui_state(
            move |ui, desk: &mut Desk| {
                let feed = Feed { live: None, off: false, outfit: &Outfit::default(), paths: None, scheme: &scheme };
                // Without the margin of the panel around it.
                let room = ui.ctx().content_rect();
                let mut whole = ui.new_child(egui::UiBuilder::new().max_rect(room));
                whole.set_clip_rect(room);
                desk.show(&mut whole, &feed);
            },
            Desk::new(None, false),
        );
    // Named ships alone: each with its gear up and down.
    for ship in &ships {
        for gear in [false, true] {
            harness.state_mut().pose(0, false, "flight", 0);
            harness.state_mut().pose_ship(ship, gear);
            for _ in 0..25 {
                std::thread::sleep(Duration::from_millis(60));
                harness.run_steps(1);
            }
            let end = if gear { "down" } else { "up" };
            harness.render().expect("render").save(format!("{dir}/{ship}-{end}.png")).expect("the picture is saved");
        }
    }
    if !ships.is_empty() {
        versekit_ui::desk::forget();
        return;
    }
    for (name, tab, edit, scene, step) in SCENES {
        harness.state_mut().pose(tab, edit, scene, step);
        // The models are read beside the drawing, and the values settle.
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(60));
            harness.run_steps(1);
        }
        harness.render().expect("render").save(format!("{dir}/{name}.png")).expect("the picture is saved");
        println!("{name}");
    }
    versekit_ui::desk::forget();
}
