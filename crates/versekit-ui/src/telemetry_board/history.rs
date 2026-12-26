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

//! What the player changed on the presets since the window opened, to take it back and to do it again. It compares the
//! presets from frame to frame, so every way to change them is in it.

use std::time::{Duration, Instant};

use versekit_core::overlay_tabs::Window;
use versekit_core::telemetry::board::Preset;

/// The most steps kept.
const MOST: usize = 60;
/// Changes this close to each other are one: a size drawn with the pointer, a word typed.
const TOGETHER: Duration = Duration::from_millis(400);

/// The place of the window of a group: its number, how it was, how it is.
pub(super) type Placed = (u16, Option<Window>, Window);

/// One change, with what it takes to go back or on over it.
struct Step {
    presets: Vec<Preset>,
    chosen: usize,
    windows: Vec<Placed>,
}

/// What the board takes over after a step back or on.
pub(super) struct Taken {
    pub presets: Vec<Preset>,
    pub chosen: usize,
    /// The places of windows to write; `None` for one that had none.
    pub windows: Vec<(u16, Option<Window>)>,
}

#[derive(Default)]
pub(super) struct History {
    /// The presets as last seen.
    seen: Option<(Vec<Preset>, usize)>,
    /// How they stood when the window opened.
    first: Vec<Preset>,
    /// The first place of each window moved since then.
    first_windows: Vec<(u16, Option<Window>)>,
    back: Vec<Step>,
    ahead: Vec<Step>,
    last: Option<Instant>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.ahead.is_empty()
    }

    /// Takes over what changed without the player changing it here, so it is no step of its own.
    pub fn follow(&mut self, change: impl Fn(&mut [Preset])) {
        if let Some((seen, _)) = &mut self.seen {
            change(seen);
        }
    }

    /// Looks at the presets after a frame.
    pub fn look(&mut self, presets: &[Preset], chosen: usize, windows: Vec<Placed>, now: Instant) {
        let Some((seen, at)) = &mut self.seen else {
            self.first = presets.to_vec();
            self.seen = Some((presets.to_vec(), chosen));
            return;
        };
        if seen == presets && windows.is_empty() {
            *at = chosen;
            return;
        }
        for (number, before, _) in &windows {
            if !self.first_windows.iter().any(|(known, _)| known == number) {
                self.first_windows.push((*number, *before));
            }
        }
        let same = *at == chosen && self.last.is_some_and(|last| now.saturating_duration_since(last) < TOGETHER);
        let before = std::mem::replace(seen, presets.to_vec());
        let from = std::mem::replace(at, chosen);
        self.last = Some(now);
        self.ahead.clear();
        match self.back.last_mut().filter(|_| same) {
            Some(step) => {
                for (number, before, after) in windows {
                    match step.windows.iter_mut().find(|(known, ..)| *known == number) {
                        Some(known) => known.2 = after,
                        None => step.windows.push((number, before, after)),
                    }
                }
            }
            None => self.back.push(Step { presets: before, chosen: from, windows }),
        }
        if self.back.len() > MOST {
            self.back.remove(0);
        }
    }

    /// One step back.
    pub fn undo(&mut self) -> Option<Taken> {
        let step = self.back.pop()?;
        let (now, at) = self.seen.replace((step.presets.clone(), step.chosen))?;
        let windows = step.windows.iter().map(|(number, before, _)| (*number, *before)).collect();
        self.ahead.push(Step { presets: now, chosen: at, windows: step.windows });
        self.last = None;
        Some(Taken { presets: step.presets, chosen: step.chosen, windows })
    }

    /// The step taken back, again.
    pub fn redo(&mut self) -> Option<Taken> {
        let step = self.ahead.pop()?;
        let (now, at) = self.seen.replace((step.presets.clone(), step.chosen))?;
        let windows = step.windows.iter().map(|(number, _, after)| (*number, Some(*after))).collect();
        self.back.push(Step { presets: now, chosen: at, windows: step.windows });
        self.last = None;
        Some(Taken { presets: step.presets, chosen: step.chosen, windows })
    }

    /// Everything as it was when the window opened; itself a step that can be taken back. `place` tells where a window
    /// stands now.
    pub fn restore(&mut self, place: impl Fn(u16) -> Option<Window>) -> Option<Taken> {
        let (seen, at) = self.seen.clone()?;
        let chosen = at.min(self.first.len().saturating_sub(1));
        let windows: Vec<(u16, Option<Window>)> = self.first_windows.clone();
        let moved = windows.iter().filter_map(|(number, first)| {
            let now = place(*number);
            let after = first.or_else(|| now.map(|now| Window { out: false, ..now }))?;
            Some((*number, now, after))
        });
        self.back.push(Step { presets: seen, chosen: at, windows: moved.collect() });
        self.ahead.clear();
        self.last = None;
        self.seen = Some((self.first.clone(), chosen));
        Some(Taken { presets: self.first.clone(), chosen, windows })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use versekit_core::overlay::Rect;
    use versekit_core::telemetry::board::{Board, Kind};

    #[test]
    fn every_change_goes_back_and_on_and_close_ones_go_together() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut presets = Board::shipped().presets;
        let first = presets.clone();
        let mut history = History::default();
        history.look(&presets, 0, Vec::new(), at(0));
        assert!(!history.can_undo() && history.undo().is_none() && history.redo().is_none());
        presets[0].tiles.remove(0);
        history.look(&presets, 0, Vec::new(), at(1000));
        let one = presets.clone();
        // A size drawn in small steps.
        for step in 0..4 {
            presets[0].tiles[0].cells = (step + 1, 3);
            history.look(&presets, 0, Vec::new(), at(3000 + u64::from(step) * 100));
        }
        let two = presets.clone();
        let place = |x| Window { rect: Rect::new(x, 0, 300, 200), out: true };
        history.look(&presets, 2, Vec::new(), at(5000));
        history.look(&presets, 2, vec![(1, None, place(5))], at(6000));

        assert_eq!(history.undo().expect("the window").windows, [(1, None)]);
        assert_eq!(history.undo().expect("the size").presets, one);
        let back = history.undo().expect("the tile");
        assert_eq!((back.presets, back.chosen), (first.clone(), 0));
        assert!(!history.can_undo());
        assert_eq!(history.redo().expect("the tile").presets, one);
        assert_eq!(history.redo().expect("the size").presets, two);
        assert_eq!(history.redo().expect("the window").windows, [(1, Some(place(5)))]);
        assert!(!history.can_redo());

        // Back to the start in one step, which goes back too.
        let all = history.restore(|_| Some(place(5))).expect("the start");
        assert_eq!((all.presets, all.windows), (first, vec![(1, None)]));
        let again = history.undo().expect("before it");
        assert_eq!((again.presets, again.windows), (two, vec![(1, Some(place(5)))]));

        // A new change leaves nothing to do again.
        let mut other = presets.clone();
        other.push(Preset::shipped(Kind::Ground));
        history.look(&other, 2, Vec::new(), at(9000));
        assert!(history.can_undo() && !history.can_redo());
    }
}
