use std::time::{Duration, Instant};

use objc2::msg_send_id;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSView;
use objc2_metal::{
    MTLCommandBuffer, MTLCommandBufferStatus, MTLDevice, MTLStorageMode, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CAAutoresizingMask, CALayer, CATransaction};

use crate::iosurface::{ColorSpace, IoSurface};
use crate::renderer::{FrameBuffers, TARGET_FORMAT};

/// The third covers a window server that still reads both others.
const MOST_FRAMES: usize = 3;
/// How many frames in a row must do without the third before it goes.
const FRAMES_WITHOUT_THIRD: u32 = 60;
/// Past this the window server is not coming back for the frame: draw over it.
const LONGEST_WAIT: Duration = Duration::from_millis(100);
const WAIT_STEP: Duration = Duration::from_micros(500);

type Commands = Retained<ProtocolObject<dyn MTLCommandBuffer>>;

/// A window-sized buffer, with what the GPU reads to draw it.
pub(crate) struct Frame {
    surface: IoSurface,
    pub(crate) texture: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) buffers: FrameBuffers,
    commands: Option<Commands>,
}

impl Frame {
    fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        size: [u32; 2],
        color_space: Option<&ColorSpace>,
    ) -> Option<Self> {
        let surface = IoSurface::new(size, color_space)?;
        let [width, height] = size.map(|side| side as usize);
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                TARGET_FORMAT,
                width,
                height,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        descriptor.setStorageMode(MTLStorageMode::Shared);
        let texture: Option<Retained<ProtocolObject<dyn MTLTexture>>> = unsafe {
            msg_send_id![
                device,
                newTextureWithDescriptor: &*descriptor,
                iosurface: surface.as_ptr().cast::<IoSurfaceArgument>(),
                plane: 0usize
            ]
        };
        Some(Self {
            surface,
            texture: texture?,
            buffers: FrameBuffers::default(),
            commands: None,
        })
    }

    /// Neither the GPU nor the window server needs it any more.
    fn is_free(&self) -> bool {
        self.is_drawn() && !self.surface.is_in_use()
    }

    fn is_drawn(&self) -> bool {
        self.commands
            .as_ref()
            .is_none_or(|commands| commands.status() >= MTLCommandBufferStatus::Completed)
    }
}

/// `IOSurfaceRef` as Objective-C's type encodings name it.
#[repr(C)]
struct IoSurfaceArgument([u8; 0]);

unsafe impl objc2::encode::RefEncode for IoSurfaceArgument {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("__IOSurface", &[]));
}

/// The frames of a window, shown by swapping the contents of a layer.
pub(crate) struct Swapchain {
    layer: Retained<CALayer>,
    size: [u32; 2],
    color_space: Option<ColorSpace>,
    frames: Vec<Frame>,
    /// The last of `frames` is on screen.
    is_presented: bool,
    /// Frames in a row that found two of the others free.
    without_third: u32,
}

impl Swapchain {
    /// Under every native view the app adds to `view`.
    pub(crate) fn new(view: &NSView, size: [u32; 2], is_opaque: bool) -> Self {
        let layer = CALayer::new();
        layer.setOpaque(is_opaque);
        view.setWantsLayer(true);
        if let Some(host) = unsafe { view.layer() } {
            layer.setFrame(host.bounds());
            layer.setAutoresizingMask(
                CAAutoresizingMask::kCALayerWidthSizable
                    | CAAutoresizingMask::kCALayerHeightSizable,
            );
            layer.setContentsScale(host.contentsScale());
            host.insertSublayer_atIndex(&layer, 0);
        }
        Self {
            layer,
            size,
            color_space: None,
            frames: Vec::new(),
            is_presented: false,
            without_third: 0,
        }
    }

    pub(crate) fn resize(&mut self, size: [u32; 2]) {
        if size != self.size {
            self.size = size;
            self.drop_frames();
        }
    }

    pub(crate) fn set_color_space(&mut self, color_space: Option<ColorSpace>) {
        self.color_space = color_space;
        self.drop_frames();
    }

    /// A frame nobody reads any more, to draw then [`present`](Self::present).
    pub(crate) fn acquire(&mut self, device: &ProtocolObject<dyn MTLDevice>) -> Option<Frame> {
        self.drop_unused_third();
        let deadline = Instant::now() + LONGEST_WAIT;
        loop {
            if let Some(free) = self.hidden().iter().position(Frame::is_free) {
                return Some(self.frames.remove(free));
            }
            if self.frames.len() < MOST_FRAMES {
                return Frame::new(device, self.size, self.color_space.as_ref());
            }
            if Instant::now() >= deadline {
                return Some(self.frames.remove(0));
            }
            std::thread::sleep(WAIT_STEP);
        }
    }

    fn hidden(&self) -> &[Frame] {
        &self.frames[..self.frames.len() - usize::from(self.is_presented)]
    }

    fn drop_unused_third(&mut self) {
        let free = self.hidden().iter().filter(|frame| frame.is_free()).count();
        self.without_third = if free > 1 { self.without_third + 1 } else { 0 };
        if self.without_third > FRAMES_WITHOUT_THIRD {
            self.frames.remove(0);
            self.without_third = 0;
        }
    }

    /// Submits the frame and puts it on screen, along with the window's own changes of
    /// this run loop turn: a live resize never shows one without the other.
    pub(crate) fn present(&mut self, mut frame: Frame, commands: Commands) {
        commands.commit();
        // The window server then waits for the GPU by itself.
        commands.waitUntilScheduled();
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        unsafe { self.layer.setContents(Some(frame.surface.as_object())) };
        CATransaction::commit();
        frame.commands = Some(commands);
        self.frames.push(frame);
        self.is_presented = true;
    }

    /// Keeps only the frame on screen, without what it was drawn from; whether there was
    /// anything to give back.
    pub(crate) fn trim(&mut self) -> bool {
        let hidden = self.hidden().len();
        self.frames.drain(..hidden);
        if let Some(shown) = self.frames.first_mut().filter(|frame| frame.is_drawn()) {
            shown.buffers = FrameBuffers::default();
            shown.commands = None;
        }
        hidden > 0
    }

    /// The layer holds on to the frame on screen until the next one.
    fn drop_frames(&mut self) {
        self.frames.clear();
        self.is_presented = false;
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        self.layer.removeFromSuperlayer();
    }
}
