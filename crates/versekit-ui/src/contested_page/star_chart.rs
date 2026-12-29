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
mod panel;
mod places;
mod planner;
mod position;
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

#[derive(Deserialize, serde::Serialize)]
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

#[derive(Deserialize, serde::Serialize)]
struct Name {
    en: Option<String>,
}

struct Object {
    system: String,
    name: String,
    key: String,
    entity: Option<String>,
    kind: String,
    pos: [f64; 3],
    parent: Option<usize>,
    children: Vec<usize>,
    search: String,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

type Drives = HashMap<String, (f64, f64)>;

#[derive(serde::Serialize, Deserialize)]
struct CachedChart {
    stamp: String,
    catalog: Catalog,
    drives: Drives,
}

const CACHE_LIMIT: u64 = 16 * 1024 * 1024;

impl CachedChart {
    fn save(&self, cache: &str, valid: impl FnOnce() -> bool) {
        use versekit_core::jsonio::{Newline, write_text_atomic};
        static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let Ok(json) = serde_json::to_string(self) else { return };
        if json.len() as u64 > CACHE_LIMIT {
            return;
        }
        let Ok(_guard) = WRITER.lock() else { return };
        // A retry can finish profile discovery before the original reader.
        if self.drives.is_empty() && Self::load(cache, &self.stamp).is_some() {
            return;
        }
        if valid() {
            let _ = write_text_atomic(cache, &json, Newline::Keep);
        }
    }

    fn load(path: &str, stamp: &str) -> Option<(CatalogData, Catalog)> {
        if std::fs::metadata(path).ok()?.len() > CACHE_LIMIT {
            return None;
        }
        Self::decode(&std::fs::read(path).ok()?, stamp)
    }

    fn decode(bytes: &[u8], stamp: &str) -> Option<(CatalogData, Catalog)> {
        let saved: Self = serde_json::from_slice(bytes).ok()?;
        if saved.stamp != stamp {
            return None;
        }
        let mut data = index_catalog(&saved.catalog)?;
        data.stamp = Some(saved.stamp);
        data.drives = saved.drives;
        Some((data, saved.catalog))
    }
}

struct CatalogData {
    drives: Drives,
    stamp: Option<String>,
    pending: Option<Receiver<Option<Drives>>>,
    objects: Vec<Object>,
    aliases: HashMap<String, Option<usize>>,
}

#[derive(Deserialize, serde::Serialize)]
struct Catalog {
    #[serde(rename = "starmapObjects")]
    objects: Vec<Record>,
}

#[cfg(test)]
fn parse(bytes: &[u8]) -> Option<CatalogData> {
    index_catalog(&serde_json::from_slice(bytes).ok()?)
}

fn index_catalog(raw: &Catalog) -> Option<CatalogData> {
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
        let search =
            format!("{system} {name} {} {}", r.class_name, r.entity_name.as_deref().unwrap_or_default()).to_lowercase();
        objects.push(Object {
            system,
            name,
            key: r.class_name.clone(),
            entity: r.entity_name.clone(),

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
    (!objects.is_empty()).then_some(CatalogData { objects, aliases, drives: Drives::new(), stamp: None, pending: None })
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
    pub(super) location: versekit_core::telemetry::ChartLocation,
    streamer: bool,
    ship: Option<String>,
    archive: Option<String>,
    jobs: Vec<ChartRead>,
    readers: Vec<std::thread::JoinHandle<()>>,
    failed: bool,
    atlas: Option<Atlas>,
    last_frame: Option<u64>,
    check: Option<Receiver<bool>>,
    checked: Option<Instant>,
    lifetime: std::sync::Arc<()>,
}

impl Chart {
    pub(super) fn set_ship(&mut self, read: impl FnOnce() -> Option<String>) {
        self.ship = if self.atlas.as_ref().is_some_and(|a| a.route && a.start.is_some() && a.finish.is_some()) {
            read()
        } else {
            None
        };
    }

    fn track_read(&mut self, events: Receiver<ReadEvent>) {
        self.jobs.push(ChartRead { events, started: Instant::now(), stage: "s_atlas_opening" });
        self.failed = false;
    }

    pub(super) fn prepare(&mut self, archive: Option<String>, streamer: bool) {
        if archive != self.archive {
            *self = Self { archive, readers: std::mem::take(&mut self.readers), ..Default::default() };
        }
        self.set_streamer(streamer);
    }

    pub(super) fn set_streamer(&mut self, streamer: bool) {
        if streamer && !self.streamer {
            self.location = Default::default();
            self.ship = None;
            if let Some(atlas) = &mut self.atlas {
                atlas.enter_streamer();
            }
        }
        self.streamer = streamer;
    }

    pub(super) fn show(&mut self, ui: &mut Ui, key: Option<&str>) {
        // A blocked P4K read cannot be interrupted. Allow one replacement, even across archive changes.
        self.readers.retain(|reader| !reader.is_finished());
        // Revalidate on re-entry and during a long visit, always off the UI thread.
        let frame = ui.ctx().cumulative_frame_nr();
        let reopened = self.last_frame.replace(frame).is_some_and(|last| frame > last + 1);
        if (reopened || self.checked.is_some_and(|at| at.elapsed() >= archive_lock::POLL))
            && self.check.is_none()
            && let Some(atlas) = &self.atlas
            && let Some(file) = self.archive.clone()
        {
            let stamp = atlas.stamp.clone();
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::channel();
            self.checked = Some(Instant::now());
            self.check = Some(rx);
            std::thread::spawn(move || {
                let current = versekit_gamedata::quality_goods::archive_stamp(std::path::Path::new(&file));
                let _ = tx.send(current == stamp);
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.check {
            match rx.try_recv() {
                Ok(false) => {
                    self.atlas = None;
                    self.lifetime = Default::default();
                    self.check = None;
                }
                Ok(true) | Err(TryRecvError::Disconnected) => self.check = None,
                Err(TryRecvError::Empty) => {}
            }
        }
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
                        self.atlas.get_or_insert_with(|| {
                            let mut atlas = Atlas::new(data);
                            atlas.surfaces.archive.clone_from(&self.archive);
                            self.checked = Some(Instant::now());
                            atlas
                        });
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
            ui.ctx().request_repaint_after(archive_lock::POLL);
            atlas.surfaces.preparing = !self.readers.is_empty();
            atlas.ship.clone_from(&self.ship);
            if let Some(rx) = &atlas.pending {
                match rx.try_recv() {
                    Ok(None) => {
                        self.atlas = None;
                        self.lifetime = Default::default();
                        ui.ctx().request_repaint();
                        return;
                    }
                    Ok(Some(drives)) => {
                        atlas.drives = drives;
                        atlas.pending = None;
                    }
                    Err(TryRecvError::Disconnected) => atlas.pending = None,
                    Err(TryRecvError::Empty) => {}
                }
            }
            atlas.position_input(ui, &self.location, self.streamer);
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
            let lifetime = std::sync::Arc::downgrade(&self.lifetime);
            let started = std::thread::Builder::new().name("star-chart".into()).spawn_with_language(move || {
                let paths = versekit_core::paths::global();
                let file = std::path::Path::new(&file);
                use versekit_gamedata::quality_goods::archive_stamp;
                let cache = paths.app_file("star-chart-v1.json");
                let stamp = archive_stamp(file);
                let cached = stamp.as_deref().and_then(|id| CachedChart::load(&cache, id));
                let loaded = if let Some((data, catalog)) = cached {
                    if !data.drives.is_empty()
                        && let Some(data_stamp) = stamp.as_deref()
                    {
                        let _ = send.send(ReadEvent::Done(Some(data)));
                        ctx.request_repaint();
                        surface::live::prepare(file, &catalog, None, data_stamp, || lifetime.upgrade().is_some());
                        return;
                    }
                    Some((None, catalog, data, stamp))
                } else {
                    let ready = || report_access(&send, archive_lock::archive_wait_reason(paths, file));
                    versekit_gamedata::GameData::open_file_until_cancelled(file, &ready, archive_lock::POLL)
                        .ok()
                        .flatten()
                        .and_then(|game| {
                            send.send(ReadEvent::Catalog).ok()?;
                            let before = archive_stamp(file);
                            let bytes = game.catalog_of("records/starmap/pu/").ok()?;
                            send.send(ReadEvent::Parsing).ok()?;
                            let catalog = serde_json::from_slice(&bytes).ok()?;
                            let data = index_catalog(&catalog)?;
                            Some((Some(game), catalog, data, before))
                        })
                };
                let Some((game, catalog, mut data, before)) = loaded else {
                    let _ = send.send(ReadEvent::Done(None));
                    ctx.request_repaint();
                    return;
                };
                let (tx, rx) = mpsc::channel();
                data.stamp = before.clone();
                data.pending = Some(rx);
                if send.send(ReadEvent::Done(Some(data))).is_err() {
                    return;
                }
                ctx.request_repaint();
                let mut snapshot = before.clone().map(|stamp| CachedChart { stamp, catalog, drives: Drives::new() });
                let unchanged = || lifetime.upgrade().is_some() && archive_stamp(file) == before;
                if game.is_some()
                    && let Some(chart) = &snapshot
                {
                    chart.save(&cache, unchanged);
                }
                // A game launch can block access between catalog and profile reads.
                let ready = || {
                    unchanged().then_some(())?;
                    Some(archive_lock::archive_wait_reason(paths, file).is_none())
                };
                let game = game.filter(|_| ready() == Some(true)).or_else(|| {
                    versekit_gamedata::GameData::open_file_until_cancelled(file, &ready, archive_lock::POLL)
                        .ok()
                        .flatten()
                });
                if before != archive_stamp(file) {
                    let _ = tx.send(None);
                    ctx.request_repaint();
                    return;
                }
                let drives = game.as_ref().and_then(|game| game.chart_drives().ok()).unwrap_or_default();
                let valid = before == archive_stamp(file);
                let delivered = tx.send(valid.then(|| drives.clone())).is_ok();
                ctx.request_repaint();
                if delivered
                    && valid
                    && !drives.is_empty()
                    && let Some(chart) = &mut snapshot
                {
                    chart.drives = drives;
                    chart.save(&cache, unchanged);
                }
                if delivered
                    && valid
                    && let Some(chart) = snapshot
                {
                    surface::live::prepare(file, &chart.catalog, game, &chart.stamp, || lifetime.upgrade().is_some());
                }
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

#[derive(Default)]
struct Plan {
    start: Option<usize>,
    finish: Option<usize>,
    stops: Vec<usize>,
    avoid: BTreeSet<usize>,
    path: std::sync::Arc<[usize]>,
    blocks: Vec<Option<usize>>,
    qt_gm: Option<f64>,
    excluded: String,
    chain: String,
    missing: Option<(usize, usize)>,
}

type SearchKey = (String, Option<String>, Option<usize>, bool, bool);

struct Atlas {
    range_gm: String,
    ship: Option<String>,
    drives: Drives,
    stamp: Option<String>,
    pending: Option<Receiver<Option<Drives>>>,
    plan: Plan,
    nearby: Vec<usize>,
    search_key: Option<SearchKey>,
    results: Vec<usize>,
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
    position: Option<usize>,
    manual: bool,
    snapshot: Option<(usize, Instant)>,
    paste_error: bool,
    menu_target: Option<usize>,
    from_log: bool,
    return_system: Option<String>,
    overview_zoom: f32,
    overview_pan: Vec2,
    aliases: HashMap<String, Option<usize>>,
}

impl Atlas {
    fn new(CatalogData { objects, aliases, drives, stamp, pending }: CatalogData) -> Self {
        let systems = objects.iter().map(|o| o.system.clone()).collect();
        Self {
            range_gm: String::new(),
            surfaces: surface::Cache::new(stamp.clone()),
            drives,
            stamp,
            pending,
            ship: None,
            plan: Plan::default(),
            nearby: vec![],
            search_key: None,
            results: vec![],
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
            position: None,
            manual: false,
            snapshot: None,
            paste_error: false,
            menu_target: None,
            from_log: false,
            return_system: None,
            overview_zoom: 1.,
            overview_pan: Vec2::ZERO,
            aliases,
        }
    }

    fn system_radius(&self) -> f64 {
        self.objects
            .iter()
            .filter(|o| Some(&o.system) == self.system.as_ref())
            .map(|o| distance([0.; 3], o.pos))
            .fold(1e6, f64::max)
    }

    fn zoom_scene(&mut self, cursor: Vec2, side: f32, scroll: f32) -> bool {
        let anchor = self.selected.map_or(cursor, |i| self.camera.project(self.objects[i].pos, side));
        self.camera.zoom(anchor, scroll);
        if scroll < 0. && self.system.is_some() && self.camera.extent > self.system_radius() * 2.35 {
            self.return_system = self.system.take();
            self.selected = None;
            self.focus = None;
            self.nearby.clear();
            self.transition = None;
            return true;
        }
        false
    }

    fn return_to_system(&mut self, now: f64) {
        if let Some(system) = self.return_system.take() {
            let query = std::mem::take(&mut self.query);
            let logged = self.from_log;
            self.navigate(Some(system), None, now);
            self.from_log = logged;
            self.query = query;
        }
    }

    fn navigate(&mut self, system: Option<String>, focus: Option<usize>, now: f64) {
        self.return_system = None;
        self.overview_zoom = 1.;
        self.overview_pan = Vec2::ZERO;
        let same = system == self.system;
        if !same || system.is_none() {
            self.from_log = false;
        }
        self.system = system;
        self.focus = focus;
        self.selected = focus;
        self.query.clear();
        self.nearby.clear();
        let origin = focus.map_or([0.; 3], |i| self.objects[i].pos);
        let radius = if let Some(i) = focus {
            let radius = flight::display_radius(&self.objects[i]);
            if radius > 0. {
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
            self.system_radius()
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
                if let (Some(exit), Some(entry)) = (self.gate(from, to), self.gate(to, from))
                    && !self.avoid.contains(&exit)
                    && !self.avoid.contains(&entry)
                {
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
            self.return_system = None;
            self.system = None;
            self.selected = None;
            self.focus = None;
            self.nearby.clear();
            self.camera = Camera::default();
            self.transition = None;
            self.from_log = false;
        }
    }

    fn show(&mut self, ui: &mut Ui, key: Option<&str>) {
        let now = ui.input(|i| i.time);
        let logged = self.position.or_else(|| key.and_then(|k| self.logged(k)));
        ui.horizontal_wrapped(|ui| {
            panel::controls(ui);
            if ui
                .add(
                    egui::Button::new(egui::RichText::new(t("s_atlas_overview")).strong().color(panel::CYAN))
                        .selected(self.system.is_none()),
                )
                .clicked()
            {
                self.navigate(None, None, now)
            }
            if let Some(system) = self.system.clone() {
                if ui.add(egui::Button::new(t("s_atlas_back"))).clicked() {
                    if let Some(i) = self.focus {
                        self.navigate(Some(system.clone()), self.objects[i].parent, now)
                    } else {
                        self.navigate(None, None, now)
                    }
                }
                ui.colored_label(panel::CYAN, system.to_uppercase());
                if let Some(i) = self.focus
                    && ui.link(format!("› {}", self.objects[i].name)).clicked()
                {
                    self.choose(i, true, now);
                }
                if ui.add(egui::Button::new(t("s_atlas_reset"))).clicked() {
                    let selected = self.selected;
                    self.navigate(self.system.clone(), self.focus, now);
                    self.selected = selected;
                }
            }
            if let Some(system) = &self.return_system
                && ui.button(format!("← {}", system.to_uppercase())).clicked()
            {
                self.return_to_system(now);
            }
            ui.menu_button(t("s_atlas_layers"), |ui| {
                ui.spacing_mut().interact_size.y = 32.;
                ui.checkbox(&mut self.labels, t("s_atlas_labels"));
                ui.checkbox(&mut self.markers, t("s_atlas_marker"));
                ui.checkbox(&mut self.stations, t("s_atlas_stations"));
                ui.checkbox(&mut self.outposts, t("s_atlas_outposts"));
                ui.checkbox(&mut self.planet_orbits, t("s_atlas_orbits")).on_hover_text(t("s_atlas_orbits_hint"));
                ui.checkbox(&mut self.om_markers, "OM");
                ui.checkbox(&mut self.clinics, t("s_atlas_clinics"));
                ui.checkbox(&mut self.route, t("s_atlas_route"));
            });
            if self.focus.is_some() {
                for (caption, angle) in [("← 15°", -15_f64), ("15° →", 15.)] {
                    if ui.add_sized([78., 44.], egui::Button::new(caption)).clicked() {
                        self.turn(angle.to_radians());
                    }
                }
            }
        });
        if self.position.is_some() || key.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.player,
                    t(if self.snapshot.is_some() {
                        "s_atlas_snapshot"
                    } else if self.position.is_some() {
                        "s_atlas_live"
                    } else {
                        "s_atlas_last"
                    }),
                );
                if let Some(i) = logged {
                    if ui.button(&self.objects[i].name).clicked() {
                        self.visit_logged(i, now)
                    }
                } else {
                    ui.label(key.unwrap_or_default());
                }
            });
        }
        let path = if self.route { self.planned() } else { Default::default() };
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
        let player = logged.filter(|_| self.player);
        let gap = ui.spacing().item_spacing.x;
        let wide = width >= 1120.;
        let compact = width < 680.;
        let rail = (width * 0.21).clamp(250., 420.);
        let right = if compact { width } else { (width * 0.3).clamp(312., 446.) };
        let left = if wide { rail + gap } else { 0. };
        let scene_width = if compact { width } else { width - left - right - gap };
        let scene_height = if compact { height.clamp(250., 400.) } else { height };
        ui.horizontal_top(|ui| {
            if wide {
                ui.allocate_ui_with_layout(vec2(rail, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(rail);
                    self.places(ui, height, now);
                });
            }
            ui.vertical(|ui| {
                ui.set_width(scene_width);
                if compact {
                    self.places(ui, 210., now);
                }
                let size = vec2(scene_width, scene_height);
                if self.system.is_none() {
                    self.overview(ui, size, now, player);
                } else {
                    self.scene(ui, size, now, player, &path);
                }
                if compact {
                    self.details(ui, now, 460.);
                }
            });
            if !compact {
                ui.allocate_ui_with_layout(vec2(right, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(right);
                    if !wide {
                        self.places(ui, height * 0.45, now);
                    }
                    self.details(ui, now, if wide { height } else { height * 0.55 });
                });
            }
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

    fn sync_preview(&mut self, path: &[usize]) {
        if self.preview != path {
            self.preview.clear();
            self.preview.extend_from_slice(path);
            self.leg = 0;
        }
    }

    fn route_preview(&mut self, ui: &mut Ui, now: f64, path: &[usize]) {
        self.sync_preview(path);
        if path.len() < 2 {
            if let [marker] = path
                && self.uses_auto_om(path)
            {
                if ui.button(format!("{} · {}", t("s_atlas_same_om"), self.objects[*marker].name)).clicked() {
                    self.choose(*marker, true, now);
                }
                return;
            }
            if let Some((from, dest)) = self.plan.missing {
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
            let (a, b) = (path[self.leg], path[self.leg + 1]);
            if ui.add_enabled(self.leg > 0, egui::Button::new(t("s_atlas_prev"))).clicked() {
                self.leg -= 1;
                self.choose(a, true, now);
            }
            let inspecting = self.focus == Some(b) && self.selected == Some(b) && self.query.is_empty();
            if !inspecting {
                if ui.add(egui::Button::new(t("s_atlas_show_leg")).selected(true)).clicked() {
                    self.choose(b, true, now);
                }
            } else if self.leg + 1 < count && ui.add(egui::Button::new(t("s_atlas_next")).selected(true)).clicked() {
                self.leg += 1;
                self.choose(path[self.leg + 1], true, now);
            }
        });
    }

    fn card(&mut self, ui: &mut Ui, now: f64) {
        if let Some(i) = self.selected {
            self.target_panel(ui, i, now);
            self.flight_controls(ui, i, now);
        }
        if self.route && (self.start.is_some() || self.finish.is_some() || !self.stops.is_empty()) {
            self.route_panel(ui, now);
        }
        if self.markers && !self.pins.is_empty() {
            ui.separator();
            ui.strong(t("s_atlas_marker"));
            for i in self.pins.clone() {
                if ui.button(&self.objects[i].name).clicked() {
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
        let (anchor, scroll, pan) = visual::camera_input(ui, &response);
        let delta = pan.unwrap_or_else(|| response.drag_delta());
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
        if scroll != 0. && self.zoom_scene(anchor, side, scroll) {
            ui.ctx().request_repaint();
            return;
        }
        let cam = &mut self.camera;
        if pan.is_some() {
            cam.pan += delta;
        } else if response.dragged_by(PointerButton::Secondary)
            || (response.dragged_by(PointerButton::Primary) && self.focus.is_some() && !ui.input(|i| i.modifiers.shift))
        {
            cam.yaw += f64::from(delta.x) * 0.008;
            cam.pitch = (cam.pitch + f64::from(delta.y) * 0.008).clamp(-1.57, 1.57);
        } else {
            cam.pan += delta
        }
        let cyan = Color32::from_rgb(99, 216, 248);
        let amber = Color32::from_rgb(255, 195, 94);
        visual::sky(&painter, rect);
        visual::focus_outline(ui, &response);
        for ring in self.orbit_guides(center, side) {
            painter.add(egui::Shape::closed_line(ring, (1.6, Color32::from_rgba_unmultiplied(105, 198, 234, 205))));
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
                if Some(&o.system) != self.system.as_ref() || self.surfaces.missing(&o.name) {
                    return false;
                }
                let radius = (flight::display_radius(o) / cam.extent) as f32 * side;
                radius >= 28.
                    && (o.kind != "Star" || radius <= side * 4.)
                    && rect.distance_to_pos(center + cam.project(o.pos, side)) <= radius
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
        if let Some(i) = self.focus
            && self.objects[i].kind == "Manmade"
            && here(i)
            && cam.extent < 100_000.
        {
            visual::habitat(&painter, project(i), cam, side * (1200. / cam.extent as f32).min(0.4));
        }
        for (index, leg) in path.windows(2).enumerate() {
            if here(leg[0]) && here(leg[1]) {
                let color =
                    if self.plan.blocks.get(index).is_some_and(Option::is_some) { Color32::LIGHT_RED } else { amber };
                painter.line_segment([project(leg[0]), project(leg[1])], (1.5, color));
            }
        }
        let mut buckets: [Vec<_>; 28] = std::array::from_fn(|_| Vec::new());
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
            let rank = match o.kind.as_str() {
                "Planet" | "Star" => 3,
                "OM" | "JumpPoint" => 2,
                "Moon" | "LandingZone" => 1,
                _ => 0,
            };
            buckets[priority * 4 + rank].push((priority, i, point));
        }
        let points = buckets.into_iter().rev().flatten().collect::<Vec<_>>();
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
        let mut names = BTreeSet::new();
        let mut hit = pointer.and(globe_hit);
        let mut nearest = 12.;
        let mut nearby = Vec::new();
        let mut on_label = false;
        for (priority, i, p) in points {
            if scale_rect.contains(p) {
                continue;
            }
            let d = pointer.map_or(f32::MAX, |m| m.distance(p));
            if d < 12. && response.clicked() {
                nearby.push(i);
            }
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
            if player == Some(i) {
                painter.circle_stroke(p, 14., (2., Color32::LIGHT_GREEN));
                painter.line_segment([p - vec2(0., 20.), p - vec2(0., 11.)], (2., Color32::LIGHT_GREEN));
            }
            if priority >= 3 {
                painter.circle_stroke(p, 9., (1.5, tint));
            }
            if self.objects[i].kind == "Star" && cam.extent > 1e10 {
                visual::sun(&painter, p, 12., amber);
            } else if self.objects[i].kind == "Planet" && cam.extent > 1e10 {
                let icon = match self.objects[i].name.as_str() {
                    "Hurston" | "ArcCorp" => Color32::from_rgb(240, 166, 107),
                    "microTech" | "Bloom" => Color32::from_rgb(120, 225, 222),
                    _ => Color32::from_rgb(148, 185, 246),
                };
                visual::disk(&painter, p, 10., icon);
                painter.circle_stroke(p, 10., (1., tint));
            } else {
                dots.push((p, radius, tint));
            }
            if self.labels
                && labels.len() < 48
                && (priority >= 1 || self.objects[i].kind == "Planet" || cam.extent < 1e8)
            {
                let o = &self.objects[i];
                let color = tint;
                let label = if o.kind == "OM" && self.focus == o.parent {
                    o.name.rsplit_once(" · ").map_or_else(|| o.name.clone(), |(_, om)| om.to_owned())
                } else {
                    o.name.clone()
                };
                if names.contains(&label) {
                    continue;
                }
                let style = if priority >= 3 || o.kind == "Planet" { TextStyle::Heading } else { TextStyle::Body };
                let mut font = style.resolve(ui.style());
                font.size = font.size.max(if side > 800. { 18. } else { 14. });
                let galley = painter.layout_no_wrap(label.clone(), font, color);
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
                    names.insert(label);
                    labels.push((area, p + offset, galley, color));

                    if pointer.is_some_and(|m| area.contains(m)) {
                        hit = Some(i);
                        nearest = 0.;
                        on_label = true;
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
        if response.secondary_clicked() {
            self.menu_target = hit;
        }
        if let Some(i) = self.menu_target {
            if let Some(start) = panel::endpoint_menu(&response, &self.objects[i].name) {
                self.endpoint(i, start);
            }
            if !response.context_menu_opened() {
                self.menu_target = None;
            }
        }
        if let Some(i) = hit {
            let double = response.double_clicked();
            let clicked = response.clicked();
            response.on_hover_text(&self.objects[i].name);
            if clicked && !on_label && nearby.len() > 1 {
                self.selected = None;
                if double && let Some(p) = pointer {
                    self.transition = None;
                    self.camera.zoom(p - center, 350.);
                }
                self.nearby = nearby;
            } else if double {
                self.choose(i, true, now)
            } else if clicked {
                self.nearby.clear();
                self.query.clear();
                self.selected = Some(i)
            }
        } else if response.clicked() && pointer.is_some_and(|p| !scale_rect.contains(p)) {
            self.selected = None;
            self.nearby.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_chart_cache_reindexes_only_the_matching_archive() {
        let catalog: Catalog = serde_json::from_str(
            r#"{"starmapObjects":[
            {"guid":"a","className":"Port_A","type":"Manmade","system":"a","position":[1,2,3]}
        ]}"#,
        )
        .unwrap();
        let drives = Drives::from([("ship".into(), (1., 0.02))]);
        let encoded = serde_json::to_vec(&CachedChart { stamp: "123:456".into(), catalog, drives }).unwrap();
        assert!(CachedChart::decode(&encoded, "123:457").is_none());
        assert!(CachedChart::decode(&encoded[..8], "123:456").is_none());
        let (data, _) = CachedChart::decode(&encoded, "123:456").unwrap();
        assert_eq!(data.drives["ship"], (1., 0.02));
        assert_eq!(data.objects[0].pos, [1., 2., 3.]);
    }

    #[test]
    fn star_chart_catalog_survives_wait_and_late_retry_keeps_profiles() {
        let path = std::env::temp_dir().join(format!("versekit-atlas-{}.json", versekit_core::testdir::run_tag()));
        let cache = path.to_str().unwrap();
        let catalog = serde_json::from_str(r#"{"starmapObjects":[{"guid":"a","className":"Port_A","type":"Manmade","system":"a","position":[1,2,3]}]}"#).unwrap();
        let mut chart = CachedChart { stamp: "123".into(), catalog, drives: Drives::new() };
        chart.save(cache, || true);
        let (data, _) = CachedChart::load(cache, "123").unwrap();
        assert_eq!(data.objects.len(), 1);
        assert!(data.drives.is_empty());
        chart.drives.insert("ship".into(), (1., 0.02));
        chart.save(cache, || true);
        chart.drives.clear();
        chart.save(cache, || true);
        assert_eq!(CachedChart::load(cache, "123").unwrap().0.drives["ship"], (1., 0.02));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn star_chart_fuel_ignores_gate_frames_and_invalidates_on_change() {
        let mut a = Atlas::new(
            parse(
                br#"{"starmapObjects":[
        {"guid":"a","className":"Port_A","type":"Manmade","system":"a","position":[0,0,0]},
        {"guid":"b","className":"JumpPoint_a_b","type":"JumpPoint","system":"a","position":[1000000000,0,0]},
        {"guid":"c","className":"JumpPoint_b_a","type":"JumpPoint","system":"b","position":[9000000000,0,0]},
        {"guid":"d","className":"Port_B","type":"Manmade","system":"b","position":[12000000000,0,0]}
        ]}"#,
            )
            .unwrap(),
        );
        a.start = a.logged("Port_A");
        a.finish = a.logged("Port_B");
        let path = a.planned();
        assert_eq!(path.len(), 4);
        assert_eq!(a.plan.qt_gm, Some(4.));
        a.range_gm = "16,0".into();
        assert_eq!(a.manual_percent(), Some(25.));
        a.range_gm = "0".into();
        assert!(a.manual_percent().is_none());
        a.range_gm.clear();
        assert!(a.fuel().is_none());
        a.drives.insert("test".into(), (2., 0.125));
        a.ship = Some("test".into());
        assert_eq!(a.fuel(), Some((0.5, 25.)));
        a.ship = Some("unknown".into());
        assert!(a.fuel().is_none());
        assert!(std::sync::Arc::ptr_eq(&path, &a.planned()));
        let start = a.start.unwrap();
        for kind in ["LandingZone", "Outpost", "Clinic"] {
            a.objects[start].kind = kind.into();
            a.plan = Plan::default();
            a.planned();
            assert_eq!(a.plan.qt_gm, Some(3.));
            assert_eq!(a.plan.excluded, "1");
        }
        a.avoid.insert(path[1]);
        assert!(a.planned().is_empty());
        assert!(a.plan.qt_gm.is_none());
    }

    #[test]
    fn star_chart_search_shows_name_and_parent_on_separate_lines() {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut a = atlas();
        a.query = "landing nyx".into();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(240.);
            a.places(ui, 300., 0.);
        });
        out.textures_delta.clear();
        let position = |name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(label) if label.galley.text() == name => Some(label.pos),
                    _ => None,
                })
                .unwrap()
        };
        let name = position("Landing");
        let detail = position(&format!("{} · Nyx I", t("s_atlas_location")));
        assert_eq!(name.x, detail.x);
        assert!(name.y < detail.y);
    }

    #[test]
    fn star_chart_zoom_out_crosses_system_boundary_and_returns() {
        let mut a = atlas();
        a.navigate(Some("nyx".to_owned()), None, 0.);
        a.start = a.logged("Nyx1_site");
        a.finish = a.logged("Port");
        a.query = "Port".into();
        assert!(!a.zoom_scene(Vec2::ZERO, 500., 0.));
        assert!(!a.zoom_scene(Vec2::ZERO, 500., 100.));
        assert!(!a.zoom_scene(Vec2::ZERO, 500., -90.));
        assert!(a.zoom_scene(Vec2::ZERO, 500., -20.));
        assert!(a.system.is_none());
        assert_eq!(a.query, "Port");
        a.return_to_system(1.);
        assert_eq!(a.system.as_deref(), Some("nyx"));
        assert_eq!(a.query, "Port");
        assert_eq!(a.start, a.logged("Nyx1_site"));
        assert_eq!(a.finish, a.logged("Port"));
    }

    #[test]
    fn star_chart_word_matches_beat_transport_and_aliases() {
        let mut a = atlas();
        for (o, name) in a.objects.iter_mut().zip(["Lazarus Transport", "Port Tressler", "Portside"]) {
            o.name = name.into();
            o.search = name.to_lowercase();
        }
        a.query = "pOrT".into();
        a.update_results();
        assert_eq!(&a.results[..3], &[1, 2, 0]);
    }

    fn input_frame(a: &mut Atlas, ctx: &egui::Context, events: Vec<egui::Event>) {
        let size = vec2(800., 600.);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            if a.system.is_some() {
                a.scene(ui, size, 0., None, &[]);
            } else {
                a.overview(ui, size, 0., None);
            }
        })
        .textures_delta
        .clear();
    }

    fn wheel(a: &mut Atlas, ctx: &egui::Context, pos: egui::Pos2) {
        input_frame(a, ctx, vec![egui::Event::PointerMoved(pos)]);
        input_frame(
            a,
            ctx,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 40.),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
                source: egui::MouseWheelSource::Wheel,
            }],
        );
    }

    #[test]
    fn star_chart_wheel_keeps_cursor_anchor_on_overview_and_system() {
        let ctx = egui::Context::default();
        let mut a = atlas();
        let pos = egui::pos2(210., 185.);
        let anchor = pos - egui::pos2(400., 300.);
        wheel(&mut a, &ctx, pos);
        assert!(a.overview_zoom > 1.);
        assert!((a.overview_pan + anchor * a.overview_zoom - anchor).length() < 0.01);
        a.navigate(Some("nyx".into()), None, 0.);
        let extent = a.camera.extent;
        wheel(&mut a, &egui::Context::default(), pos);
        assert!(a.camera.extent < extent);
        assert!((a.camera.pan + anchor * (extent / a.camera.extent) as f32 - anchor).length() < 0.01);
    }

    #[test]
    fn star_chart_wheel_anchors_selected_and_empty_click_clears_after_drag() {
        let mut a = atlas();
        a.navigate(Some("nyx".into()), None, 0.);
        let i = a.logged("Nyx1").unwrap();
        a.selected = Some(i);
        let point = a.objects[i].pos;
        let before = a.camera.project(point, 600.);
        let old = a.camera.extent;
        wheel(&mut a, &egui::Context::default(), egui::pos2(117., 219.));
        assert!(a.camera.extent < old);
        assert!((a.camera.project(point, 600.) - before).length() < 0.01);
        let ctx = egui::Context::default();
        let start = egui::pos2(80., 70.);
        let end = egui::pos2(160., 90.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(start)]);
        input_frame(&mut a, &ctx, vec![button(start, true)]);
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(end)]);
        input_frame(&mut a, &ctx, vec![button(end, false)]);
        assert_eq!(a.selected, Some(i));
        input_frame(&mut a, &ctx, vec![button(end, true)]);
        input_frame(&mut a, &ctx, vec![button(end, false)]);
        assert_eq!(a.selected, None);
    }

    #[test]
    fn star_chart_search_keeps_zoom_keys() {
        let ctx = egui::Context::default();
        let mut a = atlas();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Minus,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        a.overview_zoom = 2.;
        ctx.run_ui(input, |ui| {
            ui.text_edit_singleline(&mut a.query).request_focus();
            a.overview(ui, vec2(800., 600.), 0., None);
        })
        .textures_delta
        .clear();
        assert_eq!(a.overview_zoom, 2.);
    }

    #[test]
    fn star_chart_keyboard_zoom_and_two_finger_pan_keep_focus() {
        let mut a = atlas();
        let ctx = egui::Context::default();
        let key = egui::Event::Key {
            key: egui::Key::Plus,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        input_frame(&mut a, &ctx, vec![key.clone()]);
        assert!(a.overview_zoom > 1.);
        let i = a.logged("Nyx1").unwrap();
        a.choose(i, true, 0.);
        let old = a.camera.extent;
        input_frame(&mut a, &ctx, vec![key]);
        assert!(a.camera.extent < old);
        let old = a.camera.extent;
        let touch = |id, x, phase| egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: egui::pos2(x, 300.),
            force: None,
        };
        use egui::TouchPhase::{Move, Start};
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(egui::pos2(300., 300.)), touch(1, 300., Start)]);
        input_frame(&mut a, &ctx, vec![touch(2, 500., Start)]);
        let yaw = a.camera.yaw;
        input_frame(&mut a, &ctx, vec![touch(1, 280., Move), touch(2, 560., Move)]);
        assert!(a.camera.extent < old);
        assert!(a.camera.pan.x > 0.);
        assert_eq!(a.camera.yaw, yaw);
        assert_eq!(a.focus, Some(i));
    }

    #[test]
    fn star_chart_search_and_turn_preserve_endpoints() {
        let mut a = atlas();
        a.start = a.logged("Port");
        a.query = "landing nyx".into();
        a.update_results();
        assert_eq!(a.results, vec![a.logged("Nyx1_site").unwrap()]);
        let body = a.logged("Nyx1").unwrap();
        a.choose(body, true, 0.);
        let pos = a.objects[body].pos;
        a.turn(0.5);
        assert_eq!(a.camera.project(pos, 400.), Vec2::ZERO);
        assert_eq!(a.objects[body].pos, pos);
        assert_eq!(a.start, a.logged("Port"));
        assert!(a.finish.is_none());
    }

    #[test]
    #[ignore = "local LIVE stock drive verification"]
    fn star_chart_live_drives() {
        let game = versekit_gamedata::GameData::open_file(std::env::var("HOBOKIT_ATLAS_P4K").unwrap()).unwrap();
        let drives = game.chart_drives().unwrap();
        assert!(!drives.is_empty());
        println!("{} stock profiles", drives.len());
        for (ship, (tank, rate)) in
            drives.iter().filter(|(ship, _)| ship.contains("aurora") || ship.contains("cutlass")).take(10)
        {
            println!("{ship}: {tank} SCU, {rate} SCU/Gm");
        }
    }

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
    fn star_chart_position_respects_manual_start_and_snapshot_expiry() {
        let mut a = atlas();
        let ctx = egui::Context::default();
        let site = a.logged("Nyx1_site").unwrap();
        let port = a.logged("Port").unwrap();
        let point = "Coordinates: x:-18930539540.39 y:-2610297698.26 z:1300.05";
        let frame = |a: &mut Atlas, id: Option<&str>, paste: bool, streamer, travelling| {
            let input = egui::RawInput {
                events: if paste { vec![egui::Event::Paste(point.into())] } else { vec![] },
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let location = versekit_core::telemetry::ChartLocation {
                    root: id.map(str::to_owned),
                    site: id.map(str::to_owned),
                    travelling,
                    last_travel: None,
                };
                a.position_input(ui, &location, streamer);
                assert!(!ui.input(|input| input.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
            })
            .textures_delta
            .clear();
        };
        frame(&mut a, None, true, false, false);
        assert!(a.snapshot.is_none());
        for id in ["Landing", "PortAlias", "Nyx1", "Port", "unknown"] {
            frame(&mut a, Some(id), false, false, false);
            assert!(a.start.is_none());
        }
        frame(&mut a, Some("Nyx1_site"), false, false, false);
        assert_eq!(a.start, Some(site));
        a.endpoint(port, true);
        a.navigate(Some("nyx".into()), None, 0.);
        frame(&mut a, Some("Nyx1_site"), true, false, false);
        assert_eq!(a.start, Some(port));
        let snapshot = a.snapshot.unwrap().0;
        assert_eq!(a.objects[snapshot].pos, [-18930539540.39, -2610297698.26, 1300.05]);
        a.manual = false;
        a.endpoint(site, false);
        frame(&mut a, None, false, false, false);
        assert_eq!(a.start, Some(snapshot));
        assert_eq!(&*a.planned(), &[snapshot, site]);
        let location =
            versekit_core::telemetry::ChartLocation { last_travel: Some(Instant::now()), ..Default::default() };
        ctx.run_ui(Default::default(), |ui| a.position_input(ui, &location, false)).textures_delta.clear();
        assert!(a.start.is_none() && a.snapshot.is_none());
        frame(&mut a, None, true, false, false);
        a.snapshot.as_mut().unwrap().1 -= Duration::from_secs(61);
        frame(&mut a, None, false, false, false);
        assert!(a.start.is_none() && a.snapshot.is_none());
        assert_eq!(a.finish, Some(site));
        frame(&mut a, None, true, false, false);
        let origin = a.start.unwrap();
        a.navigate(None, None, 1.);
        frame(&mut a, None, false, false, false);
        a.choose(port, true, 2.);
        a.endpoint(port, false);
        frame(&mut a, Some("Nyx"), false, false, false);
        assert_eq!((a.start, a.finish), (Some(origin), Some(port)));
        assert_eq!(a.objects[origin].system, "nyx");
        frame(&mut a, Some("Pyro"), false, false, false);
        assert!(a.snapshot.is_none() && a.start.is_none());
        frame(&mut a, Some("Nyx1_site"), true, false, false);
        assert!(a.snapshot.is_none());
        frame(&mut a, None, true, false, false);
        frame(&mut a, Some("Nyx1_site"), true, true, false);
        assert!(a.start.is_none() && a.snapshot.is_none());
        frame(&mut a, Some("Nyx1_site"), true, false, true);
        assert!(a.start.is_none() && a.snapshot.is_none());
    }

    #[test]
    fn star_chart_right_drag_rotates_without_opening_endpoint_menu() {
        let mut a = atlas();
        let ctx = egui::Context::default();
        let site = a.logged("Nyx1_site").unwrap();
        a.choose(site, true, 0.);
        let at = egui::pos2(400., 300.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Default::default(),
        };
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(at)]);
        input_frame(&mut a, &ctx, vec![button(at, true)]);
        let end = at + vec2(60., 0.);
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(end)]);
        input_frame(&mut a, &ctx, vec![button(end, false)]);
        assert!(a.camera.yaw.abs() > 0. && a.menu_target.is_none());
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(at)]);
        input_frame(&mut a, &ctx, vec![button(at, true)]);
        input_frame(&mut a, &ctx, vec![button(at, false)]);
        assert_eq!(a.menu_target, Some(site));
        input_frame(&mut a, &ctx, vec![egui::Event::PointerMoved(end)]);
        assert_eq!(a.menu_target, Some(site));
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
            let pos = top + size * 0.5;
            frame(&mut a, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false, true, false] {
                frame(
                    &mut a,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
                assert!(a.selected.is_none());
            }
            assert!(a.nearby.contains(&target) && a.nearby.contains(&a.logged("Nyx1_site").unwrap()));
            assert!(a.camera.extent < 4e9);
            a.camera.extent = 4e9;
            a.nearby.clear();
            a.objects.truncate(1);
            a.objects[target].children.clear();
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
    fn star_chart_streamer_clears_derived_navigation_once_even_when_hidden() {
        let mut a = atlas();
        let site = a.logged("Nyx1_site").unwrap();
        let port = a.logged("Port").unwrap();
        a.position = Some(site);
        a.start = Some(site);
        a.endpoint(port, false);
        a.choose(site, true, 1.);
        a.manual = true;
        std::mem::swap(&mut a.start, &mut a.finish);
        a.menu_target = Some(site);
        a.preview = vec![port, site];
        let mut chart = Chart { atlas: Some(a), ..Default::default() };
        chart.set_streamer(true);
        let a = chart.atlas.as_mut().unwrap();
        assert!(a.position.is_none() && a.start.is_none() && a.finish.is_none());
        assert!(a.menu_target.is_none() && a.preview.is_empty() && !a.manual);
        assert!(a.transition.is_none() && a.system.is_none() && a.focus.is_none() && a.selected.is_none());
        assert_eq!(a.camera.origin, [0.; 3]);
        a.endpoint(port, true);
        chart.prepare(None, true);
        assert_eq!(chart.atlas.unwrap().start, Some(port));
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
    #[ignore = "local LIVE map preview at 3440x1440"]
    fn star_chart_live_wide_preview() {
        versekit_core::language::with_language(versekit_core::language::Lang::Ru, || {
            let game = versekit_gamedata::GameData::open_file(std::env::var("HOBOKIT_ATLAS_P4K").unwrap()).unwrap();
            let data = game.catalog_of("records/starmap/pu/").unwrap();
            let mut a = Atlas::new(parse(&data).unwrap());
            let render = |a: &mut Atlas, name: &str| {
                a.turn(0.);
                a.surfaces = surface::Cache::new(versekit_gamedata::quality_goods::archive_stamp(game.archive_path()));
                a.surfaces.archive = Some(game.archive_path().to_string_lossy().into_owned());
                let ctx = egui::Context::default();
                crate::install(&ctx);
                let image = crate::test_picture::frame(&ctx, current(), vec2(3440., 1440.), 1., |ui| {
                    a.show(ui, None);
                    a.surfaces.wait_for_upload();
                });
                if let Some(i) = a.focus
                    && a.is_centre(i)
                {
                    assert!(a.surfaces.loaded(&a.objects[i].name), "{name}");
                }
                crate::test_picture::keep(&image, name).unwrap();
            };
            render(&mut a, "overview-wide.png");
            a.navigate(Some("stanton".into()), None, 0.);
            render(&mut a, "stanton-wide.png");
            let nyx = a.logged("Nyx1").unwrap();
            a.choose(nyx, true, 0.);
            render(&mut a, "nyx-wide.png");
            for (id, name) in
                [("Stanton1", "hurston-wide.png"), ("RR_HUR_LEO", "station-wide.png"), ("StantonStar", "star-wide.png")]
            {
                let target = a.logged(id).unwrap();
                a.choose(target, true, 0.);
                render(&mut a, name);
            }
            // Reproduce the stock Cutlass Black example without a live telemetry connection.
            a.ship = Some("drak_cutlass_black".into());
            a.drives.insert("drak_cutlass_black".into(), (4.6, 0.0109));
            a.start = Some(nyx);
            a.finish = a.objects.iter().position(|o| o.system == "stanton" && o.kind == "Planet");
            a.route = true;
            a.navigate(Some("stanton".into()), None, 0.);
            render(&mut a, "route-wide.png");
            if let Some(body) = a.logged("Stanton1") {
                a.choose(body, true, 0.);
                a.turn(0.);
                a.query = "Port".into();
                render(&mut a, "route-focused-wide.png");
            }
        });
    }

    #[test]
    #[ignore = "local LIVE CPU frame timing, without GPU or presentation"]
    fn star_chart_live_performance() {
        let file = std::env::var("HOBOKIT_ATLAS_P4K").unwrap();
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let frame = |a: &mut Atlas| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(3440., 1440.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| a.show(ui, None));
            std::hint::black_box(ctx.tessellate(out.shapes, 1.));
            let freed = out.textures_delta.free.len();
            out.textures_delta.clear();
            freed
        };
        let path =
            std::env::temp_dir().join(format!("versekit-atlas-bench-{}.json", versekit_core::testdir::run_tag()));
        let cache = path.to_str().unwrap();
        let stamp = versekit_gamedata::quality_goods::archive_stamp(std::path::Path::new(&file)).unwrap();
        let start = Instant::now();
        let game = versekit_gamedata::GameData::open_file(&file).unwrap();
        let catalog: Catalog = serde_json::from_slice(&game.catalog_of("records/starmap/pu/").unwrap()).unwrap();
        let mut cold = Atlas::new(index_catalog(&catalog).unwrap());
        frame(&mut cold);
        println!("cold_overview_ms={:.2}", start.elapsed().as_secs_f64() * 1000.);
        drop(cold);
        let drives = game.chart_drives().unwrap();
        let snapshot = CachedChart { stamp: stamp.clone(), catalog, drives };
        snapshot.save(cache, || true);
        println!(
            "cold_with_profiles_cache_ms={:.2} cache_bytes={}",
            start.elapsed().as_secs_f64() * 1000.,
            path.metadata().unwrap().len()
        );
        drop(snapshot);
        drop(game);
        let start = Instant::now();
        let mut a = Atlas::new(CachedChart::load(cache, &stamp).unwrap().0);
        frame(&mut a);
        println!("warm_overview_ms={:.2}", start.elapsed().as_secs_f64() * 1000.);
        std::fs::remove_file(path).unwrap();
        a.surfaces.archive = Some(file);
        for id in ["Stanton1", "Nyx1", "Stanton1"] {
            let i = a.logged(id).unwrap();
            let start = Instant::now();
            a.choose(i, true, 0.);
            a.turn(0.);
            frame(&mut a);
            a.surfaces.wait_for_upload();
            let freed = frame(&mut a);
            assert!(a.surfaces.loaded(&a.objects[i].name));
            println!("target={id} load_ms={:.2} freed={freed}", start.elapsed().as_secs_f64() * 1000.);
            for mode in ["idle", "rotate", "zoom"] {
                let mut times = Vec::new();
                for n in 0..60 {
                    let start = Instant::now();
                    match mode {
                        "rotate" => a.turn(0.012),
                        "zoom" => a.camera.zoom(Vec2::ZERO, if n < 30 { 2. } else { -2. }),
                        _ => {}
                    }
                    frame(&mut a);
                    times.push(start.elapsed().as_micros());
                }
                times.sort_unstable();
                println!("{id} {mode} p50_us={} p95_us={} max_us={}", times[30], times[56], times[59]);
            }
        }
        let start = Instant::now();
        drop(a);
        let mut delta = ctx.run_ui(Default::default(), |_| {}).textures_delta;
        assert!(!delta.free.is_empty());
        println!("cleanup_us={} freed={}", start.elapsed().as_micros(), delta.free.len());
        delta.clear();
    }

    #[test]
    fn star_chart_shows_overview_before_drives_and_drops_changed_archive() {
        let ctx = egui::Context::default();
        crate::install(&ctx);
        let mut chart = Chart::default();
        chart.prepare(Some("LIVE".into()), false);
        let (send, events) = mpsc::channel();
        chart.track_read(events);
        let (profiles, pending) = mpsc::channel();
        let mut data =
            parse(br#"{"starmapObjects":[{"guid":"a","className":"Nyx1","position":[1,0,0],"system":"nyx"}]}"#)
                .unwrap();
        data.pending = Some(pending);
        send.send(ReadEvent::Done(Some(data))).unwrap();
        let mut out = ctx.run_ui(Default::default(), |ui| chart.show(ui, None));
        out.textures_delta.clear();
        assert!(
            out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(label) if label.galley.text() == t("s_atlas_overview"))
            })
        );
        assert!(chart.jobs.is_empty());
        profiles.send(None).unwrap();
        ctx.run_ui(Default::default(), |ui| chart.show(ui, None)).textures_delta.clear();
        assert!(chart.atlas.is_none());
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
    fn star_chart_layout_keeps_search_and_route_inside_the_window() {
        let mut a = atlas();
        a.start = a.logged("Nyx1_site");
        a.finish = a.logged("Port");
        a.choose(a.logged("Nyx1").unwrap(), true, 0.);
        a.query = "landing".into();
        for width in [500., 679., 680., 681., 1024., 1119., 1120., 1121., 1920., 3440.] {
            let ctx = egui::Context::default();
            crate::install(&ctx);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 768.))),
                ..Default::default()
            };
            let mut frame = ctx.run_ui(input, |ui| {
                ui.set_width(width);
                a.show(ui, None);
                assert!(ui.min_rect().width() <= width + 1., "overflow at {width}: {:?}", ui.min_rect());
            });
            frame.textures_delta.clear();
            assert_eq!(a.results.len(), 2);
            assert_eq!(a.finish, a.logged("Port"));
        }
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
