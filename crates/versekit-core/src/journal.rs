// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 Xharig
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

//! Session-only journal. No strings, identifiers, wall clock or raw metrics cross the recording boundary.
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CAPACITY: usize = 8192;
const RETENTION: Duration = Duration::from_secs(30 * 60);
static LOG: Mutex<Journal> = Mutex::new(Journal(VecDeque::new()));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fields {
    pub fps: bool,
    pub health: bool,
    pub place: bool,
}

impl Fields {
    fn flags(self) -> String {
        format!(
            "{}{}{}",
            if self.fps { 'F' } else { '-' },
            if self.health { 'H' } else { '-' },
            if self.place { 'L' } else { '-' }
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Start,
    AppError,
    RequestError,
    NewRoster,
    Sender(Option<Fields>),
    Received(u16, Fields, u8),
    Empty(u16),
    ServerExpired(u16),
    Unknown(u16),
    ReceiverExpired(u16),
    Late(u16),
    Row(u16, bool, Fields, bool),
}

impl Event {
    fn describe(self) -> (&'static str, String) {
        match self {
            Self::Start => ("app.start", String::new()),
            Self::AppError => ("app.error", String::new()),
            Self::NewRoster => ("party.reset_slots", String::new()),
            Self::RequestError => ("party.request.error", String::new()),
            Self::Sender(None) => ("sender.empty", String::new()),
            Self::Sender(Some(f)) => ("sender.publish", f.flags()),
            Self::Received(n, f, ttl) => ("receiver.sample", format!("#{n} {} ttl={ttl}s", f.flags())),
            Self::Empty(n) => ("server.sender_empty", format!("#{n}")),
            Self::ServerExpired(n) => ("server.expired", format!("#{n}")),
            Self::Unknown(n) => ("server.absent_unknown", format!("#{n}")),
            Self::ReceiverExpired(n) => ("receiver.expired", format!("#{n}")),
            Self::Late(n) => ("receiver.expired_in_transit", format!("#{n}")),
            Self::Row(n, online, f, mismatch) => {
                (if mismatch { "ui.error" } else { "ui.row" }, format!("#{n} online={} {}", online as u8, f.flags()))
            }
        }
    }
}

struct Journal(VecDeque<(Instant, Event)>);
impl Journal {
    fn prune(&mut self, now: Instant) {
        while self.0.front().is_some_and(|(at, _)| now.duration_since(*at) > RETENTION) {
            self.0.pop_front();
        }
    }
    fn push(&mut self, now: Instant, event: Event) {
        self.prune(now);
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back((now, event));
    }
    fn render(&mut self, now: Instant, minutes: u8, build: &str) -> String {
        self.prune(now);
        let span = Duration::from_secs(u64::from(minutes) * 60).min(RETENTION);
        let mut counts = BTreeMap::new();
        let mut lines = Vec::new();
        let mut size = 0;
        for (at, event) in self.0.iter().rev() {
            let age = now.duration_since(*at);
            if age > span {
                break;
            }
            let (key, detail) = event.describe();
            *counts.entry(key).or_insert(0usize) += 1;
            let line = format!("-{}ms {key} {detail}\n", age.as_millis());
            size += line.len();
            if size <= 14000 {
                lines.push(line);
            }
        }
        let mut out =
            format!("HoboKit {build} | last {}s | F=FPS H=health L=location (presence only)\n", span.as_secs());
        let total: usize = counts.values().sum();
        for (key, n) in counts {
            let _ = writeln!(out, "{key} x{n}");
        }
        let _ = writeln!(out, "Timeline (latest {}/{total}, relative to preview)", lines.len());
        for line in lines.into_iter().rev() {
            out.push_str(&line);
        }
        out.trim_end().to_owned()
    }
}

pub fn record(event: Event) {
    if let Ok(mut log) = LOG.lock() {
        log.push(Instant::now(), event);
    }
}

pub fn preview(minutes: u8, build: &str) -> String {
    LOG.lock().map(|mut log| log.render(Instant::now(), minutes, build)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_bounds_and_filters() {
        let mut j = Journal(VecDeque::new());
        let now = Instant::now();
        for _ in 0..=CAPACITY {
            j.push(now, Event::AppError);
        }
        assert_eq!(j.0.len(), CAPACITY);
        let text = j.render(now, 1, "r13");
        assert!(text.contains("app.error x8192") && text.len() < 16000);
        assert!(!j.render(now + Duration::from_secs(61), 1, "r13").contains("app.error"));
        j.prune(now + RETENTION + Duration::from_secs(1));
        assert!(j.0.is_empty());
    }
    #[test]
    fn journal_preserves_distinct_causes_and_order() {
        let mut j = Journal(VecDeque::new());
        let now = Instant::now();
        for (i, e) in [
            Event::Empty(2),
            Event::ServerExpired(2),
            Event::ReceiverExpired(2),
            Event::Row(2, true, Fields { fps: false, health: false, place: false }, true),
        ]
        .into_iter()
        .enumerate()
        {
            j.push(now + Duration::from_secs(i as u64), e);
        }
        let text = j.render(now + Duration::from_secs(3), 1, "r13");
        assert!(text.contains("-3000ms server.sender_empty #2\n-2000ms server.expired #2\n-1000ms receiver.expired #2\n-0ms ui.error #2 online=1 ---"));
    }
}
