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

//! Local, orthographic star chart. System containers have independent metre frames.
//! Keep all world arithmetic in f64 until the subtraction of the camera origin.
mod flight;
mod surface;
mod visual;
use crate::widgets::{Button, ButtonKind};
use egui::{Align2, Color32, PointerButton, Sense, TextStyle, Ui, Vec2, vec2};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use versekit_core::archive_lock::{self, WaitReason};
use versekit_core::language::{SpawnWithLanguage as _, t, tf};
use versekit_core::theme::current;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    guid: String,
    class_name: String,
    name: Option<Name>,
    #[serde(rename = "type")]
    kind: Option<String>,
    parent_guid: Option<String>,
    placed_under_guid: Option<String>,
    system: Option<String>,
    entity_name: Option<String>,
    hide_in_starmap: Option<bool>,
    position: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct Name {
    en: Option<String>,
}

struct Object {
    system: String,
    name: String,
    key: String,

    kind: String,
    pos: [f64; 3],
    parent: Option<usize>,
    children: Vec<usize>,
    search: String,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

struct CatalogData {
    objects: Vec<Object>,
    aliases: HashMap<String, Option<usize>>,
}

fn parse(bytes: &[u8]) -> Option<CatalogData> {
    #[derive(Deserialize)]
    struct Catalog {
        #[serde(rename = "starmapObjects")]
        objects: Vec<Record>,
    }
    let raw: Catalog = serde_json::from_slice(bytes).ok()?;
    let records: HashMap<_, _> = raw.objects.iter().map(|r| (r.guid.as_str(), r)).collect();
    // Jump points are hidden in LIVE. Only expose reciprocal records, never a wreck
    // or a gate whose translated name disagrees with the available system IDs.
    let gates: BTreeSet<_> = raw
        .objects
        .iter()
        .filter(|r| r.kind.as_deref() == Some("JumpPoint") && r.position.is_some())
        .filter_map(|r| {
            let mut fields = r.class_name.split('_');
            if fields.next()? != "JumpPoint" {
                return None;
            }
            let a = fields.next()?.to_lowercase();
            let b = fields.next()?.to_lowercase();
            (fields.next().is_none() && r.system.as_ref() == Some(&a)).then_some((a, b))
        })
        .collect();
    let paired: BTreeSet<_> = gates
        .iter()
        .filter(|(a, b)| gates.contains(&(b.clone(), a.clone())))
        .map(|(a, b)| format!("jumppoint_{a}_{b}"))
        .collect();
    let medical = |r: &Record| {
        let key = r.class_name.to_ascii_lowercase();
        key.contains("clinic") || key.contains("hospital")
    };
    let mut visible: Vec<_> = raw
        .objects
        .iter()
        .filter(|r| {
            (r.hide_in_starmap != Some(true) || medical(r) || paired.contains(&r.class_name.to_lowercase()))
                && r.system.as_ref().is_some_and(|s| !s.is_empty())
                && r.position.is_some_and(|v| v.into_iter().all(f64::is_finite))
        })
        .collect();
    visible.sort_by_key(|r| (&r.system, &r.class_name));
    let ids: HashMap<_, _> = visible.iter().enumerate().map(|(i, r)| (r.guid.as_str(), i)).collect();
    let mut objects = Vec::new();
    for r in &visible {
        let system = r.system.clone()?;
        let name = r
            .name
            .as_ref()
            .and_then(|n| n.en.as_deref())
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(&r.class_name)
            .to_owned();
        let mut next = *r;
        let mut parent = None;
        // Intervening hidden containers can still link a surface site to its body.
        for _ in 0..32 {
            let Some(up) =
                next.placed_under_guid.as_ref().or(next.parent_guid.as_ref()).and_then(|id| records.get(id.as_str()))
            else {
                break;
            };
            if up.kind.as_deref() == Some("Star")
                || up.guid == r.guid
                || up.system.as_ref().is_some_and(|s| s != &system)
            {
                break;
            }
            if let Some(id) = ids.get(up.guid.as_str()) {
                parent = Some(*id);
                break;
            }
            next = up;
        }
        let search = format!("{system} {name} {}", r.class_name).to_lowercase();
        objects.push(Object {
            system,
            name,
            key: r.class_name.clone(),

            kind: if medical(r) { "Clinic".into() } else { r.kind.clone().unwrap_or_default() },
            pos: r.position?,
            parent,
            children: vec![],
            search,
        });
    }
    for i in 0..objects.len() {
        if let Some(p) = objects[i].parent {
            objects[p].children.push(i)
        }
    }
    // A hidden or unplaced record still owns its aliases. Never let a visible
    // namesake inherit that record's position in the log.
    let mut aliases = HashMap::new();
    for r in &raw.objects {
        let id = ids.get(r.guid.as_str()).copied().filter(|_| r.hide_in_starmap != Some(true) || !medical(r));
        for alias in
            [Some(r.class_name.as_str()), r.entity_name.as_deref(), r.name.as_ref().and_then(|n| n.en.as_deref())]
                .into_iter()
                .flatten()
        {
            let alias = alias.trim().to_ascii_lowercase();
            if !alias.is_empty() {
                aliases
                    .entry(alias)
                    .and_modify(|old| {
                        if *old != id {
                            *old = None
                        }
                    })
                    .or_insert(id);
            }
        }
    }
    flight::add_orbits(&mut objects);
    (!objects.is_empty()).then_some(CatalogData { objects, aliases })
}

enum ReadEvent {
    Access(Option<WaitReason>),
    Catalog,
    Parsing,
    Done(Option<CatalogData>),
}

fn report_access(send: &mpsc::Sender<ReadEvent>, reason: Option<WaitReason>) -> Option<bool> {
    send.send(ReadEvent::Access(reason)).ok()?;
    Some(reason.is_none())
}

struct ChartRead {
    events: Receiver<ReadEvent>,
    started: Instant,
    stage: &'static str,
}

const SLOW_READ: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Chart {
    archive: Option<String>,
    jobs: Vec<ChartRead>,
    readers: Vec<std::thread::JoinHandle<()>>,
    failed: bool,
    atlas: Option<Atlas>,
}

impl Chart {
    fn track_read(&mut self, events: Receiver<ReadEvent>) {
        self.jobs.push(ChartRead { events, started: Instant::now(), stage: "s_atlas_opening" });
        self.failed = false;
    }

    pub(super) fn prepare(&mut self, archive: Option<String>, streamer: bool) {
        if archive != self.archive {
            *self = Self { archive, readers: std::mem::take(&mut self.readers), ..Default::default() };
        }
        if streamer && let Some(atlas) = &mut self.atlas {
            atlas.hide_logged_view();
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, key: Option<&str>) {
        // A blocked P4K read cannot be interrupted. Allow one replacement, even across archive changes.
        self.readers.retain(|reader| !reader.is_finished());
        self.jobs.retain_mut(|job| {
            loop {
                match job.events.try_recv() {
                    Ok(ReadEvent::Access(reason)) => {
                        job.stage = match reason {
                            Some(WaitReason::GameRunning) => "s_ak_wartet",
                            Some(WaitReason::LauncherPatching) => "s_atlas_patching",
                            None => "s_atlas_opening",
                        };
                    }
                    Ok(ReadEvent::Catalog) => job.stage = "s_atlas_loading",
                    Ok(ReadEvent::Parsing) => job.stage = "s_atlas_parsing",
                    Err(TryRecvError::Empty) => return true,
                    Ok(ReadEvent::Done(Some(data))) => {
                        self.atlas.get_or_insert_with(|| Atlas::new(data));
                        return false;
                    }
                    _ => {
                        self.failed = true;
                        return false;
                    }
                }
            }
        });
        if self.atlas.is_some() {
            self.jobs.clear();
            self.failed = false;
        } else if let Some(job) = self.jobs.last() {
            let elapsed = job.started.elapsed();
            let secs = elapsed.as_secs();
            ui.label(format!("{}  {:02}:{:02}", t(job.stage), secs / 60, secs % 60));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            if elapsed < SLOW_READ || matches!(job.stage, "s_ak_wartet" | "s_atlas_patching") {
                return;
            }
            if self.readers.len() < 2 {
                ui.label(t("s_atlas_slow"));
            }
        }
        if let Some(atlas) = &mut self.atlas {
            atlas.show(ui, key);
            return;
        }
        if (self.failed && self.jobs.is_empty()) || self.archive.is_none() {
            ui.label(t("s_atlas_failed"));
        }
        if self.readers.len() >= 2 {
            ui.label(t("s_atlas_busy"));
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            return;
        }
        let auto_start = self.jobs.is_empty() && !self.failed;
        if let Some(file) = &self.archive
            && (auto_start || ui.add(Button::new(&t("s_atlas_retry"), ButtonKind::Strong, current())).clicked())
        {
            let file = file.clone();
            let (send, recv) = mpsc::channel();
            let ctx = ui.ctx().clone();
            let started = std::thread::Builder::new().name("star-chart".into()).spawn_with_language(move || {
                let paths = versekit_core::paths::global();
                let file = std::path::Path::new(&file);
                let ready = || report_access(&send, archive_lock::archive_wait_reason(paths, file));
                let data = versekit_gamedata::GameData::open_file_until_cancelled(file, &ready, archive_lock::POLL)
                    .ok()
                    .flatten()
                    .and_then(|game| {
                        send.send(ReadEvent::Catalog).ok()?;
                        game.catalog_of("records/starmap/pu/").ok()
                    })
                    .and_then(|bytes| {
                        send.send(ReadEvent::Parsing).ok()?;
                        parse(&bytes)
                    });
                let _ = send.send(ReadEvent::Done(data));
                ctx.request_repaint();
            });
            if let Ok(reader) = started {
                self.readers.push(reader);
                self.track_read(recv);
            } else {
                self.failed = true;
            }
            ui.ctx().request_repaint();
        }
    }
}

#[derive(Default, Clone)]
struct Camera {
    origin: [f64; 3],
    extent: f64,
    pan: Vec2,
    yaw: f64,
    pitch: f64,
}

impl Camera {
    fn project(&self, p: [f64; 3], size: f32) -> Vec2 {
        let [x, y, z] = std::array::from_fn(|i| p[i] - self.origin[i]);
        let (s, c) = self.yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        let scale = f64::from(size) / self.extent;
        self.pan + vec2(((x * c - y * s) * scale) as f32, (-((x * s + y * c) * b + z * a) * scale) as f32)
    }
    fn zoom(&mut self, anchor: Vec2, delta: f32) {
        let old = self.extent;
        self.extent = (old * (-f64::from(delta) * 0.004).exp()).clamp(100., 1e13);
        self.pan = anchor + (self.pan - anchor) * (old / self.extent) as f32;
    }
}

struct Atlas {
    surfaces: surface::Cache,
    objects: Vec<Object>,
    systems: BTreeSet<String>,
    system: Option<String>,
    focus: Option<usize>,
    selected: Option<usize>,
    camera: Camera,
    transition: Option<(Camera, Camera, f64)>,
    query: String,
    start: Option<usize>,
    finish: Option<usize>,
    stops: Vec<usize>,
    preview: Vec<usize>,
    leg: usize,
    avoid: BTreeSet<usize>,
    bodies: Vec<usize>,
    speed: f64,
    om_markers: bool,
    planet_orbits: bool,
    clinics: bool,
    pins: BTreeSet<usize>,
    labels: bool,
    markers: bool,
    stations: bool,
    outposts: bool,
    route: bool,
    player: bool,
    from_log: bool,
    aliases: HashMap<String, Option<usize>>,
}

impl Atlas {
    fn new(CatalogData { objects, aliases }: CatalogData) -> Self {
        let systems = objects.iter().map(|o| o.system.clone()).collect();
        Self {
            surfaces: surface::Cache::default(),
            bodies: (0..objects.len()).filter(|&i| flight::display_radius(&objects[i]) > 0.).collect(),
            stops: vec![],
            preview: vec![],
            leg: 0,
            avoid: BTreeSet::new(),
            speed: 150000.,
            om_markers: true,
            planet_orbits: true,
            clinics: false,
            objects,
            systems,
            system: None,
            focus: None,
            selected: None,
            camera: Camera::default(),
            transition: None,
            query: String::new(),
            start: None,
            finish: None,
            pins: BTreeSet::new(),
            labels: true,
            markers: true,
            stations: true,
            outposts: true,
            route: true,
            player: true,
            from_log: false,
            aliases,
        }
    }

    fn navigate(&mut self, system: Option<String>, focus: Option<usize>, now: f64) {
        let same = system == self.system;
        if !same || system.is_none() {
            self.from_log = false;
        }
        self.system = system;
        self.focus = focus;
        self.selected = focus;
        self.query.clear();
        let origin = focus.map_or([0.; 3], |i| self.objects[i].pos);
        let radius = if let Some(i) = focus {
            let radius = flight::display_radius(&self.objects[i]);
            if radius > 0. && self.objects[i].kind != "Star" {
                radius * if self.objects[i].system == "stanton" { 1.45 } else { 1.15 }
            } else if let Some(parent) = self.objects[i].parent.filter(|&j| {
                matches!(self.objects[j].kind.as_str(), "Planet" | "Moon")
                    && self.objects[i].children.is_empty()
                    && distance(origin, self.objects[j].pos) < flight::dimensions(&self.objects[j]).0 * 1.1
            }) {
                flight::dimensions(&self.objects[parent]).0 * 0.49
            } else {
                self.objects[i].children.iter().map(|&j| distance(origin, self.objects[j].pos)).fold(2500., f64::max)
            }
        } else {
            self.objects
                .iter()
                .filter(|o| Some(&o.system) == self.system.as_ref())
                .map(|o| distance(origin, o.pos))
                .fold(1e6, f64::max)
        };
        let mut target = Camera { origin, extent: radius * 2.35, ..Default::default() };
        if focus.is_some_and(|i| flight::dimensions(&self.objects[i]).1 > 0.) {
            // Isometric view separates the two poles and the four equatorial OMs.
            target.yaw = std::f64::consts::FRAC_PI_4;
            target.pitch = (1. / 3f64.sqrt()).acos();
        }
        self.transition = None;
        if same && self.system.is_some() {
            self.transition = Some((self.camera.clone(), target, now));
        } else {
            self.camera = target
        }
    }

    fn choose(&mut self, i: usize, focus: bool, now: f64) {
        let o = &self.objects[i];
        if focus && self.focus != Some(i) {
            self.from_log = false;
        }
        if focus || self.system.as_ref() != Some(&o.system) || self.focus != o.parent {
            self.navigate(Some(o.system.clone()), if focus { Some(i) } else { o.parent }, now);
        }
        self.selected = Some(i);
    }

    fn gate(&self, x: &str, y: &str) -> Option<usize> {
        let key = format!("JumpPoint_{x}_{y}");
        self.objects.iter().position(|o| o.system == x && o.kind == "JumpPoint" && o.key.eq_ignore_ascii_case(&key))
    }

    /// Shortest chain of reciprocal gates. Distances are only defined within one system.
    fn gates(&self, a: usize, b: usize) -> Vec<usize> {
        let destination = &self.objects[b].system;
        let mut pending = std::collections::VecDeque::from([(&self.objects[a].system, vec![a])]);
        let mut seen = BTreeSet::new();
        while let Some((from, mut path)) = pending.pop_front() {
            if from == destination {
                path.push(b);
                return path;
            }
            if !seen.insert(from) {
                continue;
            }
            for to in &self.systems {
                if seen.contains(to) {
                    continue;
                }
                if let (Some(exit), Some(entry)) = (self.gate(from, to), self.gate(to, from)) {
                    let mut next = path.clone();
                    next.extend([exit, entry]);
                    pending.push_back((to, next));
                }
            }
        }
        vec![]
    }

    fn logged(&self, key: &str) -> Option<usize> {
        let alias = key.trim().to_ascii_lowercase();
        if let Some(id) = self.aliases.get(&alias) {
            return *id;
        }
        // The parenthesized label of a generated key is only for display.
        versekit_core::location::in_game_name(&alias)?;
        let (id, _) = alias.split_once(" (")?;
        self.aliases.get(id).copied().flatten()
    }

    fn visit_logged(&mut self, i: usize, now: f64) {
        self.choose(i, true, now);
        self.from_log = true;
    }

    fn hide_logged_view(&mut self) {
        if self.from_log {
            self.system = None;
            self.selected = None;
            self.focus = None;
            self.camera = Camera::default();
            self.transition = None;
            self.from_log = false;
        }
    }

    fn show(&mut self, ui: &mut Ui, key: Option<&str>) {
        let now = ui.input(|i| i.time);
        let logged = key.and_then(|k| self.logged(k));
        ui.horizontal_wrapped(|ui| {
            if ui.add(Button::new(&t("s_atlas_overview"), ButtonKind::Strong, current())).clicked() {
                self.navigate(None, None, now)
            }
            if let Some(system) = self.system.clone() {
                if ui.add(Button::new(&t("s_atlas_back"), ButtonKind::Normal, current())).clicked() {
                    if let Some(i) = self.focus {
                        self.navigate(Some(system.clone()), self.objects[i].parent, now)
                    } else {
                        self.navigate(None, None, now)
                    }
                }
                ui.strong(&system);
                if let Some(i) = self.focus
                    && ui.link(format!("› {}", self.objects[i].name)).clicked()
                {
                    self.choose(i, true, now);
                }
                if ui.add(Button::new(&t("s_atlas_reset"), ButtonKind::Normal, current())).clicked() {
                    let selected = self.selected;
                    self.navigate(self.system.clone(), self.focus, now);
                    self.selected = selected;
                }
            }
            ui.checkbox(&mut self.labels, t("s_atlas_labels"));
            ui.checkbox(&mut self.markers, t("s_atlas_marker"));
            ui.checkbox(&mut self.stations, t("s_atlas_stations"));
            ui.checkbox(&mut self.outposts, t("s_atlas_outposts"));
            ui.checkbox(&mut self.planet_orbits, t("s_atlas_orbits")).on_hover_text(t("s_atlas_orbits_hint"));
            ui.checkbox(&mut self.om_markers, "OM");
            ui.checkbox(&mut self.clinics, t("s_atlas_clinics"));
            ui.checkbox(&mut self.route, t("s_atlas_route"));
        });
        if let Some(k) = key {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.player, t("s_atlas_last"));
                if let Some(i) = logged {
                    if ui.button(&self.objects[i].name).clicked() {
                        self.visit_logged(i, now)
                    }
                } else {
                    ui.label(k);
                }
            });
        }
        let path = if self.route { self.itinerary() } else { vec![] };
        if self.route && (self.start.is_some() || self.finish.is_some() || !self.stops.is_empty()) {
            self.route_preview(ui, now, &path);
        }
        let width = ui.available_width();
        // The parent page can scroll. Reserve space for wrapped instructions in its viewport.
        let mut notes = Vec::new();
        if self.system.is_some() {
            if self.focus.is_some_and(|i| self.surfaces.missing(&self.objects[i].name)) {
                notes.push(t("s_atlas_grid"));
            }
            notes.extend([t("s_atlas_help"), t("s_atlas_static")]);
        } else {
            notes.push(t("s_atlas_schematic"));
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let footer: f32 = notes
            .iter()
            .map(|text| {
                ui.painter().layout(text.to_string(), font.clone(), ui.visuals().text_color(), width).size().y
                    + ui.spacing().item_spacing.y
            })
            .sum();
        let bottom = ui.clip_rect().bottom().min(ui.max_rect().bottom());
        let height = (bottom - ui.cursor().top() - footer - 8.).max(300.);
        let sidebar = (width * 0.32).clamp(190., 340.);
        let player = logged.filter(|_| self.player);
        ui.horizontal_top(|ui| {
            let size = vec2((width - sidebar - ui.spacing().item_spacing.x).max(80.), height);
            if self.system.is_none() {
                self.overview(ui, size, now, player);
            } else {
                self.scene(ui, size, now, player, &path);
            }
            ui.allocate_ui_with_layout(vec2(sidebar, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(sidebar);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query).hint_text(t("s_atlas_search")).desired_width(sidebar),
                );
                egui::ScrollArea::vertical().id_salt("atlas-card").max_height(height - 36.).show(ui, |ui| {
                    if self.query.trim().is_empty() {
                        self.card(ui, now);
                    }
                    ui.separator();
                    if self.system.is_none() && self.query.trim().is_empty() {
                        ui.heading(t("s_atlas_title"));
                        for system in self.systems.clone() {
                            let count = self.objects.iter().filter(|o| o.system == system).count();
                            if ui.selectable_label(false, format!("{}   ·   {count}", system.to_uppercase())).clicked()
                            {
                                self.navigate(Some(system), None, now);
                            }
                        }
                        return;
                    }
                    ui.strong(t("s_atlas_objects"));
                    let q = self.query.trim().to_lowercase();
                    let mut matches: Vec<_> = self
                        .objects
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| {
                            if !q.is_empty() {
                                o.search.contains(&q)
                            } else {
                                self.system.as_ref().is_some_and(|s| s == &o.system)
                                    && o.parent == self.focus
                                    && (o.kind != "Clinic" || self.clinics)
                                    && (o.kind != "OM" || self.om_markers)
                            }
                        })
                        .map(|(i, _)| i)
                        .collect();
                    matches.sort_by_key(|&i| &self.objects[i].name);
                    if matches.is_empty() && !q.is_empty() {
                        ui.label(t("s_atlas_empty"));
                    }
                    for i in matches {
                        let o = &self.objects[i];
                        let title = if q.is_empty() { o.name.clone() } else { format!("{} · {}", o.name, o.system) };
                        let click = ui.push_id(i, |ui| ui.selectable_label(Some(i) == self.selected, title)).inner;
                        if click.clicked() {
                            self.choose(i, !q.is_empty() || click.double_clicked(), now);
                            break;
                        }
                    }
                });
            });
        });
        for note in notes {
            ui.label(note);
        }
    }

    fn uses_auto_om(&self, path: &[usize]) -> bool {
        self.start
            .into_iter()
            .chain(self.stops.iter().copied())
            .chain(self.finish)
            .any(|i| self.is_centre(i) && !path.contains(&i))
    }

    fn route_preview(&mut self, ui: &mut Ui, now: f64, path: &[usize]) {
        if self.preview != path {
            self.preview.clear();
            self.preview.extend_from_slice(path);
            self.leg = 0;
        }
        if path.len() < 2 {
            if let [marker] = path
                && self.uses_auto_om(path)
            {
                ui.label(format!("{} · {}", t("s_atlas_same_om"), self.objects[*marker].name));
                return;
            }
            if let (Some(mut from), Some(to)) = (self.start, self.finish)
                && path.is_empty()
            {
                for dest in self.stops.iter().copied().chain([to]) {
                    if self.gates(from, dest).is_empty() {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!(
                                "{} · {} → {}",
                                t("s_atlas_no_route"),
                                self.objects[from].system,
                                self.objects[dest].system
                            ),
                        );
                        return;
                    }
                    from = dest;
                }
            }
            ui.label(t(if self.start.is_none() {
                "s_atlas_pick_start"
            } else if self.finish.is_none() {
                "s_atlas_pick_finish"
            } else if path.len() == 1 {
                "s_atlas_same_place"
            } else {
                "s_atlas_no_route"
            }));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let count = path.len() - 1;
            ui.heading(
                egui::RichText::new(format!("{} {}/{}", t("s_atlas_leg"), self.leg + 1, count))
                    .color(crate::color(current().gold)),
            );
            let (a, b) = (path[self.leg], path[self.leg + 1]);
            if ui.add_enabled(self.leg > 0, Button::new(&t("s_atlas_prev"), ButtonKind::Normal, current())).clicked() {
                self.leg -= 1;
                self.choose(a, true, now);
            }
            if ui.link(&self.objects[a].name).clicked() {
                self.choose(a, true, now);
            }
            if self.objects[a].system != self.objects[b].system {
                ui.strong(t("s_atlas_jump"));
            } else {
                ui.label("›");
            }
            if ui.link(&self.objects[b].name).clicked() {
                self.choose(b, true, now);
            }
            let inspecting = self.focus == Some(b) && self.selected == Some(b) && self.query.is_empty();
            if !inspecting {
                if ui.add(Button::new(&t("s_atlas_show_leg"), ButtonKind::Strong, current())).clicked() {
                    self.choose(b, true, now);
                }
            } else if self.leg + 1 < count
                && ui.add(Button::new(&t("s_atlas_next"), ButtonKind::Strong, current())).clicked()
            {
                self.leg += 1;
                self.choose(path[self.leg + 1], true, now);
            }
        });
        if let Some((n, k)) = (self.leg..path.len() - 1)
            .chain(0..self.leg)
            .find_map(|n| self.obstruction(path[n], path[n + 1]).map(|k| (n, k)))
        {
            let centre = self.is_centre(k) && path[n..=n + 1].contains(&k);
            ui.colored_label(
                Color32::LIGHT_RED,
                format!(
                    "{} {} · {} · {}",
                    t("s_atlas_leg"),
                    n + 1,
                    t(if centre { "s_atlas_centre" } else { "s_atlas_blocked" }),
                    self.objects[k].name
                ),
            );
        }
        if self.uses_auto_om(path) {
            ui.label(t("s_atlas_auto_om"));
        }
        if path.iter().any(|&i| self.objects[i].system == "nyx") {
            ui.colored_label(Color32::LIGHT_RED, t("s_atlas_unknown"));
        }
        ui.label(t("s_atlas_direct"));
    }

    fn card(&mut self, ui: &mut Ui, now: f64) {
        if let Some(i) = self.selected {
            let o = &self.objects[i];
            ui.heading(egui::RichText::new(&o.name).color(crate::color(current().accent)).strong());
            ui.label(format!("{} · {}", o.system, o.kind));
            if o.kind == "Clinic" {
                ui.small(t("s_atlas_service_note"));
            }
            let radius = flight::dimensions(o).0;
            if flight::display_radius(o) != radius {
                ui.small(t("s_atlas_unscaled"));
            } else if radius > 0. {
                ui.label(tf("s_atlas_radius", &[("0", (radius / 1000.).into())]));
            }
            if o.children.is_empty() && matches!(o.kind.as_str(), "Planet" | "Moon") {
                ui.small(t("s_atlas_no_sites"));
            }
            if let Some(j) = o.parent
                && ui.link(&self.objects[j].name).clicked()
            {
                self.choose(j, true, now)
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add(Button::new(&t("s_atlas_focus"), ButtonKind::Normal, current())).clicked() {
                    self.choose(i, true, now)
                }
                let pinned = self.pins.contains(&i);
                if ui
                    .add(Button::new(
                        &t(if pinned { "s_atlas_unpin" } else { "s_atlas_pin" }),
                        ButtonKind::Normal,
                        current(),
                    ))
                    .clicked()
                    && !self.pins.remove(&i)
                {
                    self.pins.insert(i);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.add(Button::new(&t("s_atlas_start"), ButtonKind::Normal, current())).clicked() {
                    self.route = true;
                    self.start = Some(i)
                }
                if ui.add(Button::new(&t("s_atlas_finish"), ButtonKind::Strong, current())).clicked() {
                    self.route = true;
                    self.finish = Some(i)
                }
            });
        }
        if let Some(i) = self.selected {
            self.flight_controls(ui, i, now);
        }
        if self.route && (self.start.is_some() || self.finish.is_some() || !self.stops.is_empty()) {
            self.mission_controls(ui, now);
            ui.separator();
            let path = self.itinerary();
            if let Some(i) = self.start
                && ui.link(format!("{} · {}", t("s_atlas_start"), self.objects[i].name)).clicked()
            {
                self.choose(i, true, now)
            }
            if let Some(&first) = path.first()
                && Some(first) != self.start
                && ui.link(&self.objects[first].name).clicked()
            {
                self.choose(first, true, now);
            }
            let mut total = 0.;
            let mut blocked = false;
            for pair in path.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if self.objects[a].system == self.objects[b].system {
                    let km = distance(self.objects[a].pos, self.objects[b].pos) / 1000.;
                    total += km;
                    if let Some(k) = self.obstruction(a, b) {
                        blocked = true;
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!(
                                "{} · {}",
                                t(if self.is_centre(k) && (k == a || k == b) {
                                    "s_atlas_centre"
                                } else {
                                    "s_atlas_blocked"
                                }),
                                self.objects[k].name
                            ),
                        );
                    }
                    ui.monospace(format!("{km:.2} km"));
                } else {
                    ui.strong(format!(
                        "{} · {} → {}",
                        t("s_atlas_jump"),
                        self.objects[a].system,
                        self.objects[b].system
                    ));
                }
                if Some(b) != self.finish && ui.link(&self.objects[b].name).clicked() {
                    self.choose(b, true, now)
                }
            }
            if self.start.is_some() && self.finish.is_some() && path.is_empty() {
                ui.label(t("s_atlas_no_route"));
            }
            if let Some(i) = self.finish
                && ui.link(format!("{} · {}", t("s_atlas_finish"), self.objects[i].name)).clicked()
            {
                self.choose(i, true, now)
            }
            if total > 0. && !blocked {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("s_atlas_speed"));
                    ui.add(egui::DragValue::new(&mut self.speed).range(1.0..=300000.0).speed(500.).suffix(" km/s"));
                });
                let seconds = (total / self.speed).ceil() as u64;
                let duration = format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
                ui.strong(tf("s_atlas_total", &[("0", total.into()), ("1", duration.into())]));
                ui.small(t("s_atlas_eta"));
            }
            if ui.add(Button::new(&t("s_atlas_clear"), ButtonKind::Normal, current())).clicked() {
                self.stops.clear();
                self.start = None;
                self.finish = None
            }
        }
        if self.markers && !self.pins.is_empty() {
            ui.separator();
            ui.strong(t("s_atlas_marker"));
            for i in self.pins.clone() {
                if ui.link(&self.objects[i].name).clicked() {
                    self.choose(i, true, now)
                }
            }
        }
    }

    // Circular guides through static positions, parallel to the system XY plane.
    fn orbit_guides(&self, center: egui::Pos2, side: f32) -> Vec<Vec<egui::Pos2>> {
        if !self.planet_orbits {
            return vec![];
        }
        let objects = self.objects.iter().filter(|o| Some(&o.system) == self.system.as_ref());
        let Some(star) = objects.clone().find(|o| o.kind == "Star") else {
            return vec![];
        };
        let cam = &self.camera;
        objects
            .filter(|o| o.kind == "Planet")
            .filter_map(|o| {
                let x = o.pos[0] - star.pos[0];
                let y = o.pos[1] - star.pos[1];
                let radius = x.hypot(y) / cam.extent;
                // Hide tiny guides and drop system geometry at local navigation scales.
                if !(0.0..=2.0).contains(&radius) || radius * f64::from(side) < 3. {
                    return None;
                }
                Some(
                    (0..256)
                        .map(|i| {
                            let (s, c) = (std::f64::consts::TAU * f64::from(i) / 256.).sin_cos();
                            let p = [star.pos[0] + x * c - y * s, star.pos[1] + x * s + y * c, o.pos[2]];
                            center + cam.project(p, side)
                        })
                        .collect(),
                )
            })
            .collect()
    }

    fn scene(&mut self, ui: &mut Ui, size: Vec2, now: f64, player: Option<usize>, path: &[usize]) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let center = rect.center();
        let pointer = response.hover_pos();
        let side = size.min_elem();
        let delta = response.drag_delta();
        let scroll =
            if pointer.is_some() { ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y)) } else { 0. };
        if scroll != 0. || delta != Vec2::ZERO {
            self.transition = None
        }
        if let Some((from, to, start)) = &self.transition {
            let u = ((now - start) / 0.42).clamp(0., 1.);
            let k = u * u * (3. - 2. * u);
            let cam = &mut self.camera;
            cam.extent = from.extent * (to.extent / from.extent).powf(k);
            // Move towards the new centre faster when zooming in across many orders of magnitude.
            let weight = if (from.extent - to.extent).abs() < 1e-6 {
                1. - k
            } else {
                (cam.extent - to.extent) / (from.extent - to.extent)
            };
            cam.origin = std::array::from_fn(|i| to.origin[i] + (from.origin[i] - to.origin[i]) * weight);
            cam.pan = from.pan * (1. - k) as f32;
            cam.yaw = from.yaw * (1. - k) + to.yaw * k;
            cam.pitch = from.pitch * (1. - k) + to.pitch * k;
            if u >= 1. { self.transition = None } else { ui.ctx().request_repaint() }
        }
        let cam = &mut self.camera;
        if let Some(p) = pointer
            && scroll != 0.
        {
            cam.zoom(p - center, scroll)
        }
        if response.dragged_by(PointerButton::Secondary) {
            cam.yaw += f64::from(delta.x) * 0.008;
            cam.pitch = (cam.pitch + f64::from(delta.y) * 0.008).clamp(-1.57, 1.57);
        } else {
            cam.pan += delta
        }
        let cyan = Color32::from_rgb(99, 216, 248);
        let amber = Color32::from_rgb(255, 195, 94);
        visual::sky(&painter, rect);
        for ring in self.orbit_guides(center, side) {
            painter.add(egui::Shape::closed_line(ring, (1., Color32::from_rgba_unmultiplied(105, 198, 234, 175))));
        }
        let scale = 10f64.powf((self.camera.extent * 0.25).log10().floor());
        let left = rect.left_bottom() + vec2(14., -16.);
        let cam = &self.camera;
        // One detailed body at a time. Never load maps for tiny or off-screen discs.
        let detailed = self
            .bodies
            .iter()
            .copied()
            .filter(|&i| {
                let o = &self.objects[i];
                if Some(&o.system) != self.system.as_ref() || o.kind == "Star" || self.surfaces.missing(&o.name) {
                    return false;
                }
                let radius = (flight::display_radius(o) / cam.extent) as f32 * side;
                radius >= 28. && rect.distance_to_pos(center + cam.project(o.pos, side)) <= radius
            })
            .max_by_key(|&i| (Some(i) == self.focus, flight::display_radius(&self.objects[i]) as u64));
        let mut globe_hit = None;
        for &i in &self.bodies {
            let o = &self.objects[i];
            if Some(&o.system) == self.system.as_ref()
                && cam.globe(&painter, center, side, o, (Some(i) == detailed).then_some(&mut self.surfaces))
                && pointer.is_some_and(|p| {
                    p.distance(center + cam.project(o.pos, side))
                        <= (flight::display_radius(o) / cam.extent) as f32 * side
                })
            {
                // Last painted globe wins. Markers, labels and the scale are above it.
                globe_hit = Some(i);
            }
        }
        let project = |i: usize| center + cam.project(self.objects[i].pos, side);
        let here = |i: usize| Some(&self.objects[i].system) == self.system.as_ref();
        for leg in path.windows(2) {
            if here(leg[0]) && here(leg[1]) {
                let color = if self.obstruction(leg[0], leg[1]).is_some() { Color32::LIGHT_RED } else { amber };
                painter.line_segment([project(leg[0]), project(leg[1])], (1.5, color));
            }
        }
        let mut points = vec![];
        for (i, o) in self.objects.iter().enumerate() {
            if !here(i) {
                continue;
            }
            let point = project(i);
            if !rect.contains(point) {
                continue;
            }
            let priority = if self.selected == Some(i) {
                6
            } else if player == Some(i) {
                5
            } else if self.route && (path.contains(&i) || [self.start, self.finish].contains(&Some(i))) {
                4
            } else if self.markers && self.pins.contains(&i) {
                3
            } else if self.focus == Some(i) || o.parent == self.focus {
                2
            } else if !o.children.is_empty() {
                1
            } else {
                0
            };
            if priority < 3 && o.kind == "Clinic" && !self.clinics {
                continue;
            }
            if priority < 3
                && o.kind == "OM"
                && (!self.om_markers
                    || (self.focus != o.parent
                        && o.parent.is_none_or(|j| cam.extent > flight::dimensions(&self.objects[j]).1 * 12.)))
            {
                continue;
            }
            if priority < 3
                && ((!self.stations && o.kind.starts_with("Manmade"))
                    || (!self.outposts && o.kind.starts_with("Outpost")))
            {
                continue;
            }
            if priority < 3
                && cam.extent > 1e10
                && o.system != "nyx"
                && !matches!(o.kind.as_str(), "Planet" | "Star" | "JumpPoint" | "Manmade" | "LandingZone")
            {
                continue;
            }
            points.push((priority, i, point));
        }
        points.sort_by_key(|&(priority, i, _)| {
            std::cmp::Reverse((
                priority,
                match self.objects[i].kind.as_str() {
                    "Planet" | "Star" => 4,
                    "OM" | "JumpPoint" => 3,
                    "Moon" | "LandingZone" => 2,
                    _ => 1,
                },
            ))
        });
        let scale_rect = egui::Rect::from_min_size(
            left - vec2(6., 23.),
            vec2(((scale / cam.extent) as f32 * side + 12.).max(96.), 30.),
        );
        let pointer = pointer.filter(|p| !scale_rect.contains(*p));
        let mut occupied = vec![scale_rect];
        let obstacles: Vec<_> =
            points.iter().map(|(_, _, p)| egui::Rect::from_center_size(*p, Vec2::splat(9.))).collect();
        let mut dots = vec![];
        let mut labels = vec![];
        let mut hit = pointer.and(globe_hit);
        let mut nearest = 12.;
        for (priority, i, p) in points {
            if scale_rect.contains(p) {
                continue;
            }
            let d = pointer.map_or(f32::MAX, |m| m.distance(p));
            if d < nearest {
                nearest = d;
                hit = Some(i)
            }
            let tint = if self.avoid.contains(&i) {
                Color32::LIGHT_RED
            } else if priority < 3 && matches!(self.objects[i].kind.as_str(), "OM" | "JumpPoint") {
                amber
            } else if priority < 3 && self.objects[i].kind == "Planet" {
                Color32::WHITE
            } else {
                match priority {
                    6 => Color32::WHITE,
                    5 => Color32::LIGHT_GREEN,
                    4 | 3 => amber,
                    2 => cyan,
                    _ => Color32::from_rgb(145, 181, 204),
                }
            };
            let radius = if priority >= 3 || self.objects[i].kind == "Planet" {
                5.
            } else if priority >= 1 {
                3.5
            } else {
                1.7
            };
            if priority >= 3 {
                painter.circle_stroke(p, 9., (1.5, tint));
            }
            if self.objects[i].kind == "Star" && cam.extent > 1e10 {
                visual::sun(&painter, p, 8., amber);
            } else {
                dots.push((p, radius, tint));
            }
            if self.labels && (priority >= 1 || self.objects[i].kind == "Planet" || cam.extent < 1e8) {
                let o = &self.objects[i];
                let color = tint;
                let label = if o.kind == "OM" && self.focus == o.parent {
                    o.name.rsplit_once(" · ").map_or_else(|| o.name.clone(), |(_, om)| om.to_owned())
                } else {
                    o.name.clone()
                };
                let style = if priority >= 3 || o.kind == "Planet" { TextStyle::Heading } else { TextStyle::Body };
                let mut font = style.resolve(ui.style());
                font.size = font.size.max(14.);
                let galley = painter.layout_no_wrap(label, font, color);
                let extent = galley.size();
                for offset in [
                    vec2(12., -extent.y / 2.),
                    vec2(-12. - extent.x, -extent.y / 2.),
                    vec2(-extent.x / 2., -12. - extent.y),
                    vec2(-extent.x / 2., 12.),
                ] {
                    let area = egui::Rect::from_min_size(p + offset, extent).expand2(vec2(4., 2.));
                    if !rect.contains_rect(area)
                        || occupied.iter().any(|r| r.intersects(area))
                        || (priority < 3 && obstacles.iter().any(|r| r.intersects(area)))
                    {
                        continue;
                    }
                    labels.push((area, p + offset, galley, color));

                    if pointer.is_some_and(|m| area.contains(m)) {
                        hit = Some(i);
                        nearest = 0.;
                    }
                    occupied.push(area.expand(if priority >= 3 { 8. } else { 2. }));
                    break;
                }
            }
        }
        // The selected point stays on top even when a whole planet projects to a pixel.
        for (p, radius, tint) in dots.into_iter().rev() {
            painter.circle_filled(p, radius, tint);
        }
        for (area, pos, galley, color) in labels {
            painter.rect_filled(area, 3., Color32::from_rgba_unmultiplied(4, 12, 23, 235));
            painter.galley(pos, galley, color);
        }
        painter.rect_filled(scale_rect, 3., Color32::from_rgb(6, 13, 25));
        painter.line_segment([left, left + vec2((scale / cam.extent) as f32 * side, 0.)], (2., cyan));
        painter.text(
            left - vec2(0., 5.),
            Align2::LEFT_BOTTOM,
            format!("{} km", scale / 1000.),
            TextStyle::Body.resolve(ui.style()),
            cyan,
        );
        if let Some(i) = hit {
            let double = response.double_clicked();
            let clicked = response.clicked();
            response.on_hover_text(&self.objects[i].name);
            if double {
                self.choose(i, true, now)
            } else if clicked {
                self.query.clear();
                self.selected = Some(i)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas() -> Atlas {
        Atlas::new(parse(br#"{"starmapObjects":[
        {"guid":"a","className":"Nyx1","type":"Planet","name":{"en":"Nyx I"},"position":[10000000000,0,0],"system":"nyx"},
        {"guid":"b","className":"hidden","entityName":"PortAlias","hideInStarmap":true,"parentGuid":"a","system":"nyx","position":[0,0,0]},
        {"guid":"c","className":"Nyx1_site","name":{"en":"Landing"},"placedUnderGuid":"b","system":"nyx","position":[10000000003,4,0]},
        {"guid":"d","className":"Port","entityName":"PortAlias","name":{"en":"Landing"},"system":"pyro","position":[0,0,0]},
        {"guid":"e","className":"unplaced","name":{"en":"Nyx I"},"system":"nyx","position":null}
        ]}"#).unwrap())
    }

    #[test]
    fn star_chart_orbit_guides_follow_camera_and_switch_independently() {
        let mut a = atlas();
        a.objects[0].kind = "Star".into();
        a.objects[1].kind = "Planet".into();
        a.objects[1].pos = [10000000030., 40., 7.];
        a.navigate(Some("nyx".into()), None, 0.);
        a.camera = Camera { origin: a.objects[0].pos, extent: 200., pan: vec2(3., 9.), yaw: 0.7, pitch: 0.5 };
        let center = egui::pos2(300., 200.);
        a.om_markers = false;
        let rings = a.orbit_guides(center, 400.);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0][0], center + a.camera.project(a.objects[1].pos, 400.));
        let quarter = center + a.camera.project([9999999960., 30., 7.], 400.);
        assert!(rings[0][64].distance(quarter) < 0.001);
        a.planet_orbits = false;
        a.om_markers = true;
        assert!(a.orbit_guides(center, 400.).is_empty());
        a.planet_orbits = true;
        a.camera.extent = 10.;
        assert!(a.orbit_guides(center, 400.).is_empty());
    }

    #[test]
    fn star_chart_preview_resets_when_replanning_a_shorter_route() {
        let mut a = atlas();
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            a.route_preview(ui, 0., &[0, 1, 0]);
            a.leg = 1;
            a.route_preview(ui, 0., &[0, 1, 0]);
            assert_eq!(a.leg, 1);
            a.route_preview(ui, 0., &[0, 1]);
            assert_eq!(a.leg, 0);
        });
        frame.textures_delta.clear();
    }

    #[test]
    fn star_chart_scale_masks_clicks_but_not_visible_points() {
        for size in [vec2(480., 340.), vec2(1280., 740.)] {
            let mut a = atlas();
            let target = a.logged("Nyx1").unwrap();
            a.navigate(Some("nyx".into()), None, 0.);
            a.camera.origin = a.objects[target].pos;
            a.camera.extent = 4e9;
            let ctx = egui::Context::default();
            let mut origin = egui::Pos2::ZERO;
            let mut frame = |a: &mut Atlas, events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size + vec2(40., 40.))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        origin = ui.cursor().min;
                        a.scene(ui, size, 0., None, &[]);
                    });
                });
                out.textures_delta.clear();
                origin
            };
            let top = frame(&mut a, vec![]);
            for (x, expected) in [(size.y * 0.25 + 12., None), (size.y * 0.25 + 40., Some(target))] {
                let offset = vec2(x, size.y - 16.);
                a.camera.pan = offset - size * 0.5;
                let pos = top + offset;
                frame(&mut a, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        &mut a,
                        vec![egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        }],
                    );
                }
                assert_eq!(a.selected, expected);
            }

            // LIVE Nyx1 has no child sites. Click the label outside the tiny disk,
            // then zoom and rotate with labels off and click well away from its marker.
            a.objects.truncate(1);
            a.objects[target].children.clear();
            a.camera.pan = Vec2::ZERO;
            a.camera.extent = 1e9;
            for (labels, offset) in [(true, vec2(20., 0.)), (false, vec2(0., 0.)), (false, vec2(-50., 45.))] {
                a.labels = labels;
                a.selected = None;
                a.transition = None;
                if !labels {
                    a.camera.extent = 4e6;
                    a.camera.yaw = 0.75;
                    a.camera.pitch = 0.4;
                    a.camera.zoom(Vec2::ZERO, 80.);
                }
                let pos = top + size * 0.5 + offset;
                frame(&mut a, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        &mut a,
                        vec![egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        }],
                    );
                }
                assert_eq!(a.selected, Some(target), "labels={labels} offset={offset:?}");
            }
        }
    }
    #[test]
    fn star_chart_never_locates_an_unknown_generated_id_by_its_label() {
        let a = Atlas::new(
            parse(
                br#"{"starmapObjects":[
            {"guid":"a","className":"location_known","name":{"en":"Landing"},"system":"nyx","position":[1,2,3]}
        ]}"#,
            )
            .unwrap(),
        );
        assert_eq!(a.logged("Landing"), Some(0));
        assert_eq!(a.logged("location_other (Landing)"), None);
        assert_eq!(a.logged("location_known (Another name)"), Some(0));
    }

    #[test]
    fn star_chart_preserves_frames_and_rejects_ambiguous_log_names() {
        let mut a = atlas();
        assert_eq!(a.objects.len(), 3);
        assert_eq!(a.logged("Landing"), None);
        assert_eq!(a.logged("Nyx I"), None);
        assert_eq!(a.logged("PortAlias"), None);
        assert_eq!(a.logged(""), None);
        let site = a.logged("nyx1_site").unwrap();
        let body = a.logged("Nyx1").unwrap();
        assert_eq!(a.objects[site].parent, Some(body));
        assert_eq!(distance(a.objects[site].pos, a.objects[body].pos), 5.);
        a.choose(site, false, 0.);
        assert_eq!(a.system.as_deref(), Some("nyx"));
        assert_eq!(a.focus, Some(body));
        assert_eq!(a.selected, Some(site));
        assert_eq!(a.finish, None);
        a.choose(site, true, 1.);
        assert_eq!(a.focus, Some(site));
        a.navigate(None, None, 2.);
        assert!(a.system.is_none() && a.transition.is_none());
    }

    #[test]
    fn star_chart_coincident_endpoints_have_no_leg_but_allow_a_round_trip() {
        let mut a = atlas();
        a.start = Some(0);
        a.finish = Some(0);
        assert_eq!(a.itinerary(), vec![0]);
        a.stops = vec![0, 1, 1, 0];
        assert_eq!(a.itinerary(), vec![0, 1, 0]);
    }

    #[test]
    fn star_chart_uses_reciprocal_gates_and_never_joins_unrelated_frames() {
        let mut a = atlas();
        a.start = a.logged("Nyx1");
        a.finish = a.logged("Port");
        assert!(a.itinerary().is_empty());
        for (i, (from, to)) in
            [("nyx", "pyro"), ("pyro", "nyx"), ("pyro", "stanton"), ("stanton", "pyro")].iter().enumerate()
        {
            let row = serde_json::json!({"starmapObjects":[{"guid":i.to_string(),"className":format!("JumpPoint_{from}_{to}"),"type":"JumpPoint","system":from,"position":[1,2,3]}]});
            a.objects.extend(parse(row.to_string().as_bytes()).unwrap().objects);
        }
        a.systems.insert("stanton".into());
        a.objects[a.finish.unwrap()].system = "stanton".into();
        assert_eq!(a.itinerary(), vec![a.start.unwrap(), 3, 4, 5, 6, a.finish.unwrap()]);
        a.stops = vec![3, 3, 4, 5, 6];
        assert_eq!(a.itinerary(), vec![a.start.unwrap(), 3, 4, 5, 6, a.finish.unwrap()]);
        a.stops.clear();
        a.objects[6].key = "JumpPoint_Stanton_Pyro_Wrecksite".into();
        assert!(a.itinerary().is_empty());
    }

    #[test]
    fn star_chart_streamer_drops_log_camera_but_keeps_manual_navigation() {
        let mut a = atlas();
        let body = a.logged("Nyx1").unwrap();
        let site = a.logged("Nyx1_site").unwrap();
        a.choose(body, true, 0.);
        a.hide_logged_view();
        assert_eq!(a.focus, Some(body));
        a.visit_logged(site, 1.);
        assert!(a.transition.is_some());
        a.hide_logged_view();
        assert!(a.transition.is_none() && a.system.is_none() && a.focus.is_none() && a.selected.is_none());
        assert_eq!(a.camera.origin, [0.; 3]);
    }

    #[test]
    fn star_chart_switching_archives_discards_loaded_and_pending_data() {
        let (send, recv) = mpsc::channel();
        let job = ChartRead { events: recv, started: Instant::now(), stage: "s_atlas_opening" };
        let mut chart =
            Chart { archive: Some("LIVE".into()), atlas: Some(atlas()), jobs: vec![job], ..Default::default() };
        chart.prepare(Some("LIVE".into()), false);
        assert!(chart.atlas.is_some());
        chart.prepare(Some("PTU".into()), false);
        assert!(chart.atlas.is_none() && chart.jobs.is_empty());
        assert!(send.send(ReadEvent::Done(None)).is_err());
    }

    #[test]
    fn star_chart_zoom_keeps_a_submetre_target_under_cursor() {
        let mut c = Camera { origin: [1e11, 0., 0.], extent: 200., pan: vec2(40., -17.), ..Default::default() };
        let target = [1e11 + 0.25, 1., 2.];
        let anchor = c.project(target, 800.);
        assert_eq!(anchor, vec2(41., -21.));
        c.zoom(anchor, 90.);
        assert!((c.project(target, 800.) - anchor).length() < 0.001);
        c.pitch = std::f64::consts::FRAC_PI_2;
        assert!(c.project(target, 800.).y < anchor.y);
    }

    #[test]
    #[ignore = "requires a local LIVE archive via HOBOKIT_ATLAS_P4K"]
    fn star_chart_live_archive() {
        let game = versekit_gamedata::GameData::open_file(std::env::var("HOBOKIT_ATLAS_P4K").unwrap()).unwrap();
        let data = game.catalog_of("records/starmap/pu/").unwrap();
        let mut a = Atlas::new(parse(&data).unwrap());
        a.navigate(Some("stanton".into()), None, 0.);
        assert_eq!(a.orbit_guides(egui::Pos2::ZERO, 720.).len(), 4);
        if std::env::var_os("VERSEKIT_PICTURES").is_some() {
            let ctx = egui::Context::default();
            crate::install(&ctx);
            let image = crate::test_picture::frame(&ctx, current(), vec2(1280., 720.), 1., |ui| a.show(ui, None));
            crate::test_picture::keep(&image, "stanton.png").unwrap();
        }
        assert!(a.objects.iter().any(|o| o.kind == "Clinic"));
        assert_eq!(a.objects.iter().filter(|o| o.kind == "OM").count(), 96);
        assert!(
            a.objects
                .iter()
                .filter(|o| o.system != "nyx" && matches!(o.kind.as_str(), "Planet" | "Moon" | "Star"))
                .all(|o| flight::dimensions(o).0 > 0.)
        );
        for s in &a.systems {
            println!("{s}: {}", a.objects.iter().filter(|o| &o.system == s).count());
        }
        let nyx = a.logged("Nyx1").unwrap();
        a.choose(nyx, true, 0.);
        println!("Nyx I children: {}", a.objects[nyx].children.len());
        assert_eq!(a.system.as_deref(), Some("nyx"));
        assert!(flight::display_radius(&a.objects[nyx]) / a.camera.extent > 0.3);
        assert!(a.objects.iter().any(|o| o.system == "nyx" && o.kind == "Manmade"));
        let site = a
            .objects
            .iter()
            .position(|o| {
                o.kind.starts_with("Outpost")
                    && o.parent.is_some_and(|j| matches!(a.objects[j].kind.as_str(), "Planet" | "Moon"))
            })
            .unwrap();
        let body = a.objects[site].parent.unwrap();
        a.choose(body, true, 1.);
        assert!(a.objects[body].children.contains(&site));
        a.choose(site, true, 2.);
        assert_eq!(a.focus, Some(site));
        println!("Surface: {} -> {}", a.objects[body].name, a.objects[site].name);
        a.start = Some(nyx);
        a.finish = a.objects.iter().position(|o| o.system == "stanton" && o.kind == "Planet");
        let path = a.itinerary();
        println!("Path: {:?}", path.iter().map(|&i| &a.objects[i].name).collect::<Vec<_>>());
        assert!(path.len() >= 4);
    }

    #[test]
    fn star_chart_failed_read_waits_for_manual_retry() {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut chart = Chart::default();
        chart.prepare(Some("missing.p4k".into()), false);
        let (send, events) = mpsc::channel();
        chart.track_read(events);
        send.send(ReadEvent::Done(None)).unwrap();
        for _ in 0..2 {
            ctx.run_ui(Default::default(), |ui| chart.show(ui, None)).textures_delta.clear();
            assert!(chart.failed && chart.jobs.is_empty() && chart.readers.is_empty());
        }
    }

    #[test]
    fn star_chart_first_read_can_succeed_after_retry_failed() {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut chart = Chart::default();
        chart.prepare(Some("LIVE".into()), false);
        let (first, events) = mpsc::channel();
        chart.track_read(events);
        chart.jobs[0].started -= SLOW_READ;
        let (retry, events) = mpsc::channel();
        chart.track_read(events);
        retry.send(ReadEvent::Done(None)).unwrap();
        ctx.run_ui(Default::default(), |ui| chart.show(ui, None)).textures_delta.clear();
        assert!(chart.atlas.is_none());
        let data = parse(br#"{"starmapObjects":[{"guid":"a","className":"Nyx1","position":[1,0,0],"system":"nyx"}]}"#);
        first.send(ReadEvent::Done(data)).unwrap();
        ctx.run_ui(Default::default(), |ui| chart.show(ui, None)).textures_delta.clear();
        assert!(chart.atlas.is_some() && chart.jobs.is_empty() && !chart.failed);
    }

    #[test]
    fn star_chart_archive_change_cancels_wait_before_open() {
        let mut chart = Chart::default();
        let (send, events) = mpsc::channel();
        chart.track_read(events);
        let chart = std::cell::RefCell::new(chart);
        let checks = std::cell::Cell::new(0);
        let access = || {
            checks.set(checks.get() + 1);
            assert!(checks.get() <= 2);
            let result = report_access(&send, Some(WaitReason::GameRunning));
            chart.borrow_mut().prepare(Some("other.p4k".into()), false);
            result
        };
        // An attempted open of this non-archive would return an error.
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let game = versekit_gamedata::GameData::open_file_until_cancelled(&file, &access, Duration::ZERO).unwrap();
        assert!(game.is_none());
        assert_eq!(checks.get(), 2);
        assert_eq!(report_access(&send, None), None);
    }

    #[test]
    fn star_chart_slow_reader_offers_retry_and_still_accepts_late_data() {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut chart = Chart::default();
        chart.prepare(Some("Data.p4k".into()), false);
        let (send, events) = mpsc::channel();
        chart.jobs.push(ChartRead { events, started: Instant::now() - SLOW_READ, stage: "s_atlas_opening" });
        let visible = |chart: &mut Chart, key| {
            let mut out = ctx.run_ui(Default::default(), |ui| chart.show(ui, None));
            out.textures_delta.clear();
            out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(label) if label.galley.text() == t(key)))
        };
        for reason in [WaitReason::GameRunning, WaitReason::LauncherPatching] {
            send.send(ReadEvent::Access(Some(reason))).unwrap();
            assert!(!visible(&mut chart, "s_atlas_retry"));
            assert_eq!(
                chart.jobs[0].stage,
                if reason == WaitReason::GameRunning { "s_ak_wartet" } else { "s_atlas_patching" }
            );
        }
        send.send(ReadEvent::Catalog).unwrap();
        assert!(visible(&mut chart, "s_atlas_retry"));
        let (_pending, retry) = mpsc::channel();
        chart.track_read(retry);
        chart.jobs.last_mut().unwrap().started -= SLOW_READ;
        let mut blockers = vec![];
        for _ in 0..2 {
            let (unblock, wait) = mpsc::channel::<()>();
            blockers.push(unblock);
            chart.readers.push(std::thread::spawn(move || {
                let _ = wait.recv();
            }));
        }
        assert!(visible(&mut chart, "s_atlas_busy"));
        assert!(!visible(&mut chart, "s_atlas_retry"));
        drop(blockers);
        let data = parse(br#"{"starmapObjects":[{"guid":"a","className":"Nyx1","position":[1,0,0],"system":"nyx"}]}"#);
        send.send(ReadEvent::Done(data)).unwrap();
        assert!(visible(&mut chart, "s_atlas_overview"));
    }

    #[test]
    #[ignore = "requires a local LIVE archive via HOBOKIT_ATLAS_P4K"]
    fn star_chart_live_auto_load_to_overview() {
        use super::super::ContestedState;
        let archive = std::env::var("HOBOKIT_ATLAS_P4K").unwrap();
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut state = ContestedState::default();
        let frame = |state: &mut ContestedState| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    state.prepare_chart(Some(archive.clone()), false);
                    state.show_chart(ui);
                });
            });
            out.textures_delta.clear();
            out.shapes
        };
        frame(&mut state);
        assert_eq!(state.chart.jobs.len(), 1, "opening the page must start exactly one reader");
        let start = std::time::Instant::now();
        while !state.chart.jobs.is_empty() {
            assert!(start.elapsed().as_secs() < 90, "reader still busy after 90 seconds");
            std::thread::sleep(std::time::Duration::from_millis(100));
            frame(&mut state);
        }
        assert!(state.chart.atlas.as_ref().is_some_and(|a| !a.systems.is_empty()));
        assert!(
            frame(&mut state).iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(label) if label.galley.text() == t("s_atlas_overview"))
            })
        );
        assert!(state.chart.jobs.is_empty(), "a loaded chart must not start another read");
    }

    #[test]
    fn star_chart_renders_overview_and_selected_site() {
        let mut a = atlas();
        let ctx = egui::Context::default();
        crate::install(&ctx);
        for selected in [None, a.logged("Nyx1_site")] {
            if let Some(i) = selected {
                a.choose(i, false, 0.)
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(920., 720.))),
                ..Default::default()
            };
            let mut max_x = 0.;
            let mut output = ctx.run_ui(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    a.show(ui, Some("Nyx1_site"));
                    max_x = ui.min_rect().right();
                });
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert!(max_x <= 920., "sidebar overflow: {max_x}");
        }
    }
}
