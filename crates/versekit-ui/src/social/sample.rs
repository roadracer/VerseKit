// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

//! Fixtures used exclusively by the explicitly labelled offline preview.
use super::*;
pub(super) fn snapshot() -> Value {
    let t = now();
    let seat = |id: &str, ship: &str, r: &str, squad: &str, online: bool| {
        json!({
            "id":id,"name":id,"ship":ship,"role":r,"squad":squad,"online":online,
            "updated":t-100,"last_contact":if online{t}else{t-65},"place":null
        })
    };
    let day = (t + 10800) / 86400;
    let start = (day + 1) * 86400 + 16 * 3600;
    json!({
        "me":"Mira","room":{"id":"example","title":"Группа Mira","leader":"Mira","open_invites":false,
          "members":[seat("Mira","a","pilot","Транспорт",true),seat("Arden","b","pilot","Эскорт",true),seat("Vega","b","gunner","Эскорт",false)],
          "ships":{"a":"C2 Hercules","b":"Gladius"}},
        "invitations":[],"sent":[],
        "directory":[{"id":"Nova","name":"Nova","online":true},{"id":"Iris","name":"Iris","online":true},{"id":"Atlas","name":"Atlas","online":false}],
        "listings":{"Nova":"Патруль у Crusader","Iris":"Разбор обломков","Atlas":"Грузовой рейс"},
        "openings":{"Nova":{"role":"Пилот","ship":"Gladius","assembly":"Сейчас"},"Iris":{"role":"Оператор","ship":"Vulture","assembly":"Через 20 мин"},"Atlas":{"role":"Стрелок","ship":"Caterpillar","assembly":"Сейчас"}},
        "calendar":[{"id":"cargo","owner":"Arden","title":"Сопровождение конвоя","starts":start,"roles":{"Пилот":2,"Стрелок":3},"openings":{"Стрелок":2},"in_lfg":true,"mine":null,"roster":null,"started":false},
        {"id":"salvage","owner":"Nova","title":"Поиск обломков","starts":start+10800,"roles":{"Оператор":3},"openings":{"Оператор":2},"mine":null,"started":false}]
    })
}
