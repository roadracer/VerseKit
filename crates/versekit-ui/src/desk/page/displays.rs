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

//! Display pages reuse the desk renderer and its exact action hit regions.
//! Only page choices are saved. The editor always works on the player's original grid.
use super::*;

const PAGES: [&str; 9] = ["status", "energy", "flight", "guns", "shields", "landing", "scan", "party", "game"];
const CONFIG: [&str; 3] = ["flight", "weapons", "hud"];

fn title(page: &str) -> String {
    match page {
        "status" => t("tm_k_spielzustand"),
        "energy" => t("tm_g_energie"),
        "guns" => t("tm_k_warn_wpn"),
        "shields" => t("tm_g_schilde"),
        "landing" => tr(sit_name("landing")).into_owned(),
        "scan" => t("s_bpscan_reiter"),
        "party" => t("hk_party_sim"),
        "game" => tr("Игровые MFD").into_owned(),
        _ => t("tm_w_umbau"),
    }
}

fn selected(slot: usize, saved: Option<&String>) -> &'static str {
    PAGES.into_iter().chain(CONFIG).find(|key| Some(*key) == saved.map(String::as_str)).unwrap_or(PAGES[slot])
}

fn button(ui: &Ui, env: &Env, slot: usize, key: &str, rect: Rect, label: &str, active: bool) -> bool {
    let c = &env.tints;
    let response = paint::area(ui, ui.scope_id().with(("display", slot, key)), rect, label, c);
    let fill = if active {
        c.sel
    } else if response.hovered() {
        c.hov
    } else {
        c.field
    };
    paint::frame(ui.painter(), rect, 3.0, fill, Stroke::new(1.0, if active { c.acc } else { c.line2 }));
    let painter = ui.painter_at(rect);
    let mut size = if key == "page" { 17.0 } else { 14.0 };
    while size > 10.0 && wide(&painter, label, semi(size)) > rect.width() - 6.0 {
        size -= 1.0;
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, label, semi(size), if active { c.text } else { c.acc });
    focus_visible(ui, &response) && response.clicked()
}

fn rows(items: &mut Vec<Item>, slot: usize, body: Rect, groups: &[(f32, &[&str])]) {
    let unit = body.height() / groups.iter().map(|g| g.0).sum::<f32>();
    let mut y = body.top();
    for &(weight, keys) in groups {
        let w = body.width() / keys.len() as f32;
        for (i, key) in keys.iter().enumerate() {
            items.push(Item {
                id: format!("display-{slot}-{key}"),
                t: (*key).into(),
                x: (body.left() + w * i as f32).into(),
                y: y.into(),
                w: w.into(),
                h: (unit * weight).into(),
                more: Default::default(),
            });
        }
        y += unit * weight;
    }
}

fn content(page: &str) -> &'static [(f32, &'static [&'static str])] {
    match page {
        "status" => &[(1., &["hull", "shields"]), (6., &["holo"]), (1., &["hydrogen", "quantum"]), (1., &["systems"])],
        "energy" => &[(3., &["pwr"]), (1., &["eW"]), (1., &["eS"]), (1., &["eT"]), (1., &["power", "ready"])],
        "flight" => &[(8., &["setFly"]), (1., &["modeFly", "modeQt"])],
        "weapons" => &[(6., &["setGun"]), (1., &["modeGuns"])],
        "hud" => &[(1., &["setView"])],
        "guns" => &[
            (1., &["wpset"]),
            (1., &["weapons"]),
            (1., &["modeGuns", "gimbal"]),
            (2., &["eW"]),
            (1., &["decoys", "noise"]),
        ],
        "shields" => {
            &[(1., &["shields"]), (3., &["sides"]), (1., &["sdF", "sdB"]), (1., &["sdL", "sdR"]), (1., &["sdZ"])]
        }
        "landing" => &[
            (1., &["radarAlt", "vspeed"]),
            (4., &["holo"]),
            (1., &["gear", "vtol"]),
            (1., &["doors", "locks"]),
            (1., &["docking", "atc"]),
        ],
        "scan" => &[
            (1., &["mode"]),
            (1., &["modeScan", "radarPing"]),
            (1., &["modeMine", "modeSalv"]),
            (1., &["modeFuel", "hail"]),
        ],
        "party" => &[(1., &["partyRoster"])],
        _ => &[
            (1., &["mfd0", "mfd1"]),
            (1., &["mfd12", "mfd13"]),
            (1., &["mfd2", "mfd3"]),
            (1., &["mfd4", "mfd5"]),
            (1., &["mfd6", "mfd7"]),
            (1., &["mfd8", "mfd9"]),
            (1., &["mfd10", "mfd11"]),
        ],
    }
}

impl Desk {
    pub(super) fn displays(
        &mut self,
        ui: &mut Ui,
        env: &mut Env,
        fast: Option<bool>,
        party: &mut crate::desk::PartyPanel<'_>,
    ) {
        let area = env.canvas;
        let toggle = Rect::from_min_size(area.right_bottom() - vec2(88., 34.), vec2(86., 32.));
        let label = if self.full_panel { "MFD".into() } else { t("s_wn_f_alle") };
        if button(ui, env, 4, "toggle", toggle, &label, false) {
            self.full_panel = !self.full_panel;
            self.quiet = env.now + 250.;
        }
        env.canvas.max.y -= 38.;
        if self.full_panel {
            let items = self.layout_items(env);
            self.canvas(ui, env, fast, party, items);
            return;
        }
        let cols = if area.width() >= 1060. {
            4
        } else if area.width() >= 540. {
            2
        } else {
            1
        };
        let viewport = env.canvas;
        let mut scroll = ui.new_child(UiBuilder::new().id_salt("mfd-grid").max_rect(viewport));
        scroll.set_clip_rect(viewport.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut scroll, |ui| {
            let h = if cols == 4 { viewport.height() } else { (viewport.height() / 2.).max(440.) };
            let w = ui.available_width() / cols as f32;
            let (grid, _) = ui.allocate_exact_size(vec2(w * cols as f32, h * (4 / cols) as f32), Sense::hover());
            env.canvas = grid;
            env.cell = (1., 1.);
            let mut items = Vec::new();
            let mut frames = Vec::new();
            for slot in 0..4 {
                let frame = Rect::from_min_size(pos2((slot % cols) as f32 * w, (slot / cols) as f32 * h), vec2(w, h))
                    .shrink(3.);
                let mut body = frame.shrink(5.);
                body.max.y -= 43.;
                let page = selected(slot, self.tabs.saved.displays.get(&slot));
                if CONFIG.contains(&page) {
                    body.min.y += 36.;
                }
                rows(&mut items, slot, body, content(page));
                frames.push((frame.translate(grid.min.to_vec2()), page));
            }
            env.mfd = true;
            self.canvas(ui, env, fast, party, items);
            env.mfd = false;
            for (slot, (frame, page)) in frames.into_iter().enumerate() {
                ui.painter().rect_stroke(frame, 6., Stroke::new(1., env.tints.line2), StrokeKind::Inside);
                let inner = frame.shrink(6.);
                let mut next = page;
                if CONFIG.contains(&page) {
                    let width = inner.width() / 3.;
                    for (i, label) in [t("tm_g_flug"), t("tm_g_waffen"), "HUD".into()].iter().enumerate() {
                        let tab = Rect::from_min_size(inner.min + vec2(width * i as f32, 0.), vec2(width - 2., 32.));
                        if button(ui, env, slot, CONFIG[i], tab, label, page == CONFIG[i]) {
                            next = CONFIG[i];
                        }
                    }
                }
                let bar = Rect::from_min_size(inner.left_bottom() - vec2(0., 38.), vec2(inner.width(), 38.));
                let at = PAGES.iter().position(|key| *key == page).unwrap_or(2);
                for (key, label, x, delta) in
                    [("prev", "‹", bar.left(), PAGES.len() - 1), ("next", "›", bar.right() - 38., 1)]
                {
                    if button(ui, env, slot, key, Rect::from_min_size(pos2(x, bar.top()), vec2(38., 38.)), label, false)
                    {
                        next = PAGES[(at + delta) % PAGES.len()];
                    }
                }
                if button(ui, env, slot, "page", bar.shrink2(vec2(42., 0.)), &title(page), true) {
                    next = PAGES[(at + 1) % PAGES.len()];
                }
                if next != page {
                    self.tabs.saved.displays.insert(slot, next.into());
                    self.hold = None;
                    self.quiet = env.now + 250.;
                    ui.ctx().request_repaint();
                }
            }
        });
        env.canvas = viewport;
        let line = Rect::from_min_max(pos2(area.left(), toggle.top()), pos2(toggle.left() - 6., toggle.bottom()));
        ui.painter().rect_filled(line, 3., env.tints.hov);
        let s = self.readings();
        let sit = if self.on() && s.link { tr(sit_name(&self.tabs.sit)).into_owned() } else { "—".into() };
        ui.painter_at(line).text(
            line.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            sit,
            semi(14.),
            env.tints.acc,
        );
        for (i, key) in ["fps", "ping"].iter().enumerate() {
            let value = s.n(key);
            let text = if self.on() && s.link && value.is_finite() { format!("{value:.0}") } else { "—".into() };
            ui.painter_at(line).text(
                line.right_center() - vec2(12. + i as f32 * 110., 0.),
                Align2::RIGHT_CENTER,
                format!("{}  {text}", key.to_uppercase()),
                medium(14.),
                env.tints.text,
            );
        }
    }
}
