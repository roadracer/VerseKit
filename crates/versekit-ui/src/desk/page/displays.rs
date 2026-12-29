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
//! Edit the same projection in place, keeping custom grids separate.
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

fn activated(ui: &Ui, response: &Response) -> bool {
    focus_visible(ui, response)
        && response.clicked()
        && (focused_click(ui)
            || response
                .interact_pointer_pos()
                .is_some_and(|at| response.rect.contains(at) && ui.clip_rect().contains(at)))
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
    if key == "page" {
        ui.painter().rect_filled(rect, 3., if response.hovered() { c.sel } else { c.hov });
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3., rect.height())), 0., c.acc);
    } else if key == "toggle" {
        paint::frame(ui.painter(), rect, 3., fill, Stroke::new(1., c.line2));
    } else {
        keycap(ui.painter(), rect, fill, if active { c.acc } else { c.line2 });
    }
    let painter = ui.painter_at(rect);
    let mut rect = rect;
    if key == "page" {
        let tip = rect.right_center() - vec2(10., 0.);
        painter.add(egui::Shape::convex_polygon(
            vec![tip + vec2(-4., -2.), tip + vec2(4., -2.), tip + vec2(0., 3.)],
            c.text,
            Stroke::NONE,
        ));
        rect.max.x -= 18.;
    }
    if key == "page" && rect.width() >= 230. {
        painter.text(
            rect.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            format!("{:02}", slot + 1),
            semi(16.),
            c.acc,
        );
        let text = paint::line(&painter, &label.to_uppercase(), semi(19.), c.text, rect.width() - 52.);
        painter.galley(rect.left_center() + vec2(48., -text.size().y / 2.), text, c.text);
        return activated(ui, &response);
    }
    let mut size = 16.0;
    while size > 14.0 && wide(&painter, label, semi(size)) > rect.width() - 6.0 {
        size -= 1.0;
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, label, semi(size), if active { c.text } else { c.acc });
    activated(ui, &response)
}

/// Group the stock controls without changing the saved grid or the command path.
/// A group occupies a share of the height, but command rows stay compact on tall displays.
fn grouped(
    scale: f32,
    items: &mut Vec<Item>,
    headings: &mut Vec<(Rect, &'static str)>,
    slot: usize,
    body: Rect,
    page: &str,
) -> bool {
    if body.width() < 410. || body.height() < 690. {
        return false;
    }
    let body = body.shrink2(vec2(10., 4.));
    let row = (42. / scale).clamp(29., 42.);
    let mut group = |from: f32, to: f32, title: &'static str, rows: &[&[&str]], cap: f32| {
        let y = body.top() + from * body.height();
        let bottom = body.top() + to * body.height();
        let header = if title.is_empty() { 0. } else { 32. };
        if header > 0. {
            headings.push((Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), header)), title));
        }
        let step = ((bottom - y - header) / rows.len() as f32).min(if cap <= 46. { row } else { cap });
        for (row, keys) in rows.iter().enumerate() {
            let width = body.width() / keys.len() as f32;
            for (col, &key) in keys.iter().enumerate() {
                let channel = matches!(key, "eW" | "eS" | "eT");
                items.push(Item {
                    id: format!("display-{slot}-{key}{}", if channel { "-channel" } else { "" }),
                    t: key.into(),
                    x: (body.left() + col as f32 * width).into(),
                    y: (y + header + row as f32 * step).into(),
                    w: width.into(),
                    h: step.into(),
                    more: Default::default(),
                });
            }
        }
    };
    match page {
        "status" => {
            group(0., 0.10, "", &[&["hull", "shields"]], 88.);
            group(0.10, 0.74, "", &[&["holo"]], f32::INFINITY);
            group(0.74, 0.84, "", &[&["hydrogen", "quantum"]], 88.);
            group(0.84, 1., "Управление", &[&["gear", "vtol"], &["doors", "lights"]], 46.);
        }
        "energy" => {
            group(0., 0.30, "", &[&["pwr"]], 240.);
            group(0.30, 0.86, "Энергия", &[&["eW"], &["eS"], &["eT"]], 195.);
            group(0.86, 1., "Питание", &[&["power", "eReset", "ready"]], 60.);
        }
        "flight" => {
            group(0., 0.30, "Управление", &[&["decoupled"], &["gravity"], &["gsafe"], &["esp"]], 42.);
            group(0.30, 0.56, "Скорость", &[&["limiter"], &["prox"], &["cruise"]], 44.);
            group(0.56, 0.86, "Стабилизация", &[&["stab"], &["wind"], &["aero"], &["core"]], 42.);
            group(0.86, 1., "Режимы", &[&["modeFly", "modeQt"]], 56.);
        }
        "guns" => {
            group(0., 0.05, "", &[&["wpset"]], 42.);
            group(0.05, 0.20, "", &[&["weapons"]], 180.);
            group(0.20, 0.27, "", &[&["modeGuns"]], 56.);
            group(0.27, 0.61, "Настройки орудий", &[&["gimbal"], &["stagger"], &["onepip"], &["lines"], &["lag"]], 42.);
            group(0.61, 0.85, "Энергия", &[&["eW"]], 184.);
            group(0.85, 1., "Противодействие", &[&["decoys", "noise"]], 106.);
        }
        _ => return false,
    }
    true
}

fn rows(items: &mut Vec<Item>, slot: usize, body: Rect, page: &str) {
    let groups = content(page);
    let unit = body.height() / groups.iter().map(|g| g.0).sum::<f32>();
    let mut y = body.top();
    for &(weight, keys) in groups {
        let w = body.width() / keys.len() as f32;
        for (i, key) in keys.iter().enumerate() {
            items.push(Item {
                id: if page == "energy" && matches!(*key, "eW" | "eS" | "eT") {
                    format!("display-{slot}-{key}-channel")
                } else {
                    format!("display-{slot}-{key}")
                },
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

const TWO_SWITCH_COLUMNS: f32 = 336.;

fn switch_columns(area: Rect, count: usize) -> usize {
    if area.width() >= TWO_SWITCH_COLUMNS && area.height() < count as f32 * 48. { 2 } else { 1 }
}

fn content(page: &str) -> &'static [(f32, &'static [&'static str])] {
    match page {
        "status" => &[(1., &["hull", "shields"]), (6., &["holo"]), (1., &["hydrogen", "quantum"]), (1., &["systems"])],
        "energy" => {
            &[(3.4, &["pwr"]), (2., &["eW"]), (2., &["eS"]), (2., &["eT"]), (1.4, &["power", "eReset", "ready"])]
        }
        "flight" => &[(8., &["setFly"]), (1., &["modeFly", "modeQt"])],
        "weapons" => &[(6., &["setGun"]), (1., &["modeGuns"])],
        "hud" => &[(2., &["pwr"]), (1., &["hull", "shields"]), (3., &["setView"])],
        "guns" => &[
            (0.65, &["wpset"]),
            (2.35, &["weapons"]),
            (1., &["modeGuns", "gimbal"]),
            (1., &["stagger", "onepip"]),
            (1., &["lines", "lag"]),
            (1., &["eW"]),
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
            (1., &["qtState", "qtTarget"]),
            (1., &["hydrogen", "quantum"]),
            (1., &["spool", "calib"]),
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
    pub(in crate::desk) fn mfd_editor(&self) -> bool {
        self.tabs.edit && self.tabs.tab().kind == "panel" && !self.full_panel
    }

    pub(super) fn custom_panel(&self) -> bool {
        let tab = self.tabs.tab();
        let preset = &super::super::state::data().presets["panel"];
        let same = |a: &[Item], b: &[Item]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| a.t == b.t && (a.x, a.y, a.w, a.h) == (b.x, b.y, b.w, b.h) && a.more == b.more)
        };
        (tab.cols, tab.rows) != (50., 27.)
            || !same(&tab.items, &preset.items)
            || tab.sit.len() != preset.sit.len()
            || tab.sit.iter().any(|(key, items)| !preset.sit.get(key).is_some_and(|p| same(items, p)))
    }

    fn swap_display(&mut self, a: usize, b: usize) {
        self.tabs.note();
        let saved = &mut self.tabs.saved;
        let left = saved.displays.remove(&a).unwrap_or_else(|| PAGES[a].into());
        let right = saved.displays.insert(b, left).unwrap_or_else(|| PAGES[b].into());
        saved.displays.insert(a, right);
        let hidden = saved.hidden_instruments.remove(&a);
        if let Some(other) = saved.hidden_instruments.remove(&b) {
            saved.hidden_instruments.insert(a, other);
        }
        if let Some(hidden) = hidden {
            saved.hidden_instruments.insert(b, hidden);
        }
        self.display_menu = None;
    }

    pub(super) fn display_toggle(&mut self, ui: &Ui, env: &Env, right: f32, middle: f32) -> f32 {
        let label = if self.full_panel { "MFD".into() } else { tr("Моя сетка").into_owned() };
        let w = (wide(ui.painter(), &label, semi(14.)) + 26.).max(60.);
        let toggle = Rect::from_min_size(pos2(right - w, middle - 15.), vec2(w, 30.));
        if button(ui, env, 4, "toggle", toggle, &label, false) {
            self.reactor = None;
            self.display_menu = None;
            self.full_panel = !self.full_panel;
            self.quiet = env.now + 250.;
            self.hold = None;
            ui.ctx().request_repaint();
        }
        toggle.left() - 8.
    }

    pub(super) fn displays(
        &mut self,
        ui: &mut Ui,
        env: &mut Env,
        fast: Option<bool>,
        party: &mut crate::desk::PartyPanel<'_>,
    ) {
        let area = env.canvas;
        // Cancel before any spot can complete a hold, even on the threshold frame.
        if ui.input(|i| {
            i.smooth_scroll_delta() != egui::Vec2::ZERO
                || i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))
        }) {
            self.hold = None;
        }
        if ui.input(|i| i.key_pressed(Key::Escape) || !i.focused) {
            self.hold = None;
            self.reactor = None;
            self.display_menu = None;
        }
        if !self.readings().link {
            self.reactor = None;
        }
        if self.full_panel {
            let items = self.layout_items(env);
            self.canvas(ui, env, fast, party, items);
            return;
        }
        let edit = self.tabs.edit;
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
            let h = if cols == 4 { viewport.height().max(440.) } else { (viewport.height() / 2.).max(440.) };
            let w = ui.available_width() / cols as f32;
            let h = if w - 16. < TWO_SWITCH_COLUMNS
                && (0..4).any(|slot| CONFIG.contains(&selected(slot, self.tabs.saved.displays.get(&slot))))
            {
                h.max(95. + 48. * def("setFly").acts.len() as f32 * 9. / 8.)
            } else {
                h
            };
            let (grid, _) = ui.allocate_exact_size(vec2(w * cols as f32, h * (4 / cols) as f32), Sense::hover());
            env.canvas = grid;
            env.cell = (1., 1.);
            let mut items = Vec::new();
            let mut frames = Vec::new();
            let mut targets = Vec::new();
            let mut headings = Vec::new();
            for slot in 0..4 {
                let frame = Rect::from_min_size(pos2((slot % cols) as f32 * w, (slot / cols) as f32 * h), vec2(w, h))
                    .shrink(3.);
                let mut body = frame.shrink(5.);
                body.min.y += 45.;
                let page = selected(slot, self.tabs.saved.displays.get(&slot));
                if CONFIG.contains(&page) {
                    body.min.y += 36.;
                }
                let start = items.len();
                if self.display_menu != Some(slot) && !grouped(env.scale, &mut items, &mut headings, slot, body, page) {
                    rows(&mut items, slot, body, page);
                }
                let hidden = self.tabs.saved.hidden_instruments.get(&slot);
                let mut index = start;
                while index < items.len() {
                    let it = &items[index];
                    let key = format!("{page}/{}", it.t);
                    let off = hidden.is_some_and(|set| set.contains(&key));
                    if edit {
                        targets.push((slot, key, env.place(Room::of(it)), it.def().name.clone(), off));
                    }
                    if off {
                        items.remove(index);
                    } else {
                        index += 1;
                    }
                }
                frames.push((frame.translate(grid.min.to_vec2()), page));
            }
            env.mfd = true;
            self.canvas(ui, env, fast, party, items);
            env.mfd = false;
            for (slot, key, rect, name, off) in targets {
                let r = rect.shrink(2.);
                let verb = tr(if off { "Показать" } else { "Скрыть" });
                let label = format!("{verb} {}", tr(&name));
                let response = ui
                    .interact(r, ui.scope_id().with(("instrument", slot, &key)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                if off {
                    ui.painter().rect_filled(r, 3., env.tints.field);
                    caption(ui, r, &format!("+ {}", tr(&name)), env.tints.mute, 16.);
                }
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_stroke(r, 3., Stroke::new(2., env.tints.acc), StrokeKind::Inside);
                }
                if activated(ui, &response) {
                    self.tabs.note();
                    let hidden = self.tabs.saved.hidden_instruments.entry(slot).or_default();
                    if off {
                        hidden.remove(&key);
                    } else {
                        hidden.insert(key);
                    }
                    ui.ctx().request_repaint();
                }
                response.on_hover_text(label);
            }
            for (r, title) in headings {
                let r = r.translate(grid.min.to_vec2()).shrink2(vec2(5., 0.));
                let p = ui.painter_at(r);
                let label = tr(title).to_uppercase();
                let text = p.text(r.left_center(), Align2::LEFT_CENTER, label, semi(14.), env.tints.mute);
                p.hline(text.right() + 14. ..=r.right(), r.center().y, Stroke::new(1., env.tints.line2));
            }
            for (slot, (frame, page)) in frames.into_iter().enumerate() {
                ui.painter().rect_stroke(frame, 6., Stroke::new(1., env.tints.line2), StrokeKind::Inside);
                let mut inner = frame.shrink(6.);
                let bar = Rect::from_min_size(inner.min, vec2(inner.width(), 40.));
                inner.min.y += 44.;
                let mut next = page;
                if self.display_menu == Some(slot) {
                    let step = inner.height() / PAGES.len() as f32;
                    for (i, key) in PAGES.iter().enumerate() {
                        let row =
                            Rect::from_min_size(inner.min + vec2(0., step * i as f32), vec2(inner.width(), step - 3.));
                        if button(ui, env, slot, &format!("menu-{key}"), row, &title(key), page == *key) {
                            next = key;
                            self.display_menu = None;
                            self.quiet = env.now + 250.;
                        }
                    }
                } else if CONFIG.contains(&page) {
                    let width = inner.width() / 3.;
                    for (i, label) in [t("tm_g_flug"), t("tm_g_waffen"), "HUD".into()].iter().enumerate() {
                        let tab = Rect::from_min_size(inner.min + vec2(width * i as f32, 0.), vec2(width - 2., 32.));
                        if button(ui, env, slot, CONFIG[i], tab, label, page == CONFIG[i]) {
                            next = CONFIG[i];
                        }
                    }
                }
                let at = PAGES.iter().position(|key| *key == page).unwrap_or(2);
                for (key, label, x, delta) in
                    [("prev", "‹", bar.right() - 84., PAGES.len() - 1), ("next", "›", bar.right() - 41., 1)]
                {
                    let label = if edit { if key == "prev" { "←" } else { "→" } } else { label };
                    if button(ui, env, slot, key, Rect::from_min_size(pos2(x, bar.top()), vec2(41., 40.)), label, false)
                    {
                        if edit {
                            self.swap_display(slot, (slot + if key == "prev" { 3 } else { 1 }) % 4);
                            ui.ctx().request_repaint();
                        } else {
                            next = PAGES[(at + delta) % PAGES.len()];
                        }
                    }
                }
                let heading = Rect::from_min_max(bar.min, bar.max - vec2(88., 0.));
                if button(ui, env, slot, "page", heading, &title(page), true) {
                    self.display_menu = (self.display_menu != Some(slot)).then_some(slot);
                    self.reactor = None;
                    self.hold = None;
                    ui.ctx().request_repaint();
                }
                if next != page {
                    self.display_menu = None;
                    self.reactor = None;
                    if edit {
                        self.tabs.note();
                    }
                    self.tabs.saved.displays.insert(slot, next.into());
                    self.hold = None;
                    self.quiet = env.now + 250.;
                    ui.ctx().request_repaint();
                }
            }
        });
        env.canvas = viewport;
    }
}
pub(super) fn native(it: &Item) -> bool {
    matches!(it.def().kind.as_str(), "button" | "strip" | "switches")
        || matches!(it.t.as_str(), "hull" | "shields" | "hydrogen" | "quantum" | "weapons" | "wpset" | "pwr")
}

/// Reserve space under the reading for a segmented gauge. Unknown readings have no scale.
fn gauge(p: &Painter, mut r: Rect, share: f32, tone: Color32, empty: Color32) -> Rect {
    if !share.is_finite() || r.width() < 24. || r.height() < 16. {
        return r;
    }
    let h = (r.height() * 0.19).clamp(3., 11.);
    let pad = (h * 0.7).min(r.width() * 0.06);
    let bottom = r.bottom() - h * 0.4;
    let slope = h * 0.25;
    let width = r.width() - 2. * pad;
    let count = (width / 9.5).round().clamp(3., 72.) as usize;
    let pitch = width / count as f32;
    let filled = share.clamp(0., 1.) * count as f32;
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices((count + 1) * 4);
    mesh.reserve_triangles((count + 1) * 2);
    for i in 0..count {
        let x = r.left() + pad + pitch * i as f32;
        let w = (pitch * 0.7).min(pitch - slope);
        let split = w * (filled - i as f32).clamp(0., 1.);
        for (a, b, color) in [(0., split, tone), (split, w, empty)] {
            if b <= a {
                continue;
            }
            let k = mesh.vertices.len() as u32;
            for dx in [a, b] {
                mesh.colored_vertex(pos2(x + dx, bottom), color);
                mesh.colored_vertex(pos2(x + dx + slope, bottom - h), color);
            }
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 2, k + 1, k + 3);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    r.max.y = bottom - h;
    r
}

fn caption(ui: &Ui, rect: Rect, label: &str, color: Color32, max: f32) {
    let p = ui.painter_at(rect);
    let px = max.min(rect.height().floor()).clamp(14., 22.);
    let room = (rect.width() - 4.).max(1.);
    let size = if wide(&p, label, semi(px)) <= room { px } else { 14. };
    let line = paint::line(&p, label, semi(size), color, room);
    p.galley(rect.center() - line.size() * 0.5, line, color);
}

impl Desk {
    pub(super) fn instrument(&mut self, ui: &mut Ui, env: &Env, it: &Item, seen: &mut HashSet<Id>) {
        let area = env.place(Room::of(it));
        let c = &env.tints;
        let d = it.def();
        if matches!(it.t.as_str(), "pwr" | "weapons" | "wpset") {
            self.with_cx(&ui.ctx().clone(), env, false, |cx| readout(ui, c, area.shrink(4.), cx, it));
            return;
        }
        if d.kind == "num" {
            let r = area.shrink(4.);
            let (v, value, level) = self.with_cx(ui.ctx(), env, false, |cx| {
                let v = cx.value(&it.t);
                if !cx.on || !cx.s.link || !cx.s.in_ship() || !v.is_finite() {
                    (f32::NAN, "—".into(), "")
                } else if it.t == "shields" && !super::super::state::shields_up(cx.s) {
                    (f32::NAN, tr(super::super::state::shield_status(cx.s)).into_owned(), "")
                } else {
                    (v as f32, format!("{v:.0}%"), cx.level(&it.t, v))
                }
            });
            let color = match level {
                "bad" => c.bad,
                "warn" => c.warn,
                _ => c.acc,
            };
            ui.painter().rect_filled(r, 4., c.field);
            let label = if v.is_finite() {
                let share = ui.ctx().animate_value_with_time(
                    ui.scope_id().with(&it.id),
                    (v / 100.).clamp(0., 1.),
                    if env.calm { 0. } else { 0.18 },
                );
                gauge(ui.painter(), r, share, color, c.line2)
            } else {
                r
            };
            let ink = if level.is_empty() { c.text } else { color };
            let name = tr(&d.name);
            let text = format!("{name}  {value}");
            if wide(ui.painter(), &text, semi(16.)) <= label.width() - 4. {
                caption(ui, label, &text, ink, 16.);
            } else if label.height() >= 32. {
                let mut top = label;
                top.max.y = label.center().y;
                let mut bottom = label;
                bottom.min.y = top.bottom();
                caption(ui, top, &name, c.mute, 14.);
                caption(ui, bottom, &value, ink, 16.);
            } else {
                let mut amount = label;
                amount.min.x = (label.right() - wide(ui.painter(), &value, semi(14.)) - 6.).max(label.left());
                let mut title = label;
                title.max.x = amount.left();
                caption(ui, title, &name, c.mute, 14.);
                caption(ui, amount, &value, ink, 14.);
            }
            return;
        }
        let mut area = area;
        if it.id.ends_with("-channel") && area.height() >= 67. {
            let mut line = area.shrink(3.);
            line.max.y = area.top() + (area.height() - 48.).min(area.height() * 0.49);
            self.with_cx(ui.ctx(), env, false, |cx| channel(ui, c, line, cx, &it.t));
            area.min.y = line.bottom();
        }
        let hits = hits_of(it, area.width().into(), area.height().into());
        for (i, hit) in hits.iter().enumerate() {
            let r = if matches!(it.t.as_str(), "eW" | "eS" | "eT") && (214.0..285.).contains(&area.width()) {
                let w = area.width();
                let first = (w - 166.).max(0.);
                let (x, width) = [(0., first), (first, 48.), (first + 48., 48.), (first + 96., 70.)][i];
                Rect::from_min_size(area.min + vec2(x, 0.), vec2(width, area.height()))
            } else if d.kind == "switches" {
                let cols = switch_columns(area, hits.len());
                let rows = hits.len().div_ceil(cols);
                let step = (area.height() / rows as f32).min(44.);
                let width = area.width() / cols as f32;
                Rect::from_min_size(
                    area.min + vec2(width * (i / rows) as f32, step * (i % rows) as f32),
                    vec2(width, step),
                )
            } else {
                Rect::from_min_size(area.min + vec2(hit.x as f32, hit.y as f32), vec2(hit.w as f32, hit.h as f32))
            }
            .shrink(2.);
            let max_h = (56. / env.scale).clamp(38., 52.);
            let r = Rect::from_center_size(r.center(), vec2(r.width(), r.height().min(max_h)));
            let id = ui.scope_id().with((&it.id, &hit.act));
            seen.insert(id);
            let spot = Spot {
                flight: false,
                id,
                around: r.center(),
                corner: r.min,
                shape: shape_points("rect", r.width().into(), r.height().into()),
                degrees: 0,
            };
            self.spot(ui, env, &spot, &hit.act, "", false);
        }
    }

    pub(super) fn face(&self, ui: &Ui, env: &Env, response: &Response, act: &str, hold: bool) -> Option<String> {
        let r = response.rect;
        let d = def(act);
        let q = self.with_cx(ui.ctx(), env, false, |cx| cx.look(act));
        let c = &env.tints;
        let armed = self.reactor.filter(|(id, end)| *id == response.id && *end > env.now && !q.off);
        let active = q.on == Some(true);
        let accent = if q.bad {
            c.bad
        } else if armed.is_some() || q.wait || q.moving {
            c.warn
        } else if q.off {
            c.mute
        } else {
            c.acc
        };
        let switch = d.state && !act.starts_with("mode");
        let bg = if q.off {
            c.bg
        } else if response.is_pointer_button_down_on() {
            c.sel2
        } else if response.hovered() {
            c.hov
        } else if active && !switch {
            c.sel
        } else {
            c.field
        };
        let border = if active || q.wait || armed.is_some() { accent } else { c.line2 };
        if switch && !q.wait && armed.is_none() {
            ui.painter().rect_filled(r, 0., bg);
            ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1., c.line2));
        } else {
            keycap(ui.painter(), r, bg, border);
        }
        let mut label = r.shrink(3.);
        if q.off {
            ui.painter()
                .line_segment([r.left_top() + vec2(4., 4.), r.left_bottom() + vec2(4., -4.)], Stroke::new(2., c.mute));
        }
        let mut note = String::new();
        if let Some((_, end)) = armed {
            let alpha = if env.calm { 0.2 } else { 0.22 + 0.12 * (env.now as f32 / 135.).sin() };
            ui.painter().rect_filled(r, 5., faint(c.warn, alpha));
            note = format!("{}  {:.0}", tr("Нажмите ещё раз"), ((end - env.now) / 1000.).ceil());
            ui.ctx().request_repaint_after(Duration::from_millis(if env.calm { 100 } else { 32 }));
        } else if q.wait || q.off || q.moving || q.bad {
            note = if q.word.is_empty() { "—".into() } else { tr(&q.word).into_owned() };
        } else if !self.tabs.edit && act == "power" {
            note = tr("Два нажатия").into_owned();
        } else if !self.tabs.edit && hold {
            note = tr("Удерживайте").into_owned();
        }
        let status = (q.wait || q.off || q.moving || q.bad || armed.is_some()).then(|| note.clone());
        let toggle = switch && !q.wait && armed.is_none() && !q.off && !q.bad;
        if toggle {
            let narrow = r.width() < 122.
                || (r.height() >= 34. && wide(ui.painter(), &tr(&d.name), semi(16.)) + 56. > r.width());
            let center = if narrow {
                label.min.y = r.top();
                label.max.y = r.bottom() - 14.;
                r.center_bottom() - vec2(0., 7.)
            } else {
                label.max.x -= 44.;
                r.right_center() - vec2(25., 0.)
            };
            let tone = if q.moving || q.bad {
                accent
            } else if active {
                c.good
            } else {
                c.mute
            };
            let toggle = paint::Toggle::new(q.on, if narrow { 14. } else { 20. });
            toggle.paint(&ui.painter_at(r), center, tone);
            if q.on.is_none() {
                ui.painter_at(r).text(center + vec2(12., 0.), Align2::CENTER_CENTER, "?", semi(12.), c.text);
            }
            if !narrow && !q.moving {
                let text = tr(if q.word.is_empty() { "—" } else { &q.word });
                let width = wide(ui.painter(), &text, semi(14.)) + 15.;
                if label.width() > width + 94. {
                    let right = label.right() - 6.;
                    label.max.x -= width;
                    ui.painter_at(r).text(pos2(right, r.center().y), Align2::RIGHT_CENTER, text, semi(14.), tone);
                }
            }
        }
        if !note.is_empty() {
            let room = if label.height() < 24. { label.width() / 2. } else { label.width() };
            if status.is_none() && wide(ui.painter(), &note, semi(14.)) > room - 4. {
                note = if act == "power" { "×2".into() } else { format!("{} s", HOLD / 1000.) };
            }
            let note_tone = if status.is_none() { c.warn } else { accent };
            let note_width = wide(ui.painter(), &note, medium(14.)) + 12.;
            if switch
                && label.width() > note_width + wide(ui.painter(), &tr(&d.name), semi(16.)) + 8.
                && status.is_none()
            {
                ui.painter_at(label).text(
                    label.right_center() - vec2(5., 0.),
                    Align2::RIGHT_CENTER,
                    &note,
                    medium(14.),
                    note_tone,
                );
                label.max.x -= note_width;
            } else if label.height() >= 24. {
                let mut line = label;
                line.min.y = label.center().y;
                label.max.y = line.min.y;
                caption(ui, line, &note, note_tone, 14.);
            } else {
                let mut text = label;
                text.min.x = label.center().x;
                label.max.x = text.min.x;
                caption(ui, text, &note, note_tone, 14.);
            }
        }
        if switch {
            label.min.x += 6.;
            let name = if act == "stagger" && wide(ui.painter(), &tr(&d.name), semi(14.)) > label.width() {
                tr("По очереди")
            } else {
                tr(&d.name)
            };
            let ink = if q.off { c.mute } else { c.text };
            let p = ui.painter_at(label);
            let size = if wide(&p, &name, semi(16.)) <= label.width() { 16. } else { 14. };
            let line = paint::line(&p, &name, semi(size), ink, label.width().max(1.));
            p.galley(label.left_center() - vec2(0., line.size().y / 2.), line, ink);
            return status;
        }
        caption(
            ui,
            label,
            &tr(&d.name),
            if q.off { c.mute } else { c.text },
            if matches!(d.name.as_str(), "+" | "−") { 22. } else { 16. },
        );
        status
    }
}

fn keycap(p: &Painter, r: Rect, fill: Color32, border: Color32) {
    let cut = vec2(7., 0.);
    let down = vec2(0., 7.);
    p.add(Shape::convex_polygon(
        vec![
            r.left_top() + cut,
            r.right_top(),
            r.right_bottom() - down,
            r.right_bottom() - cut,
            r.left_bottom(),
            r.left_top() + down,
        ],
        fill,
        Stroke::new(1., border),
    ));
    p.line_segment([r.left_bottom() + vec2(8., -3.), r.right_bottom() - vec2(11., 3.)], Stroke::new(2., border));
}

fn ready(s: &S) -> String {
    let (n, total) = (s.n("guns"), s.n("gunsAll"));
    if s.b("pwW") == Some(false) {
        tr("Нет питания").into_owned()
    } else if !n.is_finite() {
        "—".into()
    } else if total.is_finite() {
        format!("{n:.0} / {total:.0}")
    } else {
        format!("{n:.0}")
    }
}

fn channel(ui: &Ui, c: &Tints, r: Rect, cx: &Cx, key: &str) {
    let s = cx.s;
    let name = match key {
        "eW" => "weapons",
        "eS" => "shields",
        _ => "boost",
    };
    let shields_off = name == "shields" && s.b("pwS") == Some(false);
    let reading = match name {
        "weapons" => None,
        "shields" if !super::super::state::shields_up(s) => None,
        _ => Some(cx.value(name)).filter(|v| v.is_finite()),
    };
    let value = match reading {
        Some(v) => format!("{v:.0}%"),
        None if name == "weapons" => ready(s),
        None if shields_off => tr("Выкл.").into_owned(),
        None => "—".into(),
    };
    let mut left = r;
    left.max.x = r.center().x;
    let mut right = r;
    right.min.x = left.max.x;
    ui.painter().rect_filled(r, 0., faint(c.acc, 0.07));
    let label = match name {
        "shields" => "Заряд щитов",
        "boost" => "Запас форсажа",
        _ => "Орудия готовы",
    };
    let linked = cx.on && s.link && s.in_ship();
    let mut color = c.acc;
    if let Some(v) = reading.filter(|_| linked) {
        color = match cx.level(name, v) {
            "bad" => c.bad,
            "warn" => c.warn,
            _ => c.acc,
        };
        let text = gauge(ui.painter(), r, v as f32 / 100., color, c.line2);
        left.max.y = text.bottom();
        right.max.y = text.bottom();
    }
    caption(ui, left, &tr(label), c.mute, 16.);
    caption(ui, right, if linked { &value } else { "—" }, color, 22.);
}

fn readout(ui: &mut Ui, c: &Tints, r: Rect, cx: &Cx, it: &Item) {
    let s = cx.s;
    let linked = cx.on && s.link && s.in_ship();
    if it.t == "pwr" {
        power_rows(ui, c, r, cx, it, linked);
        return;
    }
    let missiles = linked && s.said("oper") == "Ракеты";
    if it.t == "wpset" {
        let set = match s.said("wpset") {
            _ if !linked => "—",
            "" if cx.sim => "Все орудия",
            "" => "—",
            name => name,
        };
        let label = if missiles {
            tr("Ракеты").into_owned()
        } else {
            format!("+ {} · {}", tr("Активный набор"), tr(set))
        };
        caption(ui, r, &label, c.text, 16.);
        return;
    }
    if missiles {
        let label = format!("{} · {}", tr("Ракеты"), tr("Нет данных"));
        ui.interact(r, ui.scope_id().with((&it.id, "missiles")), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
        caption(ui, r, &label, c.mute, 16.);
        return;
    }
    let count = if linked { ready(s) } else { "—".into() };
    let summary = format!("{} · {count}", tr("Орудия готовы"));
    if !linked || s.weapons.is_empty() || r.height() < 40. {
        caption(ui, r, &summary, c.acc, 18.);
        return;
    }
    let mut list = r;
    list.min.y += 21.;
    caption(ui, Rect::from_min_max(r.min, list.right_top()), &summary, c.acc, 16.);
    let mut inner = ui.new_child(UiBuilder::new().id_salt((&it.id, "mounts")).max_rect(list));
    inner.set_clip_rect(ui.clip_rect().intersect(list));
    inner.spacing_mut().item_spacing.y = 0.;
    let scroll = egui::ScrollArea::vertical().min_scrolled_height(0.).auto_shrink([false, false]);
    scroll.show_rows(&mut inner, 21., s.weapons.len(), |ui, rows| {
        for i in rows {
            let gun = &s.weapons[i];
            let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 21.), Sense::hover());
            let name = mount_name(&gun.name);
            let preset = if gun.in_preset { "В наборе" } else { "Вне набора" };
            let (status, color) = if !gun.powered {
                ("Нет питания", c.warn)
            } else if gun.ready {
                ("Готово к огню", c.good)
            } else {
                ("Не готово", c.warn)
            };
            let info = format!(
                "{} · {} · {} · {} · {}",
                i + 1,
                if gun.name.is_empty() { "—" } else { &gun.name },
                tr(preset),
                tr(if gun.powered { "Вкл." } else { "Выкл." }),
                tr(if gun.ready { "Готово к огню" } else { "Не готово" })
            );
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &info));
            response.on_hover_text(info);
            let mut value = row;
            value.min.x = row.right() - (row.width() * 0.4).min(106.);
            let mut label = row;
            label.max.x = value.left();
            let marker = if gun.in_preset { "+" } else { "−" };
            let text = format!("{} {marker} {name}", i + 1);
            let line = paint::line(ui.painter(), &text, semi(14.), c.text, (label.width() - 3.).max(1.));
            ui.painter_at(label).galley(label.left_center() - vec2(0., line.size().y / 2.), line, c.text);
            caption(ui, value, &tr(status), color, 14.);
        }
    });
}

fn mount_name(raw: &str) -> String {
    // Drop only the long instance suffix. Keep size and model numbers.
    let name = raw
        .rsplit_once('_')
        .filter(|(_, id)| id.len() >= 10 && id.bytes().all(|b| b.is_ascii_digit()))
        .map_or(raw, |(name, _)| name);
    if name.is_empty() { "—".into() } else { name.replace('_', " ") }
}

fn power_rows(ui: &Ui, c: &Tints, r: Rect, cx: &Cx, it: &Item, linked: bool) {
    let s = cx.s;
    let mut header = r;
    header.max.y = r.top() + r.height().min(20.);
    caption(ui, header, &tr(&it.def().name), c.mute, 16.);
    let size = vec2(r.width() / 2., ((r.height() - header.height()) / 5.).min(42.));
    for (i, (key, name, lamp)) in [
        ("power", "Реактор", "wPwr"),
        ("pwCool", "Охлаждение", "wCool"),
        ("pwW", "Оружие", "wWpn"),
        ("pwSens", "Сенсоры", ""),
        ("pwS", "Щиты", "wShld"),
        ("pwLife", "Кислород", ""),
        ("pwT", "Двигатели", "wThr"),
        ("pwGrav", "Гравитация", ""),
        ("pwEmit", "Излучатели щита", ""),
        ("", "Сигнал Quantum", "wQdrv"),
    ]
    .into_iter()
    .enumerate()
    {
        let row =
            Rect::from_min_size(header.left_bottom() + vec2(size.x * (i % 2) as f32, size.y * (i / 2) as f32), size);
        let warning = linked && s.on(lamp);
        let state = if linked { s.b(if key.is_empty() { lamp } else { key }) } else { None };
        let (word, color) = match state {
            Some(true) if key.is_empty() => ("!", c.warn),
            Some(false) if key.is_empty() => ("Нет", c.mute),
            Some(true) => ("Вкл.", c.good),
            Some(false) => ("Выкл.", c.mute),
            None => ("—", c.mute),
        };
        let short = if row.width() < 180. {
            match key {
                "pwCool" => "Охлажд.",
                "pwGrav" => "Гравит.",
                "pwEmit" => "Излучатели",
                "" => "Quantum",
                _ => name,
            }
        } else {
            name
        };
        let spoken = if warning {
            format!("{} · {} · {}", tr(name), tr(word), tr("Предупреждение"))
        } else {
            format!("{} · {}", tr(name), tr(word))
        };
        ui.interact(row, ui.scope_id().with((&it.id, name)), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
        let mut label = row;
        label.max.x -= (row.width() * 0.36).min(56.);
        let value = Rect::from_min_max(label.right_top(), row.max);
        let text = if warning { format!("! {}", tr(short)) } else { tr(short).into_owned() };
        caption(ui, label, &text, if warning { c.warn } else { c.text }, 16.);
        caption(ui, value, &tr(word), color, 14.);
        ui.painter_at(r).line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1., c.line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_names_keep_model_and_size_without_instance_numbers() {
        assert_eq!(mount_name("KLWE_LaserRepeater_S3_100000000002"), "KLWE LaserRepeater S3");
        assert_eq!(mount_name("Model_123"), "Model 123");
        assert_eq!(mount_name(""), "—");
    }
}
