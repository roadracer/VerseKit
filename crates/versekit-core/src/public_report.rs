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

//! Public reports: what the player wrote and the details the page shows beside it. The relay of Hobo Security makes
//! the issue at GitHub out of them; a key for GitHub never lies in the program.

use std::time::Duration;

use crate::basetool::secrets::{SecretStore, SystemSecrets};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::{edition, hobosec, language::Lang, paths::Host};

pub const TITLE_LIMIT: usize = 200;
pub const EXPECTED_LIMIT: usize = 2_000;
/// The longest the details are; what goes beyond is cut.
pub const DETAILS_LIMIT: usize = 32_000;
pub const DESCRIPTION_LIMIT: usize = 4_000;
pub const REPORT_URL: &str = "https://orga.hobosec.space/api/hobokit/v1/issues";
const PLATFORM: &str = if cfg!(windows) { "Windows x64" } else { "Linux x64" };

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    title: String,
    description: String,
    expected: String,
    details: String,
    build: String,
    language: Lang,
}

/// What the relay takes: no control characters, and no `@`, which would call somebody at GitHub.
fn clean(text: &str) -> String {
    let text: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter_map(|ch| match ch {
            '@' => Some('＠'),
            '\t' => Some(' '),
            '\n' => Some('\n'),
            ch if matches!(get_general_category(ch), GeneralCategory::Control | GeneralCategory::Format) => None,
            ch => Some(ch),
        })
        .collect();
    text.trim().to_string()
}

/// The details as they are shown and sent.
pub fn clean_details(text: &str) -> String {
    let mut text = clean(text);
    text.truncate(text.floor_char_boundary(DETAILS_LIMIT));
    text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendError {
    ConsentRequired,
    Closed,
    Unavailable,
    Invalid,
    Unconfirmed,
    RateLimited,
}

impl Report {
    /// The report as it is sent; none while the title or the description is missing or something is too long.
    pub fn prepare(title: &str, description: &str, expected: &str, details: &str, language: Lang) -> Option<Self> {
        let title = clean(title).replace('\n', " ");
        let (description, expected) = (clean(description), clean(expected));
        if title.is_empty()
            || title.len() > TITLE_LIMIT
            || description.is_empty()
            || description.len() > DESCRIPTION_LIMIT
            || expected.len() > EXPECTED_LIMIT
        {
            return None;
        }
        let details = clean_details(details);
        Some(Self { title, description, expected, details, build: edition::hobokit_version(), language })
    }

    fn body(&self) -> Vec<u8> {
        json!({
            "public_consent": true,
            "title": &self.title,
            "description": &self.description,
            "expected": &self.expected,
            "details": &self.details,
            "build": &self.build,
            "platform": PLATFORM,
            "language": self.language.code(),
        })
        .to_string()
        .into_bytes()
    }

    /// This entry point has no destination parameter and never follows a redirect.
    pub fn submit(&self, consent: bool) -> Result<u32, SendError> {
        if !consent {
            return Err(SendError::ConsentRequired);
        }
        if hobosec::network_disabled(&Host::current()) {
            return Err(SendError::Unavailable);
        }
        self.post(&hobosec::webpki_agent(Duration::from_secs(30), true), REPORT_URL)
    }

    fn post(&self, agent: &ureq::Agent, address: &str) -> Result<u32, SendError> {
        let mut response = agent
            .post(address)
            .header("Content-Type", "application/json")
            .send(self.body())
            .map_err(|_| SendError::Unavailable)?;
        match response.status().as_u16() {
            200 | 201 => response
                .body_mut()
                .with_config()
                .limit(512)
                .read_to_vec()
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .and_then(|result| u32::try_from(result.get("issue")?.as_u64()?).ok())
                .filter(|&issue| issue > 0)
                .ok_or(SendError::Unconfirmed),
            400 | 413 => Err(SendError::Invalid),
            409 => Err(SendError::Unconfirmed),
            429 => Err(SendError::RateLimited),
            _ => Err(SendError::Unavailable),
        }
    }
}

const TICKETS_URL: &str = "https://orga.hobosec.space/api/hobokit/v2/issues";
const STORE: &str = "hobokit-tickets-v2";

fn random_id() -> Result<String, SendError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| SendError::Unavailable)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Deserialize, Serialize)]
pub struct Ticket {
    key: String,
    pub title: String,
    pub issue: Option<u32>,
    // Keep the exact approved request until the relay acknowledges it, even over restarts.
    pending: Option<Value>,
}

impl Ticket {
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn preview(&self) -> Option<String> {
        let request = self.pending.as_ref()?;
        Some(request["reply"].as_str().map(str::to_owned).unwrap_or_else(|| {
            let report = &request["report"];
            ["title", "description", "expected", "details"]
                .iter()
                .filter_map(|field| report[*field].as_str())
                .collect::<Vec<_>>()
                .join("\n\n")
        }))
    }
}

#[derive(Deserialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    NeedsReply,
    Closed,
}

#[derive(Deserialize)]
pub struct Message {
    pub author: String,
    pub mine: bool,
    pub date: String,
    pub body: String,
}

#[derive(Deserialize)]
pub struct Conversation {
    pub issue: u32,
    pub status: Status,
    pub title: String,
    pub body: String,
    pub messages: Vec<Message>,
    pub more: bool,
    pub page: u32,
}

#[derive(Default)]
pub struct Inbox {
    pub tickets: Vec<Ticket>,
    pub file_storage: bool,
}

pub enum Action {
    Load,
    Create(Report),
    Read(usize, u32),
    Reply(usize, String),
    Retry(usize),
}

pub enum Outcome {
    Loaded,
    SelectionChanged,
    Rejected(usize, Value, SendError),
    Reserved(usize, SendError),
    Published(usize, u32),
    Page(usize, u32, Conversation),
}

impl Inbox {
    /// Called on a worker. Only explicit Create, Reply and Retry clicks can publish.
    pub fn run(&mut self, action: Action) -> Result<Outcome, SendError> {
        let host = Host::current();
        if hobosec::network_disabled(&host) {
            return Err(SendError::Unavailable);
        }
        let store = SystemSecrets::from_host(&host);
        // Serialize the entire reservation/ack transaction across desktops sharing this profile.
        store.ensure_folder().map_err(|_| SendError::Unavailable)?;
        let path = std::path::PathBuf::from(crate::basetool::secrets::folder(&host)).join("tickets.lock");
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| SendError::Unavailable)?;
        lock.try_lock().map_err(|_| SendError::Unavailable)?;
        let agent = hobosec::webpki_agent(Duration::from_secs(30), true);
        self.execute(&store, action, |request| ticket_post(&agent, TICKETS_URL, request))
    }

    fn execute(
        &mut self,
        store: &dyn SecretStore,
        action: Action,
        post: impl FnOnce(Value) -> Result<Value, SendError>,
    ) -> Result<Outcome, SendError> {
        let stored = store.load(STORE).map_err(|_| SendError::Unavailable)?;
        let current: Vec<Ticket> =
            serde_json::from_str(stored.as_deref().unwrap_or("[]")).map_err(|_| SendError::Unavailable)?;
        // A stale selection must never send a draft to a different ticket.
        if !self.tickets.iter().zip(&current).all(|(old, new)| old.key == new.key) || current.len() < self.tickets.len()
        {
            if matches!(action, Action::Load) {
                self.tickets = current;
                self.file_storage = store.uses_file();
                return Ok(Outcome::SelectionChanged);
            }
            return Err(SendError::Unavailable);
        }
        if let Action::Retry(index) = &action
            && let Some(old) = self.tickets.get(*index)
            && old.pending != current[*index].pending
        {
            return Err(SendError::Unavailable);
        }
        self.tickets = current;
        self.file_storage = store.uses_file();
        let index = match action {
            Action::Load => return Ok(Outcome::Loaded),
            Action::Create(report) => {
                let body: Value = serde_json::from_slice(&report.body()).map_err(|_| SendError::Invalid)?;
                self.tickets.push(Ticket {
                    key: random_id()?,
                    title: report.title,
                    issue: None,
                    pending: Some(json!({"report": body})),
                });
                self.tickets.len() - 1
            }
            Action::Read(index, page) => {
                let ticket = self.tickets.get(index).ok_or(SendError::Invalid)?;
                let response = post(json!({"key": ticket.key, "page": page}))?;
                let conversation: Conversation =
                    serde_json::from_value(response).map_err(|_| SendError::Unavailable)?;
                if conversation.page == 0 || Some(conversation.issue) != ticket.issue {
                    return Err(SendError::Invalid);
                }
                return Ok(Outcome::Page(index, conversation.page, conversation));
            }
            Action::Reply(index, text) => {
                let text = clean(&text);
                let ticket = self.tickets.get_mut(index).ok_or(SendError::Invalid)?;
                if ticket.pending() || ticket.issue.is_none() || text.is_empty() || text.len() > DESCRIPTION_LIMIT {
                    return Err(SendError::Invalid);
                }
                ticket.pending = Some(json!({"public_consent": true, "operation": random_id()?, "reply": text}));
                index
            }
            Action::Retry(index) => index,
        };
        let ticket = self.tickets.get(index).ok_or(SendError::Invalid)?;
        let mut request = ticket.pending.clone().ok_or(SendError::Invalid)?;
        request["key"] = json!(ticket.key);
        if self.save(store).is_err() {
            self.tickets =
                serde_json::from_str(stored.as_deref().unwrap_or("[]")).map_err(|_| SendError::Unavailable)?;
            return Err(SendError::Unavailable);
        }
        // From here on a failed acknowledgement leaves this exact operation on disk.
        let result = self.acknowledge(store, index, post(request));
        Ok(result.unwrap_or_else(|error| Outcome::Reserved(index, error)))
    }

    fn acknowledge(
        &mut self,
        store: &dyn SecretStore,
        index: usize,
        response: Result<Value, SendError>,
    ) -> Result<Outcome, SendError> {
        let response = match response {
            Err(reason @ (SendError::Invalid | SendError::Closed)) => {
                let draft = self.tickets[index].pending.take().ok_or(SendError::Invalid)?;
                let removed = self.tickets[index].issue.is_none().then(|| self.tickets.remove(index));
                if let Err(error) = self.save(store) {
                    if let Some(ticket) = removed {
                        self.tickets.insert(index, ticket);
                    }
                    self.tickets[index].pending = Some(draft);
                    return Err(error);
                }
                return Ok(Outcome::Rejected(index, draft, reason));
            }
            result => result?,
        };
        let issue = response["issue"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0 && self.tickets[index].issue.is_none_or(|old| old == n))
            .ok_or(SendError::Unconfirmed)?;
        let pending = self.tickets[index].pending.take();
        let old = self.tickets[index].issue.replace(issue);
        if let Err(error) = self.save(store) {
            self.tickets[index].pending = pending;
            self.tickets[index].issue = old;
            return Err(error);
        }
        Ok(Outcome::Published(index, issue))
    }

    fn save(&self, store: &dyn SecretStore) -> Result<(), SendError> {
        let text = serde_json::to_string(&self.tickets).map_err(|_| SendError::Unavailable)?;
        store.save(STORE, &text).map_err(|_| SendError::Unavailable)
    }
}

fn ticket_post(agent: &ureq::Agent, address: &str, request: Value) -> Result<Value, SendError> {
    let mut response = agent
        .post(address)
        .header("Content-Type", "application/json")
        .send(request.to_string())
        .map_err(|_| SendError::Unavailable)?;
    match response.status().as_u16() {
        200 | 201 => response
            .body_mut()
            .with_config()
            .limit(4_194_304)
            .read_to_vec()
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or(SendError::Unconfirmed),
        400 | 413 => Err(SendError::Invalid),
        422 => Err(SendError::Closed),
        409 => Err(SendError::Unconfirmed),
        429 => Err(SendError::RateLimited),
        _ => Err(SendError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn public_report_retries_the_exact_approved_request_after_restart() {
        let store = crate::basetool::secrets::MemorySecrets::default();
        let mut inbox = Inbox::default();
        let report = Report::prepare("Title", "Description", "", "diagnostics", Lang::En).unwrap();
        let rejected = inbox.execute(&store, Action::Create(report.clone()), |_| Err(SendError::Invalid));
        assert!(
            matches!(rejected, Ok(Outcome::Rejected(0, draft, SendError::Invalid)) if draft["report"]["title"] == "Title")
        );
        assert!(inbox.tickets.is_empty());
        let mut first = Value::Null;
        let result = inbox.execute(&store, Action::Create(report), |body| {
            first = body;
            Err(SendError::Unconfirmed)
        });
        assert!(matches!(result, Ok(Outcome::Reserved(0, SendError::Unconfirmed))));
        let mut restored = Inbox::default();
        restored
            .execute(&store, Action::Retry(0), |body| {
                assert!(body == first);
                assert_eq!(body["key"].as_str().unwrap().len(), 64);
                Ok(json!({"issue": 41}))
            })
            .unwrap();
        let result = restored.execute(&store, Action::Reply(0, "@reply".into()), |body| {
            assert!(body["key"] == first["key"]);
            assert_eq!(body["reply"], "＠reply");
            assert!(body.get("report").is_none() && body.get("details").is_none());
            first = body;
            Err(SendError::Unconfirmed)
        });
        assert!(matches!(result, Ok(Outcome::Reserved(0, SendError::Unconfirmed))));
        let mut restored = Inbox::default();
        restored
            .execute(&store, Action::Retry(0), |body| {
                assert!(body == first);
                Ok(json!({"issue": 41}))
            })
            .unwrap();
        assert!(!restored.tickets[0].pending());
        let rejected = restored.execute(&store, Action::Reply(0, "edit me".into()), |_| Err(SendError::Closed));
        assert!(matches!(rejected, Ok(Outcome::Rejected(0, draft, SendError::Closed)) if draft["reply"] == "edit me"));
        restored.execute(&store, Action::Load, |_| unreachable!()).unwrap();
        assert!(!restored.tickets[0].pending());
        let result = restored.execute(&store, Action::Read(0, 2), |body| {
            assert_eq!(body["page"], 2);
            assert!(body.get("issue").is_none());
            Ok(json!({"issue": 42,"page":2,"status":"closed","title":"Other","body":"","messages":[],"more":false}))
        });
        assert!(matches!(result, Err(SendError::Invalid)));
    }

    #[test]
    fn the_relay_gets_every_field_cleaned() {
        let report =
            Report::prepare(" Кнопка\n", "  Ошибка\r\n\t@org/team\u{202e}", "", &"я".repeat(DETAILS_LIMIT), Lang::Ru)
                .unwrap();
        let body: Value = serde_json::from_slice(&report.body()).unwrap();
        assert_eq!(body["description"], "Ошибка\n ＠org/team");
        assert_eq!(body["title"], "Кнопка");
        assert_eq!(body["expected"], "");
        assert_eq!(body["details"].as_str().unwrap().len(), DETAILS_LIMIT);
        assert_eq!(body["language"], "ru");
        assert_eq!(body["platform"], PLATFORM);
        assert_eq!(body["public_consent"], true);
        assert_eq!(body.as_object().unwrap().len(), 8);
        assert!(Report::prepare("T", "\r\n\t", "", "", Lang::En).is_none());
        assert!(Report::prepare("T", &"я".repeat(DESCRIPTION_LIMIT / 2 + 1), "", "", Lang::Ru).is_none());
        assert_eq!(report.submit(false), Err(SendError::ConsentRequired));
    }

    #[test]
    fn local_relay_receives_json_and_returns_an_issue_number() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/api/hobokit/v1/issues", listener.local_addr().unwrap());
        let receiver = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            assert!(request.starts_with("POST /api/hobokit/v1/issues "));
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut content = vec![0; length];
            reader.read_exact(&mut content).unwrap();
            stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 12\r\n\r\n{\"issue\":42}").unwrap();
            content
        });
        let report = Report::prepare("Title", "Test description", "It works", "HoboKit", Lang::En).unwrap();
        let agent = hobosec::webpki_agent(Duration::from_secs(5), false);
        assert_eq!(report.post(&agent, &address), Ok(42));
        assert_eq!(receiver.join().unwrap(), report.body());
    }
}
