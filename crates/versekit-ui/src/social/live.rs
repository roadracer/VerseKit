// HoboKit — companion for Star Citizen.
// SPDX-License-Identifier: GPL-3.0-only

use super::{Hub, Instant, OrgError, Receiver, TryRecvError, Ui, Value, json, now};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Live {
    sharing: bool,
    location: bool,
    grant: Option<String>,
    granted_location: bool,
    pending: Option<(Instant, Receiver<Result<Value, OrgError>>)>,
    next: Option<Instant>,
    members: BTreeMap<String, (Instant, Value)>,
    failed: bool,
}
impl Live {
    pub(super) fn controls(&mut self, ui: &mut Ui) {
        if ui
            .checkbox(&mut self.sharing, "Делиться телеметрией")
            .on_hover_text(
                "Игровое имя, здоровье, статус, корабль и его показания видны участникам пати во время передачи.",
            )
            .changed()
        {
            if !self.sharing {
                self.location = false;
                self.members.clear();
            }
            self.next = None;
            self.failed = false;
        }
        if ui.add_enabled(self.sharing, egui::Checkbox::new(&mut self.location, "Передавать местоположение")).changed()
        {
            self.next = None;
            self.members.clear();
        }
        if self.failed {
            ui.small("Связь с группой потеряна · передача выключена");
        }
    }

    pub(super) fn metrics(&self, id: &str) -> Option<&Value> {
        self.members.get(id).filter(|(end, _)| Instant::now() < *end).map(|(_, m)| m)
    }

    pub(super) fn tick(
        &mut self,
        ctx: &egui::Context,
        hub: &Hub,
        account: &(String, u64),
        room: &str,
        membership: &str,
        board: &mut crate::telemetry_board::TelemetryBoard,
    ) {
        let instant = Instant::now();
        self.members.retain(|_, (end, _)| instant < *end);
        if let Some((sent, pending)) = &self.pending {
            match pending.try_recv() {
                Ok(Ok(reply)) => {
                    if let Some(grant) = reply["grant"].as_str() {
                        self.grant = Some(grant.to_owned());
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
        let mut body = match (self.sharing, self.grant.as_ref()) {
            (true, Some(grant)) if self.granted_location == self.location => {
                json!({"op":"publish","grant":grant,"sampled":now(),"metrics":board.party_metrics(ctx, self.location)})
            }
            (true, _) => json!({"op":"enable","location":self.location}),
            (false, Some(_)) => json!({"op":"stop","grant":self.grant.take()}),
            (false, None) => json!({"op":"view"}),
        };
        body["room"] = json!(room);
        body["membership"] = json!(membership);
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
            assert!(board.party_metrics(&ctx, true).is_null());
        }
        let live = Live::default();
        assert!(!live.sharing && !live.location);
    }
}
