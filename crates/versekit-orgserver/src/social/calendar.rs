// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

//! One calendar entry owns its roster, ordered reserve and optional party.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Operation {
    owner: String,
    title: String,
    starts: u64,
    roles: BTreeMap<String, u8>,
    advertise: bool,
    roster: Vec<Entry>,
    started: bool,
    group: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reply {
    Going,
    Maybe,
    No,
    Reserve,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    user: String,
    role: String,
    reply: Reply,
    promoted: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Plan { title: String, starts: u64, roles: BTreeMap<String, u8>, advertise: bool },
    Reschedule { id: String, starts: u64 },
    Cancel { id: String },
    Withdraw { id: String },
    Respond { id: String, role: String, reply: Reply },
}

impl Operation {
    pub(super) fn due(&self, now: u64) -> bool {
        !self.started && self.starts <= now
    }

    fn free(&self, role: &str) -> usize {
        (self.roles.get(role).copied().unwrap_or_default() as usize)
            .saturating_sub(self.roster.iter().filter(|e| e.role == role && e.reply == Reply::Going).count())
    }

    fn promote(&mut self, role: &str) {
        if self.free(role) > 0
            && let Some(next) = self.roster.iter_mut().find(|e| e.role == role && e.reply == Reply::Reserve)
        {
            next.reply = Reply::Going;
            next.promoted = true;
        }
    }

    fn respond(&mut self, user: &str, role: String, reply: Reply) -> Result<(), Response> {
        if self.started || !self.roles.contains_key(&role) {
            return Err(conflict());
        }
        let old = self.roster.iter().position(|e| e.user == user);
        if old.is_some_and(|i| self.roster[i].role == role && self.roster[i].reply == reply) {
            return Ok(());
        }
        let free = self.free(&role)
            + usize::from(old.is_some_and(|i| self.roster[i].role == role && self.roster[i].reply == Reply::Going));
        if reply == Reply::Going && free == 0 {
            return Err(Response::problem(409, "ROLE_FULL", "reserve available"));
        }
        if reply == Reply::Reserve && free > 0 {
            return Err(conflict());
        }
        let previous = old.map(|i| self.roster.remove(i));
        self.roster.push(Entry { user: user.into(), role, reply, promoted: false });
        if let Some(e) = previous {
            self.promote(&e.role)
        }
        Ok(())
    }
}

pub(super) fn change(
    social: &mut Social,
    server: &Server,
    user: &str,
    action: Action,
    now: u64,
) -> Result<Value, Response> {
    match action {
        Action::Plan { title, starts, roles, advertise } => {
            if !label(&title)
                || starts <= now
                || roles.is_empty()
                || roles.len() > 16
                || roles.iter().any(|(r, n)| !label(r) || *n == 0 || *n > 64)
            {
                return Err(invalid());
            }
            if social.calendar.values().filter(|op| op.owner == user && !op.started).count() >= 64 {
                return Err(conflict());
            }
            let id = server.random_hex(16);
            social.calendar.insert(
                id,
                Operation {
                    owner: user.into(),
                    title,
                    starts,
                    roles,
                    advertise,
                    roster: vec![],
                    started: false,
                    group: None,
                },
            );
        }
        Action::Cancel { id } => {
            if !social.calendar.get(&id).is_some_and(|op| op.owner == user) {
                return Err(denied());
            }
            social.calendar.remove(&id);
        }
        Action::Reschedule { id, starts } => {
            let op = social.calendar.get_mut(&id).filter(|op| op.owner == user).ok_or_else(denied)?;
            if starts <= now || op.started {
                return Err(conflict());
            }
            op.starts = starts;
        }
        Action::Withdraw { id } => {
            let op = social.calendar.get_mut(&id).filter(|op| !op.started).ok_or_else(denied)?;
            if let Some(i) = op.roster.iter().position(|e| e.user == user) {
                let role = op.roster.remove(i).role;
                op.promote(&role);
            }
        }
        Action::Respond { id, role, reply } => {
            let op = social.calendar.get_mut(&id).ok_or_else(denied)?;
            op.respond(user, role, reply)?;
        }
    }
    Ok(Value::Null)
}

pub(super) fn view(social: &Social, user: &str, now: u64) -> Vec<Value> {
    social.calendar.iter().map(|(id,op)|{
        let openings:BTreeMap<_,_>=op.roles.keys().map(|r|(r,op.free(r))).filter(|(_,n)|*n>0).collect();
        let mine=op.roster.iter().find(|e|e.user==user);
        let queue_position=mine.filter(|me|me.reply==Reply::Reserve).and_then(|me|
            op.roster.iter().filter(|e|e.role==me.role && e.reply==Reply::Reserve).position(|e|e.user==user).map(|p|p+1));
        let roster=if op.owner==user {json!(op.roster)} else {Value::Null};
        let reminder=mine.is_some_and(|e|matches!(e.reply,Reply::Going|Reply::Maybe)) && now<op.starts && op.starts-now<=900;
        json!({"id":id,"owner":op.owner,"title":op.title,"starts":op.starts,"roles":op.roles,"openings":openings,
            "in_lfg":op.advertise && !op.started && !openings.is_empty(),"mine":mine,"queue_position":queue_position,"roster":roster,"reminder":reminder,"started":op.started})
    }).collect()
}

pub(super) fn reconcile(social: &mut Social, config: &super::super::Config) {
    social.calendar.retain(|_, op| {
        if config.member(&op.owner).is_none() {
            return false;
        }
        op.roster.retain(|entry| config.member(&entry.user).is_some());
        if !op.started {
            let roles: Vec<_> = op.roles.keys().cloned().collect();
            for role in roles {
                while op.free(&role) > 0 && op.roster.iter().any(|e| e.role == role && e.reply == Reply::Reserve) {
                    op.promote(&role);
                }
            }
        }
        true
    });
}

pub(super) fn advance(social: &mut Social, server: &Server, now: u64) -> bool {
    let mut due: Vec<_> = social
        .calendar
        .iter()
        .filter(|(_, op)| !op.started && op.starts <= now)
        .map(|(id, op)| (op.starts, id.clone()))
        .collect();
    due.sort();
    let changed = !due.is_empty();
    for (_, id) in due {
        let op = &social.calendar[&id];
        let members: BTreeMap<String, Seat> = op
            .roster
            .iter()
            .filter(|e| e.reply == Reply::Going && social.room_id(&e.user).is_none())
            .map(|e| (e.user.clone(), Seat { role: e.role.clone(), joined: now, updated: now, ..Seat::default() }))
            .collect();
        let leader = members.get_key_value(&op.owner).or_else(|| members.first_key_value()).map(|(id, _)| id.clone());
        let op = social.calendar.get_mut(&id).unwrap();
        op.started = true;
        for entry in &mut op.roster {
            entry.promoted = false;
        }
        if let Some(leader) = leader {
            let group = server.random_hex(16);
            social.rooms.insert(
                group.clone(),
                Room {
                    title: op.title.clone(),
                    leader,
                    open_invites: false,
                    invited: BTreeMap::new(),
                    members,
                    ships: BTreeMap::new(),
                    invite: None,
                    invite_revision: 0,
                },
            );
            op.group = Some(group);
        }
    }
    changed
}
