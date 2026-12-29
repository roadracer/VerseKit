// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 Xharig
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

//! The tabs of the overlay: its content in five parts (blueprints, contracts, dashboard, logs, the rest), each shown
//! as a tab of the overlay or pulled out into a window of its own, with its place and size kept. Without the switch
//! of the tabs the overlay shows everything at once; the dashboard comes only with its own switch. The compass is a
//! sixth part with its own switch: no tab, but a band above the tabs, pulled out the same way.

use crate::jsonio::Value;
use crate::overlay::Rect;
use crate::paths::Paths;

/// The setting keys.
pub mod keys {
    /// The overlay shows its parts as tabs (off: all at once).
    pub const TABS: &str = "overlay_reiter";
    /// The dashboard with the values of the game telemetry, as a tab or a window (off from the start).
    pub const DASHBOARD: &str = "overlay_zeige_dashboard";
    /// The compass band of the heading in a vehicle (off from the start).
    pub const COMPASS: &str = "overlay_zeige_kompass";
    /// The small tiles of the dashboard name their value (off from the start: ring and value, the name on hover). A
    /// key of its own, so a stored "on" under the former key `overlay_dashboard_namen` no longer counts.
    pub const TILE_NAMES: &str = "overlay_dashboard_kachelnamen";
    /// The dashboard shows each value in a row with its name (from the start: [`super::DASH_ROWS_FROM_THE_START`]).
    pub const DASH_ROWS: &str = "overlay_dashboard_zeilen";
    /// The tab chosen last.
    pub const CHOSEN: &str = "overlay_reiter_gewaehlt";
}

/// One part of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Blueprints,
    Contracts,
    Dashboard,
    Logs,
    Other,
    /// The compass band: above the tabs, never one of them.
    Compass,
}

impl Pane {
    /// In the order of the tabs, the compass last.
    pub const ALL: [Pane; 6] =
        [Pane::Blueprints, Pane::Contracts, Pane::Dashboard, Pane::Logs, Pane::Other, Pane::Compass];

    /// The name the settings use.
    pub fn saved(self) -> &'static str {
        match self {
            Pane::Blueprints => "blaupausen",
            Pane::Contracts => "auftraege",
            Pane::Dashboard => "dashboard",
            Pane::Logs => "logs",
            Pane::Other => "sonstiges",
            Pane::Compass => "kompass",
        }
    }

    /// Whether the part is a tab of the overlay (all but the compass).
    pub fn is_tab(self) -> bool {
        self != Pane::Compass
    }

    pub fn of(saved: &str) -> Option<Pane> {
        Pane::ALL.into_iter().find(|p| p.saved() == saved)
    }

    /// The text key of the name of the tab.
    pub fn text_key(self) -> &'static str {
        match self {
            Pane::Blueprints => "ov_reiter_blaupausen",
            Pane::Contracts => "ov_reiter_auftraege",
            Pane::Dashboard => "ov_reiter_dashboard",
            Pane::Logs => "ov_reiter_logs",
            Pane::Other => "ov_reiter_sonstiges",
            Pane::Compass => "ov_reiter_kompass",
        }
    }

    /// The key of the window of the part: `[x, y, width, height]` in screen pixels, and whether it stands out
    /// of the overlay (`los`).
    pub fn window_key(self) -> &'static str {
        match self {
            Pane::Blueprints => "overlay_fenster_blaupausen",
            Pane::Contracts => "overlay_fenster_auftraege",
            Pane::Dashboard => "overlay_fenster_dashboard",
            Pane::Logs => "overlay_fenster_logs",
            Pane::Other => "overlay_fenster_sonstiges",
            Pane::Compass => "overlay_fenster_kompass",
        }
    }
}

/// A part pulled out of the overlay: where its window stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub rect: Rect,
    /// Standing out of the overlay; `false` keeps the last place for the next time.
    pub out: bool,
}

impl Window {
    pub fn value(&self) -> Value {
        Value::Object(vec![
            ("x".into(), Value::int(i64::from(self.rect.x))),
            ("y".into(), Value::int(i64::from(self.rect.y))),
            ("breite".into(), Value::int(i64::from(self.rect.w))),
            ("hoehe".into(), Value::int(i64::from(self.rect.h))),
            ("los".into(), Value::Bool(self.out)),
        ])
    }

    pub fn of(value: &Value) -> Option<Window> {
        let int = |key: &str| match value.get(key)? {
            Value::Int(text) => text.parse::<i32>().ok(),
            Value::Float(f) if f.is_finite() => Some(*f as i32),
            _ => None,
        };
        let rect = Rect::new(int("x")?, int("y")?, int("breite")?.max(MIN_SIZE.0), int("hoehe")?.max(MIN_SIZE.1));
        Some(Window { rect, out: matches!(value.get("los"), Some(Value::Bool(true))) })
    }
}

/// Whether the overlay shows its parts as tabs for a player who never chose (new installations): on. A player whose
/// settings hold the choice keeps it, on or off.
pub const TABS_FROM_THE_START: bool = true;

/// The view of the dashboard for a player who never chose: `false` the small tiles with rings, `true` the rows.
pub const DASH_ROWS_FROM_THE_START: bool = false;

/// The smallest window of a part, in pixels.
pub const MIN_SIZE: (i32, i32) = (180, 90);

/// The key of the window of the group the board gave this number ([`crate::telemetry::board::Tile::window`]).
pub fn group_key(number: u16) -> String {
    format!("{GROUP_KEY}{number}")
}

const GROUP_KEY: &str = "overlay_fenster_gruppe_";

/// How the parts of the overlay stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panes {
    /// Visibility of the four standard tabs, independent of their saved positions.
    pub standard: [bool; 4],
    pub tabs: bool,
    pub dashboard: bool,
    pub compass: bool,
    pub chosen: Pane,
    /// The window of each part that ever stood out, by part.
    pub windows: Vec<(Pane, Window)>,
    /// The windows of the groups of the dashboard, by the number of the group.
    pub groups: Vec<(u16, Window)>,
}

impl Default for Panes {
    fn default() -> Panes {
        Panes {
            standard: [true; 4],
            tabs: TABS_FROM_THE_START,
            dashboard: false,
            compass: false,
            chosen: Pane::Blueprints,
            windows: Vec::new(),
            groups: Vec::new(),
        }
    }
}

impl Panes {
    pub const STANDARD_KEYS: [&'static str; 4] =
        ["overlay_show_blueprints", "overlay_show_contracts", "overlay_show_logs", "overlay_show_other"];

    pub fn read(paths: &Paths) -> Panes {
        let settings = paths.settings();
        let get = |key: &str| settings.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let on = |key: &str| matches!(get(key), Some(Value::Bool(true)));
        let chosen = get(keys::CHOSEN)
            .and_then(Value::as_str)
            .and_then(Pane::of)
            .filter(|p| p.is_tab())
            .unwrap_or(Pane::Blueprints);
        let windows =
            Pane::ALL.into_iter().filter_map(|pane| Some((pane, Window::of(get(pane.window_key())?)?))).collect();
        // A stored choice stays whatever it is; without one the tabs are on ([`TABS_FROM_THE_START`]).
        let tabs = match get(keys::TABS) {
            Some(Value::Bool(stored)) => *stored,
            _ => TABS_FROM_THE_START,
        };
        let groups = settings
            .iter()
            .filter_map(|(key, value)| Some((key.strip_prefix(GROUP_KEY)?.parse().ok()?, Window::of(value)?)))
            .collect();
        let standard = Self::STANDARD_KEYS.map(|key| !matches!(get(key), Some(Value::Bool(false))));
        Panes { standard, tabs, dashboard: on(keys::DASHBOARD), compass: on(keys::COMPASS), chosen, windows, groups }
    }

    /// The window of the group `number`.
    pub fn group(&self, number: u16) -> Option<Window> {
        self.groups.iter().find(|(n, _)| *n == number).map(|(_, w)| *w)
    }

    /// Puts the window of the group `number`; the key and value to save.
    pub fn set_group(&mut self, number: u16, window: Window) -> (String, Value) {
        match self.groups.iter_mut().find(|(n, _)| *n == number) {
            Some((_, w)) => *w = window,
            None => self.groups.push((number, window)),
        }
        (group_key(number), window.value())
    }

    /// Whether the part is there at all: the dashboard and the compass only with their switches.
    pub fn exists(&self, pane: Pane) -> bool {
        match pane {
            Pane::Dashboard => self.dashboard,
            Pane::Compass => self.compass,
            Pane::Blueprints => self.standard[0],
            Pane::Contracts => self.standard[1],
            Pane::Logs => self.standard[2],
            Pane::Other => self.standard[3],
        }
    }

    pub fn window(&self, pane: Pane) -> Option<Window> {
        self.windows.iter().find(|(p, _)| *p == pane).map(|(_, w)| *w)
    }

    /// Whether the part stands in a window of its own.
    pub fn is_out(&self, pane: Pane) -> bool {
        self.exists(pane) && self.window(pane).is_some_and(|w| w.out)
    }

    /// The tabs in the overlay itself, in their order.
    pub fn inside(&self) -> Vec<Pane> {
        Pane::ALL.into_iter().filter(|p| p.is_tab() && self.exists(*p) && !self.is_out(*p)).collect()
    }

    /// Whether the compass band stands in the overlay itself (switched on, not in a window of its own).
    pub fn compass_inside(&self) -> bool {
        self.exists(Pane::Compass) && !self.is_out(Pane::Compass)
    }

    /// The parts standing in windows of their own.
    pub fn outside(&self) -> Vec<(Pane, Rect)> {
        Pane::ALL.into_iter().filter(|p| self.is_out(*p)).filter_map(|p| Some((p, self.window(p)?.rect))).collect()
    }

    /// The tab shown: the chosen one while it is inside, else the first one inside.
    pub fn shown_tab(&self) -> Option<Pane> {
        let inside = self.inside();
        inside.contains(&self.chosen).then_some(self.chosen).or_else(|| inside.first().copied())
    }

    /// Puts the window of `pane`; returns the key and value to save.
    pub fn set_window(&mut self, pane: Pane, window: Window) -> (&'static str, Value) {
        match self.windows.iter_mut().find(|(p, _)| *p == pane) {
            Some((_, w)) => *w = window,
            None => self.windows.push((pane, window)),
        }
        (pane.window_key(), window.value())
    }

    /// Pulls `pane` out to `rect`; the key and value to save.
    pub fn pull_out(&mut self, pane: Pane, rect: Rect) -> (&'static str, Value) {
        let rect = Rect::new(rect.x, rect.y, rect.w.max(MIN_SIZE.0), rect.h.max(MIN_SIZE.1));
        self.set_window(pane, Window { rect, out: true })
    }

    /// Puts `pane` back into the tabs (the compass above them), keeping its place for the next time; the key and value
    /// to save.
    pub fn put_back(&mut self, pane: Pane) -> Option<(&'static str, Value)> {
        let window = self.window(pane)?;
        if pane.is_tab() {
            self.chosen = pane;
        }
        Some(self.set_window(pane, Window { out: false, ..window }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Host;
    use crate::pypath::Flavor;

    fn paths(name: &str) -> Paths {
        let dir = crate::testdir::fresh(name);
        let home = dir.to_string_lossy().into_owned();
        Paths::new(Host::new(Flavor::Posix, &[("HOME", &home)], &home))
    }

    #[test]
    fn every_part_has_its_own_names() {
        let mut seen = std::collections::HashSet::new();
        for pane in Pane::ALL {
            assert_eq!(Pane::of(pane.saved()), Some(pane));
            assert!(seen.insert(pane.window_key()));
            assert!(seen.insert(pane.text_key()));
            for lang in [crate::language::Lang::De, crate::language::Lang::En] {
                assert!(crate::language::text_in(lang, pane.text_key()).is_some(), "{pane:?}");
            }
        }
    }

    #[test]
    fn overlay_switches_survive_restart_with_detached_positions_and_chosen_tab() {
        use crate::overlay::{Settings, keys as overlay};
        let files = paths("overlay-switches");
        let mut panes = Panes::default();
        let rect = Rect::new(72, 55, 400, 280);
        let (key, position) = panes.pull_out(Pane::Contracts, rect);
        assert!(files.set_setting(key, position));
        assert!(files.set_setting(keys::CHOSEN, Value::str(Pane::Logs.saved())));
        assert!(files.set_setting(Panes::STANDARD_KEYS[1], Value::Bool(false)));
        assert!(!Settings::read(&files.working_copy()).enabled);
        assert!(files.set_setting(overlay::ENABLED, Value::Bool(false)));
        let read = || Settings::read(&files.working_copy());
        let off = read();
        assert!(!off.enabled && off.main_visible);
        assert!(off.panes.outside().is_empty());
        assert_eq!(off.panes.window(Pane::Contracts).unwrap().rect, rect);
        assert!(files.set_setting(overlay::ENABLED, Value::Bool(true)));
        let on = read();
        assert!(on.enabled);
        assert_eq!(off.panes, on.panes);
        assert_eq!(on.panes.shown_tab(), Some(Pane::Logs));
        assert!(files.set_setting(Panes::STANDARD_KEYS[1], Value::Bool(true)));
        assert_eq!(read().panes.outside(), [(Pane::Contracts, rect)]);
    }

    #[test]
    fn without_settings_the_overlay_has_tabs_and_no_dashboard() {
        let panes = Panes::default();
        assert!(panes.tabs && !panes.dashboard);
        assert_eq!(panes.inside(), vec![Pane::Blueprints, Pane::Contracts, Pane::Logs, Pane::Other]);
        assert!(panes.outside().is_empty());
    }

    /// New settings: the tabs are on from the start; a player whose settings hold the choice keeps it, off or on.
    #[test]
    fn the_tabs_are_on_for_new_settings_and_a_stored_choice_stays() {
        let fresh = paths("reiter-neu");
        assert!(Panes::read(&fresh).tabs, "no stored value: on");
        let off = paths("reiter-aus");
        assert!(off.set_setting(keys::TABS, Value::Bool(false)));
        assert!(!Panes::read(&off).tabs, "a stored off stays off");
        let on = paths("reiter-an");
        assert!(on.set_setting(keys::TABS, Value::Bool(true)));
        assert!(Panes::read(&on).tabs);
        // Something that is no switch counts as no choice.
        let odd = paths("reiter-seltsam");
        assert!(odd.set_setting(keys::TABS, Value::str("nein")));
        assert!(Panes::read(&odd).tabs);
    }

    #[test]
    fn a_part_pulled_out_leaves_the_tabs_and_comes_back_to_its_place() {
        let mut panes = Panes { tabs: true, dashboard: true, ..Panes::default() };
        panes.chosen = Pane::Dashboard;
        let (key, value) = panes.pull_out(Pane::Dashboard, Rect::new(100, 200, 50, 400));
        assert_eq!(key, "overlay_fenster_dashboard");
        assert_eq!(Window::of(&value), Some(Window { rect: Rect::new(100, 200, MIN_SIZE.0, 400), out: true }));
        assert!(!panes.inside().contains(&Pane::Dashboard));
        assert_eq!(panes.outside(), vec![(Pane::Dashboard, Rect::new(100, 200, MIN_SIZE.0, 400))]);
        assert_eq!(panes.shown_tab(), Some(Pane::Blueprints), "the chosen tab went out");
        let (_, value) = panes.put_back(Pane::Dashboard).unwrap();
        assert_eq!(Window::of(&value).map(|w| (w.out, w.rect.x)), Some((false, 100)));
        assert_eq!(panes.shown_tab(), Some(Pane::Dashboard));
        panes.dashboard = false;
        panes.pull_out(Pane::Dashboard, Rect::new(0, 0, 300, 300));
        assert!(panes.outside().is_empty(), "a dashboard switched off shows nowhere");
    }

    #[test]
    fn the_compass_is_no_tab_but_comes_out_and_back_like_one() {
        let mut panes = Panes { tabs: true, compass: true, ..Panes::default() };
        assert!(!panes.inside().contains(&Pane::Compass), "never a tab");
        assert!(panes.compass_inside());
        let (key, _) = panes.pull_out(Pane::Compass, Rect::new(10, 20, 400, 60));
        assert_eq!(key, "overlay_fenster_kompass");
        assert!(!panes.compass_inside());
        assert_eq!(panes.outside(), vec![(Pane::Compass, Rect::new(10, 20, 400, MIN_SIZE.1))]);
        panes.put_back(Pane::Compass);
        assert!(panes.compass_inside());
        assert_eq!(panes.chosen, Pane::Blueprints, "the tab shown stays");
        panes.compass = false;
        assert!(!panes.compass_inside() && panes.outside().is_empty(), "switched off it shows nowhere");
        assert!(!Panes::default().compass, "off from the start");
    }

    /// The window of a group is kept under its number and comes back after a restart; a strange key is passed over.
    #[test]
    fn the_window_of_a_group_is_kept_by_its_number() {
        let paths = paths("gruppen-fenster");
        let window = Window { rect: Rect::new(-1900, 40, 320, 200), out: true };
        let (key, value) = Panes::default().set_group(3, window);
        assert!(paths.set_setting(&key, value.clone()) && paths.set_setting("overlay_fenster_gruppe_x", value));
        let read = Panes::read(&paths);
        assert_eq!((read.group(3), read.group(1), read.groups.len()), (Some(window), None, 1));
        assert!(read.windows.is_empty(), "no part of the overlay");
    }

    /// A window shows on a screen that is there: its own place while half of it can be seen, else wholly on the nearest
    /// screen, and at its own place again once the screen is back or the resolution large enough.
    #[test]
    fn a_window_stays_in_sight_when_its_screen_goes() {
        use crate::overlay::{in_sight, on_grid};
        let (main, left) = (Rect::new(0, 0, 1920, 1080), Rect::new(-2560, 0, 2560, 1440));
        let place = Rect::new(-1200, 1200, 320, 200);
        assert_eq!(in_sight(place, &[main, left]), place);
        let kept = in_sight(place, &[main]);
        assert!(main.holds(kept) && (kept.w, kept.h) == (320, 200), "{kept:?}");
        assert_eq!(in_sight(place, &[main, left]), place, "back with its screen");
        let across = Rect::new(-100, 100, 400, 300);
        assert_eq!(in_sight(across, &[main, left]), across, "over two screens as the player put it");
        let small = Rect::new(0, 0, 800, 600);
        let kept = in_sight(Rect::new(1500, 900, 1000, 700), &[small]);
        assert!(small.holds(kept), "{kept:?}");
        assert_eq!(in_sight(place, &[]), place, "no screens to ask");
        // The grid counts from the corner of the screen, left of the main one too.
        assert_eq!(on_grid(Rect::new(-2557, 11, 333, 99), (-2560, 0)), Rect::new(-2560, 8, 336, 96));
    }

    #[test]
    fn broken_windows_are_not_read() {
        assert_eq!(Window::of(&Value::str("x")), None);
        let partial = Value::Object(vec![("x".into(), Value::int(1))]);
        assert_eq!(Window::of(&partial), None);
    }
}
