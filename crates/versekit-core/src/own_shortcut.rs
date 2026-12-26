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

//! The shortcut of the program on the desktop (Windows). HoboKit was called VerseKit: a shortcut `VerseKit.lnk` that
//! starts this very program takes the name and the symbol of now. A shortcut that starts anything else, or this
//! program with switches of its own, is not touched, and neither is one of another name.
//!
//! Windows keeps the pictures of program files by their path, so a program file exchanged at its place goes on
//! showing the old one: [`refresh_icons`] tells the shell to read them again.

use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IPersistFile, STGM_READWRITE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_RoamingAppData, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM,
    SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath, SLGP_RAWPATH, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result};

const FORMER: &str = "VerseKit.lnk";
const NOW: &str = "HoboKit.lnk";
const ABOUT: &str = "HoboKit · Hobo Security";
/// The symbol of the program file by the number of its resource, not by its place in the file (`0`): the shell keeps
/// both apart, so a shortcut set to it does not show a picture kept from before.
const SYMBOL: i32 = -1;

/// The desktop of this user, also where it was moved (OneDrive).
pub fn desktop() -> Option<PathBuf> {
    known(&FOLDERID_Desktop)
}

/// Where Windows keeps the shortcuts pinned to the taskbar.
pub fn taskbar() -> Option<PathBuf> {
    Some(known(&FOLDERID_RoamingAppData)?.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the id lives through the call; the text returned is ours and freed after it was copied.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        path.map(PathBuf::from)
    }
}

/// Renames the shortcut `VerseKit.lnk` in `folder` that starts `program`; whether it did. Where `HoboKit.lnk` starts
/// the program already, the old one goes.
pub fn rename_former(folder: &Path, program: &Path) -> bool {
    let former = folder.join(FORMER);
    if !former.is_file() {
        return false;
    }
    let _com = Com::start();
    let Ok(link) = Link::open(&former) else { return false };
    if !link.starts(program) {
        return false;
    }
    let now = folder.join(NOW);
    if now.is_file() {
        let twin = Link::open(&now).is_ok_and(|link| link.starts(program));
        return twin && std::fs::remove_file(&former).is_ok();
    }
    // The new one is written whole before the old one goes; a failure leaves the old one as it is.
    if link.dress(program).and_then(|()| link.save(&now)).is_err() {
        let _ = std::fs::remove_file(&now);
        return false;
    }
    std::fs::remove_file(&former).is_ok()
}

/// Gives the shortcuts in `folder` that start `program` its symbol of now; how many had another. A pinned one keeps
/// the picture from the day it was pinned otherwise, whatever the program file holds. One with a symbol the player
/// chose stays as it is.
pub fn dress_pinned(folder: &Path, program: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let _com = Com::start();
    let mut dressed = 0;
    for path in entries.flatten().map(|entry| entry.path()) {
        if !path.extension().is_some_and(|end| end.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        let Ok(link) = Link::open(&path) else { continue };
        if link.starts(program)
            && link.wears_former(program)
            && link.dress(program).and_then(|()| link.save(&path)).is_ok()
        {
            dressed += 1;
            let name = HSTRING::from(path.as_os_str());
            // SAFETY: the name lives through the call.
            unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None) };
        }
    }
    dressed
}

/// Has the shell read the pictures of the program file again.
pub fn refresh_icons(program: &Path) {
    let path = HSTRING::from(program.as_os_str());
    // SAFETY: the path lives through the call; the second call takes none.
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(path.as_ptr().cast()), None);
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

/// COM for this thread while it lives.
struct Com(bool);

impl Com {
    fn start() -> Com {
        // SAFETY: balanced by the drop where it succeeded.
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: the start of this thread succeeded.
            unsafe { CoUninitialize() };
        }
    }
}

struct Link(IShellLinkW);

impl Link {
    fn new() -> Result<Link> {
        // SAFETY: a class of the system, asked for by the interface it has.
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.map(Link)
    }

    fn open(path: &Path) -> Result<Link> {
        let link = Link::new()?;
        let name = HSTRING::from(path.as_os_str());
        // SAFETY: the name lives through the call.
        unsafe { link.0.cast::<IPersistFile>()?.Load(&name, STGM_READWRITE)? };
        Ok(link)
    }

    /// Whether it starts `program`, without switches.
    fn starts(&self, program: &Path) -> bool {
        let mut path = [0u16; 1024];
        let mut arguments = [0u16; 1024];
        let mut found = WIN32_FIND_DATAW::default();
        // SAFETY: both fields and the data live through the calls, which are told their length.
        let read = unsafe {
            self.0.GetPath(&mut path, &mut found, SLGP_RAWPATH.0 as u32).is_ok()
                && self.0.GetArguments(&mut arguments).is_ok()
        };
        let (path, arguments) = (text(&path), text(&arguments));
        let same = |a: &Path| match (a.canonicalize(), program.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        read && arguments.trim().is_empty() && !path.is_empty() && same(Path::new(&path))
    }

    /// Whether it shows the program file by a place in it, the way Windows and the versions before set it.
    fn wears_former(&self, program: &Path) -> bool {
        let mut file = [0u16; 1024];
        let mut index = 0;
        // SAFETY: the text lives through the call.
        if unsafe { self.0.GetIconLocation(&mut file, &mut index) }.is_err() {
            return false;
        }
        let file = text(&file);
        file.is_empty() || (index != SYMBOL && Path::new(&file).canonicalize().ok() == program.canonicalize().ok())
    }

    /// The symbol of the program, unless the player gave the shortcut one of another file, and the text on hover.
    fn dress(&self, program: &Path) -> Result<()> {
        let mut file = [0u16; 1024];
        let mut index = 0;
        // SAFETY: the texts live through the calls.
        unsafe {
            self.0.GetIconLocation(&mut file, &mut index)?;
            let file = text(&file);
            if file.is_empty() || Path::new(&file).canonicalize().ok() == program.canonicalize().ok() {
                self.0.SetIconLocation(&HSTRING::from(program.as_os_str()), SYMBOL)?;
            }
            self.0.SetDescription(&HSTRING::from(ABOUT))
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let name = HSTRING::from(path.as_os_str());
        // SAFETY: the name lives through the call.
        unsafe { self.0.cast::<IPersistFile>()?.Save(PCWSTR(name.as_ptr()), true) }
    }
}

fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(&wide[..wide.iter().position(|c| *c == 0).unwrap_or(wide.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(at: &Path, program: &Path, arguments: &str) {
        let link = Link::new().expect("the class of the shortcuts");
        // SAFETY: the texts live through the calls.
        unsafe {
            link.0.SetPath(&HSTRING::from(program.as_os_str())).expect("path");
            link.0.SetArguments(&HSTRING::from(arguments)).expect("arguments");
            link.0.SetIconLocation(&HSTRING::from(program.as_os_str()), 0).expect("icon");
            link.0.SetDescription(&HSTRING::from("HoboKit 5.13.3 r4")).expect("text");
        }
        link.save(at).expect("saved");
    }

    #[test]
    fn only_the_shortcut_of_this_program_takes_the_new_name_and_no_second_one_stays() {
        let _com = Com::start();
        let folder = crate::testdir::Dir::new("own-shortcut");
        let desktop = folder.path().to_path_buf();
        let (own, other) = (desktop.join("HoboKit.exe"), desktop.join("other").join("VerseKit.exe"));
        std::fs::create_dir(desktop.join("other")).expect("folder");
        for program in [&own, &other] {
            std::fs::write(program, b"MZ").expect("program");
        }
        let (former, now) = (desktop.join(FORMER), desktop.join(NOW));
        assert!(!rename_former(&desktop, &own), "nothing there");
        // Of another program, or with switches of its own: stays.
        for (program, arguments) in [(&other, ""), (&own, "--daten D:\\Kopie")] {
            shortcut(&former, program, arguments);
            assert!(!rename_former(&desktop, &own));
            assert!(former.is_file() && !now.exists());
        }
        shortcut(&former, &own, "");
        assert!(rename_former(&desktop, &own));
        assert!(!former.exists() && now.is_file());
        let link = Link::open(&now).expect("the new one");
        let mut about = [0u16; 200];
        // SAFETY: the field lives through the call.
        unsafe { link.0.GetDescription(&mut about) }.expect("text");
        assert!(link.starts(&own) && text(&about) == ABOUT);
        // Pinned: a symbol by place is exchanged once, one of another program or of the player stays.
        let bar = desktop.join("bar");
        std::fs::create_dir(&bar).expect("folder");
        shortcut(&bar.join("a.lnk"), &own, "");
        shortcut(&bar.join("b.lnk"), &other, "");
        assert_eq!((dress_pinned(&bar, &own), dress_pinned(&bar, &own)), (1, 0));
        // Both there: the old one goes. A foreign HoboKit.lnk keeps its name and the old one stays.
        shortcut(&former, &own, "");
        assert!(rename_former(&desktop, &own) && !former.exists());
        shortcut(&now, &other, "");
        shortcut(&former, &own, "");
        assert!(!rename_former(&desktop, &own) && former.is_file());
    }
}
