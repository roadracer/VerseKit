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
        let t = crate::desk::patrol_elapsed(step, time);
        if self.data.is_null() {
            self.data = snapshot();
        }
        let room = &mut self.data["room"];
        let phase = |at: f64, d: f64| {
            let f = ((t - at) / d).clamp(0.0, 1.0);
            f * f * (3.0 - 2.0 * f)
        };
        let hit = |at, loss| loss * phase(at, 0.32);
        let heal = phase(46.0, 2.4);
        let recover = |v: f64| (v + (100.0 - v) * heal).round() as u64;
        let flash = |at: f64| if t >= at { (-(t - at) * 2.65).exp() } else { 0.0 };
        let shield_flash = flash(6.32).max(flash(7.7)).max(flash(9.26));
        let hull_flash = flash(11.25).max(flash(12.9)).max(flash(14.55));
        let foot = (28.0..48.8).contains(&t);
        let ship = |id: &str, place: &str, front: u64, rear: u64, hull: u64, hp: u64| {
            json!({
                "ship":SHIPS["preview_metrics"][id]["ship"],"seat":"ship","role":"pilot","place":place,
                "front":front,"rear":rear,"shields":(front+rear).div_ceil(2),"hull":hull,"health":hp
            })
        };
        let mut nova = ship(
            "Nova",
            "Yela",
            recover(100.0 - hit(6.32, 32.0) - hit(7.7, 39.0) - hit(9.26, 29.0)),
            recover(100.0 - hit(9.26, 22.0)),
            recover(100.0 - hit(11.25, 18.0) - hit(12.9, 19.0) - hit(14.55, 9.0)),
            100,
        );
        if foot {
            nova = json!({"seat":"foot","place":SHIPS["surface_place"],"health":recover(100.0-hit(32.12,23.0)-hit(36.15,25.0)),
                "leg":phase(32.12,0.32)*(1.0-heal),"arm":phase(36.15,0.32)*(1.0-heal)});
        } else {
            nova["impact"] = json!(hull_flash);
            nova["shield_hit"] = json!(shield_flash);
            nova["hit"] = json!(shield_flash + hull_flash > 0.13);
            nova["radar"] = json!((16.0..20.0).contains(&t));
            nova["missile"] = json!((20.0..25.0).contains(&t));
        }
        let seat = |id: &str, online| json!({"id":id,"name":id,"online":online});
        let mut members = vec![seat("Mira", true), seat("Nova", true), seat("Rook", true)];
        let mut metrics = json!({"Mira":ship("Mira","Orison",100,88,100,100),"Nova":nova,"Rook":{"seat":"foot","place":"Lorville","health":100}});
        if (2.5..45.15).contains(&t) {
            members.push(seat("Arden", t < 40.0));
            let mut arden = ship("Arden", "Daymar", 92, 72, 96, 91);
            if (25.0..28.0).contains(&t) {
                arden["seat"] = json!("turret");
                arden["role"] = json!("gunner");
            }
            if t >= 40.0 {
                arden = json!({"last_model":SHIPS["preview_metrics"]["Arden"]["ship"]});
            }
            metrics["Arden"] = arden;
        }
        room["ships"] = json!({});
        room["members"] = json!(members);
        room["preview_metrics"] = metrics;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patrol_seeks_across_independent_shields_wounds_departure_and_recovery() {
        let mut ops = Operations::default();
        for (step, time, count, hp) in
            [(0, 0.0, 3, 100), (2, 2.1, 4, 100), (9, 1.0, 4, 52), (11, 3.0, 3, 52), (12, 4.0, 3, 100)]
        {
            ops.preview_frame(Some((step, time)));
            let room = &ops.data["room"];
            assert_eq!(list(room, "members").len(), count);
            let nova = &room["preview_metrics"]["Nova"];
            assert_eq!(nova["health"], hp);
            if step == 2 {
                assert_eq!(nova["front"], 29);
                assert_eq!(nova["rear"], 100);
            }
            if step == 9 {
                assert_eq!(nova["arm"], 1.0);
                assert_eq!(nova["leg"], 1.0);
            }
        }
    }
}
