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

//! The on-foot watch stays visible when the figure fills the canvas.
use super::{Desk, Env, Feed, draw, medium, paint, semi, wide};
use egui::{Align2, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use std::collections::VecDeque;
use std::time::Instant;
use versekit_core::language::t;
use versekit_core::telemetry::{biometrics::Part, catalog::Reading};

fn tr(text: &str) -> std::borrow::Cow<'_, str> {
    use versekit_core::language::{Lang, current};
    if current() == Lang::De {
        return std::borrow::Cow::Borrowed(match text {
            "Воздух непригоден" => "Nicht atembar",
            "Проверь шлем" => "Helm prüfen",
            "Воздух" => "Luft",
            "Пригоден" => "Atembar",
            "Травмы" => "Verletzungen",
            "Тяжёлая" => "Schwer",
            "Средняя" => "Mittel",
            "Лёгкая" => "Leicht",
            "Левая нога" => "Linkes Bein",
            "Правая нога" => "Rechtes Bein",
            "Левая рука" => "Linker Arm",
            "Правая рука" => "Rechter Arm",
            "Вернуть приборы" => "Instrumente zeigen",
            "Увеличить голограмму" => "Hologramm vergrößern",
            _ => return super::tr(text),
        });
    }
    super::tr(text)
}

/// Only distinct game frames count. Never project a remaining lifetime from a short fall.
#[derive(Default)]
pub(super) struct Oxygen(VecDeque<(Instant, f64)>);

impl Oxygen {
    fn change(&mut self, time: Option<Instant>, value: f64) -> Option<(f64, u64)> {
        let Some(now) = time.filter(|_| (0.0..=100.0).contains(&value)) else {
            self.0.clear();
            return None;
        };
        if let Some(&(last, _)) = self.0.back()
            && (now < last || now.duration_since(last).as_secs_f32() > 2.0)
        {
            self.0.clear();
        }
        if self.0.back().is_none_or(|(last, _)| now.duration_since(*last).as_secs_f32() >= 0.25) {
            self.0.push_back((now, value));
        }
        while self.0.get(1).is_some_and(|(at, _)| now.duration_since(*at).as_secs() >= 10) {
            self.0.pop_front();
        }
        let &(at, start) = self.0.front()?;
        let seconds = now.duration_since(at).as_secs_f64();
        (seconds >= 10.0).then_some((value - start, seconds.round() as u64))
    }
}

struct Tile {
    label: String,
    value: String,
    level: &'static str,
    fill: Option<f64>,
}

impl Tile {
    fn show(&self, ui: &Ui, area: Rect, colors: &paint::Tints, index: usize) {
        let painter = ui.painter_at(area);
        let ink = match self.level {
            "bad" => colors.bad,
            "warn" => colors.warn,
            _ => colors.text,
        };
        painter.rect_filled(area, 4.0, colors.hov);
        let label = if self.level.is_empty() { self.label.clone() } else { format!("!  {}", self.label) };
        let spoken = format!("{label}  {}", self.value);
        ui.interact(area, ui.scope_id().with(("foot-reading", index)), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
        let room = (area.width() - 12.0).max(0.0);
        let (main, extra) = self.value.split_once('\n').unwrap_or((&self.value, ""));
        let more = !extra.is_empty();
        for (text, y, mut size, font, color) in [
            (
                label.as_str(),
                13.0,
                14.0,
                medium as fn(f32) -> egui::FontId,
                if self.level.is_empty() { colors.mute } else { ink },
            ),
            (main, if more { 29.0 } else { 35.0 }, if more { 17.0 } else { 22.0 }, semi, ink),
            (extra, 46.0, 14.0, medium, colors.text),
        ] {
            if text.is_empty() {
                continue;
            }
            while size > 9.0 && wide(&painter, text, font(size)) > room {
                size -= 1.0;
            }
            painter.text(area.min + vec2(6.0, y), Align2::LEFT_CENTER, text, font(size), color);
        }
        if let Some(percent) = self.fill {
            let mut line = Rect::from_min_size(pos2(area.left() + 6.0, area.bottom() - 6.0), vec2(room, 3.0));
            painter.rect_filled(line, 1.0, colors.line);
            line.set_width(room * (percent as f32 / 100.0).clamp(0.0, 1.0));
            painter.rect_filled(line, 1.0, if self.level.is_empty() { colors.acc } else { ink });
        }
    }
}

impl Desk {
    pub(super) fn foot_summary(&mut self, ui: &mut Ui, env: &mut Env, feed: &Feed) {
        let live = feed.live.filter(|_| !self.sim.on && !feed.off);
        let now = Instant::now();
        let number = |name, key| {
            if self.sim.on && self.sim.s.link {
                self.sim.s.n(name)
            } else {
                live.and_then(|(state, _)| state.read_key(key, now))
                    .and_then(|r| r.number())
                    .map_or(f64::NAN, |v| if matches!(name, "health" | "o2") { v * 100.0 } else { v })
            }
        };
        let health = number("health", "gesundheit");
        let o2 = number("o2", "sauerstoff");
        let pulse = number("pulse", "puls");
        let temp = number("temp", "koerpertemperatur");
        let change = self.oxygen.change(live.and_then(|(state, _)| state.group_received_at(6)), o2);
        let oxygen = change.map_or_else(
            || t("tm_w_sauerstoff").to_string(),
            |(d, seconds)| format!("O2  {d:+.1} {} / {seconds} {}", tr("п.п."), tr("сек")),
        );
        let air = match live.and_then(|(state, _)| state.read_key("atemluft", now)) {
            Some(Reading::Flag(false)) => ("Воздух непригоден", "Проверь шлем", "bad"),
            Some(Reading::Flag(true)) => ("Воздух", "Пригоден", ""),
            _ => ("Воздух", "—", ""),
        };
        let injuries = env.foot_injuries.insert(Vec::new());
        if health.is_finite() {
            if let Some((_, body)) = live {
                env.foot_neck =
                    body.tier(Part::Neck).is_some_and(|neck| body.tier(Part::Head).is_none_or(|head| neck < head));
                for part in Part::ALL {
                    if let Some(tier) = body.tier(part) {
                        let name = match part {
                            Part::LeftLeg => tr("Левая нога").into_owned(),
                            Part::RightLeg => tr("Правая нога").into_owned(),
                            Part::LeftArm => tr("Левая рука").into_owned(),
                            Part::RightArm => tr("Правая рука").into_owned(),
                            _ => t(part.text_key()).to_string(),
                        };
                        injuries.push((tier, name));
                    }
                }
            } else if self.sim.on {
                for part in draw::hurt_of(&self.sim.s) {
                    let name = if part == 1 { "Торс" } else { super::super::state::BODY[part].1 };
                    injuries.push((self.sim.s.inj[part], tr(name).into_owned()));
                }
            }
        }
        injuries.sort_by_key(|(tier, _)| *tier);
        let mut injury = Tile { label: tr("Травмы").into_owned(), value: "—".into(), level: "", fill: None };
        if let Some((tier, part)) = injuries.first() {
            let severity = match tier {
                1 => "Тяжёлая",
                2 => "Средняя",
                _ => "Лёгкая",
            };
            injury.label = format!("{} · T{tier}", tr(severity));
            injury.value = part.clone();
            if let [_, (other_tier, other)] = injuries.as_slice() {
                injury.value = format!("{part}\n+ {other} T{other_tier}");
            } else if injuries.len() > 2 {
                injury.value += &format!(" +{}", injuries.len() - 1);
            }
            injury.level = if *tier == 1 { "bad" } else { "warn" };
        }
        let percent = |label, v: f64, warn, bad| Tile {
            label,
            value: if v.is_finite() { format!("{v:.0} %") } else { "—".into() },
            level: draw::low_bad(v, warn, bad),
            fill: v.is_finite().then_some(v),
        };
        let tiles = [
            percent(t("tm_w_gesundheit").to_string(), health, 60.0, 30.0),
            percent(oxygen, o2, 35.0, 15.0),
            Tile { label: tr(air.0).into_owned(), value: tr(air.1).into_owned(), level: air.2, fill: None },
            injury,
            Tile {
                label: t("tm_w_puls").to_string(),
                value: if pulse.is_finite() { format!("{pulse:.0} bpm") } else { "—".into() },
                level: if pulse > 155.0 {
                    "bad"
                } else if pulse > 125.0 {
                    "warn"
                } else {
                    ""
                },
                fill: None,
            },
            Tile {
                label: t("tm_w_koerpertemperatur").to_string(),
                value: if temp.is_finite() { format!("{temp:.1} °C") } else { "—".into() },
                level: if temp.is_finite() && !(35.0..=39.0).contains(&temp) { "warn" } else { "" },
                fill: None,
            },
        ];
        let bar = env.canvas;
        let cols = if bar.width() >= 840.0 { 6 } else { 3 };
        let has_figure = self.tabs.list().iter().any(|it| matches!(it.t.as_str(), "figure" | "holo"));
        let width = (bar.width() - if has_figure { 50.0 } else { 0.0 }).max(0.0) / cols as f32;
        for (i, tile) in tiles.iter().enumerate() {
            let at = bar.min + vec2((i % cols) as f32 * width, (i / cols) as f32 * 60.0);
            tile.show(ui, Rect::from_min_size(at, vec2(width - 3.0, 56.0)), &env.tints, i);
        }
        env.canvas.min.y += (6 / cols) as f32 * 60.0;
        if !has_figure {
            return;
        }
        let rect = Rect::from_min_size(pos2(bar.right() - 48.0, bar.top()), vec2(46.0, 56.0));
        let name =
            if self.focus_view { "Вернуть приборы" } else { "Увеличить голограмму" };
        let response =
            paint::area(ui, ui.scope_id().with("foot-focus"), rect, &tr(name), &env.tints).on_hover_text(tr(name));
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, if response.hovered() { env.tints.sel } else { env.tints.field });
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            if self.focus_view { "−" } else { "+" },
            semi(26.0),
            env.tints.acc,
        );
        let repeat = ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { key: egui::Key::Space | egui::Key::Enter, pressed: true, repeat: true, .. }
                )
            })
        });
        if response.clicked() && !(super::focused_click(ui) && repeat) {
            self.focus_view = !self.focus_view;
            self.quiet = env.now + 250.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use versekit_core::language::{Choice, set_thread_language};
    use versekit_core::outfit::Outfit;
    use versekit_core::telemetry::{State, biometrics::Body, wire::Writer};

    #[test]
    fn oxygen_needs_continuous_actor_frames_and_forgets_a_lost_signal() {
        let mut history = Oxygen::default();
        let start = Instant::now();
        let at = |s| Some(start + Duration::from_secs(s));
        for n in 0..10 {
            assert_eq!(history.change(at(n), 85.0 - n as f64), None);
        }
        assert_eq!(history.change(at(10), 75.0), Some((-10.0, 10)));
        assert_eq!(history.change(at(11), 90.0), Some((6.0, 10)));
        assert_eq!(history.change(at(15), 50.0), None);
        assert_eq!(history.change(at(16), f64::NAN), None);
        assert_eq!(history.change(None, 80.0), None);
        assert!(history.0.is_empty());
    }

    #[test]
    fn foot_pictures() {
        if std::env::var_os("VERSEKIT_PICTURES").is_none() {
            return;
        }
        use crate::desk::solid;
        use crate::test_picture::{dark_and_light, frame, keep};
        let _guard = crate::language_lock();
        let [dark, light] = dark_and_light();
        for (w, h, scale, scheme, lang, focus, zones) in [
            (1920, 1080, 1.0, dark, Choice::Ru, false, 2),
            (1024, 768, 1.0, light, Choice::Ru, false, 2),
            (500, 700, 1.0, dark, Choice::Ru, false, 2),
            (500, 700, 1.0, light, Choice::Ru, false, 8),
            (839, 700, 1.0, dark, Choice::De, true, 2),
            (840, 700, 1.0, dark, Choice::De, false, 2),
            (2560, 1080, 1.0, dark, Choice::En, false, 2),
            (880, 380, 1.0, dark, Choice::Ru, false, 1),
            (880, 380, 1.0, dark, Choice::Ru, false, 2),
            (880, 380, 1.0, dark, Choice::Ru, false, 3),
            (880, 380, 1.0, dark, Choice::Ru, false, 4),
            (880, 380, 1.0, dark, Choice::Ru, false, 5),
            (880, 380, 1.0, dark, Choice::Ru, false, 8),
        ] {
            set_thread_language(lang);
            let ctx = egui::Context::default();
            crate::install(&ctx);
            crate::apply(&ctx, scheme);
            solid::forget();
            solid::remember(None);
            crate::desk::paint::forget_symbols();
            let mut desk = Desk::new(None, false);
            let tab = desk.tabs.saved.tabs.iter().position(|tab| tab.kind == "foot").unwrap();
            desk.pose_idle(tab);
            desk.focus_view = focus;
            let mut body = Body::default();
            let parts = [
                Part::Neck,
                Part::LeftLeg,
                Part::RightArm,
                Part::Chest,
                Part::LeftArm,
                Part::Belly,
                Part::RightLeg,
                Part::Head,
            ];
            for (index, part) in parts.into_iter().take(zones).enumerate() {
                body.hurt(part, (index + 1).min(3) as u8, Some(0.28));
            }
            let vitals = Writer::new()
                .message(1, Writer::new().float(1, 28.0))
                .message(2, Writer::new().float(1, 12.0).float(2, 100.0))
                .message(3, Writer::new().float(1, 78.0).float(2, 100.0))
                .message(4, Writer::new().float(1, 42.0).float(2, 100.0))
                .message(5, Writer::new().float(1, 37.6))
                .float(7, 163.0);
            let actor = Writer::new().message(1, vitals).message(3, Writer::new().flag(3, false));
            let packet = Writer::new().message(6, actor).finish();
            let outfit = Outfit::default();
            let start = Instant::now();
            for s in 1..=11 {
                desk.oxygen.change(Some(start - Duration::from_secs(12 - s)), 18.0);
            }
            let image = frame(&ctx, scheme, vec2(w as f32, h as f32), scale, |ui| {
                let mut state = State::default();
                state.take(&packet, Instant::now());
                let feed =
                    Feed { live: Some((&state, &body)), off: false, outfit: &outfit, paths: None, scheme: scheme.id };
                assert!(desk.show(ui, &feed, &mut |_, _, _, _| {}).is_none());
                // Let the CPU model loader and rasterizer finish between frames.
                std::thread::sleep(Duration::from_millis(300));
            });
            if w == 880 {
                let card = desk.drawn.values().find(|drawn| drawn.it.t == "injuries").expect("injury card");
                for part in parts.into_iter().take(zones) {
                    let name = match part {
                        Part::LeftLeg => "Левая нога".to_string(),
                        Part::RightLeg => "Правая нога".to_string(),
                        Part::LeftArm => "Левая рука".to_string(),
                        Part::RightArm => "Правая рука".to_string(),
                        _ => t(part.text_key()).to_string(),
                    };
                    assert!(card.back.contains(&name), "{zones} zones: missing {name}");
                }
            }
            let suffix = if w == 880 {
                format!("-{zones}")
            } else if zones == 8 {
                "-all".into()
            } else {
                String::new()
            };
            assert!(keep(&image, &format!("foot-{w}{suffix}.png")).is_some());
            solid::forget();
        }
    }
}
