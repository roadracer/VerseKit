// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

use egui::Ui;
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use versekit_core::orgstd::{
    OrgError,
    hub::{Hub, Login, SOCIAL_ORIGIN},
};

mod calendar;
mod fleet;
mod live;
mod sample;
pub const PAGE: &str = "hk_operations";
const TABS: [&str; 4] = ["Группа", "Друзья", "Поиск группы", "Календарь"];

#[derive(Default)]
pub struct Operations {
    tab: usize,
    live: live::Live,
    fleet: bool,
    fleet_ship: String,
    fleet_page: usize,
    account: Option<(String, u64)>,
    pending: Option<Receiver<Result<Value, OrgError>>>,
    next: Option<Instant>,
    data: Value,
    error: Option<String>,
    login_required: bool,
    posting: bool,
    invite: Value,
    notice: String,
    pub(crate) notification: Option<String>,
    title: String,
    code: String,
    place: String,
    ship: String,
    online_only: bool,
    query: String,
    listing: String,
    needed: String,
    vessel: String,
    assembly: String,
    filter: String,
    selected: String,
    calendar: calendar::Calendar,
}
fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn flag(v: &Value, k: &str) -> bool {
    v[k] == true
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn entry(ui: &mut Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).char_limit(80).desired_width(220.0));
}
fn action(ui: &mut Ui, label: &str, cmd: &mut Option<Value>, value: Value) {
    if ui.button(label).clicked() {
        *cmd = Some(value);
    }
}
fn role(key: &str) -> &str {
    match key {
        "pilot" => "Пилот",
        "gunner" => "Стрелок",
        "passenger" => "Пассажир",
        "crew" => "Экипаж",
        "" => "Роль не указана",
        other => other,
    }
}
fn readings<'a>(live: &'a live::Live, room: &'a Value, member: &str, demo: bool) -> Option<&'a Value> {
    if demo { room["preview_metrics"].get(member) } else { live.metrics(member) }
}
fn model_name(class: &str) -> String {
    class.split_once('_').map_or(class, |(_, model)| model).replace('_', " ")
}
fn metrics_line(metrics: Option<&Value>, heading: &str, manual_place: &str) -> String {
    let v = metrics.unwrap_or(&Value::Null);
    let mut parts = Vec::new();
    let heading = heading.replace(' ', "_");
    if let Some(ship) = v["ship"].as_str().filter(|s| {
        !s.eq_ignore_ascii_case(&heading)
            && !s.split_once('_').is_some_and(|(_, model)| model.eq_ignore_ascii_case(&heading))
    }) {
        parts.push(model_name(ship));
    }
    for (field, label, unit) in [("shields", "Щиты", "%"), ("hull", "Корпус", "%"), ("speed", "Скорость", "м/с")]
    {
        if let Some(n) = v[field].as_u64() {
            parts.push(format!("{label} {n} {unit}"));
        }
    }
    let place = v["place"].as_str().unwrap_or(manual_place);
    if !place.is_empty() {
        parts.push(place.to_owned());
    }
    parts.join(" · ")
}

fn privacy(ui: &mut Ui) {
    ui.small("Участники увидят ваш позывной, роль и статус связи. После входа вы сами решаете, передавать ли данные корабля и местоположение.");
}
impl Operations {
    pub fn tick(&mut self, ctx: &egui::Context, hub: &Hub, board: &mut crate::telemetry_board::TelemetryBoard) {
        let view = hub.view();
        let account = view
            .connections
            .iter()
            .find(|c| c.id == SOCIAL_ORIGIN && c.scopes.iter().any(|s| s == "social"))
            .map(|c| (c.member.clone(), c.connected_at));
        if account != self.account {
            *self = Self { account, ..Self::default() };
        }
        if self.account.is_none() || self.login_required {
            return;
        }
        if let (Some(account), Some(room), Some(membership)) =
            (&self.account, self.data["room"]["id"].as_str(), self.data["room"]["membership"].as_str())
            && self.error.is_none()
        {
            self.live.tick(ctx, hub, account, room, membership, board);
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(data)) => {
                    if self.data["room"]["invite_revision"] != data["room"]["invite_revision"] {
                        self.invite = Value::Null;
                    }
                    if self.data["room"]["id"] != data["room"]["id"]
                        || self.data["room"]["membership"] != data["room"]["membership"]
                    {
                        self.live = live::Live::default();
                        self.invite = Value::Null;
                        self.place.clear();
                    }
                    if !data["invite"].is_null() {
                        self.invite = data["invite"].clone();
                    }
                    let mut notices = Vec::new();
                    for op in list(&data, "calendar") {
                        let older = list(&self.data, "calendar").iter().find(|old| old["id"] == op["id"]);
                        if flag(op, "reminder") && !older.is_some_and(|o| flag(o, "reminder")) {
                            notices.push(format!("{} · Скоро начало", txt(op, "title")));
                        }
                        if flag(&op["mine"], "promoted") && !older.is_some_and(|o| flag(&o["mine"], "promoted")) {
                            notices.push(format!("{} · Вы переведены из резерва", txt(op, "title")));
                        }
                    }
                    if !notices.is_empty() {
                        self.notification = Some(notices.join("\n"));
                    }
                    self.data = data;
                    self.error = None;
                }
                Ok(Err(e)) => {
                    self.live = live::Live::default();
                    let message = match e.status {
                        409 => "Состав или свободные места изменились. Проверьте обновлённый список.".into(),
                        403 => "Действие недоступно. Проверьте права или срок приглашения.".into(),
                        400 => "Проверьте введённые данные.".into(),
                        _ => crate::org_connect_page::error_text(e),
                    };
                    if e.status == 401
                        || (!self.posting && e.status == 403)
                        || matches!(e.code, versekit_core::orgstd::E_RELOGIN | versekit_core::orgstd::E_GONE)
                        || (!self.posting && e.code == versekit_core::orgstd::E_SCOPE)
                    {
                        self.data = Value::Null;
                        self.invite = Value::Null;
                        self.login_required = true;
                        self.error = Some(message);
                    } else if self.posting && matches!(e.status, 400 | 403 | 409) {
                        self.notice = message;
                    } else {
                        self.error = Some(message);
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.live = live::Live::default();
                    self.error = Some("Связь прервана".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                    return;
                }
            }
            self.pending = None;
            self.next = Some(if self.posting { Instant::now() } else { Instant::now() + Duration::from_secs(15) });
            self.posting = false;
            if self.login_required {
                return;
            }
        }
        {
            if self.next.is_none_or(|t| t <= Instant::now()) {
                self.pending = Some(hub.social_request(None));
                ctx.request_repaint_after(Duration::from_millis(200));
            } else if let Some(t) = self.next {
                ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, hub: &Hub, demo: bool, theme: &str) {
        ui.horizontal_wrapped(|ui| {
            for (i, label) in TABS.iter().enumerate() {
                let _ = ui.selectable_value(&mut self.tab, i, *label);
            }
        });
        ui.separator();
        if demo {
            ui.small("ДЕМО · учебная группа, без связи с сервером");
            if self.data.is_null() {
                self.data = sample::snapshot();
                self.calendar.select(&self.data["calendar"][0]);
                self.selected = "Nova".into();
            }
        }
        if !demo && (self.account.is_none() || self.login_required) {
            if let Some(error) = &self.error {
                ui.label(error);
            }
            ui.heading(TABS[self.tab]);
            privacy(ui);
            let login = hub.view().login;
            match login {
                Some(Login::Code { user_code, verification_uri, .. }) => {
                    ui.label(format!("Код входа · {user_code}"));
                    if ui.button("Скопировать код").clicked() {
                        ui.ctx().copy_text(user_code);
                    }
                    if verification_uri.starts_with(&format!("{SOCIAL_ORIGIN}/")) {
                        ui.hyperlink_to("Подтвердить на сервере HoboSec", verification_uri);
                    }
                    if ui.button("Отмена").clicked() {
                        hub.cancel_login();
                    }
                }
                Some(Login::Looking { .. }) => {
                    ui.spinner();
                    if ui.button("Отмена").clicked() {
                        hub.cancel_login();
                    }
                }
                other => {
                    if let Some(Login::Failed(e)) = other {
                        ui.label(crate::org_connect_page::error_text(e));
                    }
                    if ui.button("Войти через HoboSec").clicked() {
                        hub.connect_social();
                    }
                }
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            return;
        }
        if let Some(err) = &self.error {
            ui.label(format!("Нет актуальных данных · {err}"));
        }
        if self.data.is_null() {
            if self.error.is_none() {
                ui.spinner();
            }
            return;
        }
        let snapshot = std::mem::take(&mut self.data);
        let data = &snapshot;
        let mut cmd = None;
        ui.add_enabled_ui(self.pending.is_none() && self.error.is_none(), |ui| match self.tab {
            0 => self.room(ui, data, &mut cmd, theme, demo),
            1 => self.friends(ui, data, &mut cmd),
            2 => self.search(ui, data, &mut cmd),
            _ => self.calendar.show(ui, data, &mut cmd),
        });
        self.data = snapshot;
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if let Some(mut command) = cmd {
            command["expected_room"] = self.data["room"]["id"].clone();
            if demo {
                self.notice = "Учебный пример · изменения доступны после входа в основном окне.".into();
                return;
            }
            if matches!(command["action"].as_str(), Some("leave" | "close" | "join" | "accept_invite" | "join_listing"))
            {
                self.live = live::Live::default();
            }
            self.notice.clear();
            self.posting = true;
            self.pending = Some(hub.social_request(Some(command)));
            ui.ctx().request_repaint();
        }
    }

    fn room(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>, theme: &str, demo: bool) {
        let r = &d["room"];
        let me = txt(d, "me");
        for inv in list(d, "invitations") {
            ui.group(|ui| {
                ui.strong(format!("Приглашение · {}", txt(inv, "title")));
                privacy(ui);
                if !r.is_null() {
                    ui.small("При вступлении вы покинете текущую группу.");
                }
                ui.horizontal(|ui| {
                    action(ui, "Вступить", cmd, json!({"action":"accept_invite","room":inv["id"]}));
                    action(ui, "Отклонить", cmd, json!({"action":"decline_invite","room":inv["id"]}));
                });
            });
        }
        if r.is_null() {
            ui.columns(2, |cols| {
                cols[0].heading("Новая группа");
                entry(&mut cols[0], "Название", &mut self.title);
                action(&mut cols[0], "Создать группу", cmd, json!({"action":"create","title":self.title.trim()}));
                cols[1].heading("Приглашение");
                entry(&mut cols[1], "Код", &mut self.code);
                privacy(&mut cols[1]);
                action(&mut cols[1], "Вступить по коду", cmd, json!({"action":"join","code":self.code.trim()}));
            });
            return;
        }
        let seats = list(r, "members");
        let leader = txt(r, "leader") == me;
        ui.horizontal_wrapped(|ui| {
            ui.heading(txt(r, "title"));
            ui.small(format!("Участников · {}", seats.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut self.fleet, true, "Флот");
                ui.selectable_value(&mut self.fleet, false, "Список");
            });
        });
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(width * 0.63, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |left| {
                    if self.fleet {
                        self.fleet_map(left, r, theme, demo);
                        return;
                    }
                    let ships = r["ships"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(id, name)| (Some(id.as_str()), name.as_str().unwrap_or("Корабль")));
                    for (id, name) in ships.chain(std::iter::once((None, "Без корабля"))) {
                        let crew: Vec<_> = seats.iter().filter(|s| s["ship"].as_str() == id).collect();
                        if crew.is_empty() && id.is_none() {
                            continue;
                        }
                        left.separator();
                        left.strong(name);
                        if let Some(id) = id
                            && r["ships"]
                                .as_object()
                                .is_some_and(|ships| ships.values().filter(|v| v.as_str() == Some(name)).count() > 1)
                        {
                            left.small(format!("Экипаж · {}", id.chars().take(8).collect::<String>()));
                        }
                        for s in crew {
                            let member = txt(s, "id");
                            left.horizontal_wrapped(|ui| {
                                ui.strong(txt(s, "name"));
                                if member == txt(r, "leader") {
                                    ui.small("Лидер");
                                }
                                ui.label(role(
                                    readings(&self.live, r, member, demo)
                                        .and_then(|v| v["role"].as_str())
                                        .unwrap_or(txt(s, "role")),
                                ));
                                let status =
                                    ui.small(if flag(s, "online") { "На связи" } else { "Нет связи" });
                                if let Some(last) = s["last_contact"].as_u64() {
                                    status.on_hover_text(format!(
                                        "Последняя связь · {} мин назад",
                                        now().saturating_sub(last) / 60
                                    ));
                                }
                                if leader && member != me {
                                    ui.push_id(member, |ui| {
                                        ui.menu_button("⋯", |ui| {
                                            action(ui, "Исключить", cmd, json!({"action":"kick","member":member}));
                                        })
                                    });
                                }
                            });
                            let detail = metrics_line(readings(&self.live, r, member, demo), name, txt(s, "place"));
                            if !detail.is_empty() {
                                left.small(detail);
                            }
                        }
                        if let Some(id) = id {
                            left.push_id(id, |ui| {
                                ui.menu_button("Занять место", |ui| {
                                    for key in ["pilot", "gunner", "passenger"] {
                                        action(ui, role(key), cmd, json!({"action":"board","ship":id,"role":key}));
                                    }
                                });
                            });
                        }
                    }
                },
            );
            ui.separator();
            ui.vertical(|right| {
                if self.fleet {
                    self.fleet_details(right, r, demo);
                }
                right.group(|ui| {
                    ui.strong("Мои данные");
                    ui.add_enabled_ui(r["membership"].is_string(), |ui| self.live.controls(ui));
                });
                right.group(|ui| {
                    if leader {
                        let mut everyone = flag(r, "open_invites");
                        if ui.checkbox(&mut everyone, "Приглашают все участники").changed() {
                            *cmd = Some(json!({"action":"invite_policy","everyone":everyone}));
                        }
                    }
                    if leader || flag(r, "open_invites") {
                        if ui.button("Пригласить друзей").clicked() {
                            self.tab = 1;
                        }
                        action(ui, "Получить код", cmd, json!({"action":"invite"}));
                        if self.invite["expires"].as_u64().is_some_and(|t| now() < t) {
                            let code = txt(&self.invite, "code");
                            ui.monospace(code);
                            if ui.button("Копировать код").clicked() {
                                ui.ctx().copy_text(code.to_string());
                            }
                        }
                    }
                });
                right.group(|ui| {
                    entry(ui, "Место для группы", &mut self.place);
                    ui.horizontal(|ui| {
                        action(ui, "Поделиться", cmd, json!({"action":"place","place":self.place.trim()}));
                        action(ui, "Убрать", cmd, json!({"action":"place","place":null}));
                    });
                });
                right.collapsing("Мой корабль", |ui| {
                    entry(ui, "Модель", &mut self.ship);
                    action(ui, "Создать экипаж", cmd, json!({"action":"new_ship","model":self.ship.trim()}));
                    action(ui, "Покинуть корабль", cmd, json!({"action":"board","ship":null,"role":""}));
                });
                right.menu_button("Участие в группе", |ui| {
                    action(ui, "Выйти из группы", cmd, json!({"action":"leave"}));
                    if leader {
                        action(ui, "Закрыть группу для всех", cmd, json!({"action":"close"}));
                    }
                });
            });
        });
    }

    fn friends(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>) {
        let directory = list(d, "directory");
        ui.heading("Друзья");
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.strong(format!("Участники HoboSec · {}", directory.len()));
            entry(ui, "Найти позывной", &mut self.query);
            ui.checkbox(&mut self.online_only, "Только на связи");
            for person in directory.iter().filter(|p| {
                (!self.online_only || flag(p, "online"))
                    && txt(p, "name").to_lowercase().contains(&self.query.trim().to_lowercase())
            }) {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(txt(person, "name"));
                    ui.small(if flag(person, "online") { "На связи" } else { "Не в сети" });
                    let r = &d["room"];
                    let id = &person["id"];
                    if list(r, "members").iter().any(|s| s["id"] == *id) {
                        ui.label("В группе");
                    } else if list(d, "sent").contains(id) {
                        ui.label("Приглашён");
                    } else if r["leader"] == d["me"] || flag(r, "open_invites") {
                        action(ui, "Пригласить", cmd, json!({"action":"invite_member","member":id}));
                    }
                });
            }
            cols[1].group(|ui| {
                ui.strong("Приглашения");
                let sent = list(d, "sent");
                if sent.is_empty() {
                    ui.small("Отправленных приглашений нет");
                }
                for id in sent {
                    if let Some(person) = directory.iter().find(|p| p["id"] == *id) {
                        ui.label(txt(person, "name"));
                    }
                }
            });
        });
    }

    fn search(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>) {
        ui.columns(2,|cols|{
            let left=&mut cols[0];left.heading("Поиск группы");
            if let Some(listings)=d["listings"].as_object(){
                entry(left,"Нужная роль",&mut self.filter);
                for (id,text) in listings.iter().filter(|(id,_)|txt(&d["openings"][*id],"role").to_lowercase().contains(&self.filter.trim().to_lowercase())) {left.selectable_value(&mut self.selected,id.clone(),text.as_str().unwrap_or(id));}
            }
            for op in list(d,"calendar").iter().filter(|op|flag(op,"in_lfg") && op["openings"].as_object().is_some_and(|roles| roles.keys().any(|r|r.to_lowercase().contains(&self.filter.trim().to_lowercase())))){
                if left.button(format!("{} · свободные роли",txt(op,"title"))).clicked(){self.calendar.select(op);self.tab=3;}
            }
            left.separator();
            if !d["listings"][txt(d,"me")].is_null(){action(left,"Снять объявление",cmd,json!({"action":"unlist"}));}
            else if d["room"]["leader"]==d["me"] || flag(&d["room"],"open_invites"){left.collapsing("Искать участника",|ui|{entry(ui,"Название",&mut self.listing);entry(ui,"Роль",&mut self.needed);entry(ui,"Корабль",&mut self.vessel);entry(ui,"Сбор",&mut self.assembly);action(ui,"Опубликовать",cmd,json!({"action":"list","text":self.listing.trim(),"role":self.needed.trim(),"ship":self.vessel.trim(),"assembly":self.assembly.trim()}));});}
            let right=&mut cols[1];
            if let Some(text)=d["listings"][&self.selected].as_str(){
                right.heading(text);right.label(format!("Организатор · {}",self.selected));
                let opening=&d["openings"][&self.selected];for (key,label) in [("role","Роль"),("ship","Корабль"),("assembly","Сбор")] {if let Some(value)=opening[key].as_str().filter(|v|!v.is_empty()) {right.label(format!("{label} · {value}"));}}
                if self.selected!=txt(d,"me") && !opening.is_null(){privacy(right);if !d["room"].is_null(){right.small("При вступлении вы покинете текущую группу.");}
                    action(right,"Вступить",cmd,json!({"action":"join_listing","member":self.selected,"room":opening["room"]}));
                }
            }else{right.label("Выберите объявление");}
        });
    }
}
