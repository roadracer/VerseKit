// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
const DAY: i64 = 86400;
const MOSCOW: i64 = 10800;
fn msk(starts: i64) -> String {
    versekit_core::export::utc_text(starts + MOSCOW, false).chars().take(16).collect::<String>().replace('T', " ")
}
fn local_day(op: &Value) -> i64 {
    (op["starts"].as_i64().unwrap_or_default() + MOSCOW) / DAY
}
fn parse(s: &str) -> Option<i64> {
    let t = s.trim().replace(' ', "T");
    if t.len() != 16 {
        return None;
    }
    versekit_core::logtime::seconds(&format!("{t}:00")).map(|v| v - MOSCOW)
}
fn reply(key: &str) -> &str {
    match key {
        "going" => "Иду",
        "reserve" => "Резерв",
        "maybe" => "Возможно",
        "no" => "Не иду",
        _ => "—",
    }
}
pub(super) struct Calendar {
    day: i64,
    id: String,
    role: String,
    title: String,
    starts: String,
    roles: Vec<(String, u8)>,
    advertise: bool,
    move_to: String,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            day: (now() as i64 + MOSCOW) / DAY,
            id: String::new(),
            role: String::new(),
            title: String::new(),
            starts: msk(now() as i64 + 3600),
            roles: vec![("Пилот".into(), 1)],
            advertise: true,
            move_to: String::new(),
        }
    }
}
impl Calendar {
    pub(super) fn select(&mut self, op: &Value) {
        self.day = local_day(op);
        self.id = txt(op, "id").into();
        self.role = op["mine"]["role"]
            .as_str()
            .or_else(|| op["openings"].as_object()?.keys().next().map(String::as_str))
            .or_else(|| op["roles"].as_object()?.keys().next().map(String::as_str))
            .unwrap_or_default()
            .into();
        self.move_to = msk(op["starts"].as_i64().unwrap_or_default());
    }
    pub(super) fn show(&mut self, ui: &mut Ui, d: &Value, cmd: &mut Option<Value>) {
        let mut events: Vec<_> = list(d, "calendar").iter().collect();
        events.sort_by_key(|op| op["starts"].as_i64());
        for op in &events {
            if flag(op, "reminder") {
                ui.strong(format!("{} · Скоро начало", txt(op, "title")));
            }
            if flag(&op["mine"], "promoted") {
                ui.strong(format!("{} · Вы переведены из резерва", txt(op, "title")));
            }
        }
        ui.columns(2,|cols|{
            let left=&mut cols[0];
            left.horizontal(|ui|{
                if ui.button("‹").clicked(){self.day=(self.day-7).max(4);self.id.clear();}
                ui.strong(&msk(self.day*DAY)[..10]);
                if ui.button("›").clicked(){self.day+=7;self.id.clear();}
                ui.small("МСК");
            });
            let monday=self.day-(self.day+3).rem_euclid(7);
            left.horizontal_wrapped(|ui|{for (i,label) in ["Пн","Вт","Ср","Чт","Пт","Сб","Вс"].iter().enumerate(){
                let day=monday+i as i64;let mark=if events.iter().any(|op|local_day(op)==day){" •"}else{""};
                if ui.selectable_label(day==self.day,format!("{label}\n{}{mark}",&msk(day*DAY)[8..10])).clicked(){self.day=day;self.id.clear();}
            }});
            let todays:Vec<_>=events.iter().copied().filter(|op|local_day(op)==self.day).collect();
            if !todays.iter().any(|op|txt(op,"id")==self.id) && let Some(op)=todays.first(){self.select(op);}
            if todays.is_empty(){self.id.clear();left.label("На этот день операций нет");}
            for op in todays {let at=msk(op["starts"].as_i64().unwrap_or_default());if left.selectable_label(self.id==txt(op,"id"),format!("{}  {}",&at[11..],txt(op,"title"))).clicked(){self.select(op);}}
            if let Some(op)=events.iter().find(|op|!flag(op,"started")) && left.button("Ближайшая операция").clicked(){self.select(op);}
            left.separator();
            left.collapsing("Запланировать операцию",|ui|{
                entry(ui,"Название",&mut self.title);entry(ui,"Начало · ГГГГ-ММ-ДД ЧЧ:ММ МСК",&mut self.starts);
                for (i,(name,n)) in self.roles.iter_mut().enumerate(){ui.push_id(i,|ui|{ui.horizontal_wrapped(|ui|{ui.add(egui::TextEdit::singleline(name).desired_width(95.0).char_limit(80));ui.add(egui::DragValue::new(n).range(1..=64));});});}
                if self.roles.len()<16 && ui.button("Добавить роль").clicked(){self.roles.push((String::new(),1));}
                if self.roles.len()>1 && ui.button("Убрать последнюю роль").clicked(){self.roles.pop();}
                ui.checkbox(&mut self.advertise,"Показывать свободные места в поиске");
                let roles:std::collections::BTreeMap<_,_>=self.roles.iter().map(|(r,n)|(r.trim(),n)).collect();
                if let Some(starts)=parse(&self.starts).filter(|v|*v>now() as i64) && !self.title.trim().is_empty() && roles.len()==self.roles.len() && !roles.contains_key(""){
                    action(ui,"Запланировать",cmd,json!({"action":"calendar","command":{"kind":"plan","title":self.title.trim(),"starts":starts,"roles":roles,"advertise":self.advertise}}));
                }else{ui.small("Укажите будущее время, название и разные роли.");}
            });
            let right=&mut cols[1];let Some(op)=events.iter().find(|op|txt(op,"id")==self.id) else{right.heading("Свободный день");return;};
            let id=&op["id"];right.small(format!("{} МСК",msk(op["starts"].as_i64().unwrap_or_default())));right.heading(txt(op,"title"));right.label(format!("Организатор · {}",txt(op,"owner")));right.separator();
            right.strong("Выберите роль");
            for (name,max) in op["roles"].as_object().into_iter().flatten(){let n=max.as_u64().unwrap_or_default();let free=op["openings"][name].as_u64().unwrap_or_default();right.selectable_value(&mut self.role,name.clone(),format!("{name}    {} / {n}",n.saturating_sub(free)));}
            if flag(op,"started"){right.label("Операция началась");
                for p in list(op,"roster"){right.label(format!("{} · {} · {}",txt(p,"user"),txt(p,"role"),reply(txt(p,"reply"))));}
                return;
            }
            let full=op["openings"][&self.role].as_u64().unwrap_or_default()==0 && !(txt(&op["mine"],"role")==self.role && txt(&op["mine"],"reply")=="going");
            right.horizontal_wrapped(|ui|{for (label,value) in [(if full{"В резерв"}else{"Иду"},if full{"reserve"}else{"going"}),("Возможно","maybe"),("Не иду","no")]{action(ui,label,cmd,json!({"action":"calendar","command":{"kind":"respond","id":id,"role":self.role,"reply":value}}));}});
            if !op["mine"].is_null(){right.label(format!("Ваш ответ · {} · {}",reply(txt(&op["mine"],"reply")),txt(&op["mine"],"role")));if let Some(n)=op["queue_position"].as_u64(){right.small(format!("Очередь · № {n}"));}action(right,"Снять ответ",cmd,json!({"action":"calendar","command":{"kind":"withdraw","id":id}}));}
            if op["owner"]==d["me"] {right.collapsing("Управление операцией",|ui|{
                for p in list(op,"roster"){ui.label(format!("{} · {} · {}",txt(p,"user"),txt(p,"role"),reply(txt(p,"reply"))));}
                entry(ui,"Новое время · МСК",&mut self.move_to);
                if let Some(starts)=parse(&self.move_to).filter(|v|*v>now() as i64){action(ui,"Перенести",cmd,json!({"action":"calendar","command":{"kind":"reschedule","id":id,"starts":starts}}));}
                action(ui,"Отменить операцию",cmd,json!({"action":"calendar","command":{"kind":"cancel","id":id}}));
            });}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_moscow_time_roundtrips_across_midnight_and_leap_day() {
        for s in ["2028-02-29 01:10", "2027-01-01 00:00"] {
            assert_eq!(msk(parse(s).unwrap()), s);
        }
        assert!(parse("2027-02-29 01:10").is_none());
        assert!(parse("2027-01-01 24:10").is_none());
    }
    #[test]
    fn opening_an_operation_selects_its_day_and_a_free_role() {
        let data = super::super::sample::snapshot();
        let mut cal = Calendar::default();
        let op = &data["calendar"][0];
        cal.select(op);
        assert_eq!(cal.day, local_day(op));
        assert_eq!(cal.role, "Стрелок");
        assert_eq!(cal.id, "cargo");
    }
}
