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

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;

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
