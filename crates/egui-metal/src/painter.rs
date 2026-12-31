use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use ahash::AHasher;
use egui::epaint::Primitive;
use egui::{ClippedPrimitive, TexturesDelta, ViewportId, ViewportIdSet};
use objc2::rc::Retained;
use objc2::{msg_send, msg_send_id};
use objc2_app_kit::{NSColorSpace, NSView, NSWindow};
use objc2_foundation::{ns_string, NSNumber};
use objc2_metal::MTLCreateSystemDefaultDevice;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::display_link::DisplayLink;
use crate::iosurface::ColorSpace;
use crate::renderer::{Renderer, Target};
use crate::swapchain::Swapchain;

/// Every GPU of Apple's, and of the last Intel Macs, takes this much.
const MAX_TEXTURE_SIDE: usize = 16_384;
/// Frames closer than this follow each other: they are paced by the display.
const FOLLOWING: Duration = Duration::from_millis(40);
/// How long without a frame before the window rests.
const REST_AFTER: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub struct PainterError(pub(crate) String);

impl std::fmt::Display for PainterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Metal: {}", self.0)
    }
}

impl std::error::Error for PainterError {}

struct Window {
    ns_window: Retained<NSWindow>,
    color_space: Option<Retained<NSColorSpace>>,
    swapchain: Swapchain,
    display_link: DisplayLink,
    /// When the last frame came, presented or not.
    painted: Instant,
    /// When the screen last changed, and what it shows.
    presented: Instant,
    shown: Option<u64>,
}

/// Paints egui viewports on their windows.
pub struct Painter {
    renderer: Renderer,
    is_opaque: bool,
    windows: Rc<RefCell<HashMap<ViewportId, Window>>>,
    rest: Rc<RefCell<Rest>>,
}

impl Painter {
    pub fn new(is_opaque: bool) -> Result<Self, PainterError> {
        let device = unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) }
            .ok_or_else(|| PainterError("no Metal device".to_owned()))?;
        let windows = Rc::default();
        Ok(Self {
            renderer: Renderer::new(device)?,
            is_opaque,
            rest: Rc::new(RefCell::new(Rest {
                windows: Rc::downgrade(&windows),
                is_scheduled: false,
            })),
            windows,
        })
    }

    pub fn max_texture_side(&self) -> usize {
        MAX_TEXTURE_SIDE
    }

    /// Paints `viewport` on `window` from now on; does nothing when it already does.
    pub fn set_window(
        &mut self,
        viewport: ViewportId,
        window: &impl HasWindowHandle,
        size: [u32; 2],
    ) -> Result<(), PainterError> {
        let mut windows = self.windows.borrow_mut();
        if windows.contains_key(&viewport) {
            return Ok(());
        }
        let handle = window
            .window_handle()
            .map_err(|err| PainterError(err.to_string()))?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(PainterError("not an AppKit window".to_owned()));
        };
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let ns_window = view
            .window()
            .ok_or_else(|| PainterError("the view has no window".to_owned()))?;
        let window = Window {
            ns_window,
            color_space: None,
            swapchain: Swapchain::new(view, size, self.is_opaque),
            display_link: DisplayLink::new(),
            painted: Instant::now(),
            presented: Instant::now(),
            shown: None,
        };
        windows.insert(viewport, window);
        Ok(())
    }

    pub fn remove_window(&mut self, viewport: ViewportId) {
        self.windows.borrow_mut().remove(&viewport);
    }

    pub fn keep_windows(&mut self, viewports: &ViewportIdSet) {
        self.windows
            .borrow_mut()
            .retain(|viewport, _| viewports.contains(viewport));
    }

    /// Takes in the texture changes of a frame that is not painted.
    pub fn update_textures(&mut self, textures: &TexturesDelta) {
        self.renderer.update_textures(textures);
    }

    pub fn resize(&mut self, viewport: ViewportId, size: [u32; 2]) {
        if let Some(window) = self.windows.borrow_mut().get_mut(&viewport) {
            window.swapchain.resize(size);
            window.shown = None;
        }
    }

    /// Paints a frame and presents it unless the screen already shows it; returns how
    /// long it waited for the display.
    pub fn paint(
        &mut self,
        viewport: ViewportId,
        pixels_per_point: f32,
        clear_color: [f32; 4],
        primitives: &[ClippedPrimitive],
        textures: &TexturesDelta,
    ) -> Duration {
        let mut windows = self.windows.borrow_mut();
        let Some(window) = windows.get_mut(&viewport) else {
            self.renderer.update_textures(textures);
            return Duration::ZERO;
        };
        window.follow_screen();
        let wait = Instant::now();
        window.display_link.wait_for_refresh();
        window.frame_painted();
        let content = content_hash(pixels_per_point, clear_color, primitives);
        if textures.set.is_empty() && window.shown == Some(content) {
            self.renderer.update_textures(textures);
            let waited = wait.elapsed();
            drop(windows);
            Rest::schedule(&self.rest, REST_AFTER);
            return waited;
        }
        let frame = window.swapchain.acquire(self.renderer.device());
        let waited = wait.elapsed();
        let Some(mut frame) = frame else {
            log::error!("no memory for a window-sized frame");
            self.renderer.update_textures(textures);
            return waited;
        };
        let target = Target {
            texture: &frame.texture,
            pixels_per_point,
            clear_color,
        };
        let commands = self
            .renderer
            .draw(&target, &mut frame.buffers, primitives, textures);
        window.swapchain.present(frame, commands);
        window.presented = Instant::now();
        window.shown = Some(content);
        drop(windows);
        Rest::schedule(&self.rest, REST_AFTER);
        waited
    }
}

/// `CGColorSpaceRef` as Objective-C's type encodings name it.
#[repr(C)]
struct CgColorSpace([u8; 0]);

unsafe impl objc2::encode::RefEncode for CgColorSpace {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGColorSpace", &[]));
}

impl Window {
    /// The display the window is on, whose refreshes pace the frames and whose colors
    /// egui's are taken for: no conversion, as OpenGL surfaces go.
    fn follow_screen(&mut self) {
        let color_space = unsafe { self.ns_window.colorSpace() };
        if color_space != self.color_space {
            self.swapchain
                .set_color_space(color_space.as_deref().and_then(surface_color_space));
            self.color_space = color_space;
            self.shown = None;
        }
        let display = self.ns_window.screen().and_then(|screen| {
            let description = screen.deviceDescription();
            let number: Option<Retained<NSNumber>> =
                unsafe { msg_send_id![&description, objectForKey: ns_string!("NSScreenNumber")] };
            number.map(|number| number.as_u32())
        });
        self.display_link.follow(display);
    }

    fn frame_painted(&mut self) {
        let now = Instant::now();
        self.display_link.pace(now - self.painted < FOLLOWING);
        self.display_link.frame_painted();
        self.painted = now;
    }
}

fn surface_color_space(color_space: &NSColorSpace) -> Option<ColorSpace> {
    unsafe {
        let space: *const CgColorSpace = msg_send![color_space, CGColorSpace];
        (!space.is_null()).then(|| ColorSpace::from_cg(space.cast()))?
    }
}

/// Tells two frames apart without keeping one: an app at rest repaints the same.
fn content_hash(
    pixels_per_point: f32,
    clear_color: [f32; 4],
    primitives: &[ClippedPrimitive],
) -> u64 {
    let mut hasher = AHasher::default();
    hasher.write(bytemuck::bytes_of(&pixels_per_point));
    hasher.write(bytemuck::bytes_of(&clear_color));
    for ClippedPrimitive {
        clip_rect,
        primitive,
    } in primitives
    {
        hasher.write(bytemuck::bytes_of(clip_rect));
        if let Primitive::Mesh(mesh) = primitive {
            mesh.texture_id.hash(&mut hasher);
            hasher.write(bytemuck::cast_slice(&mesh.vertices));
            hasher.write(bytemuck::cast_slice(&mesh.indices));
        }
    }
    hasher.finish()
}

/// Gives back what a burst of frames needed once the windows rest.
struct Rest {
    windows: Weak<RefCell<HashMap<ViewportId, Window>>>,
    is_scheduled: bool,
}

impl Rest {
    fn schedule(rest: &Rc<RefCell<Self>>, after: Duration) {
        if std::mem::replace(&mut rest.borrow_mut().is_scheduled, true) {
            return;
        }
        let context = Rc::into_raw(Rc::clone(rest)).cast_mut().cast();
        let nanos = i64::try_from(after.as_nanos()).unwrap_or(i64::MAX);
        unsafe {
            let when = dispatch_time(DISPATCH_TIME_NOW, nanos);
            dispatch_after_f(when, &raw const _dispatch_main_q, context, rest_is_due);
        }
    }

    /// Rests the windows that can; how long until the others may.
    fn trim(&self) -> Option<Duration> {
        let windows = self.windows.upgrade()?;
        let Ok(mut windows) = windows.try_borrow_mut() else {
            return Some(REST_AFTER);
        };
        let mut has_trimmed = false;
        let mut next: Option<Duration> = None;
        for window in windows.values_mut() {
            let left = |since: Instant| REST_AFTER.saturating_sub(since.elapsed());
            let (until_still, until_quiet) = (left(window.presented), left(window.painted));
            if until_still.is_zero() {
                has_trimmed |= window.swapchain.trim();
            }
            if until_quiet.is_zero() {
                window.display_link.pace(false);
            }
            let waits = [until_still, until_quiet].into_iter().chain(next);
            next = waits.filter(|wait| !wait.is_zero()).min();
        }
        if has_trimmed {
            unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        }
        next
    }
}

extern "C" fn rest_is_due(context: *mut c_void) {
    let rest = unsafe { Rc::from_raw(context.cast::<RefCell<Rest>>()) };
    rest.borrow_mut().is_scheduled = false;
    let next = rest.borrow().trim();
    if let Some(next) = next {
        Rest::schedule(&rest, next);
    }
}

const DISPATCH_TIME_NOW: u64 = 0;

#[repr(C)]
struct DispatchQueue([u8; 0]);

extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_time(when: u64, nanos: i64) -> u64;
    fn dispatch_after_f(
        when: u64,
        queue: *const DispatchQueue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_color_space_reaches_the_surface() {
        let srgb = unsafe { NSColorSpace::sRGBColorSpace() };
        assert!(surface_color_space(&srgb).is_some());
    }
}
