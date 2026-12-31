use egui::IconData;
use objc2::ClassType;
use objc2_app_kit::{NSApplication, NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage};
use objc2_foundation::{MainThreadMarker, NSSize, NSString};

/// AppKit names the app's menu after the executable.
pub(crate) fn set_menu_title(title: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app_menu = unsafe {
        NSApplication::sharedApplication(mtm)
            .mainMenu()
            .and_then(|menu| menu.itemAtIndex(0))
            .and_then(|item| item.submenu())
    };
    if let Some(menu) = app_menu {
        unsafe { menu.setTitle(&NSString::from_str(title)) };
    }
}

/// winit ignores a window's icon on macOS. Raw pixels rather than a PNG, which some systems
/// decode with whichever `libpng` they find (emilk/egui#7155).
pub(crate) fn set_icon(icon: &IconData) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if let Some(image) = image(icon) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

fn image(icon: &IconData) -> Option<objc2::rc::Retained<NSImage>> {
    let (width, height) = (icon.width as usize, icon.height as usize);
    if width == 0 || height == 0 || icon.rgba.len() != width * height * 4 {
        return None;
    }
    unsafe {
        // Null planes: the bitmap owns its pixels.
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            (width * 4) as isize,
            32,
        )?;
        std::ptr::copy_nonoverlapping(icon.rgba.as_ptr(), bitmap.bitmapData(), icon.rgba.len());
        let image =
            NSImage::initWithSize(NSImage::alloc(), NSSize::new(width as f64, height as f64));
        image.addRepresentation(&bitmap);
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_becomes_an_image_and_no_icon_none() {
        let icon = IconData {
            rgba: vec![255; 2 * 3 * 4],
            width: 2,
            height: 3,
        };
        let size = unsafe { image(&icon).expect("an image").size() };
        assert_eq!((size.width, size.height), (2.0, 3.0));
        assert!(image(&IconData::default()).is_none());
    }
}
