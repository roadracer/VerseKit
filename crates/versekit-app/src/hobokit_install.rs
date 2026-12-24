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

//! The portable updater uses an old copy as the helper, waits for the application to exit
//! normally, and verifies the signed ZIP again before replacing its single executable.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use versekit_core::hobokit_release::{self as releases, Release, ReleaseError};
use versekit_core::{backup, edition, game_start, paths::Paths, update_run, update_swap};

const APPLY: &str = "--hobokit-apply-update";
const CLEANUP: &str = "--hobokit-cleanup-update";
const PROGRAM: &str = "HoboKit.exe";
const PREVIOUS: &str = "HoboKit.previous.exe";
const HELPER: &str = "HoboKit.update.exe";
const WORK_PREFIX: &str = ".hobokit-update-";
const MANIFEST: &str = "manifest";
const SIGNATURE: &str = "signature";
const ZIP: &str = "release.zip";
const NEXT: &str = "next.exe";
const BACKUP: &str = "backup.exe";
const NOTICE: &str = "HoboKit.update-status";
const LOCK: &str = ".hobokit-install.lock";
const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

pub(crate) fn available() -> bool {
    std::env::current_exe().ok().is_some_and(|path| is_program(&path))
}

fn is_program(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM))
}

fn plain(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.file_attributes() & REPARSE_POINT == 0
            && if directory { metadata.is_dir() } else { metadata.is_file() }
    })
}

fn replaceable(path: &Path) -> bool {
    plain(path, false) || fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(OPEN_REPARSE_POINT).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::other("expected regular file"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other("file limit"));
    }
    Ok(bytes)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn stage_name_is_valid(name: &str) -> bool {
    name.strip_prefix(WORK_PREFIX).is_some_and(|id| id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn install_lock(parent: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(parent.join(LOCK))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::other("expected regular lock file"));
    }
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

fn clean(stage: &Path) -> bool {
    if !plain(stage, true) {
        return true;
    }
    for name in [MANIFEST, SIGNATURE, ZIP, NEXT, BACKUP, HELPER] {
        let file = stage.join(name);
        if plain(&file, false) {
            let _ = fs::remove_file(file);
        }
    }
    fs::remove_dir(stage).is_ok()
}

fn game_closed() -> Result<(), ReleaseError> {
    (game_start::game_process() == Some(false)).then_some(()).ok_or(ReleaseError::GameRunning)
}

/// Called only after the user confirmed the displayed release. The main window
/// asks the overlay to close once the helper has started and goes down normally.
pub(crate) fn prepare(release: &Release) -> Result<(), ReleaseError> {
    game_closed()?;
    let current = std::env::current_exe().map_err(|_| ReleaseError::Install)?;
    if !is_program(&current) || !plain(&current, false) {
        return Err(ReleaseError::Install);
    }
    let target = current.canonicalize().map_err(|_| ReleaseError::Install)?;
    let parent = target.parent().ok_or(ReleaseError::Install)?;
    let bytes = releases::download(release)?;
    game_closed()?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| ReleaseError::Install)?.as_nanos();
    let stage = parent.join(format!("{WORK_PREFIX}{time:032x}{:08x}", std::process::id()));
    fs::create_dir(&stage).map_err(|_| ReleaseError::Install)?;
    let result = (|| {
        let (manifest, signature) = release.signed_bytes();
        write_new(&stage.join(MANIFEST), manifest)?;
        write_new(&stage.join(SIGNATURE), signature)?;
        write_new(&stage.join(ZIP), &bytes)?;
        let helper = stage.join(HELPER);
        write_new(&helper, &read_limited(&target, releases::ARCHIVE_LIMIT)?)?;
        Command::new(helper).arg(APPLY).creation_flags(update_run::DETACHED_FLAGS).spawn()?;
        Ok::<(), io::Error>(())
    })();
    if result.is_err() {
        clean(&stage);
    }
    result.map_err(|_| ReleaseError::Install)
}

fn wait_for_exit(target: &Path) -> Result<(), ReleaseError> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let rest = update_run::processes_of(target).ok_or(ReleaseError::Install)?;
        if rest.is_empty() {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(ReleaseError::Install);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn start(target: &Path, stage: &str) -> io::Result<std::process::Child> {
    Command::new(target)
        .arg(crate::REOPEN_MAIN_WINDOW)
        .args([CLEANUP, stage])
        .creation_flags(update_run::DETACHED_FLAGS)
        .spawn()
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Installed,
    Restored,
    RecoveryRequired,
}

fn replace(
    target: &Path,
    stage: &Path,
    old: &[u8],
    executable: &[u8],
    before_replace: impl FnOnce() -> Result<(), ReleaseError>,
    starts: impl FnOnce() -> bool,
) -> Result<Outcome, ReleaseError> {
    let previous = target.with_file_name(PREVIOUS);
    if !plain(target, false) || !replaceable(&previous) {
        return Err(ReleaseError::Install);
    }
    let next = stage.join(NEXT);
    let previous_staged = stage.join(BACKUP);
    write_new(&next, executable).map_err(|_| ReleaseError::Install)?;
    write_new(&previous_staged, old).map_err(|_| ReleaseError::Backup)?;
    before_replace()?;
    fs::rename(previous_staged, &previous).map_err(|_| ReleaseError::Backup)?;
    fs::rename(next, target).map_err(|_| ReleaseError::Install)?;
    if starts() {
        return Ok(Outcome::Installed);
    }
    Ok(if fs::rename(previous, target).is_ok() { Outcome::Restored } else { Outcome::RecoveryRequired })
}

fn apply(target: &Path, stage: &Path, helper: &Path, stage_name: &str) -> Result<Outcome, ReleaseError> {
    wait_for_exit(target)?;
    game_closed()?;
    let read = |file, limit| read_limited(&stage.join(file), limit).map_err(|_| ReleaseError::Invalid);
    let release = releases::verify(read(MANIFEST, releases::MANIFEST_LIMIT)?, &read(SIGNATURE, 64)?)?
        .ok_or(ReleaseError::Invalid)?;
    let executable = releases::executable(&read(ZIP, releases::ARCHIVE_LIMIT)?, &release)?;
    let old = read_limited(target, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)?;
    if read_limited(helper, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)? != old {
        return Err(ReleaseError::Install);
    }
    let paths = Paths::new(versekit_core::paths::Host::current());
    match backup::write_before_update(&paths, &edition::hobokit_version()) {
        Ok(_) | Err(backup::WriteError::Empty) => (),
        Err(backup::WriteError::Failed(_)) => return Err(ReleaseError::Backup),
    }
    replace(
        target,
        stage,
        &old,
        &executable,
        || {
            game_closed()?;
            if !update_run::processes_of(target).is_some_and(|pids| pids.is_empty())
                || read_limited(target, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)? != old
                || !plain(stage, true)
            {
                return Err(ReleaseError::Install);
            }
            Ok(())
        },
        || {
            start(target, stage_name).is_ok_and(|mut child| {
                update_swap::alive_after(&mut child, update_swap::ALIVE_WAIT, Duration::from_millis(100)).is_ok()
            })
        },
    )
}

/// Handle the helper before ordinary startup can touch the profile. No path is
/// accepted on the command line. The helper is an ordinary process of this user.
pub(crate) fn run_helper(args: &[String]) -> bool {
    if !args.iter().any(|arg| arg == APPLY) {
        return false;
    }
    if args != [APPLY] || crate::custom_home() || edition::IS_TEST_BUILD {
        return true;
    }
    let Some(helper) = std::env::current_exe().ok().filter(|path| path.file_name().is_some_and(|n| n == HELPER)) else {
        return true;
    };
    let Some(stage) = helper.parent().filter(|path| plain(path, true)) else { return true };
    let Some(stage_name) = stage.file_name().and_then(|name| name.to_str()).filter(|name| stage_name_is_valid(name))
    else {
        return true;
    };
    let Some(parent) = stage.parent().filter(|path| plain(path, true)) else { return true };
    let target = parent.join(PROGRAM);
    if !plain(&target, false) || !plain(&helper, false) {
        return true;
    }
    let locked = install_lock(parent);
    if locked.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock) {
        clean(stage);
        return true;
    }
    let applied = match locked.as_ref() {
        Ok(_) => apply(&target, stage, &helper, stage_name),
        Err(_) => Err(ReleaseError::Install),
    };
    let (notice, restart) = match applied {
        Ok(Outcome::Installed) => return true,
        Ok(Outcome::Restored) => ("h_update_restored", true),
        Ok(Outcome::RecoveryRequired) => ("h_update_recovery", false),
        Err(error) => (error_key(error), true),
    };
    let _ = write_new(&parent.join(NOTICE), notice.as_bytes());
    if !restart || start(&target, stage_name).is_err() {
        let paths = Paths::new(versekit_core::paths::Host::current());
        let lang = versekit_core::language::choice_of(&paths.settings());
        versekit_core::language::set_language(lang);
        versekit_overlay::tell_with_title("HoboKit", &versekit_core::language::t(notice));
    }
    true
}

fn error_key(error: ReleaseError) -> &'static str {
    match error {
        ReleaseError::Network => "h_update_unavailable",
        ReleaseError::Invalid => "h_update_invalid",
        ReleaseError::GameRunning => "h_update_close_game",
        ReleaseError::Backup => "h_update_backup_failed",
        ReleaseError::Install => "h_update_failed",
    }
}

pub(crate) fn cleanup_after_start(args: &mut Vec<String>) {
    let Some(index) = args.iter().position(|arg| arg == CLEANUP) else { return };
    args.remove(index);
    let Some(name) = args.get(index).filter(|name| stage_name_is_valid(name)).cloned() else { return };
    args.remove(index);
    let Some(target) = std::env::current_exe().ok().filter(|path| is_program(path)) else { return };
    let Some(parent) = target.parent() else { return };
    let stage = parent.join(name);
    std::thread::spawn(move || {
        for _ in 0..30 {
            if clean(&stage) {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

pub(crate) fn take_notice() -> Option<String> {
    let target = std::env::current_exe().ok().filter(|path| is_program(path))?;
    let notice = target.with_file_name(NOTICE);
    let key = String::from_utf8(read_limited(&notice, 64).ok()?).ok()?;
    fs::remove_file(notice).ok()?;
    [
        "h_update_restored",
        "h_update_recovery",
        "h_update_unavailable",
        "h_update_invalid",
        "h_update_close_game",
        "h_update_backup_failed",
        "h_update_failed",
    ]
    .contains(&key.as_str())
    .then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_gate_prevents_replacement_and_startup_failure_restores_prior_exe() {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-update-{}", versekit_core::testdir::run_tag()));
        let stage = root.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let target = root.join(PROGRAM);
        fs::write(&target, b"old").unwrap();
        let other = root.join("Notes.txt");
        fs::write(&other, b"kept").unwrap();

        assert_eq!(
            replace(&target, &stage, b"old", b"new", || Err(ReleaseError::GameRunning), || panic!("never start")),
            Err(ReleaseError::GameRunning),
        );
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(clean(&stage));
        fs::create_dir(&stage).unwrap();
        assert_eq!(
            replace(
                &target,
                &stage,
                b"old",
                b"new",
                || Ok(()),
                || {
                    assert_eq!(fs::read(&target).unwrap(), b"new");
                    assert_eq!(fs::read(root.join(PREVIOUS)).unwrap(), b"old");
                    false
                }
            ),
            Ok(Outcome::Restored),
        );
        assert_eq!(fs::read(target).unwrap(), b"old");
        assert_eq!(fs::read(other).unwrap(), b"kept");
    }

    #[test]
    fn successful_update_retains_the_previous_executable() {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-success-{}", versekit_core::testdir::run_tag()));
        let stage = root.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let target = root.join(PROGRAM);
        fs::write(&target, b"old").unwrap();
        assert_eq!(replace(&target, &stage, b"old", b"new", || Ok(()), || true), Ok(Outcome::Installed));
        assert_eq!(fs::read(target).unwrap(), b"new");
        assert_eq!(fs::read(root.join(PREVIOUS)).unwrap(), b"old");
        let lock = install_lock(&root).unwrap();
        assert!(install_lock(&root).is_err());
        drop(lock);
        assert!(install_lock(&root).is_ok());
    }
}
