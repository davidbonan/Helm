use std::sync::Mutex;
use std::time::{Duration, Instant};

use egui::ViewportId;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::window::AppWindow;
use crate::{App, Error, Frame, Options};

/// A hidden window only runs `App::logic`, no more often than this.
const HIDDEN_REPAINT: Duration = Duration::from_millis(100);

type Create<'app> = Box<dyn FnOnce(&egui::Context, &Frame) -> Box<dyn App + 'app> + 'app>;

/// Opens the window, runs the app `create` gives and returns once it is closed.
pub fn run<'app>(
    options: Options,
    create: impl FnOnce(&egui::Context, &Frame) -> Box<dyn App + 'app> + 'app,
) -> Result<(), Error> {
    let event_loop = EventLoop::with_user_event().build()?;
    let mut shell = Shell {
        ctx: context(event_loop.create_proxy()),
        launch: Some((options, Box::new(create))),
        window: None,
        repaint_at: None,
        result: Ok(()),
    };
    event_loop.run_app(&mut shell)?;
    shell.result
}

/// egui wants a frame `at` this time, unless one came since frame `asked_in`.
struct Repaint {
    at: Instant,
    asked_in: u64,
}

/// What the event loop does after an event.
pub(crate) enum Next {
    Wait,
    Repaint,
    RepaintAt(Instant),
    Close,
}

struct Shell<'app> {
    ctx: egui::Context,
    launch: Option<(Options, Create<'app>)>,
    window: Option<AppWindow<'app>>,
    repaint_at: Option<Instant>,
    result: Result<(), Error>,
}

fn context(proxy: EventLoopProxy<Repaint>) -> egui::Context {
    let ctx = egui::Context::default();
    // One more pass for a layout that asks for it (`Context::request_discard`).
    ctx.options_mut(|options| options.max_passes = std::num::NonZeroUsize::new(2).unwrap());
    let proxy = Mutex::new(proxy);
    ctx.set_request_repaint_callback(move |request| {
        let repaint = Repaint {
            at: Instant::now() + request.delay,
            asked_in: request.current_cumulative_pass_nr,
        };
        let proxy = proxy.lock().unwrap_or_else(|poison| poison.into_inner());
        // Fails once the loop is over: nothing left to repaint.
        let _ = proxy.send_event(repaint);
    });
    ctx
}

impl Shell<'_> {
    fn follow(&mut self, event_loop: &ActiveEventLoop, next: Next) {
        match next {
            Next::Wait => event_loop.set_control_flow(ControlFlow::Wait),
            Next::Repaint => self.repaint_at = Some(Instant::now()),
            Next::RepaintAt(at) => {
                self.repaint_at = Some(self.repaint_at.map_or(at, |earlier| earlier.min(at)));
            }
            Next::Close => {
                self.close();
                event_loop.exit();
            }
        }
        self.repaint_if_due(event_loop);
    }

    fn repaint_if_due(&mut self, event_loop: &ActiveEventLoop) {
        let Some(at) = self.repaint_at else {
            return;
        };
        if Instant::now() < at {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
            return;
        }
        self.repaint_at = None;
        let Some(window) = &mut self.window else {
            return;
        };
        if window.is_hidden() {
            let next = window.paint();
            self.follow(event_loop, next);
        } else {
            event_loop.set_control_flow(ControlFlow::Poll);
            window.request_redraw();
        }
    }

    /// The app is dropped here, its terminals with it.
    fn close(&mut self) {
        if let Some(mut window) = self.window.take() {
            window.save();
        }
    }
}

impl ApplicationHandler<Repaint> for Shell<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some((options, create)) = self.launch.take() else {
            return;
        };
        match AppWindow::open(event_loop, self.ctx.clone(), options, create) {
            Ok(window) => {
                self.window = Some(window);
                self.follow(event_loop, Next::Repaint);
            }
            Err(err) => {
                self.result = Err(err);
                event_loop.exit();
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, _: StartCause) {
        self.repaint_if_due(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, repaint: Repaint) {
        let frame = self.ctx.cumulative_pass_nr_for(ViewportId::ROOT);
        let is_current = frame == repaint.asked_in || frame == repaint.asked_in + 1;
        let next = match &self.window {
            Some(window) if is_current && window.is_hidden() => {
                Next::RepaintAt(repaint.at.max(Instant::now() + HIDDEN_REPAINT))
            }
            Some(_) if is_current => Next::RepaintAt(repaint.at),
            _ => Next::Wait,
        };
        self.follow(event_loop, next);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(window) = &mut self.window else {
            return;
        };
        let next = match event {
            WindowEvent::RedrawRequested => window.paint(),
            event => window.window_event(&event),
        };
        self.follow(event_loop, next);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        let next = match (&mut self.window, event) {
            (Some(window), DeviceEvent::MouseMotion { delta }) => window.mouse_moved(delta),
            _ => Next::Wait,
        };
        self.follow(event_loop, next);
    }

    /// ⌘Q lands here without a word to the window.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.close();
    }
}
