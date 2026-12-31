//! System fonts mapped from disk: they stay the file's pages, which macOS drops and reads
//! back at will, instead of copies in the memory of the app.

use std::fs::File;
use std::os::fd::AsRawFd;

/// The file at `path`, for the life of the process. Writes stay private to it, one page
/// of memory at a time.
pub fn map(path: &str) -> Option<&'static mut [u8]> {
    let file = File::open(path).ok()?;
    let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
    let start = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    if start == libc::MAP_FAILED {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts_mut(start.cast::<u8>(), length) })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    const FONT: &str = "/System/Library/Fonts/SFNS.ttf";

    #[test]
    fn a_change_stays_in_its_own_mapping() {
        let changed = map(FONT).unwrap();
        changed[0] ^= u8::MAX;
        assert_eq!(map(FONT).unwrap(), std::fs::read(FONT).unwrap());
    }

    #[test]
    fn a_missing_font_is_none() {
        assert!(map("/System/Library/Fonts/None.ttf").is_none());
    }
}
