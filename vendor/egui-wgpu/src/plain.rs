//! HoboKit: painting without a graphics card, and leaving out the frames that change nothing. Not part of egui.

use core::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// What a [`Canvas`] is to draw.
pub struct Frame<'a> {
    pub viewport: egui::ViewportId,
    /// In pixels.
    pub size: [u32; 2],
    pub pixels_per_point: f32,
    pub clear: [f32; 4],
    pub primitives: &'a [epaint::ClippedPrimitive],
    pub textures: &'a mut epaint::textures::TexturesDelta,
    /// The window takes blue first.
    pub bgra: bool,
    /// The window lost its picture: it is wanted even if nothing changed.
    pub again: bool,
    /// The window the canvas puts the picture into itself; without it the painter copies the picture.
    pub window: Option<isize>,
}

/// Draws the windows on the processor.
pub trait Canvas {
    /// The whole window, four bytes a pixel, row by row; `None` when it shows the same as before.
    fn paint(&mut self, frame: Frame<'_>) -> Option<&[u8]>;

    /// Forgets all windows but `viewports`.
    fn keep(&mut self, viewports: &egui::ViewportIdSet);
}

type Make = fn() -> Box<dyn Canvas>;

static MAKE: OnceLock<Make> = OnceLock::new();
static TOUCHED: AtomicU64 = AtomicU64::new(0);

/// The canvas used where the adapter is a software renderer.
pub fn offer(make: Make) {
    _ = MAKE.set(make);
}

pub(crate) fn canvas(adapter: &wgpu::Adapter) -> Option<Box<dyn Canvas>> {
    (adapter.get_info().device_type == wgpu::DeviceType::Cpu)
        .then(|| MAKE.get().map(|make| make()))
        .flatten()
}

/// Does the canvas put its pictures into the window itself? A window that lets through what is behind it is left to the
/// painter.
pub(crate) fn direct(adapter: &wgpu::Adapter, transparent: bool) -> bool {
    cfg!(windows)
        && !transparent
        && MAKE.get().is_some()
        && adapter.get_info().device_type == wgpu::DeviceType::Cpu
}

/// Tells that a texture registered with the renderer was drawn anew: the next frame is not left out.
pub fn touch() {
    TOUCHED.fetch_add(1, Ordering::Relaxed);
}

/// What the frame shows, as a number; `None` where that cannot be told.
pub(crate) fn seen(
    size: [u32; 2],
    pixels_per_point: f32,
    clear: [f32; 4],
    primitives: &[epaint::ClippedPrimitive],
) -> Option<u64> {
    let mix = |hash: u64, value: u64| {
        (hash.rotate_left(23) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    };
    let bytes = |mut hash: u64, bytes: &[u8]| {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            hash = mix(hash, u64::from_le_bytes(*word));
        }
        for byte in rest {
            hash = mix(hash, u64::from(*byte));
        }
        mix(hash, bytes.len() as u64)
    };
    let mut hash = mix(
        TOUCHED.load(Ordering::Relaxed),
        (u64::from(size[0]) << 32) | u64::from(size[1]),
    );
    hash = mix(hash, u64::from(pixels_per_point.to_bits()));
    hash = bytes(hash, bytemuck::cast_slice(&clear));
    for epaint::ClippedPrimitive { clip_rect, primitive } in primitives {
        let epaint::Primitive::Mesh(mesh) = primitive else {
            return None;
        };
        let clip = [clip_rect.min.x, clip_rect.min.y, clip_rect.max.x, clip_rect.max.y];
        hash = bytes(hash, bytemuck::cast_slice(&clip));
        hash = match mesh.texture_id {
            epaint::TextureId::Managed(id) => mix(hash, id << 1),
            epaint::TextureId::User(id) => mix(hash, (id << 1) | 1),
        };
        hash = bytes(hash, bytemuck::cast_slice(&mesh.indices));
        hash = bytes(hash, bytemuck::cast_slice(&mesh.vertices));
    }
    Some(hash)
}
