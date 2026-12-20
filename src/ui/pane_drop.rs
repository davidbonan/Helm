//! Files dropped from Finder onto a pane, terminal or chat (terminal.md §7,
//! conversation.md §9): their paths as text, for the one pane they landed on.

use std::path::PathBuf;
use std::time::SystemTime;

use crate::remote::uploads::UploadsFolder;
use crate::terminal::file_drop::drop_text;

/// The files dropped this frame as text for a command line, when they landed on
/// `region`: each path shell-escaped then followed by a space. Goes through the
/// paste path so bracketed paste applies — TUIs (Claude Code) see the drop as a paste.
pub fn dropped_on(ui: &egui::Ui, region: egui::Rect, focused: bool) -> Option<String> {
    let paths = dropped_paths_on(ui, region, focused);
    (!paths.is_empty()).then(|| drop_text(paths.iter().map(PathBuf::as_path)))
}

/// The files dropped this frame, when they landed on `region`, at paths the
/// pane's processes can read.
/// winit surfaces no drop position (`draggingLocation` ignored on macOS) and the
/// egui pointer is stale during an external drag: the mouse is read from
/// CoreGraphics at drop time to target the hovered pane.
pub fn dropped_paths_on(ui: &egui::Ui, region: egui::Rect, focused: bool) -> Vec<PathBuf> {
    let paths = collect_dropped_paths(ui);
    if paths.is_empty() || !drop_targets_pane(drop_pointer_pos(ui.ctx()), region, focused) {
        return Vec::new();
    }
    let uploads = UploadsFolder::in_cache();
    let now = SystemTime::now();
    paths
        .into_iter()
        .map(|path| uploads.copy_if_private(path, now))
        .collect()
}

/// Files dropped onto the window (Finder).
fn collect_dropped_paths(ui: &egui::Ui) -> Vec<PathBuf> {
    ui.ctx().input(|input| {
        input
            .raw
            .dropped_files
            .iter()
            .filter_map(|file| file.path.clone())
            .collect()
    })
}

/// The drop lands in the pane under the pointer; without a usable position
/// (headless run, query failure), it falls back to the focused pane.
fn drop_targets_pane(pointer: Option<egui::Pos2>, region: egui::Rect, focused: bool) -> bool {
    pointer.map_or(focused, |pos| region.contains(pos))
}

/// Drop position in window coordinates: global mouse re-anchored to the
/// viewport — both in points with a top-left screen origin.
fn drop_pointer_pos(ctx: &egui::Context) -> Option<egui::Pos2> {
    let inner = ctx.input(|i| i.viewport().inner_rect)?;
    let mouse = global_mouse_pos()?;
    Some(mouse - inner.min.to_vec2())
}

/// Current mouse position in global display coordinates (CoreGraphics).
/// `CGEventCreate(NULL)` snapshots the mouse without any permission; confined
/// here like `agent_watch::probe`, the rest of the module is portable.
fn global_mouse_pos() -> Option<egui::Pos2> {
    use std::ffi::c_void;
    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
        fn CFRelease(cf: *const c_void);
    }
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let loc = CGEventGetLocation(event);
        CFRelease(event);
        Some(egui::pos2(loc.x as f32, loc.y as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_files_are_collected_with_their_paths() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        for p in ["/tmp/a b.png", "/tmp/c.png"] {
            raw.dropped_files.push(egui::DroppedFile {
                path: Some(p.into()),
                ..Default::default()
            });
        }
        let mut got = Vec::new();
        let _ = ctx.run_ui(raw, |ui| {
            got = collect_dropped_paths(ui);
        });
        assert_eq!(got, [PathBuf::from("/tmp/a b.png"), "/tmp/c.png".into()]);
    }

    #[test]
    fn drop_goes_to_the_pane_under_the_pointer_else_focused() {
        let region = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 50.0));
        // Position known: the hovered pane wins, focus is irrelevant.
        assert!(drop_targets_pane(
            Some(egui::pos2(10.0, 10.0)),
            region,
            false
        ));
        assert!(!drop_targets_pane(
            Some(egui::pos2(200.0, 10.0)),
            region,
            true
        ));
        // Position unavailable: focused-pane fallback.
        assert!(drop_targets_pane(None, region, true));
        assert!(!drop_targets_pane(None, region, false));
    }

    #[test]
    fn no_dropped_files_means_no_paste() {
        let ctx = egui::Context::default();
        let mut got = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            got = dropped_on(ui, ui.max_rect(), true);
        });
        assert_eq!(got, None);
    }
}
