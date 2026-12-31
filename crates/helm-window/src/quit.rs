//! ⌘Q, the Dock and a logout end the process without a word to the window: the app that
//! holds it hears of them as it does of a closed window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_foundation::MainThreadMarker;

static IS_HELD: AtomicBool = AtomicBool::new(false);
static IS_ASKED: AtomicBool = AtomicBool::new(false);
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// `NSUInteger applicationShouldTerminate:(id)`
const SIGNATURE: &std::ffi::CStr = c"Q@:@";

/// winit's delegate leaves this question out.
pub(crate) fn listen(ctx: &egui::Context) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if CONTEXT.set(ctx.clone()).is_err() {
        return;
    }
    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = (unsafe { app.delegate() }) else {
        return;
    };
    let object: *const AnyObject = Retained::as_ptr(&delegate).cast();
    let class: *const AnyClass = unsafe { &*object }.class();
    type ShouldTerminate =
        unsafe extern "C" fn(&AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply;
    let answer: ShouldTerminate = should_terminate;
    unsafe {
        ffi::class_addMethod(
            class.cast_mut().cast(),
            sel!(applicationShouldTerminate:).as_ptr(),
            Some(std::mem::transmute::<ShouldTerminate, Imp>(answer)),
            SIGNATURE.as_ptr(),
        );
    }
    // AppKit notes what a delegate answers as it is set.
    app.setDelegate(Some(&delegate));
}

pub(crate) fn hold(is_held: bool) {
    IS_HELD.store(is_held, Ordering::Relaxed);
}

/// A quit was held since last asked.
pub(crate) fn take_asked() -> bool {
    IS_ASKED.swap(false, Ordering::Relaxed)
}

unsafe extern "C" fn should_terminate(
    _: &AnyObject,
    _: Sel,
    _: *mut AnyObject,
) -> NSApplicationTerminateReply {
    if !IS_HELD.load(Ordering::Relaxed) {
        return NSApplicationTerminateReply::NSTerminateNow;
    }
    IS_ASKED.store(true, Ordering::Relaxed);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
    NSApplicationTerminateReply::NSTerminateCancel
}
