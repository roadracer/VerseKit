// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 VerseKit contributors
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

//! Destinations allowed in the HoboSec client.

pub const ORG: &str = "https://orga.hobosec.space";
pub const DISCORD: &str = "https://discord.gg/K8ECyhf4";
pub const REPOSITORY: &str = "https://github.com/roadracer/VerseKit";
pub const RELEASES: &str = "https://github.com/roadracer/VerseKit/releases";
pub const NAME: &str = "Hobo Security";

fn suffix<'a>(url: &'a str, root: &str) -> Option<&'a str> {
    if url.bytes().any(|byte| !matches!(byte, b'!'..=b'~') || byte == b'\\') {
        return None;
    }
    let tail = url.strip_prefix(root)?;
    (tail.is_empty() || tail.starts_with(['/', '?', '#'])).then_some(tail)
}

/// Only the exact HTTPS origin may receive organization requests.
pub fn org_url(url: &str) -> bool {
    suffix(url, ORG).is_some_and(|tail| !tail.contains('#')) && url.parse::<ureq::http::Uri>().is_ok()
}

/// Links the desktop may open on a direct user action.
pub fn browser_url(url: &str) -> bool {
    url == DISCORD
        || org_url(url)
        || suffix(url, REPOSITORY).is_some_and(|tail| {
            let path = tail.split(['?', '#']).next().unwrap_or_default();
            path.split('/').all(|segment| {
                !matches!(segment, "." | "..")
                    && segment.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
        })
}

/// Pages backed by retired integrations, including saved navigation targets.
pub fn retired_page(page: &str) -> bool {
    matches!(
        page,
        "k_basetool_verbindung"
            | "s_dienste"
            | "hf_staffellager"
            | "hf_bank"
            | "hf_bedarf"
            | "hf_auftraege_bt"
            | "hf_uebersetzung"
            | "hf_serverstatus"
            | "hf_handlesuche"
            | "hf_patchaenderungen"
            | "hf_laeden"
            | "hf_verkauf"
            | "hf_routen"
            | "hf_diagnose"
            | "hf_wasistneu"
            | "hf_hangar_einlieferung"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_have_exact_origins_and_repository_paths() {
        for url in [
            ORG,
            "https://orga.hobosec.space/.well-known/versekit-org",
            "https://orga.hobosec.space/activate?language=ru",
        ] {
            assert!(org_url(url), "{url}");
            assert!(browser_url(url), "{url}");
        }
        for url in [DISCORD, REPOSITORY, RELEASES, "https://github.com/roadracer/VerseKit/issues/1#issue-1"] {
            assert!(browser_url(url), "{url}");
            assert!(!org_url(url), "{url}");
        }
        for url in [
            "http://orga.hobosec.space/",
            "https://orga.hobosec.space:443/",
            "https://orga.hobosec.space@third.example/",
            "https://other@orga.hobosec.space/",
            "https://orga.hobosec.space.third.example/",
            "https://child.orga.hobosec.space/",
            "https://orga.hobosec.space\\@third.example/",
            "https://orga.hobosec.space\n/",
            "https://orga.hobosec.space%2f.third.example/",
            "https://github.com/roadracer/VerseKit-elsewhere",
            "https://github.com/roadracer/VerseKit/../elsewhere",
            "https://github.com/roadracer/VerseKit/%2e%2e/elsewhere",
            "https://github.com/roadracer/VerseKit/%252e%252e/elsewhere",
            "https://github.com/roadracer/VerseKit@third.example/",
            "https://github.com/Xharig/VerseKit",
            "https://discord.gg/K8ECyhf4-other",
            "https://discord.gg/K8ECyhf4/",
            "https://discord.gg/elsewhere",
            "http://127.0.0.1:1234/",
        ] {
            assert!(!browser_url(url), "{url}");
            assert!(!org_url(url), "{url}");
        }
    }
}
