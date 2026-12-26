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

//! A button of the ship on a tab of the telemetry, in the main window and in the overlay. It looks like a key, not like
//! an instrument: a raised edge below, a lamp for its state, a lock where it cannot be pressed. It draws and tells of a
//! click; what a click sends is decided by the overlay alone.

use egui::{Rect, Response, Sense, Stroke, StrokeKind, TextStyle, Ui, pos2, vec2};
use versekit_core::language::t;
use versekit_core::telemetry::controls::{Control, Guard, Status};
use versekit_core::theme::Scheme;

use crate::{color, icons};

/// Whether a button can be pressed now, and why not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    Ready,
    /// The lock of the ship panel is on.
    Locked,
    /// The game is not in front.
    Behind,
    /// No key that can be pressed, and the game does not take the action directly.
    Unbound,
    /// In the main window: the button only shows its state there.
    #[default]
    Elsewhere,
}

impl Reach {
    fn text_key(self) -> Option<&'static str> {
        match self {
            Reach::Ready => None,
            Reach::Locked => Some("tm_knopf_gesperrt"),
            Reach::Behind => Some("tm_knopf_hinten"),
            Reach::Unbound => Some("tm_knopf_ohne"),
            Reach::Elsewhere => Some("tm_knopf_im_overlay"),
        }
    }
}

/// A button with what the telemetry tells of it.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub control: &'static Control,
    pub status: Option<Status>,
    pub reach: Reach,
    pub guard: Guard,
    /// It looks like a switch.
    pub switch: bool,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        (self.control.action, self.status, self.reach, self.guard, self.switch)
            == (other.control.action, other.status, other.reach, other.guard, other.switch)
    }
}

impl Shown {
    /// The word for the state, a dash where the game does not tell it.
    pub fn word(&self) -> String {
        self.status.map_or_else(|| "–".to_string(), |status| t(status.word))
    }

    /// What the button says on hover: its whole name, the state, and why it cannot be pressed.
    pub fn meaning(&self) -> String {
        let state = self.status.map_or_else(|| t("tm_knopf_unbekannt"), |status| t(status.word));
        let mut said = format!("{}\n{state}", t(self.control.label));
        if self.guard != Guard::Click {
            said.push('\n');
            said.push_str(&t(&format!("{}_h", self.guard.text_key())));
        }
        if let Some(why) = self.reach.text_key() {
            said.push('\n');
            said.push_str(&t(why));
        }
        said
    }
}

/// How high the raised edge of a key is.
const EDGE: f32 = 3.0;
/// The lamp of the state.
const LAMP: f32 = 4.0;

/// How long a button with [`Guard::Hold`] is held until it acts, in seconds.
pub const HOLD: f64 = 0.7;
/// How long an opened cover stays open.
pub const OPEN: f64 = 4.0;
/// A click this soon after the one that opened the cover is the second of a double click.
const TWICE: f64 = 0.35;

/// What the player did with a button in this frame.
pub struct Pressed {
    pub response: Response,
    /// Its action goes to the game, once.
    pub act: bool,
    /// The button is down and its key with it ([`Guard::Down`]).
    pub held: bool,
}

/// What a button keeps from frame to frame while its guard is at work.
#[derive(Clone, Copy, Default)]
struct Work {
    /// Since when it is held.
    since: Option<f64>,
    /// This press has acted or the pointer left the button: nothing more until it is let go.
    spent: bool,
    /// Since when the cover is open.
    open: Option<f64>,
}

impl Work {
    /// One frame: whether the button acts and whether it is held; how full the bar is.
    fn step(&mut self, guard: Guard, clicked: bool, down: bool, inside: bool, now: f64) -> (bool, bool, f32) {
        if !down {
            (self.since, self.spent) = (None, false);
        } else if !inside {
            (self.since, self.spent) = (None, self.spent || self.since.is_some());
        }
        let pressed = down && inside && !self.spent;
        match guard {
            Guard::Click => (clicked, false, 0.0),
            Guard::Down => {
                if pressed {
                    self.since.get_or_insert(now);
                }
                (false, pressed, 0.0)
            }
            Guard::Hold => {
                if !pressed {
                    return (false, false, 0.0);
                }
                let full = (now - *self.since.get_or_insert(now)) / HOLD;
                self.spent = full >= 1.0;
                (self.spent, false, full.clamp(0.0, 1.0) as f32)
            }
            Guard::Cover => {
                self.open = self.open.filter(|open| now - open <= OPEN);
                match self.open {
                    _ if !clicked => (false, false, 0.0),
                    None => {
                        self.open = Some(now);
                        (false, false, 0.0)
                    }
                    Some(open) if now - open < TWICE => (false, false, 0.0),
                    Some(_) => {
                        self.open = None;
                        (true, false, 0.0)
                    }
                }
            }
        }
    }
}

/// The button in `rect`, with `name` on it (empty: none). It takes a press only while it is [`Reach::Ready`].
pub fn button(ui: &mut Ui, scheme: &Scheme, rect: Rect, id: egui::Id, shown: &Shown, name: &str) -> Pressed {
    let ready = shown.reach == Reach::Ready;
    let sense = match shown.guard {
        _ if !ready => Sense::hover(),
        // A click ends when the pointer rests too long; a drag does not.
        Guard::Hold | Guard::Down => Sense::click_and_drag(),
        Guard::Click | Guard::Cover => Sense::click(),
    };
    let response = ui.interact(rect, id, sense);
    let mut work = ui.data(|data| data.get_temp::<Work>(id)).filter(|_| ready).unwrap_or_default();
    let (now, primary, pointer) =
        ui.input(|input| (input.time, input.pointer.primary_down(), input.pointer.interact_pos()));
    let (act, held, full) = if ready {
        let clicked = response.clicked_by(egui::PointerButton::Primary);
        let held = primary && response.is_pointer_button_down_on();
        work.step(shown.guard, clicked, held, pointer.is_some_and(|at| rect.contains(at)), now)
    } else {
        (false, false, 0.0)
    };
    ui.data_mut(|data| data.insert_temp(id, work));
    if work.since.is_some() || work.open.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
    let on = shown.status.and_then(|status| status.on);
    let down = ready && response.is_pointer_button_down_on();
    let radius = crate::control_radius(scheme);
    let ground = if on == Some(true) { scheme.field.mix(scheme.good, 0.22) } else { scheme.field };
    let ground = if ready && response.hovered() { ground.mix(scheme.hover, 0.5) } else { ground };
    let edge = if on == Some(true) { scheme.good } else { scheme.sub };
    let painter = ui.painter();
    // The raised edge: the key stands on it, pressed it sinks.
    painter.rect_filled(rect, radius, color(edge.mix(scheme.bg, 0.45)));
    let sink = if down { EDGE - 1.0 } else { 0.0 };
    let face =
        Rect::from_min_max(pos2(rect.left(), rect.top() + sink), pos2(rect.right(), rect.bottom() - EDGE + sink));
    painter.rect(face, radius, color(ground), Stroke::new(1.0, color(edge)), StrokeKind::Inside);
    guard_marks(painter, scheme, face, shown.guard, work.open.is_some(), full);

    let ink = if ready { scheme.fg } else { scheme.sub };
    let line = ui.text_style_height(&TextStyle::Small);
    let inner = face.shrink2(vec2(5.0, 3.0));
    let low = inner.height() < line * 2.0 + 2.0;
    let tall = inner.height() >= line * 4.0 + 4.0;
    // The lamp: filled while on, a ring while off, nothing while the state is not known. A switch has none.
    let mut right = inner.right();
    if shown.switch {
        let size = if !tall { vec2(22.0, 12.0) } else { vec2(34.0, 18.0) };
        let top = if low { inner.center().y - size.y / 2.0 } else { inner.top() };
        switch(ui, scheme, Rect::from_min_size(pos2(right - size.x, top), size), id, on);
        right -= size.x + 4.0;
    } else if let Some(on) = on {
        let at = pos2(right - LAMP, inner.top() + LAMP + 1.0);
        if on {
            painter.circle_filled(at, LAMP, color(scheme.good));
        } else {
            painter.circle_stroke(at, LAMP - 0.5, Stroke::new(1.0, color(scheme.sub)));
        }
        right -= LAMP * 2.0 + 3.0;
    }
    if matches!(shown.reach, Reach::Locked | Reach::Behind | Reach::Unbound) {
        let icon = if shown.reach == Reach::Unbound { "circle-x" } else { "lock" };
        if let Some(icon) = icons::image(icon, scheme.sub, 10.0) {
            icon.paint_at(ui, Rect::from_min_size(pos2(right - 10.0, inner.top()), vec2(10.0, 10.0)));
        }
        right -= 13.0;
    }
    let word = shown.word();
    // On one line without a name the state stands there.
    let name = if low && name.is_empty() { word.as_str() } else { name };
    let small = TextStyle::Small.resolve(ui.style());
    if low {
        // One line: the name, the state on hover and by the lamp.
        let room = (right - inner.left()).max(1.0);
        let laid = crate::text_fit::in_rows(ui.painter(), name, small, color(ink), room, 1);
        ui.painter().galley(pos2(inner.left(), inner.center().y - laid.size().y / 2.0), laid, color(ink));
    } else if name.chars().count() == 1 {
        // A sign, as on a key: large in the middle, the state on hover.
        let font = TextStyle::Heading.resolve(ui.style());
        let laid = ui.painter().layout_no_wrap(name.to_string(), font, color(ink));
        ui.painter().galley(inner.center() - laid.size() / 2.0, laid, color(ink));
    } else {
        let symbol = 16.0;
        if tall && let Some(icon) = icons::image(shown.control.icon(), scheme.accent, symbol) {
            icon.paint_at(ui, Rect::from_min_size(inner.min, vec2(symbol, symbol)));
        }
        let state = crate::text_fit::in_rows(ui.painter(), &word, small.clone(), color(scheme.sub), inner.width(), 1);
        let foot = inner.bottom() - state.size().y;
        // Below the lamp and the lock where there is room for them, else beside.
        let under = inner.top() + if tall { symbol + 2.0 } else { 13.0 };
        let below = tall || foot - under >= line;
        let head = if below { under } else { inner.top() };
        let wide = if below { inner.width() } else { (right - inner.left()).max(1.0) };
        let rows = if foot - head >= line * 2.0 { 2 } else { 1 };
        let font = if tall && inner.width() >= 110.0 { TextStyle::Body.resolve(ui.style()) } else { small };
        if !name.is_empty() {
            let laid = crate::text_fit::in_rows(ui.painter(), name, font, color(ink), wide, rows);
            ui.painter().galley(pos2(inner.left(), foot - laid.size().y), laid, color(ink));
        }
        ui.painter().galley(pos2(inner.left(), foot), state, color(scheme.sub));
    }
    let said = format!("{}: {}", t(shown.control.label), shown.word());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, &said));
    Pressed { response, act, held }
}

/// The switch of a control: its knob right and lit while on, left while off, a hollow one in the middle while the state
/// is not known. It follows the telemetry, not the click, and jumps where the player wants no motion.
fn switch(ui: &Ui, scheme: &Scheme, rect: Rect, id: egui::Id, on: Option<bool>) {
    let wanted = on.map_or(0.5, |on| if on { 1.0 } else { 0.0 });
    let time = if versekit_core::motion::reduced() { 0.0 } else { 0.12 };
    let at = ui.ctx().animate_value_with_time(id.with("schalter"), wanted, time);
    let painter = ui.painter();
    let round = rect.height() / 2.0;
    let (ground, edge) = match on {
        Some(true) => (scheme.good.mix(scheme.field, 0.35), scheme.good),
        Some(false) => (scheme.track, scheme.sub),
        None => (scheme.field, scheme.sub),
    };
    painter.rect(rect, round, color(ground), Stroke::new(1.0, color(edge)), StrokeKind::Inside);
    let center = pos2(rect.left() + round + at * (rect.width() - round * 2.0), rect.center().y);
    if on.is_some() {
        painter.circle_filled(center, round - 3.0, color(scheme.fg));
    } else {
        painter.circle_stroke(center, round - 3.5, Stroke::new(1.0, color(scheme.sub)));
    }
}

/// What tells the guard of a button at a glance: the empty bar at its foot, which fills while it is held, the stripes
/// of the cover, gone and framed once it is open, or a full line under a key that stays down.
fn guard_marks(painter: &egui::Painter, scheme: &Scheme, face: Rect, guard: Guard, open: bool, full: f32) {
    let foot =
        Rect::from_min_max(pos2(face.left() + 5.0, face.bottom() - 3.0), pos2(face.right() - 5.0, face.bottom()));
    match guard {
        Guard::Click => (),
        Guard::Hold => {
            painter.rect_filled(foot, 1.0, color(scheme.gold.mix(scheme.field, 0.7)));
            if full > 0.0 {
                let done = Rect::from_min_size(face.min, vec2(face.width() * full, face.height()));
                painter.rect_filled(done, 0.0, color(scheme.gold).gamma_multiply(0.3));
                let done = Rect::from_min_size(foot.min, vec2(foot.width() * full, foot.height()));
                painter.rect_filled(done, 1.0, color(scheme.gold));
            }
        }
        Guard::Cover if open => {
            painter.rect_stroke(face, 2.0, Stroke::new(2.0, color(scheme.gold)), StrokeKind::Inside);
        }
        Guard::Cover => {
            let painter = painter.with_clip_rect(face.shrink(1.0).intersect(painter.clip_rect()));
            let line = Stroke::new(3.0, color(scheme.gold).gamma_multiply(0.28));
            let mut left = face.left() - face.height();
            while left < face.right() {
                painter.line_segment([pos2(left, face.bottom()), pos2(left + face.height(), face.top())], line);
                left += 12.0;
            }
        }
        Guard::Down => {
            painter.rect_filled(foot, 1.0, color(scheme.accent.mix(scheme.field, 0.4)));
        }
    }
}

/// The button filling the tile `place` of the main window: it shows its state there and is pressed in the overlay.
pub fn tile(ui: &mut Ui, scheme: &Scheme, shown: &Shown, name: &str, place: &str) {
    let rect = ui.available_rect_before_wrap();
    let id = ui.make_persistent_id(("schiffsknopf", place));
    button(ui, scheme, rect, id, shown, name).response.on_hover_text(shown.meaning());
}

#[cfg(test)]
mod tests {
    use super::*;
    use versekit_core::language::{Choice, set_thread_language};
    use versekit_core::telemetry::controls;

    const PLACE: Rect = Rect { min: egui::Pos2 { x: 10.0, y: 10.0 }, max: egui::Pos2 { x: 140.0, y: 140.0 } };

    fn shown(on: Option<bool>, reach: Reach) -> Shown {
        let control = controls::of_key("@v_toggle_landing_system").expect("the gear");
        let word = |on| if on { "tm_c_ausgefahren" } else { "tm_c_eingefahren" };
        let status = on.map(|on| Status { word: word(on), on: Some(on) });
        Shown { control, status, reach, guard: Guard::Click, switch: false }
    }

    /// The clicks of a press and a release on the button, frame by frame, and what the last frame drew.
    fn clicks(shown: &Shown) -> (usize, Vec<egui::Shape>) {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let at = PLACE.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let frames = [
            vec![],
            vec![egui::Event::PointerMoved(at)],
            vec![press(true)],
            vec![],
            vec![press(false)],
            vec![],
            vec![],
        ];
        let (mut count, mut drawn) = (0, Vec::new());
        for events in frames {
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                let id = ui.make_persistent_id("knopf");
                let name = shown.control.name();
                count += usize::from(button(ui, versekit_core::theme::current(), PLACE, id, shown, &name).act);
            });
            output.textures_delta.clear();
            drawn = output.shapes.into_iter().map(|clipped| clipped.shape).collect();
        }
        (count, drawn)
    }

    #[test]
    fn one_press_is_one_click_and_a_button_out_of_reach_takes_none() {
        let _guard = crate::language_lock();
        assert_eq!(clicks(&shown(None, Reach::Ready)).0, 1, "an unknown state keeps the button working");
        for reach in [Reach::Locked, Reach::Behind, Reach::Unbound, Reach::Elsewhere] {
            assert_eq!(clicks(&shown(Some(true), reach)).0, 0, "{reach:?}");
        }
    }

    /// A held button acts once however long it is held, not after a short press nor once the pointer left it; a cover
    /// needs a second click that is no double click, and closes by itself; a key stays down only while the button does.
    #[test]
    fn a_guard_lets_through_one_action_for_one_press() {
        let steps = |guard, frames: &[(f64, bool, bool, bool)]| {
            let mut work = Work::default();
            let told =
                frames.iter().map(|(now, clicked, down, inside)| work.step(guard, *clicked, *down, *inside, *now));
            let told: Vec<_> = told.map(|(act, held, _)| (act, held)).collect();
            (told.iter().filter(|t| t.0).count(), told.iter().map(|t| t.1).collect::<Vec<_>>())
        };
        let down = |now: f64| (now, false, true, true);
        let up = |now: f64| (now, true, false, true);
        let away = |now: f64| (now, false, true, false);
        let hold = |frames: &[_]| steps(Guard::Hold, frames).0;
        assert_eq!(hold(&[down(0.0), down(0.5), up(0.6), down(1.0), down(1.5), up(1.6)]), 0, "two short ones");
        assert_eq!(hold(&[down(0.0), down(0.8), down(2.0), down(9.0), up(9.1)]), 1);
        assert_eq!(hold(&[down(0.0), away(0.5), down(0.6), down(5.0), up(5.1)]), 0, "left once");
        assert_eq!(hold(&[down(0.0), down(0.8), away(1.0), down(1.1), down(3.0), up(3.1)]), 1, "back again");
        let cover = |frames: &[_]| steps(Guard::Cover, frames).0;
        assert_eq!(cover(&[up(0.0), up(0.2)]), 0, "a double click only opens");
        assert_eq!(cover(&[up(0.0), up(1.0), up(1.2)]), 1, "closed again after it");
        assert_eq!(cover(&[up(0.0), up(OPEN + 0.1)]), 0, "closed by itself");
        let (acts, held) = steps(Guard::Down, &[down(0.0), down(3.0), away(3.1), down(3.2), up(4.0), down(5.0)]);
        assert_eq!((acts, held), (0, vec![true, true, false, false, false, true]));
        assert_eq!(steps(Guard::Click, &[down(0.0), up(0.1)]).0, 1);
    }

    #[test]
    fn a_guarded_button_takes_no_plain_click_and_none_out_of_reach() {
        let _guard = crate::language_lock();
        for guard in [Guard::Hold, Guard::Cover, Guard::Down] {
            for reach in [Reach::Ready, Reach::Locked, Reach::Behind] {
                assert_eq!(clicks(&Shown { guard, ..shown(Some(true), reach) }).0, 0, "{guard:?} {reach:?}");
            }
        }
    }

    #[test]
    fn an_unknown_state_has_no_lamp_and_no_word_and_a_locked_button_still_tells_its_own() {
        let _guard = crate::language_lock();
        set_thread_language(Choice::Ru);
        let lamps = |shapes: &[egui::Shape]| shapes.iter().filter(|s| matches!(s, egui::Shape::Circle(_))).count();
        assert_eq!(lamps(&clicks(&shown(None, Reach::Ready)).1), 0);
        assert_eq!(shown(None, Reach::Ready).word(), "–");
        assert_eq!(lamps(&clicks(&shown(Some(true), Reach::Locked)).1), 1);
        let locked = shown(Some(true), Reach::Locked);
        assert_eq!(locked.word(), t("tm_c_ausgefahren"));
        assert!(locked.meaning().contains(&t("tm_knopf_gesperrt")));
    }

    /// The names stand whole on a tile of one cell of the main window, in Russian and in English.
    #[test]
    fn every_name_stands_whole_on_one_cell() {
        let _guard = crate::language_lock();
        for language in [Choice::Ru, Choice::En] {
            set_thread_language(language);
            for control in controls::all() {
                let drawn = clicks(&Shown { control, status: None, ..shown(None, Reach::Locked) }).1;
                let cut: Vec<_> = drawn
                    .iter()
                    .filter_map(|s| match s {
                        egui::Shape::Text(text) if text.galley.elided => Some(text.galley.text().to_string()),
                        _ => None,
                    })
                    .collect();
                assert!(cut.is_empty(), "{language:?} {}: {cut:?}", control.action);
            }
        }
        set_thread_language(Choice::Ru);
    }

    /// Pictures of the button beside an instrument, in every state and size (kept with `VERSEKIT_PICTURES`).
    #[test]
    fn the_button_in_pictures() {
        use crate::test_picture::{dark_and_light, frame, keep};
        let _guard = crate::language_lock();
        set_thread_language(Choice::Ru);
        let states = [
            shown(Some(true), Reach::Ready),
            shown(Some(false), Reach::Ready),
            shown(None, Reach::Ready),
            shown(Some(true), Reach::Locked),
            shown(None, Reach::Unbound),
            Shown { guard: Guard::Hold, ..shown(Some(false), Reach::Ready) },
            Shown { guard: Guard::Cover, ..shown(Some(true), Reach::Ready) },
            Shown { guard: Guard::Down, ..shown(None, Reach::Ready) },
            Shown { switch: true, ..shown(Some(true), Reach::Ready) },
            Shown { switch: true, ..shown(Some(false), Reach::Locked) },
            Shown { switch: true, ..shown(None, Reach::Ready) },
        ];
        for scheme in dark_and_light() {
            let ctx = egui::Context::default();
            crate::install(&ctx);
            crate::apply(&ctx, scheme);
            let image = frame(&ctx, scheme, egui::vec2(1510.0, 260.0), 1.5, |ui| {
                for (at, state) in states.iter().enumerate() {
                    let left = 10.0 + at as f32 * 136.0;
                    for (row, (top, size)) in
                        [(10.0, vec2(130.0, 130.0)), (150.0, vec2(72.0, 68.0)), (228.0, vec2(130.0, 22.0))]
                            .into_iter()
                            .enumerate()
                    {
                        let id = ui.make_persistent_id((at, row));
                        let name = state.control.name();
                        button(ui, scheme, Rect::from_min_size(pos2(left, top), size), id, state, &name);
                    }
                }
            });
            let has = |tone: egui::Color32| image.pixels().any(|p| p.0[..3] == tone.to_array()[..3]);
            assert!(has(color(scheme.good)), "{}: the lamp of a state that is on", scheme.id);
            if let Some(path) = keep(&image, &format!("knopf-{}.png", scheme.id)) {
                eprintln!("picture: {}", path.display());
            }
        }
    }
}
