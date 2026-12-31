use std::ffi::c_void;
use std::ptr;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

type LinkRef = *mut c_void;
type Callback =
    extern "C" fn(LinkRef, *const c_void, *const c_void, u64, *mut u64, *mut c_void) -> i32;

const SUCCESS: i32 = 0;
/// A display that sleeps or a locked session refreshes nothing: frames go on, slower.
const LONGEST_WAIT: Duration = Duration::from_millis(50);
/// The pace without a display to follow.
const FALLBACK_REFRESH: Duration = Duration::from_micros(16_667);

#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    fn CVDisplayLinkCreateWithActiveCGDisplays(link: *mut LinkRef) -> i32;
    fn CVDisplayLinkSetOutputCallback(
        link: LinkRef,
        callback: Callback,
        context: *mut c_void,
    ) -> i32;
    fn CVDisplayLinkSetCurrentCGDisplay(link: LinkRef, display: u32) -> i32;
    fn CVDisplayLinkStart(link: LinkRef) -> i32;
    fn CVDisplayLinkStop(link: LinkRef) -> i32;
    fn CVDisplayLinkRelease(link: LinkRef);
}

#[derive(Default)]
struct Refreshes {
    count: Mutex<u64>,
    counted: Condvar,
}

/// The refreshes of the window's display, counted only while frames follow each other:
/// nothing wakes up for a window at rest.
pub(crate) struct DisplayLink {
    /// Null without a display.
    link: LinkRef,
    refreshes: Box<Refreshes>,
    display: Option<u32>,
    pace: Pace,
    /// The refresh and the time of the last frame.
    painted: (u64, Instant),
}

#[derive(Clone, Copy, PartialEq)]
enum Pace {
    /// Frames are far apart: none waits.
    AtRest,
    Refreshes,
    /// The display link would not start.
    Clock,
}

extern "C" fn count_refresh(
    _: LinkRef,
    _: *const c_void,
    _: *const c_void,
    _: u64,
    _: *mut u64,
    refreshes: *mut c_void,
) -> i32 {
    let refreshes = unsafe { &*refreshes.cast::<Refreshes>() };
    *refreshes
        .count
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) += 1;
    refreshes.counted.notify_all();
    SUCCESS
}

impl DisplayLink {
    pub(crate) fn new() -> Self {
        let refreshes = Box::<Refreshes>::default();
        let mut link = ptr::null_mut();
        if unsafe { CVDisplayLinkCreateWithActiveCGDisplays(&mut link) } != SUCCESS {
            link = ptr::null_mut();
        }
        if !link.is_null() {
            let context = ptr::from_ref(refreshes.as_ref()).cast_mut().cast();
            unsafe { CVDisplayLinkSetOutputCallback(link, count_refresh, context) };
        }
        Self {
            link,
            refreshes,
            display: None,
            pace: Pace::AtRest,
            painted: (0, Instant::now()),
        }
    }

    pub(crate) fn follow(&mut self, display: Option<u32>) {
        if display == self.display {
            return;
        }
        self.display = display;
        if let Some(display) = display.filter(|_| !self.link.is_null()) {
            unsafe { CVDisplayLinkSetCurrentCGDisplay(self.link, display) };
        }
    }

    /// Frames `follow` each other, or come one at a time.
    pub(crate) fn pace(&mut self, follow: bool) {
        if follow == (self.pace != Pace::AtRest) {
            return;
        }
        if follow {
            let starts =
                !self.link.is_null() && unsafe { CVDisplayLinkStart(self.link) } == SUCCESS;
            self.pace = if starts { Pace::Refreshes } else { Pace::Clock };
        } else {
            if self.pace == Pace::Refreshes {
                unsafe { CVDisplayLinkStop(self.link) };
            }
            self.pace = Pace::AtRest;
        }
    }

    /// Blocks until the display refreshed since the last frame.
    pub(crate) fn wait_for_refresh(&self) {
        let (refresh, time) = self.painted;
        match self.pace {
            Pace::AtRest => {}
            Pace::Clock => std::thread::sleep(FALLBACK_REFRESH.saturating_sub(time.elapsed())),
            Pace::Refreshes => {
                let count = self.lock();
                let _ = self
                    .refreshes
                    .counted
                    .wait_timeout_while(count, LONGEST_WAIT, |count| *count <= refresh);
            }
        }
    }

    pub(crate) fn frame_painted(&mut self) {
        let refresh = *self.lock();
        self.painted = (refresh, Instant::now());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, u64> {
        self.refreshes
            .count
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

impl Drop for DisplayLink {
    fn drop(&mut self) {
        self.pace(false);
        if !self.link.is_null() {
            unsafe { CVDisplayLinkRelease(self.link) };
        }
    }
}
