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

//! The keys of the player as the game has them, and the one way they go to the game: for the buttons of the overlay and
//! for those of the desk.

use std::fs;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, SystemTime};

use versekit_core::controls::{Profile, Timing};
use versekit_core::game_binding::{self, How};
use versekit_core::game_keys::Key;
use versekit_core::key_send::{self, KeyEvent, SendError};
use versekit_core::paths::Paths;
use versekit_core::streamdeck_keys::{KeySink, MARGIN, SHORTEST};
use versekit_core::telemetry::controls::Guard;
use versekit_core::{joysticks, joysticks_mode, screen_grab};

use crate::key_rescue;

/// The timing, in milliseconds, of an action that is done only while its key is held: longer than any click.
const HELD_ONLY: u32 = 1000;
/// The longest a single press keeps a key down.
const LONGEST: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMark {
    pub path: String,
    pub size: u64,
    pub modified: SystemTime,
}

impl FileMark {
    pub fn read(path: String) -> Option<Self> {
        let info = fs::metadata(&path).ok()?;
        Some(Self { path, size: info.len(), modified: info.modified().ok()? })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMark {
    pub folder: String,
    pub archive: FileMark,
    pub own: Option<FileMark>,
}

impl ProfileMark {
    pub fn read(paths: &Paths) -> Option<Self> {
        let folder = paths.game_folder()?;
        let archive = FileMark::read(paths.archive_file()?)?;
        let own = match joysticks::actionmaps_path(paths, Some(&folder)) {
            Some(path) => Some(FileMark::read(path)?),
            None => None,
        };
        Some(Self { folder, archive, own })
    }
}

pub struct Binding {
    pub how: How,
    pub timing: Option<Timing>,
}

impl Binding {
    pub fn resolve(action: &str, own: &[(String, Vec<joysticks::Binding>)], profile: &Profile) -> Self {
        let binding = game_binding::resolve(action, own, profile);
        let default = Some(profile.timing_of(action));
        let timing = match &binding.how {
            How::Keyboard { input, .. } if binding.own => {
                let mut matching = own
                    .iter()
                    .flat_map(|(_, bindings)| bindings)
                    .filter(|line| {
                        line.action == action
                            && profile.stands_in(action, &line.section)
                            && matches!(line.kind, joysticks::Kind::Keyboard | joysticks::Kind::Mouse)
                            && line.input.eq_ignore_ascii_case(input)
                    })
                    .map(|line| match line.activation_mode.as_deref() {
                        None => default,
                        Some(joysticks_mode::PRESS) => Some(Timing::Follow),
                        Some(_) => None,
                    });
                // The same chord in more than one map can be used only when the bindings agree on its timing.
                matching.next().flatten().filter(|timing| matching.all(|other| other == Some(*timing)))
            }
            _ => default,
        };
        // Never sent as a click: that would be the other action on the same key, one step instead of all.
        let held = versekit_core::telemetry::controls::all().any(|control| control.action == action && control.held());
        let timing = if held && timing == Some(Timing::Follow) { Some(Timing::AtLeast(HELD_ONLY)) } else { timing };
        Self { how: binding.how, timing }
    }

    pub fn keyboard_chord(&self) -> Option<&[Key]> {
        match &self.how {
            How::Keyboard { keys, .. } if !keys.is_empty() && !keys.iter().any(Key::is_mouse) => Some(keys),
            _ => None,
        }
    }

    pub fn single_press(&self) -> Option<(&[Key], Duration)> {
        let keys = self.keyboard_chord()?;
        let duration = match self.timing? {
            Timing::Follow => MARGIN,
            Timing::Within(ms) if Duration::from_millis(ms.into()) > SHORTEST => SHORTEST,
            Timing::AtLeast(ms) if Duration::from_millis(ms.into()) + MARGIN <= LONGEST => {
                Duration::from_millis(ms.into()) + MARGIN
            }
            _ => return None,
        };
        Some((keys, duration))
    }

    /// The keys that stay down as long as a button does; none where the game counts the presses or wants them short.
    pub fn held_press(&self) -> Option<&[Key]> {
        matches!(self.timing?, Timing::Follow | Timing::AtLeast(_)).then(|| self.keyboard_chord()).flatten()
    }

    /// Whether the player's key can carry out a press of this kind.
    pub fn by_key(&self, guard: Guard) -> bool {
        self.single_press().is_some() || guard == Guard::Down && self.held_press().is_some()
    }
}

/// Down events require a known executable from the active profile's channel. Ups are still sent after focus loss.
pub struct ForegroundKeys<'a> {
    folder: &'a str,
    rejected_down: std::sync::atomic::AtomicBool,
}

impl<'a> ForegroundKeys<'a> {
    pub fn new(folder: &'a str) -> Self {
        Self { folder, rejected_down: false.into() }
    }
}

impl KeySink for ForegroundKeys<'_> {
    fn game_in_front(&self) -> bool {
        !self.folder.is_empty() && screen_grab::foreground_game_matches(self.folder)
    }

    fn send(&self, events: &[KeyEvent]) -> Result<(), SendError> {
        if events.iter().any(|event| !event.up) && !self.game_in_front() {
            self.rejected_down.store(true, Relaxed);
            return Err(SendError("game left the foreground".into()));
        }
        if self.rejected_down.swap(false, Relaxed) {
            return Ok(());
        }
        // The rescue knows the keys before they go down, and forgets them once they are up.
        let up = events.iter().all(|event| event.up);
        if !up {
            key_rescue::watch(events.iter().rev().map(|event| KeyEvent { up: true, ..*event }).collect());
        }
        let sent = key_send::send_player_keys(events);
        if up && sent.is_ok() {
            key_rescue::done();
        }
        sent
    }
}
