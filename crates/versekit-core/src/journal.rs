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
static CLEANUP: std::sync::Once = std::sync::Once::new();
static PREVIEWS: Mutex<Vec<std::sync::Weak<Mutex<Snapshot>>>> = Mutex::new(Vec::new());

struct Snapshot {
    expires: Instant,
    text: String,
}

impl Snapshot {
    fn expire(&mut self, now: Instant) {
        if now >= self.expires {
            self.text = String::new();
        }
    }
}

#[derive(Default)]
pub struct Preview(Option<std::sync::Arc<Mutex<Snapshot>>>);

impl Preview {
    pub fn new(minutes: u8, build: &str) -> Self {
        start_cleanup();
        let data = std::sync::Arc::new(Mutex::new(Snapshot {
            expires: Instant::now() + RETENTION,
            text: preview(minutes, build),
        }));
        let Ok(mut list) = PREVIEWS.lock() else { return Self::default() };
        list.retain(|w| w.strong_count() > 0);
        list.push(std::sync::Arc::downgrade(&data));
        Self(Some(data))
    }

    pub fn text(&self) -> Option<String> {
        let mut data = self.0.as_ref()?.lock().ok()?;
        data.expire(Instant::now());
        (!data.text.is_empty()).then(|| data.text.clone())
    }
}

fn start_cleanup() {
    CLEANUP.call_once(|| {
        let _ = std::thread::Builder::new().name("journal-expiry".into()).spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = Instant::now();
                if let Ok(mut log) = LOG.lock() {
                    log.prune(now);
                }
                if let Ok(mut list) = PREVIEWS.lock() {
                    list.retain(|w| {
                        let Some(data) = w.upgrade() else { return false };
                        let Ok(mut data) = data.lock() else { return false };
                        data.expire(now);
                        !data.text.is_empty()
                    });
                }
            }
        });
    });
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    AppError,
    RequestError,
    PresenceError,
    GraphicsError,
    Panic,
    Hang,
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
            Self::RequestError => ("party.live.error", String::new()),
            Self::PresenceError => ("party.presence.error", String::new()),
            Self::GraphicsError => ("renderer.error", String::new()),
            Self::Panic => ("app.panic", String::new()),
            Self::Hang => ("app.hang", String::new()),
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

// Keep each transition, packing up to 20 consecutive identical polls per stream.
// Exact timestamps keep counts accurate even when an interval starts inside a run.
struct Run {
    event: Event,
    times: VecDeque<Instant>,
}

impl Event {
    fn stream(self) -> Option<u16> {
        match self {
            Self::Received(n, ..)
            | Self::Empty(n)
            | Self::ServerExpired(n)
            | Self::Unknown(n)
            | Self::ReceiverExpired(n)
            | Self::Late(n) => Some(n),
            Self::Sender(_) => Some(u16::MAX),
            _ => None,
        }
    }
}

struct Journal(VecDeque<Run>);
impl Journal {
    fn prune(&mut self, now: Instant) {
        for run in &mut self.0 {
            while run.times.front().is_some_and(|at| now.saturating_duration_since(*at) >= RETENTION) {
                run.times.pop_front();
            }
        }
        self.0.retain(|r| !r.times.is_empty());
    }
    fn push(&mut self, now: Instant, event: Event) {
        if let Some(stream) = event.stream()
            && let Some(run) = self
                .0
                .iter_mut()
                .rev()
                .take_while(|r| r.event != Event::NewRoster)
                .find(|r| r.event.stream() == Some(stream))
            && run.event == event
            && run.times.len() < 20
        {
            run.times.push_back(now);
            return;
        }
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Run { event, times: VecDeque::from([now]) });
    }
    fn render(&mut self, now: Instant, minutes: u8, build: &str) -> String {
        self.prune(now);
        let span = Duration::from_secs(u64::from(minutes) * 60).min(RETENTION);
        let mut counts = BTreeMap::new();
        let mut lines = Vec::new();
        let mut last = BTreeMap::new();
        for run in &self.0 {
            let event = run.event;
            let mut selected = run.times.iter().filter(|at| now.saturating_duration_since(**at) <= span);
            let Some(first) = selected.next() else { continue };
            let (key, detail) = event.describe();
            *counts.entry(key).or_insert(0usize) += 1 + selected.count();
            if event == Event::NewRoster {
                last.clear();
            }
            if let Some(stream) = event.stream()
                && last.insert(stream, event) == Some(event)
            {
                continue;
            }
            lines.push((
                *first,
                key,
                detail.clone(),
                format!("-{}ms {key} {detail}\n", now.saturating_duration_since(*first).as_millis()),
            ));
        }
        lines.sort_by_key(|(at, ..)| *at);
        let mut out =
            format!("HoboKit {build} | last {}s | F=FPS H=health L=location (presence only)\n", span.as_secs());
        let total = lines.len();
        for (key, n) in counts {
            let _ = writeln!(out, "{key} x{n}");
        }
        // Preserve neighbouring observations around each cause before filling the
        // remaining space with contiguous excerpts distributed across the interval.
        // Sampling single lines at a fixed stride can hide every other phase.
        let mut keep = vec![false; total];
        let mut budget = 14000usize;
        let mut include = |index: usize| {
            let cost = lines[index].3.len() + 4; // reserve a possible gap marker
            if !keep[index] && cost <= budget {
                keep[index] = true;
                budget -= cost;
            }
        };
        let mut causes = BTreeMap::new();
        let mut variants = BTreeMap::new();
        for (i, (_, key, detail, _)) in lines.iter().enumerate() {
            causes.entry(key).or_insert(i);
            variants.entry((key, detail)).or_insert(i);
        }
        let mut window = |i: usize| {
            for j in i.saturating_sub(1)..(i + 2).min(total) {
                include(j);
            }
        };
        for &i in causes.values() {
            window(i);
        }
        if total > 0 {
            window(total - 1);
        }
        for &i in variants.values() {
            window(i);
        }
        // Round-robin across time slices so a long burst cannot crowd out later episodes.
        for offset in 0..total.div_ceil(16) {
            for slice in 0..16 {
                let i = slice * total / 16 + offset;
                if i < (slice + 1) * total / 16 {
                    include(i);
                }
            }
        }
        let shown = keep.iter().filter(|&&k| k).count();
        let _ = writeln!(out, "Timeline ({shown}/{total} transitions, relative to preview; ... = omitted)");
        let mut gap = false;
        for ((_, _, _, line), selected) in lines.into_iter().zip(keep) {
            if selected {
                if gap {
                    out.push_str("...\n");
                }
                out.push_str(&line);
            }
            gap = !selected;
        }
        out.trim_end().to_owned()
    }
}

pub fn record(event: Event) {
    start_cleanup();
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
    fn journal_keeps_both_phases_of_periodic_dropouts() {
        let start = Instant::now();
        let mut j = Journal(VecDeque::new());
        let sample = Event::Received(7, Fields { fps: true, health: true, place: true }, 7);
        for i in 0..440 {
            j.push(start + Duration::from_secs(i * 3), if i % 2 == 0 { sample } else { Event::Empty(7) });
        }
        let text = j.render(start + Duration::from_secs(1320), 30, "r13");
        assert!(text.len() < 16000 && text.contains("server.sender_empty x220"));
        assert!(text.contains("-1320000ms receiver.sample #7 FHL ttl=7s\n-1317000ms server.sender_empty #7"));
        assert!(text.contains("-6000ms receiver.sample #7 FHL ttl=7s\n-3000ms server.sender_empty #7"));
        assert!(text.contains("\n...\n"));
        assert!(text.matches("server.sender_empty #7").count() > 100);
        assert!(text.matches("receiver.sample #7").count() > 100);
    }

    #[test]
    fn journal_retains_early_transitions_across_busy_roster_polls() {
        let start = Instant::now();
        let mut j = Journal(VecDeque::new());
        let f = Fields { fps: true, health: true, place: true };
        for poll in 0..600 {
            let at = start + Duration::from_secs(poll * 3);
            for n in 1..=32 {
                j.push(at, if n == 1 && poll == 2 { Event::Empty(n) } else { Event::Received(n, f, 7) });
            }
        }
        let now = start + Duration::from_secs(1799);
        let text = j.render(now, 30, "r13");
        assert!(text.contains("-1793000ms server.sender_empty #1") && text.contains("receiver.sample x19199"));
        assert!(j.render(now, 1, "r13").contains("receiver.sample x640"));
        j.prune(now + RETENTION);
        assert!(j.0.is_empty());
    }

    #[test]
    fn journal_preview_expires_without_a_new_event() {
        let mut snapshot = Snapshot { expires: Instant::now(), text: "sample".into() };
        snapshot.expire(snapshot.expires);
        assert!(snapshot.text.is_empty());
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
