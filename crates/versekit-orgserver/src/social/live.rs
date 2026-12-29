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

use super::{Caller, Request, Response, Server, Social, State, conflict, denied, invalid};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

const TTL: u64 = 8;

// This channel belongs to one seat. Removing or replacing the seat drops everything.
// Seat skips this field for both serialization and deserialization.
#[derive(Clone, Default)]
pub(super) struct Channel {
    pub(super) membership: Option<String>,
    grant: Option<String>,
    active: u64,
    location: bool,
    snapshot: Option<(u64, Metrics)>,
    absence: Option<(u64, &'static str)>,
}
impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Channel")
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metrics {
    #[serde(skip_serializing_if = "Option::is_none")]
    armor: Option<Box<[Option<String>; 6]>>,
    character: Option<String>,
    health: Option<u8>,
    seat: Option<String>,
    ship: Option<String>,
    role: Option<String>,
    shields: Option<u8>,
    hull: Option<u8>,
    speed: Option<u32>,
    place: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quantum: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    missile: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radar: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    injured: Option<bool>,
}
impl Metrics {
    fn valid(&self) -> bool {
        let vehicle_alarm = [self.hit, self.missile, self.radar].contains(&Some(true));
        (!vehicle_alarm || matches!(self.seat.as_deref(), Some("ship" | "vehicle" | "turret")))
            && (self.quantum.is_none() || matches!(self.seat.as_deref(), Some("ship" | "turret")))
            && self.armor.as_ref().is_none_or(|slots| {
                self.seat.as_deref() == Some("foot")
                    && slots.iter().flatten().all(|class| {
                        (1..=96).contains(&class.len())
                            && class.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                    })
            })
            && (self.injured != Some(true) || self.health.is_some())
            && self
                .ship
                .iter()
                .chain(self.place.iter())
                .chain(self.character.iter())
                .all(|s| !s.is_empty() && s.chars().count() <= 120 && !s.chars().any(char::is_control))
            && self.role.as_deref().is_none_or(|r| matches!(r, "pilot" | "gunner" | "crew"))
            && self.seat.as_deref().is_none_or(|v| matches!(v, "foot" | "ship" | "vehicle" | "turret"))
            && self.health.is_none_or(|n| n <= 100)
            && (self.seat.as_deref() != Some("foot")
                || (self.ship.is_none()
                    && self.hull.is_none()
                    && self.shields.is_none()
                    && self.role.is_none()
                    && self.speed.is_none()))
            && self.shields.is_none_or(|n| n <= 100)
            && self.hull.is_none_or(|n| n <= 100)
    }
}
#[derive(Deserialize)]
struct Packet {
    room: String,
    membership: String,
    #[serde(flatten)]
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    View,
    Enable { location: bool },
    Publish { grant: String, sampled: u64, metrics: Option<Metrics> },
    Stop { grant: String },
}

pub(in crate::social) fn expire(social: &mut Social, now: u64) {
    for seat in social.rooms.values_mut().flat_map(|r| r.members.values_mut()) {
        if now.saturating_sub(seat.live.active) >= TTL {
            seat.live.grant = None;
        }
        if let Some((at, _)) = &seat.live.snapshot
            && now.saturating_sub(*at) >= TTL
        {
            seat.live.absence = Some((at.saturating_add(TTL), "expired"));
            seat.live.snapshot = None;
        }
        if seat.live.absence.is_some_and(|(at, _)| now.saturating_sub(at) >= TTL) {
            seat.live.absence = None;
        }
    }
}

pub(crate) fn disconnect(social: &mut Social, member: &str) {
    for room in social.rooms.values_mut() {
        if let Some(seat) = room.members.get_mut(member) {
            seat.live = Channel::default();
        }
    }
}

pub(crate) fn handle(server: &Server, state: &mut State, caller: &Caller, request: &Request, now: u64) -> Response {
    let Ok(packet) = serde_json::from_slice::<Packet>(&request.body) else { return invalid() };
    expire(&mut state.social, now);
    let Some(room) = state.social.rooms.get_mut(&packet.room) else { return denied() };
    let Some(seat) = room.members.get_mut(&caller.member) else { return denied() };
    if seat.live.membership.as_deref() != Some(&packet.membership) {
        return conflict();
    }
    let mut grant = None;
    match packet.action {
        Action::View => {}
        Action::Enable { location } => {
            seat.live.location = location;
            grant = Some(server.random_hex(16));
            seat.live.grant.clone_from(&grant);
            seat.live.active = now;
            seat.live.snapshot = None;
            seat.live.absence = None;
        }
        Action::Stop { grant } => {
            if seat.live.grant.as_ref() != Some(&grant) {
                return conflict();
            }
            seat.live.grant = None;
            seat.live.snapshot = None;
            seat.live.absence = None;
        }
        Action::Publish { grant, sampled, metrics } => {
            if seat.live.grant.as_ref() != Some(&grant) {
                return conflict();
            }
            if metrics.as_ref().is_some_and(|m| !m.valid() || (m.place.is_some() && !seat.live.location)) {
                return invalid();
            }
            if sampled > now.saturating_add(1) || now.saturating_sub(sampled) >= TTL {
                return conflict();
            }
            seat.live.active = now;
            seat.live.absence = metrics.is_none().then_some((now, "empty"));
            seat.live.snapshot = metrics.map(|m| (sampled.min(now), m));
        }
    }
    let location = seat.live.location;
    let members: BTreeMap<_, _> = room
        .members
        .iter()
        .filter_map(|(id, seat)| {
            let (at, metrics) = seat.live.snapshot.as_ref()?;
            Some((id, json!({"remaining":TTL.saturating_sub(now.saturating_sub(*at)), "metrics":metrics})))
        })
        .collect();
    let absent: BTreeMap<_, _> =
        room.members.iter().filter_map(|(id, seat)| seat.live.absence.map(|(_, reason)| (id, reason))).collect();
    Response::json(
        200,
        &json!({"armor_v1":true,"quantum_v1":true,"grant":grant,"location":location,
            "members":members,"server_time":now,"absent":absent}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn party_metrics_validate_health_context_and_name() {
        let valid = |v| serde_json::from_value::<Metrics>(v).is_ok_and(|m| m.valid());
        assert!(valid(json!({"seat":"foot","health":0,"character":"Mira"})));
        assert!(valid(json!({"ship":"Cutter","hull":0})));
        assert!(valid(json!({"seat":"ship","health":84,"hit":true,"missile":true,"radar":true,"injured":true})));
        assert!(valid(json!({"seat":"foot","health":90,"injured":true})));
        assert!(valid(json!({"seat":"foot","armor":[null,"cds_core_01",null,null,null,null]})));
        assert!(valid(json!({"seat":"ship","quantum":true,"missile":true})));
        assert!(valid(json!({"seat":"turret","quantum":true})));
        for data in [
            json!({"quantum":true}),
            json!({"seat":"foot","quantum":true}),
            json!({"seat":"vehicle","quantum":true}),
            json!({"seat":"ship","quantum":"destination"}),
            json!({"seat":"foot","armor":[null]}),
            json!({"seat":"ship","armor":[null,"core",null,null,null,null]}),
            json!({"seat":"foot","armor":[null,"../log",null,null,null,null]}),
            json!({"seat":"foot","armor":[null,"a".repeat(97),null,null,null,null]}),
            json!({"seat":"foot","armor":{"unknown":"class"}}),
            json!({"seat":"foot","missile":true}),
            json!({"seat":"foot","radar":true}),
            json!({"hit":true}),
            json!({"seat":"ship","hit":"true"}),
            json!({"injured":true}),
            json!({"health":101}),
            json!({"seat":"foot","hull":100}),
            json!({"seat":"maybe"}),
            json!({"character":"a\nb"}),
        ] {
            assert!(!valid(data));
        }
    }
}
