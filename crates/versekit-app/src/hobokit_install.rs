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
use std::io::{self, Read, Seek, Write};
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use versekit_core::hobokit_release::{self as releases, Release, ReleaseError};
use versekit_core::{backup, edition, game_start, paths, update_run, writeguard};
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileRenameInfo, SetFileInformationByHandle,
};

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
const ROLLBACK: &str = "rollback";
const ROLLBACK_PREFIX: &str = "HoboKit.rollback-";
const SNAPSHOT: &str = "HoboKit.data-archive.txt";
const CHECK_HOME: &str = "check-profile";
const NOTICE: &str = "HoboKit.update-status";
const LOCK: &str = ".hobokit-install.lock";
const REPARSE_POINT: u32 = 0x400;

struct RunningExecutable {
    target: PathBuf,
    file: Mutex<File>,
}

static RUNNING: OnceLock<Option<RunningExecutable>> = OnceLock::new();

/// Keep the running application's source pinned from startup, before an update can be requested.
pub(crate) fn hold_running_executable(expected: Option<&str>) {
    RUNNING.get_or_init(|| {
        let current = std::env::current_exe().ok().filter(|path| is_program(path))?;
        let target = current.canonicalize().ok().filter(|path| is_program(path))?;
        let _dirs = pin_directories(target.parent()?, None).ok()?;
        // A restart can reach this point before its helper has closed the handle used for the rename.
        let until = Instant::now() + Duration::from_secs(1);
        let file = loop {
            match pinned(&target, false, false) {
                Ok(file) => break file,
                Err(error) if error.raw_os_error() == Some(32) && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => return None,
            }
        };
        if let Some(expected) = expected
            && releases::sha256(&read_at_most(&file, releases::ARCHIVE_LIMIT).ok()?) != expected
        {
            return None;
        }
        Some(RunningExecutable { target, file: Mutex::new(file) })
    });
}

pub(crate) fn available() -> bool {
    RUNNING.get().is_some_and(Option::is_some)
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

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    read_at_most(&pinned(path, false, false)?, limit)
}

fn read_at_most(file: &File, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other("file limit"));
    }
    Ok(bytes)
}

/// No other handle can write or delete this file or directory while the handle lives.
fn pinned(path: &Path, directory: bool, rename: bool) -> io::Result<File> {
    open_pinned(path, directory, rename, FILE_SHARE_READ)
}

fn open_pinned(path: &Path, directory: bool, rename: bool, share: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | if rename { DELETE } else { 0 })
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | if directory { FILE_FLAG_BACKUP_SEMANTICS } else { 0 })
        .open(path)?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & REPARSE_POINT != 0
        || !(if directory { metadata.is_dir() } else { metadata.is_file() })
    {
        return Err(io::Error::other("expected a regular file or directory"));
    }
    Ok(file)
}

/// Pin from the drive root down, so each subsequent open traverses only directories already protected.
fn pin_directories(directory: &Path, rename_destination: Option<&Path>) -> io::Result<Vec<File>> {
    if !directory.is_absolute()
        || !matches!(directory.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        return Err(io::Error::other("expected a local drive path"));
    }
    let mut ancestors: Vec<_> = directory.ancestors().filter(|path| path.has_root()).collect();
    ancestors.reverse();
    ancestors
        .into_iter()
        .map(|dir| {
            // Windows opens a rename destination for FILE_ADD_FILE. Its pinned stage child keeps the
            // directory nonempty, and Windows cannot set a reparse point on a nonempty directory.
            let share = FILE_SHARE_READ | if Some(dir) == rename_destination { FILE_SHARE_WRITE } else { 0 };
            open_pinned(dir, true, false, share)
        })
        .collect()
}

fn verified_file(path: &Path, expected: &[u8], rename: bool) -> io::Result<File> {
    let file = pinned(path, false, rename)?;
    if read_at_most(&file, expected.len())? != expected {
        return Err(io::Error::other("staged file differs from the verified bytes"));
    }
    Ok(file)
}

fn verified_installed(path: &Path, digest: &str) -> io::Result<(File, Vec<u8>)> {
    let file = pinned(path, false, false)?;
    let bytes = read_at_most(&file, releases::ARCHIVE_LIMIT)?;
    if releases::sha256(&bytes) != digest {
        return Err(io::Error::other("the installed executable has changed"));
    }
    Ok((file, bytes))
}

/// Rename the open object itself. No pathname lookup of the source occurs during the commit.
fn rename_pinned(file: &File, destination: &Path, replace: bool) -> io::Result<()> {
    let name: Vec<_> = destination.as_os_str().encode_wide().chain([0]).collect();
    let name_offset = offset_of!(FILE_RENAME_INFO, FileName);
    let size = (name_offset + name.len() * size_of::<u16>()).max(size_of::<FILE_RENAME_INFO>());
    let mut buffer = vec![0_u64; size.div_ceil(size_of::<u64>())];
    // The aligned buffer holds the fixed header and its trailing UTF-16 name, including the NUL.
    let ok = unsafe {
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.ReplaceIfExists = replace.into();
        (*info).FileNameLength = ((name.len() - 1) * size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            buffer.as_mut_ptr().cast::<u8>().add(name_offset).cast(),
            name.len(),
        );
        SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, info.cast(), size as u32)
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn stage_name_is_valid(name: &str) -> bool {
    name.strip_prefix(WORK_PREFIX).is_some_and(|id| id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn digest_is_valid(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn install_lock(parent: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(parent.join(LOCK))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::other("expected regular lock file"));
    }
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

fn clean(stage: &Path) -> bool {
    let Ok(stage_pin) = pinned(stage, true, false) else { return !stage.exists() };
    for name in [MANIFEST, SIGNATURE, ZIP, NEXT, HELPER] {
        let file = stage.join(name);
        if plain(&file, false) {
            let _ = fs::remove_file(file);
        }
    }
    clean_rollback(&stage.join(ROLLBACK));
    let check_home = stage.join(CHECK_HOME);
    if plain(&check_home, true) {
        let _ = fs::remove_dir_all(check_home);
    }
    drop(stage_pin);
    fs::remove_dir(stage).is_ok()
}

fn clean_rollback(folder: &Path) -> bool {
    let folder_pin = match pinned(folder, true, false) {
        Ok(file) => file,
        Err(error) => return error.kind() == io::ErrorKind::NotFound,
    };
    for name in [PREVIOUS, SNAPSHOT] {
        let file = folder.join(name);
        if plain(&file, false) {
            let _ = fs::remove_file(file);
        }
    }
    drop(folder_pin);
    fs::remove_dir(folder).is_ok()
}

fn game_closed() -> Result<(), ReleaseError> {
    (game_start::game_process() == Some(false)).then_some(()).ok_or(ReleaseError::GameRunning)
}

/// Called only after the user confirmed the displayed release. The main window
/// asks the overlay to close once the helper has started and goes down normally.
pub(crate) fn prepare(release: &Release) -> Result<(), ReleaseError> {
    game_closed()?;
    let running = RUNNING.get().and_then(Option::as_ref).ok_or(ReleaseError::Install)?;
    let parent = running.target.parent().ok_or(ReleaseError::Install)?;
    let bytes = releases::download(release)?;
    game_closed()?;
    let _parent = pin_directories(parent, None).map_err(|_| ReleaseError::Install)?;
    let old = {
        let mut file = running.file.lock().map_err(|_| ReleaseError::Install)?;
        file.rewind().map_err(|_| ReleaseError::Install)?;
        read_at_most(&file, releases::ARCHIVE_LIMIT).map_err(|_| ReleaseError::Install)?
    };
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| ReleaseError::Install)?.as_nanos();
    let stage = parent.join(format!("{WORK_PREFIX}{time:032x}{:08x}", std::process::id()));
    fs::create_dir(&stage).map_err(|_| ReleaseError::Install)?;
    let result = (|| {
        let _stage = pinned(&stage, true, false)?;
        let (manifest, signature) = release.signed_bytes();
        write_new(&stage.join(MANIFEST), manifest)?;
        write_new(&stage.join(SIGNATURE), signature)?;
        write_new(&stage.join(ZIP), &bytes)?;
        let helper = stage.join(HELPER);
        write_new(&helper, &old)?;
        let _helper = verified_file(&helper, &old, false)?;
        Command::new(helper)
            .args([APPLY, &releases::sha256(&old)])
            .creation_flags(update_run::DETACHED_FLAGS)
            .spawn()?;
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

fn start(target: &Path, stage: &str, digest: &str) -> io::Result<std::process::Child> {
    Command::new(target)
        .arg(crate::REOPEN_MAIN_WINDOW)
        .args([CLEANUP, stage, digest])
        .creation_flags(update_run::DETACHED_FLAGS)
        .spawn()
}

/// Run the candidate on a fresh, contained profile before it becomes the installed executable.
/// A successful exit must come from the dedicated check in the candidate.
fn check_candidate(candidate: &Path) -> bool {
    let Some(stage) = candidate.parent() else { return false };
    let Some(parent) = stage.parent() else { return false };
    let Ok(_parent) = pinned(parent, true, false) else { return false };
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
    let Some(root) = home.to_str() else { return false };
    let Ok(_home) = pinned(home, true, false) else { return false };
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

#[derive(Default)]
struct Snapshot(Option<PathBuf>);

impl Drop for Snapshot {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn rollback_folder(target: &Path, executable_digest: &str) -> PathBuf {
    target.with_file_name(format!("{ROLLBACK_PREFIX}{executable_digest}"))
}

fn publish_rollback(pending: &Path, published: &Path, old_bytes: &[u8], snapshot_name: &str) -> io::Result<File> {
    if !clean_rollback(published) {
        return Err(io::Error::other("could not clear the unused rollback folder"));
    }
    fs::create_dir(pending)?;
    let handle = pinned(pending, true, true)?;
    write_new(&pending.join(PREVIOUS), old_bytes)?;
    write_new(&pending.join(SNAPSHOT), snapshot_name.as_bytes())?;
    rename_pinned(&handle, published, false)?;
    Ok(handle)
}

#[derive(Debug)]
struct Installed {
    // Keep denying writes and replacement until the helper has started this exact image.
    _file: File,
    digest: String,
}

fn replace(
    target: &Path,
    stage: &Path,
    old_handle: File,
    old_bytes: &[u8],
    executable: &[u8],
    before_replace: impl FnOnce() -> Result<Snapshot, ReleaseError>,
    check: impl FnOnce(&Path) -> bool,
) -> Result<Option<Installed>, ReleaseError> {
    if old_bytes == executable {
        return Err(ReleaseError::Install);
    }
    let next = stage.join(NEXT);
    write_new(&next, executable).map_err(|_| ReleaseError::Install)?;
    let install = |_| ReleaseError::Install;
    let backup = |_| ReleaseError::Backup;
    let next_handle = verified_file(&next, executable, true).map_err(install)?;
    if !check(&next) {
        return Ok(None);
    }
    let mut snapshot = before_replace()?;
    let snapshot_name =
        snapshot.0.as_ref().and_then(|path| path.file_name()).and_then(|name| name.to_str()).unwrap_or("");
    let pending = stage.join(ROLLBACK);
    let digest = releases::sha256(executable);
    let published = rollback_folder(target, &digest);
    // Both rollback files are published before the active executable changes. The executable's digest
    // selects the matching folder on either side of the single commit rename, even after interruption.
    let rollback_handle = publish_rollback(&pending, &published, old_bytes, snapshot_name).map_err(backup)?;
    let result = (|| {
        let _old_copy = verified_file(&published.join(PREVIOUS), old_bytes, false).map_err(backup)?;
        let _snapshot_name =
            verified_file(&published.join(SNAPSHOT), snapshot_name.as_bytes(), false).map_err(backup)?;
        drop(old_handle);
        rename_pinned(&next_handle, target, true).map_err(install)
    })();
    drop(rollback_handle);
    if let Err(error) = result {
        clean_rollback(&published);
        return Err(error);
    }
    // The exact archived profile remains paired with the old executable after the commit.
    snapshot.0.take();
    Ok(Some(Installed { _file: next_handle, digest }))
}

fn apply(target: &Path, stage: &Path, old_digest: &str, stage_id: &str) -> Result<Option<Installed>, ReleaseError> {
    wait_for_exit(target)?;
    game_closed()?;
    let read = |file, limit| read_limited(&stage.join(file), limit).map_err(|_| ReleaseError::Invalid);
    let release = releases::verify(read(MANIFEST, releases::MANIFEST_LIMIT)?, &read(SIGNATURE, 64)?)?
        .ok_or(ReleaseError::Invalid)?;
    let executable = releases::executable(&read(ZIP, releases::ARCHIVE_LIMIT)?, &release)?;
    let (old_handle, old) = verified_installed(target, old_digest).map_err(|_| ReleaseError::Install)?;
    let _profile = edition::claim_for_update().map_err(|_| ReleaseError::Backup)?;
    replace(
        target,
        stage,
        old_handle,
        &old,
        &executable,
        || {
            game_closed()?;
            let paths = paths::Paths::new(paths::Host::current());
            let snapshot = match backup::write_before_hobokit_update(&paths, &edition::hobokit_version(), stage_id) {
                Ok(path) => Snapshot(Some(PathBuf::from(path))),
                Err(backup::WriteError::Empty) => Snapshot::default(),
                Err(backup::WriteError::Failed(_)) => return Err(ReleaseError::Backup),
            };
            game_closed()?;
            if !update_run::processes_of(target).is_some_and(|pids| pids.is_empty()) {
                return Err(ReleaseError::Install);
            }
            Ok(snapshot)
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
    let [switch, old_digest] = args else { return true };
    if switch != APPLY || !digest_is_valid(old_digest) || crate::custom_home() || edition::IS_TEST_BUILD {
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
    let Ok(_dirs) = pin_directories(stage, Some(parent)) else { return true };
    let target = parent.join(PROGRAM);
    if !plain(&target, false) || !plain(&helper, false) {
        return true;
    }
    let locked = install_lock(parent);
    if locked.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock) {
        return true;
    }
    let applied = match locked.as_ref() {
        Ok(_) => apply(&target, stage, old_digest, &stage_name[WORK_PREFIX.len()..]),
        Err(_) => Err(ReleaseError::Install),
    };
    let notice = match applied {
        Ok(Some(installed)) => {
            if pinned(parent, true, false).and_then(|_parent| start(&target, stage_name, &installed.digest)).is_err() {
                tell("h_update_restart_failed");
            }
            return true;
        }
        Ok(None) => "h_update_check_failed",
        Err(error) => error_key(error),
    };
    let _ = write_new(&parent.join(NOTICE), notice.as_bytes());
    let restarted = (|| {
        let _parent = pinned(parent, true, false)?;
        let (_installed, _) = verified_installed(&target, old_digest)?;
        start(&target, stage_name, old_digest)
    })();
    if restarted.is_err() {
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

pub(crate) fn cleanup_after_start(args: &mut Vec<String>) -> Option<String> {
    let index = args.iter().position(|arg| arg == CLEANUP)?;
    args.remove(index);
    let name = args.get(index).filter(|name| stage_name_is_valid(name)).cloned()?;
    args.remove(index);
    let digest = args.get(index).is_some_and(|digest| digest_is_valid(digest)).then(|| args.remove(index));
    let target = std::env::current_exe().ok().filter(|path| is_program(path))?;
    let parent = target.parent()?;
    let stage = parent.join(name);
    std::thread::spawn(move || {
        for _ in 0..30 {
            if let Some(parent) = stage.parent()
                && let Ok(_dirs) = pin_directories(parent, None)
                && let Ok(_lock) = install_lock(parent)
                && clean(&stage)
            {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    digest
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

    fn sandbox(label: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("versekit-hobokit-{label}-{}", versekit_core::testdir::run_tag()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let stage = root.join("stage");
        fs::create_dir(&stage).unwrap();
        let target = root.join(PROGRAM);
        fs::write(&target, b"old").unwrap();
        (root, stage, target)
    }

    fn old_handle(target: &Path) -> File {
        verified_file(target, b"old", false).unwrap()
    }

    fn rollback_for(target: &Path, image: &[u8]) -> PathBuf {
        rollback_folder(target, &releases::sha256(image))
    }

    #[test]
    fn game_gate_and_failed_candidate_leave_installed_exe_and_profile_unchanged() {
        let (root, stage, target) = sandbox("check");
        let profile = root.join("profile.json");
        fs::write(&profile, b"old data").unwrap();
        let previous = rollback_for(&target, b"old").join(PREVIOUS);
        fs::create_dir(previous.parent().unwrap()).unwrap();
        fs::write(&previous, b"older").unwrap();

        let result =
            replace(&target, &stage, old_handle(&target), b"old", b"new", || Err(ReleaseError::GameRunning), |_| true);
        assert!(matches!(result, Err(ReleaseError::GameRunning)), "{result:?}");
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(clean(&stage));
        fs::create_dir(&stage).unwrap();
        let result = replace(
            &target,
            &stage,
            old_handle(&target),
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
            },
        );
        assert!(matches!(result, Ok(None)), "{result:?}");
        assert_eq!(fs::read(target).unwrap(), b"old");
        assert_eq!(fs::read(previous).unwrap(), b"older");
        assert_eq!(fs::read(profile).unwrap(), b"old data");
        assert!(clean(&stage));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repeated_failed_swaps_keep_the_installed_versions_exe_and_snapshot() {
        let (root, stage, target) = sandbox("swap");
        let old_rollback = rollback_for(&target, b"old");
        let old_snapshot = root.join("older.zip");
        fs::write(&old_snapshot, b"old version data").unwrap();
        publish_rollback(&stage.join(ROLLBACK), &old_rollback, b"older", "older.zip").unwrap();

        let target_handle = old_handle(&target);
        for attempt in 0..4 {
            let snapshot = root.join(format!("attempt-{attempt}.zip"));
            let before = || {
                fs::write(&snapshot, b"current version data").unwrap();
                Ok(Snapshot(Some(snapshot.clone())))
            };
            let result = replace(&target, &stage, old_handle(&target), b"old", b"new", before, |_| true);
            assert!(matches!(result, Err(ReleaseError::Install)), "{result:?}");
            assert!(!snapshot.exists());
            assert!(!rollback_for(&target, b"new").exists());
            assert!(clean(&stage));
            fs::create_dir(&stage).unwrap();
        }
        drop(target_handle);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(old_rollback.join(PREVIOUS)).unwrap(), b"older");
        assert_eq!(fs::read(old_rollback.join(SNAPSHOT)).unwrap(), b"older.zip");
        assert_eq!(fs::read(old_snapshot).unwrap(), b"old version data");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rollback_lookup_uses_the_installed_exe_on_either_side_of_the_commit() {
        let (root, stage, target) = sandbox("interrupted");
        let previous = rollback_for(&target, b"old");
        let pending = rollback_for(&target, b"new");
        publish_rollback(&stage.join(ROLLBACK), &previous, b"older", "older.zip").unwrap();
        publish_rollback(&stage.join(ROLLBACK), &pending, b"old", "old.zip").unwrap();
        let find = || rollback_for(&target, &fs::read(&target).unwrap());
        // This is the on-disk state left if the updater exits before switching the active executable.
        assert_eq!(find(), previous);
        assert_eq!(fs::read(find().join(PREVIOUS)).unwrap(), b"older");
        assert_eq!(fs::read(find().join(SNAPSHOT)).unwrap(), b"older.zip");

        let next = stage.join(NEXT);
        fs::write(&next, b"new").unwrap();
        let next_handle = verified_file(&next, b"new", true).unwrap();
        rename_pinned(&next_handle, &target, true).unwrap();
        // A crash immediately after the switch leaves all data needed for rollback in place.
        assert_eq!(find(), pending);
        assert_eq!(fs::read(find().join(PREVIOUS)).unwrap(), b"old");
        assert_eq!(fs::read(find().join(SNAPSHOT)).unwrap(), b"old.zip");
        drop(next_handle);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn successful_update_retains_the_previous_executable_and_exact_snapshot() {
        let (root, stage, target) = sandbox("success");
        let dirs = pin_directories(&stage, Some(&root)).unwrap();
        let snapshot = root.join("old.zip");
        fs::write(&snapshot, b"old profile").unwrap();
        let before = || Ok(Snapshot(Some(snapshot.clone())));
        let installed =
            replace(&target, &stage, old_handle(&target), b"old", b"new", before, |_| true).unwrap().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let rollback = rollback_for(&target, b"new");
        assert_eq!(fs::read(rollback.join(PREVIOUS)).unwrap(), b"old");
        assert_eq!(fs::read(rollback.join(SNAPSHOT)).unwrap(), b"old.zip");
        assert_eq!(fs::read(snapshot).unwrap(), b"old profile");
        assert!(fs::write(&target, b"malicious").is_err(), "keep the verified handle through restart");
        drop(installed);
        let lock = install_lock(&root).unwrap();
        assert!(install_lock(&root).is_err());
        drop(lock);
        assert!(install_lock(&root).is_ok());
        drop(dirs);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn windows_launch_uses_the_verified_file_and_its_pinned_ancestors() {
        let (root, stage, _target) = sandbox("pin");
        let dirs = pin_directories(&stage, None).unwrap();
        let candidate = stage.join(NEXT);
        let windows = std::env::var_os("SystemRoot").unwrap();
        let system = Path::new(&windows).join("System32");
        let image = fs::read(system.join("where.exe")).unwrap();
        fs::write(&candidate, b"unexpected").unwrap();
        assert!(verified_file(&candidate, &image, true).is_err());
        fs::write(&candidate, &image).unwrap();
        let handle = verified_file(&candidate, &image, true).unwrap();
        assert!(fs::write(&candidate, b"unexpected").is_err());
        assert!(fs::rename(&candidate, stage.join("substitute.exe")).is_err());
        assert!(fs::rename(&stage, root.join("replaced-stage")).is_err());
        assert!(fs::rename(&root, root.with_extension("replaced")).is_err());
        let result = Command::new(&candidate)
            .args(["/q", "cmd.exe"])
            .current_dir(&system)
            .env("PATH", &system)
            .creation_flags(0x0800_0000)
            .status()
            .unwrap();
        assert!(result.success(), "{result:?}");
        drop(handle);
        drop(dirs);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_replaced_installed_executable_cannot_pass_the_helpers_restart_check() {
        let (root, stage, target) = sandbox("restart");
        let helper = stage.join(HELPER);
        fs::write(&helper, b"old").unwrap();
        let digest = releases::sha256(b"old");
        assert!(verified_installed(&target, &digest).is_ok());
        fs::write(&target, b"unexpected").unwrap();
        fs::write(&helper, b"unexpected").unwrap();
        assert!(verified_installed(&target, &digest).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
