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

//! The signed Windows ZIP and Linux AppImage release format of the HoboKit fork.

use std::io::Read;
use std::time::Duration;

use ring::{digest, signature};
use serde::Deserialize;

use crate::{edition, hobosec, paths::Host, zip};

const KEY: &[u8; 65] = include_bytes!("../hobokit-release-p256.pub");
const MANIFEST: &str = "hobokit-product.json";
const LINUX_MANIFEST: &str = "hobokit-product-linux.json";
const WINDOWS: &str = "windows-x64.zip";
const LINUX: &str = "linux-x86_64.AppImage";
const LATEST: &str = "https://github.com/roadracer/VerseKit/releases/latest/download";
const DOWNLOAD: &str = "https://github.com/roadracer/VerseKit/releases/download";
const CDN: &str = "https://release-assets.githubusercontent.com";
pub const MANIFEST_LIMIT: usize = 2_048;
pub const ARCHIVE_LIMIT: usize = 128 * 1024 * 1024;
const ARCHIVE_EXE: &str = "HoboKit/HoboKit.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseError {
    Network,
    Invalid,
    GameRunning,
    Backup,
    Install,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    tag: String,
    version: String,
    revision: u32,
    asset: String,
    size: usize,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    manifest: Manifest,
    product: Option<String>,
    encoded: Vec<u8>,
    signature: [u8; 64],
}

impl Release {
    pub fn version(&self) -> String {
        self.product.clone().unwrap_or_else(edition::hobokit_version)
    }

    fn number(&self) -> Result<([u16; 3], u32), ReleaseError> {
        Ok((version(&self.manifest.version).ok_or(ReleaseError::Invalid)?, self.manifest.revision))
    }

    pub fn signed_bytes(&self) -> (&[u8], &[u8; 64]) {
        (&self.encoded, &self.signature)
    }
}

fn version(value: &str) -> Option<[u16; 3]> {
    let [a, b, c]: [&str; 3] = value.split('.').collect::<Vec<_>>().try_into().ok()?;
    let mut parsed = [0; 3];
    for (out, field) in parsed.iter_mut().zip([a, b, c]) {
        if field.len() > 5 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *out = field.parse().ok()?;
        if out.to_string() != field {
            return None;
        }
    }
    Some(parsed)
}

fn tag_parts(tag: &str) -> Option<(&str, u32)> {
    let (release, rev) = tag.strip_prefix("hobokit-")?.split_once("-r")?;
    version(release)?;
    let revision: u32 = rev.parse().ok()?;
    (revision > 0 && revision <= 99_999 && revision.to_string() == rev).then_some((release, revision))
}

/// Verify the exact bytes before interpreting fields, including when restoring a staged update.
pub fn verify(encoded: Vec<u8>, sig: &[u8]) -> Result<Option<Release>, ReleaseError> {
    verify_with_key(encoded, sig, KEY, if cfg!(target_os = "linux") { LINUX } else { WINDOWS })
}

fn verify_with_key(encoded: Vec<u8>, sig: &[u8], key: &[u8], platform: &str) -> Result<Option<Release>, ReleaseError> {
    let release = signed(encoded, sig, key, platform)?;
    let current = version(edition::VERSION).ok_or(ReleaseError::Invalid)?;
    let product = release.product.as_deref().and_then(version).ok_or(ReleaseError::Invalid)?;
    let installed = version(edition::HOBOKIT_PRODUCT_VERSION).ok_or(ReleaseError::Invalid)?;
    Ok((release.number()? > (current, edition::HOBOKIT_REVISION) && product > installed).then_some(release))
}

/// The release this running program came from, by the signed bytes its update left; any other one is refused.
fn verify_running(encoded: Vec<u8>, sig: &[u8], key: &[u8]) -> Result<Release, ReleaseError> {
    let release = signed(encoded, sig, key, WINDOWS)?;
    let current = version(edition::VERSION).ok_or(ReleaseError::Invalid)?;
    // Older launchers leave the original technical manifest beside the staged ZIP.
    if release.number()? != (current, edition::HOBOKIT_REVISION)
        || release.product.as_deref().is_some_and(|value| value != edition::HOBOKIT_PRODUCT_VERSION)
    {
        return Err(ReleaseError::Invalid);
    }
    Ok(release)
}

fn signed(encoded: Vec<u8>, sig: &[u8], key: &[u8], platform: &str) -> Result<Release, ReleaseError> {
    if encoded.len() > MANIFEST_LIMIT || sig.len() != 64 {
        return Err(ReleaseError::Invalid);
    }
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(&encoded, sig)
        .map_err(|_| ReleaseError::Invalid)?;
    let manifest: Manifest = serde_json::from_slice(&encoded).map_err(|_| ReleaseError::Invalid)?;
    if version(&manifest.version).is_none()
        || tag_parts(&manifest.tag) != Some((&manifest.version, manifest.revision))
        || !(1..=ARCHIVE_LIMIT).contains(&manifest.size)
        || manifest.sha256.len() != 64
        || !manifest.sha256.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(ReleaseError::Invalid);
    }
    let product = if manifest.asset == format!("HoboKit-{}-r{}-{platform}", manifest.version, manifest.revision) {
        None
    } else {
        let value = manifest
            .asset
            .strip_prefix("HoboKit-")
            .and_then(|name| name.strip_suffix(&format!("-{platform}")))
            .filter(|value| version(value).is_some())
            .ok_or(ReleaseError::Invalid)?;
        Some(value.to_owned())
    };
    Ok(Release { manifest, product, encoded, signature: sig.try_into().expect("checked signature length") })
}

/// The place a release of the fork sends to for `file`: the release `known` accepts, or the store behind it.
fn redirect(location: &str, file: &str, known: impl Fn(&str) -> bool) -> Option<String> {
    release_redirect(DOWNLOAD, location, file, known)
}

pub(crate) fn release_redirect(base: &str, location: &str, file: &str, known: impl Fn(&str) -> bool) -> Option<String> {
    let location =
        if location.starts_with('/') { format!("https://github.com{location}") } else { location.to_owned() };
    if location.len() > 8_192
        || !location.bytes().all(|byte| matches!(byte, b'!'..=b'~') && !matches!(byte, b'\\' | b'#'))
    {
        return None;
    }
    let uri = location.parse::<ureq::http::Uri>().ok()?;
    if let Some(path) = location.strip_prefix(base).and_then(|path| path.strip_prefix('/')) {
        let (tag, name) = path.split_once('/')?;
        return (name == file && known(tag)).then_some(location);
    }
    let asset_path = location.strip_prefix(CDN)?.strip_prefix("/github-production-release-asset")?;
    let path = asset_path.split('?').next()?;
    let (prefix, id_and_name) = path.split_once('/')?;
    let (id, name) = id_and_name.split_once('/')?;
    let prefix_ok = prefix.is_empty()
        || prefix.strip_prefix('-').is_some_and(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit()));
    (uri.host() == Some("release-assets.githubusercontent.com")
        && prefix_ok
        && !id.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit())
        && !name.is_empty()
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
    .then_some(location)
}

fn get(
    agent: &ureq::Agent,
    origin: &str,
    file: &str,
    limit: usize,
    missing_is_empty: bool,
) -> Result<Option<Vec<u8>>, ReleaseError> {
    let mut url = format!("{origin}/{file}");
    for _ in 0..=3 {
        let mut response = agent.get(&url).call().map_err(|_| ReleaseError::Network)?;
        match response.status().as_u16() {
            200 => {
                let mut bytes = Vec::new();
                response
                    .body_mut()
                    .as_reader()
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| ReleaseError::Network)?;
                return (bytes.len() <= limit).then_some(Some(bytes)).ok_or(ReleaseError::Invalid);
            }
            301 | 302 | 303 | 307 | 308 => {
                url = response
                    .headers()
                    .get("Location")
                    .and_then(|location| location.to_str().ok())
                    .and_then(|location| redirect(location, file, |tag| tag_parts(tag).is_some()))
                    .ok_or(ReleaseError::Invalid)?;
            }
            404 if missing_is_empty => return Ok(None),
            _ => return Err(ReleaseError::Network),
        }
    }
    Err(ReleaseError::Invalid)
}

pub fn check() -> Result<Option<Release>, ReleaseError> {
    if hobosec::network_disabled(&Host::current()) {
        return Err(ReleaseError::Network);
    }
    let agent = hobosec::webpki_agent(Duration::from_secs(20), true);
    let file = if cfg!(target_os = "linux") { LINUX_MANIFEST } else { MANIFEST };
    // Earlier releases have no product manifest on either platform.
    let Some(encoded) = get(&agent, LATEST, file, MANIFEST_LIMIT, true)? else { return Ok(None) };
    let sig = get(&agent, LATEST, &format!("{file}.sig"), 64, false)?.ok_or(ReleaseError::Network)?;
    verify(encoded, &sig)
}

pub fn download(release: &Release) -> Result<Vec<u8>, ReleaseError> {
    if hobosec::network_disabled(&Host::current()) {
        return Err(ReleaseError::Network);
    }
    let manifest = &release.manifest;
    let agent = hobosec::webpki_agent(Duration::from_secs(180), true);
    let origin = format!("{DOWNLOAD}/{}", manifest.tag);
    let bytes = get(&agent, &origin, &manifest.asset, manifest.size, false)?.ok_or(ReleaseError::Network)?;
    check_archive(&bytes, release)?;
    Ok(bytes)
}

/// A lowercase SHA-256 digest for matching an installed executable to its rollback files.
pub fn sha256(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn check_archive(bytes: &[u8], release: &Release) -> Result<(), ReleaseError> {
    if bytes.len() != release.manifest.size || sha256(bytes) != release.manifest.sha256 {
        return Err(ReleaseError::Invalid);
    }
    Ok(())
}

/// Check the ZIP again in the helper. Only the exact executable member is read in memory.
/// ZIP member names are never joined to a path on disk.
pub fn executable(bytes: &[u8], release: &Release) -> Result<Vec<u8>, ReleaseError> {
    let entries = checked_entries(bytes, release)?;
    let entry = entries.iter().find(|entry| entry.name == ARCHIVE_EXE).ok_or(ReleaseError::Invalid)?;
    let executable = zip::read(bytes, entry).map_err(|_| ReleaseError::Invalid)?;
    if !windows_x64(&executable) {
        return Err(ReleaseError::Invalid);
    }
    Ok(executable)
}

/// The files beside the program in the ZIP of the running release (the plugins, the texts), by their path below its
/// folder, with `/` between the parts; every part is a plain name. The signature and the sum are checked first.
pub fn companions(encoded: Vec<u8>, sig: &[u8], archive: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ReleaseError> {
    companions_with_key(encoded, sig, archive, KEY)
}

fn companions_with_key(
    encoded: Vec<u8>,
    sig: &[u8],
    archive: &[u8],
    key: &[u8],
) -> Result<Vec<(String, Vec<u8>)>, ReleaseError> {
    let release = verify_running(encoded, sig, key)?;
    let entries = checked_entries(archive, &release)?;
    let beside = entries.iter().filter(|entry| entry.name != ARCHIVE_EXE);
    beside
        .map(|entry| {
            let name = entry.name.strip_prefix("HoboKit/").ok_or(ReleaseError::Invalid)?;
            Ok((name.to_string(), zip::read(archive, entry).map_err(|_| ReleaseError::Invalid)?))
        })
        .collect()
}

fn checked_entries(bytes: &[u8], release: &Release) -> Result<Vec<zip::Entry>, ReleaseError> {
    check_archive(bytes, release)?;
    let entries = zip::entries(bytes).map_err(|_| ReleaseError::Invalid)?;
    let mut names = std::collections::HashSet::new();
    if entries.len() > 128
        || !entries.iter().all(|entry| {
            entry.name.strip_prefix("HoboKit/").is_some_and(|tail| {
                tail.split('/').all(|segment| {
                    !segment.is_empty()
                        && !matches!(segment, "." | "..")
                        && !segment.ends_with('.')
                        && segment.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                })
            }) && names.insert(entry.name.to_ascii_lowercase())
        })
    {
        return Err(ReleaseError::Invalid);
    }
    Ok(entries)
}

fn windows_x64(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"MZ") {
        return false;
    }
    let Some(offset) = bytes.get(60..64).and_then(|value| <[u8; 4]>::try_from(value).ok()) else { return false };
    let Some(header) = bytes.get(u32::from_le_bytes(offset) as usize..) else { return false };
    header.starts_with(b"PE\0\0\x64\x86") && header.get(24..26) == Some(b"\x0b\x02")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
    use serde_json::json;

    fn signed_manifest(encoded: Vec<u8>) -> Result<Option<Release>, ReleaseError> {
        signed_for(encoded, WINDOWS)
    }

    fn signed_for(encoded: Vec<u8>, platform: &str) -> Result<Option<Release>, ReleaseError> {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let sig = pair.sign(&rng, &encoded).unwrap();
        assert_eq!(verify(encoded.clone(), sig.as_ref()), Err(ReleaseError::Invalid));
        assert_eq!(
            verify_with_key(b"changed".to_vec(), sig.as_ref(), pair.public_key().as_ref(), platform),
            Err(ReleaseError::Invalid)
        );
        verify_with_key(encoded, sig.as_ref(), pair.public_key().as_ref(), platform)
    }

    fn manifest(zip: &[u8]) -> serde_json::Value {
        let version = edition::VERSION;
        let revision = edition::HOBOKIT_REVISION + 1;
        json!({
            "tag": format!("hobokit-{version}-r{revision}"),
            "version": version,
            "revision": revision,
            "asset": "HoboKit-65535.0.0-windows-x64.zip",
            "size": zip.len(),
            "sha256": sha256(zip),
        })
    }

    #[test]
    fn windows_handover_accepts_both_signed_names_for_the_running_build() {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let bytes = archive("HoboKit/licenses/example.txt");
        let mut data = manifest(&bytes);
        let base = edition::VERSION;
        let revision = edition::HOBOKIT_REVISION;
        data["tag"] = json!(format!("hobokit-{base}-r{revision}"));
        data["revision"] = json!(revision);
        for (stem, valid) in [
            (format!("{base}-r{revision}"), true),
            (edition::HOBOKIT_PRODUCT_VERSION.to_owned(), true),
            ("0.1.0".to_owned(), false),
        ] {
            data["asset"] = json!(format!("HoboKit-{stem}-{WINDOWS}"));
            let encoded = data.to_string().into_bytes();
            let sig = pair.sign(&rng, &encoded).unwrap();
            let result = companions_with_key(encoded, sig.as_ref(), &bytes, pair.public_key().as_ref());
            assert_eq!(result.is_ok(), valid);
        }
    }

    #[test]
    fn product_and_technical_versions_must_both_advance() {
        let mut data = manifest(b"package");
        let revision = edition::HOBOKIT_REVISION + 5;
        let base = edition::VERSION;
        data["revision"] = json!(revision);
        data["tag"] = json!(format!("hobokit-{base}-r{revision}"));
        let release = signed_manifest(data.to_string().into_bytes()).unwrap().unwrap();
        assert_eq!(release.version(), "65535.0.0");
        for product in [edition::HOBOKIT_PRODUCT_VERSION, "0.9.9"] {
            data["asset"] = json!(format!("HoboKit-{product}-{WINDOWS}"));
            assert_eq!(signed_manifest(data.to_string().into_bytes()).unwrap(), None);
        }
        data["asset"] = json!(format!("HoboKit-{base}-r{revision}-{WINDOWS}"));
        assert_eq!(signed_manifest(data.to_string().into_bytes()), Err(ReleaseError::Invalid));
    }

    #[test]
    fn linux_requires_its_own_signed_asset_and_matching_digest() {
        let bytes = b"fixture";
        let mut data = manifest(bytes);
        assert_eq!(signed_for(data.to_string().into_bytes(), LINUX), Err(ReleaseError::Invalid));
        data["asset"] = json!(data["asset"].as_str().unwrap().replace(WINDOWS, LINUX));
        let encoded = data.to_string().into_bytes();
        assert_eq!(signed_manifest(encoded.clone()), Err(ReleaseError::Invalid));
        let release = signed_for(encoded, LINUX).unwrap().unwrap();
        assert!(check_archive(bytes, &release).is_ok());
        assert_eq!(check_archive(b"changed", &release), Err(ReleaseError::Invalid));
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a packaged candidate and a private staging directory"]
    fn sign_and_verify_packaged_appimage() {
        use std::io::Write;
        let bytes = std::fs::read(std::env::var_os("HOBOKIT_CANDIDATE").unwrap()).unwrap();
        let mut data = manifest(&bytes);
        data["asset"] = json!(data["asset"].as_str().unwrap().replace(WINDOWS, LINUX));
        let release = signed_for(data.to_string().into_bytes(), LINUX).unwrap().unwrap();
        check_archive(&bytes, &release).unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("HOBOKIT_SMOKE").unwrap());
        std::fs::File::create_new(root.join("verified")).unwrap().write_all(&bytes).unwrap();
    }

    fn archive(entry: &str) -> Vec<u8> {
        let mut executable = vec![0; 90];
        executable[..2].copy_from_slice(b"MZ");
        executable[60..64].copy_from_slice(&64u32.to_le_bytes());
        executable[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        executable[88..90].copy_from_slice(b"\x0b\x02");
        let mut builder = zip::Builder::new((2026, 12, 24, 0, 0, 0));
        builder.add(ARCHIVE_EXE, &executable).unwrap();
        builder.add(entry, b"fixture").unwrap();
        builder.finish().unwrap()
    }

    #[test]
    fn signed_manifest_and_zip_are_checked_before_selection() {
        let bytes = archive("HoboKit/licenses/example.txt");
        let manifest = manifest(&bytes);
        let release = signed_manifest(manifest.to_string().into_bytes()).unwrap().unwrap();
        let program = executable(&bytes, &release).unwrap();
        assert_eq!(&program[..2], b"MZ");
        assert!(!windows_x64(b"MZfixture"));
        let mut tampered = bytes;
        tampered[0] = 0;
        assert_eq!(executable(&tampered, &release), Err(ReleaseError::Invalid));
        for (field, invalid) in [
            ("asset", json!("../HoboKit.exe")),
            ("revision", json!(0)),
            ("sha256", json!("a")),
            ("size", json!(ARCHIVE_LIMIT + 1)),
            ("unexpected", json!("unknown field")),
        ] {
            let mut manifest = manifest.clone();
            manifest[field] = invalid;
            assert_eq!(signed_manifest(manifest.to_string().into_bytes()), Err(ReleaseError::Invalid));
        }
        let mut current = manifest;
        let version = edition::VERSION;
        let revision = edition::HOBOKIT_REVISION;
        current["tag"] = json!(format!("hobokit-{version}-r{revision}"));
        current["revision"] = json!(revision);
        assert_eq!(signed_manifest(current.to_string().into_bytes()).unwrap(), None);
    }

    #[test]
    fn signed_archives_cannot_select_an_unsafe_or_ambiguous_path() {
        for name in ["HoboKit/../escape.exe", "C:/escape.exe", "HoboKit/HOBoKit.exe", "HoboKit/HoboKit.exe:other"] {
            let bytes = archive(name);
            let release = signed_manifest(manifest(&bytes).to_string().into_bytes()).unwrap().unwrap();
            assert_eq!(executable(&bytes, &release), Err(ReleaseError::Invalid), "{name}");
        }
    }

    #[test]
    fn redirects_stay_on_the_fork_and_its_release_asset_host() {
        let tag = "hobokit-5.13.2-r1";
        assert!(redirect(&format!("{DOWNLOAD}/{tag}/{MANIFEST}"), MANIFEST, |tag| tag_parts(tag).is_some()).is_some());
        assert!(
            redirect(&format!("/roadracer/VerseKit/releases/download/{tag}/{MANIFEST}"), MANIFEST, |tag| tag_parts(
                tag
            )
            .is_some())
            .is_some()
        );
        assert!(
            redirect(&format!("{CDN}/github-production-release-asset/42/abcd-ef?token=a%2Bb"), MANIFEST, |tag| {
                tag_parts(tag).is_some()
            })
            .is_some()
        );
        for url in [
            "https://release-assets.githubusercontent.com.evil/github-production-release-asset/42/a",
            "https://release-assets.githubusercontent.com@outside.invalid/github-production-release-asset/42/a", // privacy-ok: invalid URL in an allowlist test
            "https://release-assets.githubusercontent.com/github-production-release-asset/42/%2e%2e",
            "https://github.com/adsyde/HoboKit-Models/releases/download/hobokit-5.13.2-r1/hobokit-update.json",
            "https://github.com/Xharig/VerseKit/releases/download/hobokit-5.13.2-r1/hobokit-update.json",
            "https://github.com/roadracer/VerseKit/releases/download/hobokit-5.13.2-r1/other.zip",
            "//github.com/roadracer/VerseKit/releases/download/hobokit-5.13.2-r1/hobokit-update.json",
        ] {
            assert_eq!(redirect(url, MANIFEST, |tag| tag_parts(tag).is_some()), None, "{url}");
        }
    }
}
