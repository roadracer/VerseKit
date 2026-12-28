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

//! The pictures of the elements as textures. A picture is drawn anew only when it changed, in a thread beside the
//! window; until the new one is there the one before stays.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use super::draw::font_files;

/// The Windows font for the signs our own files lack, such as the arrows.
pub(super) fn system_font() -> Option<Vec<u8>> {
    let windows = std::env::var_os("WINDIR")?;
    std::fs::read(std::path::Path::new(&windows).join("Fonts").join("arialbd.ttf")).ok()
}

fn fonts() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        usvg::FontdbResolver::new(|| {
            let mut db = usvg::fontdb::Database::new();
            for file in font_files() {
                db.load_font_data(file.to_vec());
            }
            // Signs the two fonts do not have, as arrows: from Windows, as in the browser, else from our Lato.
            if let Some(bytes) = system_font() {
                db.load_font_data(bytes);
            }
            db.load_font_data(include_bytes!("../../fonts/Lato-Regular.ttf").to_vec());
            db.set_sans_serif_family("Exo 2");
            db.set_serif_family("Exo 2");
            Arc::new(db)
        })
    })
}

/// How much wider a browser on Windows draws letters of a colour on a dark ground, in pixels: the lighter, the more.
fn wider(color: &str) -> f64 {
    let part = |at: usize| color.get(at..at + 2).and_then(|two| u8::from_str_radix(two, 16).ok()).map(f64::from);
    let (Some(r), Some(g), Some(b)) = (part(1), part(3), part(5)) else { return 0.0 };
    (0.34 - (237.0 - (0.299 * r + 0.587 * g + 0.114 * b)) * 0.004).clamp(0.0, 0.36)
}

/// The letters as the approved page shows them: a little stronger, and an arrow from Windows instead of the shorter
/// one of our own file.
fn letters(svg: &str, scale: f64) -> String {
    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    while let Some(start) = rest.find("<text ") {
        let (before, text) = rest.split_at(start);
        out.push_str(before);
        let Some((open, more)) = text.split_once('>') else { break };
        let words = more.split('<').next().unwrap_or_default();
        let fill = open.split_once("fill=\"").and_then(|(_, fill)| fill.split('"').next()).unwrap_or("none");
        let arrow = !words.is_empty() && words.chars().all(|ch| matches!(ch, '\u{2190}'..='\u{2193}'));
        let open =
            if arrow { open.replace("font-family='\"Exo 2\"'", "font-family='Arial, \"Exo 2\"'") } else { open.into() };
        out.push_str(&format!("{open} stroke=\"{fill}\" stroke-width=\"{:.3}\">", wider(fill) / scale.max(0.1)));
        rest = more;
    }
    out.push_str(rest);
    out
}

/// What `svg` draws in a room of `size`, as `pixels`.
pub fn picture(svg: &str, size: [f64; 2], pixels: [usize; 2]) -> Option<ColorImage> {
    let resolvers = usvg::Resolvers { font: fonts(), ..usvg::Resolvers::default() };
    let [w, h] = size;
    let svg = letters(svg, pixels[0] as f64 / w);
    let whole = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">{svg}</svg>"
    );
    let tree = usvg::Tree::from_str(&whole, &usvg::Options::default(), &resolvers).ok()?;
    let mut pixmap = Pixmap::new(pixels[0] as u32, pixels[1] as u32)?;
    let scale = Transform::from_scale(pixels[0] as f32 / w as f32, pixels[1] as f32 / h as f32);
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied(pixels, pixmap.data()))
}

/// One picture asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub key: String,
    pub svg: String,
    pub size: [f64; 2],
    pub pixels: [usize; 2],
}

struct Kept {
    texture: Option<TextureHandle>,
    shown: Wanted,
    busy: bool,
    /// The frame it was asked for last.
    frame: u64,
}

type Done = (Wanted, Option<ColorImage>);

#[derive(Default)]
pub struct Pictures {
    kept: HashMap<String, Kept>,
    jobs: Option<Sender<Wanted>>,
    done: Option<Receiver<Done>>,
    frame: u64,
}

/// How many threads draw beside the window.
const HANDS: usize = 2;
/// How many frames a picture nobody asks for is kept.
const KEPT: u64 = 90;

impl Pictures {
    fn start(&mut self, ctx: &Context) {
        if self.jobs.is_some() || cfg!(test) {
            return;
        }
        let (jobs, waiting) = channel::<Wanted>();
        let (ready, done) = channel::<Done>();
        let waiting = Arc::new(Mutex::new(waiting));
        for _ in 0..HANDS {
            let (waiting, ready, ctx) = (Arc::clone(&waiting), ready.clone(), ctx.clone());
            let _started = std::thread::Builder::new().name("hobokit-desk".into()).spawn(move || {
                loop {
                    let next = waiting.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok(next) = next else { return };
                    let image = picture(&next.svg, next.size, next.pixels);
                    if ready.send((next, image)).is_err() {
                        return;
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(1));
                }
            });
        }
        (self.jobs, self.done) = (Some(jobs), Some(done));
    }

    fn take(&mut self, ctx: &Context, wanted: Wanted, image: Option<ColorImage>) {
        let Some(kept) = self.kept.get_mut(&wanted.key) else { return };
        kept.busy = false;
        if let Some(image) = image {
            match &mut kept.texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                none => *none = Some(ctx.load_texture(&wanted.key, image, TextureOptions::LINEAR)),
            }
            kept.shown = wanted;
        }
    }

    /// Asks for `all` that is shown in this frame. What was never drawn is drawn at once, so no tab opens empty.
    pub fn want(&mut self, ctx: &Context, all: Vec<Wanted>) {
        self.start(ctx);
        self.frame += 1;
        let done: Vec<Done> = self.done.iter().flat_map(Receiver::try_iter).collect();
        for (wanted, image) in done {
            self.take(ctx, wanted, image);
        }
        let mut now = Vec::new();
        for wanted in all {
            let frame = self.frame;
            match self.kept.get_mut(&wanted.key) {
                Some(kept) if kept.texture.is_some() => {
                    kept.frame = frame;
                    if kept.shown != wanted && !kept.busy {
                        match self.jobs.as_ref().filter(|_| !cfg!(test)) {
                            Some(jobs) if jobs.send(wanted.clone()).is_ok() => kept.busy = true,
                            _ => now.push(wanted),
                        }
                    }
                }
                _ => {
                    let blank = Wanted { svg: String::new(), ..wanted.clone() };
                    self.kept.insert(wanted.key.clone(), Kept { texture: None, shown: blank, busy: false, frame });
                    now.push(wanted);
                }
            }
        }
        if !now.is_empty() {
            let hands = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
            let each = now.len().div_ceil(hands);
            let drawn: Vec<Vec<Option<ColorImage>>> = std::thread::scope(|scope| {
                let work: Vec<_> = now
                    .chunks(each)
                    .map(|part| {
                        scope.spawn(move || part.iter().map(|one| picture(&one.svg, one.size, one.pixels)).collect())
                    })
                    .collect();
                work.into_iter().map(|one| one.join().unwrap_or_default()).collect()
            });
            for (wanted, image) in now.into_iter().zip(drawn.into_iter().flatten()) {
                self.take(ctx, wanted, image);
            }
        }
        let frame = self.frame;
        self.kept.retain(|_, kept| kept.frame + KEPT > frame);
    }

    /// A background raster may still be for the previous viewport. A failed
    /// raster must not make its predecessor appear to have the requested size.
    pub fn has_size(&self, key: &str, size: (f64, f64)) -> bool {
        self.kept.get(key).is_some_and(|kept| kept.texture.is_some() && kept.shown.size == [size.0, size.1])
    }

    pub fn texture(&self, key: &str) -> Option<TextureId> {
        self.kept.get(key)?.texture.as_ref().map(TextureHandle::id)
    }
}
