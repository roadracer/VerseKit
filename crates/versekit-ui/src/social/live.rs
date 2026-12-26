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

#[derive(Default)]
pub(super) struct Live {
    grant: Option<String>,
    granted_location: bool,
    alerts_since: Option<Instant>,
    pending: Option<(Instant, Receiver<Result<Value, OrgError>>)>,
    next: Option<Instant>,
    members: BTreeMap<String, (Instant, Value)>,
    pub(super) failed: bool,
}
impl Live {
    pub(super) fn preferences_changed(&mut self) {
        self.next = None;
    }

    pub(super) fn metrics(&self, id: &str) -> Option<&Value> {
        self.members.get(id).filter(|(end, _)| Instant::now() < *end).map(|(_, m)| m)
    }

    pub(super) fn tick(
        &mut self,
        ctx: &egui::Context,
        hub: &Hub,
        account: &(String, u64),
        seat: (&str, &str),
        permission: Option<bool>,
        board: &mut crate::telemetry_board::TelemetryBoard,
    ) {
        let instant = Instant::now();
        self.members.retain(|_, (end, _)| instant < *end);
        if let Some((sent, pending)) = &self.pending {
            match pending.try_recv() {
                Ok(Ok(reply)) => {
                    self.failed = false;
                    if let Some(grant) = reply["grant"].as_str() {
                        self.grant = Some(grant.to_owned());
                        self.alerts_since = Some(*sent);
                        self.granted_location = reply["location"].as_bool().unwrap_or(false);
                        self.next = None;
                    }
                    self.members.clear();
                    if let Some(members) = reply["members"].as_object() {
                        for (id, value) in members {
                            let end = *sent + Duration::from_secs(value["remaining"].as_u64().unwrap_or(0).min(8));
                            if instant < end {
                                self.members.insert(id.clone(), (end, value["metrics"].clone()));
                            }
                        }
                    }
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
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
            (Some(location), Some(grant)) if self.granted_location == location => {
                let since = self.alerts_since.get_or_insert(instant);
                json!({"op":"publish","grant":grant,"sampled":now(),"metrics":board.party_metrics(ctx, location, since)})
            }
            (Some(location), _) => json!({"op":"enable","location":location}),
            (None, Some(_)) => json!({"op":"stop","grant":self.grant.take()}),
            (None, None) => json!({"op":"view"}),
        };
        body["room"] = json!(seat.0);
        body["membership"] = json!(seat.1);
        self.pending = Some((instant, hub.live_request(body, account.clone())));
        self.next = Some(instant + Duration::from_secs(3));
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry_board::TelemetryBoard;

    #[test]
    fn sample_readers_never_supply_group_metrics_even_when_location_is_requested() {
        let ctx = egui::Context::default();
        for mut board in [TelemetryBoard::sample(), TelemetryBoard::sample_waiting()] {
            assert!(board.party_metrics(&ctx, true, &mut Instant::now()).is_null());
        }
        assert_eq!(crate::social::Operations::default().permission(true), Some(true));
    }
}
