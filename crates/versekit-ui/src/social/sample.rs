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
pub(super) fn snapshot() -> Value {
    let time = now();
    let ships: Value = serde_json::from_str(include_str!("sample_ships.json")).expect("party preview ships");
    let seat = |id: &str, ship: Option<&str>, r: &str, online: bool| {
        json!({
            "id":id,"name":id,"ship":ship,"role":r,"online":online,
            "updated":time-100,"last_contact":if online{time}else{time-65},"place":null
        })
    };
    json!({
        "me":"Mira","room":{"id":"example","title":t("hk_party_mira_group"),"leader":"Mira","open_invites":false,
          "members":[seat("Mira",Some("a"),"pilot",true),seat("Arden",Some("b"),"pilot",true),seat("Vega",Some("b"),"gunner",true),seat("Nova",None,"",true),seat("Iris",Some("c"),"pilot",true),seat("Rook",None,"",true),seat("Vale",None,"",true),seat("Atlas",None,"",false)],
          "ships":ships["ships"], "preview_metrics":ships["preview_metrics"]},
        "invitations":[],"sent":[],
        "directory":[{"id":"Nova","name":"Nova","online":true},{"id":"Iris","name":"Iris","online":true},{"id":"Atlas","name":"Atlas","online":false}],
        "listings":{"Nova":t("hk_party_patrol"),"Iris":t("hk_party_salvage"),"Atlas":t("hk_party_cargo_run")},
        "openings":{"Nova":{"role":t("tm_c_pilot"),"ship":"Gladius","assembly":t("s_bc_k_jetzt")},"Iris":{"role":t("hk_party_operator"),"ship":"Vulture","assembly":t("hk_party_in_twenty")},"Atlas":{"role":t("tm_c_schuetze"),"ship":"Caterpillar","assembly":t("s_bc_k_jetzt")}}
    })
}
