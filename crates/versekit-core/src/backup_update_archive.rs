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

//! Publish and retain the exact profile ZIP through the executable switch.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use ring::digest::{self, Digest, SHA256};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileIdInfo,
    GetFileInformationByHandleEx, SetFileInformationByHandle,
};

use crate::windows_pinned::{open_pinned, pin_archive_folder, rename_pinned};
use crate::{errors, jsonio, writeguard};

pub(super) fn prepare_folder(folder: &Path) -> io::Result<Vec<File>> {
    jsonio::check_making_dirs(&folder.to_string_lossy())?;
    pin_archive_folder(folder)
}

/// An update archive with its file and ancestors held until the executable switch.
#[derive(Debug)]
pub struct UpdateArchive {
    path: PathBuf,
    file: File,
    directories: Vec<File>,
    expected: Digest,
    keep: bool,
}

impl UpdateArchive {
    pub(super) fn publish(path: PathBuf, directories: Vec<File>, bytes: &[u8]) -> io::Result<Self> {
        let parent = path.parent().ok_or_else(|| io::Error::other("archive has no parent folder"))?;
        let name = path.file_name().ok_or_else(|| io::Error::other("archive has no file name"))?;
        // std opens long DOS paths transparently, while the raw Windows rename needs an extended path.
        let destination = parent.canonicalize()?.join(name);
        let temp = path.with_extension("zip.teil");
        writeguard::check("open-w", &temp.to_string_lossy())?;
        writeguard::check("replace", &path.to_string_lossy())?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&temp)?;
        let mut archive = Self { path, file, directories, expected: digest::digest(&SHA256, bytes), keep: false };
        archive.file.write_all(bytes)?;
        archive.file.sync_all()?;
        // Use the writer's handle and refuse an occupied destination. No process may write or unlink
        // either name, including between publication and the executable switch.
        rename_pinned(&archive.file, &destination, false)?;
        Ok(archive)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Check the published path still opens the exact file and contains the generated ZIP bytes.
    /// The writer and ancestor handles keep the checked state in place while the caller commits.
    pub fn verify(&self) -> io::Result<()> {
        for dir in &self.directories {
            if dir.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::Error::other("update archive directory became a reparse point"));
            }
        }
        // Our writer already requested write and delete access. This reader must share those rights
        // with that handle, which itself continues to deny both rights to any new opener.
        let mut reader = open_pinned(&self.path, false, false, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)?;
        if file_id(&reader)? != file_id(&self.file)? {
            return Err(io::Error::other("update archive path changed"));
        }
        let mut actual = digest::Context::new(&SHA256);
        let mut chunk = [0; 64 * 1024];
        loop {
            let count = reader.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            actual.update(&chunk[..count]);
        }
        if actual.finish().as_ref() != self.expected.as_ref() {
            return Err(io::Error::other("update archive contents changed"));
        }
        Ok(())
    }

    /// Retain the archive after the executable switch has committed.
    pub fn keep(mut self) {
        self.keep = true;
    }
}

impl Drop for UpdateArchive {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        // Remove the object we created, even if publication failed or the name was occupied.
        let info = FILE_DISPOSITION_INFO { DeleteFile: true.into() };
        // SAFETY: The handle is live and the buffer has the type and size for FileDispositionInfo.
        if unsafe {
            SetFileInformationByHandle(
                self.file.as_raw_handle(),
                FileDispositionInfo,
                std::ptr::from_ref(&info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        } == 0
        {
            errors::record("backup.update_cleanup", &io::Error::last_os_error());
        }
    }
}

fn file_id(file: &File) -> io::Result<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: The handle is live and info is an initialized buffer of the size for FileIdInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((info.VolumeSerialNumber, info.FileId.Identifier))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Seek;
    use std::os::windows::ffi::OsStrExt;

    fn archive_folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("versekit-archive-{name}-{}", crate::testdir::run_tag()))
    }

    #[test]
    fn occupied_names_leave_existing_files_in_place() {
        let folder = archive_folder("collision");
        let target = folder.join("archive.zip");
        let temp = target.with_extension("zip.teil");
        fs::create_dir(&folder).unwrap();
        fs::write(&temp, b"other temporary file").unwrap();
        let publish = || UpdateArchive::publish(target.clone(), prepare_folder(&folder).unwrap(), b"new archive");
        assert!(publish().is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"other temporary file");
        fs::remove_file(&temp).unwrap();

        fs::write(&target, b"other archive").unwrap();
        assert!(publish().is_err());
        assert_eq!(fs::read(&target).unwrap(), b"other archive");
        assert!(!temp.exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn verification_checks_the_published_file_id_and_zip_contents() {
        let root = archive_folder("identity");
        let folder = root.join("x".repeat(220));
        let target = folder.join("archive.zip");
        assert!(target.as_os_str().encode_wide().count() > 260);
        let other_path = folder.join("other.zip");
        let bytes = b"expected ZIP bytes";
        let mut archive = UpdateArchive::publish(target.clone(), prepare_folder(&folder).unwrap(), bytes).unwrap();
        archive.verify().unwrap();

        fs::write(&other_path, bytes).unwrap();
        archive.path = other_path.clone();
        assert_eq!(archive.verify().unwrap_err().to_string(), "update archive path changed");
        archive.path = folder.join("missing.zip");
        assert_eq!(archive.verify().unwrap_err().kind(), io::ErrorKind::NotFound);

        archive.path = target.clone();
        archive.file.rewind().unwrap();
        archive.file.write_all(b"changed").unwrap();
        assert_eq!(archive.verify().unwrap_err().to_string(), "update archive contents changed");
        drop(archive);
        assert!(!target.exists());
        assert_eq!(fs::read(other_path).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }
}
