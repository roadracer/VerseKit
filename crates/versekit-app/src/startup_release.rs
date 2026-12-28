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

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use versekit_core::hobokit_release::{self, Release, ReleaseError};

type Checked = Result<Option<Release>, ReleaseError>;
const PREFIX: &str = "--hobokit-check=";

pub fn supported() -> bool {
    !cfg!(test)
        && !versekit_core::edition::IS_TEST_BUILD
        && cfg!(all(any(windows, target_os = "linux"), target_arch = "x86_64"))
}

pub struct Session(PathBuf);

pub fn new_id() -> Option<u128> {
    Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos())
}

pub fn argument(id: u128) -> String {
    format!("{PREFIX}{id}")
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn path(id: u128) -> PathBuf {
    std::env::temp_dir().join(format!("hobokit-check-{id}"))
}

/// The window is a separate process. Hold the lock until the entire signed response is available.
pub fn start(args: &mut Vec<String>, inherited: Option<u128>, check: fn() -> Checked) -> Option<Session> {
    let id = inherited.or_else(new_id)?;
    let target = path(id);
    let mut file = match File::create_new(&target) {
        Ok(file) => file,
        Err(_) => {
            std::thread::spawn(check);
            return None;
        }
    };
    let session = Session(target);
    if file.lock().is_err() {
        std::thread::spawn(check);
        return None;
    }
    args.push(argument(id));
    std::thread::spawn(move || {
        let bytes = match check() {
            Ok(Some(release)) => {
                let (manifest, signature) = release.signed_bytes();
                [signature.as_slice(), manifest].concat()
            }
            Ok(None) => vec![0],
            Err(ReleaseError::Invalid) => vec![1],
            Err(_) => vec![2],
        };
        let _ = file.write_all(&bytes);
    });
    Some(session)
}

pub fn session(args: &[String]) -> Option<u128> {
    args.iter().find_map(|arg| arg.strip_prefix(PREFIX)?.parse().ok())
}

/// Only the assistant can arrive before the overlay has created and locked the file.
pub fn after_setup(id: u128) -> Checked {
    for _ in 0..200 {
        if std::fs::metadata(path(id)).is_ok_and(|info| info.len() > 0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    read(id)
}

pub fn read(id: u128) -> Checked {
    let file = File::open(path(id)).map_err(|_| ReleaseError::Network)?;
    file.lock_shared().map_err(|_| ReleaseError::Network)?;
    let mut bytes = Vec::new();
    file.take((hobokit_release::MANIFEST_LIMIT + 65) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| ReleaseError::Network)?;
    match bytes.as_slice() {
        [0] => Ok(None),
        [1] => Err(ReleaseError::Invalid),
        [2] => Err(ReleaseError::Network),
        data if data.len() > 64 => hobokit_release::verify(data[64..].to_vec(), &data[..64]),
        _ => Err(ReleaseError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_release_is_shared_by_reopened_windows() {
        let mut args = Vec::new();
        let _guard = start(&mut args, None, || Ok(None)).unwrap();

        let id = session(&args).unwrap();
        assert_eq!(read(id), Ok(None));
        assert_eq!(read(id), Ok(None));
        assert_eq!(session(&[]), None);
    }

    #[test]
    fn startup_release_survives_assistant_handover() {
        let id = new_id().unwrap();
        let args = [argument(id)];
        let assistant = std::thread::spawn(move || after_setup(id));
        let mut windows = Vec::new();
        let overlay = start(&mut windows, session(&args), || Err(ReleaseError::Invalid)).unwrap();
        assert_eq!(session(&windows), Some(id));
        assert_eq!(assistant.join().unwrap(), Err(ReleaseError::Invalid));
        assert_eq!(read(session(&windows).unwrap()), Err(ReleaseError::Invalid));
        drop(overlay);
        assert!(!path(id).exists());
    }
}
