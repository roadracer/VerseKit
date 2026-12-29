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
//! Flight controls share the existing command and hold path with the editable desk.
use super::*;

const APPROACH: [&str; 4] = ["gear", "vtol", "doors", "lights"];
const PILOT: [&str; 9] = ["mode", "limiter", "cruise", "decoupled", "gravity", "atc", "power", "docking", "starmap"];

fn eta(agl: f64, vertical: f64) -> Option<f64> {
    let seconds = agl / -vertical;
    (agl.is_finite() && vertical.is_finite() && agl > 0. && vertical < -0.5 && seconds < 600.).then_some(seconds)
}

pub(super) fn key(act: &str) -> bool {
    APPROACH.contains(&act) || PILOT.contains(&act)
}

fn icon(act: &str) -> &'static str {
    match act {
        "gear" => "M4 3h16M12 3v10M6 4l6 7M8 17a4 4 0 1 0 8 0a4 4 0 1 0 -8 0M3 22h18",
        "vtol" => "M4 15V4l-3 4m3 -4l3 4M20 15V4l-3 4m3 -4l3 4M2 19h20M12 19V9",
        "doors" => "M3 20V4l8 -2v20zM21 20V4l-8 -2v20zM8 11v2M16 11v2",
        "lights" => "M14 4v16C-1 20 -1 4 14 4M17 7h5M17 12h5M17 17h5",
        "power" => "M12 2v10M7 5a9 9 0 1 0 10 0",
        "atc" => "M12 8v14M8 22l4 -11l4 11M5 4a9 9 0 0 0 0 13M19 4a9 9 0 0 1 0 13M8 7a5 5 0 0 0 0 7M16 7a5 5 0 0 1 0 7",
        "docking" => "M2 8h6v8H2M22 8h-6v8h6M8 5v14M16 5v14M8 12h8",
        "starmap" => "M2 5l7 -3l6 3l7 -3v17l-7 3l-6 -3l-7 3zM9 2v17M15 5v17",
        "gravity" => "M3 17h18M6 21h12M12 14V2l-5 5m5 -5l5 5",
        "decoupled" => "M2 7h6l8 10h6l-3 -3m3 3l-3 3M2 17h6l2 -3M14 10l2 -3h6l-3 -3m3 3l-3 3",
        "limiter" => "M3 18a10 10 0 1 1 18 0M12 14l5 -6M3 14h2M19 14h2M12 4v2",
        "cruise" => "M3 5l7 7l-7 7M12 5l7 7l-7 7",
        _ => "M12 2l9 19l-9 -5l-9 5z",
    }
}

impl Desk {
    // Reflow only the factory grid. Custom layouts keep every item, rotation and hit region.
    pub(super) fn factory_grid(&self, kind: &str) -> bool {
        if self.tabs.tab().kind != kind || self.tabs.edit {
            return false;
        }
        let preset = &super::super::state::data().presets[kind];
        let original = preset.sit.get(self.tabs.shown()).unwrap_or(&preset.items);
        let current = self.tabs.list();
        let tab = self.tabs.tab();
        if (tab.cols, tab.rows) != (50., 27.) {
            return false;
        }
        // Before cruise was added the first pair occupied the entire row.
        // Match every other property, including overrides on individual keys.
        let legacy = kind == "flight" && current.len() + 1 == original.len();
        let same = |old_party: bool| {
            let mut items = current.iter();
            for b in original {
                let (x, w) = match b.t.as_str() {
                    "mode" if legacy => (38., 6.),
                    "limiter" if legacy => (44., 6.),
                    "cruise" if legacy => continue,
                    "partyRoster" if old_party => (0., 14.),
                    "partyScene" if old_party => (14., 23.),
                    "partyManage" if old_party => (37., 13.),
                    _ => (b.x, b.w),
                };
                let Some(a) = items.next() else { return false };
                if a.t != b.t || (a.x, a.y, a.w, a.h) != (x, b.y, w, b.h) || a.more != b.more {
                    return false;
                }
            }
            items.next().is_none()
        };
        same(false) || (kind == "party" && same(true))
    }

    pub(super) fn flight_button(&self, env: &Env, it: &Item) -> bool {
        if self.tabs.edit
            || self.tabs.tab().kind != "flight"
            || (it.t != "systems" && (it.def().kind != "button" || !key(&it.t)))
        {
            return false;
        }
        let rect = env.place(Room::of(it));
        env.flight.is_some()
            || (rect.width() >= if it.t == "systems" { 225. } else { 58. }
                && rect.height() >= 38.
                && it.more.keys().all(|k| matches!(k.as_str(), "label" | "hold")))
    }

    pub(super) fn flight_strip(&mut self, ui: &mut Ui, env: &Env, seen: &mut HashSet<Id>) {
        let Some(strip) = env.flight else { return };
        let narrow = strip.width() < 980.;
        let rows = if narrow { 4 } else { 1 };
        let row = strip.height() / rows as f32;
        let width = if narrow { strip.width() } else { strip.width() * 0.44 };
        let scope = Rect::from_min_size(strip.min, vec2(width, row)).shrink(3.);
        let c = &env.tints;
        let p = ui.painter_at(scope);
        p.rect_filled(scope, 2., c.field);
        let s = self.readings();
        let link = self.on() && s.link;
        let data = link && s.in_ship() && !s.vehicle();
        let (agl, vertical) = if data { (s.n("radarAlt"), s.n("vspeed")) } else { (f64::NAN, f64::NAN) };
        let time = eta(agl, vertical);
        let gauge = |v: f64, unit: &str| {
            if !v.is_finite() {
                "—".into()
            } else if unit == "m/s" {
                format!("{v:+.1} {unit}")
            } else {
                format!("{v:.1} {unit}")
            }
        };
        let estimate = match time {
            Some(v) if v < 1. => "<1 s".into(),
            Some(v) => format!("≈{v:.0} s"),
            None => "—".into(),
        };
        let reason = if !link {
            "hk_party_no_contact"
        } else if !agl.is_finite() || !vertical.is_finite() {
            "hk_flight_missing"
        } else if vertical >= -0.5 {
            "hk_flight_level"
        } else {
            "hk_flight_eta"
        };
        for (i, (label, value)) in
            [("AGL".into(), gauge(agl, "m")), ("V/S".into(), gauge(vertical, "m/s")), (t(reason), estimate)]
                .into_iter()
                .enumerate()
        {
            let w = scope.width() / 3.;
            let a = Rect::from_min_size(scope.min + vec2(i as f32 * w, 0.), vec2(w, scope.height()));
            let ink = if i == 2 && time.is_some_and(|v| v < 5.) { c.warn } else { c.acc };
            let p = ui.painter_at(a);
            p.vline(a.left(), a.y_range(), Stroke::new(1., c.line2));
            let g = paint::line(&p, &label, medium(14.), c.mute, w - 14.);
            p.galley(a.left_center() + vec2(9., -21.), g, c.mute);
            p.text(
                a.left_center() + vec2(9., 8.),
                Align2::LEFT_CENTER,
                value,
                semi(if w < 148. { 16. } else { 20. }),
                ink,
            );
        }
        ui.interact(scope, ui.scope_id().with("approach"), Sense::hover()).on_hover_text(t("hk_flight_estimate"));
        for (i, act) in APPROACH.into_iter().chain(PILOT.into_iter().take(if narrow { 9 } else { 0 })).enumerate() {
            let (x, y, w) = if narrow {
                if i < 4 {
                    (i, 1, 4)
                } else if i < 9 {
                    (i - 4, 2, 5)
                } else {
                    (i - 9, 3, 4)
                }
            } else {
                (i, 0, 4)
            };
            let base = if narrow { 0. } else { width };
            let step = (strip.width() - base) / w as f32;
            let r = Rect::from_min_size(strip.min + vec2(base + x as f32 * step, y as f32 * row), vec2(step, row))
                .shrink(2.);
            let id = ui.scope_id().with(("flight-deck", act));
            seen.insert(id);
            let spot = Spot {
                flight: true,
                id,
                around: r.center(),
                corner: r.min,
                shape: shape_points("chamfer", r.width().into(), r.height().into()),
                degrees: 0,
            };
            self.spot(ui, env, &spot, act, "", false);
        }
    }

    pub(super) fn flight_face(
        &self,
        ui: &Ui,
        env: &Env,
        response: &Response,
        act: &str,
        label: &str,
        hold: bool,
    ) -> Option<String> {
        let q = self.with_cx(ui.ctx(), env, false, |cx| cx.look(act));
        let c = &env.tints;
        let p = ui.painter_at(response.rect);
        let r = response.rect.shrink(1.);
        let pressed = response.is_pointer_button_down_on();
        let lit = q.on == Some(true);
        let tone = if q.bad {
            c.bad
        } else if q.moving || q.wait {
            c.warn
        } else if q.off {
            c.mute
        } else {
            c.acc
        };
        let base = if q.off {
            c.bg
        } else if pressed {
            c.sel2
        } else if response.hovered() {
            c.hov
        } else if lit {
            c.sel
        } else {
            c.field
        };
        let notch = 6.;
        let points = vec![
            r.left_top() + vec2(notch, 0.),
            r.right_top(),
            r.right_bottom() - vec2(0., notch),
            r.right_bottom() - vec2(notch, 0.),
            r.left_bottom(),
            r.left_top() + vec2(0., notch),
        ];
        p.add(Shape::convex_polygon(
            points,
            base,
            Stroke::new(1., if lit || q.wait || pressed { tone } else { c.line2 }),
        ));
        let compact = r.height() < 34.;
        let y = r.top() + if compact { 2. } else { 4. };
        let x = r.left() + 8.;
        let bright = lit || q.wait || q.moving || pressed;
        p.line_segment([pos2(x, y), pos2(r.right() - 8., y)], Stroke::new(1., c.line2));
        if q.off {
            for j in 0..4 {
                let a = pos2(x + j as f32 * 5., y + 2.);
                p.line_segment([a, a + vec2(3., -4.)], Stroke::new(1., tone));
            }
        } else {
            let pos = if lit { r.right() - 30. } else { x };
            p.line_segment(
                [pos2(pos, y), pos2(pos + 21., y)],
                Stroke::new(if bright { 3. } else { 2. }, if bright { tone } else { c.mute }),
            );
        }
        // A guarded rocker shows an observed latch only. Transient replies and unknowns stay neutral.
        let rocker = r.width() >= 168. && !(compact && hold) && def(act).state && !q.off && !q.wait && !q.bad;
        if rocker {
            let tone = if q.moving || q.bad {
                tone
            } else if lit {
                c.good
            } else {
                c.mute
            };
            paint::Toggle::new(q.on, 20.).paint(&p, r.right_center() - vec2(27., -2.), tone);
        }
        let show_icon =
            !compact && !(act == "gear" && q.wait) && r.width() >= 116. && (act != "limiter" || r.width() >= 150.);
        let left = if show_icon { 36. } else { 7. };
        if show_icon {
            symbol(&p, r.left_center() + vec2(18., 2.), icon(act), 20., tone);
        }
        let ink = if q.off { c.mute } else { c.text };
        let note = if q.off && q.word.is_empty() {
            t("hk_party_no_contact")
        } else if !q.word.is_empty() {
            tr(&q.word).into_owned()
        } else if def(act).state {
            "—".into()
        } else {
            String::new()
        };
        let two = (!note.is_empty() || hold) && r.height() >= 30.;
        let label = tr(if compact && act == "limiter" {
            "Лимит"
        } else if label.is_empty() {
            &def(act).name
        } else {
            label
        });
        // Keep the command reply on the title line and reserve the lower line for telemetry.
        let (label, note) = if act == "gear" && q.wait {
            let state = self.with_cx(ui.ctx(), env, false, |cx| {
                if cx.on && cx.s.link && cx.s.in_ship() && !cx.s.vehicle() { cx.told(act).word } else { String::new() }
            });
            (format!("{label} · {note}"), if state.is_empty() { "—".into() } else { tr(&state).into_owned() })
        } else {
            (label.into_owned(), note)
        };
        let (mut size, offset, lift, gap) = if compact {
            (14., 0., 7., 0.)
        } else {
            (if r.width() > 150. { 16. } else { 14. }, if pressed { 3. } else { 1. }, 7., 2.)
        };
        let room = r.width() - left - if rocker { 51. } else { 5. };
        while size > 14. && wide(&p, &label, semi(size)) > room {
            size -= 1.;
        }
        let a = r.left_center() + vec2(left, offset);
        let mut title = label.clone();
        if !two && !note.is_empty() {
            let combined = format!("{label} · {note}");
            if wide(&p, &combined, semi(size)) <= room {
                title = combined;
            } else if q.wait || q.bad || q.moving || act == "mode" {
                title = note.clone();
            }
        }
        let g = paint::line(&p, &title, semi(size), ink, room);
        p.galley(a - vec2(0., g.size().y / 2. + if two { lift } else { 0. }), g, ink);
        if two {
            let hint = if hold && !q.off && !q.wait {
                let full = format!("{} · {}", note, tr("Удерживайте"));
                if wide(&p, &full, medium(14.)) <= room { full } else { note.clone() }
            } else {
                note.clone()
            };
            let g = paint::line(&p, &hint, medium(14.), tone, room);
            p.galley(a + vec2(0., gap), g, tone);
        }
        let gesture =
            if hold && !q.off { format!(" · {} 0.7 s", tr("Удерживайте")) } else { String::new() };
        if hold && !q.off {
            symbol(&p, r.right_top() + vec2(-10., 12.), "M12 5a8 8 0 1 0 0.1 0M12 9v5l3 2M9 2h6", 13., c.warn);
        }
        response.clone().on_hover_text(format!("{label}  {note}{gesture}"));
        Some(if act == "gear" && q.wait { format!("{note}, {}", tr(&q.word)) } else { note })
    }
}

#[test]
fn approach_needs_both_measurements_and_real_descent() {
    assert_eq!(eta(60., -3.), Some(20.));
    for (a, v) in [(0., -3.), (f64::NAN, -3.), (60., f64::NAN), (60., 0.), (60., 2.), (60., -0.5), (600., -1.)] {
        assert_eq!(eta(a, v), None);
    }
}

#[test]
fn saved_party_grid_keeps_custom_column_widths() {
    let mut desk = Desk::new(None, false);
    let at = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "party").unwrap();
    desk.tabs.choose(at);
    for (item, (x, w)) in desk.tabs.tab_mut().items.iter_mut().zip([(0., 14.), (14., 23.), (37., 13.)]) {
        (item.x, item.w) = (x, w);
    }
    assert!(desk.factory_grid("party"));
    desk.tabs.tab_mut().items[0].w -= 1.;
    assert!(!desk.factory_grid("party"));
}
