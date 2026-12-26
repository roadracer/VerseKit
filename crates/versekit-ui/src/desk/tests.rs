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

//! The desk under the hand of a player: what a press asks of the game, and what never asks anything.

use std::time::Duration;

use egui::{Event, Key, Modifiers, Pos2, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use versekit_core::outfit::Outfit;
use versekit_core::telemetry::Reader;
use versekit_core::telemetry::biometrics::Body;

use super::page::{Asked, Desk, Feed};
use super::state::def;
use super::tabs::Room;

struct Seen {
    desk: Desk,
    asked: Vec<Asked>,
    live: bool,
}

type Drill = Harness<'static, Seen>;

/// A desk with one tab of its own that holds `kinds` side by side.
fn desk(kinds: &[&str]) -> Drill {
    let mut desk = Desk::new(None, false);
    desk.tabs.add_tab();
    for (at, kind) in kinds.iter().enumerate() {
        desk.tabs.add(kind, Room { x: 2.0 + 14.0 * at as f64, y: 2.0, w: 12.0, h: 8.0 });
    }
    desk.tabs.set_edit(false);
    of(desk)
}

fn of(desk: Desk) -> Drill {
    super::paint::forget_symbols();
    let mut drill = Harness::builder()
        .with_size(vec2(1400.0, 860.0))
        .with_context_setup(crate::install)
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, seen: &mut Seen| {
                let outfit = Outfit::default();
                // A ship in flight, as the game tells it.
                let (state, _) = Reader::sample().snapshot();
                let body = Body::default();
                let live = seen.live.then_some((&state, &body));
                let feed = Feed { live, off: false, outfit: &outfit, paths: None, scheme: "eis" };
                seen.asked.extend(seen.desk.show(ui, &feed, &mut |ui, panel, _| {
                    ui.label(format!("party-body-{panel}"));
                }));
            },
            Seen { desk, asked: Vec::new(), live: true },
        );
    drill.run_steps(3);
    // Until then the desk counts no press: its tab was only just chosen.
    pass(&mut drill, 0.6);
    drill
}

fn sent(drill: &Drill) -> Vec<String> {
    drill.state().desk.reach.asked.borrow().clone()
}

fn middle(drill: &Drill, act: &str) -> Pos2 {
    let name = def(act).said().to_string();
    let node = drill.query_all_by(|node| node.label().is_some_and(|label| label.starts_with(&name)));
    node.map(|node| node.rect().center()).next().unwrap_or_else(|| panic!("{name} is on the desk"))
}

fn down(drill: &mut Drill, at: Pos2) {
    drill.hover_at(at);
    drill.run_steps(1);
    drill.drag_at(at);
    drill.run_steps(1);
}

fn click(drill: &mut Drill, at: Pos2) {
    down(drill, at);
    drill.drop_at(at);
    drill.run_steps(2);
}

fn click_on(drill: &mut Drill, name: &str) {
    let at = drill.query_all_by_label(name).next().unwrap_or_else(|| panic!("{name} is on the desk")).rect().center();
    click(drill, at);
}

fn key(drill: &mut Drill, key: Key, pressed: bool, repeat: bool) {
    drill.event(Event::Key { key, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE });
    drill.run_steps(1);
}

/// Lets `seconds` pass, drawing all the while.
fn pass(drill: &mut Drill, seconds: f64) {
    for _ in 0..(seconds / 0.05).ceil() as usize {
        std::thread::sleep(Duration::from_millis(50));
        drill.run_steps(1);
    }
}

#[test]
fn party_editor_exposes_only_layout_controls() {
    let mut drill = desk(&["partyManage"]);
    assert!(drill.query_all_by_label("party-body-partyManage").next().is_some());
    drill.state_mut().desk.tabs.set_edit(true);
    drill.run_steps(2);
    assert!(drill.query_all_by_label("party-body-partyManage").next().is_none());
    assert!(sent(&drill).is_empty());
}

#[test]
fn one_press_asks_the_game_for_one_action() {
    let mut drill = desk(&["gear", "lights"]);
    let at = middle(&drill, "gear");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["gear"]);
    // While the answer stands on the button a second click counts for nothing.
    click(&mut drill, at);
    pass(&mut drill, 0.3);
    assert_eq!(sent(&drill), ["gear"]);
    let at = middle(&drill, "lights");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["gear", "lights"]);
}

#[test]
fn a_press_that_ends_beside_the_button_asks_nothing() {
    let mut drill = desk(&["gear"]);
    let at = middle(&drill, "gear");
    down(&mut drill, at);
    drill.hover_at(at + Vec2::new(500.0, 300.0));
    drill.run_steps(1);
    drill.drop_at(at + Vec2::new(500.0, 300.0));
    drill.run_steps(2);
    assert!(sent(&drill).is_empty());
}

#[test]
fn a_key_that_repeats_itself_presses_once() {
    let mut drill = desk(&["lights"]);
    drill.query_all_by_label(def("lights").said()).next().expect("the button").focus();
    drill.run_steps(2);
    key(&mut drill, Key::Enter, true, false);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(60));
        key(&mut drill, Key::Enter, true, true);
    }
    key(&mut drill, Key::Enter, false, false);
    assert_eq!(sent(&drill), ["lights"]);
}

#[test]
fn a_button_to_hold_asks_only_after_it_was_held() {
    let act = super::state::defs().iter().find(|d| d.hold).map(|d| d.id.clone()).expect("a button to hold");
    let mut drill = desk(&[&act]);
    let at = middle(&drill, &act);
    click(&mut drill, at);
    assert!(sent(&drill).is_empty(), "a short press");
    pass(&mut drill, 1.3);
    down(&mut drill, at);
    pass(&mut drill, 1.0);
    assert_eq!(sent(&drill), std::slice::from_ref(&act), "held");
    pass(&mut drill, 1.0);
    drill.drop_at(at);
    drill.run_steps(2);
    assert_eq!(sent(&drill), [act], "held on: still once");
}

#[test]
fn neither_the_editing_nor_the_simulator_sends_anything() {
    let mut drill = desk(&["gear", "lights"]);
    let at = middle(&drill, "gear");
    drill.state_mut().desk.set_edit(true);
    drill.run_steps(2);
    click(&mut drill, at);
    pass(&mut drill, 0.3);
    drill.state_mut().desk.set_edit(false);
    drill.state_mut().desk.start_sim();
    drill.state_mut().desk.panel.open = false;
    pass(&mut drill, 0.4);
    let before = drill.state().desk.readings().clone();
    let at = middle(&drill, "lights");
    click(&mut drill, at);
    pass(&mut drill, 1.0);
    assert!(sent(&drill).is_empty());
    assert_ne!(before.b("lights"), drill.state().desk.readings().b("lights"), "the simulator took it");
    assert!(drill.state().asked.is_empty());
}

#[test]
fn without_the_game_no_button_asks_anything() {
    let mut drill = desk(&["gear", "lights"]);
    drill.state_mut().live = false;
    pass(&mut drill, 0.4);
    for act in ["gear", "lights"] {
        let at = middle(&drill, act);
        click(&mut drill, at);
    }
    assert!(sent(&drill).is_empty());
}

#[test]
fn a_page_button_only_opens_its_page() {
    let mut drill = desk(&["pgHangar"]);
    let at = middle(&drill, "pgHangar");
    click(&mut drill, at);
    assert_eq!(drill.state().asked, [Asked::Page("hf_hangar")]);
    assert!(sent(&drill).is_empty());
}

#[test]
fn an_element_is_added_with_two_clicks_and_taken_back() {
    let mut drill = desk(&["gear"]);
    click_on(&mut drill, "Править раскладку");
    assert!(drill.state().desk.tabs.edit);
    click_on(&mut drill, "Добавить элемент");
    pass(&mut drill, 0.3);
    drill.event(Event::Text(def("lights").name.clone()));
    pass(&mut drill, 0.2);
    click_on(&mut drill, &def("lights").name);
    assert_eq!(drill.state().desk.tabs.list().len(), 2);
    assert_eq!(drill.state().desk.tabs.list()[1].t, "lights");
    click_on(&mut drill, "Отменить");
    assert_eq!(drill.state().desk.tabs.list().len(), 1);
    click_on(&mut drill, "Повторить");
    assert_eq!(drill.state().desk.tabs.list().len(), 2);
    click_on(&mut drill, "Готово");
    assert!(!drill.state().desk.tabs.edit);
}

#[test]
fn escape_closes_what_is_open_first_then_the_choice_then_the_editing() {
    let mut drill = desk(&["gear"]);
    let at = middle(&drill, "gear");
    click_on(&mut drill, "Править раскладку");
    click(&mut drill, at);
    assert_eq!(drill.state().desk.tabs.picked.len(), 1);
    // The plus of a free place, which lies on the canvas: the press is its own.
    click_on(&mut drill, "Добавить элемент");
    assert_eq!(drill.state().desk.tabs.picked.len(), 1, "the choice stays under the list");
    for (popped, picked, edit) in [(false, 1, true), (false, 0, true), (false, 0, false)] {
        key(&mut drill, Key::Escape, true, false);
        key(&mut drill, Key::Escape, false, false);
        let desk = &drill.state().desk;
        assert_eq!(
            (!matches!(desk.pop, super::boxes::Pop::None), desk.tabs.picked.len(), desk.tabs.edit),
            (popped, picked, edit)
        );
    }
}

#[test]
fn an_element_follows_the_hand_and_its_place_is_kept() {
    let mut drill = desk(&["gear"]);
    let at = middle(&drill, "gear");
    drill.state_mut().desk.set_edit(true);
    drill.run_steps(2);
    let before = drill.state().desk.tabs.list()[0].clone();
    down(&mut drill, at);
    for step in 1..=10 {
        drill.hover_at(at + vec2(30.0, 20.0) * step as f32);
        drill.run_steps(1);
    }
    drill.drop_at(at + vec2(300.0, 200.0));
    drill.run_steps(2);
    let after = drill.state().desk.tabs.list()[0].clone();
    assert!(after.x > before.x && after.y > before.y, "{before:?} {after:?}");
    assert_eq!((after.w, after.h), (before.w, before.h));
    let again = Desk::new(Some(&drill.state().desk.text()), false);
    assert_eq!(again.tabs.list()[0], after);
}

/// Every shipped tab, used and edited, in both sizes of a second screen: nothing panics and nothing is sent.
#[test]
fn every_shipped_tab_is_drawn_and_sends_nothing_by_itself() {
    let mut drill = of(Desk::new(None, true));
    let tabs = drill.state().desk.tabs.saved.tabs.len();
    drill.state_mut().desk.start_sim();
    for size in [vec2(1920.0, 1080.0), vec2(1280.0, 720.0)] {
        drill.set_size(size);
        for at in 0..tabs {
            for edit in [false, true] {
                drill.state_mut().desk.tabs.choose(at);
                drill.state_mut().desk.set_edit(edit);
                pass(&mut drill, 0.3);
            }
            drill.state_mut().desk.set_edit(false);
        }
    }
    assert!(sent(&drill).is_empty());
}

#[test]
fn a_model_turned_with_the_mouse_glides_back_when_it_is_let_go_of() {
    let mut drill = of(Desk::new(None, false));
    let views = |drill: &Drill| drill.state().desk.tabs.tab().vw.clone();
    let model = drill
        .query_all_by(|node| node.label().is_some_and(|label| label.starts_with("Модель.")))
        .map(|node| node.rect().center())
        .next()
        .expect("the model is on the desk");
    assert!(views(&drill).is_empty());
    down(&mut drill, model);
    drill.hover_at(model + Vec2::new(120.0, 20.0));
    drill.run_steps(2);
    let turned = views(&drill);
    assert_eq!(turned.len(), 1, "it follows the mouse");
    pass(&mut drill, 0.6);
    assert_eq!(views(&drill), turned, "held, it stays");
    drill.drop_at(model + Vec2::new(120.0, 20.0));
    drill.run_steps(1);
    assert!(!views(&drill).is_empty(), "on its way, not there at once");
    pass(&mut drill, 0.6);
    assert!(views(&drill).is_empty(), "back as it stood");
}
