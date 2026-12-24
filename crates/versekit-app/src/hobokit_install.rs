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

//! The portable updater verifies and checks the candidate on a contained profile before switching
//! executables. Only the committed version starts normally on the user's data.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use versekit_core::hobokit_release::{self as releases, Release, ReleaseError};
use versekit_core::{backup, edition, game_start, paths, update_run, writeguard};

const APPLY: &str = "--hobokit-apply-update";
const CLEANUP: &str = "--hobokit-cleanup-update";
const CHECK: &str = "--hobokit-check-update";
const CHECK_ARGS: [&str; 2] = [CHECK, "--daten"];
const CHECK_PASSED: i32 = 73;
const PROGRAM: &str = "HoboKit.exe";
const PREVIOUS: &str = "HoboKit.previous.exe";
const HELPER: &str = "HoboKit.update.exe";
const WORK_PREFIX: &str = ".hobokit-update-";
const MANIFEST: &str = "manifest";
const SIGNATURE: &str = "signature";
const ZIP: &str = "release.zip";
const NEXT: &str = "next.exe";
const BACKUP: &str = "backup.exe";
const CHECK_HOME: &str = "check-profile";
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
    let check_home = stage.join(CHECK_HOME);
    if plain(&check_home, true) {
        let _ = fs::remove_dir_all(check_home);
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
    CheckFailed,
    Restored,
    RecoveryRequired,
}

/// Run the candidate on a fresh, contained profile before it becomes the installed executable.
/// A successful exit must come from the dedicated check in the candidate.
fn check_candidate(candidate: &Path) -> bool {
    let Some(stage) = candidate.parent() else { return false };
    let home = stage.join(CHECK_HOME);
    if fs::create_dir(&home).is_err() {
        return false;
    }
    let Ok(mut child) = Command::new(candidate)
        // A build without this protocol rejects the missing value for --daten before normal startup.
        .args(CHECK_ARGS)
        .env(paths::ENV_TEST_MACHINE, &home)
        .env_remove(paths::ENV_INSTALL_DIR)
        .env_remove(versekit_core::envvars::ENV_HOME)
        .creation_flags(update_run::DETACHED_FLAGS)
        .spawn()
    else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => return status.code() == Some(CHECK_PASSED),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    false
}

/// This switch runs ahead of diagnostics, migrations and autostart. Both the storage pointer and the
/// settings used by the check belong to the disposable profile.
pub(crate) fn check_on_start(args: &[String]) {
    if !args.iter().any(|arg| arg == CHECK) {
        return;
    }
    let passed = args == CHECK_ARGS
        && std::env::current_exe().ok().is_some_and(|candidate| {
            candidate.file_name().is_some_and(|name| name == NEXT)
                && candidate.parent().is_some_and(|stage| {
                    stage.file_name().and_then(|name| name.to_str()).is_some_and(stage_name_is_valid)
                        && plain(stage, true)
                        && check_profile(&stage.join(CHECK_HOME))
                })
        });
    std::process::exit(if passed { CHECK_PASSED } else { 1 });
}

fn check_profile(home: &Path) -> bool {
    let Some(root) = home.to_str().filter(|_| plain(home, true)) else { return false };
    if !fs::read_dir(home).is_ok_and(|mut entries| entries.next().is_none()) {
        return false;
    }
    writeguard::deny(true);
    writeguard::allow_under(Some(root));
    let Some(profile) = paths::Paths::for_copy(paths::Host::current().contained(root).with_drives(&[]), root) else {
        return false;
    };
    profile.set_setting("hobokit_update_check", versekit_core::jsonio::Value::Bool(true))
        && profile.setting_bool("hobokit_update_check", false)
}

fn replace(
    target: &Path,
    stage: &Path,
    old: &[u8],
    executable: &[u8],
    before_replace: impl FnOnce() -> Result<(), ReleaseError>,
    check: impl FnOnce(&Path) -> bool,
) -> Result<Outcome, ReleaseError> {
    let previous = target.with_file_name(PREVIOUS);
    if !plain(target, false) || !replaceable(&previous) {
        return Err(ReleaseError::Install);
    }
    let next = stage.join(NEXT);
    let previous_staged = stage.join(BACKUP);
    write_new(&next, executable).map_err(|_| ReleaseError::Install)?;
    write_new(&previous_staged, old).map_err(|_| ReleaseError::Backup)?;
    if !check(&next) {
        return Ok(Outcome::CheckFailed);
    }
    before_replace()?;
    if read_limited(&next, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)? != executable {
        return Err(ReleaseError::Install);
    }
    fs::rename(next, target).map_err(|_| ReleaseError::Install)?;
    if fs::rename(&previous_staged, &previous).is_ok() {
        return Ok(Outcome::Installed);
    }
    // Keep the older rollback file if replacing it failed. Only the staged copy belongs to this update.
    Ok(if fs::rename(previous_staged, target).is_ok() { Outcome::Restored } else { Outcome::RecoveryRequired })
}

fn apply(target: &Path, stage: &Path, helper: &Path) -> Result<Outcome, ReleaseError> {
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
    let _profile = edition::claim_for_update().map_err(|_| ReleaseError::Backup)?;
    replace(
        target,
        stage,
        &old,
        &executable,
        || {
            game_closed()?;
            let paths = paths::Paths::new(paths::Host::current());
            match backup::write_before_hobokit_update(&paths, &edition::hobokit_version()) {
                Ok(_) | Err(backup::WriteError::Empty) => (),
                Err(backup::WriteError::Failed(_)) => return Err(ReleaseError::Backup),
            }
            game_closed()?;
            if !update_run::processes_of(target).is_some_and(|pids| pids.is_empty())
                || read_limited(target, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)? != old
                || !plain(stage, true)
            {
                return Err(ReleaseError::Install);
            }
            Ok(())
        },
        check_candidate,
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
        return true;
    }
    let applied = match locked.as_ref() {
        Ok(_) => apply(&target, stage, &helper),
        Err(_) => Err(ReleaseError::Install),
    };
    let (notice, restart) = match applied {
        Ok(Outcome::Installed) => {
            if start(&target, stage_name).is_err() {
                tell("h_update_restart_failed");
            }
            return true;
        }
        Ok(Outcome::CheckFailed) => ("h_update_check_failed", true),
        Ok(Outcome::Restored) => ("h_update_restored", true),
        Ok(Outcome::RecoveryRequired) => ("h_update_recovery", false),
        Err(error) => (error_key(error), true),
    };
    let _ = write_new(&parent.join(NOTICE), notice.as_bytes());
    if !restart || start(&target, stage_name).is_err() {
        tell(notice);
    }
    true
}

fn tell(notice: &str) {
    writeguard::deny(true);
    writeguard::allow_under(None);
    let paths = paths::Paths::new(paths::Host::current());
    let lang = versekit_core::language::choice_of(&paths.settings());
    versekit_core::language::set_language(lang);
    versekit_overlay::tell_with_title("HoboKit", &versekit_core::language::t(notice));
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
            if let Some(parent) = stage.parent()
                && let Ok(_lock) = install_lock(parent)
                && clean(&stage)
            {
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
        "h_update_check_failed",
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
    fn game_gate_and_failed_candidate_leave_installed_exe_and_profile_unchanged() {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-update-{}", versekit_core::testdir::run_tag()));
        let stage = root.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let target = root.join(PROGRAM);
        fs::write(&target, b"old").unwrap();
        let profile = root.join("profile.json");
        fs::write(&profile, b"old data").unwrap();
        let previous = root.join(PREVIOUS);
        fs::write(&previous, b"older").unwrap();

        assert_eq!(
            replace(&target, &stage, b"old", b"new", || Err(ReleaseError::GameRunning), |_| true),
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
                || panic!("never back up or install after a failed check"),
                |candidate| {
                    assert_eq!(fs::read(candidate).unwrap(), b"new");
                    assert_eq!(fs::read(&target).unwrap(), b"old");
                    let copy = stage.join(CHECK_HOME);
                    fs::create_dir(&copy).unwrap();
                    assert!(check_profile(&copy));
                    false
                }
            ),
            Ok(Outcome::CheckFailed),
        );
        assert_eq!(fs::read(target).unwrap(), b"old");
        assert_eq!(fs::read(previous).unwrap(), b"older");
        assert_eq!(fs::read(profile).unwrap(), b"old data");
        assert!(clean(&stage));
    }

    #[test]
    fn a_failed_swap_keeps_the_older_rollback_file() {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-swap-{}", versekit_core::testdir::run_tag()));
        let stage = root.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let target = root.join(PROGRAM);
        let previous = root.join(PREVIOUS);
        fs::write(&target, b"old").unwrap();
        fs::write(&previous, b"older").unwrap();

        // Windows opens allow reading and deny deleting/renaming these files.
        let hold = |path| OpenOptions::new().read(true).share_mode(1).open(path).unwrap();
        let target_handle = hold(&target);
        assert_eq!(replace(&target, &stage, b"old", b"new", || Ok(()), |_| true), Err(ReleaseError::Install),);
        drop(target_handle);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&previous).unwrap(), b"older");

        assert!(clean(&stage));
        fs::create_dir(&stage).unwrap();
        let previous_handle = hold(&previous);
        assert_eq!(replace(&target, &stage, b"old", b"new", || Ok(()), |_| true), Ok(Outcome::Restored));
        drop(previous_handle);
        assert_eq!(fs::read(target).unwrap(), b"old");
        assert_eq!(fs::read(previous).unwrap(), b"older");
    }

    #[test]
    fn successful_update_retains_the_previous_executable() {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-success-{}", versekit_core::testdir::run_tag()));
        let stage = root.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let target = root.join(PROGRAM);
        fs::write(&target, b"old").unwrap();
        assert_eq!(replace(&target, &stage, b"old", b"new", || Ok(()), |_| true), Ok(Outcome::Installed));
        assert_eq!(fs::read(target).unwrap(), b"new");
        assert_eq!(fs::read(root.join(PREVIOUS)).unwrap(), b"old");
        let lock = install_lock(&root).unwrap();
        assert!(install_lock(&root).is_err());
        drop(lock);
        assert!(install_lock(&root).is_ok());
    }
}
