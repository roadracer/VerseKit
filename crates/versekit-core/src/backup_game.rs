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

//! The files of the game in a backup, channel by channel: the active binding (`actionmaps.xml`), the settings of
//! the game beside it (`attributes.xml`), the saved profiles (`mappings/*.xml`), the `user.cfg` and the character
//! templates (`CustomCharacters/*.chf`) of every channel that is installed.
//!
//! In the archive they lie under `Steuerung/Kanaele/<channel>/`. The channel that is set up is written a second time
//! the old way, straight under `Steuerung/` ([`backup::bindings`]): older versions of the program read only that and
//! leave everything below `Steuerung/Kanaele/` alone (they take only `actionmaps.xml`, `attributes.xml` and
//! `mappings/` right under `Steuerung/`, and never write anything of `Steuerung/` into the data folder).
//!
//! ⚠⚠ The way back keeps the two groups of the old way apart. What only adds (the saved profiles and the character
//! templates: they lie there until the player loads one) comes back on a first yes; what the game works with now (the
//! active binding, the `attributes.xml`, the `user.cfg`) only with a second one. Every file that is replaced gets a
//! copy first (`game_files`), the `user.cfg` keeps the language lines of the program (`usercfg::write_own`), and
//! nothing is written while the game runs or nobody can tell.
//!
//! ⚠ Everything is read and checked first, then written: a damaged entry must not leave half of the files replaced.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::backup::{self, Binding, BindingsError, Change, PreviewItem};
use crate::game_files::{self, WriteError};
use crate::paths::{self, Paths};
use crate::pypath::Flavor;
use crate::{errors, joysticks, usercfg, zip};

/// The prefix in the archive of the files of the game, channel by channel; the name of the channel follows.
pub const CHANNELS_PREFIX: &str = "Steuerung/Kanaele/";
/// Origin of the legacy control set in a mixed archive. Older readers ignore this line of the attachment.
pub(crate) const LEGACY_ORIGIN_PREFIX: &str = "HoboKit-Legacy-Controls-Origin-v1=";
const INDEPENDENT: &str = "active-folder";
const CHANNEL_ORIGIN: &str = "channel/";
/// The active binding, after the channel.
const ACTIVE: &str = "actionmaps.xml";
/// The settings of the game beside the active binding, after the channel.
const GAME_SETTINGS: &str = "attributes.xml";
/// The folder of the saved profiles, after the channel.
const PROFILES: &str = "mappings/";
/// The folder of the character templates, after the channel (and in the game folder below `USER/Client/0`).
pub const TEMPLATES: &str = "CustomCharacters/";
/// The ending of a character template.
const TEMPLATE_SUFFIX: &str = ".chf";
/// The largest character template that is put back; a real one is a few kilobytes.
const TEMPLATE_MAX: usize = 4 << 20;

/// The spellings of the folders above `0` (as in `joysticks`).
const TOPS: [&str; 2] = ["USER", "user"];
const MIDDLES: [&str; 2] = ["Client", "client"];

/// The installed channels, as (name, folder), each name once, in the order of [`paths::CHANNELS`].
pub fn channels(paths: &Paths) -> Vec<(String, String)> {
    channels_checked(paths, false).unwrap_or_default()
}

fn channels_checked(paths: &Paths, strict: bool) -> io::Result<Vec<(String, String)>> {
    Ok(preferred_channels(paths.backup_game_locations(strict)?.candidates))
}

fn preferred_channels(candidates: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (name, folder) in candidates {
        if !found.iter().any(|(known, _)| *known == name) {
            found.push((name, folder));
        }
    }
    found
}

/// The folders of the character templates in the channel `folder`, without the ones that are the same folder under
/// another spelling.
fn template_folders(flavor: Flavor, folder: &str, strict: bool) -> io::Result<Vec<String>> {
    let mut found: Vec<((u64, u64), String)> = Vec::new();
    for top in TOPS {
        for middle in MIDDLES {
            let path = flavor.join_all(folder, &[top, middle, "0", TEMPLATES.trim_end_matches('/')]);
            if !joysticks::game_path_present(Path::new(&path), true, strict, true)? {
                continue;
            }
            let id = paths::file_identity(&path);
            if strict && id == (0, 0) {
                return Err(io::Error::other(format!("cannot identify {path}")));
            }
            if id == (0, 0) || found.iter().any(|(known, _)| *known == id) {
                continue;
            }
            found.push((id, path));
        }
    }
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// The character templates of the channel `folder`: name in the archive after the channel, full path. Of two files of
/// the same name (in two spellings of the folder) the newer one is taken.
fn templates_in(flavor: Flavor, folder: &str, strict: bool) -> io::Result<Vec<(String, String)>> {
    let mut found: Vec<(String, String)> = Vec::new();
    for dir in template_folders(flavor, folder, strict)? {
        for entry in backup::game_entries(Path::new(&dir), strict)? {
            let full = entry.path();
            let Some(name) = backup::game_entry_name(&full, TEMPLATE_SUFFIX, strict)? else { continue };
            if !joysticks::game_path_present(&full, false, strict, false)? {
                continue;
            }
            let key = format!("{TEMPLATES}{name}");
            let full = full.to_string_lossy().into_owned();
            if let Some((_, previous)) = found.iter().find(|(known, _)| known.to_lowercase() == key.to_lowercase()) {
                let time = |path: &str| joysticks::game_file_time(Path::new(path), strict);
                if time(previous)? >= time(&full)? {
                    continue;
                }
            }
            found.retain(|(known, _)| known.to_lowercase() != key.to_lowercase());
            found.push((key, full));
        }
    }
    Ok(found)
}

/// The files of the game of one channel that go into a backup, named under [`CHANNELS_PREFIX`].
pub fn channel_bindings(paths: &Paths, channel: &str, folder: &str) -> Vec<Binding> {
    channel_bindings_checked(paths, channel, folder, false).unwrap_or_default()
}

fn channel_bindings_checked(paths: &Paths, channel: &str, folder: &str, strict: bool) -> io::Result<Vec<Binding>> {
    let flavor = paths.host.flavor;
    let prefix = format!("{CHANNELS_PREFIX}{channel}/");
    let mut list: Vec<Binding> = backup::bindings_checked(paths, Some(folder), strict)?
        .into_iter()
        .filter_map(|binding| {
            let rest = binding.name.strip_prefix(backup::CONTROLS)?.to_string();
            Some(Binding { full: binding.full, name: format!("{prefix}{rest}") })
        })
        .collect();
    let cfg = Path::new(folder).join(usercfg::FILE);
    if joysticks::game_path_present(&cfg, false, strict, true)? {
        list.push(Binding { full: cfg.to_string_lossy().into_owned(), name: format!("{prefix}{}", usercfg::FILE) });
    }
    for (rest, full) in templates_in(flavor, folder, strict)? {
        list.push(Binding { full, name: format!("{prefix}{rest}") });
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

/// Every file of the game that goes into a backup: the controls of the channel that is set up the old way (for older
/// versions of the program), then the files of every installed channel.
pub fn bindings_all(paths: &Paths) -> Vec<Binding> {
    bindings_all_checked(paths, false).unwrap_or_default()
}

pub(crate) fn bindings_all_checked(paths: &Paths, strict: bool) -> io::Result<Vec<Binding>> {
    let locations = paths.backup_game_locations(strict)?;
    let mut covered = Vec::<(String, String)>::new();
    let mut legacy = Vec::new();
    let mut list = Vec::new();
    for (channel, folder) in locations.candidates {
        let earlier = covered.iter().find(|(name, _)| *name == channel);
        if !strict && earlier.is_some() {
            continue;
        }
        let bindings = channel_bindings_checked(paths, &channel, &folder, strict)?;
        if let Some((_, preferred)) = earlier {
            if !bindings.is_empty() {
                return Err(ambiguous_channel(&channel, preferred, &folder));
            }
            continue;
        }
        if !bindings.is_empty() && !valid_channel(&channel) {
            if strict {
                return Err(io::Error::other(format!("invalid channel name for {folder}")));
            }
            continue;
        }
        if locations.active.as_deref().is_some_and(|active| paths::same_place(active, &folder)) {
            let prefix = format!("{CHANNELS_PREFIX}{channel}/");
            legacy.extend(bindings.iter().filter_map(|binding| {
                let name = binding.name.strip_prefix(&prefix)?;
                (name == ACTIVE || name == GAME_SETTINGS || name.starts_with(PROFILES))
                    .then(|| Binding { full: binding.full.clone(), name: format!("{}{name}", backup::CONTROLS) })
            }));
        }
        covered.push((channel, folder));
        list.extend(bindings);
    }
    if !strict
        && legacy.is_empty()
        && let Some(active) = locations.active
    {
        legacy = backup::bindings(paths, Some(&active));
    }
    legacy.extend(list);
    Ok(legacy)
}

fn valid_channel(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// Record the writer's source paths before packing. Identical control bytes can come from independent folders.
pub(crate) fn legacy_origin(bindings: &[Binding]) -> Option<String> {
    let legacy: Vec<_> = bindings
        .iter()
        .filter_map(|binding| {
            let name = binding.name.strip_prefix(backup::CONTROLS)?;
            (name == ACTIVE || name == GAME_SETTINGS || name.starts_with(PROFILES)).then_some((name, &binding.full))
        })
        .collect();
    let (first, source) = legacy.first()?;
    let named: Vec<_> = bindings
        .iter()
        .filter_map(|binding| {
            let (channel, name) = binding.name.strip_prefix(CHANNELS_PREFIX)?.split_once('/')?;
            valid_channel(channel).then_some((channel, name, &binding.full))
        })
        .collect();
    if named.is_empty() {
        return None;
    }
    let copy = named.iter().find(|&&(channel, name, full)| {
        name == *first && full == *source && legacy.iter().all(|&(name, full)| named.contains(&(channel, name, full)))
    });
    Some(copy.map_or_else(|| INDEPENDENT.to_string(), |(channel, _, _)| format!("{CHANNEL_ORIGIN}{channel}")))
}

fn ambiguous_channel(channel: &str, preferred: &str, other: &str) -> io::Error {
    io::Error::other(format!("channel {channel} resolves to {preferred}, but {other} contains player data"))
}

/// What a file of the game is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Active,
    GameSettings,
    Profile(String),
    UserCfg,
    Template(String),
}

impl Kind {
    /// Does it belong to what the game works with now (asked about apart)?
    fn is_active(&self) -> bool {
        matches!(self, Kind::Active | Kind::GameSettings | Kind::UserCfg)
    }

    fn is_legacy_control(&self) -> bool {
        matches!(self, Kind::Active | Kind::GameSettings | Kind::Profile(_))
    }

    /// The name shown to the player, after the channel.
    fn shown(&self) -> String {
        match self {
            Kind::Active => ACTIVE.to_string(),
            Kind::GameSettings => GAME_SETTINGS.to_string(),
            Kind::Profile(name) => format!("{PROFILES}{name}"),
            Kind::UserCfg => usercfg::FILE.to_string(),
            Kind::Template(name) => format!("{TEMPLATES}{name}"),
        }
    }
}

/// A file of the game in the archive: its channel (`None`: the old way, the channel that is set up), what it is, and
/// its entry.
struct Member<'a> {
    channel: Option<String>,
    kind: Kind,
    entry: &'a zip::Entry,
}

/// May a template of this name be written into the folder of the templates?
fn template_name_ok(name: &str, flavor: Flavor) -> bool {
    let lower = name.to_lowercase();
    lower.len() > TEMPLATE_SUFFIX.len()
        && lower.ends_with(TEMPLATE_SUFFIX)
        && !name.contains([':', '/', '\\'])
        && !(flavor == Flavor::Windows && backup::windows_reads_differently(name))
}

/// The files of the game in the archive, each name once (the last entry of a name counts), and how many could not be
/// placed for their name.
fn members(entries: &[zip::Entry], flavor: Flavor) -> (Vec<Member<'_>>, usize) {
    let mut found: Vec<Member<'_>> = Vec::new();
    let mut skipped = 0;
    for entry in entries.iter().rev() {
        let Some(rest) = entry.name.strip_prefix(backup::CONTROLS) else { continue };
        if entry.name.ends_with('/') || found.iter().any(|m| m.entry.name == entry.name) {
            continue;
        }
        let (channel, rest) = match rest.strip_prefix(CHANNELS_PREFIX.strip_prefix(backup::CONTROLS).unwrap_or("")) {
            Some(below) => {
                let Some((channel, rest)) = below.split_once('/') else { continue };
                if channel.is_empty() || channel.contains('\\') {
                    skipped += 1;
                    continue;
                }
                (Some(channel.to_string()), rest)
            }
            None => (None, rest),
        };
        let kind = if rest == ACTIVE {
            Kind::Active
        } else if rest == GAME_SETTINGS {
            Kind::GameSettings
        } else if let Some(name) = rest.strip_prefix(PROFILES) {
            let name = flavor.basename(name);
            if !backup::profile_name_ok(&name, flavor) {
                skipped += 1;
                continue;
            }
            Kind::Profile(name)
        } else if channel.is_some() && rest == usercfg::FILE {
            Kind::UserCfg
        } else if let Some(name) = rest.strip_prefix(TEMPLATES).filter(|_| channel.is_some()) {
            if !template_name_ok(name, flavor) {
                skipped += 1;
                continue;
            }
            Kind::Template(name.to_string())
        } else {
            continue;
        };
        found.push(Member { channel, kind, entry });
    }
    found.reverse();
    (found, skipped)
}

fn read_member(data: &[u8], member: &Member<'_>) -> Result<Vec<u8>, BindingsError> {
    zip::read(data, member.entry).map_err(|error| {
        errors::record("backup_game.plan", &error);
        BindingsError::Failed(error.to_string())
    })
}

/// Use recorded provenance where available. For an older archive, match the entire set to a single channel.
fn omit_legacy_copies(data: &[u8], entries: &[zip::Entry], members: &mut Vec<Member<'_>>) -> Result<(), BindingsError> {
    let legacy: Vec<_> = members.iter().filter(|member| member.channel.is_none()).collect();
    let Some(first) = legacy.first() else { return Ok(()) };
    let info = entries
        .iter()
        .rfind(|entry| entry.name == backup::INFO_FILE)
        .map(|entry| zip::read(data, entry).map_err(|error| BindingsError::Failed(error.to_string())))
        .transpose()?
        .unwrap_or_default();
    let info = String::from_utf8_lossy(&info);
    let origin = info.lines().rev().find_map(|line| line.strip_prefix(LEGACY_ORIGIN_PREFIX));
    let channel = match origin {
        None => None,
        Some(INDEPENDENT) => return Ok(()),
        Some(value) => Some(
            value
                .strip_prefix(CHANNEL_ORIGIN)
                .filter(|channel| valid_channel(channel))
                .ok_or_else(|| BindingsError::Failed("invalid legacy controls origin".into()))?,
        ),
    };
    for candidate in members.iter().filter(|member| {
        member.channel.as_deref().is_some_and(|name| channel.is_none_or(|wanted| wanted == name))
            && member.kind == first.kind
    }) {
        let controls: Vec<_> =
            members.iter().filter(|m| m.channel == candidate.channel && m.kind.is_legacy_control()).collect();
        if channel.is_none() && controls.len() != legacy.len() {
            continue;
        }
        let mut matches = true;
        for old in &legacy {
            let Some(copy) = controls.iter().find(|m| m.kind == old.kind) else {
                matches = false;
                break;
            };
            if read_member(data, old)? != read_member(data, copy)? {
                matches = false;
                break;
            }
        }
        if matches {
            members.retain(|member| member.channel.is_some());
            break;
        }
    }
    Ok(())
}

/// What of the game lies in a backup for one channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelContents {
    pub channel: String,
    /// The active binding.
    pub active: bool,
    /// The `attributes.xml`.
    pub game_settings: bool,
    /// The `user.cfg`.
    pub user_cfg: bool,
    /// The names of the saved profiles (without `.xml`), sorted without regard to case.
    pub profiles: Vec<String>,
    /// The names of the character templates (without `.chf`), sorted without regard to case.
    pub templates: Vec<String>,
}

impl ChannelContents {
    /// Is there something that only adds (profiles, templates)?
    pub fn has_additive(&self) -> bool {
        !self.profiles.is_empty() || !self.templates.is_empty()
    }

    /// Is there something the game works with now (active binding, game settings, `user.cfg`)?
    pub fn has_active(&self) -> bool {
        self.active || self.game_settings || self.user_cfg
    }
}

/// Independent legacy controls and files assigned to named channels.
#[derive(Default)]
pub struct ArchiveContents {
    pub legacy: ChannelContents,
    pub channels: Vec<ChannelContents>,
}

pub fn restore_contents(source: &str) -> ArchiveContents {
    let Ok(data) = backup::read_archive(source) else { return ArchiveContents::default() };
    let Ok(entries) = zip::entries(&data) else { return ArchiveContents::default() };
    let (mut members, _) = members(&entries, Flavor::native());
    // Keep the affected entries visible if damaged, so choosing the restore reports the failure.
    let _ = omit_legacy_copies(&data, &entries, &mut members);
    let mut contents = ArchiveContents::default();
    for member in members {
        let target = match member.channel {
            Some(channel) => {
                let slot = match contents.channels.iter().position(|c| c.channel == channel) {
                    Some(slot) => slot,
                    None => {
                        contents.channels.push(ChannelContents { channel, ..ChannelContents::default() });
                        contents.channels.len() - 1
                    }
                };
                &mut contents.channels[slot]
            }
            None => &mut contents.legacy,
        };
        match member.kind {
            Kind::Active => target.active = true,
            Kind::GameSettings => target.game_settings = true,
            Kind::UserCfg => target.user_cfg = true,
            Kind::Profile(name) => target.profiles.push(name[..name.len() - 4].to_string()),
            Kind::Template(name) => target.templates.push(name[..name.len() - TEMPLATE_SUFFIX.len()].to_string()),
        }
    }
    for target in contents.channels.iter_mut().chain([&mut contents.legacy]) {
        target.profiles.sort_by_key(|name| name.to_lowercase());
        target.templates.sort_by_key(|name| name.to_lowercase());
    }
    let rank = |name: &str| paths::CHANNELS.iter().position(|known| *known == name).unwrap_or(usize::MAX);
    contents.channels.sort_by(|a, b| rank(&a.channel).cmp(&rank(&b.channel)).then_with(|| a.channel.cmp(&b.channel)));
    contents
}

/// What of the game lies in the backup by named channel, in the order of [`paths::CHANNELS`] (others after it).
pub fn in_archive(source: &str) -> Vec<ChannelContents> {
    restore_contents(source).channels
}

/// A file of the game, read and checked, ready to be written: into which channel folder, what it is, the bytes (for
/// the `user.cfg`: its own lines).
struct Planned {
    channel: String,
    folder: Option<String>,
    target: Option<String>,
    destination: Option<Destination>,
    legacy: bool,
    kind: Kind,
    content: Vec<u8>,
    lines: Vec<String>,
}

pub(crate) struct Destination {
    ancestor: (u64, u64),
    suffix: PathBuf,
    pub(crate) missing: bool,
    #[cfg(windows)]
    case_sensitive: Option<bool>,
}

impl Destination {
    pub(crate) fn previous<'a, T>(
        &self,
        target: &str,
        entries: impl Iterator<Item = (&'a Self, T)>,
    ) -> Result<Option<T>, BindingsError> {
        #[cfg(not(windows))]
        let _ = target;
        for (previous, item) in entries {
            if self.ancestor != previous.ancestor || self.missing != previous.missing {
                continue;
            }
            if self.suffix == previous.suffix {
                return Ok(Some(item));
            }
            #[cfg(windows)]
            if self.missing {
                let a = self.suffix.as_os_str().as_encoded_bytes();
                let b = previous.suffix.as_os_str().as_encoded_bytes();
                let ascii = a.is_ascii() && b.is_ascii();
                let possible_alias = if ascii {
                    a.eq_ignore_ascii_case(b)
                } else {
                    windows_destination::maybe_same_name(&self.suffix, &previous.suffix)
                };
                if !possible_alias {
                    continue;
                }
                match (self.case_sensitive, previous.case_sensitive) {
                    (Some(true), Some(true)) => continue,
                    (Some(false), Some(false)) if ascii => return Ok(Some(item)),
                    _ => {
                        return Err(BindingsError::Failed(format!(
                            "cannot distinguish restore destinations for {target}"
                        )));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// A Windows rename replaces a directory entry. Resolve its parent through junctions and keep the actual entry
/// name, even if another entry is a hard link to the same file. For a missing parent keep the relative path from
/// the nearest existing directory. A broken link is an error.
pub(crate) fn destination(target: &str) -> io::Result<Destination> {
    let target = std::path::absolute(target)?;
    let missing = !destination_present(&target, false)?;
    for ancestor in target.ancestors().skip(usize::from(missing || cfg!(windows))) {
        if ancestor != target && !destination_present(ancestor, true)? {
            continue;
        }
        let failure = |error| joysticks::game_path_error(ancestor, error);
        let id = paths::file_identity(&ancestor.to_string_lossy());
        let suffix = target.strip_prefix(ancestor).expect("ancestor of the target");
        if id == (0, 0) || suffix.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
            return Err(failure(io::Error::other("cannot identify restore target")));
        }
        let suffix = suffix.components().collect();
        #[cfg(windows)]
        let suffix = if missing { suffix } else { windows_destination::entry_name(&target)? };
        return Ok(Destination {
            ancestor: id,
            suffix,
            missing,
            #[cfg(windows)]
            case_sensitive: if missing { windows_destination::case_sensitive(ancestor) } else { None },
        });
    }
    Err(joysticks::game_path_error(&target, io::ErrorKind::NotFound.into()))
}

fn destination_present(path: &Path, directory: bool) -> io::Result<bool> {
    let failure = |error| joysticks::game_path_error(path, error);
    match fs::metadata(path) {
        Ok(metadata) if (directory && metadata.is_dir()) || (!directory && metadata.is_file()) => Ok(true),
        Ok(_) => Err(failure(io::Error::other("unexpected restore target type"))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(failure(error)),
            Ok(_) => Err(failure(error)),
        },
        Err(error) => Err(failure(error)),
    }
}

#[cfg(windows)]
mod windows_destination {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FileCaseSensitiveInfo, FindClose,
        FindFirstFileW, GetFileInformationByHandleEx, WIN32_FIND_DATAW,
    };

    use super::*;

    pub(super) fn entry_name(target: &Path) -> io::Result<PathBuf> {
        let path =
            target.to_str().ok_or_else(|| joysticks::game_path_error(target, io::ErrorKind::InvalidInput.into()))?;
        let wide = crate::jsonio::wide_path(path);
        let mut entry = WIN32_FIND_DATAW::default();
        // SAFETY: the name is null terminated and the output buffer is writable.
        let handle = unsafe { FindFirstFileW(wide.as_ptr(), &mut entry) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(joysticks::game_path_error(target, io::Error::last_os_error()));
        }
        // SAFETY: FindFirstFileW returned a valid search handle.
        unsafe { FindClose(handle) };
        let end = entry.cFileName.iter().position(|&unit| unit == 0).unwrap_or(entry.cFileName.len());
        Ok(OsString::from_wide(&entry.cFileName[..end]).into())
    }

    pub(super) fn case_sensitive(ancestor: &Path) -> Option<bool> {
        let dir = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(ancestor)
            .ok()?;
        let mut info = FILE_CASE_SENSITIVE_INFO::default();
        // SAFETY: the directory handle and output buffer are valid for the duration of the call.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                dir.as_raw_handle(),
                FileCaseSensitiveInfo,
                std::ptr::from_mut(&mut info).cast(),
                size_of::<FILE_CASE_SENSITIVE_INFO>() as u32,
            )
        };
        (ok != 0).then_some(info.Flags & 1 != 0)
    }

    pub(super) fn maybe_same_name(a: &Path, b: &Path) -> bool {
        let a: Vec<_> = a.as_os_str().encode_wide().chain([0]).collect();
        let b: Vec<_> = b.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: both names are null terminated. This uses the OS table, which may differ from the volume's table.
        // An atomic no-replace rename still protects all missing destinations when the volume disagrees.
        let comparison = unsafe { CompareStringOrdinal(a.as_ptr(), -1, b.as_ptr(), -1, 1) };
        comparison == CSTR_EQUAL || comparison == 0
    }
}

/// The place of a file in a channel that has none yet (the spelling the game itself uses).
fn default_place(flavor: Flavor, folder: &str, rest: &[&str]) -> String {
    let mut parts = vec!["USER", "Client", "0"];
    parts.extend_from_slice(rest);
    flavor.join_all(folder, &parts)
}

/// Where a file of `kind` goes in the channel `folder`. With `old_way` (a backup with the controls of the channel that
/// is set up only) as before: no active binding there, no place for the active state.
fn target_of(paths: &Paths, folder: &str, kind: &Kind, old_way: bool) -> Option<String> {
    let flavor = paths.host.flavor;
    let found_active = joysticks::actionmaps_path(paths, Some(folder));
    let active = if old_way {
        found_active
    } else {
        Some(found_active.unwrap_or_else(|| default_place(flavor, folder, &["Profiles", "default", ACTIVE])))
    };
    match kind {
        Kind::Active => active,
        Kind::GameSettings => active.map(|path| flavor.join_all(&flavor.dirname(&path), &[GAME_SETTINGS])),
        Kind::Profile(name) => {
            let dir = joysticks::all_mapping_folders(paths, Some(folder)).into_iter().next().or_else(|| {
                let active = active.as_deref()?;
                let zero = flavor.dirname(&flavor.dirname(&flavor.dirname(active)));
                Some(flavor.join_all(&zero, &["controls", "mappings"]))
            });
            dir.map(|dir| flavor.join_all(&dir, &[name]))
        }
        Kind::UserCfg => Some(flavor.join_all(folder, &[usercfg::FILE])),
        Kind::Template(name) => {
            let dir = template_folders(flavor, folder, false)
                .unwrap_or_default()
                .into_iter()
                .next()
                .unwrap_or_else(|| default_place(flavor, folder, &[TEMPLATES.trim_end_matches('/')]));
            Some(flavor.join_all(&dir, &[name]))
        }
    }
}

/// Reads and checks every file of the game in the archive: what can be written (with the folder of its channel, or
/// `None` where the channel is not installed here), how many were left out as not fit, whether the archive holds them
/// the old way only.
///
/// # Errors
///
/// [`BindingsError::Failed`] where an entry cannot be read.
fn plan(paths: &Paths, data: &[u8], entries: &[zip::Entry]) -> Result<(Vec<Planned>, usize, bool), BindingsError> {
    let flavor = paths.host.flavor;
    let (mut members, mut skipped) = members(entries, flavor);
    omit_legacy_copies(data, entries, &mut members)?;
    let old_way = members.iter().all(|m| m.channel.is_none());
    let mixed = !old_way && members.iter().any(|member| member.channel.is_none());
    let (installed, set_up) = if old_way {
        (Vec::new(), paths.game_folder())
    } else {
        let locations = paths.backup_game_locations(true).map_err(|error| BindingsError::Failed(error.to_string()))?;
        let legacy_folder = locations.active.as_deref().filter(|_| mixed);
        let installed = restore_channels(paths, locations.candidates, legacy_folder, &members)
            .map_err(|error| BindingsError::Failed(error.to_string()))?;
        (installed, locations.active)
    };
    let mut planned: Vec<Planned> = Vec::new();
    for member in members {
        let (channel, folder) = match &member.channel {
            Some(name) => (name.clone(), installed.iter().find(|(known, _)| known == name).map(|(_, f)| f.clone())),
            None => {
                let name = set_up.as_deref().map(|folder| flavor.basename(folder)).unwrap_or_default();
                (name, set_up.clone())
            }
        };
        let content = read_member(data, &member)?;
        let mut lines = Vec::new();
        let fine = match &member.kind {
            Kind::GameSettings => backup::xml_of(&content, None),
            Kind::Active | Kind::Profile(_) => backup::xml_of(&content, Some("ActionMaps")),
            Kind::Template(_) => !content.is_empty() && content.len() <= TEMPLATE_MAX,
            Kind::UserCfg => {
                let text = String::from_utf8_lossy(&content);
                let text = usercfg::normalized(text.strip_prefix('\u{feff}').unwrap_or(&text));
                lines = usercfg::own_lines(&text);
                !lines.is_empty() && usercfg::check(&lines).is_empty()
            }
        };
        if !fine {
            skipped += 1;
            continue;
        }
        let legacy = member.channel.is_none();
        let target = folder.as_deref().and_then(|folder| target_of(paths, folder, &member.kind, old_way));
        let destination =
            target.as_deref().map(destination).transpose().map_err(|error| BindingsError::Failed(error.to_string()))?;
        if let Some((destination, target)) = destination.as_ref().zip(target.as_deref())
            && let Some(previous) = destination
                .previous(target, planned.iter().filter_map(|item| Some((item.destination.as_ref()?, item))))?
        {
            // A saved profile and an active binding require different user choices even when their bytes agree.
            if previous.content != content
                || std::mem::discriminant(&previous.kind) != std::mem::discriminant(&member.kind)
            {
                return Err(BindingsError::Failed(format!("archive contains different game files for {target}")));
            }
            continue;
        }
        planned.push(Planned { channel, folder, target, destination, legacy, kind: member.kind, content, lines });
    }
    Ok((planned, skipped, old_way))
}

fn restore_channels(
    paths: &Paths,
    candidates: Vec<(String, String)>,
    legacy_folder: Option<&str>,
    members: &[Member<'_>],
) -> io::Result<Vec<(String, String)>> {
    let mut installed = Vec::<(String, String)>::new();
    for (name, folder) in candidates {
        if !members.iter().any(|member| member.channel.as_ref() == Some(&name)) {
            continue;
        }
        if let Some((_, preferred)) = installed.iter().find(|(known, _)| *known == name) {
            // The mixed archive already assigns the active folder its own legacy controls.
            if legacy_folder.is_some_and(|active| paths::same_place(active, &folder)) {
                continue;
            }
            if !channel_bindings_checked(paths, &name, &folder, true)?.is_empty() {
                return Err(ambiguous_channel(&name, preferred, &folder));
            }
        } else {
            installed.push((name, folder));
        }
    }
    Ok(installed)
}

/// The look before the files of the game of one channel are put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPreview {
    pub channel: String,
    /// The entry restores to the active folder in an archive that also contains named channels.
    pub legacy: bool,
    /// Is the channel installed here? Where it is not, every file says [`Change::NoPlace`].
    pub installed: bool,
    /// What only adds (profiles, templates): comes back on the first yes.
    pub additive: Vec<PreviewItem>,
    /// What the game works with now (active binding, `attributes.xml`, `user.cfg`): only on the second yes.
    pub active: Vec<PreviewItem>,
}

/// The look before the files of the game are put back, channel by channel, planned as [`restore`] does. Empty where the
/// backup holds no files of the game or cannot be read.
pub fn preview(paths: &Paths, source: &str) -> Vec<ChannelPreview> {
    let Ok(data) = backup::read_archive(source) else { return Vec::new() };
    let Ok(entries) = zip::entries(&data) else { return Vec::new() };
    let Ok((planned, _, old_way)) = plan(paths, &data, &entries) else { return Vec::new() };
    let mut out: Vec<ChannelPreview> = Vec::new();
    for item in planned {
        let legacy = item.legacy && !old_way;
        let slot = match out.iter().position(|c| c.channel == item.channel && c.legacy == legacy) {
            Some(slot) => slot,
            None => {
                out.push(ChannelPreview {
                    channel: item.channel.clone(),
                    legacy,
                    installed: item.folder.is_some(),
                    additive: Vec::new(),
                    active: Vec::new(),
                });
                out.len() - 1
            }
        };
        let change = match item.folder.as_deref().zip(item.target.as_deref()) {
            None => Change::NoPlace,
            Some((folder, _)) if item.kind == Kind::UserCfg => {
                let old = usercfg::read(folder);
                // The own lines decide: the language lines of this computer stay whatever the backup says.
                match usercfg::own_text(old.as_deref().unwrap_or_default(), &item.lines) {
                    Err(_) => Change::NoPlace,
                    Ok(_) if old.is_none() => Change::New,
                    Ok(_) if old.as_deref().is_some_and(|old| usercfg::own_lines(old) == item.lines) => Change::Same,
                    Ok(_) => Change::Replaced,
                }
            }
            Some((_, target)) => backup::change_of(target, &item.content),
        };
        let entry = PreviewItem { name: item.kind.shown(), change };
        if item.kind.is_active() {
            out[slot].active.push(entry);
        } else {
            out[slot].additive.push(entry);
        }
    }
    let rank = |name: &str| paths::CHANNELS.iter().position(|known| *known == name).unwrap_or(usize::MAX);
    out.sort_by(|a, b| rank(&a.channel).cmp(&rank(&b.channel)).then_with(|| a.channel.cmp(&b.channel)));
    out
}

/// What [`restore`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameRestored {
    /// The files written into the game folders.
    pub count: usize,
    /// The files left out: not fit, or no place for them here.
    pub skipped: usize,
    /// The channels of the backup that are not installed here (only names of [`paths::CHANNELS`]).
    pub missing: Vec<String>,
}

/// Puts the files of the game of a backup back: what only adds (saved profiles, character templates) always, what the
/// game works with now (active binding, `attributes.xml`, `user.cfg`) only `with_active`. A backup that holds the
/// controls the old way only goes the old way ([`backup::restore_bindings`]).
///
/// # Errors
///
/// [`BindingsError::Invalid`] where the file is no backup of this program, [`BindingsError::GameNotQuiet`] where the
/// game may run (nothing was written), [`BindingsError::Failed`] with the reason where reading or writing broke off.
pub fn restore(paths: &Paths, source: &str, with_active: bool) -> Result<GameRestored, BindingsError> {
    if backup::check(source).is_none() {
        return Err(BindingsError::Invalid);
    }
    let data = backup::read_archive(source).map_err(BindingsError::Failed)?;
    let entries = zip::entries(&data).map_err(|e| BindingsError::Failed(e.to_string()))?;
    let (planned, mut skipped, old_way) = plan(paths, &data, &entries)?;
    if old_way {
        return backup::restore_bindings(paths, source, with_active, None).map(|done| GameRestored {
            count: done.count,
            skipped: done.skipped,
            missing: Vec::new(),
        });
    }
    let mut missing: Vec<String> = Vec::new();
    let mut work: Vec<(String, Planned)> = Vec::new();
    for item in planned {
        if item.kind.is_active() && !with_active {
            continue;
        }
        let Some(folder) = item.folder.clone() else {
            if paths::CHANNELS.contains(&item.channel.as_str()) && !missing.contains(&item.channel) {
                missing.push(item.channel.clone());
            }
            skipped += 1;
            continue;
        };
        work.push((folder, item));
    }
    if work.is_empty() {
        return Ok(GameRestored { count: 0, skipped, missing });
    }
    // Before the first file is written, not in the middle.
    let refused = |error: WriteError| match error {
        WriteError::Failed(io) => BindingsError::Failed(io.to_string()),
        quiet => BindingsError::GameNotQuiet(quiet.reason()),
    };
    game_files::check_quiet(paths).map_err(refused)?;
    let mut count = 0;
    for (folder, item) in work {
        let Some((target, destination)) = item.target.zip(item.destination) else {
            skipped += 1;
            continue;
        };
        if item.kind == Kind::UserCfg {
            match usercfg::restore_own(paths, &folder, &item.lines, destination.missing) {
                Ok(true) => count += 1,
                Ok(false) => {}
                Err(usercfg::SetError::Write(error)) => return Err(refused(error)),
                Err(usercfg::SetError::Bad(_)) => skipped += 1,
            }
            continue;
        }
        if let Some(parent) = Path::new(&target).parent() {
            fs::create_dir_all(parent).map_err(|e| BindingsError::Failed(e.to_string()))?;
        }
        game_files::write_restore(paths, &target, &item.content, destination.missing).map_err(|error| {
            if let WriteError::Failed(io) = &error {
                errors::record("backup_game.restore", io);
            }
            refused(error)
        })?;
        count += 1;
    }
    Ok(GameRestored { count, skipped, missing })
}

#[cfg(test)]
mod tests;
