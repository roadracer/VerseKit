# egui-wgpu 0.38.0, changed for HoboKit

The crate `egui-wgpu` 0.38.0 of https://github.com/emilk/egui (MIT OR Apache-2.0), with these changes:

- `src/plain.rs` (new): the interface of a canvas that draws the windows on the processor, and the number that tells
  whether a frame shows anything new.
- `src/winit.rs`: where the adapter is a software renderer the canvas draws and puts its picture into the window (into a
  transparent one it is copied by the painter);
  a frame that shows the same as the one before is not painted.
- `src/lib.rs`: the new module.

The canvas itself is `crates/versekit-ui/src/canvas.rs`. The root `Cargo.toml` puts this copy in the place of the
published crate; with another version of egui the changes, marked `HoboKit`, are carried over.
