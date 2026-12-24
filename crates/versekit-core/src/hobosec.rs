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

use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const ORG: &str = "https://orga.hobosec.space";
pub const DISCORD: &str = "https://discord.gg/K8ECyhf4";
pub const REPOSITORY: &str = "https://github.com/roadracer/VerseKit";
pub const RELEASES: &str = "https://github.com/roadracer/VerseKit/releases";
pub const NAME: &str = "Hobo Security";

pub(crate) fn network_disabled(host: &crate::paths::Host) -> bool {
    host.var(crate::envvars::ENV_NO_NET).is_some_and(|value| !value.is_empty() && value != "0")
}

/// Use bundled roots and leave redirects to the service's own destination checks.
pub(crate) fn webpki_agent(timeout: Duration, https_only: bool) -> ureq::Agent {
    static ROOTS: OnceLock<ureq::tls::RootCerts> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        let certs: Vec<_> = webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .map(|cert| ureq::tls::Certificate::from_der(cert.as_ref()))
            .collect();
        ureq::tls::RootCerts::new_with_certs(&certs)
    });
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(roots.clone())
        .unversioned_rustls_crypto_provider(Arc::new(crate::net::tls_provider()))
        .build();
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(https_only)
        .max_redirects(0)
        .proxy(None)
        .accept(ureq::config::AutoHeaderValue::None)
        .user_agent(ureq::config::AutoHeaderValue::None)
        .accept_encoding(ureq::config::AutoHeaderValue::None)
        .timeout_global(Some(timeout))
        .tls_config(tls)
        .build()
        .new_agent()
}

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
            "https://orga.hobosec.space@third.example/", // privacy-ok: invalid URL in an allowlist test
            "https://other@orga.hobosec.space/",         // privacy-ok: invalid URL in an allowlist test
            "https://orga.hobosec.space.third.example/",
            "https://child.orga.hobosec.space/",
            "https://orga.hobosec.space\\@third.example/",
            "https://orga.hobosec.space\n/",
            "https://orga.hobosec.space%2f.third.example/",
            "https://github.com/roadracer/VerseKit-elsewhere",
            "https://github.com/roadracer/VerseKit/../elsewhere",
            "https://github.com/roadracer/VerseKit/%2e%2e/elsewhere",
            "https://github.com/roadracer/VerseKit/%252e%252e/elsewhere",
            "https://github.com/roadracer/VerseKit@third.example/", // privacy-ok: invalid URL in an allowlist test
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
