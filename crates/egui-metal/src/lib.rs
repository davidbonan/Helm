//! Paints egui with Metal.
//!
//! A window-sized buffer is what an egui app spends most of its memory on: 87 MB each on
//! a 5K display. OpenGL keeps five of them, a `CAMetalLayer` two or three for good. Here
//! the buffers are helm's own `IOSurface`s ([`swapchain`]): two while frames follow each
//! other, a third only when the screen holds both, one when the window rests.
#![cfg(target_os = "macos")]

mod display_link;
mod iosurface;
mod painter;
mod renderer;
mod swapchain;
mod textures;

pub use painter::{Painter, PainterError};
pub use renderer::{FrameBuffers, Renderer, Target};
