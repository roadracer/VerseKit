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

//! The models of the holograms. The installer brings them; an update from a release without them fetches them once,
//! from the public HoboKit-Models repository. Which file it is and its sum stand in the program, whose own release is signed.
//!
//! The file: `HOLOS`, the version (one byte, 1), the length of the list (u32, little endian), the list as JSON
//! (`[["name", size], …]`), then the files one after the other. `tools/hobokit-release/models.py` makes it.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use ring::digest;
use serde::Deserialize;

use crate::{hobokit_release, hobosec, holo, paths::Host};

const DOWNLOAD: &str = "https://github.com/adsyde/HoboKit-Models/releases/download";
const HEAD: &[u8] = b"HOLOS\x01";
/// The name of the file that tells which models lie in a folder: their sum.
const MARK: &str = "models.txt";
/// One try at the download; what came until then is kept and the next try goes on from there.
const TRY: Duration = Duration::from_secs(600);
const TRIES: usize = 12;

/// The models this program shows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pack {
    tag: String,
    asset: String,
    size: u64,
    sha256: String,
}

fn pack() -> Option<Pack> {
    serde_json::from_str(include_str!("../hobokit-models.json")).ok().filter(|pack: &Pack| pack.size > 0)
}

static BUSY: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicBool = AtomicBool::new(false);
static CAME: AtomicU64 = AtomicU64::new(0);
/// Counts the packs that arrived while the program runs.
static ARRIVED: AtomicU64 = AtomicU64::new(0);

/// The share of the download that is here, while it runs.
pub fn progress() -> Option<f64> {
    if !BUSY.load(Ordering::Relaxed) {
        return None;
    }
    let all = pack()?.size;
    Some((CAME.load(Ordering::Relaxed) as f64 / all as f64).min(1.0))
}

/// How many times new models came since the start; whoever looked for one in vain looks again when this changes.
pub fn arrived() -> u64 {
    ARRIVED.load(Ordering::Relaxed)
}

/// Fetches the models, once for each start, when those of this program are not here. Returns at once; `done` is
/// called from the thread that did it.
pub fn want(done: impl FnOnce() + Send + 'static) {
    if ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(pack) = pack() else { return };
    let named = crate::envvars::process_var(crate::envvars::ENV_HOLO).is_some_and(|folder| !folder.is_empty());
    let folders = holo::folders();
    if named || hobosec::network_disabled(&Host::current()) || folders.iter().any(|folder| holds(folder, &pack)) {
        return;
    }
    let Some(folder) = folders.into_iter().find(|folder| writable(folder)) else { return };
    BUSY.store(true, Ordering::Relaxed);
    let started = std::thread::Builder::new().name("hobokit-models".into()).spawn(move || {
        if fetch(&pack, &folder).is_ok() {
            ARRIVED.fetch_add(1, Ordering::Relaxed);
        }
        BUSY.store(false, Ordering::Relaxed);
        done();
    });
    if started.is_err() {
        BUSY.store(false, Ordering::Relaxed);
    }
}

fn holds(folder: &Path, pack: &Pack) -> bool {
    fs::read_to_string(folder.join(MARK)).is_ok_and(|mark| mark.trim() == pack.sha256)
}

fn beside(folder: &Path, end: &str) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push(end);
    folder.with_file_name(name)
}

/// A folder can be made and changed beside `folder`.
fn writable(folder: &Path) -> bool {
    let probe = beside(folder, ".probe");
    let made = folder.parent().is_some_and(|parent| fs::create_dir_all(parent).is_ok()) && File::create(&probe).is_ok();
    let _gone = fs::remove_file(probe);
    made
}

fn fetch(pack: &Pack, folder: &Path) -> io::Result<()> {
    // The sum in the name: the rest of another pack is never continued.
    let part = beside(folder, &format!("-{}.part", &pack.sha256[..12]));
    let agent = hobosec::webpki_agent(TRY, true);
    for _ in 0..TRIES {
        let have = fs::metadata(&part).map_or(0, |data| data.len());
        CAME.store(have.min(pack.size), Ordering::Relaxed);
        if have >= pack.size {
            break;
        }
        if load(&agent, pack, &part, have).is_err() {
            std::thread::sleep(Duration::from_secs(10));
        }
    }
    let ended = check(&part, pack).and_then(|()| place(&part, pack, folder));
    // A whole file that is wrong is of no use for the next start.
    if ended.is_ok() || fs::metadata(&part).is_ok_and(|data| data.len() >= pack.size) {
        let _gone = fs::remove_file(&part);
    }
    ended
}

fn load(agent: &ureq::Agent, pack: &Pack, part: &Path, have: u64) -> io::Result<()> {
    let mut url = format!("{DOWNLOAD}/{}/{}", pack.tag, pack.asset);
    for _ in 0..=3 {
        let asked = agent.get(&url).header("Range", format!("bytes={have}-"));
        let mut answer = asked.call().map_err(io::Error::other)?;
        match answer.status().as_u16() {
            // Without the range the file comes from its start.
            code @ (200 | 206) => {
                let from = if code == 206 { have } else { 0 };
                let mut file = File::options().create(true).write(true).truncate(false).open(part)?;
                file.set_len(from)?;
                file.seek(SeekFrom::Start(from))?;
                CAME.store(from, Ordering::Relaxed);
                let mut body = answer.body_mut().as_reader().take(pack.size - from);
                let mut buffer = vec![0; 1 << 16];
                loop {
                    let count = body.read(&mut buffer)?;
                    if count == 0 {
                        return Ok(());
                    }
                    file.write_all(&buffer[..count])?;
                    CAME.fetch_add(count as u64, Ordering::Relaxed);
                }
            }
            301 | 302 | 303 | 307 | 308 => {
                let to = answer.headers().get("Location").and_then(|to| to.to_str().ok());
                url = to
                    .and_then(|to| hobokit_release::release_redirect(DOWNLOAD, to, &pack.asset, |tag| tag == pack.tag))
                    .ok_or_else(|| io::Error::other("a redirect to another place"))?;
            }
            code => return Err(io::Error::other(format!("status {code}"))),
        }
    }
    Err(io::Error::other("too many redirects"))
}

fn check(part: &Path, pack: &Pack) -> io::Result<()> {
    let mut file = File::open(part)?;
    if file.metadata()?.len() != pack.size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let mut sum = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0; 1 << 20];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        sum.update(&buffer[..count]);
    }
    let sum: String = sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if sum == pack.sha256 { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
}

/// A plain name of a model or of the table beside them.
fn plain(name: &str) -> bool {
    let known = name == "kit.json" || name.strip_suffix(".holo").is_some_and(|stem| !stem.is_empty());
    known
        && name.len() < 120
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// The folder of the models in a data folder.
pub const FOLDER: &str = "holo";

/// Whether the program laid the file `name` into [`FOLDER`].
pub fn owned(name: &str) -> bool {
    name == MARK || plain(name)
}

/// Whether `name` is the rest of a download that did not end, beside [`FOLDER`].
pub fn unfinished(name: &str) -> bool {
    let sum = name.strip_prefix(FOLDER).and_then(|rest| rest.strip_prefix('-')?.strip_suffix(".part"));
    sum.is_some_and(|sum| sum.len() == 12 && sum.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Lays the files of the pack into a new folder and puts it in the place of `folder`.
fn place(part: &Path, pack: &Pack, folder: &Path) -> io::Result<()> {
    let wrong = || io::Error::from(io::ErrorKind::InvalidData);
    let mut file = BufReader::new(File::open(part)?);
    let mut head = [0; HEAD.len() + 4];
    file.read_exact(&mut head)?;
    let long = u32::from_le_bytes(head[HEAD.len()..].try_into().map_err(|_| wrong())?);
    if &head[..HEAD.len()] != HEAD || long > 1 << 20 {
        return Err(wrong());
    }
    let mut list = vec![0; long as usize];
    file.read_exact(&mut list)?;
    let list: Vec<(String, u64)> = serde_json::from_slice(&list).map_err(|_| wrong())?;
    if !list.iter().all(|(name, _)| plain(name)) {
        return Err(wrong());
    }
    let (new, old) = (beside(folder, ".new"), beside(folder, ".old"));
    for rest in [&new, &old] {
        if rest.exists() {
            fs::remove_dir_all(rest)?;
        }
    }
    fs::create_dir_all(&new)?;
    for (name, size) in &list {
        let mut out = File::create(new.join(name))?;
        if io::copy(&mut (&mut file).take(*size), &mut out)? != *size {
            return Err(wrong());
        }
    }
    fs::write(new.join(MARK), &pack.sha256)?;
    if folder.exists() {
        fs::rename(folder, &old)?;
    }
    if let Err(error) = fs::rename(&new, folder) {
        let _back = fs::rename(&old, folder);
        return Err(error);
    }
    let _gone = fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, gone at its end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let folder = std::env::temp_dir().join(format!("hobokit-models-{name}-{}", crate::testdir::run_tag()));
            let _gone = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Scratch(folder)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _gone = fs::remove_dir_all(&self.0);
        }
    }

    fn packed(files: &[(&str, &[u8])]) -> Vec<u8> {
        let list: Vec<(&str, usize)> = files.iter().map(|(name, bytes)| (*name, bytes.len())).collect();
        let list = serde_json::to_vec(&list).unwrap();
        let mut out = [HEAD, &(list.len() as u32).to_le_bytes(), &list].concat();
        files.iter().for_each(|(_, bytes)| out.extend(*bytes));
        out
    }

    fn pack_of(bytes: &[u8]) -> Pack {
        let sha256 = hobokit_release::sha256(bytes);
        Pack { tag: "hobokit-models-1".into(), asset: "HoboKit-models-1.bin".into(), size: bytes.len() as u64, sha256 }
    }

    #[test]
    fn the_pack_of_this_program_is_named_like_one() {
        let written: Pack = serde_json::from_str(include_str!("../hobokit-models.json")).unwrap();
        assert!(written.tag.strip_prefix("hobokit-models-").is_some_and(|n| n.parse::<u32>().is_ok()));
        assert_eq!(written.asset, format!("HoboKit-{}.bin", written.tag.trim_start_matches("hobokit-")));
        assert!(written.sha256.len() == 64 && written.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    #[ignore = "downloads the complete public model pack"]
    fn public_pack_installs_in_an_empty_folder() {
        let root = Scratch::new("public");
        let folder = root.path().join("holo");
        let pack = pack().unwrap();
        fetch(&pack, &folder).unwrap();
        assert!(holds(&folder, &pack));
        let kit: serde_json::Value = serde_json::from_slice(&fs::read(folder.join("kit.json")).unwrap()).unwrap();
        let ships = kit["ships"].as_object().unwrap();
        assert!(!ships.is_empty());
        for model in ships.values() {
            assert!(folder.join(format!("{}.holo", model.as_str().unwrap())).metadata().unwrap().len() > 0);
        }
    }

    #[test]
    fn the_models_take_the_place_of_the_ones_before() {
        let root = Scratch::new("swap");
        let folder = root.path().join("holo");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("gone.holo"), b"old").unwrap();
        let bytes = packed(&[("kit.json", b"{}"), ("aegs_gladius.holo", b"ship")]);
        let part = root.path().join("part");
        fs::write(&part, &bytes).unwrap();
        let pack = pack_of(&bytes);
        assert!(!holds(&folder, &pack));
        check(&part, &pack).unwrap();
        place(&part, &pack, &folder).unwrap();
        assert!(holds(&folder, &pack) && !folder.join("gone.holo").exists());
        assert_eq!(fs::read(folder.join("aegs_gladius.holo")).unwrap(), b"ship");
        assert!(!root.path().join("holo.new").exists() && !root.path().join("holo.old").exists());
    }

    #[test]
    fn a_changed_pack_and_a_name_with_a_path_are_refused() {
        let root = Scratch::new("refused");
        let folder = root.path().join("holo");
        let part = root.path().join("part");
        let bytes = packed(&[("a.holo", b"ship")]);
        let pack = pack_of(&bytes);
        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        fs::write(&part, &changed).unwrap();
        assert!(check(&part, &pack).is_err());
        for name in ["../a.holo", "a/b.holo", "C:a.holo", "run.exe", ".holo", "a\\b.holo"] {
            let bytes = packed(&[(name, b"x")]);
            fs::write(&part, &bytes).unwrap();
            assert!(place(&part, &pack_of(&bytes), &folder).is_err(), "{name}");
            assert!(!folder.exists());
        }
    }
}
