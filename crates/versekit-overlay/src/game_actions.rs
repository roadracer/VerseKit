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

//! Non-activating Windows panel for explicit, single presses of the player's ship controls, and the same presses for
//! the buttons on the tabs of the telemetry: one list of actions, one lock, one key at a time.

use std::fs;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use versekit_core::controls::{Profile, Timing};
use versekit_core::game_binding::{self, How};
use versekit_core::game_keys::Key;
use versekit_core::key_send::{self, KeyEvent, SendError};
use versekit_core::language::t;
use versekit_core::overlay::Rect;
use versekit_core::paths::Paths;
use versekit_core::streamdeck_keys::{KeySink, MARGIN, SHORTEST, WATCH_EVERY};
use versekit_core::telemetry::State;
use versekit_core::telemetry::action::{Fired, Press, Probe};
use versekit_core::telemetry::controls::{Control as Button, GROUPS, Guard};
use versekit_core::{joysticks, joysticks_mode, screen_grab};
use versekit_gamedata::control_profile::{self, Freshness};
use versekit_ui::control_tile::Reach;

#[path = "key_rescue.rs"]
mod key_rescue;

/// The longest a key stays down for a button that is held.
const HELD_MOST: Duration = Duration::from_secs(10);

pub const ID: &str = "game-actions";
const TITLE: &str = "VerseKit Game Actions";
/// The timing, in milliseconds, of an action that is done only while its key is held: longer than any click.
const HELD_ONLY: u32 = 1000;
const UNLOCK_TIME: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_secs(1);
const RELEASE_ATTEMPTS: usize = 3;
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileMark {
    path: String,
    size: u64,
    modified: SystemTime,
}

impl FileMark {
    fn read(path: String) -> Option<Self> {
        let info = fs::metadata(&path).ok()?;
        Some(Self { path, size: info.len(), modified: info.modified().ok()? })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileMark {
    folder: String,
    archive: FileMark,
    own: Option<FileMark>,
}

impl ProfileMark {
    fn read(paths: &Paths) -> Option<Self> {
        let folder = paths.game_folder()?;
        let archive = FileMark::read(paths.archive_file()?)?;
        let own = match joysticks::actionmaps_path(paths, Some(&folder)) {
            Some(path) => Some(FileMark::read(path)?),
            None => None,
        };
        Some(Self { folder, archive, own })
    }
}

struct Binding {
    how: How,
    timing: Option<Timing>,
}

impl Binding {
    fn resolve(action: &str, own: &[(String, Vec<joysticks::Binding>)], profile: &Profile) -> Self {
        let binding = game_binding::resolve(action, own, profile);
        let default = Some(profile.timing_of(action));
        let timing = match &binding.how {
            How::Keyboard { input, .. } if binding.own => {
                let mut matching = own
                    .iter()
                    .flat_map(|(_, bindings)| bindings)
                    .filter(|line| {
                        line.action == action
                            && profile.stands_in(action, &line.section)
                            && matches!(line.kind, joysticks::Kind::Keyboard | joysticks::Kind::Mouse)
                            && line.input.eq_ignore_ascii_case(input)
                    })
                    .map(|line| match line.activation_mode.as_deref() {
                        None => default,
                        Some(joysticks_mode::PRESS) => Some(Timing::Follow),
                        Some(_) => None,
                    });
                // The same chord in more than one map can be used only when the bindings agree on its timing.
                matching.next().flatten().filter(|timing| matching.all(|other| other == Some(*timing)))
            }
            _ => default,
        };
        // Never sent as a click: that would be the other action on the same key, one step instead of all.
        let held = versekit_core::telemetry::controls::all().any(|control| control.action == action && control.held());
        let timing = if held && timing == Some(Timing::Follow) { Some(Timing::AtLeast(HELD_ONLY)) } else { timing };
        Self { how: binding.how, timing }
    }

    fn keyboard_chord(&self) -> Option<&[Key]> {
        match &self.how {
            How::Keyboard { keys, .. } if !keys.is_empty() && !keys.iter().any(Key::is_mouse) => Some(keys),
            _ => None,
        }
    }

    fn single_press(&self) -> Option<(&[Key], Duration)> {
        let keys = self.keyboard_chord()?;
        let duration = match self.timing? {
            Timing::Follow => MARGIN,
            Timing::Within(ms) if Duration::from_millis(ms.into()) > SHORTEST => SHORTEST,
            Timing::AtLeast(ms) if Duration::from_millis(ms.into()) + MARGIN <= REFRESH => {
                Duration::from_millis(ms.into()) + MARGIN
            }
            _ => return None,
        };
        Some((keys, duration))
    }

    /// The keys that stay down as long as a button does; none where the game counts the presses or wants them short.
    fn held_press(&self) -> Option<&[Key]> {
        matches!(self.timing?, Timing::Follow | Timing::AtLeast(_)).then(|| self.keyboard_chord()).flatten()
    }

    /// Whether the player's key can carry out a press of this kind.
    fn by_key(&self, guard: Guard) -> bool {
        self.single_press().is_some() || guard == Guard::Down && self.held_press().is_some()
    }
}

/// How a button reaches the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// By the key of the player.
    Key,
    /// Through the telemetry of the game: there is no key that can be pressed, and the game takes the action.
    Direct,
    None,
}

impl Way {
    fn of(button: &Button, binding: &Binding, guard: Guard, taken: impl Fn(&str) -> bool) -> Self {
        if binding.by_key(guard) {
            Way::Key
        } else if taken(button.direct) {
            Way::Direct
        } else {
            Way::None
        }
    }
}

/// What stands beside a button: the key, the direct way, or why it cannot be pressed.
fn way_text(way: Way, binding: &Binding) -> String {
    match (way, &binding.how) {
        (Way::Direct, _) => t("ov_ga_direct"),
        (Way::Key, How::Keyboard { input, .. }) => {
            versekit_core::controls::input_readable(input, Some(joysticks::Kind::Keyboard))
        }
        (_, How::Keyboard { .. }) if binding.keyboard_chord().is_some() => t("ov_ga_timing"),
        (_, How::Keyboard { .. }) => t("sd_ga_nicht_sendbar"),
        (_, how) => t(&format!("sd_ga_{}", how.word())),
    }
}

struct Bindings {
    mark: ProfileMark,
    /// Per group of [`GROUPS`] the bindings of its buttons.
    list: Option<Vec<Vec<Binding>>>,
}

fn resolve(paths: &Paths, mark: &ProfileMark) -> Option<Vec<Vec<Binding>>> {
    let (profile, freshness) = control_profile::profile_now(paths);
    if freshness != Freshness::Current {
        return None;
    }
    let own = match &mark.own {
        Some(file) => joysticks::read_bindings(&file.path)?,
        None => Vec::new(),
    };
    let resolve = |button: &Button| Binding::resolve(button.action, &own, &profile);
    Some(GROUPS.iter().map(|(_, buttons)| buttons.iter().map(resolve).collect()).collect())
}

/// Down events require a known executable from the active profile's channel. Ups are still sent after focus loss.
struct ForegroundKeys<'a> {
    folder: &'a str,
    rejected_down: std::sync::atomic::AtomicBool,
}

impl<'a> ForegroundKeys<'a> {
    fn new(folder: &'a str) -> Self {
        Self { folder, rejected_down: false.into() }
    }
}

impl KeySink for ForegroundKeys<'_> {
    fn game_in_front(&self) -> bool {
        !self.folder.is_empty() && screen_grab::foreground_game_matches(self.folder)
    }

    fn send(&self, events: &[KeyEvent]) -> Result<(), SendError> {
        use std::sync::atomic::Ordering::Relaxed;
        if events.iter().any(|event| !event.up) && !self.game_in_front() {
            self.rejected_down.store(true, Relaxed);
            return Err(SendError("game left the foreground".into()));
        }
        if self.rejected_down.swap(false, Relaxed) {
            return Ok(());
        }
        // The rescue knows the keys before they go down, and forgets them once they are up.
        let up = events.iter().all(|event| event.up);
        if !up {
            key_rescue::watch(events.iter().rev().map(|event| KeyEvent { up: true, ..*event }).collect());
        }
        let sent = key_send::send_player_keys(events);
        if up && sent.is_ok() {
            key_rescue::done();
        }
        sent
    }
}

struct HeldChord {
    up: Vec<KeyEvent>,
    until: Instant,
    /// The game does not see a key that goes up sooner.
    least: Instant,
}

impl HeldChord {
    fn release(self, sink: &dyn KeySink) -> bool {
        for attempt in 0..RELEASE_ATTEMPTS {
            if attempt != 0 {
                std::thread::sleep(WATCH_EVERY);
            }
            if sink.send(&self.up).is_ok() {
                return true;
            }
        }
        false
    }
}

#[derive(Default)]
struct Control {
    armed: bool,
    held_unlock: Option<Instant>,
    chord: Option<HeldChord>,
    release_failed: bool,
}

impl Control {
    fn lock(&mut self, sink: &dyn KeySink) {
        self.armed = false;
        self.held_unlock = None;
        self.release(sink);
    }

    fn watch(&mut self, sink: &dyn KeySink, now: Instant) {
        if self.chord.as_ref().is_some_and(|chord| now >= chord.until) {
            self.release(sink);
        }
    }

    fn release(&mut self, sink: &dyn KeySink) {
        if let Some(chord) = self.chord.take()
            && !chord.release(sink)
        {
            self.armed = false;
            self.held_unlock = None;
            self.release_failed = true;
        }
    }

    fn hold(&mut self, inside: bool, released: bool, now: Instant) {
        if self.release_failed {
            return;
        }
        if inside {
            self.held_unlock.get_or_insert(now);
        } else {
            self.armed = self.held_unlock.take().is_some_and(|then| released && now - then >= UNLOCK_TIME);
        }
    }

    fn press(&mut self, binding: &Binding, sink: &dyn KeySink, now: Instant) -> bool {
        if !self.armed || self.chord.is_some() || !sink.game_in_front() {
            return false;
        }
        let Some((keys, duration)) = binding.single_press() else { return false };
        self.key_down(keys, sink, now, duration, duration)
    }

    /// The button is down: its keys go down once and stay so until [`Control::let_go`], at most [`HELD_MOST`].
    fn press_down(&mut self, binding: &Binding, sink: &dyn KeySink, now: Instant) -> bool {
        if !self.armed || self.chord.is_some() || !sink.game_in_front() {
            return false;
        }
        match binding.held_press() {
            Some(keys) => self.key_down(keys, sink, now, MARGIN, HELD_MOST),
            None => self.press(binding, sink, now),
        }
    }

    /// The button came up: its keys follow, as soon as the game has seen them.
    fn let_go(&mut self, sink: &dyn KeySink, now: Instant) {
        if let Some(chord) = &mut self.chord {
            chord.until = chord.until.min(chord.least.max(now));
        }
        self.watch(sink, now);
    }

    fn key_down(&mut self, keys: &[Key], sink: &dyn KeySink, now: Instant, least: Duration, most: Duration) -> bool {
        let chord = HeldChord { up: key_send::key_events(keys, true), until: now + most, least: now + least };
        self.chord = Some(chord);
        if sink.send(&key_send::key_events(keys, false)).is_err() {
            // A partial send can still have pressed some keys.
            self.release(sink);
            return false;
        }
        true
    }
}

#[derive(Default)]
pub struct Panel {
    open: bool,
    /// The chosen tab of the telemetry holds buttons: bindings and lock are kept for them without the panel.
    on_tab: bool,
    native: isize,
    control: Control,
    /// The action of the button that is down now. It went to the game once; nothing more until the button comes up.
    down: Option<String>,
    last_poll: Option<Instant>,
    wanted: Option<ProfileMark>,
    bindings: Option<Bindings>,
    reading: Option<Receiver<Bindings>>,
    failed: bool,
    /// The group in sight.
    group: usize,
    /// What the game takes through its telemetry; made when the panel opens.
    probe: Option<Probe>,
    /// A call to the game under way.
    calling: Option<Receiver<Fired>>,
    /// What the telemetry tells of the state of the buttons, while the panel is open.
    told: Option<State>,
    /// The words for a call the game did not take.
    refused: Option<&'static str>,
}

impl Panel {
    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
        }
    }

    pub fn close(&mut self) {
        if !self.open && !self.on_tab {
            return;
        }
        self.control.lock(&ForegroundKeys::new(""));
        // Closing the window cannot establish that the keys were released.
        let control = Control { release_failed: self.control.release_failed, ..Control::default() };
        *self = Self { control, group: self.group, ..Self::default() };
    }

    fn refresh(&mut self, paths: &Paths, ctx: &egui::Context, now: Instant) {
        if let Some(reading) = &self.reading {
            match reading.try_recv() {
                Ok(bindings) => self.bindings = Some(bindings),
                Err(mpsc::TryRecvError::Disconnected) => (),
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.reading = None;
        }
        if self.last_poll.is_some_and(|last| now - last < REFRESH) {
            return;
        }
        self.last_poll = Some(now);
        let wanted = ProfileMark::read(paths);
        if self.wanted != wanted {
            self.control.lock(&ForegroundKeys::new(""));
            self.wanted = wanted;
            self.failed = false;
        }
        let Some(mark) = &self.wanted else { return };
        if self.bindings.as_ref().is_some_and(|old| &old.mark == mark && old.list.is_some()) {
            return;
        }
        let (send, receive) = mpsc::channel();
        self.reading = Some(receive);
        let (paths, ctx, mark) = (paths.working_copy(), ctx.clone(), mark.clone());
        std::thread::spawn(move || {
            let list = resolve(&paths, &mark);
            let _ = send.send(Bindings { mark, list });
            ctx.request_repaint();
        });
    }

    /// Takes the answer of the game to the last call.
    fn hear_call(&mut self) {
        let Some(calling) = &self.calling else { return };
        match calling.try_recv() {
            Ok(fired) => self.refused = (fired != Fired::Done).then(|| fired.text_key()),
            Err(mpsc::TryRecvError::Disconnected) => (),
            Err(mpsc::TryRecvError::Empty) => return,
        }
        self.calling = None;
    }

    /// The click of the player goes to the game through its telemetry, in a thread, as the answer takes a moment.
    fn call(&mut self, name: &'static str, ctx: &egui::Context) {
        let Some(probe) = self.probe.clone() else { return };
        let (send, receive) = mpsc::channel();
        self.calling = Some(receive);
        let (press, ctx) = (Press::by_player(), ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send(probe.fire_named(name, press));
            ctx.request_repaint();
        });
    }

    /// The binding of a control, where the ones read belong to the profile of now.
    fn binding(&self, action: &str) -> Option<(&'static Button, &Binding)> {
        let list = self.bindings.as_ref().filter(|b| Some(&b.mark) == self.wanted.as_ref())?.list.as_ref()?;
        GROUPS
            .iter()
            .zip(list)
            .flat_map(|((_, buttons), bindings)| buttons.iter().zip(bindings))
            .find(|(button, _)| button.action == action)
    }

    /// How a button is pressed: as the player chose, but held down where the game takes its key only held for long.
    pub fn guard(&self, action: &str, chosen: Guard) -> Guard {
        match self.binding(action) {
            Some((_, binding)) if !binding.by_key(chosen) && binding.by_key(Guard::Down) => Guard::Down,
            _ => chosen,
        }
    }

    /// Whether a button on a tab can be pressed now. A key still down or a call under way does not change its look:
    /// a click in that moment is not taken.
    pub fn reach(&self, action: &str, guard: Guard) -> Reach {
        let listing = self.probe.as_ref().map(Probe::listing);
        let takes = |name: &str| listing.as_ref().is_some_and(|l| l.takes_name(name));
        match self.binding(action) {
            Some((button, binding)) if Way::of(button, binding, guard, takes) != Way::None => {
                if !self.in_front() {
                    Reach::Behind
                } else if self.control.armed {
                    Reach::Ready
                } else {
                    Reach::Locked
                }
            }
            _ => Reach::Unbound,
        }
    }

    fn in_front(&self) -> bool {
        ForegroundKeys::new(self.wanted.as_ref().map_or("", |profile| profile.folder.as_str())).game_in_front()
    }

    /// The lock as the tab shows it.
    pub fn lock_shown(&self) -> versekit_ui::overlay::Lock {
        let armed = self.control.armed;
        versekit_ui::overlay::Lock { armed, can_unlock: !self.control.release_failed && self.in_front() }
    }

    /// The player put the lock on at the tab.
    pub fn lock(&mut self) {
        let folder = self.wanted.as_ref().map_or(String::new(), |profile| profile.folder.clone());
        self.control.lock(&ForegroundKeys::new(&folder));
    }

    /// The player holds the bar of the tab that takes the lock off, or let go of it.
    pub fn hold_unlock(&mut self, inside: bool, released: bool) {
        if !self.control.armed {
            self.control.hold(inside, released, Instant::now());
        }
    }

    /// One click of the player on a button of a tab: one action, or none.
    pub fn press(&mut self, action: &str, ctx: &egui::Context, paths: &Paths) {
        self.act(action, Guard::Click, ctx, paths);
    }

    /// The button of a tab that is down in this frame ([`Guard::Down`]), or none: its action begins with the first
    /// frame, once, and its keys come up when the button does.
    pub fn keep_down(&mut self, action: Option<&str>, ctx: &egui::Context, paths: &Paths) {
        if self.down.as_deref() == action {
            return;
        }
        if self.down.take().is_some() {
            let folder = self.wanted.as_ref().map_or(String::new(), |profile| profile.folder.clone());
            self.control.let_go(&ForegroundKeys::new(&folder), Instant::now());
        }
        if let Some(action) = action {
            self.down = Some(action.to_string());
            self.act(action, Guard::Down, ctx, paths);
        }
    }

    fn act(&mut self, action: &str, guard: Guard, ctx: &egui::Context, paths: &Paths) {
        let free = self.control.armed && self.control.chord.is_none() && self.calling.is_none();
        if !free || self.reach(action, guard) != Reach::Ready {
            return;
        }
        let listing = self.probe.as_ref().map(Probe::listing);
        let Some((button, binding)) = self.binding(action) else { return };
        let way = Way::of(button, binding, guard, |name| listing.as_ref().is_some_and(|l| l.takes_name(name)));
        let index = GROUPS
            .iter()
            .enumerate()
            .find_map(|(group, (_, buttons))| buttons.iter().position(|b| b.action == action).map(|at| (group, at)));
        if let Some(index) = index {
            self.send(index, (way, guard), ctx, paths, Instant::now());
        }
    }

    /// Sends the action at this place of [`GROUPS`] once, by its key or directly.
    fn send(
        &mut self,
        (group, at): (usize, usize),
        (way, guard): (Way, Guard),
        ctx: &egui::Context,
        paths: &Paths,
        now: Instant,
    ) {
        self.refused = None;
        let folder = self.wanted.as_ref().map_or(String::new(), |profile| profile.folder.clone());
        let sink = ForegroundKeys::new(&folder);
        if ProfileMark::read(paths) != self.wanted {
            self.failed = true;
            self.control.lock(&sink);
            self.last_poll = None;
            return;
        }
        let Self { control, bindings, .. } = self;
        let binding = bindings.as_ref().and_then(|b| b.list.as_ref()).and_then(|list| list.get(group)?.get(at));
        self.failed = match way {
            Way::None => true,
            Way::Direct => !(control.armed && sink.game_in_front()),
            Way::Key if guard == Guard::Down => !binding.is_some_and(|b| control.press_down(b, &sink, now)),
            Way::Key => !binding.is_some_and(|binding| control.press(binding, &sink, now)),
        };
        if way == Way::Direct && !self.failed {
            self.call(GROUPS[group].1[at].direct, ctx);
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The telemetry of now; `None` while nothing comes.
    pub fn tell(&mut self, state: Option<State>) {
        self.told = state;
    }

    /// One frame: `on_tab` tells that the chosen tab of the telemetry shows buttons.
    pub fn step(&mut self, ctx: &egui::Context, paths: &Paths, overlay: Rect, on_tab: bool) {
        if !self.open && !on_tab {
            self.close();
            return;
        }
        self.on_tab = on_tab;
        key_rescue::beat();
        let now = Instant::now();
        self.refresh(paths, ctx, now);
        self.probe.get_or_insert_with(|| {
            let own = paths.working_copy();
            let key = versekit_core::telemetry::passphrase_of(paths.working_copy());
            Probe::new(key, move || !cfg!(test) && versekit_core::telemetry::enabled(&own))
        });
        self.hear_call();
        let folder = self.wanted.as_ref().map_or("", |profile| profile.folder.as_str());
        let sink = ForegroundKeys::new(folder);
        let in_front = sink.game_in_front();
        if in_front {
            self.control.watch(&sink, now);
        } else {
            self.control.lock(&sink);
            self.failed = false;
            self.refused = None;
        }

        let delay = if self.control.chord.is_some() || self.control.armed || self.control.held_unlock.is_some() {
            WATCH_EVERY
        } else {
            Duration::from_millis(150)
        };
        ctx.request_repaint_after(delay);
        if !self.open {
            return;
        }

        // The viewport stays hidden until its native click guard is attached successfully.
        let id = egui::ViewportId::from_hash_of(ID);
        let scale = super::info_window::place_scale(ctx, id, 1.0, ctx.pixels_per_point());
        let work = super::work_at(overlay.x + overlay.w / 2, overlay.y + overlay.h / 2);
        let width = (420.0 * scale).round() as i32;
        let height = (460.0 * scale).round() as i32;
        let x = if overlay.right() + width + 8 <= work.right() { overlay.right() + 8 } else { overlay.x - width - 8 };
        let x = x.max(work.x);
        let y = overlay.y.min(work.bottom() - height).max(work.y);
        let builder = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_app_id(versekit_core::paths::WM_CLASS)
            .with_decorations(false)
            .with_always_on_top()
            .with_active(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_position([x as f32 / scale, y as f32 / scale])
            .with_inner_size([420.0, 460.0])
            .with_visible(self.native != 0);
        let close = ctx.show_viewport_immediate(id, builder, |ui, class| {
            if class != egui::ViewportClass::Immediate {
                return true;
            }
            self.ui(ui, paths, in_front, now)
        });
        if close {
            self.close();
            return;
        }
        if self.native == 0 {
            let hwnd = crate::win::own_window_titled(TITLE);
            if hwnd != 0 && crate::win::guard_also(hwnd) {
                self.native = hwnd;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, paths: &Paths, in_front: bool, now: Instant) -> bool {
        let scheme = versekit_core::theme::current();
        let mut close = ui.input(|input| input.viewport().close_requested());
        ui.horizontal(|row| {
            row.heading(t("ov_ga_title"));
            row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right| {
                close |= versekit_ui::widgets::icon_button(right, scheme, "x", &t("hinweis_schliessen")).clicked();
            });
        });
        if close || self.native == 0 {
            return close;
        }
        let list =
            self.bindings.as_ref().filter(|b| Some(&b.mark) == self.wanted.as_ref()).and_then(|b| b.list.as_ref());
        let status = if self.control.release_failed {
            "ov_ga_release_failed"
        } else if self.failed {
            "ov_ga_failed"
        } else if list.is_none() {
            "ov_ga_profile"
        } else if !in_front {
            "ov_ga_focus"
        } else {
            self.refused.unwrap_or("ov_ga_help")
        };
        ui.label(t(status));
        let Some(list) = list else { return false };
        let folder = self.wanted.as_ref().map_or("", |profile| profile.folder.as_str());
        let sink = ForegroundKeys::new(folder);
        if self.control.armed {
            if ui.button(t("ov_ga_lock")).clicked() {
                self.control.lock(&sink);
            }
        } else {
            let hold = ui.add_enabled(in_front && !self.control.release_failed, egui::Button::new(t("ov_ga_unlock")));
            let (inside, released) = ui.input(|input| {
                let over = input.pointer.interact_pos().is_some_and(|p| hold.rect.contains(p));
                (
                    in_front && over && input.pointer.primary_down() && hold.is_pointer_button_down_on(),
                    in_front && over && input.pointer.button_released(egui::PointerButton::Primary),
                )
            });
            self.control.hold(inside, released, now);
        }
        ui.horizontal_wrapped(|ui| {
            for (at, (name, _)) in GROUPS.iter().enumerate() {
                ui.selectable_value(&mut self.group, at, t(name));
            }
        });
        let listing = self.probe.as_ref().map(Probe::listing);
        let free = self.control.armed && in_front && self.control.chord.is_none() && self.calling.is_none();
        let (group, buttons) = GROUPS[self.group];
        let mut press = None;
        egui::ScrollArea::vertical().id_salt(group).auto_shrink([false, false]).show(ui, |ui| {
            if group == "ov_ga_g_mfd" {
                ui.label(t("ov_ga_mfd_hint"));
            }
            for (at, (button, binding)) in buttons.iter().zip(&list[self.group]).enumerate() {
                let taken = |name: &str| listing.as_ref().is_some_and(|l| l.takes_name(name));
                let way = Way::of(button, binding, Guard::Click, taken);
                ui.horizontal_wrapped(|ui| {
                    let enabled = free && way != Way::None;
                    let shown = ui.add_enabled(enabled, egui::Button::new(t(button.label)));
                    if shown.clicked_by(egui::PointerButton::Primary) {
                        press = Some((at, way));
                    }
                    ui.label(way_text(way, binding));
                    if let Some(status) = self.told.as_ref().and_then(|state| button.status(state, now)) {
                        let ink = if status.on == Some(true) { scheme.good } else { scheme.sub };
                        ui.label(egui::RichText::new(t(status.word)).color(versekit_ui::color(ink)));
                    }
                });
            }
        });
        if let Some((at, way)) = press {
            self.send((self.group, at), (way, Guard::Click), ui.ctx(), paths, now);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    struct Sink {
        front: AtomicBool,
        events: Mutex<Vec<KeyEvent>>,
        fail_ups: Mutex<usize>,
        partial_down: bool,
    }

    impl Sink {
        fn new(fail_ups: usize) -> Self {
            Self { front: true.into(), events: Mutex::default(), fail_ups: Mutex::new(fail_ups), partial_down: false }
        }
    }

    impl KeySink for Sink {
        fn game_in_front(&self) -> bool {
            self.front.load(Relaxed)
        }

        fn send(&self, events: &[KeyEvent]) -> Result<(), SendError> {
            if self.partial_down && events.iter().any(|event| !event.up) {
                self.events.lock().unwrap().push(events[0]);
                return Err(SendError("partial down".into()));
            }
            self.events.lock().unwrap().extend_from_slice(events);
            let mut fail_ups = self.fail_ups.lock().unwrap();
            if events.iter().all(|event| event.up) && *fail_ups > 0 {
                *fail_ups -= 1;
                return Err(SendError("temporary failure".into()));
            }
            Ok(())
        }
    }

    fn binding(timing: Timing) -> Binding {
        Binding {
            how: How::Keyboard { input: "lalt+l".into(), keys: versekit_core::game_keys::parse("lalt+l").unwrap() },
            timing: Some(timing),
        }
    }

    #[test]
    fn only_a_completed_hold_unlocks_and_focus_loss_cancels_the_press() {
        let now = Instant::now();
        let mut panel = Control::default();
        let sink = Sink::new(0);
        let binding = binding(Timing::Follow);
        assert!(!panel.press(&binding, &sink, now));
        panel.hold(true, false, now);
        panel.hold(false, true, now + UNLOCK_TIME / 2);
        assert!(!panel.armed);
        panel.hold(true, false, now);
        panel.hold(false, false, now + UNLOCK_TIME);
        assert!(!panel.armed);
        panel.hold(true, false, now);
        let then = now + UNLOCK_TIME;
        panel.hold(false, true, then);
        assert!(panel.press(&binding, &sink, then));
        assert!(!panel.press(&binding, &sink, then));
        sink.front.store(false, Relaxed);
        panel.lock(&sink);
        panel.watch(&sink, then + MARGIN);
        assert!(!panel.press(&binding, &sink, then));
        let How::Keyboard { keys, .. } = binding.how else { unreachable!() };
        let expected = [key_send::key_events(&keys, false), key_send::key_events(&keys, true)].concat();
        assert_eq!(*sink.events.lock().unwrap(), expected);
    }

    #[test]
    fn an_unavailable_binding_or_background_game_sends_no_events() {
        let mut panel = Control { armed: true, ..Default::default() };
        let sink = Sink::new(0);
        let now = Instant::now();
        for how in [How::Unbound, How::MouseOnly, How::JoystickOnly, How::GamepadOnly] {
            assert!(!panel.press(&Binding { how, timing: Some(Timing::Follow) }, &sink, now));
        }
        assert!(!panel.press(&binding(Timing::Twice), &sink, now));
        sink.front.store(false, Relaxed);
        assert!(!panel.press(&binding(Timing::Follow), &sink, now));
        assert!(sink.events.lock().unwrap().is_empty());
    }

    fn lights(rebind: &str) -> Binding {
        let profile = Profile::from_xml(
            r#"<ActionMaps><actionmap name="spaceship_general">
                <action name="v_lights" UILabel="@ui_lights" keyboard="l"/>
            </actionmap></ActionMaps>"#,
        )
        .unwrap();
        let own = joysticks::bindings_from_text(&format!(
            r#"<ActionMaps><ActionProfiles><actionmap name="spaceship_general">
                <action name="v_lights">{rebind}</action>
            </actionmap></ActionProfiles></ActionMaps>"#,
        ));
        Binding::resolve("v_lights", &own, &profile)
    }

    #[test]
    fn mouse_buttons_and_wheel_from_the_game_resolver_are_never_sent() {
        let mut control = Control { armed: true, ..Default::default() };
        let sink = Sink::new(0);
        for input in ["mo1_mouse1", "kb1_lalt+mouse1", "mo1_mwheel_up"] {
            let binding = lights(&format!(r#"<rebind input="{input}"/>"#));
            assert!(matches!(&binding.how, How::Keyboard { keys, .. } if keys.iter().any(Key::is_mouse)), "{input}");
            assert!(binding.single_press().is_none(), "{input}");
            assert!(!control.press(&binding, &sink, Instant::now()), "{input}");
        }
        assert!(sink.events.lock().unwrap().is_empty());
    }

    #[test]
    fn the_keyboard_rebinds_activation_mode_is_used_or_the_action_stays_unavailable() {
        let mut control = Control { armed: true, ..Default::default() };
        let sink = Sink::new(0);
        for mode in ["double_tap", "unknown_mode"] {
            let binding = lights(&format!(r#"<rebind input="kb1_l" activationMode="{mode}"/>"#));
            assert!(binding.keyboard_chord().is_some());
            assert!(binding.single_press().is_none(), "{mode}");
            assert!(!control.press(&binding, &sink, Instant::now()));
        }
        assert!(sink.events.lock().unwrap().is_empty());
        for rebind in [
            r#"<rebind input="kb1_l"/>"#,
            r#"<rebind input="kb1_l" activationMode="press"/>"#,
            r#"<rebind input="js1_button1" activationMode="double_tap"/>"#,
        ] {
            assert!(lights(rebind).single_press().is_some(), "{rebind}");
        }
    }

    #[test]
    fn a_failed_key_up_retries_only_releases_in_order_and_stops_at_the_limit() {
        let binding = binding(Timing::Follow);
        let keys = binding.keyboard_chord().unwrap();
        let up = key_send::key_events(keys, true);
        let down = key_send::key_events(keys, false);
        for (lock, failures, attempts) in [
            (false, 1, 2),
            (true, 1, 2),
            (false, RELEASE_ATTEMPTS + 1, RELEASE_ATTEMPTS),
            (true, RELEASE_ATTEMPTS + 1, RELEASE_ATTEMPTS),
        ] {
            let mut control = Control { armed: true, ..Default::default() };
            let sink = Sink::new(failures);
            let now = Instant::now();
            assert!(control.press(&binding, &sink, now));
            if lock {
                sink.front.store(false, Relaxed);
                control.lock(&sink);
            } else {
                control.watch(&sink, now + MARGIN);
            }
            let exhausted = failures >= RELEASE_ATTEMPTS;
            assert_eq!(control.release_failed, exhausted);
            assert_eq!(control.armed, !lock && !exhausted);
            if exhausted {
                sink.front.store(true, Relaxed);
                assert!(!control.press(&binding, &sink, now + MARGIN));
            }
            control.lock(&sink);
            control.watch(&sink, now + MARGIN * 2);
            let expected = [down.clone(), up.repeat(attempts)].concat();
            assert_eq!(*sink.events.lock().unwrap(), expected);
            assert!(control.chord.is_none());
        }
    }

    #[test]
    fn a_partial_key_down_with_failed_cleanup_leaves_the_panel_locked() {
        let binding = binding(Timing::Follow);
        let keys = binding.keyboard_chord().unwrap();
        let up = key_send::key_events(keys, true);
        let down = key_send::key_events(keys, false);
        let sink = Sink { partial_down: true, ..Sink::new(RELEASE_ATTEMPTS + 1) };
        let control = Control { armed: true, ..Default::default() };
        let mut panel = Panel { open: true, control, ..Panel::default() };
        let now = Instant::now();
        assert!(!panel.control.press(&binding, &sink, now));
        assert!(panel.control.release_failed);
        assert!(!panel.control.armed);
        assert!(panel.control.chord.is_none());

        panel.close();
        panel.toggle();
        assert!(panel.control.release_failed);
        panel.control.hold(true, false, now);
        panel.control.hold(false, true, now + UNLOCK_TIME);
        assert!(!panel.control.press(&binding, &sink, now + UNLOCK_TIME));
        let expected = [down[..1].to_vec(), up.repeat(RELEASE_ATTEMPTS)].concat();
        assert_eq!(*sink.events.lock().unwrap(), expected);
    }

    #[test]
    fn every_button_has_a_name_and_none_fires_or_abandons_the_ship() {
        use versekit_core::telemetry::action::{HELD, HELD_DOWN, USUALLY_LISTED, forbidden};
        let mut seen = std::collections::HashSet::new();
        for (group, buttons) in GROUPS {
            assert_ne!(t(group), group);
            for button in buttons {
                assert_ne!(t(button.label), button.label, "{}", button.action);
                assert!(seen.insert(button.action), "{} stands twice", button.action);
                for name in [button.action, button.direct] {
                    assert!(!forbidden(name) && !HELD.contains(&name) && !HELD_DOWN.contains(&name), "{name}");
                }
                if button.direct != button.action {
                    assert!(USUALLY_LISTED.contains(&button.direct), "{}", button.direct);
                }
            }
        }
    }

    #[test]
    fn a_key_comes_first_and_the_direct_way_only_for_what_the_game_takes() {
        let button = *versekit_core::telemetry::controls::of_key("@v_toggle_scan_mode").unwrap();
        let unbound = Binding { how: How::Unbound, timing: Some(Timing::Follow) };
        let takes = |name: &str| name == "v_set_scan_mode";
        let way = |binding: &Binding, guard| Way::of(&button, binding, guard, takes);
        assert_eq!(way(&binding(Timing::Follow), Guard::Click), Way::Key);
        assert_eq!(way(&unbound, Guard::Click), Way::Direct);
        assert_eq!(way(&binding(Timing::Twice), Guard::Down), Way::Direct);
        assert_eq!(way(&binding(Timing::AtLeast(3000)), Guard::Click), Way::Direct);
        assert_eq!(way(&binding(Timing::AtLeast(3000)), Guard::Down), Way::Key);
        assert_eq!(Way::of(&button, &unbound, Guard::Down, |_| false), Way::None);
        assert_eq!(way_text(Way::None, &unbound), t("sd_ga_nicht_belegt"));
    }

    /// A key held with its button goes down once and up once: when the button does, when the game loses the front, when
    /// the panel closes, and after the longest time.
    #[test]
    fn a_held_key_comes_up_with_its_button_and_in_every_other_case() {
        let binding = binding(Timing::AtLeast(1500));
        let keys = binding.keyboard_chord().unwrap();
        let (down, up) = (key_send::key_events(keys, false), key_send::key_events(keys, true));
        let now = Instant::now();
        let later = now + Duration::from_secs(3);
        for case in 0..5 {
            let sink = Sink::new(0);
            let mut control = Control { armed: true, ..Default::default() };
            assert!(!control.press(&binding, &sink, now), "too long for a click");
            assert!(control.press_down(&binding, &sink, now));
            control.watch(&sink, later);
            assert!(!control.press_down(&binding, &sink, later), "down already");
            assert_eq!(*sink.events.lock().unwrap(), down, "still down");
            match case {
                0 => control.let_go(&sink, later),
                1 => {
                    sink.front.store(false, Relaxed);
                    control.lock(&sink);
                }
                2 => {
                    let mut panel = Panel { on_tab: true, control, ..Panel::default() };
                    panel.control.lock(&sink);
                    panel.close();
                    control = std::mem::take(&mut panel.control);
                }
                3 => control.watch(&sink, now + HELD_MOST),
                // Let go at once: up as soon as the game has seen it.
                _ => {
                    control.let_go(&sink, now);
                    assert!(control.chord.is_some());
                    control.watch(&sink, now + MARGIN);
                }
            }
            assert!(control.chord.is_none(), "case {case}");
            control.let_go(&sink, later);
            assert_eq!(*sink.events.lock().unwrap(), [down.clone(), up.clone()].concat(), "case {case}");
        }
        let mut locked = Control::default();
        let sink = Sink::new(0);
        assert!(!locked.press_down(&binding, &sink, now) && sink.events.lock().unwrap().is_empty());
    }

    /// "Max" shares its key with one step more: a click sends nothing, only the key held with the button does.
    #[test]
    fn an_action_done_only_while_held_is_never_sent_as_a_click() {
        for (action, held) in [
            ("v_engineering_assignment_weapons_max", true),
            ("v_engineering_assignment_shields_max", true),
            ("v_engineering_assignment_engine_max", true),
            ("v_engineering_assignment_weapons_increase", false),
        ] {
            let profile = Profile::from_xml(&format!(
                r#"<ActionMaps><actionmap name="spaceship_power">
                    <action name="{action}" UILabel="@ui_power" keyboard="f5"/>
                </actionmap></ActionMaps>"#,
            ))
            .unwrap();
            let binding = Binding::resolve(action, &[], &profile);
            let sink = Sink::new(0);
            let mut control = Control { armed: true, ..Default::default() };
            assert_eq!(control.press(&binding, &sink, Instant::now()), !held, "{action}");
            assert_eq!(sink.events.lock().unwrap().is_empty(), held, "{action}");
            assert!(binding.by_key(Guard::Down), "{action}");
            assert_eq!(binding.by_key(Guard::Click), !held, "{action}");
        }
    }

    /// Two clicks in a row on a tab send one action while the first key is down; a locked, an unassigned or an unknown
    /// one sends nothing, and leaving the tab lets the key go and puts the lock on.
    #[test]
    fn a_tab_uses_the_lock_of_the_panel_and_sends_one_action_for_a_click() {
        let sink = Sink::new(0);
        let now = Instant::now();
        let mut panel = Panel { on_tab: true, ..Panel::default() };
        assert_eq!(panel.reach("v_lights", Guard::Click), Reach::Unbound, "no bindings read: nothing to press");
        assert!(!panel.lock_shown().armed);
        assert!(!panel.control.press(&binding(Timing::Follow), &sink, now), "locked");
        assert!(sink.events.lock().unwrap().is_empty());
        panel.control.armed = true;
        assert!(panel.control.press(&binding(Timing::Follow), &sink, now));
        assert!(!panel.control.press(&binding(Timing::Follow), &sink, now), "the first key is still down");
        panel.control.lock(&sink);
        let downs = sink.events.lock().unwrap().iter().filter(|e| !e.up).count();
        let ups = sink.events.lock().unwrap().iter().filter(|e| e.up).count();
        assert_eq!((downs, ups), (2, 2), "one chord of two keys, down and up");
        panel.control.armed = true;
        panel.close();
        assert!(!panel.control.armed && !panel.on_tab);
    }
}
