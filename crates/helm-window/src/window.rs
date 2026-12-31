use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{FullOutput, ViewportEvent, ViewportId, ViewportInfo};
use egui_metal::Painter;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::event_loop::Next;
use crate::geometry::Geometry;
use crate::{dock, quit, App, Error, Frame, Options};

const SAVE_EVERY: Duration = Duration::from_secs(30);
/// What shows where the app paints nothing.
const BACKDROP: egui::Color32 = egui::Color32::from_rgba_premultiplied(8, 8, 8, 180);
/// A minimized window is not paced by the display and would take a whole core.
const HIDDEN_PACE: Duration = Duration::from_millis(10);

/// The window and the app in it.
pub(crate) struct AppWindow<'app> {
    app: Box<dyn App + 'app>,
    ctx: egui::Context,
    frame: Frame,
    window: Arc<Window>,
    info: ViewportInfo,
    input: egui_winit::State,
    painter: Painter,
    geometry: Geometry,
    opened: Instant,
    saved: Instant,
    is_shown: bool,
    is_closing: bool,
}

impl<'app> AppWindow<'app> {
    /// Stays hidden until its first frame, not to flash blank.
    pub(crate) fn open(
        event_loop: &ActiveEventLoop,
        ctx: egui::Context,
        options: Options,
        create: impl FnOnce(&egui::Context, &Frame) -> Box<dyn App + 'app>,
    ) -> Result<Self, Error> {
        let geometry = Geometry::load(options.geometry_file);
        let is_opaque = !options.viewport.transparent.unwrap_or(false);
        let icon = options.viewport.icon.clone();
        let viewport = geometry
            .place(event_loop, options.viewport)
            .with_visible(false);
        let window = Arc::new(egui_winit::create_window(&ctx, event_loop, &viewport)?);
        geometry.settle(&window);

        let mut painter = Painter::new(is_opaque)?;
        painter.set_window(ViewportId::ROOT, &window, window.inner_size().into())?;

        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &ctx, &window, true);
        let pixels_per_point = egui_winit::pixels_per_point(&ctx, &window);
        ctx.input_mut(|input| {
            input.raw.viewports.insert(ViewportId::ROOT, info.clone());
            input.pixels_per_point = pixels_per_point;
        });
        let input = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            event_loop.system_theme(),
            Some(painter.max_texture_side()),
        );

        let frame = Frame {
            window: Some(Arc::clone(&window)),
            cpu_seconds: None,
        };
        let app = create(&ctx, &frame);
        quit::listen(&ctx);
        dock::set_menu_title(&options.app_name);
        if let Some(icon) = icon {
            dock::set_icon(&icon);
        }
        Ok(Self {
            app,
            ctx,
            frame,
            window,
            info,
            input,
            painter,
            geometry,
            opened: Instant::now(),
            saved: Instant::now(),
            is_shown: false,
            is_closing: false,
        })
    }

    pub(crate) fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// AppKit asks a hidden window for no redraw.
    pub(crate) fn is_hidden(&self) -> bool {
        self.window.is_visible() == Some(false) || self.window.is_minimized() == Some(true)
    }

    pub(crate) fn paint(&mut self) -> Next {
        let started = Instant::now();
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &self.window, false);
        let is_visible = self.info.visible().unwrap_or(true);
        let output = self.run_app(is_visible);
        self.info.events.clear();

        self.input
            .handle_platform_output(&self.window, output.platform_output);
        let waited = if is_visible {
            let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
            let waited = self.painter.paint(
                ViewportId::ROOT,
                output.pixels_per_point,
                BACKDROP.to_normalized_gamma_f32(),
                &primitives,
                &output.textures_delta,
            );
            if !std::mem::replace(&mut self.is_shown, true) {
                self.window.set_visible(true);
            }
            waited
        } else {
            // `App::logic` runs on a hidden window too: what it loaded must not be lost.
            self.painter.update_textures(&output.textures_delta);
            Duration::ZERO
        };
        for (_, viewport) in output.viewport_output {
            egui_winit::process_viewport_commands(
                &self.ctx,
                &mut self.info,
                viewport.commands,
                &self.window,
                &mut Vec::new(),
            );
        }
        self.frame.cpu_seconds = Some(started.elapsed().saturating_sub(waited).as_secs_f32());

        if self.saved.elapsed() > SAVE_EVERY {
            self.save();
        }
        if self.is_hidden() {
            std::thread::sleep(HIDDEN_PACE);
        }
        if self.is_closing {
            Next::Close
        } else {
            Next::Wait
        }
    }

    fn run_app(&mut self, is_visible: bool) -> FullOutput {
        let mut input = self.input.take_egui_input(&self.window);
        input.time = Some(self.opened.elapsed().as_secs_f64());
        input.viewports = std::iter::once((ViewportId::ROOT, self.info.clone())).collect();
        if self.info.close_requested() || quit::take_asked() {
            self.close_or_ask();
        }
        self.app.raw_input_hook(&self.ctx, &mut input);
        let Self {
            app, frame, ctx, ..
        } = self;
        let output = ctx.run_ui(input, |ui| {
            app.logic(ui.ctx(), frame);
            if is_visible {
                app.ui(ui, frame);
            }
        });
        quit::hold(self.app.holds_close());
        output
    }

    fn close_or_ask(&mut self) {
        if !self.app.holds_close() {
            self.is_closing = true;
            return;
        }
        self.app.ask_to_close();
        self.window.set_minimized(false);
        self.window.focus_window();
        self.ctx.request_repaint();
    }

    pub(crate) fn window_event(&mut self, event: &WindowEvent) -> Next {
        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                self.painter.resize(ViewportId::ROOT, (*size).into());
            }
            WindowEvent::Occluded(is_occluded) => self.info.occluded = Some(*is_occluded),
            // The app gets a last frame before it closes.
            WindowEvent::CloseRequested => {
                self.info.events.push(ViewportEvent::Close);
                self.ctx.request_repaint();
            }
            _ => {}
        }
        if self.input.on_window_event(&self.window, event).repaint {
            Next::Repaint
        } else {
            Next::Wait
        }
    }

    pub(crate) fn mouse_moved(&mut self, delta: (f64, f64)) -> Next {
        if self.window.has_focus() && self.input.on_mouse_motion(delta) {
            Next::Repaint
        } else {
            Next::Wait
        }
    }

    pub(crate) fn close(mut self) {
        self.app.on_exit();
        self.save();
    }

    fn save(&mut self) {
        self.geometry.save(self.ctx.zoom_factor(), &self.window);
        self.app.save();
        self.saved = Instant::now();
    }
}
