//! The native window of an egui app, painted by `egui-metal`.
//!
//! One window per process: [`run`] opens it where the last launch left it, paints it when
//! egui asks to and returns once it is closed.
#![cfg(target_os = "macos")]

mod dock;
mod event_loop;
mod geometry;
mod quit;
mod window;

use std::path::PathBuf;
use std::sync::Arc;

use raw_window_handle::{HandleError, HasWindowHandle, WindowHandle};
use winit::window::Window;

pub use event_loop::run;

pub trait App {
    /// Every frame, before [`ui`](Self::ui); alone on a hidden, minimized or covered window.
    fn logic(&mut self, ctx: &egui::Context, frame: &Frame);

    /// `ui` covers the whole window.
    fn ui(&mut self, ui: &mut egui::Ui, frame: &Frame);

    fn raw_input_hook(&mut self, _ctx: &egui::Context, _input: &mut egui::RawInput) {}

    /// From time to time, and before the app is dropped.
    fn save(&mut self) {}

    /// Closing now would end something: [`ask_to_close`](Self::ask_to_close) comes first.
    fn holds_close(&self) -> bool {
        false
    }

    /// The user closes the window or quits while the app [holds](Self::holds_close) it: up
    /// to it to close with [`egui::ViewportCommand::Close`], once it holds it no more.
    fn ask_to_close(&mut self) {}

    /// Once, before the last [`save`](Self::save).
    fn on_exit(&mut self) {}
}

pub struct Options {
    /// The title of the app's menu.
    pub app_name: String,
    pub viewport: egui::ViewportBuilder,
    /// Where the window's position and size are kept.
    pub geometry_file: Option<PathBuf>,
}

/// The window as the app sees it while it draws.
pub struct Frame {
    window: Option<Arc<Window>>,
    cpu_seconds: Option<f32>,
}

impl Frame {
    /// Without a window: the app is driven by a test.
    pub fn headless() -> Self {
        Self {
            window: None,
            cpu_seconds: None,
        }
    }

    /// What the previous frame took, the wait for the display left out.
    pub fn cpu_seconds(&self) -> Option<f32> {
        self.cpu_seconds
    }
}

impl HasWindowHandle for Frame {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.window
            .as_ref()
            .ok_or(HandleError::NotSupported)?
            .window_handle()
    }
}

#[derive(Debug)]
pub enum Error {
    EventLoop(winit::error::EventLoopError),
    Window(winit::error::OsError),
    Painter(egui_metal::PainterError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EventLoop(err) => write!(f, "event loop: {err}"),
            Self::Window(err) => write!(f, "window: {err}"),
            Self::Painter(err) => write!(f, "painter: {err}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<winit::error::EventLoopError> for Error {
    fn from(err: winit::error::EventLoopError) -> Self {
        Self::EventLoop(err)
    }
}

impl From<winit::error::OsError> for Error {
    fn from(err: winit::error::OsError) -> Self {
        Self::Window(err)
    }
}

impl From<egui_metal::PainterError> for Error {
    fn from(err: egui_metal::PainterError) -> Self {
        Self::Painter(err)
    }
}
