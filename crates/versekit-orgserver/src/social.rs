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

const INVITE_SECONDS: u64 = 900;
const ONLINE_SECONDS: u64 = 45;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub(super) struct Social {
    rooms: BTreeMap<String, Room>,
    #[serde(default)]
    calendar: BTreeMap<String, calendar::Operation>,
    #[serde(default)]
    friends: Vec<Friendship>,
    #[serde(default)]
    listings: BTreeMap<String, String>,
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
    members: BTreeMap<String, Seat>,
    ships: BTreeMap<String, String>,
    invite: Option<(String, u64)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Seat {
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
    Calendar { command: calendar::Action },
    Create { title: String },
    Join { code: String },
    Invite,
    InvitePolicy { everyone: bool },
    Leave,
    Close,
    Kick { member: String },
    Squad { member: String, squad: String },
    NewShip { model: String },
    Board { ship: Option<String>, role: String },
    Place { place: Option<String> },
    FriendRequest { member: String },
    FriendAccept { member: String },
    FriendRemove { member: String },
    List { text: String },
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
        let room = self.room_id(user).and_then(|id| {
            let room = self.rooms.get_mut(&id)?;
            room.members.get_mut(user)?.contact = Some(now);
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
            Some(json!({"id":id, "title":room.title, "leader":room.leader, "members":seats,
                "open_invites":room.open_invites,"ships":room.ships}))
        });
        let friends: Vec<_> = self.friends.iter().filter(|f| f.from == user || f.to == user).collect();
        json!({"me":user, "room":room, "friends":friends,"listings":self.listings,"calendar":calendar::view(self,user,now)})
    }

    fn change(&mut self, server: &Server, user: &str, command: Command, now: u64) -> Result<Value, Response> {
        let room_id = self.room_id(user);
        match command {
            Command::Calendar { command } => return calendar::change(self, server, user, command, now),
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
            Command::List { text } => {
                if !label(&text) {
                    return Err(invalid());
                }
                self.listings.insert(user.into(), text);
            }
            Command::Unlist => {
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
                        members: BTreeMap::from([(user.into(), Seat::new(now))]),
                        ships: BTreeMap::new(),
                        invite: None,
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
                    Command::Invite if leader || room.open_invites => {
                        let code = server.random_hex(16);
                        let expires = now + INVITE_SECONDS;
                        room.invite = Some((hash(&code), expires));
                        return Ok(json!({"code":code,"expires":expires}));
                    }
                    Command::InvitePolicy { everyone } if leader => {
                        room.open_invites = everyone;
                        room.invite = None;
                    }
                    Command::Close if leader => {
                        self.rooms.remove(&id);
                    }
                    Command::Leave => {
                        room.members.remove(user);
                        if room.members.is_empty() {
                            self.rooms.remove(&id);
                        } else if leader {
                            room.leader = room.members.iter().min_by_key(|(_, s)| s.joined).unwrap().0.clone();
                            room.invite = None;
                        }
                    }
                    Command::Kick { member } if leader && member != user => {
                        room.members.remove(&member).ok_or_else(denied)?;
                        room.invite = None;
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
        Ok(Value::Null)
    }
}

pub(super) fn tick(server: &Server, state: &mut State, now: u64) {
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
        let Ok(cmd) = serde_json::from_slice(&request.body) else { return invalid() };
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
    fn call(s: &Server, user: &str, cmd: Value, now: u64) -> (u16, Value) {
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
        post("a", json!({"action":"invite_policy","everyone":true}));
        assert_eq!(post("b", json!({"action":"invite"})).0, 200);
        assert_eq!(post("b", json!({"action":"kick","member":"a"})).0, 403);
        assert_eq!(post("a", json!({"action":"kick","member":"b"})).0, 200);
        assert!(snapshot("b")["room"].is_null());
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
        assert_eq!(call(&s, reserve, Value::Null, 123).1["room"]["members"][0]["id"], reserve);
        assert!(call(&s, winner, Value::Null, 123).1["room"].is_null());
    }
}
