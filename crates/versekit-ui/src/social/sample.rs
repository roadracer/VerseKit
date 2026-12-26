// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

//! Fixtures used exclusively by the explicitly labelled offline preview.
use super::*;
pub(super) fn snapshot() -> Value {
    let t = now();
    let seat = |id: &str, ship: Option<&str>, r: &str, squad: &str, online: bool| {
        json!({
            "id":id,"name":id,"ship":ship,"role":r,"squad":squad,"online":online,
            "updated":t-100,"last_contact":if online{t}else{t-65},"place":null
        })
    };
    json!({
        "me":"Mira","room":{"id":"example","title":"Группа Mira","leader":"Mira","open_invites":false,
          "members":[seat("Mira",Some("a"),"pilot","",true),seat("Arden",Some("b"),"pilot","",true),seat("Vega",Some("b"),"gunner","",true),seat("Nova",None,"","",true),seat("Iris",Some("c"),"pilot","",true),seat("Rook",None,"","",true),seat("Vale",None,"","",true),seat("Atlas",None,"","",false)],
          "ships":{"a":"C2 Hercules","b":"Hurricane","c":"Vulture"},
          "preview_metrics":{"Mira":{"seat":"ship","health":100,"ship":"CRUS_Starlifter_C2","role":"pilot","shields":94,"hull":100,"place":"Orison","hit":true,"missile":true},
          "Arden":{"seat":"ship","health":91,"ship":"ANVL_Hurricane","role":"pilot","shields":82,"hull":96,"speed":240,"place":"Yela"},
          "Vega":{"seat":"turret","role":"gunner","health":75},"Iris":{"seat":"ship","health":100},"Rook":{"seat":"foot","health":64,"place":"Lorville","injured":true},"Vale":{"seat":"foot","health":100},"Nova":{"seat":"ship","health":83,"ship":"AEGS_Gladius","role":"pilot","shields":76,"hull":91,"radar":true}}},
        "invitations":[],"sent":[],
        "directory":[{"id":"Nova","name":"Nova","online":true},{"id":"Iris","name":"Iris","online":true},{"id":"Atlas","name":"Atlas","online":false}],
        "listings":{"Nova":"Патруль у Crusader","Iris":"Разбор обломков","Atlas":"Грузовой рейс"},
        "openings":{"Nova":{"role":"Пилот","ship":"Gladius","assembly":"Сейчас"},"Iris":{"role":"Оператор","ship":"Vulture","assembly":"Через 20 мин"},"Atlas":{"role":"Стрелок","ship":"Caterpillar","assembly":"Сейчас"}}
    })
}
