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

//! Errors and compatibility entry point for the retired SCMDB download path.

/// Why a file could not be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// Fetching is switched off.
    Offline,
    /// The file is not there (HTTP 404) at either address.
    Missing,
    /// The server refused (HTTP 403): asking again does not help.
    Refused,
    /// The server's hourly limit is used up (HTTP 403 or 429 with a limit header): the seconds to wait.
    RateLimited(u64),
    /// Another answer or a network error, with what it was.
    Failed(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => write!(f, "fetching is switched off"),
            Self::Missing => write!(f, "the file is not there"),
            Self::Refused => write!(f, "the server refused the request"),
            Self::RateLimited(wait) => write!(f, "rate limit reached, try again in {wait} s"),
            Self::Failed(what) => write!(f, "{what}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Compatibility entry point for game data readers. No remote data is fetched.
pub fn fetch_file(name: &str, _user_agent: &str) -> Result<Vec<u8>, FetchError> {
    if name.is_empty() || name.contains(['/', '\\', '?', '#']) || name.contains("..") {
        return Err(FetchError::Failed(format!("not a file name: {name}")));
    }
    Err(FetchError::Offline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_party_catalogs_are_offline() {
        assert_eq!(fetch_file("versions.json", "VerseKit/0"), Err(FetchError::Offline));
    }

    #[test]
    fn a_path_is_no_file_name() {
        // Refused before anything is asked, whether the shell switched the network off or not.
        for name in ["", "../x.json", "a/b.json", "x.json?y", "a\\b"] {
            assert!(matches!(fetch_file(name, "VerseKit/0"), Err(FetchError::Failed(_))), "{name}");
        }
    }
}
