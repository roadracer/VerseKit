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

//! The desk itself: the row of tabs above, the elements below, and what a press on them does. While the layout is
//! edited nothing reaches the game ([`super::edit`]); while the simulator runs, neither.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, EventFilter, Id, Key, Mesh, Painter, PointerButton, Pos2, Rect,
    Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use versekit_core::language::t;
use versekit_core::outfit::Outfit;
use versekit_core::paths::Paths;
use versekit_core::telemetry::State;
use versekit_core::telemetry::biometrics::Body;
use versekit_core::theme::Scheme;

use super::boxes::{Do, Pop, Row, SimPanel};
use super::draw::{Alarms, Colors, Cx, Ecg, Model, Pending, Solid, SwitchCheck, hits_of};
use super::edit::Drag;
use super::holo::{CUT, home, turn};
use super::live::{Live, switch_enabled};
use super::paint::{self, Tints, Tool, faint, medium, semi, symbol, wide, write};
use super::raster::{Pictures, Wanted};
use super::reach::Reach;
use super::state::{Answer, Item, S, Sim, TRAILS, Trails, Watch, def, note_trail, sit_name, situation};
use super::tabs::{AUTO, BASE, Room, Tabs, inner_of};
use super::words::tr;
use super::{draw, holo, solid};
use crate::widgets;

/// The height of the row of tabs.
const TOP: f32 = 46.0;
/// How long a button is held before it acts, in milliseconds.
const HOLD: f64 = 700.0;
/// The desk moves at most so often, in milliseconds.
/// How long a model takes to turn back.
const HOMING: f64 = 400.0;
const TICK: f64 = 32.0;
/// The same where nothing moves by itself, and where the processor draws.
const CALM: f64 = 100.0;
const LIGHT: f64 = 250.0;

/// What the desk is told in each frame.
pub struct Feed<'a> {
    /// The readings of the game, while it sends them.
    pub live: Option<(&'a State, &'a Body)>,
    /// The player turned the telemetry off.
    pub off: bool,
    pub outfit: &'a Outfit,
    /// None on the sample, which reads and sends nothing.
    pub paths: Option<&'a Paths>,
    /// The colour scheme of the program.
    pub scheme: &'a str,
}

/// What a click asks of the program around the desk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Page(&'static str),
    /// The connection to the game.
    Connect,
}

/// One frame.
pub(super) struct Env<'a> {
    pub colors: Colors,
    pub tints: Tints,
    /// Milliseconds since the desk began.
    pub now: f64,
    pub page: Rect,
    pub canvas: Rect,
    mfd: bool,
    flight: Option<Rect>,
    foot_neck: bool,
    foot_injuries: Option<Vec<(u8, String)>>,
    pub cell: (f64, f64),
    pub calm: bool,
    clock: String,
    outfit: Outfit,
    telemetry: Option<&'a State>,
    pub scale: f32,
}

impl Env<'_> {
    /// Initial rasterization and interactive rotation must project the same injury markers.
    fn render(&self, cx: &Cx, it: &Item, size: (f64, f64)) -> String {
        cx.render_foot(it, size.0, size.1, self.foot_injuries.as_deref(), self.foot_neck)
    }

    /// Where `room` lies on the screen.
    pub fn place(&self, room: Room) -> Rect {
        let (a, b) = self.cell;
        let at = self.canvas.min + vec2((room.x * a) as f32, (room.y * b) as f32);
        Rect::from_min_size(at, vec2((room.w * a) as f32, (room.h * b) as f32))
    }
}

/// An element as it was drawn last.
struct Drawn {
    it: Item,
    size: (f64, f64),
    edit: bool,
    back: String,
    front: String,
    solid: Option<Solid>,
    since: f64,
    /// When its platform was drawn.
    made: f64,
}

/// A button that is held down.
struct Hold {
    id: Id,
    act: String,
    since: f64,
    keyboard: bool,
}

pub(super) struct Toast {
    pub text: String,
    pub undo: bool,
    pub until: f64,
}

/// An answer the simulator gives later.
struct Later {
    at: f64,
    act: String,
    answer: Answer,
    /// The game was asked already and keeps silent.
    asked: bool,
}

mod displays;
mod flight;
mod foot;

type Homing = Option<(&'static str, holo::Turned, f64)>;

pub struct Desk {
    pub(crate) header: Option<Rect>,
    focus_view: bool,
    party_management: bool,
    oxygen: foot::Oxygen,
    full_panel: bool,
    pub tabs: Tabs,
    pub(super) sim: Sim,
    /// In the simulator: as if the game had started meanwhile.
    pub(super) game_shown: bool,
    live: Live,
    /// The readings of the game.
    s: S,
    /// The game sends.
    linked: bool,
    off_by_player: bool,
    pub(super) watch: Watch,
    trails: Trails,
    ecg: Ecg,
    pub(super) reach: Reach,
    pictures: Pictures,
    reactor: Option<(Id, f64)>,
    pub(super) display_menu: Option<usize>,
    pub(super) pending: BTreeMap<String, Pending>,
    later: Vec<Later>,
    begun: Instant,
    last: f64,
    slow: f64,
    sim_left: f64,
    /// Until then no press counts: the layout just changed under the pointer.
    quiet: f64,
    auto_since: Option<f64>,
    seat: &'static str,
    drawn: HashMap<String, Drawn>,
    /// A model let go of on its way back: which, from where and since when.
    homing: Homing,
    pub(super) display_models: HashMap<String, (draw::Views, Homing)>,
    /// A model was turned in this frame.
    turned: HashSet<String>,
    hold: Option<Hold>,
    pub(super) pop: Pop,
    pub(super) toast: Option<Toast>,
    pub(super) panel: SimPanel,
    pub(super) drag: Drag,
    pub(super) clip: Vec<Item>,
    /// The element under the pointer while the layout is edited.
    pub(super) over: Option<String>,
    /// The tab whose name is being written.
    pub(super) naming: Option<(usize, String, bool)>,
    tab_drag: Option<TabDrag>,
    pub(super) asked: Option<Asked>,
    /// The dialog for a file of presets.
    pub(super) asking: Option<super::share::Asking>,
    /// The saved text of the tabs, with what it was written from.
    kept: RefCell<Option<(super::tabs::Saved, String)>>,
    pub(super) zones: Option<(Vec<Room>, f64, Vec<Room>)>,
}

struct TabDrag {
    from: usize,
    grab: f32,
    start: Pos2,
    moved: bool,
    order: Vec<usize>,
}

impl Desk {
    pub(crate) fn party_live_allowed(&self) -> bool {
        !self.tabs.edit && !self.sim.on
    }

    pub fn new(saved: Option<&str>, follow: bool) -> Desk {
        Desk {
            tabs: Tabs::read(saved, follow),
            header: None,
            focus_view: false,
            party_management: false,
            oxygen: foot::Oxygen::default(),
            full_panel: false,
            sim: Sim::default(),
            game_shown: false,
            live: Live::default(),
            s: S::default(),
            linked: false,
            off_by_player: false,
            watch: Watch::default(),
            trails: Trails::new(),
            ecg: Ecg::default(),
            reach: Reach::default(),
            pictures: Pictures::default(),
            reactor: None,
            display_menu: None,
            pending: BTreeMap::new(),
            later: Vec::new(),
            begun: Instant::now(),
            last: 0.0,
            slow: 1.0,
            sim_left: 0.0,
            quiet: 0.0,
            auto_since: None,
            seat: "",
            drawn: HashMap::new(),
            homing: None,
            display_models: HashMap::new(),
            turned: HashSet::new(),
            hold: None,
            pop: Pop::None,
            toast: None,
            panel: SimPanel::default(),
            drag: Drag::None,
            clip: Vec::new(),
            over: None,
            naming: None,
            tab_drag: None,
            asked: None,
            asking: None,
            kept: RefCell::default(),
            zones: None,
        }
    }

    /// The menu of the window is folded to its symbols; kept with the desk.
    pub fn menu_folded(&self) -> bool {
        self.tabs.saved.min
    }

    pub fn fold_menu(&mut self, folded: bool) {
        self.tabs.saved.min = folded;
    }

    /// A row of its settings on the page of the game data; the key names the row.
    pub fn setting(&mut self, ui: &mut Ui, scheme: &Scheme, key: &str) {
        let (name, saved) = (t(key), &mut self.tabs.saved);
        crate::settings::setting_row(ui, scheme, &name, &t(&format!("{key}_h")), false, |row| match key {
            "tp_schritt" => {
                for (step, word) in [(1.0, "tp_schritt_10"), (0.5, "tp_schritt_5")] {
                    if widgets::radio(row, scheme, saved.snap == step, &t(word)).clicked() {
                        saved.snap = step;
                    }
                }
            }
            "tp_alarm" => {
                let words = [("full", "tp_alarm_voll"), ("noglow", "tp_alarm_ohne"), ("lamps", "tp_alarm_lampen")];
                let shown = words.iter().find(|(id, _)| *id == saved.fx).unwrap_or(&words[0]);
                crate::settings::choice_box(row, key, &name, &t(shown.1), |list| {
                    for (id, word) in words {
                        list.selectable_value(&mut saved.fx, id.to_string(), t(word));
                    }
                });
            }
            _ => {
                let switch = row.add(widgets::Toggle::new(&mut saved.auto, scheme));
                let (enabled, on) = (switch.enabled(), saved.auto);
                switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, &name));
            }
        });
    }

    /// For the pictures: the simulator stands on a step of a scene, over the tab `at`.
    #[doc(hidden)]
    pub fn pose(&mut self, at: usize, edit: bool, scene: &str, step: usize) {
        let scene = super::state::data().scenes.iter().position(|known| known.id == scene).unwrap_or(0);
        self.start_sim();
        self.panel.open = false;
        self.sim.set_scene(scene, step, &mut self.watch);
        self.sim.play = false;
        self.tabs.saved.auto = false;
        self.tabs.choose(at);
        self.set_edit(edit);
        self.tabs.auto = situation(self.readings(), true).into();
    }

    #[doc(hidden)]
    pub fn pose_party_seconds(&mut self, time: f64) {
        if self.sim.on && self.sim.scene().id == "party" {
            self.sim.t = time.clamp(0.0, self.sim.now().dur);
        }
    }

    fn patrol_controls(&mut self, ui: &mut Ui) {
        use versekit_core::language::t;
        let steps = &self.sim.scene().steps;
        let total: f64 = steps.iter().map(|s| s.dur).sum();
        let clock = |s: f64| format!("{:02}:{:02}", s as u64 / 60, s as u64 % 60);
        let mut time = super::patrol_elapsed(self.sim.step, self.sim.t);
        egui::ScrollArea::vertical().id_salt("patrol-controls").show(ui, |ui| {
            ui.heading(t("hk_patrol_simulator"));
            ui.separator();
            ui.strong(t("hk_patrol_name"));
            ui.horizontal(|ui| {
                ui.label(clock(time));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(clock(total)));
            });
            ui.spacing_mut().slider_width = ui.available_width().max(1.0);
            if ui.add(egui::Slider::new(&mut time, 0.0..=total).show_value(false)).changed() {
                let mut start = 0.0;
                for (i, s) in steps.iter().enumerate() {
                    if time < start + s.dur || i + 1 == steps.len() {
                        self.sim.set_scene(self.sim.scene, i, &mut self.watch);
                        self.sim.t = time - start;
                        break;
                    }
                    start += s.dur;
                }
            }
            let amber = Color32::from_rgb(227, 164, 50);
            ui.visuals_mut().selection.bg_fill = amber.gamma_multiply(0.65);
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - 4.0 * ui.spacing().item_spacing.x) / 5.0).max(1.0);
                let mut control = |path, caption: &str, lit| {
                    let name = t(caption);
                    let (_, r) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                    let fill = if lit {
                        amber
                    } else if r.hovered() {
                        ui.visuals().widgets.hovered.bg_fill
                    } else {
                        ui.visuals().widgets.inactive.bg_fill
                    };
                    ui.painter().rect_filled(r.rect, 4.0, fill);
                    symbol(
                        ui.painter(),
                        r.rect.center(),
                        path,
                        17.0,
                        if lit { Color32::BLACK } else { ui.visuals().strong_text_color() },
                    );
                    r.on_hover_text(name).clicked()
                };
                let reset = control(paint::RESET, "hk_patrol_restart", false);
                let prev = control("M17 5l-10 7 10 7zM5 5v14", "hk_patrol_prev", false);
                let play = control(if self.sim.play { paint::PAUSE } else { paint::PLAY }, "hk_patrol_play", true);
                let next = control("M7 5l10 7-10 7zM19 5v14", "hk_patrol_next", false);
                let repeat = control(paint::LOOP, "hk_patrol_repeat", self.sim.repeat);
                if reset {
                    self.sim.set_scene(self.sim.scene, 0, &mut self.watch);
                }
                if prev || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                    self.sim.set_scene(self.sim.scene, self.sim.step.saturating_sub(1), &mut self.watch);
                }
                if play
                    || (ui.memory(|m| m.focused().is_none())
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)))
                {
                    if time >= total {
                        self.sim.set_scene(self.sim.scene, 0, &mut self.watch);
                    }
                    self.sim.play = !self.sim.play;
                }
                if next || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
                    self.sim.set_scene(self.sim.scene, (self.sim.step + 1).min(steps.len() - 1), &mut self.watch);
                }
                if repeat {
                    self.sim.repeat = !self.sim.repeat;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for rate in [0.25, 0.5, 1.0, 2.0, 4.0] {
                    ui.selectable_value(&mut self.sim.rate, rate, format!("{rate}×"));
                }
            });
            ui.separator();
            ui.small(t("hk_patrol_steps"));
            let mut start = 0.0;
            let titles = [
                "hk_patrol_step_assemble",
                "hk_patrol_step_join",
                "hk_patrol_step_shields",
                "hk_patrol_step_hull",
                "hk_patrol_step_lock",
                "hk_patrol_step_missile",
                "hk_patrol_step_turret",
                "hk_patrol_step_fps",
                "hk_patrol_step_leg",
                "hk_patrol_step_arm",
                "hk_patrol_step_disconnect",
                "hk_patrol_step_leave",
                "hk_patrol_step_recover",
            ];
            for (i, step) in steps.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.set_min_height(23.0);
                    if ui.selectable_label(self.sim.step == i, format!("{:02}  {}", i + 1, t(titles[i]))).clicked() {
                        self.sim.set_scene(self.sim.scene, i, &mut self.watch);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.small(clock(start)));
                });
                start += step.dur;
            }
            ui.separator();
            ui.small(t("hk_patrol_local"));
        });
    }

    /// For the pictures: the tab `at` without the game.
    #[doc(hidden)]
    pub fn pose_idle(&mut self, at: usize) {
        self.tabs.saved.auto = false;
        self.tabs.choose(at);
    }

    /// For the pictures: another ship of the game on the platform, its gear down or up.
    #[doc(hidden)]
    pub fn pose_ship(&mut self, class: &str, gear: bool) {
        self.sim.s.class = class.into();
        self.sim.s.n.insert("gear".into(), if gear { 1.0 } else { 0.0 });
        self.sim.to.clear();
    }

    /// What goes into the settings.
    pub fn text(&self) -> String {
        let mut kept = self.kept.borrow_mut();
        match &*kept {
            Some((saved, text)) if *saved == self.tabs.saved => text.clone(),
            _ => {
                let text = self.tabs.text();
                *kept = Some((self.tabs.saved.clone(), text.clone()));
                text
            }
        }
    }

    /// Values come, from the game or from the simulator.
    pub(super) fn on(&self) -> bool {
        self.sim.on || self.linked
    }

    pub(super) fn readings(&self) -> &S {
        if self.sim.on { &self.sim.s } else { &self.s }
    }

    pub(crate) fn panel_rates(&self) -> Option<(bool, Option<f64>, Option<f64>)> {
        if self.tabs.tab().kind != "panel" || self.tabs.edit {
            return None;
        }
        let s = self.readings();
        let value = |key| Some(s.n(key)).filter(|n| self.on() && s.link && n.is_finite());
        Some((self.sim.on, value("fps"), value("ping")))
    }

    pub(super) fn faces(&self) -> usize {
        if self.sim.on { self.sim.faces() } else { self.s.faces.max(1) }
    }

    /// Works with everything a picture is made from.
    pub(super) fn with_cx<R>(&self, ctx: &Context, env: &Env, mini: bool, work: impl FnOnce(&Cx) -> R) -> R {
        self.with_views(ctx, env, mini, &self.tabs.tab().vw, work)
    }

    fn model_views(&self, env: &Env, it: &Item) -> &draw::Views {
        static RESTING: draw::Views = draw::Views::new();
        if env.mfd { self.display_models.get(&it.id).map_or(&RESTING, |model| &model.0) } else { &self.tabs.tab().vw }
    }

    fn with_views<R>(
        &self,
        ctx: &Context,
        env: &Env,
        mini: bool,
        views: &draw::Views,
        work: impl FnOnce(&Cx) -> R,
    ) -> R {
        let s = self.readings();
        let unavailable = |act: &str| {
            if self.sim.on {
                (self.sim.answer == Answer::NoKey && !def(act).direct).then_some("Нет клавиши")
            } else {
                self.reach.unavailable(act)
            }
        };
        let empty = Outfit::default();
        let model = |pilot: bool| match () {
            () if pilot => solid::pilot(ctx, if self.sim.on { &empty } else { &env.outfit }),
            () if s.class.is_empty() => Model::Missing,
            () => solid::ship(ctx, &s.class),
        };
        work(&Cx {
            c: &env.colors,
            s,
            on: self.on(),
            sim: self.sim.on || !self.linked,
            unavailable: &unavailable,
            faces: self.faces(),
            watch: &self.watch,
            pending: &self.pending,
            trails: &self.trails,
            ecg: &self.ecg,
            now: env.now,
            calm: env.calm,
            alarms: match self.tabs.saved.fx.as_str() {
                "noglow" => Alarms::NoGlow,
                "lamps" => Alarms::Lamps,
                _ => Alarms::Full,
            },
            cell: env.cell,
            edit: self.tabs.edit && !mini && !env.mfd,
            mini,
            views,
            model: &model,
            solid: RefCell::default(),
            clock: &env.clock,
        })
    }

    pub fn show(&mut self, ui: &mut Ui, feed: &Feed, party: &mut crate::desk::PartyPanel<'_>) -> Option<Asked> {
        self.show_at(ui, feed, party, self.begun.elapsed().as_secs_f64() * 1000.0)
    }

    pub(super) fn show_at(
        &mut self,
        ui: &mut Ui,
        feed: &Feed,
        party: &mut crate::desk::PartyPanel<'_>,
        now: f64,
    ) -> Option<Asked> {
        let page = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(page);
        let colors = Colors::of(feed.scheme);
        let header =
            self.header.take().filter(|r| r.width() > if self.tabs.edit || self.sim.on { 950.0 } else { 420.0 });
        let canvas =
            Rect::from_min_max(pos2(page.left(), page.top() + if header.is_some() { 0.0 } else { TOP }), page.max);
        let tab = self.tabs.tab();
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let clock = versekit_core::formats::date_time(versekit_core::language::Lang::Ru, stamp);
        let mut env = Env {
            tints: Tints::of(&colors),
            colors,
            now,
            page,
            canvas,
            mfd: false,
            flight: None,
            foot_neck: false,
            foot_injuries: None,
            cell: (f64::from(canvas.width()) / tab.cols, f64::from(canvas.height()) / tab.rows),
            calm: versekit_core::motion::reduced(),
            clock: clock.split(' ').next_back().unwrap_or_default().into(),
            outfit: feed.outfit.clone(),
            telemetry: feed.live.map(|(state, _)| state),
            scale: ui.ctx().pixels_per_point(),
        };
        let ctx = ui.ctx().clone();
        let fast = self.tick(&ctx, &env, feed);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(page).id_salt("desk"));
        let ui = &mut inner;
        ui.set_clip_rect(page.intersect(ui.clip_rect()));
        ui.painter().rect_filled(page, CornerRadius::ZERO, env.tints.bg);
        self.keys(&ctx, &env);
        if (!self.tabs.edit || self.mfd_editor())
            && matches!(self.tabs.tab().kind.as_str(), "flight" | "foot" | "panel" | "turret")
            && (env.canvas.height() > 260.0 || (self.tabs.tab().kind == "foot" && env.canvas.height() > 125.0))
        {
            if self.tabs.tab().kind == "foot" {
                self.foot_summary(ui, &mut env, feed);
            } else {
                self.summary(ui, &mut env);
            }
        }
        if self.tabs.tab().kind == "panel" && (!self.full_panel || !self.tabs.edit) {
            self.displays(ui, &mut env, fast, party);
        } else {
            self.reactor = None;
            self.display_menu = None;
            if self.factory_grid("flight") && env.canvas.height() >= 370. && env.canvas.width() >= 380. {
                let height = if env.canvas.width() < 980. { 208. } else { 64. };
                let edge = env.canvas.bottom() - height;
                env.flight = Some(Rect::from_min_max(pos2(env.canvas.left(), edge), env.canvas.max));
                env.canvas.max.y = edge;
            }
            let compact_party = env.canvas.width() < 1120. && self.factory_grid("party");
            if compact_party {
                let mut nav = ui.new_child(UiBuilder::new().id_salt("party-view").max_rect(env.canvas));
                nav.horizontal(|ui| {
                    for (manage, key) in [(false, "hk_party_scene"), (true, "hk_party_ops")] {
                        if ui
                            .add_sized(
                                [ui.available_width().min(env.canvas.width() * 0.46), 32.],
                                egui::Button::selectable(self.party_management == manage, t(key)),
                            )
                            .clicked()
                        {
                            self.party_management = manage;
                        }
                    }
                });
                env.canvas.min.y += 38.;
            }
            let mut items = self.layout_items(&mut env);
            if compact_party {
                items.retain(|it| it.t == "partyRoster" || (it.t == "partyManage") == self.party_management);
                let stacked = env.canvas.width() < 650.;
                for it in &mut items {
                    let roster = it.t == "partyRoster";
                    (it.x, it.y, it.w, it.h) = if stacked {
                        if roster { (0., 0., 50., 15.) } else { (0., 15., 50., 12.) }
                    } else if roster {
                        (0., 0., 21., 27.)
                    } else {
                        (21., 0., 29., 27.)
                    };
                }
            }
            ui.ctx().data_mut(|d| d.remove::<bool>(super::roster_selected()));
            self.canvas(ui, &env, fast, party, items);
            if compact_party
                && self.party_management
                && ui.ctx().data(|d| d.get_temp::<bool>(super::roster_selected()).is_some())
            {
                self.party_management = false;
                ui.ctx().request_repaint();
            }
        }
        if let Some(bar) = header {
            let mut title = ui.new_child(UiBuilder::new().max_rect(bar).id_salt("modes"));
            title.set_clip_rect(bar);
            self.top(&mut title, &env, bar);
        } else {
            self.top(ui, &env, Rect::from_min_size(env.page.min, vec2(env.page.width(), TOP)));
        }
        self.boxes(&ctx, &env);
        self.toast(&ctx, &env);
        if self.hold.is_some() || !matches!(self.drag, Drag::None) {
            ctx.request_repaint();
        }
        self.asked.take()
    }

    /// One step of time: the readings, the answers, the situation and the tab that fits the seat. Tells which
    /// pictures are due: `Some(true)` all, `Some(false)` only what moves smoothly.
    fn tick(&mut self, ctx: &Context, env: &Env, feed: &Feed) -> Option<bool> {
        let now = env.now;
        self.off_by_player = feed.off;
        if !self.sim.on {
            self.reach.refresh(ctx, feed.paths, Instant::now());
        }
        for (act, said) in self.reach.answers() {
            if said.word == "Нажато" {
                let text = format!("HoboKit перешёл в игру и один раз нажал клавишу «{}»", def(&act).said());
                self.say_below(text, false, now);
            }
            if !said.bad
                && let Some(pending) = self.pending.get_mut(&act)
                && let Some(SwitchCheck::WaitingForReply { wanted, sent }) = pending.switch
            {
                if let Some(wanted) = wanted {
                    *pending = Pending {
                        word: "Проверяю".into(),
                        bad: false,
                        until: now + 1500.0,
                        switch: Some(SwitchCheck::WaitingForState { wanted, sent }),
                    };
                    self.slow = 1.0;
                } else {
                    self.say(&act, "Нет подтверждения", 1800.0, true, now);
                }
            } else {
                self.say(&act, said.word, if said.bad { 1800.0 } else { 800.0 }, said.bad, now);
            }
        }
        let received = Instant::now();
        self.pending.retain(|act, pending| {
            let current = match pending.switch {
                Some(SwitchCheck::WaitingForState { sent, .. }) => env.telemetry.and_then(|state| {
                    // Field 3 is the ship group. Other groups can keep arriving after the ship stops sending.
                    state.group_received_at(3).filter(|at| *at > sent)?;
                    switch_enabled(state, act, received)
                }),
                _ => None,
            };
            pending.verify(current, now)
        });
        let due: Vec<Later> = {
            let (due, wait) = std::mem::take(&mut self.later).into_iter().partition(|later| later.at <= now);
            self.later = wait;
            due
        };
        for later in due {
            self.simulated(later, now);
        }
        let on = self.on();
        let tick = match () {
            () if versekit_core::motion::light() => LIGHT,
            () if env.calm => CALM,
            () => TICK,
        };
        ctx.request_repaint_after(Duration::from_millis(if on { tick as u64 } else { 250 }));
        // Input runs every frame. Never let a cached link authorize a command after disconnect.
        let linked = feed.live.is_some();
        let link_changed = linked != self.linked;
        // A frame a little early still counts: the wait may end a moment before the time.
        if !link_changed && now - self.last < tick - 2.0 && self.last > 0.0 {
            return None;
        }
        let dt = ((now - self.last) / 1000.0).min(0.3);
        self.last = now;
        self.slow += dt;
        let all = link_changed || self.slow >= 0.1;
        let slow = self.slow;
        if all {
            self.slow = 0.0;
        }
        if self.sim.on {
            self.sim_left += dt;
            if self.sim_left >= 0.1 {
                let left = std::mem::take(&mut self.sim_left);
                self.sim.tick(left, &mut self.watch, &mut self.trails);
            }
        }
        if all || !self.linked {
            if link_changed && !self.sim.on {
                self.hold = None;
                self.reactor = None;
                self.watch = Watch::default();
                self.trails.clear();
            }
            self.linked = linked;
            self.s = match feed.live {
                Some((state, body)) => self.live.read(state, body, Instant::now(), slow),
                // Nothing left over from a game that ended.
                None => S::default(),
            };
            if linked && !self.sim.on {
                for key in TRAILS {
                    note_trail(&mut self.trails, key, self.s.n(key));
                }
            }
        }
        if !env.calm {
            let s = self.readings();
            let beats = if self.on() && s.link { s.n("pulse") } else { 0.0 };
            self.ecg.tick(dt, if beats.is_nan() { 0.0 } else { beats });
        }
        let rate = if self.sim.on { self.sim.rate.max(1.0) } else { 1.0 };
        let held = self.hold.is_some() || ctx.input(|i| i.pointer.any_down());
        let fits = situation(self.readings(), self.on());
        if fits == self.tabs.auto {
            self.auto_since = None;
        } else {
            let since = *self.auto_since.get_or_insert(now);
            let wait = if self.tabs.auto == "combat" { 10_000.0 } else { 1500.0 };
            if (fits == "combat" || now - since > wait / rate) && !held {
                let before = self.tabs.shown().to_string();
                self.tabs.auto = fits.into();
                self.auto_since = None;
                if !self.tabs.edit && self.tabs.shown() != before {
                    self.quiet = now + 450.0;
                }
            }
        }
        let s = self.readings();
        let seat = match () {
            () if !self.on() || !s.link => self.seat,
            () if s.said("seat") == "turret" => "turret",
            () if s.in_ship() => "flight",
            () => "foot",
        };
        if self.sim.on && self.tabs.tab().kind == "panel" {
            self.seat = seat;
        }
        if seat != self.seat && !self.tabs.edit && !held && !matches!(self.pop, Pop::Menu(_)) {
            self.seat = seat;
            let at = self.tabs.saved.tabs.iter().position(|tab| tab.kind == seat);
            if self.tabs.saved.auto
                && let Some(at) = at
                && at != self.tabs.saved.at
            {
                self.go(at, now);
                self.quiet = now + 450.0;
            }
        }
        if all {
            let (s, faces) = (self.readings().clone(), self.faces());
            self.watch.track(&s, faces, now);
        }
        Some(all)
    }

    pub(super) fn go(&mut self, at: usize, now: f64) {
        if let Some((kind, _, _)) = self.homing.take() {
            self.tabs.tab_mut().vw.remove(kind);
        }
        if self.tabs.choose(at) {
            self.full_panel = false;
            if self.sim.on
                && self.tabs.tab().kind == "party"
                && self.sim.scene().id != "party"
                && let Some(scene) = super::state::data().scenes.iter().position(|s| s.id == "party")
            {
                self.sim.set_scene(scene, 0, &mut self.watch);
            }
            self.pop = Pop::None;
            self.quiet = now + 250.0;
        }
    }

    pub(super) fn quiet_for(&mut self, now: f64, long: f64) {
        self.quiet = now + long;
    }

    pub(super) fn set_edit(&mut self, on: bool) {
        self.display_menu = None;
        self.reactor = None;
        self.tabs.set_edit(on);
        self.pop = Pop::None;
        self.drag = Drag::None;
        self.hold = None;
    }

    pub(super) fn say_below(&mut self, text: impl Into<String>, undo: bool, now: f64) {
        self.toast = Some(Toast { text: text.into(), undo, until: now + if undo { 7000.0 } else { 2600.0 } });
    }

    // Presses.

    fn ready(&self, act: &str, now: f64) -> bool {
        !self.pending.contains_key(act) && now > self.quiet
    }

    fn say(&mut self, act: &str, word: &str, long: f64, bad: bool, now: f64) {
        self.pending.insert(act.into(), Pending { word: word.into(), bad, until: now + long, switch: None });
        self.slow = 1.0;
    }

    /// One press of the player on `act`: one action, in the simulator none that leaves the desk.
    fn press(&mut self, ctx: &Context, env: &Env, act: &str) {
        let now = env.now;
        if self.tabs.edit || !self.ready(act, now) {
            return;
        }
        let d = def(act);
        if d.page {
            self.asked = Some(Asked::Page(if act == "pgHangar" { "hf_hangar" } else { "hf_routen" }));
            return;
        }
        if self.with_cx(ctx, env, false, |cx| cx.look(act).off) {
            return;
        }
        if self.sim.on {
            let word = if d.direct { "Отправлено" } else { "Перехожу в игру" };
            self.say(act, word, 1e9, false, now);
            let at = now + if d.direct { 320.0 } else { 700.0 };
            self.later.push(Later { at, act: act.into(), answer: self.sim.answer, asked: false });
        } else {
            let word = self.reach.first_word(act);
            self.say(act, word, 1e9, false, now);
            if (matches!(act, "esp" | "stab" | "aero" | "core")
                || (env.mfd && matches!(act, "power" | "eWT" | "eST" | "eTT")))
                && let Some(pending) = self.pending.get_mut(act)
            {
                let sent = Instant::now();
                let wanted = env.telemetry.and_then(|state| switch_enabled(state, act, sent)).map(|current| !current);
                pending.switch = Some(SwitchCheck::WaitingForReply { wanted, sent });
            }
            self.reach.press(act, ctx);
        }
    }

    fn simulated(&mut self, later: Later, now: f64) {
        let act = later.act.as_str();
        let d = def(act);
        match later.answer {
            Answer::Refused => self.say(act, "Игра блокирует", 1800.0, true, now),
            Answer::Silent if !later.asked => {
                self.later.push(Later { at: now + 1700.0, asked: true, ..later });
            }
            Answer::Silent => self.say(act, "Нет ответа", 1800.0, true, now),
            Answer::Ok | Answer::NoKey => {
                self.pending.remove(act);
                if !self.sim.run(act) {
                    self.say(act, if d.direct { "Принято" } else { "Нажато" }, 800.0, false, now);
                }
                if !d.direct {
                    let text = format!("HoboKit перешёл в игру и один раз нажал клавишу «{}»", d.said());
                    self.say_below(text, false, now);
                }
                self.slow = 1.0;
            }
        }
    }

    pub(super) fn stop_sim(&mut self) {
        self.sim.on = false;
        self.game_shown = false;
        self.panel.open = false;
        self.pending.clear();
        self.later.clear();
        self.watch = Watch::default();
        self.trails.clear();
        self.slow = 1.0;
    }

    pub(super) fn start_sim(&mut self) {
        if !self.sim.on {
            self.sim.on = true;
            if self.tabs.tab().kind == "party"
                && let Some(scene) = super::state::data().scenes.iter().position(|s| s.id == "party")
            {
                self.sim.set_scene(scene, 0, &mut self.watch);
            }
            self.pending.clear();
            self.watch = Watch::default();
            self.trails.clear();
            self.slow = 1.0;
        }
        self.panel.open = true;
    }

    // The elements.

    fn layout_items(&self, env: &mut Env) -> Vec<Item> {
        let tab = self.tabs.tab();
        let mut shown = self.tabs.list().to_vec();
        let (mut cols, mut rows) = (tab.cols, tab.rows);
        if let Some(strip) = env.flight {
            if !shown.iter().any(|it| it.t == "cruise") {
                // Upgrade the projection only. Keep the saved grid and editor untouched.
                let preset = &super::state::data().presets["flight"];
                for key in preset.items.iter().filter(|it| matches!(it.t.as_str(), "mode" | "limiter" | "cruise")) {
                    if let Some(it) = shown.iter_mut().find(|it| it.t == key.t) {
                        (it.x, it.w) = (key.x, key.w);
                    } else {
                        shown.push(Item { id: "flight-cruise".into(), ..key.clone() });
                    }
                }
            }
            shown.retain(|it| it.t != "systems");
            if let Some(holo) = shown.iter_mut().find(|it| it.t == "holo") {
                holo.h = 19.;
            }
            if strip.width() < 980. && self.focus_view {
                // The details key restores both instrument banks without moving the command deck.
                shown.retain(|it| it.x + it.w <= 12. || (it.x >= 38. && !(12. ..21.).contains(&it.y)));
                for it in &mut shown {
                    if it.x >= 38. {
                        it.x -= 26.;
                        if it.y >= 21. {
                            it.y -= 9.;
                        }
                    }
                }
                cols = 24.;
            } else if strip.width() < 980. {
                shown.retain(|it| it.x >= 12. && it.x + it.w <= 38.);
                for it in &mut shown {
                    it.x -= 12.;
                }
                cols = 26.;
            }
        }
        if self.focus_view
            && (tab.kind != "foot" || env.foot_injuries.is_some())
            && !self.tabs.edit
            && matches!(tab.kind.as_str(), "foot" | "flight")
            && let Some(main) = shown.iter().find(|it| matches!(it.t.as_str(), "holo" | "figure")).cloned()
        {
            shown.retain(|it| it.id == main.id);
            cols = main.w;
            rows = main.h;
            shown[0].x = 0.0;
            shown[0].y = 0.0;
        }
        env.cell = (f64::from(env.canvas.width()) / cols, f64::from(env.canvas.height()) / rows);
        shown
    }

    fn canvas(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        due: Option<bool>,
        party: &mut crate::desk::PartyPanel<'_>,
        items: Vec<Item>,
    ) {
        let painter = ui.painter_at(env.canvas);
        let ctx = ui.ctx().clone();
        // What lies there while an element is being made larger.
        let sized = self.drag.sized();
        let mut wanted = Vec::new();
        let ground = format!(
            "<defs><radialGradient id=\"g\" cx=\".5\" cy=\".45\" r=\".5\" gradientTransform=\"translate(.5 .45) scale(1.8 1.6) translate(-.5 -.45)\"><stop offset=\"0\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></radialGradient></defs><rect width=\"100\" height=\"100\" fill=\"url(#g)\"/>",
            env.colors.glow, env.colors.bg
        );
        wanted.push(Wanted { key: "desk".into(), svg: ground, size: [100.0, 100.0], pixels: [256, 256] });
        let edit = self.tabs.edit && !env.mfd;
        self.drawn.retain(|id, _| items.iter().any(|it| it.id == *id));
        for it in &items {
            if env.mfd && displays::native(it) {
                continue;
            }
            if self.flight_button(env, it) {
                continue;
            }
            let room = sized.as_ref().filter(|(id, _)| *id == it.id).map_or(Room::of(it), |(_, room)| *room);
            let mut now = it.clone();
            (now.x, now.y, now.w, now.h) = (room.x, room.y, room.w, room.h);
            let size = self.inner(env, &now);
            let kind = it.def().kind.as_str();
            let smooth = matches!(kind, "holo" | "figure") || it.t == "pulse";
            let fresh = self.drawn.get(&it.id).is_some_and(|old| {
                due != Some(true)
                    && !(due == Some(false) && smooth)
                    && old.it == now
                    && old.size == size
                    && old.edit == edit
            });
            if !fresh {
                let (svg, model) = self.with_views(&ctx, env, false, self.model_views(env, it), |cx| {
                    let svg = env.render(cx, &now, size);
                    (svg, cx.solid.take())
                });
                let (back, front) = match svg.split_once(CUT) {
                    Some((back, front)) if matches!(kind, "holo" | "figure") => (back.to_string(), front.to_string()),
                    _ => (svg, String::new()),
                };
                let since = self.drawn.get(&it.id).filter(|old| old.solid.is_some()).map_or(env.now, |old| old.since);
                self.drawn.insert(
                    it.id.clone(),
                    Drawn { it: now, size, edit, back, front, solid: model, since, made: env.now },
                );
            }
            let drawn = &self.drawn[&it.id];
            let pixels = [drawn.size.0, drawn.size.1].map(|v| ((v * f64::from(env.scale)).round() as usize).max(1));
            let size = [drawn.size.0, drawn.size.1];
            wanted.push(Wanted { key: it.id.clone(), svg: drawn.back.clone(), size, pixels });
            if !drawn.front.is_empty() {
                wanted.push(Wanted { key: format!("{}-f", it.id), svg: drawn.front.clone(), size, pixels });
            }
        }
        self.pictures.want(&ctx, wanted);
        if let Some(texture) = self.pictures.texture("desk") {
            paint::show(&painter, texture, env.canvas, Color32::WHITE);
        }
        if edit {
            self.editing(ui, env, &items);
        } else {
            for deco in [true, false] {
                for it in items.iter().filter(|it| it.def().deco() == deco) {
                    let rect = env.place(Room::of(it));
                    if it.def().kind == "party" {
                        let rect = rect.shrink(4.0);
                        if rect.is_positive() {
                            let mut panel = ui.new_child(UiBuilder::new().id_salt(&it.id).max_rect(rect));
                            if self.mfd_editor() {
                                panel.disable();
                            }
                            panel.set_clip_rect(rect.intersect(ui.clip_rect()));
                            let styles = &mut panel.style_mut().text_styles;
                            for style in [egui::TextStyle::Small, egui::TextStyle::Body, egui::TextStyle::Button] {
                                if let Some(font) = styles.get_mut(&style) {
                                    font.size = font.size.max(14.);
                                }
                            }
                            egui::Frame::group(panel.style()).show(&mut panel, |ui| {
                                ui.set_min_size(ui.available_size());
                                if it.t == "partyManage" && self.sim.on && self.sim.scene().id == "party" {
                                    self.patrol_controls(ui);
                                    return;
                                }
                                party(
                                    ui,
                                    &it.t,
                                    self.sim.on,
                                    (self.sim.on && self.sim.scene().id == "party")
                                        .then_some((self.sim.step, self.sim.t)),
                                );
                            });
                        }
                    } else if !self.flight_button(env, it) {
                        self.element(&painter, env, it, rect, 1.0);
                    }
                }
            }
            self.presses(ui, env, &items);
            self.glow(&painter, env);
            self.quiet_note(ui, env);
        }
    }

    /// The size an element is drawn in before it is turned.
    fn inner(&self, env: &Env, it: &Item) -> (f64, f64) {
        let gap = if it.def().deco() { 1.0 } else { 4.0 };
        let (w, h) = ((it.w * env.cell.0 - 2.0 * gap).max(4.0), (it.h * env.cell.1 - 2.0 * gap).max(4.0));
        inner_of(it, w, h, env.cell)
    }

    /// Draws an element as it was made last into `rect`.
    pub(super) fn element(&self, painter: &Painter, env: &Env, it: &Item, rect: Rect, alpha: f32) {
        let Some(drawn) = self.drawn.get(&it.id) else { return };
        let size = vec2(drawn.size.0 as f32, drawn.size.1 as f32);
        let turned = it.rot();
        let at = Rect::from_center_size(rect.center(), size);
        let pixels = [drawn.size.0, drawn.size.1].map(|v| (v as f32 * env.scale).round().max(1.0));
        let exact =
            |rect: Rect| Rect::from_min_size(paint::snapped(painter, rect.min), vec2(pixels[0], pixels[1]) / env.scale);
        let show = |texture, alpha: f32| {
            let tint = Color32::WHITE.gamma_multiply(alpha);
            if turned % 90 == 0 && turned != 0 {
                // Turned by a quarter the corner that lies on whole pixels is that of the turned picture.
                let bounds = if turned % 180 == 0 {
                    exact(at)
                } else {
                    let lying = Rect::from_center_size(at.center(), vec2(size.y, size.x));
                    Rect::from_min_size(paint::snapped(painter, lying.min), vec2(pixels[1], pixels[0]) / env.scale)
                };
                let upright = Rect::from_center_size(bounds.center(), vec2(pixels[0], pixels[1]) / env.scale);
                paint::show_turned(painter, texture, upright, turned, tint);
            } else if turned != 0 {
                paint::show_turned(painter, texture, at, turned, tint);
            } else {
                paint::show(painter, texture, exact(at), tint);
            }
        };
        if let Some(texture) = self.pictures.texture(&it.id) {
            show(texture, alpha);
        }
        if let Some(model) = &drawn.solid {
            let class = &self.readings().class;
            let size = [drawn.size.0, drawn.size.1];
            let texture = solid::draw(painter.ctx(), &it.id, class, model, &env.colors, size, pixels.map(|v| v as u32));
            if let Some(texture) = texture {
                let come = if env.calm { 1.0 } else { ((env.now - drawn.since) / 350.0).clamp(0.0, 1.0) as f32 };
                show(texture, alpha * come);
            }
        }
        if !drawn.front.is_empty()
            && let Some(texture) = self.pictures.texture(&format!("{}-f", it.id))
        {
            show(texture, alpha);
        }
    }

    /// Everything on the elements that can be pressed or turned.
    fn presses(&mut self, ui: &mut Ui, env: &Env, items: &[Item]) {
        let base = ui.scope_id();
        let mut seen = HashSet::new();
        self.flight_strip(ui, env, &mut seen);
        for it in items {
            if env.mfd && displays::native(it) {
                self.instrument(ui, env, it, &mut seen);
                continue;
            }
            if self.mfd_editor() {
                continue;
            }
            let flight = self.flight_button(env, it);
            let (w, h) = if flight {
                if env.flight.is_some() {
                    let r = env.place(Room::of(it)).shrink(2.);
                    (r.width().into(), r.height().into())
                } else {
                    self.inner(env, it)
                }
            } else {
                let Some(drawn) = self.drawn.get(&it.id) else { continue };
                drawn.size
            };
            let rect = Rect::from_center_size(env.place(Room::of(it)).center(), vec2(w as f32, h as f32));
            if matches!(it.def().kind.as_str(), "holo" | "figure") {
                self.spin(ui, env, it, rect);
                continue;
            }
            // Switch rows can change columns when zoomed. Never hit-test a
            // different geometry from the texture actually on screen.
            if !flight && !self.pictures.has_size(&it.id, (w, h)) {
                continue;
            }
            for (at, hit) in hits_of(it, w, h).into_iter().enumerate() {
                let id = base.with(("hit", &it.id, at));
                seen.insert(id);
                let spot = Spot {
                    flight,
                    id,
                    around: rect.center(),
                    corner: rect.min + vec2(hit.x as f32, hit.y as f32),
                    shape: shape_points(
                        if flight {
                            "chamfer"
                        } else if it.def().kind == "switches" {
                            "rect"
                        } else {
                            it.shape()
                        },
                        hit.w,
                        hit.h,
                    ),
                    degrees: it.rot(),
                };
                let label = if it.t == hit.act { it.label() } else { "" };
                self.spot(ui, env, &spot, &hit.act, label, it.flag("hold"));
            }
        }
        // The layout changed under a held button: nothing is pressed.
        if self.hold.as_ref().is_some_and(|hold| !seen.contains(&hold.id)) {
            self.hold = None;
        }
    }

    fn spot(&mut self, ui: &mut Ui, env: &Env, spot: &Spot, act: &str, label: &str, held: bool) {
        let d = def(act);
        let reactor = env.mfd && act == "power";
        let hold = !reactor && (d.hold || held);
        let corners: Vec<Pos2> = spot.shape.iter().map(|p| spot.on_screen(*p)).collect();
        // A long press ends as a click, but not as a drag.
        let sense = if hold && !env.mfd { Sense::click_and_drag() } else { Sense::click() };
        if self.mfd_editor() {
            let response = ui.interact(Rect::from_points(&corners), spot.id, Sense::hover());
            self.face(ui, env, &response, act, hold);
            return;
        }
        let response = ui.interact(Rect::from_points(&corners), spot.id, sense);
        let name = if label.is_empty() || d.say.is_some() { d.said() } else { label };
        let spoken = if hold { format!("{name}, удерживать") } else { name.to_string() };
        let guarded = env.mfd || (self.tabs.tab().kind == "flight" && flight::key(act));
        let enabled =
            !guarded || (!self.pending.contains_key(act) && !self.with_cx(ui.ctx(), env, false, |cx| cx.look(act).off));
        let status = if env.mfd {
            self.face(ui, env, &response, act, hold)
        } else if spot.flight {
            self.flight_face(ui, env, &response, act, label, hold)
        } else {
            None
        };
        response.widget_info(|| {
            let name = tr(&spoken);
            let name = status.as_ref().map_or_else(|| name.to_string(), |status| format!("{name}, {status}"));
            WidgetInfo::labeled(Role::Button, enabled, name)
        });
        paint::focus_frame(ui, &response, &env.tints);
        let pointer = ui.ctx().pointer_latest_pos().is_some_and(|at| spot.inside(at));
        let over = response.hovered() && pointer;
        let (pressed, down, fresh_key, key_down) = ui.input(|i| {
            let act_key = |key: &Key| matches!(key, Key::Space | Key::Enter);
            // A key that is held repeats itself; only its first press counts.
            let fresh = i.events.iter().any(
                |event| matches!(event, egui::Event::Key { key, pressed: true, repeat: false, .. } if act_key(key)),
            );
            let key_down = i.key_down(Key::Space) || i.key_down(Key::Enter);
            (i.pointer.primary_pressed(), i.pointer.primary_down(), fresh, key_down)
        });
        // A stationary hold outlasts egui's click timeout. Check all movement, even a
        // drag that returned to its origin within the same frame.
        let stationary = !guarded || !hold || {
            let limit = ui.ctx().options(|o| o.input_options.max_click_dist);
            ui.input(|i| {
                i.pointer.press_origin().is_some_and(|origin| {
                    i.pointer.latest_pos().is_some_and(|p| origin.distance(p) <= limit)
                        && !i
                            .events
                            .iter()
                            .any(|e| matches!(e, egui::Event::PointerMoved(p) if origin.distance(*p) > limit))
                })
            })
        };
        let by_pointer = response.is_pointer_button_down_on() && down && pointer && stationary;
        let focused = response.has_focus() && focus_visible(ui, &response);
        if !enabled {
            if self.hold.as_ref().is_some_and(|h| h.id == spot.id) {
                self.hold = None;
            }
            if self.reactor.is_some_and(|(id, _)| id == spot.id) {
                self.reactor = None;
            }
            if over {
                ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
            }

            return;
        }
        if hold {
            let ours = self.hold.as_ref().filter(|hold| hold.id == spot.id).map(|hold| (hold.since, hold.keyboard));
            match ours {
                None if self.hold.is_none() && ((pressed && by_pointer) || (focused && fresh_key)) => {
                    if self.ready(act, env.now) {
                        let keyboard = !by_pointer;
                        self.hold = Some(Hold { id: spot.id, act: act.into(), since: env.now, keyboard });
                    }
                }
                Some((since, keyboard)) => {
                    // ScrollArea takes drag ownership after egui's click timeout.
                    let still = if keyboard {
                        focused && key_down
                    } else if env.mfd {
                        down && pointer && stationary
                    } else {
                        by_pointer
                    };
                    if !still {
                        self.hold = None;
                        self.say(act, "Удерживайте", 1100.0, false, env.now);
                    } else if env.now - since >= HOLD {
                        let act = self.hold.take().map(|hold| hold.act).unwrap_or_default();
                        self.press(ui.ctx(), env, &act);
                    } else {
                        let share = (env.now - since) / HOLD;
                        let points: Vec<Pos2> = cut_at(&spot.shape, share).iter().map(|p| spot.on_screen(*p)).collect();
                        fill(ui.painter(), &points, faint(env.tints.warn, 0.35));
                    }
                }
                None => {}
            }
        } else if (response.clicked_by(PointerButton::Primary)
            && response.interact_pointer_pos().is_some_and(|at| spot.inside(at) && ui.clip_rect().contains(at))
            && !focused_click(ui))
            || (focused && fresh_key && response.clicked())
        {
            if reactor && self.ready(act, env.now) {
                if self.reactor.take().is_some_and(|(id, until)| id == spot.id && until > env.now) {
                    self.press(ui.ctx(), env, act);
                } else {
                    self.reactor = Some((spot.id, env.now + 4000.));
                }
                ui.ctx().request_repaint();
            } else if !reactor {
                self.press(ui.ctx(), env, act);
            }
        }
        if over {
            fill(ui.painter(), &corners, Color32::from_white_alpha(if by_pointer { 0x1c } else { 0x0d }));
            let off = self.with_cx(ui.ctx(), env, false, |cx| cx.look(act).off);
            ui.ctx().set_cursor_icon(if off { CursorIcon::NotAllowed } else { CursorIcon::PointingHand });
        }
        if let Some(help) = &d.help {
            response.on_hover_text(tr(help));
        }
    }

    /// The model of a ship or of the pilot, turned with the mouse or the keyboard. Only the look of it changes.
    fn spin(&mut self, ui: &mut Ui, env: &Env, it: &Item, rect: Rect) {
        let id = ui.scope_id().with(("spin", &it.id));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| {
            let name = "Модель. Стрелки — поворот и наклон, Q и E — крен, Home — исходный вид";
            WidgetInfo::labeled(Role::Canvas, true, tr(name))
        });
        let kind = if it.def().kind == "figure" || !self.readings().in_ship() { draw::FIGURE } else { draw::HOLO };
        let (views, homing) = if env.mfd {
            let model = self.display_models.entry(it.id.clone()).or_default();
            (&mut model.0, &mut model.1)
        } else {
            (&mut self.tabs.tab_mut().vw, &mut self.homing)
        };
        let by = |views: &mut draw::Views, dx: f64, dy: f64, dz: f64| {
            let now = views.get(kind).copied().unwrap_or_else(|| home(kind));
            views.insert(kind.into(), turn(&now, dx, dy, dz));
        };
        let back = |views: &draw::Views| views.get(kind).copied().map(|view| (kind, view, env.now));
        let before = views.get(kind).copied();
        // Slower than the picture is drawn, the model would jump: only its picture is due, not its fading in.
        let since = self.drawn.get(&it.id).map(|old| old.since);
        let visible = focus_visible(ui, &response);
        if response.drag_started() || (visible && response.clicked()) {
            response.request_focus();
            *homing = None;
        }
        if response.dragged_by(PointerButton::Primary) {
            let moved = response.drag_delta() / 170.0;
            if moved != Vec2::ZERO {
                let (dx, dy) = (f64::from(moved.x), f64::from(moved.y));
                if ui.input(|i| i.modifiers.shift) { by(views, 0.0, 0.0, dx) } else { by(views, dx, dy, 0.0) }
            }
        }
        // Let go of, the model turns back to how it stands by itself.
        if response.drag_stopped() || response.double_clicked() {
            *homing = back(views);
        }
        if let Some((_, from, begun)) = homing.filter(|(of, ..)| *of == kind) {
            let part = if versekit_core::motion::wished() { 1.0 } else { (env.now - begun) / HOMING };
            if part >= 1.0 {
                *homing = None;
                views.remove(kind);
            } else {
                // Sets off and arrives gently.
                let part = part * part * (3.0 - 2.0 * part);
                let view = holo::toward(&from, &holo::resting(kind, env.now, env.calm), part);
                views.insert(kind.into(), view);
            }
            ui.ctx().request_repaint();
        }
        if response.has_focus() && visible {
            let filter = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            let step = 0.13;
            for (key, [dx, dy, dz]) in [
                (Key::ArrowLeft, [-step, 0.0, 0.0]),
                (Key::ArrowRight, [step, 0.0, 0.0]),
                (Key::ArrowUp, [0.0, -step, 0.0]),
                (Key::ArrowDown, [0.0, step, 0.0]),
                (Key::Q, [0.0, 0.0, -step]),
                (Key::E, [0.0, 0.0, step]),
            ] {
                if ui.input(|i| i.key_pressed(key)) {
                    *homing = None;
                    by(views, dx, dy, dz);
                }
            }
            if ui.input(|i| i.key_pressed(Key::Home)) {
                *homing = back(views);
            }
        }
        let over = ui.ctx().pointer_latest_pos().is_some_and(|at| rect.contains(at)) && response.contains_pointer();
        if over && matches!(self.pop, Pop::None) {
            let icon = if response.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab };
            ui.ctx().set_cursor_icon(icon);
        }
        let shown = ui.ctx().animate_bool_with_time(id.with("bar"), over || response.has_focus(), 0.15);
        if shown > 0.0 {
            let turned = views.contains_key(kind);
            let roll = std::f64::consts::PI / 12.0;
            let mut list = vec![("Крен влево", paint::UNDO, -roll), ("Крен вправо", paint::REDO, roll)];
            if turned {
                list.push(("Исходный вид", paint::RESET, 0.0));
            }
            let mut at = pos2(rect.right() - 10.0 - list.len() as f32 * 34.0 + 4.0, rect.top() + 10.0);
            for (name, icon, roll) in list {
                let place = Rect::from_min_size(at, vec2(30.0, 28.0));
                let button = paint::area(ui, id.with(name), place, name, &env.tints);
                let ground = if button.hovered() { env.tints.sel2 } else { env.tints.sel };
                paint::frame(ui.painter(), place, 6.0, ground.gamma_multiply(shown), Stroke::NONE);
                symbol(ui.painter(), place.center(), icon, 16.0, env.tints.text.gamma_multiply(shown));
                if focus_visible(ui, &button) && button.on_hover_text(tr(name)).clicked() {
                    if roll == 0.0 {
                        *homing = back(views);
                    } else {
                        *homing = None;
                        by(views, 0.0, 0.0, roll);
                    }
                }
                at.x += 34.0;
            }
        }
        if self.turned.remove(&it.id) || before != views.get(kind).copied() || !self.drawn.contains_key(&it.id) {
            self.redraw(ui.ctx(), env, it, since);
            ui.ctx().request_repaint();
        }
    }

    /// Makes the picture of `it` anew within the frame.
    fn redraw(&mut self, ctx: &Context, env: &Env, it: &Item, since: Option<f64>) {
        let size = self.inner(env, it);
        let (svg, solid) = self
            .with_views(ctx, env, false, self.model_views(env, it), |cx| (env.render(cx, it, size), cx.solid.take()));
        let since = since.unwrap_or(env.now);
        // Only the model follows every movement; the platform under it comes after, it takes as long to draw.
        let every = if versekit_core::motion::light() { 160.0 } else { 48.0 };
        if let Some(old) = self.drawn.get_mut(&it.id)
            && old.size == size
            && env.now - old.made < every
        {
            (old.solid, old.since) = (solid, since);
            // Still due when the turning ends within that time.
            self.turned.insert(it.id.clone());
            return;
        }
        let (back, front) = svg.split_once(CUT).map_or((svg.clone(), String::new()), |(a, b)| (a.into(), b.into()));
        let made = env.now;
        self.drawn.insert(it.id.clone(), Drawn { it: it.clone(), size, edit: false, back, front, solid, since, made });
    }

    pub(super) fn card_picture(&self, key: &str) -> Option<egui::TextureId> {
        self.pictures.texture(key)
    }

    pub(super) fn card_pictures(&mut self, ctx: &Context, wanted: Vec<Wanted>) {
        self.pictures.want(ctx, wanted);
    }

    /// The red edge of the desk while someone aims at the ship or a missile comes.
    fn glow(&mut self, painter: &Painter, env: &Env) {
        let threat =
            if self.tabs.saved.fx == "full" { self.with_cx(painter.ctx(), env, false, |cx| cx.threat()) } else { "" };
        let wave = |from: f64, to: f64, half: f64| {
            let t = (env.now / half).rem_euclid(2.0);
            let t = if t > 1.0 { 2.0 - t } else { t };
            from + (to - from) * (0.5 - 0.5 * (t * std::f64::consts::PI).cos())
        };
        let alpha = match threat {
            "lock" if env.calm => 0.55,
            "miss" if env.calm => 0.9,
            "lock" => wave(0.25, 0.65, 840.0),
            "miss" => wave(0.35, 1.0, 250.0),
            _ => 0.0,
        };
        // It fades within half a second once the danger is over.
        let id = Id::unique("desk-glow");
        let shown = painter.ctx().animate_value_with_time(id, alpha as f32, if threat.is_empty() { 0.5 } else { 0.0 });
        if shown <= 0.004 {
            return;
        }
        let r = env.canvas;
        let bad = env.tints.bad;
        // The shadow of the approved page: blurred over 90 points, its edge 8 points inside. The line around it covers
        // the first two.
        let clear = |depth: f32| {
            let x = (depth - 8.0) / 63.64;
            0.5 * (1.0 + (x * 1.128 + 0.1 * x.powi(3)).tanh())
        };
        const REACH: f32 = 124.0;
        const STEPS: usize = 16;
        let places = |long: f32| -> Vec<f32> {
            let reach = REACH.min(long / 2.0);
            let one = (0..=STEPS).map(|step| 2.0 + (reach - 2.0) * step as f32 / STEPS as f32);
            one.clone().chain(one.rev().map(|at| long - at)).collect()
        };
        let (across, along) = (places(r.width()), places(r.height()));
        let mut mesh = Mesh::default();
        for y in &along {
            for x in &across {
                let free = clear(*x) * clear(r.width() - x) * clear(*y) * clear(r.height() - y);
                mesh.colored_vertex(r.min + vec2(*x, *y), faint(bad, 0.73 * (1.0 - free) * shown));
            }
        }
        let row = across.len();
        for y in 0..along.len() - 1 {
            for x in 0..row - 1 {
                // Nothing shines in the middle.
                if x == STEPS && y == STEPS {
                    continue;
                }
                let at = (y * row + x) as u32;
                let below = at + row as u32;
                mesh.add_triangle(at, at + 1, below + 1);
                mesh.add_triangle(at, below + 1, below);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(2.0, faint(bad, shown)), StrokeKind::Inside);
    }

    /// What stands on the desk while there is nothing to show.
    fn quiet_note(&mut self, ui: &mut Ui, env: &Env) {
        if self.on() {
            return;
        }
        let words =
            if self.off_by_player { "Включите телеметрию" } else { "Игра не запущена" };
        let painter = ui.painter().clone();
        let main = paint::Push { main: true, ..Default::default() };
        let plain = paint::Push::default();
        let (a, b) = ("Запустить симулятор", "Подключение");
        let widths = [
            wide(&painter, words, medium(14.0)),
            paint::push_width(&painter, a, main),
            paint::push_width(&painter, b, plain),
        ];
        let size = vec2(widths.iter().sum::<f32>() + 24.0 + 32.0, 54.0);
        let rect =
            Rect::from_min_size(pos2(env.canvas.center().x - size.x / 2.0, env.canvas.bottom() - 36.0 - size.y), size);
        painter.add(shadow(rect, 26, 10, 30, 0xaa));
        paint::frame(&painter, rect, 26.0, env.tints.pop, Stroke::new(1.0, env.tints.line2));
        let mut x = rect.left() + 19.0;
        write(&painter, pos2(x, rect.center().y), Align2::LEFT_CENTER, words, medium(14.0), env.tints.text);
        x += widths[0] + 12.0;
        if paint::push(ui, ui.scope_id().with("simstart"), pos2(x, rect.top() + 11.0), a, main, &env.tints).clicked() {
            self.start_sim();
        }
        x += widths[1] + 12.0;
        if paint::push(ui, ui.scope_id().with("connect"), pos2(x, rect.top() + 11.0), b, plain, &env.tints).clicked() {
            self.asked = Some(Asked::Connect);
        }
    }

    // The row of tabs.

    fn summary(&mut self, ui: &mut Ui, env: &mut Env) {
        let metrics = [
            ("speed", "tm_w_tempo", "m/s"),
            ("alt", "h_absolute_altitude", "m"),
            ("heading", "tm_w_kurs", "°"),
            ("boost", "tm_w_boost_vorrat", "%"),
        ];
        let mut metrics = metrics.to_vec();
        let bar = Rect::from_min_size(env.canvas.min, vec2(env.canvas.width(), 52.0));
        env.canvas.min.y += 56.0;
        let mut bar = bar;
        if self.tabs.tab().kind == "panel" {
            let ship = Rect::from_min_size(bar.min, vec2((bar.width() * 0.245).min(240.), bar.height()));
            bar.min.x = ship.right() + 4.0;
            let extra =
                [("vspeed", "", "m/s"), ("gear", "", ""), ("mode", "", ""), ("g", "", "g"), ("hydrogen", "", "%")];
            metrics.extend(extra.into_iter().take((bar.width() as usize / 112).saturating_sub(4)));
            let painter = ui.painter_at(ship);
            painter.rect_filled(ship, 3.0, env.tints.hov);
            let name = &self.readings().ship_name;
            let text = if self.on() && self.readings().link && !name.is_empty() { name.as_str() } else { "—" };
            painter.text(ship.min + vec2(10.0, 5.0), Align2::LEFT_TOP, t("tm_g_schiff"), medium(14.0), env.tints.acc);
            painter.text(ship.min + vec2(10.0, 21.0), Align2::LEFT_TOP, text, semi(18.0), env.tints.text);
        }
        if self.tabs.tab().kind == "flight" && (bar.width() >= 840. || self.focus_view) && !self.factory_grid("flight")
        {
            if bar.width() < 700. {
                metrics.retain(|(key, _, _)| matches!(*key, "speed" | "heading"));
            }
            metrics.extend([("radarAlt", "", "m"), ("vspeed", "", "m/s")]);
        }
        let width = (bar.width() - if self.tabs.tab().kind == "flight" { 40.0 } else { 0.0 }) / metrics.len() as f32;
        for (i, (key, label, unit)) in metrics.into_iter().enumerate() {
            let pos = bar.min + vec2(width * i as f32, 0.0);
            let area = Rect::from_min_size(pos, vec2(width - 3.0, bar.height()));
            let painter = ui.painter_at(area);
            painter.rect_filled(area, 3.0, env.tints.hov);
            let v = self.readings().n(key);
            let value = if !self.on() || !self.readings().link || (label.is_empty() && !self.readings().in_ship()) {
                "—".to_owned()
            } else if matches!(key, "gear" | "mode") {
                let word = self.with_cx(ui.ctx(), env, false, |cx| cx.told(key).word);
                if word.is_empty() { "—".into() } else { tr(&word).into_owned() }
            } else if !v.is_finite() || (matches!(key, "radarAlt" | "vspeed") && self.readings().vehicle()) {
                "—".to_owned()
            } else if matches!(key, "temp" | "g" | "vspeed" | "radarAlt") {
                format!("{v:.1} {unit}")
            } else {
                format!("{v:.0} {unit}")
            };
            let label = match key {
                "radarAlt" if bar.width() < 840. => "AGL".into(),
                "vspeed" if bar.width() < 840. && self.tabs.tab().kind == "flight" => "V/S".into(),
                _ if label.is_empty() => tr(&def(key).name).into_owned(),
                _ => t(label).to_string(),
            };
            let mut size = 21.;
            while size > 10. && wide(&painter, &value, semi(size)) > area.width() - 15. {
                size -= 1.;
            }
            painter.text(pos + vec2(12.0, 5.0), Align2::LEFT_TOP, label, medium(14.0), env.tints.mute);
            painter.text(pos + vec2(12.0, 21.0), Align2::LEFT_TOP, value, semi(size), env.tints.text);
        }
        if self.tabs.tab().kind == "flight" {
            let rect = Rect::from_min_size(pos2(bar.right() - 38.0, bar.top()), vec2(38.0, bar.height()));
            if ui
                .put(rect, egui::Button::new(if self.focus_view { "+" } else { "−" }))
                .on_hover_text(t("h_details"))
                .clicked()
            {
                self.focus_view = !self.focus_view;
                self.quiet = env.now + 250.0;
            }
        }
    }

    fn top(&mut self, ui: &mut Ui, env: &Env, bar: Rect) {
        let t = env.tints.clone();
        let painter = ui.painter_at(bar);
        painter.rect_filled(bar, CornerRadius::ZERO, t.bg);
        let under = Rect::from_min_max(pos2(bar.left(), bar.bottom() - 1.0), bar.max);
        painter.rect_filled(under, CornerRadius::ZERO, t.line);
        let left = self.tools(ui, env, bar);
        if self.mfd_editor() {
            let hint = if left - bar.left() < 770. {
                tr("Страница • Обмен • Видимость")
            } else {
                tr("Заголовок — выбрать страницу   •   Стрелки — поменять местами   •   Прибор — скрыть или показать")
            };
            let hint =
                if self.sim.on { format!("{}  ·  {hint}", tr("Симулятор")) } else { hint.into_owned() };
            let line = paint::line(&painter, &hint, semi(15.), t.text, (left - bar.left() - 20.).max(1.));
            painter.galley(bar.left_center() + vec2(10., -line.size().y / 2.), line, t.text);
            return;
        }
        let room = left - 10.0 - (bar.left() + 10.0);
        let edit = self.tabs.edit;
        let count = self.tabs.saved.tabs.len();
        let free = room - if edit { 130.0 } else { 0.0 };
        let most = (((free - 90.0) / 150.0).floor() as usize).max(1);
        let over = count as f32 * 150.0 > free;
        let at = self.tabs.saved.at;
        if !edit && over && free < 330. {
            // Reserve the simulator area before fitting the current tab and situation.
            let own = !self.tabs.tab().sit.is_empty();
            let available = (left - bar.left() - 12.).max(40.);
            let w = if own && available >= 100. { available - 44. } else { available };
            let rect = Rect::from_min_size(bar.min + vec2(4., 3.), vec2(w, bar.height() - 6.));
            let name = &self.tabs.tab().name;
            let response = paint::area(ui, ui.scope_id().with("more"), rect, name, &t);
            let line = paint::line(&painter, name, semi(16.), t.text, (w - 32.).max(1.));
            painter.galley(rect.left_center() + vec2(5., -line.size().y / 2.), line, t.text);
            symbol(&painter, rect.right_center() - vec2(13., 0.), paint::DOWN, 18., t.acc);
            if response.clicked() {
                let rows =
                    (0..count).map(|i| Row::new(&self.tabs.saved.tabs[i].name, Do::Go(i)).ticked(i == at)).collect();
                self.menu(rect, rows, "");
            }
            if own && available >= 100. {
                let r = Rect::from_min_size(rect.right_top() + vec2(3., 0.), vec2(40., rect.height()));
                let sit = self.tabs.shown().to_string();
                if chip_button(ui, ui.scope_id().with("sitchip"), r, "•••", &sit, &t, None)
                    .on_hover_text(tr(sit_name(&sit)))
                    .clicked()
                {
                    self.sit_menu(r);
                }
            }
            return;
        }
        let mut shown: Vec<usize> = (0..count).collect();
        if over {
            shown.truncate(most);
            if !shown.contains(&at)
                && let Some(last) = shown.last_mut()
            {
                *last = at;
            }
        }
        if let Some(drag) = &self.tab_drag {
            shown = drag.order.clone();
        }
        let mut x = bar.left() + 10.0;
        let mut places = Vec::new();
        for i in shown.clone() {
            let rect = self.tab(ui, env, bar, i, x);
            places.push((i, rect));
            x = rect.right() + 2.0;
        }
        self.drag_tab(ui, env, &places);
        if over {
            let words = wide(ui.painter(), "Ещё", semi(16.0));
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(32.0 + words + 24.0, bar.height() - 1.0));
            let response = paint::area(ui, ui.scope_id().with("more"), rect, "Ещё", &t);
            let ink = if response.hovered() { t.text } else { t.mute };
            write(ui.painter(), pos2(x + 16.0, rect.center().y - 1.5), Align2::LEFT_CENTER, "Ещё", semi(16.0), ink);
            symbol(ui.painter(), pos2(x + 16.0 + words + 14.0, rect.center().y - 1.5), paint::DOWN, 20.0, ink);
            if response.clicked() {
                let rows =
                    (0..count).map(|i| Row::new(&self.tabs.saved.tabs[i].name, Do::Go(i)).ticked(i == at)).collect();
                self.menu(rect, rows, "");
            }
            x = rect.right() + 2.0;
        }
        if edit {
            let words = wide(ui.painter(), "Вкладка", semi(16.0));
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(32.0 + words + 28.0, bar.height() - 1.0));
            let response = paint::area(ui, ui.scope_id().with("newtab"), rect, "Новая вкладка", &t);
            let ink = if response.hovered() { t.text } else { t.mute };
            symbol(ui.painter(), pos2(x + 26.0, rect.center().y - 1.5), paint::PLUS, 20.0, ink);
            let words = pos2(x + 44.0, rect.center().y - 1.5);
            write(ui.painter(), words, Align2::LEFT_CENTER, "Вкладка", semi(16.0), ink);
            if response.clicked() {
                self.pop = Pop::None;
                self.tabs.add_tab();
                let at = self.tabs.saved.at;
                self.naming = Some((at, self.tabs.saved.tabs[at].name.clone(), true));
            }
        }
    }

    /// One tab with its name, and the situation or its menu on the open one.
    fn tab(&mut self, ui: &mut Ui, env: &Env, bar: Rect, i: usize, x: f32) -> Rect {
        let t = &env.tints;
        let (open, edit) = (i == self.tabs.saved.at, self.tabs.edit);
        let name = self.tabs.saved.tabs[i].name.clone();
        let naming = self.naming.as_ref().is_some_and(|(at, ..)| *at == i);
        let words = if naming { 130.0 } else { wide(ui.painter(), &name, semi(16.0)).min(180.0) };
        let sit = self.tabs.shown().to_string();
        let own = !self.tabs.tab().sit.is_empty();
        let chip = (open && !edit && own).then(|| {
            let fixed = if self.tabs.tab().pin == AUTO { "" } else { "Закреплено: " };
            format!("{fixed}{}", sit_name(&sit))
        });
        let more = match &chip {
            Some(text) => 8.0 + wide(ui.painter(), text, medium(14.0)) + 20.0,
            None if open && edit => 28.0,
            None => 0.0,
        };
        let mut rect = Rect::from_min_size(pos2(x, bar.top()), vec2(32.0 + words + more, bar.height() - 1.0));
        let place = rect;
        let dragged = self.tab_drag.as_ref().filter(|drag| drag.moved && drag.from == i);
        if let Some(drag) = dragged
            && let Some(at) = ui.ctx().pointer_latest_pos()
        {
            rect = rect.translate(vec2(at.x - drag.grab - rect.left(), 0.0));
        }
        let id = ui.scope_id().with(("tab", i));
        let sense = if edit { Sense::click_and_drag() } else { Sense::click() };
        let response = ui.interact(rect, id, sense).on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, open, tr(&name)));
        paint::focus_frame(ui, &response, t);
        let painter = ui.painter().with_clip_rect(bar);
        if dragged.is_some() {
            painter.add(shadow(rect, 0, 6, 18, 0xaa));
            painter.rect_filled(rect, CornerRadius::ZERO, t.sel);
        } else if open {
            painter.rect_filled(rect, CornerRadius::ZERO, t.hov);
        }
        if open {
            let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
            painter.rect_filled(line, CornerRadius::ZERO, t.acc);
        }
        let middle = rect.center().y - 1.5;
        let ink = if open || response.hovered() { t.text } else { t.mute };
        if naming {
            self.name_field(
                ui,
                env,
                Rect::from_center_size(pos2(rect.left() + 16.0 + 65.0, middle), vec2(130.0, 30.0)),
            );
        } else {
            let written = paint::line(&painter, &name, semi(16.0), ink, 180.0);
            painter.galley(pos2(rect.left() + 16.0, middle - written.size().y / 2.0), written, ink);
        }
        let mut other = false;
        if let Some(text) = chip {
            let place =
                Rect::from_min_size(pos2(rect.left() + 16.0 + words + 8.0, middle - 13.0), vec2(more - 8.0, 26.0));
            if chip_button(ui, ui.scope_id().with("sitchip"), place, &text, &sit, t, None)
                .on_hover_text(tr("Ситуация"))
                .clicked()
            {
                self.sit_menu(place);
            }
            other = ui.ctx().pointer_latest_pos().is_some_and(|at| place.contains(at));
        } else if open && edit && !naming {
            let place = Rect::from_center_size(pos2(rect.left() + 16.0 + words + 18.0, middle - 1.0), vec2(20.0, 26.0));
            let more = paint::area(ui, ui.scope_id().with("tabmenu"), place, "Действия с вкладкой", t);
            symbol(&painter, place.center(), paint::MORE, 20.0, t.text);
            if more.clicked() {
                self.tab_menu(place, i);
            }
            other = ui.ctx().pointer_latest_pos().is_some_and(|at| place.contains(at));
        }
        if response.clicked() && !other && !naming {
            self.go(i, env.now);
        }
        if edit && !naming {
            if response.drag_started()
                && let Some(at) = ui.input(|i| i.pointer.press_origin())
            {
                let order = (0..self.tabs.saved.tabs.len()).collect();
                self.tab_drag = Some(TabDrag { from: i, grab: at.x - place.left(), start: at, moved: false, order });
            }
            if response.has_focus() {
                let count = self.tabs.saved.tabs.len();
                let step = ui.input_mut(|input| {
                    i32::from(input.consume_key(egui::Modifiers::ALT, Key::ArrowRight))
                        - i32::from(input.consume_key(egui::Modifiers::ALT, Key::ArrowLeft))
                });
                let to = i as i32 + step;
                if step != 0 && (0..count as i32).contains(&to) {
                    let mut order: Vec<usize> = (0..count).collect();
                    order.swap(i, to as usize);
                    self.tabs.reorder(&order);
                    ui.memory_mut(|memory| memory.request_focus(ui.scope_id().with(("tab", to as usize))));
                }
            }
            response.on_hover_text(tr("Потяните, чтобы переставить"));
        }
        place
    }

    fn drag_tab(&mut self, ui: &mut Ui, env: &Env, places: &[(usize, Rect)]) {
        let Some(drag) = &mut self.tab_drag else { return };
        let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        if let Some(at) = at.filter(|_| down) {
            drag.moved |= (at.x - drag.start.x).abs() >= 6.0;
            if drag.moved
                && let Some(here) = places.iter().position(|(i, _)| *i == drag.from)
            {
                self.pop = Pop::None;
                let middle = at.x - drag.grab + places[here].1.width() / 2.0;
                if here > 0 && middle < places[here - 1].1.center().x {
                    drag.order.swap(here, here - 1);
                } else if here + 1 < places.len() && middle > places[here + 1].1.center().x {
                    drag.order.swap(here, here + 1);
                }
            }
            ui.ctx().request_repaint();
            return;
        }
        let drag = self.tab_drag.take();
        if let Some(drag) = drag.filter(|drag| drag.moved && !drag.order.is_sorted()) {
            self.tabs.reorder(&drag.order);
            self.quiet = env.now + 250.0;
        }
    }

    /// The right end of the row; tells where it begins.
    fn tools(&mut self, ui: &mut Ui, env: &Env, bar: Rect) -> f32 {
        let t = &env.tints;
        let middle = bar.top() + (bar.height() - 1.0) / 2.0;
        let mut right = bar.right() - 10.0;
        let id = ui.scope_id();
        let mut put = |ui: &mut Ui, tool: Tool, key: &str| -> Response {
            let at = pos2(right - tool.width(ui.painter()), middle);
            let response = tool.show(ui, id.with(key), at, t);
            right = at.x - 8.0;
            response
        };
        if self.tabs.edit {
            let done = Tool { text: "Готово", main: true, ..Tool::icon(paint::CHECK, "Готово") };
            if put(ui, done, "done").clicked() {
                self.set_edit(false);
                return right;
            }
            if self.mfd_editor() {
                let off = !self.tabs.can_redo();
                if put(ui, Tool { off, ..Tool::icon(paint::REDO, "Повторить") }, "redo").clicked() {
                    self.tabs.redo();
                    self.display_menu = None;
                }
                let off = !self.tabs.can_undo();
                if put(ui, Tool { off, ..Tool::icon(paint::UNDO, "Отменить") }, "undo").clicked() {
                    self.tabs.undo();
                    self.display_menu = None;
                }
                return right;
            }
            let lit = self.sim.on;
            if put(ui, Tool { lit, ..Tool::icon(paint::FLASK, "Симулятор") }, "flask").clicked() {
                if self.panel.open { self.panel.open = false } else { self.start_sim() }
            }
            let shipped = self.tabs.is_shipped(self.tabs.saved.at);
            let name = if shipped {
                "Вернуть вкладку по умолчанию"
            } else {
                "У своей вкладки нет вида по умолчанию"
            };
            if put(ui, Tool { off: !shipped, ..Tool::icon(paint::RESET, name) }, "todef").clicked() && shipped {
                self.run(Do::Default(self.tabs.saved.at), env);
            }
            let off = !self.tabs.can_redo();
            if put(ui, Tool { off, ..Tool::icon(paint::REDO, "Повторить") }, "redo").clicked() {
                self.pop = Pop::None;
                self.tabs.redo();
            }
            let off = !self.tabs.can_undo();
            if put(ui, Tool { off, ..Tool::icon(paint::UNDO, "Отменить") }, "undo").clicked() {
                self.pop = Pop::None;
                self.tabs.undo();
            }
            let add = put(ui, Tool::icon(paint::PLUS, "Добавить элемент"), "addany");
            if add.clicked() {
                self.pick(None, add.rect);
            }
            let sit = self.tabs.sit.clone();
            let own = sit == BASE || self.tabs.tab().sit.contains_key(&sit);
            let text = format!("{}{}", sit_name(&sit), if own { "" } else { " (как обычно)" });
            let width = wide(ui.painter(), &text, medium(14.0)) + 20.0 + 26.0;
            let place = Rect::from_min_size(pos2(right - width, middle - 13.0), vec2(width, 26.0));
            let chip = chip_button(ui, id.with("sitedit"), place, &text, &sit, t, Some(paint::DOWN));
            if chip.on_hover_text(tr("Для какой ситуации раскладка")).clicked() {
                self.sit_menu(place);
            }
            right = place.left() - 8.0;
        } else if put(ui, Tool::icon(paint::PENCIL, "Править раскладку"), "pencil").clicked() {
            self.set_edit(true);
        }
        let tool = Tool::icon(paint::SHARE, "Экспорт и импорт пресетов");
        let at = pos2(right - tool.width(ui.painter()), middle);
        let share = tool.show(ui, id.with("share"), at, t);
        right = at.x - 8.0;
        if share.clicked() {
            let rows = vec![
                Row::new("Экспорт пресетов", Do::Export).icon(paint::UP),
                Row::new("Импорт пресетов", Do::Import).icon(paint::DOWN),
            ];
            self.menu(share.rect, rows, "");
        }
        if self.sim.on {
            right = self.sim_mark(ui, env, right, middle);
        }
        if self.tabs.tab().kind == "panel" && !self.tabs.edit && (self.full_panel || self.custom_panel()) {
            right = self.display_toggle(ui, env, right, middle);
        }
        right
    }

    /// Says that nothing shown comes from the game.
    fn sim_mark(&mut self, ui: &mut Ui, env: &Env, right: f32, middle: f32) -> f32 {
        let dark = Color32::from_rgb(0x2a, 0x1a, 0x00);
        let game = self.linked || self.game_shown;
        let mut parts: Vec<(&str, bool)> = Vec::new();
        if game && self.tabs.tab().kind == "panel" && !self.tabs.edit && right - ui.min_rect().left() < 500. {
            parts.extend([("Симулятор", false), ("Перейти к игре", true)]);
        } else {
            if game {
                parts.extend([("Игра запущена", false), ("Перейти к игре", true)]);
            } else {
                parts.push(("Симулятор", false));
            }
            parts.push(("Выключить", true));
        }
        let painter = ui.painter().clone();
        let widths: Vec<f32> = parts
            .iter()
            .enumerate()
            .map(|(i, (text, _))| {
                wide(&painter, text, semi(14.0))
                    + if i > 0 {
                        16.0
                    } else if game {
                        0.0
                    } else {
                        8.0
                    }
            })
            .collect();
        let width = widths.iter().sum::<f32>() + 8.0 * (parts.len() - 1) as f32 + 16.0;
        let rect = Rect::from_min_size(pos2(right - width, middle - 16.0), vec2(width, 32.0));
        paint::frame(&painter, rect, 7.0, env.tints.warn, Stroke::NONE);
        let mut x = rect.left() + 12.0;
        for ((text, button), width) in parts.iter().zip(widths) {
            let place = Rect::from_min_size(pos2(x, middle - 13.0), vec2(width, 26.0));
            let first = !*button;
            if !(first && game) {
                let response = paint::area(ui, ui.scope_id().with(("sim", *text)), place, text, &env.tints);
                if *button || response.hovered() {
                    paint::frame(&painter, place, 5.0, Color32::from_black_alpha(0x22), Stroke::NONE);
                }
                let response =
                    if first { response.on_hover_text(tr("Открыть симулятор")) } else { response };
                if response.clicked() {
                    match *text {
                        "Симулятор" => self.panel.open = !self.panel.open,
                        "Перейти к игре" => {
                            self.stop_sim();
                            if !self.linked {
                                self.say_below("В программе здесь включатся данные игры", false, env.now);
                            }
                        }
                        _ => self.stop_sim(),
                    }
                }
            }
            write(&painter, place.center(), Align2::CENTER_CENTER, text, semi(14.0), dark);
            x = place.right() + 8.0;
        }
        rect.left() - 8.0
    }
}

/// A place that can be pressed, turned with its element.
struct Spot {
    flight: bool,
    id: Id,
    around: Pos2,
    corner: Pos2,
    shape: Vec<Pos2>,
    degrees: i32,
}

impl Spot {
    fn on_screen(&self, at: Pos2) -> Pos2 {
        paint::turned(self.corner + at.to_vec2(), self.around, self.degrees)
    }

    fn inside(&self, at: Pos2) -> bool {
        let at = (paint::turned(at, self.around, -self.degrees) - self.corner).to_pos2();
        let n = self.shape.len();
        (0..n).all(|i| {
            let (a, b) = (self.shape[i], self.shape[(i + 1) % n]);
            (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x) >= -0.01
        })
    }
}

/// The outline [`draw::shape_path`] draws, as points clockwise.
fn shape_points(shape: &str, w: f64, h: f64) -> Vec<Pos2> {
    let (p, m) = (1.0, w.min(h));
    let at = |x: f64, y: f64| pos2(x as f32, y as f32);
    let arc = |out: &mut Vec<Pos2>, cx: f64, cy: f64, r: f64, from: f64, share: f64| {
        for step in 0..=10 {
            let a = (from + share * f64::from(step) / 10.0) * std::f64::consts::TAU;
            out.push(at(cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    let mut out = Vec::new();
    match shape {
        "circle" => {
            for quarter in 0..4 {
                arc(&mut out, w / 2.0, h / 2.0, m / 2.0 - p, f64::from(quarter) / 4.0, 0.25);
            }
        }
        "round" | "pill" => {
            let q = if shape == "round" { (m / 3.0).min(10.0) } else { m / 2.0 - p };
            arc(&mut out, w - p - q, p + q, q, 0.75, 0.25);
            arc(&mut out, w - p - q, h - p - q, q, 0.0, 0.25);
            arc(&mut out, p + q, h - p - q, q, 0.25, 0.25);
            arc(&mut out, p + q, p + q, q, 0.5, 0.25);
        }
        "chamfer" => {
            let c = (m / 3.0).min(14.0);
            out.extend([
                at(p + c, p),
                at(w - p, p),
                at(w - p, h - p - c),
                at(w - p - c, h - p),
                at(p, h - p),
                at(p, p + c),
            ]);
        }
        _ => out.extend([at(p, p), at(w - p, p), at(w - p, h - p), at(p, h - p)]),
    }
    out
}

/// The part of `shape` left of `share` of its width.
fn cut_at(shape: &[Pos2], share: f64) -> Vec<Pos2> {
    let to = shape.iter().map(|p| p.x).fold(0.0, f32::max) * share as f32;
    let mut out = Vec::new();
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        if a.x <= to {
            out.push(*a);
        }
        if (a.x <= to) != (b.x <= to) {
            let t = (to - a.x) / (b.x - a.x);
            out.push(pos2(to, a.y + (b.y - a.y) * t));
        }
    }
    out
}

fn fill(painter: &Painter, points: &[Pos2], color: Color32) {
    if points.len() > 2 {
        painter.add(Shape::convex_polygon(points.to_vec(), color, Stroke::NONE));
    }
}

/// Scrolling may take several frames. Ignore keyboard activation until the control is visible.
fn focus_visible(ui: &Ui, response: &Response) -> bool {
    if response.gained_focus() && !ui.clip_rect().contains_rect(response.rect) {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    ui.clip_rect().contains(response.rect.center())
}

/// Whether the click of this frame came from the keyboard.
fn focused_click(ui: &Ui) -> bool {
    ui.input(|i| !i.pointer.any_released() && !i.pointer.any_click())
}

pub(super) fn shadow(rect: Rect, radius: u8, down: i8, blur: u8, alpha: u8) -> Shape {
    let look = egui::Shadow { offset: [0, down], blur, spread: 0, color: Color32::from_black_alpha(alpha) };
    look.as_shape(rect, CornerRadius::same(radius)).into()
}

/// The situation in a capsule.
fn chip_button(ui: &Ui, id: Id, rect: Rect, text: &str, sit: &str, t: &Tints, icon: Option<&'static str>) -> Response {
    let response = paint::area(ui, id, rect, text, t);
    let ink = match sit {
        "combat" => t.bad,
        "nav" => t.acc,
        "landing" => t.warn,
        _ => t.text,
    };
    let edge = if sit == BASE { t.line2 } else { ink };
    paint::frame(ui.painter(), rect, 13.0, Color32::TRANSPARENT, Stroke::new(1.0, edge));
    write(ui.painter(), pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, text, medium(14.0), ink);
    if let Some(icon) = icon {
        symbol(ui.painter(), pos2(rect.right() - 20.0, rect.center().y), icon, 20.0, ink);
    }
    response
}
