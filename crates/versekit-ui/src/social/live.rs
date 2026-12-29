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

use super::{Hub, Instant, OrgError, Receiver, TryRecvError, Value, json, now};
use std::collections::BTreeMap;
use std::time::Duration;
use versekit_core::journal::{Event, Fields, record};

fn fields(m: &Value) -> Fields {
    Fields {
        fps: m["seat"] == "foot",
        health: m["health"].is_u64(),
        place: m["place"].as_str().is_some_and(|s| !s.is_empty()),
    }
}

#[derive(Default)]
struct Trace {
    slots: BTreeMap<String, u16>,
    rows: BTreeMap<u16, (bool, Fields, bool)>,
}

impl Trace {
    fn slot(&mut self, id: &str) -> u16 {
        if let Some(n) = self.slots.get(id) {
            return *n;
        }
        if self.slots.len() >= 256 || id.len() > 256 {
            return 0;
        }
        if self.slots.is_empty() {
            record(Event::NewRoster);
        }
        let n = self.slots.len() as u16 + 1;
        self.slots.insert(id.to_owned(), n);
        n
    }

    fn row(&mut self, id: &str, online: bool, shown: Fields, expected: Fields) {
        let n = self.slot(id);
        let mismatch = shown != expected;
        let row = (online, shown, mismatch);
        if self.rows.insert(n, row) != Some(row) {
            record(Event::Row(n, online, shown, mismatch));
        }
    }
}

#[derive(Default)]
pub(super) struct Live {
    trace: std::cell::RefCell<Trace>,
    grant: Option<String>,
    granted_location: bool,
    armor_v1: bool,
    quantum_v1: bool,
    server_clock: Option<(u64, Instant)>,
    alerts_since: Option<Instant>,
    pending: Option<(Instant, Receiver<Result<Value, OrgError>>)>,
    next: Option<Instant>,
    members: BTreeMap<String, (Instant, Value)>,
    pub(super) failed: bool,
}
impl Live {
    // Measure from receipt so network delay can only shorten the sample's lifetime.
    // Older servers omit server_time and still expect the local Unix timestamp.
    fn sampled(&self, instant: Instant) -> u64 {
        self.server_clock.map_or_else(now, |(time, received)| {
            time.saturating_add(instant.saturating_duration_since(received).as_secs())
        })
    }

    pub(super) fn preferences_changed(&mut self) {
        self.next = None;
    }

    pub(super) fn metrics(&self, id: &str) -> Option<&Value> {
        self.members.get(id).filter(|(end, _)| Instant::now() < *end).map(|(_, m)| m)
    }

    pub(super) fn row(&self, id: &str, online: bool, sample: Option<&Value>, shown: Fields) {
        let expected = sample.map_or(Fields { fps: false, health: false, place: false }, fields);
        self.trace.borrow_mut().row(id, online, shown, expected);
    }

    pub(super) fn receive(&mut self, reply: &Value, sent: Instant, instant: Instant) {
        self.armor_v1 = reply["armor_v1"] == true;
        self.quantum_v1 = reply["quantum_v1"] == true;
        let trace = self.trace.get_mut();
        let absent = reply["absent"].as_object();
        for id in self.members.keys() {
            if reply["members"].get(id).is_none() && absent.is_none_or(|a| !a.contains_key(id)) {
                record(Event::Unknown(trace.slot(id)));
            }
        }
        self.members.clear();
        if let Some(absent) = absent {
            for (id, reason) in absent {
                let n = trace.slot(id);
                record(match reason.as_str() {
                    Some("empty") => Event::Empty(n),
                    Some("expired") => Event::ServerExpired(n),
                    _ => Event::Unknown(n),
                });
            }
        }
        if let Some(members) = reply["members"].as_object() {
            for (id, value) in members {
                let ttl = value["remaining"].as_u64().unwrap_or(0).min(8);
                let end = sent + Duration::from_secs(ttl);
                let n = trace.slot(id);
                if instant < end {
                    record(Event::Received(n, fields(&value["metrics"]), ttl as u8));
                    self.members.insert(id.clone(), (end, value["metrics"].clone()));
                } else {
                    record(Event::Late(n));
                }
            }
        }
    }

    pub(super) fn tick(
        &mut self,
        ctx: &egui::Context,
        hub: &Hub,
        account: &(String, u64),
        seat: (&str, &str),
        permission: Option<(bool, bool)>,
        board: &mut crate::telemetry_board::TelemetryBoard,
    ) {
        let instant = Instant::now();
        self.members.retain(|id, (end, _)| {
            if instant < *end {
                return true;
            }
            record(Event::ReceiverExpired(self.trace.get_mut().slot(id)));
            false
        });
        if let Some((sent, pending)) = &self.pending {
            match pending.try_recv() {
                Ok(Ok(reply)) => {
                    self.failed = false;
                    self.server_clock = reply["server_time"].as_u64().map(|time| (time, instant));
                    if let Some(grant) = reply["grant"].as_str() {
                        self.grant = Some(grant.to_owned());
                        self.alerts_since = Some(*sent);
                        self.granted_location = reply["location"].as_bool().unwrap_or(false);
                        self.next = None;
                    }
                    self.receive(&reply, *sent, instant);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    record(Event::RequestError);
                    *self = Self { failed: true, next: Some(instant + Duration::from_secs(3)), ..Self::default() };
                    ctx.request_repaint_after(Duration::from_secs(3));
                    return;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                    return;
                }
            }
            self.pending = None;
        }
        if let Some(next) = self.next
            && instant < next
        {
            ctx.request_repaint_after(next - instant);
            return;
        }
        let mut body = match (permission, self.grant.as_ref()) {
            (Some((location, armor)), Some(grant)) if self.granted_location == location => {
                let sampled = self.sampled(instant);
                let since = self.alerts_since.get_or_insert(instant);
                let metrics = board.party_metrics(ctx, location, armor && self.armor_v1, self.quantum_v1, since);
                record(Event::Sender((!metrics.is_null()).then(|| fields(&metrics))));
                json!({"op":"publish","grant":grant,"sampled":sampled,"metrics":metrics})
            }
            (Some((location, _)), _) => json!({"op":"enable","location":location}),
            (None, Some(_)) => json!({"op":"stop","grant":self.grant.take()}),
            (None, None) => json!({"op":"view"}),
        };
        body["room"] = json!(seat.0);
        body["membership"] = json!(seat.1);
        self.pending = Some((instant, hub.live_request(body, account.clone())));
        // Leave room for other calls under the shared 120 requests/minute default.
        self.next = Some(instant + Duration::from_millis(750));
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry_board::TelemetryBoard;

    #[test]
    fn party_quantum_requires_current_server_support() {
        let mut live = Live::default();
        let now = Instant::now();
        assert!(!live.quantum_v1);
        live.receive(&json!({"quantum_v1":true}), now, now);
        assert!(live.quantum_v1);
        live.receive(&json!({"armor_v1":true}), now, now);
        assert!(!live.quantum_v1);
    }

    #[test]
    fn party_armor_requires_current_server_support() {
        let mut live = Live::default();
        let now = Instant::now();
        assert!(!live.armor_v1);
        live.receive(&json!({"armor_v1":true}), now, now);
        assert!(live.armor_v1);
        live.receive(&json!({"members":{}}), now, now);
        assert!(!live.armor_v1);
    }

    #[test]
    fn party_row_uses_the_sample_selected_before_expiry() {
        let mut live = Live::default();
        let m = json!({"seat":"foot","health":84,"place":"private"});
        live.members.insert("a".into(), (Instant::now(), m.clone()));
        assert!(live.metrics("a").is_none());
        live.row("a", true, Some(&m), fields(&m));
        assert_eq!(live.trace.borrow().rows[&1], (true, fields(&m), false));
    }

    #[test]
    fn party_journal_never_exports_wire_values() {
        let now = Instant::now();
        let reply = json!({"grant":"secret-token", "members":{"private-id":{
            "remaining":2,"metrics":{"seat":"foot","health":83,"place":"PrivateLocation",
            "character":"PlayerName","chat":"secret-message","path":"C:/fixtures/private-user"}}}});
        let mut live = Live::default();
        live.receive(&reply, now, now);
        let shown = Fields { fps: true, health: true, place: true };
        live.row("private-id", true, live.metrics("private-id"), shown);
        live.row("private-id", true, live.metrics("private-id"), Fields { fps: false, ..shown });
        live.receive(&reply, now, now + Duration::from_secs(2));
        assert!(live.members.is_empty());
        let report = versekit_core::journal::preview(1, "r13");
        assert!(report.contains("FHL ttl=2s") && report.contains("receiver.expired_in_transit"));
        assert!(report.contains("ui.error #1 online=1 -HL"));
        for forbidden in
            ["private-id", "secret-token", "PlayerName", "PrivateLocation", "secret-message", "private-user"]
        {
            assert!(!report.contains(forbidden));
        }
    }

    #[test]
    fn party_sample_survives_the_next_poll_despite_sender_clock_skew() {
        let received = Instant::now();
        let live = Live { server_clock: Some((100, received)), ..Live::default() };
        let sent = received + Duration::from_millis(2800);
        // Server time 103, sender clock 97. The old timestamp left only 2 s until expiry.
        let sampled = live.sampled(sent);
        assert_eq!(sampled, 102);
        assert!(sampled + 8 > 103 + 3);
    }

    #[test]
    fn sample_readers_never_supply_group_metrics_even_when_location_is_requested() {
        let ctx = egui::Context::default();
        for mut board in [TelemetryBoard::sample(), TelemetryBoard::sample_waiting()] {
            assert!(board.party_metrics(&ctx, true, true, true, &mut Instant::now()).is_null());
        }
        assert_eq!(crate::social::Operations::default().permission(true), Some((true, false)));
    }
}
