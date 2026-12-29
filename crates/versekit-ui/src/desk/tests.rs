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

use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, Pos2, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use versekit_core::outfit::Outfit;
use versekit_core::telemetry::biometrics::Body;
use versekit_core::telemetry::wire::Writer;
use versekit_core::telemetry::{Reader, State};

use super::draw::{Pending, SwitchCheck};
use super::page::{Asked, Desk, Feed};
use super::reach::Said;
use super::state::def;
use super::tabs::Room;

struct Seen {
    desk: Desk,
    asked: Vec<Asked>,
    live: bool,
    // Only explicit advances move desk deadlines, independent of rendering speed.
    now_ms: f64,
    telemetry: Option<State>,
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
                let live = seen.live.then_some((seen.telemetry.as_ref().unwrap_or(&state), &body));
                let feed = Feed { live, off: false, outfit: &outfit, paths: None, scheme: "eis" };
                seen.asked.extend(seen.desk.show_at(
                    ui,
                    &feed,
                    &mut |ui, panel, _, frame| {
                        if panel == "partyRoster" && frame.is_some() {
                            super::preview_party(ui, panel, frame, "eis");
                        } else {
                            ui.label(format!("party-body-{panel}"));
                        }
                    },
                    seen.now_ms,
                ));
            },
            Seen { desk, now_ms: 0.0, asked: Vec::new(), live: true, telemetry: None },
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
        drill.state_mut().now_ms += 50.0;
        drill.run_steps(1);
    }
}

#[test]
fn patrol_panel_steps_and_playback_are_clickable_without_sending_game_actions() {
    let mut scene = Desk::new(None, false);
    scene.pose(4, false, "party", 0);
    let mut drill = of(scene);
    click_on(&mut drill, &versekit_core::language::t("hk_patrol_next"));
    assert_eq!(drill.state().desk.sim.step, 1);
    click_on(&mut drill, &format!("03  {}", versekit_core::language::t("hk_patrol_step_shields")));
    assert_eq!(drill.state().desk.sim.step, 2);
    click_on(&mut drill, &versekit_core::language::t("hk_patrol_play"));
    assert!(drill.state().desk.sim.play);
    click_on(&mut drill, &versekit_core::language::t("hk_patrol_play"));
    assert!(!drill.state().desk.sim.play);
    assert!(drill.state().asked.is_empty());
}

#[test]
fn party_space_on_roster_member_opens_the_compact_scene_without_starting_playback() {
    // Nova is visible immediately. Arden must scroll into view before activation.
    for (member, offscreen) in [("Nova", false), ("Arden", true)] {
        let mut scene = Desk::new(None, false);
        scene.pose(4, false, "party", 10);
        let mut drill = of(scene);
        drill.set_size(vec2(500., 490.));
        drill.run_steps(3);
        click_on(&mut drill, &versekit_core::language::t("hk_party_ops"));
        drill
            .query_all_by(|n| n.label().is_some_and(|s| s.contains(member) && (offscreen || s.contains("52%"))))
            .next()
            .expect("roster member")
            .focus();
        if offscreen {
            key(&mut drill, Key::Enter, true, false);
            key(&mut drill, Key::Enter, false, false);
            assert!(drill.query_all_by_label("party-body-partyScene").next().is_none());
            drill.run_steps(30);
        }
        key(&mut drill, Key::Space, true, false);
        key(&mut drill, Key::Space, false, false);
        assert!(!drill.state().desk.sim.play);
        assert!(drill.query_all_by_label("party-body-partyScene").next().is_some());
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
fn an_accepted_switch_is_checked_against_the_current_ship_group_at_the_deadline() {
    let mut drill = desk(&["esp"]);
    assert_eq!(drill.state().desk.readings().b("esp"), Some(true));

    for (enabled, fresh, expected) in [
        (Some(false), true, None),
        (Some(true), true, Some("Без изменений")),
        (None, true, Some("Нет подтверждения")),
        (Some(true), false, Some("Нет подтверждения")),
    ] {
        let sent = Instant::now();
        let seen = drill.state_mut();
        seen.telemetry = None;
        seen.desk.pending.insert(
            "esp".into(),
            Pending {
                word: "Отправлено".into(),
                bad: false,
                until: f64::INFINITY,
                switch: Some(SwitchCheck::WaitingForReply { wanted: Some(false), sent }),
            },
        );
        seen.desk.reach.reply("esp", Said { word: "Принято", bad: false });
        drill.run_steps(1);
        assert_eq!(drill.state().desk.pending["esp"].word, "Проверяю");

        let at = if fresh { sent + Duration::from_millis(1) } else { sent - Duration::from_millis(1) };
        let mut settings = Writer::new();
        if let Some(enabled) = enabled {
            // Active stays on even when the pilot's enabled setting is off.
            settings = settings.message(2, Writer::new().flag(1, enabled).flag(2, true));
        }
        let flight = Writer::new().message(2, settings);
        let ship = Writer::new().message(2, Writer::new().message(8, flight));
        let mut state = State::default();
        state.take(&Writer::new().message(3, ship).finish(), at);
        state.take(&Writer::new().message(6, Writer::new()).finish(), sent + Duration::from_millis(1));
        let seen = drill.state_mut();
        seen.telemetry = Some(state);
        seen.desk.pending.get_mut("esp").unwrap().until = 0.0;
        drill.run_steps(1);
        assert_eq!(
            drill.state().desk.pending.get("esp").map(|pending| (pending.word.as_str(), pending.bad)),
            expected.map(|word| (word, true))
        );
    }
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
        drill.state_mut().now_ms += 60.0;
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
fn cruise_is_shipped_and_the_simulator_only_acknowledges_the_command() {
    let shipped = Desk::new(None, false);
    assert!(shipped.tabs.list().iter().any(|item| item.t == "cruise"));

    let mut drill = desk(&["cruise"]);
    drill.state_mut().desk.start_sim();
    drill.state_mut().desk.panel.open = false;
    pass(&mut drill, 0.5);
    let before = drill.state().desk.readings().clone();
    assert_eq!(before.b("cruise"), None);
    let at = middle(&drill, "cruise");
    click(&mut drill, at);
    pass(&mut drill, 0.6);
    let after = drill.state().desk.readings();
    assert_eq!(drill.state().desk.pending["cruise"].word, "Принято");
    assert_eq!(after.b("cruise"), None);
    assert_eq!(after.b("limiter"), before.b("limiter"));
    assert_eq!(after.b("stab"), before.b("stab"));
    assert!(sent(&drill).is_empty());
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

#[test]
fn mfd_wide_layout_keeps_flight_actions_and_navigation_above_the_controls() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    for size in [vec2(3440., 1440.), vec2(1920., 1080.), vec2(1024., 768.), vec2(3440., 1440.)] {
        drill.set_size(size);
        drill.run_steps(3);
        let all = drill.query_by_label("Править раскладку").unwrap().rect();
        let energy = drill.query_by_label(&versekit_core::language::t("tm_g_energie")).unwrap().rect();
        assert!(all.bottom() <= energy.top());
        assert!(energy.bottom() <= middle(&drill, "eSM").y);
        for action in &def("setFly").acts {
            let _ = middle(&drill, action);
        }
    }
    assert!(sent(&drill).is_empty());
    let at = middle(&drill, "gsafe");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["gsafe"]);
}

#[test]
fn mfd_missile_mode_replaces_the_gun_rows_without_sending_commands() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(0, "guns".into());
    desk.tabs.saved.displays.insert(3, "status".into());
    let mut drill = of(desk);
    let has_gun =
        |d: &Drill| d.query_all_by(|n| n.value().is_some_and(|s| s.contains("KLWE_LaserRepeater"))).next().is_some();
    for size in [vec2(1920., 1080.), vec2(500., 700.)] {
        drill.set_size(size);
        drill.run_steps(3);
        assert!(has_gun(&drill), "{size:?}");
    }
    let (mut state, _) = Reader::sample().snapshot();
    let actor = Writer::new().message(2, Writer::new().int(1, 3).int(5, 5));
    assert!(state.take(&Writer::new().message(6, actor).finish(), Instant::now()));
    drill.state_mut().telemetry = Some(state);
    pass(&mut drill, 0.2);
    assert!(!has_gun(&drill));
    let missiles = format!("{} · {}", super::words::tr("Ракеты"), super::words::tr("Нет данных"));
    assert!(drill.query_all_by(|n| n.value().as_deref() == Some(missiles.as_str())).next().is_some());
    assert!(sent(&drill).is_empty());
}

#[test]
fn mfd_weapon_switch_sends_its_own_action_after_zoom() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let label = versekit_core::language::t("tm_g_waffen");
    let tab =
        drill.query_all_by_label(&label).map(|node| node.rect().center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    click(&mut drill, tab);
    assert_eq!(drill.state().desk.tabs.saved.displays.get(&2).map(String::as_str), Some("weapons"));
    pass(&mut drill, 0.4);
    let at = middle(&drill, "stagger");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["stagger"]);
}

#[test]
fn mfd_models_turn_and_return_independently() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(1, "landing".into());
    let mut drill = of(desk);
    for (index, direction) in [(0, Key::ArrowRight), (1, Key::ArrowLeft)] {
        drill
            .query_all_by(|node| node.label().is_some_and(|label| label.starts_with("Модель.")))
            .nth(index)
            .unwrap()
            .focus();
        drill.run_steps(2);
        key(&mut drill, direction, true, false);
        key(&mut drill, direction, false, false);
    }
    let models = &drill.state().desk.display_models;
    let first = models["display-0-holo"].0.clone();
    assert!(!first.is_empty());
    assert!(!models["display-1-holo"].0.is_empty());
    assert_ne!(first, models["display-1-holo"].0);
    key(&mut drill, Key::Home, true, false);
    key(&mut drill, Key::Home, false, false);
    pass(&mut drill, 0.6);
    let desk = &drill.state().desk;
    assert_eq!(desk.display_models["display-0-holo"].0, first);
    assert!(desk.display_models["display-1-holo"].0.is_empty());
    assert!(desk.tabs.tab().vw.is_empty());
}

#[test]
fn mfd_hidden_action_scrolls_into_view_before_activation() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(3, "landing".into());
    let mut drill = of(desk);
    drill.set_size(vec2(500., 700.));
    pass(&mut drill, 0.4);
    let label = def("gear").said();
    let gear_y = |drill: &Drill| {
        drill.query_all_by_label(label).map(|node| node.rect().center().y).max_by(f32::total_cmp).unwrap()
    };
    assert!(gear_y(&drill) > 700., "gear at {} / {:?}", gear_y(&drill), drill.state().desk.tabs.tab().kind);
    drill.query_all_by_label(label).max_by_key(|node| node.rect().center().y as i32).unwrap().focus();
    key(&mut drill, Key::Enter, true, false);
    key(&mut drill, Key::Enter, false, false);
    assert!(sent(&drill).is_empty());
    drill.run_steps(30);
    assert!((0.0..660.0).contains(&gear_y(&drill)), "gear at {}", gear_y(&drill));
    key(&mut drill, Key::Enter, true, false);
    assert_eq!(sent(&drill), ["gear"]);
}

#[test]
fn mfd_pencil_edits_the_visible_instruments_and_saves_swapped_pages() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let original = drill.state().desk.tabs.saved.tabs.clone();
    click_on(&mut drill, "Править раскладку");
    for size in [
        vec2(3440., 1440.),
        vec2(1920., 1080.),
        vec2(1060., 768.),
        vec2(1059., 768.),
        vec2(540., 700.),
        vec2(539., 700.),
        vec2(500., 700.),
        vec2(1400., 860.),
    ] {
        drill.set_size(size);
        drill.run_steps(2);
        assert_eq!(drill.query_all_by_label("→").count(), 4);
        assert!(drill.query_by_label("Готово").unwrap().rect().left() > 0.);
    }
    let hide = format!("Скрыть {}", def("hull").name);
    let restore = format!("Показать {}", def("hull").name);
    let at = drill.query_by_label(&hide).unwrap().rect().center();
    down(&mut drill, at);
    drill.drop_at(at + vec2(0., 120.));
    drill.run_steps(2);
    assert!(drill.state().desk.tabs.saved.hidden_instruments.is_empty());
    click_on(&mut drill, &hide);
    click_on(&mut drill, "→");
    assert_eq!(drill.state().desk.tabs.saved.displays[&0], "energy");
    assert_eq!(drill.state().desk.tabs.saved.displays[&1], "status");
    click_on(&mut drill, "Отменить");
    assert!(drill.state().desk.tabs.saved.displays.is_empty());
    click_on(&mut drill, "Повторить");
    click_on(&mut drill, "Готово");
    assert!(sent(&drill).is_empty());
    let saved = drill.state().desk.text();
    let mut drill = of(Desk::new(Some(&saved), false));
    assert_eq!(drill.state().desk.tabs.saved.displays[&1], "status");
    click_on(&mut drill, "Править раскладку");
    drill.query_by_label(&restore).unwrap().focus();
    key(&mut drill, Key::Space, true, false);
    key(&mut drill, Key::Space, false, false);
    assert!(drill.query_by_label(&hide).is_some());
    let title = versekit_core::language::t("tm_k_spielzustand");
    click_on(&mut drill, &title);
    key(&mut drill, Key::Escape, true, false);
    key(&mut drill, Key::Escape, false, false);
    assert!(drill.state().desk.mfd_editor());
    click_on(&mut drill, &title);
    click_on(&mut drill, &versekit_core::language::t("s_bpscan_reiter"));
    click_on(&mut drill, "Готово");
    assert_eq!(drill.state().desk.tabs.saved.displays[&1], "scan");
    assert_eq!(drill.state().desk.tabs.saved.tabs, original);
    assert!(sent(&drill).is_empty());
}

#[test]
fn mfd_custom_grid_remains_editable_separately() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.tab_mut().items.pop();
    let mut drill = of(desk);
    click_on(&mut drill, "Моя сетка");
    click_on(&mut drill, "Править раскладку");
    assert!(drill.query_all_by_label("Добавить элемент").next().is_some());
    click_on(&mut drill, "Готово");
    click_on(&mut drill, "MFD");
    click_on(&mut drill, "Править раскладку");
    assert!(drill.state().desk.mfd_editor());
    assert!(sent(&drill).is_empty());
}

#[test]
fn mfd_editor_remains_clickable_with_simulator_on_narrow_screen() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.start_sim();
    desk.game_shown = true;
    let mut drill = of(desk);
    drill.set_size(vec2(500., 700.));
    drill.run_steps(3);
    let pencil = "Править раскладку";
    assert!(drill.query_by_label(pencil).unwrap().rect().left() >= 0.);
    click_on(&mut drill, pencil);
    assert!(drill.state().desk.mfd_editor());
    click_on(&mut drill, "Готово");
    assert_eq!(drill.state().desk.tabs.tab().kind, "panel");
    assert!(sent(&drill).is_empty());
}

#[test]
fn mfd_views_keep_the_layout_and_never_send_a_command_when_switching_or_editing() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let original = drill.state().desk.tabs.saved.tabs.clone();
    click_on(&mut drill, "HUD");
    click_on(&mut drill, "›");
    let saved = &drill.state().desk.tabs.saved;
    assert_eq!(saved.displays[&0], "energy");
    assert_eq!(saved.displays[&2], "hud");
    assert_eq!(saved.displays.len(), 2);
    let restored = Desk::new(Some(&drill.state().desk.text()), false);
    assert_eq!(restored.tabs.saved.displays, saved.displays);
    for size in [
        vec2(2560., 1080.),
        vec2(1920., 1080.),
        vec2(1280.0, 720.0),
        vec2(1061., 768.),
        vec2(1024., 768.),
        vec2(840.0, 640.0),
        vec2(550., 700.),
        vec2(500.0, 700.0),
        vec2(1400., 860.),
    ] {
        drill.set_size(size);
        drill.run_steps(3);
        assert_eq!(drill.state().desk.tabs.saved.tabs, original);
    }
    assert!(drill.query_by_label("Моя сетка").is_none());
    click_on(&mut drill, "Править раскладку");
    assert!(drill.state().desk.mfd_editor());
    click_on(&mut drill, "→");
    click_on(&mut drill, "Отменить");
    click_on(&mut drill, "Готово");
    drill.run_steps(3);
    assert_eq!(drill.state().desk.tabs.saved.tabs, original);
    assert!(sent(&drill).is_empty());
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
    versekit_core::motion::set_thread_reduced(false);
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

#[test]
fn mfd_reactor_requires_a_second_press_in_the_same_display_before_timeout() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(0, "energy".into());
    let mut drill = of(desk);
    let buttons: Vec<_> = drill.query_all_by_label(def("power").said()).map(|n| n.rect().center()).collect();
    assert_eq!(buttons.len(), 2);
    click(&mut drill, buttons[0]);
    click(&mut drill, buttons[1]);
    assert!(sent(&drill).is_empty());
    pass(&mut drill, 4.1);
    click(&mut drill, buttons[1]);
    assert!(sent(&drill).is_empty());
    click(&mut drill, buttons[1]);
    click(&mut drill, buttons[1]);
    assert_eq!(sent(&drill), ["power"]);
}

#[test]
fn mfd_menu_escape_and_drag_do_not_activate_power_controls() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    click_on(&mut drill, &versekit_core::language::t("tm_g_energie"));
    assert!(drill.query_all_by_label(def("power").said()).next().is_none());
    key(&mut drill, Key::Escape, true, false);
    key(&mut drill, Key::Escape, false, false);
    let at = middle(&drill, "eSM");
    down(&mut drill, at);
    drill.drop_at(at + vec2(0., 100.));
    drill.run_steps(2);
    assert!(sent(&drill).is_empty());
    click(&mut drill, at);
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["eSM"]);
}

#[test]
fn mfd_reset_needs_a_stationary_hold_and_uses_the_assignment_binding() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let reset = middle(&drill, "eReset");
    click(&mut drill, reset);
    pass(&mut drill, 1.2);
    assert!(sent(&drill).is_empty());
    down(&mut drill, reset);
    pass(&mut drill, 0.9);
    drill.drop_at(reset);
    drill.run_steps(2);
    assert_eq!(sent(&drill), ["eReset"]);
    assert_eq!(super::reach::command("eReset").unwrap().key, Some("v_engineering_assignment_reset"));
}

#[test]
fn mfd_wheel_cancels_stationary_hold_even_on_the_trigger_frame() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(0, "energy".into());
    let mut drill = of(desk);
    drill.set_size(vec2(500., 700.));
    pass(&mut drill, 0.4);
    for action in ["eReset", "eSX"] {
        let pos = middle(&drill, action);
        down(&mut drill, pos);
        drill.state_mut().now_ms += 720.0;
        drill.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -1.),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        });
        pass(&mut drill, 0.8);
        drill.drop_at(pos);
        drill.run_steps(2);
        assert!(sent(&drill).is_empty());
    }
}

#[test]
fn mfd_energy_hold_and_keyboard_use_one_command_per_gesture() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let max = middle(&drill, "eSX");
    down(&mut drill, max);
    drill.hover_at(max + vec2(0., 7.));
    pass(&mut drill, 0.7);
    assert!(sent(&drill).is_empty());
    drill.hover_at(max);
    pass(&mut drill, 0.9);
    drill.drop_at(max);
    drill.run_steps(2);
    assert!(sent(&drill).is_empty());
    let at = middle(&drill, "eTX");
    down(&mut drill, at);
    pass(&mut drill, 0.9);
    drill.drop_at(at);
    drill.run_steps(2);
    assert_eq!(sent(&drill), ["eTX"]);
    drill.query_all_by_label(def("eWM").said()).next().unwrap().focus();
    drill.run_steps(2);
    key(&mut drill, Key::Space, true, false);
    key(&mut drill, Key::Space, true, true);
    key(&mut drill, Key::Space, false, false);
    assert_eq!(sent(&drill), ["eTX", "eWM"]);
    drill.state_mut().live = false;
    drill.run_steps(1);
    assert!(!drill.state().desk.on());
    drill.run_steps(2);
    let at = middle(&drill, "eSM");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["eTX", "eWM"]);
}

#[test]
fn mfd_disconnect_between_ticks_cancels_a_hold_even_if_the_link_returns() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    let mut drill = of(desk);
    let reset = middle(&drill, "eReset");
    down(&mut drill, reset);
    pass(&mut drill, 0.6);
    drill.state_mut().live = false;
    drill.run_steps(1);
    drill.state_mut().live = true;
    pass(&mut drill, 0.3);
    drill.drop_at(reset);
    drill.run_steps(2);
    assert!(sent(&drill).is_empty());
    down(&mut drill, reset);
    pass(&mut drill, 0.9);
    drill.drop_at(reset);
    drill.run_steps(2);
    assert_eq!(sent(&drill), ["eReset"]);
}

#[test]
fn mfd_touch_release_before_pointer_gone_activates_only_a_tap() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "panel").unwrap();
    desk.tabs.choose(at);
    desk.tabs.saved.displays.insert(0, "energy".into());
    let mut drill = of(desk);
    drill.set_size(vec2(500., 700.));
    pass(&mut drill, 0.4);
    let touch =
        |pos, phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos, force: None };
    let release = |drill: &mut Drill, pos| {
        drill.input_mut().events.extend([
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::PointerGone,
            touch(pos, egui::TouchPhase::End),
        ]);
        drill.step();
    };
    let max = middle(&drill, "eSX");
    drill.event(touch(max, egui::TouchPhase::Start));
    down(&mut drill, max);
    let end = max - vec2(0., 64.);
    drill.hover_at(max - vec2(0., 16.));
    drill.step();
    drill.event(touch(end, egui::TouchPhase::Move));
    drill.hover_at(end);
    pass(&mut drill, 0.9);
    release(&mut drill, end);
    assert!(sent(&drill).is_empty());
    assert!(middle(&drill, "eSX").y < max.y);
    let at = middle(&drill, "eSM");
    drill.event(touch(at, egui::TouchPhase::Start));
    down(&mut drill, at);
    release(&mut drill, at);
    assert_eq!(sent(&drill), ["eSM"]);
}

#[test]
fn flight_deck_resize_keeps_gear_and_cancels_dragged_holds() {
    let mut drill = of(Desk::new(None, false));
    let initial = drill.state().desk.tabs.list().to_vec();
    for width in [980., 979., 500., 1600.] {
        drill.set_size(vec2(width, 700.));
        drill.run_steps(3);
        for act in ["gear", "doors", "lights", "vtol", "atc", "power", "cruise"] {
            let at = middle(&drill, act);
            assert!(at.x > 0. && at.x < width && at.y > 0. && at.y < 700., "{act} at {at:?}");
        }
    }
    let at = middle(&drill, "doors");
    down(&mut drill, at);
    drill.hover_at(at + vec2(0., 12.));
    pass(&mut drill, 0.8);
    drill.drop_at(at);
    drill.run_steps(2);
    assert!(sent(&drill).is_empty());
    assert_eq!(drill.state().desk.tabs.list(), initial);
    let at = middle(&drill, "gear");
    click(&mut drill, at);
    assert_eq!(sent(&drill), ["gear"]);
}

#[test]
fn gear_reading_survives_dispatch_and_reply() {
    let mut scene = Desk::new(None, false);
    scene.pose(0, false, "landing", 2);
    let mut drill = of(scene);
    drill.set_size(vec2(500., 700.));
    drill.run_steps(2);
    let gear = middle(&drill, "gear");
    click(&mut drill, gear);
    let reading = |drill: &Drill, state: &str, reply: &str| {
        drill
            .query_all_by(|n| n.label().is_some_and(|s| s.contains(state) && s.contains(reply)))
            .any(|n| n.rect().contains(gear))
    };
    assert!(reading(&drill, "Выпущено", "Отправлено"));
    pass(&mut drill, 0.5);
    drill.state_mut().desk.reach.reply("gear", Said { word: "Принято", bad: false });
    drill.run_steps(1);
    assert!(reading(&drill, "Убирается", "Принято"));
}

#[test]
fn foot_keeps_the_watch_during_focus_resize_and_signal_loss() {
    let _guard = crate::language_lock();
    versekit_core::language::set_thread_language(versekit_core::language::Choice::Ru);
    let mut scene = Desk::new(None, false);
    let at = scene.tabs.saved.tabs.iter().position(|tab| tab.kind == "foot").unwrap();
    scene.pose_idle(at);
    let layout = scene.text();
    let mut drill = of(scene);
    let zoom = super::words::tr("Увеличить голограмму");
    let restore = super::words::tr("Вернуть приборы");
    for width in [2560., 1920., 1024., 840., 839., 500.] {
        drill.set_size(vec2(width, 700.));
        drill.run_steps(2);
        let rect = drill.get_by_label(&zoom).rect();
        assert!(rect.width() >= 44. && rect.height() >= 44.);
        assert!(rect.right() <= width);
    }
    let actor = Writer::new().message(3, Writer::new().flag(3, false));
    let mut state = State::default();
    state.take(&Writer::new().message(6, actor).finish(), Instant::now());
    drill.state_mut().telemetry = Some(state);
    drill.run_steps(2);
    let hazard = format!("!  {}  {}", super::words::tr("Воздух непригоден"), super::words::tr("Проверь шлем"));
    assert!(drill.query_all_by_label(&hazard).next().is_some());
    let at = drill.get_by_label(&zoom).rect().center();
    down(&mut drill, at);
    drill.hover_at(at + vec2(0., 85.));
    drill.step();
    drill.drop_at(at + vec2(0., 85.));
    drill.run_steps(2);
    click_on(&mut drill, &zoom);
    assert!(drill.query_all_by_label(&hazard).next().is_some());
    drill.set_size(vec2(839., 306.));
    drill.run_steps(2);
    drill.get_by_label(&restore).focus();
    drill.run_steps(2);
    drill.state_mut().live = false;
    pass(&mut drill, 0.3);
    assert!(
        drill.query_all_by_label(&format!("{}  —", versekit_core::language::t("tm_w_sauerstoff"))).next().is_some()
    );
    assert!(drill.query_all_by_label(&hazard).next().is_none());
    key(&mut drill, Key::Enter, true, false);
    key(&mut drill, Key::Enter, true, true);
    key(&mut drill, Key::Enter, false, false);
    assert!(drill.query_all_by_label(&zoom).next().is_some());
    drill.set_size(vec2(500., 700.));
    drill.run_steps(2);
    drill.state_mut().telemetry = None;
    drill.state_mut().live = true;
    pass(&mut drill, 0.3);
    let edge = drill.get_by_label(&zoom).rect().min + vec2(3.0, 3.0);
    let touch =
        |phase| Event::Touch { device_id: egui::TouchDeviceId(4), id: egui::TouchId(1), phase, pos: edge, force: None };
    drill.event(touch(egui::TouchPhase::Start));
    down(&mut drill, edge);
    drill.event(touch(egui::TouchPhase::Cancel));
    drill.event(Event::PointerGone);
    drill.run_steps(2);
    assert!(drill.query_all_by_label(&zoom).next().is_some());
    drill.event(touch(egui::TouchPhase::Start));
    down(&mut drill, edge);
    drill.drop_at(edge);
    drill.event(touch(egui::TouchPhase::End));
    drill.run_steps(2);
    drill.get_by_label(&restore).focus();
    drill.run_steps(2);
    key(&mut drill, Key::Space, true, false);
    key(&mut drill, Key::Space, true, true);
    key(&mut drill, Key::Space, false, false);
    assert!(drill.query_all_by_label(&zoom).next().is_some());
    assert_eq!(drill.state().desk.text(), layout);
    assert!(sent(&drill).is_empty());
}

#[test]
fn saved_flight_deck_upgrades_only_the_view() {
    let mut desk = Desk::new(None, false);
    let tab = desk.tabs.tab_mut();
    for items in std::iter::once(&mut tab.items).chain(tab.sit.values_mut()) {
        items.retain(|it| it.t != "cruise");
        for it in items {
            match it.t.as_str() {
                "mode" => it.w = 6.,
                "limiter" => (it.x, it.w) = (44., 6.),
                _ => {}
            }
        }
    }
    let saved = desk.tabs.text();
    let mut drill = of(Desk::new(Some(&saved), false));
    for width in [2752., 500.] {
        drill.set_size(vec2(width, 700.));
        drill.run_steps(3);
        assert!(middle(&drill, "gear").y > 480.);
        assert!(middle(&drill, "cruise").x < width);
    }
    assert_eq!(drill.state().desk.tabs.text(), saved);

    let tab = desk.tabs.tab_mut();
    tab.pin = "landing".into();
    let systems = tab.sit.get_mut("landing").unwrap().iter_mut().find(|it| it.t == "systems").unwrap();
    systems.set("hold", Some(true.into()));
    let saved = desk.tabs.text();
    let mut drill = of(Desk::new(Some(&saved), false));
    let at = middle(&drill, "gear");
    assert!(at.y < 750.);
    click(&mut drill, at);
    assert!(sent(&drill).is_empty());
    pass(&mut drill, 1.2);
    down(&mut drill, at);
    pass(&mut drill, 0.9);
    drill.drop_at(at);
    drill.run_steps(2);
    assert_eq!(sent(&drill), ["gear"]);
    assert_eq!(drill.state().desk.tabs.text(), saved);
}
