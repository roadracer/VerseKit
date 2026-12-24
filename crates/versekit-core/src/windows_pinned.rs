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

//! Windows handle-based file and directory protection for the portable updater.

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfo, SetFileInformationByHandle,
};

/// No other handle can write or delete this file or directory while the handle lives.
pub fn pinned(path: &Path, directory: bool, rename: bool) -> io::Result<File> {
    open_pinned(path, directory, rename, FILE_SHARE_READ)
}

pub(crate) fn open_pinned(path: &Path, directory: bool, rename: bool, share: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | if rename { DELETE } else { 0 })
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | if directory { FILE_FLAG_BACKUP_SEMANTICS } else { 0 })
        .open(path)?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !(if directory { metadata.is_dir() } else { metadata.is_file() })
    {
        return Err(io::Error::other("expected a regular file or directory"));
    }
    Ok(file)
}

/// Pin from the drive root down, so each subsequent open traverses only directories already protected.
pub fn pin_directories(directory: &Path, rename_destination: Option<&Path>) -> io::Result<Vec<File>> {
    pin_tree(directory, |dir| {
        // Windows opens a rename destination for FILE_ADD_FILE. Its pinned stage child keeps the
        // directory nonempty, and Windows cannot set a reparse point on a nonempty directory.
        let share = FILE_SHARE_READ | if Some(dir) == rename_destination { FILE_SHARE_WRITE } else { 0 };
        open_pinned(dir, true, false, share)
    })
}

pub(crate) fn pin_archive_folder(directory: &Path) -> io::Result<Vec<File>> {
    if directory.components().any(|component| component == Component::ParentDir) {
        return Err(io::Error::other("expected an absolute archive folder without parent traversal"));
    }
    // The portable EXE can share an ancestor with a relocated profile. Allow Windows to open a
    // destination for FILE_ADD_FILE there, while continuing to deny directory deletion and rename.
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    pin_tree(directory, |dir| match open_pinned(dir, true, false, share) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match std::fs::create_dir(dir) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
            open_pinned(dir, true, false, share)
        }
        result => result,
    })
}

fn pin_tree(directory: &Path, open: impl FnMut(&Path) -> io::Result<File>) -> io::Result<Vec<File>> {
    if !directory.is_absolute()
        || !matches!(directory.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        return Err(io::Error::other("expected a local drive path"));
    }
    let mut ancestors: Vec<_> = directory.ancestors().filter(|path| path.has_root()).collect();
    ancestors.reverse();
    ancestors.into_iter().map(open).collect()
}

/// Rename the open object itself. No pathname lookup of the source occurs during the commit.
pub fn rename_pinned(file: &File, destination: &Path, replace: bool) -> io::Result<()> {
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
