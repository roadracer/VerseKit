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

//! Fixtures used exclusively by the explicitly labelled offline preview.
use super::*;
use std::sync::LazyLock;

static SHIPS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("sample_ships.json")).expect("party preview ships"));

pub(super) fn snapshot() -> Value {
    let time = now();
    let seat = |id: &str, ship: Option<&str>, r: &str, online: bool| {
        json!({
            "id":id,"name":id,"ship":ship,"role":r,"online":online,
            "updated":time-100,"last_contact":if online{time}else{time-65},"place":null
        })
    };
    json!({
        "leader_invites_only":true,"me":"Mira","room":{"id":"example","leader":"Mira",
          "members":[seat("Mira",Some("a"),"pilot",true),seat("Arden",Some("b"),"pilot",true),seat("Vega",Some("b"),"gunner",true),seat("Nova",None,"",true),seat("Iris",Some("c"),"pilot",true),seat("Rook",None,"",true),seat("Vale",None,"",true),seat("Atlas",None,"",false)],
          "ships":SHIPS["ships"], "preview_metrics":SHIPS["preview_metrics"]},
        "invitations":[],"sent":[],
        "directory":[{"id":"Nova","name":"Nova","online":true},{"id":"Iris","name":"Iris","online":true},{"id":"Atlas","name":"Atlas","online":false}],
        "listings":{"Nova":t("hk_party_patrol"),"Iris":t("hk_party_salvage"),"Atlas":t("hk_party_cargo_run")},
        "openings":{"Nova":{"role":t("tm_c_pilot"),"ship":"Gladius","assembly":t("s_bc_k_jetzt")},"Iris":{"role":t("hk_party_operator"),"ship":"Vulture","assembly":t("hk_party_in_twenty")},"Atlas":{"role":t("tm_c_schuetze"),"ship":"Caterpillar","assembly":t("s_bc_k_jetzt")}}
    })
}

/// Rebuild one simulated seat when its context changes. This only touches the offline fixture.
fn set_status(room: &mut Value, id: &str, mode: &str) {
    let Some(member) = room["members"].as_array_mut().and_then(|members| members.iter_mut().find(|m| m["id"] == id))
    else {
        return;
    };
    member["online"] = json!(mode != "offline");
    member["ship"] = Value::Null;
    member["role"] = json!("");
    let profile = match mode {
        "foot" => json!({"seat":"foot","health":100}),
        "ship" | "turret" => {
            let role = if mode == "turret" { "gunner" } else { "pilot" };
            let ship = format!("sim-{id}");
            member["ship"] = json!(ship);
            member["role"] = json!(role);
            let class = txt(&SHIPS["preview_metrics"]["Arden"], "ship");
            room["ships"][&ship] = json!(model_name(class));
            json!({"seat":mode,"ship":class,"role":role,"health":100,"shields":100,"hull":100})
        }
        _ => Value::Null,
    };
    room["preview_metrics"][id] = profile;
    // Keep the map free of empty vessels after a member goes on foot or offline.
    let occupied: Vec<_> = list(room, "members").iter().filter_map(|m| m["ship"].as_str().map(str::to_owned)).collect();
    if let Some(ships) = room["ships"].as_object_mut() {
        ships.retain(|key, _| occupied.contains(key));
    }
}

fn set_membership(room: &mut Value, id: &str, present: bool) {
    if room["leader"] == id {
        return;
    }
    if present {
        if list(room, "members").iter().any(|m| m["id"] == id) {
            return;
        }
        if let Some(members) = room["members"].as_array_mut() {
            members.push(json!({"id":id,"name":id,"online":true}));
            set_status(room, id, "foot");
        }
    } else {
        set_status(room, id, "offline");
        if let Some(members) = room["members"].as_array_mut() {
            members.retain(|m| m["id"] != id);
        }
        if let Some(metrics) = room["preview_metrics"].as_object_mut() {
            metrics.remove(id);
        }
    }
}

impl Operations {
    pub(super) fn simulator(&mut self, ui: &mut Ui) {
        if ui.button(t("hk_party_sim_restore")).clicked() {
            self.data = snapshot();
        }
        let room = &mut self.data["room"];
        let ids = ["Mira", "Arden", "Vega", "Nova", "Iris", "Rook", "Vale", "Atlas"];
        if self.sim_member.is_empty() {
            self.sim_member = ids[0].to_owned();
        }
        egui::ComboBox::from_id_salt("sim-party-member").selected_text(&self.sim_member).show_ui(ui, |ui| {
            for id in ids {
                ui.selectable_value(&mut self.sim_member, id.to_owned(), id);
            }
        });
        let id = self.sim_member.as_str();
        let mut present = list(room, "members").iter().any(|m| m["id"] == id);
        if room["leader"] != id && ui.checkbox(&mut present, t("hk_party_in_group")).changed() {
            set_membership(room, id, present);
        }
        if !present {
            return;
        }
        let current = room["preview_metrics"][id]["seat"].as_str().unwrap_or("offline").to_owned();
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                ("foot", "FPS".to_owned()),
                ("ship", t("sd_art_gelb")),
                ("turret", t("hk_party_turret")),
                ("offline", t("hk_party_offline")),
            ] {
                if ui.selectable_label(current == mode, label).clicked() && current != mode {
                    set_status(room, id, mode);
                }
            }
        });
        let m = &mut room["preview_metrics"][id];
        let aboard = matches!(m["seat"].as_str(), Some("ship" | "turret" | "vehicle"));
        if !m.is_null() {
            for (key, label) in
                [("health", "hk_party_health_col"), ("shields", "kat_unter_schild"), ("hull", "hk_party_hull_col")]
            {
                if key == "health" || aboard {
                    let mut n = m[key].as_u64().unwrap_or(100);
                    if ui.add(egui::Slider::new(&mut n, 0..=100).text(t(label))).changed() {
                        m[key] = json!(n);
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [
                    ("injured", "hk_party_injured"),
                    ("hit", "hk_party_hit"),
                    ("radar", "hk_party_sim_lock"),
                    ("missile", "hk_party_sim_missile"),
                ] {
                    if key == "injured" || aboard {
                        let mut on = flag(m, key);
                        if ui.checkbox(&mut on, t(label)).changed() {
                            m[key] = json!(on);
                        }
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simulated_member_status_replaces_only_the_selected_seat_and_clears_obsolete_metrics() {
        let mut data = snapshot();
        assert!(flag(&data, "leader_invites_only"));
        let room = &mut data["room"];
        let arden = room["preview_metrics"]["Arden"].clone();
        set_membership(room, "Vega", false);
        assert!(list(room, "members").iter().all(|m| m["id"] != "Vega"));
        assert!(room["preview_metrics"]["Vega"].is_null());
        set_membership(room, "Vega", true);
        assert_eq!(room["preview_metrics"]["Vega"]["seat"], "foot");
        for mode in ["turret", "foot", "offline", "ship"] {
            set_status(room, "Mira", mode);
            let metrics = &room["preview_metrics"]["Mira"];
            if mode == "offline" {
                assert!(metrics.is_null());
            } else {
                assert_eq!(metrics["seat"], mode);
                assert_eq!(metrics["shields"].is_number(), mode != "foot");
            }
            assert_eq!(room["preview_metrics"]["Arden"], arden);
        }
    }
}
