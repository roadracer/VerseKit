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

//! Authenticated party membership is independent of warehouse permissions.
use super::{
    Caller, Server, State,
    http::{Request, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) mod live;

const INVITE_SECONDS: u64 = 900;
const ONLINE_SECONDS: u64 = 45;
const LEADER_ABSENCE_SECONDS: u64 = 300;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub(super) struct Social {
    rooms: BTreeMap<String, Room>,
    #[serde(skip)]
    contacts: BTreeMap<String, u64>,
    #[serde(default)]
    // Older servers stored scheduled operations here. Preserve them on every save.
    #[serde(rename = "calendar", skip_serializing_if = "BTreeMap::is_empty")]
    archived_calendar: BTreeMap<String, Value>,
    #[serde(default)]
    friends: Vec<Friendship>,
    #[serde(default)]
    listings: BTreeMap<String, String>,
    #[serde(default)]
    openings: BTreeMap<String, Opening>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Opening {
    room: String,
    role: String,
    ship: String,
    assembly: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Friendship {
    from: String,
    to: String,
    accepted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Room {
    // r11 requires these two fields. Never import its old title or invitation policy.
    #[serde(rename = "title", skip_deserializing)]
    legacy_title: String,
    #[serde(rename = "open_invites", skip_deserializing)]
    legacy_open_invites: bool,
    leader: String,
    // Legacy "invited" entries had no issuer and cannot be trusted after upgrade.
    #[serde(default)]
    leader_invitations: BTreeMap<String, u64>,
    #[serde(skip)]
    leadership_since: Option<u64>,
    members: BTreeMap<String, Seat>,
    ships: BTreeMap<String, String>,
}

impl Room {
    fn transfer(&mut self, member: String, since: Option<u64>) {
        self.leader = member;
        self.leadership_since = since;
        self.leader_invitations.clear();
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Seat {
    #[serde(skip)]
    live: live::Channel,
    joined: u64,
    updated: u64,
    #[serde(skip)]
    contact: Option<u64>,
    ship: Option<String>,
    role: String,
    place: Option<String>,
}

impl Seat {
    fn new(now: u64) -> Self {
        Self { joined: now, updated: now, contact: Some(now), ..Self::default() }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Create {
        // Accept older clients that still send a display title.
        #[serde(default, rename = "title")]
        _title: Option<String>,
    },
    TransferLeader {
        member: String,
    },
    InviteMember {
        member: String,
    },
    AcceptInvite {
        room: String,
    },
    DeclineInvite {
        room: String,
    },
    Leave,
    Close,
    Kick {
        member: String,
    },
    NewShip {
        model: String,
    },
    Board {
        ship: Option<String>,
        role: String,
    },
    Place {
        place: Option<String>,
    },
    FriendRequest {
        member: String,
    },
    FriendAccept {
        member: String,
    },
    FriendRemove {
        member: String,
    },
    List {
        text: String,
        #[serde(default)]
        role: String,
        #[serde(default)]
        ship: String,
        #[serde(default)]
        assembly: String,
    },
    Unlist,
}

fn invalid() -> Response {
    Response::problem(400, "INVALID_BODY", "invalid social command")
}
fn denied() -> Response {
    Response::problem(403, "ACCESS_DENIED", "action unavailable")
}
fn conflict() -> Response {
    Response::problem(409, "CONFLICT", "membership or seat changed")
}
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)
}

impl Social {
    fn room_id(&self, user: &str) -> Option<String> {
        self.rooms.iter().find(|(_, r)| r.members.contains_key(user)).map(|(id, _)| id.clone())
    }

    fn view(&mut self, server: &Server, user: &str, now: u64) -> Value {
        self.contacts.insert(user.to_owned(), now);
        let room = self.room_id(user).and_then(|id| {
            let room = self.rooms.get_mut(&id)?;
            let own = room.members.get_mut(user)?;
            own.contact = Some(now);
            let membership = own.live.membership.get_or_insert_with(|| server.random_hex(16)).clone();
            let seats: Vec<_> = room
                .members
                .iter()
                .map(|(id, seat)| {
                    json!({
                        "id":id, "name":server.member_name(id), "updated":seat.updated, "last_contact":seat.contact,
                        "online":seat.contact.is_some_and(|at| now.saturating_sub(at) <= ONLINE_SECONDS),
                        "role":seat.role,"ship":seat.ship,"place":seat.place,
                    })
                })
                .collect();
            Some(json!({"id":id, "membership":membership, "leader":room.leader, "members":seats,
                "ships":room.ships}))
        });
        let hobosec = server.config.public_url.trim_end_matches('/') == "https://orga.hobosec.space";
        let friends: Vec<_> = self.friends.iter().filter(|f| !hobosec && (f.from == user || f.to == user)).collect();
        let directory = if hobosec {
            server.config.members.iter().filter(|m| m.id != user)
                .map(|m| json!({"id":m.id,"name":m.name,"online":self.contacts.get(&m.id).is_some_and(|at| now.saturating_sub(*at) <= ONLINE_SECONDS)})).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let openings: BTreeMap<_, _> = self
            .openings
            .iter()
            .filter(|(owner, opening)| {
                self.rooms.get(&opening.room).is_some_and(|r| r.members.contains_key(*owner) && &r.leader == *owner)
            })
            .collect();
        let invitations: Vec<_> = self
            .rooms
            .iter()
            .filter(|(_, r)| r.leader_invitations.get(user).is_some_and(|end| now < *end))
            .map(|(id, r)| json!({"id":id,"leader_name":server.member_name(&r.leader)}))
            .collect();
        let sent: Vec<_> = self
            .room_id(user)
            .and_then(|id| self.rooms.get(&id))
            .into_iter()
            .filter(|r| r.leader == user)
            .flat_map(|r| r.leader_invitations.iter().filter(|(_, end)| now < **end).map(|(id, _)| id))
            .collect();
        json!({"leader_invites_only":true,"me":user, "room":room, "directory":directory,"invitations":invitations,"sent":sent,"openings":openings,"friends":friends,"listings":self.listings})
    }

    fn move_to(&mut self, user: &str, target: String, now: u64) -> Result<(), Response> {
        if let Some(old) = self.room_id(user) {
            if old == target {
                return Ok(());
            }
            let r = self.rooms.get_mut(&old).ok_or_else(denied)?;
            r.members.remove(user);
            self.openings.remove(user);
            self.listings.remove(user);
            if r.members.is_empty() {
                self.rooms.remove(&old);
            } else if r.leader == user {
                r.transfer(r.members.iter().min_by_key(|(_, seat)| seat.joined).unwrap().0.clone(), Some(now));
            }
        }
        let r = self.rooms.get_mut(&target).ok_or_else(denied)?;
        r.leader_invitations.remove(user);
        r.members.insert(user.into(), Seat::new(now));
        Ok(())
    }

    fn change(&mut self, server: &Server, user: &str, command: Command, now: u64) -> Result<(), Response> {
        let room_id = self.room_id(user);
        match command {
            Command::AcceptInvite { room } | Command::DeclineInvite { room } if !self.rooms.contains_key(&room) => {
                return Err(denied());
            }
            Command::DeclineInvite { room } => {
                self.rooms.get_mut(&room).ok_or_else(denied)?.leader_invitations.remove(user);
            }
            Command::AcceptInvite { room } => {
                if !self.rooms.get(&room).and_then(|r| r.leader_invitations.get(user)).is_some_and(|end| now < *end) {
                    return Err(denied());
                }
                self.move_to(user, room, now)?;
            }
            Command::FriendRequest { .. } | Command::FriendAccept { .. } | Command::FriendRemove { .. }
                if server.config.public_url.trim_end_matches('/') == "https://orga.hobosec.space" =>
            {
                return Err(denied());
            }
            Command::FriendRequest { member } => {
                if member == user || server.config.member(&member).is_none() {
                    return Err(invalid());
                }
                if self.friends.iter().any(|f| (f.from == user && f.to == member) || (f.from == member && f.to == user))
                {
                    return Err(conflict());
                }
                self.friends.push(Friendship { from: user.into(), to: member, accepted: false });
            }
            Command::FriendAccept { member } => {
                let f = self.friends.iter_mut().find(|f| f.to == user && f.from == member).ok_or_else(denied)?;
                f.accepted = true;
            }
            Command::FriendRemove { member } => {
                self.friends.retain(|f| !((f.from == user && f.to == member) || (f.from == member && f.to == user)));
            }
            Command::List { text, role, ship, assembly } => {
                if !label(&text) || [&role, &ship, &assembly].into_iter().any(|s| !s.is_empty() && !label(s)) {
                    return Err(invalid());
                }
                if let Some(id) = room_id {
                    let room = &self.rooms[&id];
                    if room.leader != user {
                        return Err(denied());
                    }
                    self.openings.insert(user.into(), Opening { room: id, role, ship, assembly });
                }
                self.listings.insert(user.into(), text);
            }
            Command::Unlist => {
                self.openings.remove(user);
                self.listings.remove(user);
            }
            Command::Create { .. } => {
                if room_id.is_some() {
                    return Err(conflict());
                }
                self.rooms.insert(
                    server.random_hex(16),
                    Room {
                        legacy_title: String::new(),
                        legacy_open_invites: false,
                        leader: user.into(),
                        leadership_since: Some(now),
                        leader_invitations: BTreeMap::new(),
                        members: BTreeMap::from([(user.into(), Seat::new(now))]),
                        ships: BTreeMap::new(),
                    },
                );
            }
            other => {
                let id = room_id.ok_or_else(denied)?;
                let room = self.rooms.get_mut(&id).ok_or_else(denied)?;
                let leader = room.leader == user;
                match other {
                    Command::InviteMember { member } if leader => {
                        if server.config.member(&member).is_none() || room.members.contains_key(&member) {
                            return Err(invalid());
                        }
                        room.leader_invitations.insert(member, now + INVITE_SECONDS);
                    }
                    Command::TransferLeader { member }
                        if leader && member != user && room.members.contains_key(&member) =>
                    {
                        room.transfer(member, Some(now));
                        self.openings.remove(user);
                        self.listings.remove(user);
                    }
                    Command::Close if leader => {
                        for member in room.members.keys() {
                            self.openings.remove(member);
                            self.listings.remove(member);
                        }
                        self.rooms.remove(&id);
                    }
                    Command::Leave => {
                        self.openings.remove(user);
                        self.listings.remove(user);
                        room.members.remove(user);
                        if room.members.is_empty() {
                            self.rooms.remove(&id);
                        } else if leader {
                            room.transfer(
                                room.members.iter().min_by_key(|(_, s)| s.joined).unwrap().0.clone(),
                                Some(now),
                            );
                        }
                    }
                    Command::Kick { member } if leader && member != user => {
                        room.members.remove(&member).ok_or_else(denied)?;
                        self.openings.remove(&member);
                        self.listings.remove(&member);
                    }
                    Command::NewShip { model } => {
                        if !label(&model) || room.ships.len() >= 64 {
                            return Err(invalid());
                        }
                        let ship = server.random_hex(12);
                        room.ships.insert(ship.clone(), model);
                        let seat = room.members.get_mut(user).ok_or_else(denied)?;
                        seat.ship = Some(ship);
                        seat.role = String::from("pilot");
                        seat.updated = now;
                    }
                    Command::Board { ship, role } => {
                        if !matches!(role.as_str(), "" | "pilot" | "gunner" | "passenger")
                            || ship.as_ref().is_some_and(|s| !room.ships.contains_key(s))
                            || (!role.is_empty() && ship.is_none())
                        {
                            return Err(invalid());
                        }
                        if role == "pilot"
                            && room.members.iter().any(|(id, s)| id != user && s.ship == ship && s.role == "pilot")
                        {
                            return Err(conflict());
                        }
                        let seat = room.members.get_mut(user).ok_or_else(denied)?;
                        seat.ship = ship;
                        seat.role = role;
                        seat.updated = now;
                    }
                    Command::Place { place } => {
                        if place.as_ref().is_some_and(|s| !label(s)) {
                            return Err(invalid());
                        }
                        let seat = room.members.get_mut(user).ok_or_else(denied)?;
                        seat.place = place;
                        seat.updated = now;
                    }
                    _ => return Err(denied()),
                }
            }
        }
        for room in self.rooms.values_mut() {
            room.ships.retain(|ship, _| room.members.values().any(|s| s.ship.as_ref() == Some(ship)));
        }
        Ok(())
    }

    pub(super) fn reconcile(&mut self, config: &super::Config) {
        let active = |id: &str| config.member(id).is_some();
        self.rooms.retain(|_, room| {
            room.members.retain(|id, _| active(id));
            room.leader_invitations.retain(|id, _| active(id));
            if !room.members.contains_key(&room.leader) {
                let Some((id, _)) = room.members.iter().min_by_key(|(_, seat)| seat.joined) else {
                    return false;
                };
                room.transfer(id.clone(), None);
            }
            room.ships.retain(|ship, _| room.members.values().any(|s| s.ship.as_ref() == Some(ship)));
            true
        });
        self.openings.retain(|id, ad| {
            let valid = self.rooms.get(&ad.room).is_some_and(|r| r.members.contains_key(id) && r.leader == *id);
            if !valid {
                self.listings.remove(id);
            }
            valid
        });
        self.listings.retain(|id, _| active(id));
        self.friends.retain(|f| active(&f.from) && active(&f.to));
    }
}

// Presence is refreshed by the normal social poll, independently of telemetry sharing.
pub(super) fn tick(server: &Server, state: &mut State, now: u64) -> std::io::Result<()> {
    live::expire(&mut state.social, now);
    let mut changes = Vec::new();
    for (id, room) in &mut state.social.rooms {
        let since = *room.leadership_since.get_or_insert(now);
        let last = room.members.get(&room.leader).and_then(|s| s.contact).unwrap_or(since).max(since);
        if now.saturating_sub(last) >= LEADER_ABSENCE_SECONDS
            && let Some((member, _)) = room
                .members
                .iter()
                .filter(|(id, s)| {
                    **id != room.leader && s.contact.is_some_and(|at| now.saturating_sub(at) <= ONLINE_SECONDS)
                })
                .min_by_key(|(_, s)| s.joined)
        {
            changes.push((id.clone(), member.clone()));
        }
    }
    if !changes.is_empty() {
        let previous = state.social.clone();
        for (id, member) in changes {
            let room = state.social.rooms.get_mut(&id).unwrap();
            state.social.listings.remove(&room.leader);
            state.social.openings.remove(&room.leader);
            room.transfer(member, Some(now));
        }
        if let Err(error) = server.try_save(state) {
            state.social = previous;
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn handle(server: &Server, state: &mut State, caller: &Caller, request: &Request, now: u64) -> Response {
    if tick(server, state, now).is_err() {
        return Response::problem(503, "SAVE_FAILED", "could not save leadership transfer");
    }
    if request.method == "POST" {
        let Ok(mut body) = serde_json::from_slice::<Value>(&request.body) else { return invalid() };
        let Some(expected_room) = body.as_object_mut().and_then(|v| v.remove("expected_room")) else {
            return invalid();
        };
        if expected_room != json!(state.social.room_id(&caller.member)) {
            return conflict();
        }
        let Ok(cmd) = serde_json::from_value(body) else { return invalid() };
        let previous = state.social.clone();
        if let Err(response) = state.social.change(server, &caller.member, cmd, now) {
            return response;
        }
        if server.try_save(state).is_err() {
            state.social = previous;
            return Response::problem(503, "SAVE_FAILED", "could not save change");
        }
    }
    Response::json(200, &state.social.view(server, &caller.member, now))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Grant, hash};

    fn server() -> Server {
        let mut cfg = Config::new("http://127.0.0.1:1", "Party", "P");
        for name in ["a", "b", "c"] {
            cfg = cfg.with_member(name, name, "sample-member-key");
        }
        let server = Server::new(cfg);
        for name in ["a", "b", "c"] {
            server.lock().access.insert(
                hash(name),
                Grant { member: name.into(), scopes: vec!["social".into()], expires: 99999, family: name.into() },
            );
        }
        server
    }
    fn call(s: &Server, user: &str, mut cmd: Value, now: u64) -> (u16, Value) {
        if let Some(fields) = cmd.as_object_mut() {
            fields.entry("expected_room").or_insert_with(|| json!(s.lock().social.room_id(user)));
        }
        let verb = if cmd.is_null() { "GET" } else { "POST" };
        let req = Request::new(
            verb,
            "/versekit/v1/social",
            &[("Authorization", &format!("Bearer {user}"))],
            &serde_json::to_vec(&cmd).unwrap(),
        );
        let res = s.handle_at(&req, now);
        (res.status, serde_json::from_slice(&res.body).unwrap())
    }
    fn invite_and_accept(s: &Server, leader: &str, member: &str, at: u64) -> Value {
        let invitation = call(s, leader, json!({"action":"invite_member","member":member}), at);
        assert_eq!(invitation.0, 200);
        let room = &invitation.1["room"]["id"];
        let accepted = call(s, member, json!({"action":"accept_invite","room":room}), at + 1);
        assert_eq!(accepted.0, 200);
        accepted.1["room"].clone()
    }

    #[test]
    fn commands_from_an_old_room_cannot_change_its_replacement() {
        let s = server();
        let a = call(&s, "a", json!({"action":"create","title":"A"}), 10).1["room"]["id"].clone();
        assert_eq!(call(&s, "a", json!({"action":"close"}), 11).0, 200);
        let b = call(&s, "a", json!({"action":"create","title":"B"}), 12).1["room"]["id"].clone();
        for cmd in
            [json!({"action":"place","place":"Area18","expected_room":a}), json!({"action":"close","expected_room":a})]
        {
            assert_eq!(call(&s, "a", cmd, 13).0, 409);
        }
        let current = call(&s, "a", Value::Null, 14).1;
        assert_eq!(current["room"]["id"], b);
        assert!(current["room"]["members"][0]["place"].is_null());
    }

    #[test]
    fn live_metrics_belong_only_to_the_current_seat_and_expire_without_history() {
        let mut s = server();
        let file = std::env::temp_dir().join(format!("hobokit-room-{}.json", s.random_hex(16)));
        s.config.state_file = Some(file.clone());
        let room = call(&s, "a", json!({"action":"create","title":"Cargo"}), 10).1["room"]["id"].clone();
        let b = invite_and_accept(&s, "a", "b", 11)["membership"].clone();
        let a = call(&s, "a", Value::Null, 12).1["room"]["membership"].clone();
        let live = |user: &str, member: &Value, mut body: Value, at: u64| {
            body["room"] = room.clone();
            body["membership"] = member.clone();
            let req = Request::new(
                "POST",
                "/versekit/v1/social/live",
                &[("Authorization", &format!("Bearer {user}"))],
                &serde_json::to_vec(&body).unwrap(),
            );
            let res = s.handle_at(&req, at);
            (res.status, serde_json::from_slice::<Value>(&res.body).unwrap())
        };
        let view = json!({"op":"view"});
        let enable = json!({"op":"enable","location":false});
        assert_eq!(live("c", &a, view.clone(), 13).0, 403);
        assert!(live("b", &b, view.clone(), 13).1["members"].as_object().unwrap().is_empty());
        let enabled = live("a", &a, enable.clone(), 13).1;
        assert_eq!(enabled["server_time"], 13);
        let grant = enabled["grant"].clone();
        let publish = |grant: &Value, at: u64| {
            json!({"op":"publish","grant":grant,"sampled":at,
            "metrics":{"ship":"TEST_PRIVATE_SHIP","shields":82,"speed":240}})
        };
        assert_eq!(live("a", &a, publish(&Value::Null, 14), 14).0, 400);
        assert_eq!(live("a", &a, publish(&grant, 14), 14).0, 200);
        let mut with_place = publish(&grant, 14);
        with_place["metrics"]["place"] = json!("TEST_PRIVATE_PLACE");
        assert_eq!(live("a", &a, with_place, 14).0, 400);
        let got = live("b", &b, view.clone(), 15).1;
        assert_eq!(got["server_time"], 15);
        assert_eq!(got["members"]["a"]["remaining"], 7);
        assert_eq!(got["members"]["a"]["metrics"]["shields"], 82);
        assert!(got["members"]["a"]["metrics"]["place"].is_null());
        // Exercise an unrelated normal save while a current snapshot exists.
        assert_eq!(call(&s, "a", json!({"action":"invite_member","member":"c"}), 15).0, 200);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("TEST_PRIVATE_SHIP"));
        assert!(!saved.contains(grant.as_str().unwrap()));
        assert!(!saved.contains(a.as_str().unwrap()));
        assert!(!call(&s, "b", Value::Null, 15).1.to_string().contains("TEST_PRIVATE_SHIP"));
        assert_eq!(live("a", &a, json!({"op":"stop","grant":grant}), 16).0, 200);
        assert!(live("b", &b, view.clone(), 16).1["members"]["a"].is_null());
        assert_eq!(live("a", &a, publish(&grant, 17), 17).0, 409);
        let again = live("a", &a, enable.clone(), 18).1["grant"].clone();
        assert_eq!(live("a", &a, publish(&again, 18), 18).0, 200);
        assert!(live("b", &b, view.clone(), 26).1["members"]["a"].is_null());
        assert_eq!(live("a", &a, publish(&again, 26), 26).0, 409);
        let b_grant = live("b", &b, enable.clone(), 27).1["grant"].clone();
        assert_eq!(live("b", &b, publish(&b_grant, 27), 27).0, 200);
        assert_eq!(call(&s, "a", json!({"action":"kick","member":"b"}), 28).0, 200);
        assert!(live("a", &a, view.clone(), 28).1["members"]["b"].is_null());
        assert_eq!(live("b", &b, view.clone(), 28).0, 403);
        let new_b = invite_and_accept(&s, "a", "b", 29)["membership"].clone();
        assert_ne!(b, new_b);
        assert_eq!(live("b", &b, enable.clone(), 30).0, 409);
        assert_eq!(live("b", &new_b, publish(&b_grant, 30), 30).0, 409);

        // With a sender six seconds behind, even regular 3 s polls see a gap.
        let enabled = live("b", &new_b, enable, 31).1;
        let grant = &enabled["grant"];
        assert_eq!(live("b", &new_b, publish(grant, 26), 32).0, 200);
        assert_eq!(live("a", &a, view.clone(), 32).1["members"]["b"]["remaining"], 2);
        let expired = live("a", &a, view.clone(), 34).1;
        assert!(expired["members"]["b"].is_null());
        assert_eq!(expired["absent"]["b"], "expired");
        let empty = json!({"op":"publish","grant":grant,"sampled":34,"metrics":null});
        assert_eq!(live("b", &new_b, empty, 34).0, 200);
        assert_eq!(live("a", &a, view.clone(), 34).1["absent"]["b"], "empty");
        // Timestamp the next publication from the server clock. A later poll still sees it.
        let sampled = enabled["server_time"].as_u64().unwrap() + 4;
        assert_eq!(live("b", &new_b, publish(grant, sampled), 35).0, 200);
        assert_eq!(live("a", &a, view.clone(), 38).1["members"]["b"]["remaining"], 5);
        assert!(live("a", &a, view, 43).1["members"]["b"].is_null());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn only_a_current_leader_can_issue_invitations_and_transfer_leadership() {
        let s = server();
        let room = call(&s, "a", json!({"action":"create"}), 1).1["room"]["id"].clone();
        invite_and_accept(&s, "a", "b", 2);
        let transfer = |user, member, at| call(&s, user, json!({"action":"transfer_leader","member":member}), at).0;
        assert_eq!(transfer("b", "a", 4), 403);
        assert_eq!(transfer("a", "c", 5), 403);
        assert_eq!(call(&s, "b", json!({"action":"invite_member","member":"c"}), 6).0, 403);
        assert_eq!(call(&s, "a", json!({"action":"invite_member","member":"c"}), 7).0, 200);
        assert_eq!(transfer("a", "b", 8), 200);
        assert_eq!(call(&s, "c", json!({"action":"accept_invite","room":room}), 9).0, 403);
        for obsolete in [
            json!({"action":"invite"}),
            json!({"action":"invite_policy","everyone":true}),
            json!({"action":"join_listing","member":"b","room":room}),
            json!({"action":"join","code":"legacy"}),
        ] {
            assert_eq!(call(&s, "b", obsolete, 10).0, 400);
        }
        assert_eq!(call(&s, "b", json!({"action":"invite_member","member":"c"}), 11).0, 200);
        assert_eq!(call(&s, "c", json!({"action":"accept_invite","room":room}), 911).0, 403);
    }

    #[test]
    fn absence_transfers_to_the_earliest_online_member_after_five_minutes() {
        let s = server();
        let room = call(&s, "a", json!({"action":"create"}), 1).1["room"]["id"].as_str().unwrap().to_owned();
        invite_and_accept(&s, "a", "c", 2);
        invite_and_accept(&s, "a", "b", 4);
        call(&s, "c", Value::Null, 300);
        call(&s, "a", Value::Null, 303);
        call(&s, "b", Value::Null, 602);
        call(&s, "c", Value::Null, 602);
        assert_eq!(s.lock().social.rooms[&room].leader, "a");
        s.tick_social(603);
        assert_eq!(s.lock().social.rooms[&room].leader, "c");
        s.tick_social(1200);
        assert_eq!(s.lock().social.rooms[&room].leader, "c");
    }

    #[test]
    fn rollback_reads_rooms_without_reactivating_old_invitations() {
        #[derive(Deserialize)]
        struct LegacyRoom {
            title: String,
            leader: String,
            open_invites: bool,
            #[serde(default)]
            invited: BTreeMap<String, u64>,
            members: BTreeMap<String, Seat>,
            ships: BTreeMap<String, String>,
            invite: Option<(String, u64)>,
            #[serde(default)]
            invite_revision: u64,
        }
        let s = server();
        let created = call(&s, "a", json!({"action":"create"}), 1).1;
        assert_eq!(created["leader_invites_only"], true);
        assert!(created["room"].get("open_invites").is_none());
        let id = created["room"]["id"].as_str().unwrap();
        call(&s, "a", json!({"action":"invite_member","member":"b"}), 2);
        let saved = serde_json::to_value(&s.lock().social).unwrap();
        let room: LegacyRoom = serde_json::from_value(saved["rooms"][id].clone()).unwrap();
        assert!(room.title.is_empty() && !room.open_invites && room.invited.is_empty());
        assert!(room.invite.is_none() && room.invite_revision == 0);
        assert!(room.members.contains_key("a") && room.ships.is_empty());
        assert_eq!(room.leader, "a");
        assert_eq!(call(&s, "b", Value::Null, 3).1["leader_invites_only"], true);
    }

    #[test]
    fn upgrade_preserves_membership_and_discards_unattributed_invitations() {
        let s = server();
        let id = call(&s, "a", json!({"action":"create"}), 1).1["room"]["id"].as_str().unwrap().to_owned();
        let mut saved = serde_json::to_value(&s.lock().social).unwrap();
        let room = &mut saved["rooms"][&id];
        room.as_object_mut().unwrap().remove("leader_invitations");
        room["invited"] = json!({"c":999});
        room["open_invites"] = json!(true);
        room["invite"] = json!(["old", 999]);
        s.lock().social = serde_json::from_value(saved).unwrap();
        assert_eq!(call(&s, "a", Value::Null, 2).1["room"]["id"], id);
        assert_eq!(call(&s, "c", json!({"action":"accept_invite","room":id}), 3).0, 403);
    }

    #[test]
    fn rooms_reconnect_and_delete_on_last_leave() {
        let s = server();
        let create = call(&s, "a", json!({"action":"create","title":"Test"}), 10);
        assert_eq!(create.0, 200);
        let id = create.1["room"]["id"].clone();
        assert_eq!(invite_and_accept(&s, "a", "b", 11)["members"].as_array().unwrap().len(), 2);
        assert_eq!(call(&s, "b", json!({"action":"close"}), 15).0, 403);
        assert!(call(&s, "c", Value::Null, 912).1["room"].is_null());
        let snapshot = call(&s, "a", Value::Null, 913).1;
        assert_eq!(snapshot["room"]["members"][1]["online"], false);
        assert_eq!(call(&s, "b", Value::Null, 914).1["room"]["id"], id);
        assert_eq!(call(&s, "a", json!({"action":"leave"}), 915).0, 200);
        assert_eq!(call(&s, "b", Value::Null, 916).1["room"]["leader"], "b");
        assert_eq!(call(&s, "b", json!({"action":"leave"}), 917).0, 200);
        assert!(s.lock().social.rooms.is_empty());
        let req = Request::new("GET", "/versekit/v1/stock", &[("Authorization", "Bearer b")], &[]);
        assert_eq!(s.handle_at(&req, 918).status, 403);
    }
    #[test]
    fn hobosec_directory_uses_the_authorized_account_registry() {
        let mut s = server();
        let other = call(&s, "a", Value::Null, 5);
        assert!(other.1["directory"].as_array().unwrap().is_empty());
        s.config.public_url = "https://orga.hobosec.space".into();
        let friends = call(&s, "a", Value::Null, 10).1["directory"].clone();
        assert_eq!(friends, json!([{"id":"b","name":"b","online":false},{"id":"c","name":"c","online":false}]));
        assert_eq!(call(&s, "b", Value::Null, 11).1["directory"][0]["online"], true);
        assert_eq!(call(&s, "b", Value::Null, 56).1["directory"][0]["online"], false);
        assert_eq!(call(&s, "a", json!({"action":"friend_request","member":"b"}), 60).0, 403);
        s.config.members.retain(|m| m.id != "c");
        s.config = s.config.clone().with_member("new", "New pilot", "new-account-test-key");
        let friends = call(&s, "b", Value::Null, 61).1["directory"].clone();
        assert_eq!(friends[1], json!({"id":"new","name":"New pilot","online":false}));
        assert_eq!(call(&s, "c", Value::Null, 62).0, 401);
    }

    #[test]
    fn a_personal_invitation_moves_only_the_member_who_accepts_it() {
        let s = server();
        let room = call(&s, "a", json!({"action":"create","title":"Escort"}), 10).1["room"]["id"].clone();
        call(&s, "b", json!({"action":"create","title":"Cargo"}), 11);
        assert_eq!(call(&s, "a", json!({"action":"invite_member","member":"b"}), 12).0, 200);
        let b = call(&s, "b", Value::Null, 13).1;
        assert_ne!(b["room"]["id"], room);
        assert_eq!(b["room"]["leader"], "b");
        assert_eq!(b["invitations"][0]["id"], room);
        assert!(call(&s, "c", Value::Null, 13).1["invitations"].as_array().unwrap().is_empty());
        assert_eq!(call(&s, "c", json!({"action":"accept_invite","room":room}), 14).0, 403);
        let joined = call(&s, "b", json!({"action":"accept_invite","room":room}), 15).1;
        assert_eq!(joined["room"]["members"].as_array().unwrap().len(), 2);
        assert!(joined["invitations"].as_array().unwrap().is_empty());
        assert_eq!(s.lock().social.rooms.len(), 1);
    }

    #[test]
    fn friends_listings_and_crew_are_scoped_to_their_owners() {
        let s = server();
        let post = |user, body| call(&s, user, body, 10);
        let snapshot = |user| post(user, Value::Null).1;
        assert_eq!(post("a", json!({"action":"friend_request","member":"b"})).0, 200);
        assert!(snapshot("c")["friends"].as_array().unwrap().is_empty());
        assert_eq!(post("a", json!({"action":"friend_accept","member":"b"})).0, 403);
        assert_eq!(post("b", json!({"action":"friend_accept","member":"a"})).0, 200);
        assert_eq!(snapshot("a")["friends"][0]["accepted"], true);
        assert_eq!(post("b", json!({"action":"friend_remove","member":"a"})).0, 200);
        assert!(snapshot("a")["friends"].as_array().unwrap().is_empty());
        post("a", json!({"action":"list","text":"Cargo run"}));
        post("b", json!({"action":"unlist"}));
        assert_eq!(snapshot("b")["listings"]["a"], "Cargo run");
        post("a", json!({"action":"create","title":"A"}));
        invite_and_accept(&s, "a", "b", 10);
        post("a", json!({"action":"new_ship","model":"Gladius"}));
        post("b", json!({"action":"new_ship","model":"Gladius"}));
        let room = snapshot("b")["room"].clone();
        assert_eq!(room["ships"].as_object().unwrap().len(), 2);
        assert!(room["members"].as_array().unwrap().iter().all(|member| member.get("squad").is_none()));
        let first = room["members"][0]["ship"].clone();
        assert_eq!(post("b", json!({"action":"board","ship":first,"role":"pilot"})).0, 409);
        assert_eq!(post("b", json!({"action":"board","ship":first,"role":"gunner"})).0, 200);
        assert_eq!(post("b", json!({"action":"place","place":"Port Tressler"})).0, 200);
        assert_eq!(snapshot("a")["room"]["members"][1]["place"], "Port Tressler");
        post("b", json!({"action":"place","place":null}));
        assert!(snapshot("a")["room"]["members"][1]["place"].is_null());
        post("c", json!({"action":"create","title":"C"}));
        assert_eq!(post("a", json!({"action":"squad","member":"b","squad":"other"})).0, 400);
        assert_eq!(snapshot("b")["room"]["ships"].as_object().unwrap().len(), 1);
        assert_eq!(post("b", json!({"action":"list","text":"Crew wanted"})).0, 403);
        assert!(snapshot("c")["listings"]["b"].is_null());
        assert_eq!(post("b", json!({"action":"kick","member":"a"})).0, 403);
        assert_eq!(post("a", json!({"action":"kick","member":"b"})).0, 200);
        assert!(snapshot("b")["room"].is_null());
    }

    #[test]
    fn removing_an_account_transfers_leadership() {
        let s = server();
        let post = |user, body| call(&s, user, body, 10).1;
        post("a", json!({"action":"create","title":"Cargo"}));
        invite_and_accept(&s, "a", "b", 10);
        let mut config = s.config.clone();
        config.members.retain(|member| member.id != "a");
        s.lock().social.reconcile(&config);
        let room = post("b", Value::Null)["room"].clone();
        assert_eq!(room["leader"], "b");
        assert_eq!(room["members"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn archived_calendar_survives_without_advertising_or_starting_groups() {
        let s = server();
        let archive = json!({"old":{"owner":"a","starts":10,"advertise":true,"extra":"preserved"}});
        s.lock().social = serde_json::from_value(json!({"rooms":{},"calendar":archive})).unwrap();
        s.tick_social(20);
        let view = call(&s, "a", Value::Null, 21).1;
        assert!(view.get("calendar").is_none());
        assert!(view["room"].is_null());
        assert_eq!(view["listings"], json!({}));
        assert_eq!(call(&s, "a", json!({"action":"calendar","command":{"kind":"cancel","id":"old"}}), 22).0, 400);
        assert_eq!(call(&s, "a", json!({"action":"create","title":"Manual"}), 23).0, 200);
        assert_eq!(serde_json::to_value(&s.lock().social).unwrap()["calendar"], archive);
    }
}
