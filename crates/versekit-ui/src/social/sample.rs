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

/// A frame depends only on the native scene clock, so pause, seeking and repeat are deterministic.
impl Operations {
    pub(crate) fn preview_frame(&mut self, frame: Option<(usize, f64)>) {
        if self.scene_frame == frame {
            return;
        }
        self.scene_frame = frame;
        let Some((step, time)) = frame else {
            self.data = snapshot();
            return;
        };
        let progress = (time / 3.0).clamp(0.0, 1.0);
        let room = &mut self.data["room"];
        if !room["members"].is_array() {
            self.data = snapshot();
        }
        let room = &mut self.data["room"];
        let mut members = vec![json!({"id":"Mira","name":"Mira","online":true,"ship":"a","role":"pilot"})];
        room["ships"] = json!({"a":SHIPS["ships"]["a"]});
        let mut mira = SHIPS["preview_metrics"]["Mira"].clone();
        mira["hit"] = json!(false);
        mira["missile"] = json!(false);
        room["preview_metrics"] = json!({"Mira":mira});
        if (1..=10).contains(&step) {
            let seat = match step {
                6 => "turret",
                7 | 8 => "foot",
                _ => "ship",
            };
            let aboard = seat != "foot";
            let online = step < 9;
            members.push(json!({"id":"Nova","name":"Nova","online":online}));
            if !online {
                members[1]["ship"] = json!("b");
                room["ships"]["b"] = json!(model_name(txt(&SHIPS["preview_metrics"]["Nova"], "ship")));
            }
            if online {
                let mut m = json!({"seat":seat,"health":100,"place":"Yela"});
                if aboard {
                    let ship = &SHIPS["preview_metrics"]["Nova"]["ship"];
                    m["ship"] = ship.clone();
                    m["role"] = json!(if seat == "turret" { "gunner" } else { "pilot" });
                    members[1]["ship"] = json!("b");
                    room["ships"]["b"] = json!(model_name(ship.as_str().unwrap_or_default()));
                    let value = |event: usize, loss: f64| {
                        if step < event {
                            100
                        } else if step == event {
                            (100.0 - progress * loss).round() as u64
                        } else {
                            100 - loss as u64
                        }
                    };
                    m["shields"] = json!(value(2, 65.0));
                    m["hull"] = json!(value(3, 40.0));
                    m["hit"] = json!(matches!(step, 2 | 3));
                    m["radar"] = json!(step == 4);
                    m["missile"] = json!(step == 5);
                } else if step == 8 {
                    m["health"] = json!((100.0 - 55.0 * progress).round() as u64);
                    m["injured"] = json!(true);
                }
                room["preview_metrics"]["Nova"] = m;
            }
        }
        room["members"] = json!(members);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_party_scene_seeks_and_repeats_without_carrying_damage() {
        let mut ops = Operations::default();
        for (step, field, end) in [(2, "shields", 35), (3, "hull", 60), (8, "health", 45)] {
            ops.preview_frame(Some((step, 3.0)));
            assert_eq!(ops.data["room"]["preview_metrics"]["Nova"][field], end);
            ops.preview_frame(Some((step, 0.0)));
            assert_eq!(ops.data["room"]["preview_metrics"]["Nova"][field], 100);
        }
        ops.preview_frame(Some((9, 0.0)));
        assert_eq!(ops.data["room"]["members"][1]["online"], false);
        ops.preview_frame(Some((11, 0.0)));
        assert_eq!(ops.data["room"]["members"].as_array().unwrap().len(), 1);
    }
}
