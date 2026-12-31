use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::ViewportBuilder;
use egui_winit::WindowSettings;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

/// eframe's name for the window in its file, a map of RON values written as strings.
const WINDOW: &str = "window";

/// The position and size of the window, kept between launches.
pub(crate) struct Geometry {
    file: Option<PathBuf>,
    values: BTreeMap<String, String>,
}

impl Geometry {
    pub(crate) fn load(file: Option<PathBuf>) -> Self {
        let values = file.as_deref().and_then(read).unwrap_or_default();
        Self { file, values }
    }

    /// `viewport` where the last launch left it, no larger than the largest screen.
    pub(crate) fn place(
        &self,
        event_loop: &ActiveEventLoop,
        viewport: ViewportBuilder,
    ) -> ViewportBuilder {
        let largest = largest_screen(event_loop);
        let Some(mut settings) = self.settings() else {
            let size = viewport.inner_size.map(|size| size.min(largest));
            return ViewportBuilder {
                inner_size: size,
                ..viewport
            };
        };
        settings.clamp_size_to_sane_values(largest);
        settings.initialize_viewport_builder(1.0, event_loop, viewport)
    }

    /// AppKit may put a new window back on the main screen.
    pub(crate) fn settle(&self, window: &Window) {
        if let Some(settings) = self.settings() {
            settings.initialize_window(window);
        }
    }

    pub(crate) fn save(&mut self, zoom: f32, window: &Window) {
        let Ok(settings) = ron::ser::to_string(&WindowSettings::from_window(zoom, window)) else {
            return;
        };
        if self.values.get(WINDOW) == Some(&settings) {
            return;
        }
        self.values.insert(WINDOW.to_owned(), settings);
        if let Some(file) = &self.file {
            if let Err(err) = write(file, &self.values) {
                log::warn!("cannot save the window's geometry: {err}");
            }
        }
    }

    fn settings(&self) -> Option<WindowSettings> {
        ron::from_str(self.values.get(WINDOW)?).ok()
    }
}

fn read(file: &Path) -> Option<BTreeMap<String, String>> {
    ron::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

fn write(file: &Path, values: &BTreeMap<String, String>) -> std::io::Result<()> {
    let content = ron::ser::to_string_pretty(values, ron::ser::PrettyConfig::default())
        .map_err(std::io::Error::other)?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, content)
}

fn largest_screen(event_loop: &ActiveEventLoop) -> egui::Vec2 {
    let largest = event_loop
        .available_monitors()
        .map(|screen| {
            let size = screen.size().to_logical::<f32>(screen.scale_factor());
            egui::vec2(size.width, size.height)
        })
        .fold(egui::Vec2::ZERO, egui::Vec2::max);
    if largest == egui::Vec2::ZERO {
        egui::Vec2::INFINITY
    } else {
        largest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFRAME_FILE: &str = r#"{
    "window": "(inner_position_pixels:Some((x:10.0,y:60.0)),outer_position_pixels:Some((x:10.0,y:60.0)),fullscreen:false,maximized:false,inner_size_points:Some((x:900.0,y:700.0)))",
}"#;

    #[test]
    fn a_window_left_by_eframe_is_found_back() {
        let values = ron::from_str(EFRAME_FILE).unwrap();
        let geometry = Geometry { file: None, values };
        let settings = geometry.settings().expect("readable settings");
        assert_eq!(settings.inner_size_points(), Some(egui::vec2(900.0, 700.0)));
    }
}
