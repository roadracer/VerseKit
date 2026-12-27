// HoboKit — companion for Star Citizen, a fork of VerseKit.
// SPDX-License-Identifier: GPL-3.0-only

//! The desk of the telemetry in the scenes of its simulator, to lay beside the drafts of it: one picture for each
//! tab and scene, at one pixel for each point. The models come from the folder `VERSEKIT_HOLO` names.
//!
//! From this folder: `cargo run --release --bin pult -- <folder> [scheme [ship …]]`; with
//! `PULT_FENSTER=x:y;…` the whole window after each click; with
//! `PULT_LISTE=<file>` the pictures the lines of a file name: `name|width|height|scheme|tab|edited|scene|step|clicks`,
//! the clicks as `l:x:y;…`, no scene for the desk without the game.
//! `PULT_SPRACHE=en` draws it in English.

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

fn listed(dir: &str, lines: &str) {
    for line in lines.lines() {
        let part: Vec<&str> = line.split('|').collect();
        let [name, wide, high, scheme, tab, edit, scene, step, clicks] = part[..] else { continue };
        let number = |text: &str| text.parse::<usize>().expect("a number");
        let mut desk = Desk::new(None, false);
        if scene.is_empty() {
            desk.pose_idle(number(tab));
        } else {
            desk.pose(number(tab), edit == "1", scene, number(step));
        }
        let mut harness = window(egui::vec2(number(wide) as f32, number(high) as f32), scheme.into(), desk);
        let settle = |harness: &mut Harness<'_, Desk>, times: usize| {
            for _ in 0..times {
                std::thread::sleep(Duration::from_millis(60));
                harness.run_steps(1);
            }
        };
        settle(&mut harness, 30);
        for click in clicks.split(';').filter(|click| !click.is_empty()) {
            let at: Vec<f32> = click.split(':').skip(1).map(|text| text.parse().expect("a place")).collect();
            let pos = egui::pos2(at[0], at[1]);
            harness.event(egui::Event::PointerMoved(pos));
            settle(&mut harness, 2);
            for pressed in [true, false] {
                let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
                harness.event(egui::Event::PointerButton { pos, button, pressed, modifiers });
                harness.run_steps(1);
            }
            settle(&mut harness, 5);
        }
        harness.event(egui::Event::PointerMoved(egui::pos2(800.0, 2.0)));
        settle(&mut harness, 8);
        harness.render().expect("render").save(format!("{dir}/{name}.png")).expect("the picture is saved");
        println!("{name}");
        drop(harness);
        versekit_ui::desk::forget();
    }
}

/// The whole window of the program on its sample, after each of the clicks `x:y;…`.
fn whole(dir: &str, clicks: &str) {
    let state = create_render_state(default_wgpu_setup(), egui_wgpu::RendererOptions::default());
    versekit_ui::desk::remember(Some(&state));
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_context_setup(versekit_ui::install)
        .renderer(WgpuTestRenderer::from_render_state(state))
        .build_ui_state(
            |ui, page: &mut versekit_ui::sample::SamplePage| _ = page.show(ui),
            versekit_ui::sample::SamplePage::hobosec_window(None),
        );
    for (at, click) in clicks.split(';').enumerate() {
        if let Some((x, y)) = click.split_once(':') {
            let pos = egui::pos2(x.parse().expect("a place"), y.parse().expect("a place"));
            harness.event(egui::Event::PointerMoved(pos));
            harness.run_steps(2);
            for pressed in [true, false] {
                let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
                harness.event(egui::Event::PointerButton { pos, button, pressed, modifiers });
                harness.run_steps(1);
            }
        }
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(50));
            harness.run_steps(1);
        }
        harness.render().expect("render").save(format!("{dir}/fenster-{at}.png")).expect("the picture is saved");
    }
    drop(harness);
    versekit_ui::desk::forget();
}

fn window(size: egui::Vec2, scheme: String, desk: Desk) -> Harness<'static, Desk> {
    let party_time = std::env::var("PULT_PARTY_SECONDS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let state = create_render_state(default_wgpu_setup(), egui_wgpu::RendererOptions::default());
    versekit_ui::desk::remember(Some(&state));
    Harness::builder()
        .with_size(size)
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
                desk.show(&mut whole, &feed, &mut |ui, panel, _, frame| {
                    versekit_ui::desk::preview_party(
                        ui,
                        panel,
                        frame.map(|(step, time)| (step, party_time.unwrap_or(time))),
                        &scheme,
                    )
                });
            },
            desk,
        )
}

fn main() {
    let mut words = std::env::args().skip(1);
    let dir = words.next().expect("usage: pult <folder> [scheme]");
    let scheme = words.next().unwrap_or_else(|| "eis".into());
    use versekit_core::language::{Choice, set_language};
    set_language(if std::env::var("PULT_SPRACHE").is_ok_and(|word| word == "en") { Choice::En } else { Choice::Ru });
    // Nothing moves, so that two pictures can be laid over each other.
    versekit_core::motion::set_reduced(std::env::var_os("PULT_BEWEGT").is_none());
    let ships: Vec<String> = words.collect();
    if let Ok(clicks) = std::env::var("PULT_FENSTER") {
        whole(&dir, &clicks);
        return;
    }
    if let Some(list) = std::env::var_os("PULT_LISTE") {
        listed(&dir, &std::fs::read_to_string(list).expect("the list"));
        return;
    }
    let mut harness = window(SIZE, scheme, Desk::new(None, false));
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
