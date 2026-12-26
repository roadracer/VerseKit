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

mod fleet;
mod live;
mod sample;
const TABS: [&str; 3] = ["Группа", "Друзья", "Поиск группы"];

#[derive(Default)]
pub struct Operations {
    tab: usize,
    live: live::Live,
    opted_out: bool,
    location_opted_out: bool,
    preference: Option<(versekit_core::paths::Paths, String)>,
    fleet_ship: String,
    account: Option<(String, u64)>,
    pending: Option<Receiver<Result<Value, OrgError>>>,
    next: Option<Instant>,
    data: Value,
    error: Option<String>,
    login_required: bool,
    posting: bool,
    invite: Value,
    notice: String,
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
    ui.add(egui::TextEdit::singleline(value).char_limit(80).desired_width(ui.available_width().min(220.0)));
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
    ui.small("Участники увидят ваш позывной, роль и статус связи. В группе переключатель «Передавать телеметрию» открывает участникам ваше игровое имя, здоровье и показания корабля. По умолчанию также передаётся название места. Оба переключателя можно отключить. Без телеметрии место не передаётся.");
}
impl Operations {
    fn bind_account(&mut self, account: Option<(String, u64)>, paths: &versekit_core::paths::Paths) {
        if account != self.account {
            let preference = account.as_ref().map(|(member, _)| {
                let key = format!("hobo_party_telemetry_{}", versekit_core::hobokit_release::sha256(member.as_bytes()));
                (paths.working_copy(), key)
            });
            let opted_out = preference.as_ref().is_some_and(|(paths, key)| !paths.setting_bool(key, true));
            let location_opted_out =
                preference.as_ref().is_some_and(|(paths, key)| !paths.setting_bool(&format!("{key}_place"), true));
            *self = Self { account, preference, opted_out, location_opted_out, ..Self::default() };
        }
    }

    fn permission(&self, live_allowed: bool) -> Option<bool> {
        (live_allowed && !self.opted_out).then_some(!self.location_opted_out)
    }

    fn set_preferences(&mut self, sharing: bool, location: bool) {
        let changes =
            [("", sharing, self.opted_out == sharing), ("_place", location, self.location_opted_out == location)];
        self.opted_out = !sharing;
        self.location_opted_out = !location;
        self.live.preferences_changed();
        if let Some((paths, key)) = &self.preference {
            for (suffix, value, changed) in changes {
                if changed && !paths.set_setting(&format!("{key}{suffix}"), versekit_core::jsonio::Value::Bool(value)) {
                    self.notice = "Выбор действует в этом окне. Не удалось сохранить настройку.".into();
                }
            }
        }
    }

    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        hub: &Hub,
        paths: &versekit_core::paths::Paths,
        board: &mut crate::telemetry_board::TelemetryBoard,
    ) {
        let view = hub.view();
        let account = view
            .connections
            .iter()
            .find(|c| c.id == SOCIAL_ORIGIN && c.scopes.iter().any(|s| s == "social"))
            .map(|c| (c.member.clone(), c.connected_at));
        self.bind_account(account, paths);
        if self.account.is_none() || self.login_required {
            return;
        }
        if let (Some(account), Some(room), Some(membership)) =
            (&self.account, self.data["room"]["id"].as_str(), self.data["room"]["membership"].as_str())
            && !self.posting
            && self.error.is_none()
        {
            self.live.tick(
                ctx,
                hub,
                account,
                (room, membership),
                self.permission(board.desk.party_live_allowed()),
                board,
            );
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

    pub fn panel(&mut self, ui: &mut Ui, panel: &str, hub: &Hub, demo: bool, theme: &str) {
        if demo && self.data.is_null() {
            self.data = sample::snapshot();
            self.selected = "Nova".into();
        }
        if demo {
            ui.small("ДЕМО · учебная группа");
        }
        let snapshot = std::mem::take(&mut self.data);
        let room = &snapshot["room"];
        if panel == "partyScene" {
            self.fleet_map(ui, room, theme, demo);
        } else {
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                if panel == "partyRoster" {
                    self.roster(ui, room, demo);
                } else {
                    self.manage(ui, hub, &snapshot, demo);
                }
            });
        }
        self.data = snapshot;
    }

    fn manage(&mut self, ui: &mut Ui, hub: &Hub, data: &Value, demo: bool) {
        ui.strong("Управление пати");
        ui.horizontal_wrapped(|ui| {
            for (i, label) in TABS.iter().enumerate() {
                ui.selectable_value(&mut self.tab, i, *label);
            }
        });
        ui.separator();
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
        if data.is_null() {
            if self.error.is_none() {
                ui.spinner();
            }
            return;
        }
        let mut sharing = !self.opted_out;
        let mut location = !self.location_opted_out;
        let changed_sharing = ui.checkbox(&mut sharing, "Передавать телеметрию").changed();
        let changed_location = ui.checkbox(&mut location, "Передавать местоположение").changed();
        if changed_sharing || changed_location {
            self.set_preferences(sharing, location);
        }
        privacy(ui);
        let mut cmd = None;
        ui.add_enabled_ui(self.pending.is_none() && self.error.is_none(), |ui| match self.tab {
            0 => self.room(ui, data, &mut cmd, demo),
            1 => self.friends(ui, data, &mut cmd),
            _ => self.search(ui, data, &mut cmd),
        });
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if let Some(mut command) = cmd {
            command["expected_room"] = data["room"]["id"].clone();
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

    fn room(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>, demo: bool) {
        let r = &d["room"];
        let me = txt(d, "me");
        for inv in list(d, "invitations") {
            ui.group(|ui| {
                ui.strong(format!("Приглашение · {}", txt(inv, "title")));
                if !r.is_null() {
                    ui.small("При вступлении вы покинете текущую группу.");
                }
                ui.horizontal_wrapped(|ui| {
                    action(ui, "Вступить", cmd, json!({"action":"accept_invite","room":inv["id"]}));
                    action(ui, "Отклонить", cmd, json!({"action":"decline_invite","room":inv["id"]}));
                });
            });
        }
        if r.is_null() {
            ui.vertical(|ui| {
                ui.heading("Новая группа");
                entry(ui, "Название", &mut self.title);
                action(ui, "Создать группу", cmd, json!({"action":"create","title":self.title.trim()}));
                ui.heading("Приглашение");
                entry(ui, "Код", &mut self.code);
                action(ui, "Вступить по коду", cmd, json!({"action":"join","code":self.code.trim()}));
            });
            return;
        }
        let leader = txt(r, "leader") == me;
        if leader || flag(r, "open_invites") {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Пригласить").clicked() {
                    self.tab = 1;
                }
                action(ui, "Код группы", cmd, json!({"action":"invite"}));
            });
            if self.invite["expires"].as_u64().is_some_and(|t| now() < t) {
                let code = txt(&self.invite, "code");
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(code);
                    if ui.button("Копировать код").clicked() {
                        ui.ctx().copy_text(code.to_owned());
                    }
                });
            }
        }
        if leader {
            let everyone = flag(r, "open_invites");
            let mut selected = everyone;
            egui::ComboBox::from_id_salt("invite-policy")
                .selected_text(if everyone { "Приглашают все" } else { "Только лидер" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, false, "Только лидер");
                    ui.selectable_value(&mut selected, true, "Приглашают все");
                });
            if everyone != selected {
                *cmd = Some(json!({"action":"invite_policy","everyone":selected}));
            }
        }
        ui.separator();
        self.fleet_details(ui, r, demo, me, cmd);
        ui.separator();
        if self.live.failed {
            ui.small("Связь с группой потеряна · ожидание подключения");
        }
        ui.collapsing("Состав и места", |ui| {
            for member in list(r, "members") {
                ui.horizontal_wrapped(|ui| {
                    ui.label(txt(member, "name"));
                    if leader && member["id"] != me {
                        action(ui, "Исключить", cmd, json!({"action":"kick","member":member["id"]}));
                    }
                });
            }
            for (id, model) in r["ships"].as_object().into_iter().flatten() {
                ui.push_id(id, |ui| {
                    ui.menu_button(model.as_str().unwrap_or("Корабль"), |ui| {
                        for key in ["pilot", "gunner", "passenger"] {
                            action(ui, role(key), cmd, json!({"action":"board","ship":id,"role":key}));
                        }
                    });
                });
            }
        });
        ui.vertical(|right| {
            right.collapsing("Место встречи", |ui| {
                entry(ui, "Место для группы", &mut self.place);
                ui.horizontal_wrapped(|ui| {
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
    }

    fn friends(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>) {
        let directory = list(d, "directory");
        ui.heading("Друзья");
        ui.vertical(|ui| {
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
            ui.group(|ui| {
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
        ui.vertical(|ui|{
            let left=&mut *ui;left.heading("Поиск группы");
            if let Some(listings)=d["listings"].as_object(){
                entry(left,"Нужная роль",&mut self.filter);
                for (id,text) in listings.iter().filter(|(id,_)|txt(&d["openings"][*id],"role").to_lowercase().contains(&self.filter.trim().to_lowercase())) {left.selectable_value(&mut self.selected,id.clone(),text.as_str().unwrap_or(id));}
            }
            left.separator();
            if !d["listings"][txt(d,"me")].is_null(){action(left,"Снять объявление",cmd,json!({"action":"unlist"}));}
            else if d["room"]["leader"]==d["me"] || flag(&d["room"],"open_invites"){left.collapsing("Искать участника",|ui|{entry(ui,"Название",&mut self.listing);entry(ui,"Роль",&mut self.needed);entry(ui,"Корабль",&mut self.vessel);entry(ui,"Сбор",&mut self.assembly);action(ui,"Опубликовать",cmd,json!({"action":"list","text":self.listing.trim(),"role":self.needed.trim(),"ship":self.vessel.trim(),"assembly":self.assembly.trim()}));});}
            let right=&mut *ui;
            if let Some(text)=d["listings"][&self.selected].as_str(){
                right.heading(text);right.label(format!("Организатор · {}",self.selected));
                let opening=&d["openings"][&self.selected];for (key,label) in [("role","Роль"),("ship","Корабль"),("assembly","Сбор")] {if let Some(value)=opening[key].as_str().filter(|v|!v.is_empty()) {right.label(format!("{label} · {value}"));}}
                if self.selected!=txt(d,"me") && !opening.is_null(){if !d["room"].is_null(){right.small("При вступлении вы покинете текущую группу.");}
                    action(right,"Вступить",cmd,json!({"action":"join_listing","member":self.selected,"room":opening["room"]}));
                }
            }else{right.label("Выберите объявление");}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use versekit_core::{
        envvars::ENV_HOME,
        paths::{Host, Paths},
        pypath::Flavor,
    };

    #[test]
    fn party_preference_survives_restart_and_relogin_for_its_account() {
        let dir = std::env::temp_dir().join(format!("hobo-party-choice-{}", versekit_core::testdir::run_tag()));
        std::fs::create_dir_all(&dir).unwrap();
        let home = dir.to_str().unwrap();
        let paths = Paths::new(Host::new(Flavor::native(), &[(ENV_HOME, home)], home));
        let mut first = Operations::default();
        first.bind_account(Some(("first-member".into(), 1)), &paths);
        assert!(!first.opted_out);
        assert_eq!(first.permission(true), Some(true));
        assert_eq!(first.permission(false), None);
        first.set_preferences(false, true);
        assert_eq!(first.permission(true), None);
        first.set_preferences(true, false);
        assert_eq!(first.permission(true), Some(false));
        first.set_preferences(false, false);
        assert!(first.notice.is_empty());
        drop(first);
        let mut restarted = Operations::default();
        restarted.bind_account(Some(("first-member".into(), 2)), &paths);
        assert!(restarted.opted_out && restarted.location_opted_out);
        restarted.bind_account(Some(("second-member".into(), 3)), &paths);
        assert_eq!(restarted.permission(true), Some(true));
        restarted.bind_account(Some(("first-member".into(), 4)), &paths);
        assert!(restarted.opted_out && restarted.location_opted_out);
        assert!(!std::fs::read_to_string(paths.settings_file()).unwrap().contains("first-member"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
