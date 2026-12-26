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

//! Lets the keys of a button go where the overlay cannot: it hangs, it panicked, or the system ends it. It only ever
//! sends keys up, and only those the overlay pressed.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use versekit_core::key_send::{self, KeyEvent};

/// The overlay draws several times a second while a key is down; silent for this long it hangs.
const SILENT: Duration = Duration::from_millis(800);
const LOOK: Duration = Duration::from_millis(100);

/// The keys that are down now.
struct Down {
    up: Vec<KeyEvent>,
    beat: Instant,
}

impl Down {
    fn lost(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.beat) >= SILENT
    }
}

static DOWN: Mutex<Option<Down>> = Mutex::new(None);

/// The keys `up` would let go are about to go down.
pub fn watch(up: Vec<KeyEvent>) {
    versekit_core::crash::on_breakdown(release_now);
    *DOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Down { up, beat: Instant::now() });
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(LOOK);
            let mut down = DOWN.lock().unwrap_or_else(PoisonError::into_inner);
            match &*down {
                None => return,
                Some(keys) if keys.lost(Instant::now()) => {
                    if key_send::send_player_keys(&keys.up).is_ok() {
                        *down = None;
                        return;
                    }
                }
                Some(_) => (),
            }
        }
    });
}

/// The overlay still draws.
pub fn beat() {
    if let Some(down) = DOWN.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        down.beat = Instant::now();
    }
}

/// The keys are up.
pub fn done() {
    *DOWN.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The program breaks down: the keys go up now. Never waits, as the broken thread may hold the lock.
fn release_now() {
    if let Ok(mut down) = DOWN.try_lock()
        && let Some(keys) = down.take()
    {
        let _ = key_send::send_player_keys(&keys.up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_overlay_that_fell_silent_has_lost_its_keys() {
        let now = Instant::now();
        let down = Down { up: Vec::new(), beat: now };
        assert!(!down.lost(now) && !down.lost(now + SILENT / 2));
        assert!(down.lost(now + SILENT));
    }
}
