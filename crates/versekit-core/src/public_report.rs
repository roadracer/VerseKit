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

//! Public reports carry a description and three fixed diagnostics. They never read a profile.

use std::time::Duration;

use serde_json::{Value, json};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::{edition, hobosec, language::Lang, paths::Host};

pub const TITLE: &str = "HoboKit bug report";
pub const DESCRIPTION_LIMIT: usize = 4_000;
pub const REPORT_URL: &str = "https://orga.hobosec.space/api/hobokit/v1/issues";
const PLATFORM: &str = "Windows x64";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    description: String,
    build: String,
    language: Lang,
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
    /// Build the exact snapshot shown in the preview and sent on confirmation.
    pub fn prepare(description: &str, language: Lang) -> Option<Self> {
        let description: String = description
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
        let description = description.trim();
        if description.is_empty() || description.len() > DESCRIPTION_LIMIT {
            return None;
        }
        Some(Self { description: description.into(), build: edition::hobokit_version(), language })
    }

    pub fn preview(&self) -> String {
        format!("{}\n\nHoboKit {}\n{}\nLanguage: {}", self.description, self.build, PLATFORM, self.language.code())
    }

    fn body(&self) -> Vec<u8> {
        json!({
            "public_consent": true,
            "description": &self.description,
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
    fn preview_and_relay_use_the_same_sanitized_description() {
        let report = Report::prepare("  Ошибка\r\n\t@org/team\u{202e}", Lang::Ru).unwrap();
        assert!(report.preview().starts_with("Ошибка\n ＠org/team\n\nHoboKit "));
        let body: Value = serde_json::from_slice(&report.body()).unwrap();
        assert_eq!(body["description"], "Ошибка\n ＠org/team");
        assert_eq!(body["language"], "ru");
        assert_eq!(body["platform"], "Windows x64");
        assert_eq!(body["public_consent"], true);
        assert_eq!(body.as_object().unwrap().len(), 5);
        assert!(Report::prepare("\r\n\t", Lang::En).is_none());
        assert!(Report::prepare(&"я".repeat(DESCRIPTION_LIMIT / 2 + 1), Lang::Ru).is_none());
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
        let report = Report::prepare("Test description", Lang::En).unwrap();
        let agent = hobosec::webpki_agent(Duration::from_secs(5), false);
        assert_eq!(report.post(&agent, &address), Ok(42));
        assert_eq!(receiver.join().unwrap(), report.body());
    }
}
