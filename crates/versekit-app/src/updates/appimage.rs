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

//! Install a signed HoboKit AppImage in place. Never replace a package manager's install.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
#[cfg(target_os = "linux")]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use versekit_core::hobokit_release::{self, Release, ReleaseError};

#[cfg(target_os = "linux")]
fn target() -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let path = std::path::PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mount = std::path::PathBuf::from(std::env::var_os("APPDIR")?);
    let name = path.file_name()?.to_str()?;
    let uid = fs::metadata("/proc/self").ok()?.uid();
    let meta = path.symlink_metadata().ok()?;
    let parent = path.parent()?.metadata().ok()?;
    (uid != 0
        && meta.uid() == uid
        && parent.uid() == uid
        && parent.mode() & 0o022 == 0
        && meta.is_file()
        && meta.mode() & 0o022 == 0
        && meta.mode() & 0o100 != 0
        && path.is_absolute()
        && path.canonicalize().ok()? == path
        && name.starts_with("HoboKit")
        && name.ends_with(".AppImage")
        && std::env::current_exe().ok()? == mount.join("usr/bin/versekit").canonicalize().ok()?)
    .then_some(path)
}

#[cfg(target_os = "linux")]
use std::os::unix::fs::MetadataExt;

#[cfg(target_os = "linux")]
static ORIGINAL: std::sync::OnceLock<File> = std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
static PENDING: std::sync::Mutex<Option<Pending>> = std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
struct Pending {
    _lock: File,
    path: std::path::PathBuf,
    bytes: Vec<u8>,
    stamp: u128,
}

#[cfg(target_os = "linux")]
pub(crate) fn available() -> bool {
    let Some(path) = target() else { return false };
    let Ok(file) = File::open(path) else { return false };
    ORIGINAL.set(file).is_ok()
}

#[cfg(target_os = "linux")]
fn unchanged(path: &Path) -> bool {
    let Some(old) = ORIGINAL.get().and_then(|f| f.metadata().ok()) else { return false };
    target().as_deref() == Some(path) && path.metadata().is_ok_and(|m| (m.dev(), m.ino()) == (old.dev(), old.ino()))
}

#[cfg(target_os = "linux")]
pub(crate) fn prepare(release: &Release) -> Result<(), ReleaseError> {
    prepare_with(|| hobokit_release::download(release))
}

#[cfg(target_os = "linux")]
fn prepare_with(download: impl FnOnce() -> Result<Vec<u8>, ReleaseError>) -> Result<(), ReleaseError> {
    use versekit_core::{
        backup, edition, game_start,
        paths::{Host, Paths},
    };
    let path = target().ok_or(ReleaseError::Install)?;
    // The parent inode stays locked across both renames, including during startup and rollback.
    let lock = File::open(path.parent().ok_or(ReleaseError::Install)?).map_err(|_| ReleaseError::Install)?;
    lock.try_lock().map_err(|_| ReleaseError::Install)?;
    if !unchanged(&path) {
        return Err(ReleaseError::Install);
    }
    let closed = || (game_start::game_process() == Some(false)).then_some(()).ok_or(ReleaseError::GameRunning);
    closed()?;
    let bytes = download()?;
    closed()?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| ReleaseError::Install)?.as_nanos();
    match backup::write_before_appimage(&Paths::new(Host::current()), &edition::hobokit_version(), stamp) {
        Ok(_) | Err(backup::WriteError::Empty) => (),
        Err(_) => return Err(ReleaseError::Backup),
    }
    closed()?;
    if !unchanged(&path) {
        return Err(ReleaseError::Install);
    }
    *PENDING.lock().map_err(|_| ReleaseError::Install)? = Some(Pending { _lock: lock, path, bytes, stamp });
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn finish() {
    use versekit_core::{
        errors, update_swap,
        window_signal::{self, Role},
    };
    let Some(pending) = PENDING.lock().ok().and_then(|mut slot| slot.take()) else { return };
    let path = &pending.path;
    let result = (|| {
        window_signal::release_main_for_update()?;
        for _ in 0..200 {
            if window_signal::find(Role::Overlay).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if window_signal::find(Role::Overlay).is_some() {
            return Err(io::Error::other("previous overlay still running"));
        }
        if !unchanged(path) {
            return Err(io::Error::other("installed image changed"));
        }
        if versekit_core::game_start::game_process() != Some(false) {
            return Err(io::Error::other("game is running or cannot be checked"));
        }
        replace(path, &pending.bytes, pending.stamp, || {
            update_swap::restart_verified(path, std::time::Duration::from_secs(60)).map(|child| child.is_some())
        })
    })();
    if let Err(error) = result {
        errors::record("appimage.install", &error);
        if unchanged(path)
            && window_signal::find(Role::Overlay).is_none()
            && let Err(error) = super::start_new(path)
        {
            errors::record("appimage.restore", &error);
        }
        versekit_overlay::tell_with_title(
            versekit_core::edition::HOBOKIT_NAME,
            &versekit_core::language::t("h_update_failed"),
        );
    }
}

fn hobokit_digest(path: &Path) -> io::Result<String> {
    use std::io::Read;
    use versekit_core::hobokit_release::{ARCHIVE_LIMIT, sha256};
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("expected regular image"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(ARCHIVE_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > ARCHIVE_LIMIT {
        return Err(io::Error::other("unexpected image size"));
    }
    Ok(sha256(&bytes))
}

fn replace(path: &Path, bytes: &[u8], stamp: u128, start: impl FnOnce() -> io::Result<bool>) -> io::Result<()> {
    let stage = path.with_file_name(format!(".hobokit-{stamp}.new"));
    let old = path.with_file_name(format!("{}.{}.previous", path.file_name().unwrap().to_string_lossy(), stamp));
    let mut file = File::create_new(&stage)?;
    let result = (|| {
        file.write_all(bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        file.sync_all()?;
        drop(file);
        if fs::read(&stage)? != bytes {
            return Err(io::Error::other("AppImage changed on disk"));
        }
        #[cfg(target_os = "linux")]
        if (!cfg!(test) || ORIGINAL.get().is_some()) && !unchanged(path) {
            return Err(io::Error::other("AppImage changed before swap"));
        }
        let previous = hobokit_digest(path)?;
        fs::hard_link(path, &old)?;
        if let Err(error) = fs::rename(&stage, path) {
            let _ = fs::remove_file(&old);
            return Err(error);
        }
        if fs::read(path)? != bytes {
            return Err(io::Error::other("AppImage changed after swap"));
        }
        if !start()? {
            if fs::read(path)? != bytes {
                return Err(io::Error::other("AppImage changed during launch"));
            }
            if hobokit_digest(&old)? != previous {
                return Err(io::Error::other("rollback image changed during launch"));
            }
            fs::rename(old, path)?;
            return Err(io::Error::other("AppImage failed to start"));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

#[test]
fn failed_launch_restores_the_original_and_success_keeps_a_runnable_backup() {
    let dir = std::env::temp_dir().join(format!("hobokit-appimage-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("HoboKit.AppImage");
    fs::write(&path, b"old").unwrap();
    assert!(replace(&path, b"new", 1, || Ok(false)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(dir.read_dir().unwrap().count(), 1);
    replace(&path, b"new", 1, || Ok(fs::read(&path).unwrap() == b"new")).unwrap();
    let old = dir.read_dir().unwrap().flatten().find(|f| f.path() != path).unwrap();
    assert_eq!(fs::read(old.path()).unwrap(), b"old");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the verified candidate, an isolated profile and Xvfb"]
fn install_verified_appimage_and_recover_after_timeout() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    use versekit_core::{
        backup,
        jsonio::Value,
        overlay,
        paths::{Host, Paths, subfolder},
        setup, update_swap,
        window_signal::{self, Role},
    };

    let root = std::path::PathBuf::from(std::env::var_os("HOBOKIT_SMOKE").unwrap());
    let home = std::env::var("VERSEKIT_HOME").unwrap();
    assert_eq!(Path::new(&home), root.join("profile"));
    assert_eq!(std::env::var("VERSEKIT_NO_NET").unwrap(), "1");
    let paths = Paths::new(Host::current());
    assert!(Path::new(&paths.settings_file()).starts_with(&home));
    assert!(setup::go_on_without_game(&paths) && setup::finish(&paths));
    assert!(paths.set_setting(overlay::keys::MAIN_AT_START, Value::Bool(false)));
    assert!(!setup::needed(&paths));
    window_signal::bind(&window_signal::key_for(None, Some(&home)));
    assert!(window_signal::find(Role::Overlay).is_none());
    let bytes = fs::read(root.join("verified")).unwrap();
    let path = root.join("HoboKit.AppImage");
    let old = b"#!/bin/sh\nexit 0\n";
    File::create_new(&path).unwrap().write_all(old).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(available());
    assert_eq!(target().as_ref(), Some(&path));
    let saved = root.join("original");
    fs::rename(&path, &saved).unwrap();
    fs::copy(&saved, &path).unwrap();
    assert_eq!(prepare_with(|| panic!("changed inode")), Err(ReleaseError::Install));
    fs::rename(saved, &path).unwrap();
    let prepare_fixture = || {
        prepare_with(|| Ok(bytes.clone())).unwrap();
        let pending = PENDING.lock().unwrap().take().unwrap();
        assert_eq!(pending.path, path);
        assert!(File::open(&root).unwrap().try_lock().is_err());
        let folder = backup::BEFORE_UPDATE_FOLDER;
        let archive =
            Path::new(&home).join(subfolder(folder)).join(folder).join(format!("hobokit-update-{}.zip", pending.stamp));
        assert!(archive.metadata().unwrap().len() > 0);
        pending
    };

    let first = prepare_fixture();
    let failed = replace(&path, &first.bytes, first.stamp, || {
        update_swap::restart_verified(&path, Duration::ZERO).map(|child| child.is_some())
    });
    assert_eq!(failed.unwrap_err().to_string(), "AppImage failed to start");
    assert!(unchanged(&path));
    assert_eq!(fs::read(&path).unwrap(), old);
    assert!(std::process::Command::new(&path).status().unwrap().success());
    assert!(!root.join(format!("HoboKit.AppImage.{}.previous", first.stamp)).exists());
    drop(first);

    let second = prepare_fixture();
    let mut runtime = None;
    replace(&path, &second.bytes, second.stamp, || {
        runtime = update_swap::restart_verified(&path, Duration::from_secs(60))?;
        Ok(runtime.is_some())
    })
    .unwrap();
    let mut runtime = runtime.unwrap();
    assert!(window_signal::close_window(window_signal::find(Role::Overlay).unwrap()));
    for _ in 0..200 {
        if runtime.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let status = runtime.try_wait().unwrap().expect("AppImage did not exit after closing the overlay");
    assert!(status.success(), "AppImage exited with {status}");
    assert!(window_signal::find(Role::Overlay).is_none());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let previous = root.join(format!("HoboKit.AppImage.{}.previous", second.stamp));
    assert_eq!(previous.metadata().unwrap().ino(), ORIGINAL.get().unwrap().metadata().unwrap().ino());
    assert_eq!(fs::read(previous).unwrap(), old);
}
