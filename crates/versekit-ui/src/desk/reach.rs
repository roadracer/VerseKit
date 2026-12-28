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

//! How a press on the desk reaches the game: once, only by the hand of the player, and never for a button without a
//! way. First through the telemetry, where the game takes the action itself; else with the key of the player, after
//! the game was brought to the front.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::Context;
use versekit_core::controls::Timing;
use versekit_core::game_keys::Key;
use versekit_core::key_send;
use versekit_core::paths::Paths;
use versekit_core::streamdeck_keys::{KeySink, MARGIN, SHORTEST, WATCH_EVERY};
use versekit_core::telemetry::action::{Failure, Fired, Listing, Press, Probe, Status, USUALLY_LISTED};
use versekit_core::{joysticks, screen_grab};
use versekit_gamedata::control_profile::{self, Freshness};

use crate::game_press::{Binding, ForegroundKeys, ProfileMark};
use crate::key_rescue;

const LOOK: Duration = Duration::from_secs(1);
/// How long the game may take to come to the front.
const FRONT: Duration = Duration::from_secs(1);
/// The game reads its keys anew after it came to the front.
const SETTLE: Duration = Duration::from_millis(120);
/// The longest an action of the game wants its key held.
const HELD_MOST: u32 = 3000;
const RELEASES: usize = 3;
const NO_COMMAND: &str = "Команда недоступна";

/// An action of the game: its key, and its name for the telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub key: Option<&'static str>,
    pub direct: &'static str,
}

const COMMANDS: [(&str, &str); 78] = [
    ("gear", "v_toggle_landing_system"),
    ("doors", "v_toggle_all_doors"),
    ("locks", "v_toggle_all_doorlocks"),
    ("lights", "v_lights"),
    ("power", "v_power_toggle"),
    ("ready", "v_flightready"),
    ("docking", "v_toggle_docking_request"),
    ("mode", "v_master_mode_cycle"),
    ("vtol", "v_vtol_toggle"),
    ("limiter", "v_ifcs_speed_limiter_toggle"),
    ("decoupled", "v_ifcs_vector_decoupling_toggle"),
    ("gravity", "v_ifcs_gravity_compensation_toggle"),
    ("prox", "v_ifcs_proximity_assist_toggle"),
    ("gsafe", "v_ifcs_toggle_gforce_safety"),
    ("esp", "v_ifcs_toggle_esp"),
    ("stab", "v_ifcs_stability_toggle"),
    ("core", "v_ifcs_core_toggle"),
    ("wind", "v_ifcs_wind_compensation_toggle"),
    ("aero", "v_ifcs_command_toggle"),
    ("stagger", "v_weapon_staggered_fire_toggle"),
    ("lines", "v_weapon_pip_prec_line_toggle"),
    ("onepip", "v_weapon_pip_combination_type_toggle"),
    ("fade", "v_weapon_pip_fade_toggle"),
    ("lag", "v_weapon_pip_toggle_lead_lag"),
    ("big", "v_weapon_ui_scale_toggle"),
    ("hud", "v_flight_advanced_hud_toggle"),
    ("modeFly", "v_toggle_flight_mode"),
    ("modeQt", "v_toggle_quantum_mode"),
    ("modeGuns", "v_toggle_guns_mode"),
    ("modeScan", "v_toggle_scan_mode"),
    ("modeMine", "v_toggle_mining_mode"),
    ("modeSalv", "v_toggle_salvage_mode"),
    ("modeFuel", "v_toggle_refuel_mode"),
    ("eWT", "v_power_toggle_weapons"),
    ("eWL", "v_engineering_assignment_weapons_decrease"),
    ("eWM", "v_engineering_assignment_weapons_increase"),
    ("eReset", "v_engineering_assignment_reset"),
    ("eWX", "v_engineering_assignment_weapons_max"),
    ("eST", "v_power_toggle_shields"),
    ("eSL", "v_engineering_assignment_shields_decrease"),
    ("eSM", "v_engineering_assignment_shields_increase"),
    ("eSX", "v_engineering_assignment_shields_max"),
    ("eTT", "v_power_toggle_thrusters"),
    ("eTL", "v_engineering_assignment_engine_decrease"),
    ("eTM", "v_engineering_assignment_engine_increase"),
    ("eTX", "v_engineering_assignment_engine_max"),
    ("gimbal", "v_weapon_gimbals_state_toggle"),
    ("sdF", "v_shield_raise_level_forward"),
    ("sdB", "v_shield_raise_level_back"),
    ("sdL", "v_shield_raise_level_left"),
    ("sdR", "v_shield_raise_level_right"),
    ("sdZ", "v_shield_reset_level"),
    ("lightamp", "v_light_amplification_toggle"),
    ("flash", "toggle_flashlight"),
    ("helmet", "toggleEquipHelmet"),
    ("mobi", "mobiglas"),
    ("radarPing", "v_invoke_ping"),
    ("hail", "v_target_hail"),
    ("atc", "v_atc_request"),
    ("starmap", "v_starmap"),
    ("mfd0", "v_mfd_interact_cycle_backwards_short"),
    ("mfd1", "v_mfd_interact_cycle_forwards_short"),
    ("mfd2", "v_mfd_select_view_self_status_short"),
    ("mfd3", "v_mfd_select_view_target_status_short"),
    ("mfd4", "v_mfd_select_view_resource_network_short"),
    ("mfd5", "v_mfd_select_view_diagnostics_short"),
    ("mfd6", "v_mfd_select_view_scanning_short"),
    ("mfd7", "v_mfd_select_view_comms_short"),
    ("mfd8", "v_mfd_movement_up_short"),
    ("mfd9", "v_mfd_movement_down_short"),
    ("mfd10", "v_mfd_movement_left_short"),
    ("mfd11", "v_mfd_movement_right_short"),
    ("mfd12", "v_mfd_select_view_configuration_short"),
    ("mfd13", "v_mfd_select_view_ifcs_short"),
    // The page of the hangar and of the routes are no actions of the game.
    ("pgHangar", ""),
    ("pgRoutes", ""),
    ("systems", ""),
    ("eW", ""),
];

/// What a button of the desk does in the game.
pub fn command(act: &str) -> Option<Command> {
    if act == "cruise" {
        return Some(Command { key: None, direct: "v_ifcs_throttle_swap_mode" });
    }
    if let Some(at) = act.strip_prefix("em").and_then(|at| at.parse::<usize>().ok()) {
        let name = USUALLY_LISTED.get(at).filter(|name| name.starts_with("emote_"))?;
        return Some(Command { key: Some(name), direct: name });
    }
    let (_, key) = COMMANDS.iter().find(|(id, key)| *id == act && !key.is_empty())?;
    // What switches a working mode on is named differently for the telemetry.
    let direct = versekit_core::telemetry::controls::all().find(|control| control.action == *key);
    Some(Command { key: Some(key), direct: direct.map_or(key, |control| control.direct) })
}

/// The keys of an action and how long they stay down for one press.
fn chord(binding: &Binding) -> Option<(&[Key], Duration)> {
    let keys = binding.keyboard_chord()?;
    let long = match binding.timing? {
        Timing::Follow => MARGIN,
        Timing::Within(ms) if Duration::from_millis(ms.into()) > SHORTEST => SHORTEST,
        Timing::AtLeast(ms) if ms <= HELD_MOST => Duration::from_millis(ms.into()) + MARGIN,
        _ => return None,
    };
    Some((keys, long))
}

/// What a button says after the game answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub word: &'static str,
    pub bad: bool,
}

const fn said(word: &'static str) -> Said {
    Said { word, bad: false }
}

const fn failed(word: &'static str) -> Said {
    Said { word, bad: true }
}

fn answer(fired: &Fired) -> Said {
    match fired {
        Fired::Done => said("Принято"),
        Fired::Refused(Status::MapInactive, _) => failed("Не в кресле"),
        Fired::Refused(Status::Filtered, _) => failed("Игра блокирует"),
        Fired::NoServer | Fired::Failed(Failure::NoAnswer) => failed("Нет ответа"),
        _ => failed("Отказ"),
    }
}

struct Keys {
    mark: ProfileMark,
    /// The binding of each action; none where they could not be read.
    list: Option<HashMap<&'static str, Binding>>,
}

fn read(paths: &Paths, mark: ProfileMark) -> Keys {
    let list = || {
        let (profile, freshness) = control_profile::profile_now(paths);
        if freshness != Freshness::Current {
            return None;
        }
        let own = match &mark.own {
            Some(file) => joysticks::read_bindings(&file.path)?,
            None => Vec::new(),
        };
        let emotes = USUALLY_LISTED.iter().copied().filter(|name| name.starts_with("emote_"));
        let all = COMMANDS.iter().map(|(_, key)| *key).filter(|key| !key.is_empty()).chain(emotes);
        Some(all.map(|action| (action, Binding::resolve(action, &own, &profile))).collect())
    };
    let list = list();
    Keys { mark, list }
}

pub struct Reach {
    probe: Option<Probe>,
    listing: Listing,
    keys: Option<Keys>,
    reading: Option<Receiver<Keys>>,
    looked: Option<Instant>,
    /// The keys were looked for at least once.
    known: bool,
    tell: Sender<(String, Said)>,
    told: Receiver<(String, Said)>,
    /// What was asked of the game; the tests send nothing.
    #[cfg(test)]
    pub asked: std::cell::RefCell<Vec<String>>,
}

impl Default for Reach {
    fn default() -> Reach {
        let (tell, told) = channel();
        Reach {
            probe: None,
            listing: Listing::NoServer,
            keys: None,
            reading: None,
            looked: None,
            known: false,
            tell,
            told,
            #[cfg(test)]
            asked: std::cell::RefCell::default(),
        }
    }
}

impl Reach {
    /// Looks after the keys of the player and what the game takes. Reads only; `paths` is none on the sample.
    pub fn refresh(&mut self, ctx: &Context, paths: Option<&Paths>, now: Instant) {
        let Some(paths) = paths.filter(|_| !cfg!(test)) else { return };
        if let Some(keys) = self.reading.as_ref().and_then(|reading| reading.try_recv().ok()) {
            (self.keys, self.reading, self.known) = (Some(keys), None, true);
        }
        if self.looked.is_some_and(|looked| now - looked < LOOK) {
            return;
        }
        self.looked = Some(now);
        let probe = self.probe.get_or_insert_with(|| {
            let own = paths.working_copy();
            let key = versekit_core::telemetry::passphrase_of(paths.working_copy());
            Probe::new(key, move || versekit_core::telemetry::enabled(&own))
        });
        self.listing = probe.listing();
        if self.reading.is_some() {
            return;
        }
        let Some(mark) = ProfileMark::read(paths) else {
            (self.keys, self.known) = (None, true);
            return;
        };
        if self.keys.as_ref().is_some_and(|keys| keys.mark == mark && keys.list.is_some()) {
            return;
        }
        let (ready, coming) = channel();
        self.reading = Some(coming);
        let (paths, ctx) = (paths.working_copy(), ctx.clone());
        std::thread::spawn(move || {
            let _gone = ready.send(read(&paths, mark));
            ctx.request_repaint();
        });
    }

    fn binding(&self, key: &str) -> Option<&Binding> {
        self.keys.as_ref()?.list.as_ref()?.get(key)
    }

    fn takes(&self, name: &str) -> bool {
        self.listing.takes_name(name)
    }

    /// Why `act` cannot reach the game. While a key binding is still being read, it may become available.
    pub fn unavailable(&self, act: &str) -> Option<&'static str> {
        let command = command(act)?;
        if self.takes(command.direct) {
            return None;
        }
        let Some(key) = command.key else { return Some(NO_COMMAND) };
        (self.known && self.binding(key).and_then(chord).is_none()).then_some("Нет клавиши")
    }

    /// The first word after a press of `act`.
    pub fn first_word(&self, act: &str) -> &'static str {
        match command(act) {
            Some(command) if command.key.is_some() && !self.takes(command.direct) => "Перехожу в игру",
            _ => "Отправлено",
        }
    }

    /// One press of the player: one action, sent in a thread, as the answer takes a moment.
    pub fn press(&self, act: &str, ctx: &Context) {
        #[cfg(test)]
        self.asked.borrow_mut().push(act.to_string());
        let (tell, act, ctx) = (self.tell.clone(), act.to_string(), ctx.clone());
        let Some(command) = command(&act) else { return };
        let say = move |said: Said| {
            let _gone = tell.send((act, said));
            ctx.request_repaint();
        };
        if self.takes(command.direct)
            && let Some(probe) = self.probe.clone()
        {
            let press = Press::by_player();
            std::thread::spawn(move || say(answer(&probe.fire_named(command.direct, press))));
            return;
        }
        let Some(key) = command.key else {
            say(failed(NO_COMMAND));
            return;
        };
        let way = self.binding(key).and_then(chord).map(|(keys, long)| (keys.to_vec(), long));
        let folder = self.keys.as_ref().map(|keys| keys.mark.folder.clone());
        let (Some((keys, long)), Some(folder)) = (way, folder) else {
            say(failed("Нет клавиши"));
            return;
        };
        std::thread::spawn(move || say(press_key(&keys, long, &folder)));
    }

    /// What the game answered since the last look.
    pub fn answers(&self) -> Vec<(String, Said)> {
        self.told.try_iter().collect()
    }

    #[cfg(test)]
    pub fn reply(&self, act: &str, reply: Said) {
        self.tell.send((act.into(), reply)).unwrap();
    }
}

/// Brings the game to the front and sends its key down and up, once. Nothing is sent where the game does not come.
fn press_key(keys: &[Key], long: Duration, folder: &str) -> Said {
    let sink = ForegroundKeys::new(folder);
    if !sink.game_in_front() {
        if !screen_grab::bring_game_front(folder) {
            return failed("Игра не вышла вперёд");
        }
        let until = Instant::now() + FRONT;
        while !sink.game_in_front() {
            if Instant::now() >= until {
                return failed("Игра не вышла вперёд");
            }
            std::thread::sleep(WATCH_EVERY);
        }
        std::thread::sleep(SETTLE);
    }
    send(&sink, keys, long)
}

fn send(sink: &dyn KeySink, keys: &[Key], long: Duration) -> Said {
    let sent = sink.send(&key_send::key_events(keys, false)).is_ok();
    let until = Instant::now() + if sent { long } else { Duration::ZERO };
    while let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
        // A key lost with the game out of sight goes up at once.
        if !sink.game_in_front() {
            break;
        }
        key_rescue::beat();
        std::thread::sleep(left.min(WATCH_EVERY));
    }
    // Also after a down that failed: a part of it may have come through.
    let up = key_send::key_events(keys, true);
    for _ in 0..RELEASES {
        if sink.send(&up).is_ok() {
            break;
        }
        std::thread::sleep(WATCH_EVERY);
    }
    if sent { said("Нажато") } else { failed("Отказ") }
}

#[cfg(test)]
mod tests {
    use super::super::state::defs;
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use versekit_core::game_binding::How;
    use versekit_core::key_send::{KeyEvent, SendError};
    use versekit_core::telemetry::action::{HELD, HELD_DOWN, forbidden};
    use versekit_core::telemetry::controls::Guard;

    #[derive(Default)]
    struct Sink {
        away: AtomicBool,
        events: Mutex<Vec<KeyEvent>>,
        refuse: AtomicBool,
    }

    impl KeySink for Sink {
        fn game_in_front(&self) -> bool {
            !self.away.load(Relaxed)
        }

        fn send(&self, events: &[KeyEvent]) -> Result<(), SendError> {
            self.events.lock().unwrap().extend_from_slice(events);
            let down = events.iter().any(|event| !event.up);
            if down && self.refuse.load(Relaxed) { Err(SendError("no".into())) } else { Ok(()) }
        }
    }

    #[test]
    fn every_button_has_an_action_and_none_fires_or_leaves_the_ship() {
        for def in defs().iter().filter(|def| def.kind == "button" && !def.page) {
            let command = command(&def.id).unwrap_or_else(|| panic!("{} does nothing", def.id));
            for name in command.key.into_iter().chain([command.direct]) {
                assert!(!forbidden(name) && !HELD.contains(&name) && !HELD_DOWN.contains(&name), "{name}");
            }
            // What the desk calls direct the game is known to take by name.
            if def.direct {
                assert!(USUALLY_LISTED.contains(&command.direct), "{} {}", def.id, command.direct);
            }
        }
        assert!(command("pgHangar").is_none() && command("systems").is_none() && command("em99").is_none());
        assert_eq!(command("em33").unwrap().direct, "emote_whistle");
        assert_eq!(command("modeScan").unwrap().direct, "v_set_scan_mode");
        assert_eq!(command("cruise"), Some(Command { key: None, direct: "v_ifcs_throttle_swap_mode" }));
    }

    /// What is dangerous in the overlay is held on the desk too.
    #[test]
    fn dangerous_buttons_are_held() {
        for control in versekit_core::telemetry::controls::all().filter(|control| control.guard() != Guard::Click) {
            for def in defs().iter().filter(|def| command(&def.id).and_then(|c| c.key) == Some(control.action)) {
                assert!(def.hold, "{}", def.id);
            }
        }
    }

    #[test]
    fn one_press_sends_the_key_down_once_and_up_once() {
        let keys = versekit_core::game_keys::parse("lalt+l").unwrap();
        let (down, up) = (key_send::key_events(&keys, false), key_send::key_events(&keys, true));
        let sink = Sink::default();
        assert_eq!(send(&sink, &keys, Duration::from_millis(5)), said("Нажато"));
        assert_eq!(*sink.events.lock().unwrap(), [down.clone(), up.clone()].concat());
        // A key the system refused still goes up, and the button tells it.
        let sink = Sink::default();
        sink.refuse.store(true, Relaxed);
        assert!(send(&sink, &keys, Duration::from_secs(9)).bad);
        assert_eq!(*sink.events.lock().unwrap(), [down, up].concat());
    }

    #[test]
    fn a_key_goes_up_as_soon_as_the_game_is_left() {
        let sink = Sink::default();
        sink.away.store(true, Relaxed);
        let begun = Instant::now();
        send(&sink, &versekit_core::game_keys::parse("l").unwrap(), Duration::from_secs(9));
        assert!(begun.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_button_without_a_way_says_so_and_sends_nothing() {
        let reach = Reach { known: true, ..Reach::default() };
        assert_eq!(reach.unavailable("gear"), Some("Нет клавиши"));
        assert_eq!(reach.unavailable("pgHangar"), None);
        assert_eq!(Reach::default().unavailable("gear"), None, "not looked yet");
        reach.press("gear", &Context::default());
        assert_eq!(reach.answers(), [("gear".to_string(), failed("Нет клавиши"))]);
        assert_eq!(reach.unavailable("cruise"), Some(NO_COMMAND));
        reach.press("cruise", &Context::default());
        assert_eq!(reach.answers(), [("cruise".to_string(), failed(NO_COMMAND))]);
        let listed = Reach {
            listing: Listing::On(vec!["v_lights".into(), "v_ifcs_throttle_swap_mode".into()]),
            known: true,
            ..Reach::default()
        };
        assert_eq!((listed.unavailable("lights"), listed.unavailable("cruise")), (None, None));
        assert_eq!(listed.unavailable("gear"), Some("Нет клавиши"));
        assert_eq!((listed.first_word("lights"), listed.first_word("gear")), ("Отправлено", "Перехожу в игру"));
        assert_eq!(listed.first_word("cruise"), "Отправлено");
    }

    #[test]
    fn how_long_a_key_stays_down_follows_the_game() {
        let of = |timing| {
            let keys = versekit_core::game_keys::parse("l").unwrap();
            chord(&Binding { how: How::Keyboard { input: "l".into(), keys }, timing }).map(|(_, long)| long)
        };
        assert_eq!(of(Some(Timing::Follow)), Some(MARGIN));
        assert_eq!(of(Some(Timing::Within(250))), Some(SHORTEST));
        assert_eq!(of(Some(Timing::AtLeast(1000))), Some(Duration::from_millis(1000) + MARGIN));
        assert_eq!(of(Some(Timing::AtLeast(9000))), None);
        assert_eq!((of(Some(Timing::Twice)), of(None)), (None, None));
        assert!(chord(&Binding { how: How::Unbound, timing: Some(Timing::Follow) }).is_none());
    }
}
