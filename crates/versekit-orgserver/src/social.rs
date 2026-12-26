// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

//! Authenticated party membership is independent of warehouse permissions.
use super::{
    Caller, Server, State, hash,
    http::{Request, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod calendar;
pub(super) mod live;

const INVITE_SECONDS: u64 = 900;
const ONLINE_SECONDS: u64 = 45;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub(super) struct Social {
    rooms: BTreeMap<String, Room>,
    #[serde(skip)]
    contacts: BTreeMap<String, u64>,
    #[serde(default)]
    calendar: BTreeMap<String, calendar::Operation>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Seat {
    #[serde(skip)]
    live: live::Channel,
    joined: u64,
    updated: u64,
    #[serde(skip)]
    contact: Option<u64>,
    squad: String,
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
    Calendar {
        command: calendar::Action,
    },
    Create {
        title: String,
    },
    Join {
        code: String,
    },
    Invite,
    InviteMember {
        member: String,
    },
    AcceptInvite {
        room: String,
    },
    DeclineInvite {
        room: String,
    },
    JoinListing {
        member: String,
        room: String,
    },
    InvitePolicy {
        everyone: bool,
    },
    Leave,
    Close,
    Kick {
        member: String,
    },
    Squad {
        member: String,
        squad: String,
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
                        "role":seat.role,"squad":seat.squad,"ship":seat.ship,"place":seat.place,
                    })
                })
                .collect();
            Some(json!({"id":id, "membership":membership, "title":room.title, "leader":room.leader, "members":seats,
                "invite_revision":room.invite.as_ref().map(|_|room.invite_revision),"open_invites":room.open_invites,"ships":room.ships}))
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
                self.rooms
                    .get(&opening.room)
                    .is_some_and(|r| r.members.contains_key(*owner) && (&r.leader == *owner || r.open_invites))
            })
            .collect();
        let invitations: Vec<_> = self
            .rooms
            .iter()
            .filter(|(_, r)| r.invited.get(user).is_some_and(|end| now < *end))
            .map(|(id, r)| json!({"id":id,"title":r.title}))
            .collect();
        let sent: Vec<_> = self
            .room_id(user)
            .and_then(|id| self.rooms.get(&id))
            .into_iter()
            .filter(|r| r.leader == user || r.open_invites)
            .flat_map(|r| r.invited.iter().filter(|(_, end)| now < **end).map(|(id, _)| id))
            .collect();
        json!({"me":user, "room":room, "directory":directory,"invitations":invitations,"sent":sent,"openings":openings,"friends":friends,"listings":self.listings,"calendar":calendar::view(self,user,now)})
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
                r.leader = r.members.iter().min_by_key(|(_, seat)| seat.joined).unwrap().0.clone();
                r.invited.clear();
                r.invite = None;
            }
        }
        let r = self.rooms.get_mut(&target).ok_or_else(denied)?;
        r.invited.remove(user);
        r.members.insert(user.into(), Seat::new(now));
        Ok(())
    }

    fn change(&mut self, server: &Server, user: &str, command: Command, now: u64) -> Result<Value, Response> {
        let room_id = self.room_id(user);
        match command {
            Command::Calendar { command } => return calendar::change(self, server, user, command, now),
            Command::AcceptInvite { room } | Command::DeclineInvite { room } if !self.rooms.contains_key(&room) => {
                return Err(denied());
            }
            Command::DeclineInvite { room } => {
                self.rooms.get_mut(&room).ok_or_else(denied)?.invited.remove(user);
            }
            Command::AcceptInvite { room } => {
                if !self.rooms.get(&room).and_then(|r| r.invited.get(user)).is_some_and(|end| now < *end) {
                    return Err(denied());
                }
                self.move_to(user, room, now)?;
            }
            Command::JoinListing { member, room: id } => {
                if !self.listings.contains_key(&member) {
                    return Err(denied());
                }
                let opening = self.openings.get(&member).ok_or_else(denied)?;
                if opening.room != id {
                    return Err(conflict());
                }
                if self.room_id(&member).as_ref() != Some(&id) {
                    return Err(denied());
                }
                let room = &self.rooms[&id];
                if room.leader != member && !room.open_invites {
                    return Err(denied());
                }
                self.move_to(user, id, now)?;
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
                    if room.leader != user && !room.open_invites {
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
            Command::Create { title } => {
                if !label(&title) {
                    return Err(invalid());
                }
                if room_id.is_some() {
                    return Err(conflict());
                }
                self.rooms.insert(
                    server.random_hex(16),
                    Room {
                        title,
                        leader: user.into(),
                        open_invites: false,
                        invited: BTreeMap::new(),
                        members: BTreeMap::from([(user.into(), Seat::new(now))]),
                        ships: BTreeMap::new(),
                        invite: None,
                        invite_revision: 0,
                    },
                );
            }
            Command::Join { code } => {
                let digest = hash(&code);
                let (id, room) = self
                    .rooms
                    .iter_mut()
                    .find(|(_, room)| room.invite.as_ref().is_some_and(|(key, end)| key == &digest && now < *end))
                    .ok_or_else(denied)?;
                if room_id.as_ref().is_some_and(|current| current != id) {
                    return Err(conflict());
                }
                room.members.entry(user.into()).or_insert_with(|| Seat::new(now));
            }
            other => {
                let id = room_id.ok_or_else(denied)?;
                let room = self.rooms.get_mut(&id).ok_or_else(denied)?;
                let leader = room.leader == user;
                match other {
                    Command::InviteMember { member } if leader || room.open_invites => {
                        if server.config.member(&member).is_none() || room.members.contains_key(&member) {
                            return Err(invalid());
                        }
                        room.invited.insert(member, now + INVITE_SECONDS);
                    }
                    Command::Invite if leader || room.open_invites => {
                        let code = server.random_hex(16);
                        let expires = now + INVITE_SECONDS;
                        room.invite_revision = room.invite_revision.wrapping_add(1);
                        room.invite = Some((hash(&code), expires));
                        return Ok(json!({"code":code,"expires":expires}));
                    }
                    Command::InvitePolicy { everyone } if leader => {
                        room.open_invites = everyone;
                        if !everyone {
                            self.openings.retain(|member, opening| {
                                let remove = opening.room == id && member != user;
                                if remove {
                                    self.listings.remove(member);
                                }
                                !remove
                            });
                        }
                        room.invite = None;
                        room.invited.clear();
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
                            room.leader = room.members.iter().min_by_key(|(_, s)| s.joined).unwrap().0.clone();
                            room.invite = None;
                            room.invited.clear();
                        }
                    }
                    Command::Kick { member } if leader && member != user => {
                        room.members.remove(&member).ok_or_else(denied)?;
                        self.openings.remove(&member);
                        self.listings.remove(&member);
                        room.invite = None;
                        room.invited.clear();
                    }
                    Command::Squad { member, squad } if leader => {
                        if !squad.is_empty() && !label(&squad) {
                            return Err(invalid());
                        }
                        let seat = room.members.get_mut(&member).ok_or_else(denied)?;
                        seat.squad = squad;
                        seat.updated = now;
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
        Ok(Value::Null)
    }

    pub(super) fn reconcile(&mut self, config: &super::Config) {
        let active = |id: &str| config.member(id).is_some();
        self.rooms.retain(|_, room| {
            room.members.retain(|id, _| active(id));
            room.invited.retain(|id, _| active(id));
            if !room.members.contains_key(&room.leader) {
                let Some((id, _)) = room.members.iter().min_by_key(|(_, seat)| seat.joined) else {
                    return false;
                };
                room.leader = id.clone();
                room.invite = None;
                room.invited.clear();
            }
            room.ships.retain(|ship, _| room.members.values().any(|s| s.ship.as_ref() == Some(ship)));
            true
        });
        self.openings.retain(|id, ad| {
            let valid = self
                .rooms
                .get(&ad.room)
                .is_some_and(|r| r.members.contains_key(id) && (r.leader == *id || r.open_invites));
            if !valid {
                self.listings.remove(id);
            }
            valid
        });
        self.listings.retain(|id, _| active(id));
        self.friends.retain(|f| active(&f.from) && active(&f.to));
        calendar::reconcile(self, config);
    }
}

pub(super) fn tick(server: &Server, state: &mut State, now: u64) {
    live::expire(&mut state.social, now);
    if state.social.calendar.values().any(|op| op.due(now)) {
        let previous = state.social.clone();
        if calendar::advance(&mut state.social, server, now) && server.try_save(state).is_err() {
            state.social = previous;
        }
    }
}

pub(super) fn handle(server: &Server, state: &mut State, caller: &Caller, request: &Request, now: u64) -> Response {
    tick(server, state, now);
    let extra = if request.method == "POST" {
        let Ok(mut body) = serde_json::from_slice::<Value>(&request.body) else { return invalid() };
        let Some(expected_room) = body.as_object_mut().and_then(|v| v.remove("expected_room")) else {
            return invalid();
        };
        if expected_room != json!(state.social.room_id(&caller.member)) {
            return conflict();
        }
        let Ok(cmd) = serde_json::from_value(body) else { return invalid() };
        let previous = state.social.clone();
        match state.social.change(server, &caller.member, cmd, now) {
            Ok(value) => {
                if server.try_save(state).is_err() {
                    state.social = previous;
                    return Response::problem(503, "SAVE_FAILED", "could not save change");
                }
                value
            }
            Err(response) => return response,
        }
    } else {
        Value::Null
    };
    let mut view = state.social.view(server, &caller.member, now);
    if !extra.is_null() {
        view["invite"] = extra
    }
    Response::json(200, &view)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Grant};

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
        let code = call(&s, "a", json!({"action":"invite"}), 11).1["invite"]["code"].clone();
        let b = call(&s, "b", json!({"action":"join","code":code}), 12).1["room"]["membership"].clone();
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
        let grant = live("a", &a, enable.clone(), 13).1["grant"].clone();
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
        assert_eq!(got["members"]["a"]["metrics"]["shields"], 82);
        assert!(got["members"]["a"]["metrics"]["place"].is_null());
        // Exercise an unrelated normal save while a current snapshot exists.
        assert_eq!(call(&s, "a", json!({"action":"invite_policy","everyone":true}), 15).0, 200);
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
        let new_code = call(&s, "a", json!({"action":"invite"}), 29).1["invite"]["code"].clone();
        let new_b = call(&s, "b", json!({"action":"join","code":new_code}), 30).1["room"]["membership"].clone();
        assert_ne!(b, new_b);
        assert_eq!(live("b", &b, enable, 30).0, 409);
        assert_eq!(live("b", &new_b, publish(&b_grant, 30), 30).0, 409);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn joining_a_listing_uses_the_room_the_player_saw() {
        let s = server();
        let post = |user, body| call(&s, user, body, 10);
        let create = |user, title| post(user, json!({"action":"create","title":title})).1["room"]["id"].clone();
        let original = create("b", "Cargo");
        let first = create("a", "Escort");
        let list = json!({"action":"list","text":"Crew wanted"});
        assert_eq!(post("a", list.clone()).1["openings"]["a"]["room"], first);
        assert_eq!(post("a", json!({"action":"close"})).0, 200);
        let second = create("a", "Mining");
        assert_ne!(first, second);
        assert_eq!(post("a", list).1["openings"]["a"]["room"], second);
        let join = |room| post("b", json!({"action":"join_listing","member":"a","room":room}));
        assert_eq!(join(first).0, 409);
        assert_eq!(post("b", Value::Null).1["room"]["id"], original);
        assert_eq!(join(second.clone()).1["room"]["id"], second);
    }

    #[test]
    fn rooms_reconnect_and_delete_on_last_leave() {
        let s = server();
        let create = call(&s, "a", json!({"action":"create","title":"Test"}), 10);
        assert_eq!(create.0, 200);
        let id = create.1["room"]["id"].clone();
        let invite = call(&s, "a", json!({"action":"invite"}), 11).1["invite"]["code"].clone();
        assert_eq!(call(&s, "b", json!({"action":"join","code":"wrong"}), 12).0, 403);
        let join = json!({"action":"join","code":invite});
        assert_eq!(call(&s, "b", join.clone(), 13).1["room"]["members"].as_array().unwrap().len(), 2);
        assert_eq!(call(&s, "b", join.clone(), 14).1["room"]["members"].as_array().unwrap().len(), 2);
        assert_eq!(call(&s, "b", json!({"action":"close"}), 15).0, 403);
        assert_eq!(call(&s, "b", json!({"action":"invite"}), 16).0, 403);
        assert_eq!(call(&s, "c", join, 911).0, 403);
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
        assert_eq!(b["room"]["title"], "Cargo");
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
        let code = post("a", json!({"action":"invite"})).1["invite"]["code"].clone();
        post("b", json!({"action":"join","code":code}));
        post("a", json!({"action":"new_ship","model":"Gladius"}));
        post("b", json!({"action":"new_ship","model":"Gladius"}));
        let room = snapshot("b")["room"].clone();
        assert_eq!(room["ships"].as_object().unwrap().len(), 2);
        let first = room["members"][0]["ship"].clone();
        assert_eq!(post("b", json!({"action":"board","ship":first,"role":"pilot"})).0, 409);
        assert_eq!(post("b", json!({"action":"board","ship":first,"role":"gunner"})).0, 200);
        assert_eq!(post("b", json!({"action":"place","place":"Port Tressler"})).0, 200);
        assert_eq!(snapshot("a")["room"]["members"][1]["place"], "Port Tressler");
        post("b", json!({"action":"place","place":null}));
        assert!(snapshot("a")["room"]["members"][1]["place"].is_null());
        post("c", json!({"action":"create","title":"C"}));
        assert_eq!(post("c", json!({"action":"squad","member":"b","squad":"other"})).0, 403);
        assert_eq!(snapshot("b")["room"]["ships"].as_object().unwrap().len(), 1);
        post("a", json!({"action":"invite_policy","everyone":true}));
        post("b", json!({"action":"list","text":"Crew wanted"}));
        post("a", json!({"action":"invite_policy","everyone":false}));
        assert!(snapshot("c")["listings"]["b"].is_null());
        post("a", json!({"action":"invite_policy","everyone":true}));
        assert_eq!(post("b", json!({"action":"invite"})).0, 200);
        assert_eq!(post("b", json!({"action":"kick","member":"a"})).0, 403);
        assert_eq!(post("a", json!({"action":"kick","member":"b"})).0, 200);
        assert!(snapshot("b")["room"].is_null());
    }

    #[test]
    fn removing_an_account_transfers_leadership_and_releases_its_calendar_seat() {
        let s = server();
        let post = |user, body| call(&s, user, body, 10).1;
        post("a", json!({"action":"create","title":"Cargo"}));
        let code = post("a", json!({"action":"invite"}))["invite"]["code"].clone();
        post("b", json!({"action":"join","code":code}));
        let plan = post(
            "c",
            json!({"action":"calendar","command":{"kind":"plan","title":"Patrol","starts":15,"roles":{"pilot":1},"advertise":true}}),
        );
        let id = &plan["calendar"][0]["id"];
        for (user, reply) in [("a", "going"), ("c", "reserve")] {
            post(user, json!({"action":"calendar","command":{"kind":"respond","id":id,"role":"pilot","reply":reply}}));
        }
        let mut config = s.config.clone();
        config.members.retain(|member| member.id != "a");
        s.lock().social.reconcile(&config);
        let room = post("b", Value::Null)["room"].clone();
        assert_eq!(room["leader"], "b");
        assert_eq!(room["members"].as_array().unwrap().len(), 1);
        assert_eq!(post("c", Value::Null)["calendar"][0]["mine"]["reply"], "going");
        s.tick_social(20);
        assert_eq!(call(&s, "c", Value::Null, 21).1["room"]["leader"], "c");
    }

    #[test]
    fn completed_entries_leave_capacity_and_overdue_groups_start_in_time_order() {
        let s = server();
        let plan = |start| json!({"action":"calendar","command":{"kind":"plan","title":"Training","starts":start,"roles":{"pilot":1},"advertise":true}});
        for index in 0..64 {
            let at = 2 * index + 10;
            assert_eq!(call(&s, "a", plan(at + 1), at).0, 200);
            s.tick_social(at + 1);
        }
        for (id, starts) in [("z-early", 1000), ("a-late", 1100)] {
            let response = call(&s, "a", plan(starts), 200);
            assert_eq!(response.0, 200);
            let old =
                response.1["calendar"].as_array().unwrap().iter().find(|op| op["starts"] == starts).unwrap()["id"]
                    .as_str()
                    .unwrap();
            let mut state = s.lock();
            let op = state.social.calendar.remove(old).unwrap();
            state.social.calendar.insert(id.into(), op);
            drop(state);
            assert_eq!(
                call(
                    &s,
                    "c",
                    json!({"action":"calendar","command":{"kind":"respond","id":id,"role":"pilot","reply":"going"}}),
                    201
                )
                .0,
                200
            );
        }
        s.tick_social(2000);
        let history = call(&s, "a", Value::Null, 2001).1;
        let earlier = history["calendar"].as_array().unwrap().iter().find(|op| op["id"] == "z-early").unwrap();
        assert_eq!(earlier["roster"][0]["user"], "c");
        let state = s.lock();
        assert!(serde_json::to_value(&state.social.calendar["z-early"]).unwrap()["group"].is_string());
        assert!(serde_json::to_value(&state.social.calendar["a-late"]).unwrap()["group"].is_null());
    }

    #[test]
    fn calendar_last_seat_reserve_and_repeated_start() {
        let s = server();
        let plan = call(
            &s,
            "a",
            json!({"action":"calendar","command":{"kind":"plan","title":"Launch","starts":100,"roles":{"pilot":1},"advertise":true}}),
            1,
        );
        assert_eq!(plan.0, 200);
        let id = plan.1["calendar"][0]["id"].clone();
        let respond = |reply: &str| json!({"action":"calendar","command":{"kind":"respond","id":id,"role":"pilot","reply":reply}});
        let (one, two) = std::thread::scope(|scope| {
            let first = scope.spawn(|| call(&s, "a", respond("going"), 2).0);
            let second = scope.spawn(|| call(&s, "b", respond("going"), 2).0);
            (first.join().unwrap(), second.join().unwrap())
        });
        let (winner, reserve) = match (one, two) {
            (200, 409) => ("a", "b"),
            (409, 200) => ("b", "a"),
            outcome => panic!("unexpected {outcome:?}"),
        };
        assert_eq!(call(&s, reserve, respond("reserve"), 4).0, 200);
        assert_eq!(call(&s, winner, respond("no"), 5).0, 200);
        let step = call(&s, reserve, Value::Null, 6).1;
        assert_eq!(step["calendar"][0]["mine"]["promoted"], true);
        assert_eq!(step["calendar"][0]["reminder"], true);
        assert_eq!(step["calendar"][0]["in_lfg"], false);
        let move_time = json!({"action":"calendar","command":{"kind":"reschedule","id":id,"starts":120}});
        assert_eq!(call(&s, "b", move_time.clone(), 7).0, 403);
        assert_eq!(call(&s, "a", move_time, 8).0, 200);
        s.tick_social(101);
        assert!(s.lock().social.rooms.is_empty());
        s.tick_social(120);
        s.tick_social(122);
        assert_eq!(s.lock().social.rooms.len(), 1);
        let started = call(&s, reserve, Value::Null, 123).1;
        assert_eq!(started["room"]["members"][0]["id"], reserve);
        assert_eq!(started["room"]["members"][0]["role"], "pilot");
        assert_eq!(started["calendar"][0]["mine"]["promoted"], false);
        assert!(call(&s, winner, Value::Null, 123).1["room"].is_null());
    }
}
