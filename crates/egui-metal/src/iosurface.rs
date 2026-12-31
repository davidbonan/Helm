use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use objc2::runtime::AnyObject;

const BYTES_PER_PIXEL: usize = 4;

#[link(name = "IOSurface", kind = "framework")]
extern "C" {
    static kIOSurfaceWidth: CFStringRef;
    static kIOSurfaceHeight: CFStringRef;
    static kIOSurfaceBytesPerElement: CFStringRef;
    static kIOSurfacePixelFormat: CFStringRef;
    static kIOSurfaceColorSpace: CFStringRef;
    fn IOSurfaceCreate(properties: CFDictionaryRef) -> CFTypeRef;
    fn IOSurfaceSetValue(surface: CFTypeRef, key: CFStringRef, value: CFTypeRef);
    fn IOSurfaceIsInUse(surface: CFTypeRef) -> u8;
}

/// Pixels the GPU draws to and the window server reads, BGRA.
pub(crate) struct IoSurface(CFTypeRef);

impl IoSurface {
    /// `color_space`: the property list of the space its pixels are already in.
    pub(crate) fn new([width, height]: [u32; 2], color_space: Option<&ColorSpace>) -> Option<Self> {
        let number = |value: i64| CFNumber::from(value).as_CFType();
        let key = |key: CFStringRef| unsafe { CFString::wrap_under_get_rule(key) };
        let properties = unsafe {
            CFDictionary::from_CFType_pairs(&[
                (key(kIOSurfaceWidth), number(i64::from(width))),
                (key(kIOSurfaceHeight), number(i64::from(height))),
                (
                    key(kIOSurfaceBytesPerElement),
                    number(BYTES_PER_PIXEL as i64),
                ),
                (
                    key(kIOSurfacePixelFormat),
                    number(i64::from(u32::from_be_bytes(*b"BGRA"))),
                ),
            ])
        };
        let surface = unsafe { IOSurfaceCreate(properties.as_concrete_TypeRef()) };
        if surface.is_null() {
            return None;
        }
        if let Some(space) = color_space {
            unsafe { IOSurfaceSetValue(surface, kIOSurfaceColorSpace, space.0) };
        }
        Some(Self(surface))
    }

    /// Whether the window server still shows it.
    pub(crate) fn is_in_use(&self) -> bool {
        unsafe { IOSurfaceIsInUse(self.0) != 0 }
    }

    pub(crate) fn as_ptr(&self) -> CFTypeRef {
        self.0
    }

    pub(crate) fn as_object(&self) -> &AnyObject {
        unsafe { &*self.0.cast::<AnyObject>() }
    }
}

impl Drop for IoSurface {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGColorSpaceCopyPropertyList(space: CFTypeRef) -> CFTypeRef;
}

/// A color space as an `IOSurface` carries it.
pub(crate) struct ColorSpace(CFTypeRef);

impl ColorSpace {
    /// # Safety
    /// `space` is a valid `CGColorSpaceRef`.
    pub(crate) unsafe fn from_cg(space: CFTypeRef) -> Option<Self> {
        let list = unsafe { CGColorSpaceCopyPropertyList(space) };
        (!list.is_null()).then_some(Self(list))
    }
}

impl Drop for ColorSpace {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}
