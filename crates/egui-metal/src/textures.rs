use std::collections::HashMap;
use std::ptr::NonNull;

use egui::epaint::ImageDelta;
use egui::{ImageData, TextureFilter, TextureId, TextureOptions, TextureWrapMode, TexturesDelta};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLOrigin,
    MTLPixelFormat, MTLRegion, MTLResourceOptions, MTLSamplerAddressMode, MTLSamplerDescriptor,
    MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState, MTLSize, MTLStorageMode,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};

const BYTES_PER_PIXEL: usize = 4;

type Device = ProtocolObject<dyn MTLDevice>;
type Commands = ProtocolObject<dyn MTLCommandBuffer>;

pub(crate) struct Texture {
    pub(crate) image: Retained<ProtocolObject<dyn MTLTexture>>,
    pub(crate) sampler: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

/// egui's textures on the GPU.
#[derive(Default)]
pub(crate) struct Textures {
    by_id: HashMap<TextureId, Texture>,
    samplers: HashMap<TextureOptions, Retained<ProtocolObject<dyn MTLSamplerState>>>,
}

impl Textures {
    pub(crate) fn get(&self, id: TextureId) -> Option<&Texture> {
        self.by_id.get(&id)
    }

    pub(crate) fn update(&mut self, device: &Device, commands: &Commands, delta: &TexturesDelta) {
        for (id, change) in &delta.set {
            let sampler = self.sampler(device, change.options);
            match change.pos {
                None => {
                    // A new texture each time: a frame in flight may still read the old one.
                    let image = new_image(device, change);
                    self.by_id.insert(*id, Texture { image, sampler });
                }
                Some(at) => {
                    let Some(texture) = self.by_id.get_mut(id) else {
                        log::warn!("update of an unknown texture {id:?}");
                        continue;
                    };
                    texture.sampler = sampler;
                    copy_part(device, commands, &texture.image, change, at);
                }
            }
            if change.options.mipmap_mode.is_some() {
                let blit = commands.blitCommandEncoder().expect("a blit encoder");
                blit.generateMipmapsForTexture(&self.by_id[id].image);
                blit.endEncoding();
            }
        }
    }

    pub(crate) fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.by_id.remove(id);
        }
    }

    fn sampler(
        &mut self,
        device: &Device,
        options: TextureOptions,
    ) -> Retained<ProtocolObject<dyn MTLSamplerState>> {
        self.samplers
            .entry(options)
            .or_insert_with(|| {
                let descriptor = MTLSamplerDescriptor::new();
                descriptor.setMagFilter(filter(options.magnification));
                descriptor.setMinFilter(filter(options.minification));
                descriptor.setMipFilter(match options.mipmap_mode {
                    None => MTLSamplerMipFilter::NotMipmapped,
                    Some(TextureFilter::Nearest) => MTLSamplerMipFilter::Nearest,
                    Some(TextureFilter::Linear) => MTLSamplerMipFilter::Linear,
                });
                let wrap = match options.wrap_mode {
                    TextureWrapMode::ClampToEdge => MTLSamplerAddressMode::ClampToEdge,
                    TextureWrapMode::Repeat => MTLSamplerAddressMode::Repeat,
                    TextureWrapMode::MirroredRepeat => MTLSamplerAddressMode::MirrorRepeat,
                };
                descriptor.setSAddressMode(wrap);
                descriptor.setTAddressMode(wrap);
                device
                    .newSamplerStateWithDescriptor(&descriptor)
                    .expect("a sampler")
            })
            .clone()
    }
}

fn filter(filter: TextureFilter) -> MTLSamplerMinMagFilter {
    match filter {
        TextureFilter::Nearest => MTLSamplerMinMagFilter::Nearest,
        TextureFilter::Linear => MTLSamplerMinMagFilter::Linear,
    }
}

fn pixels(delta: &ImageDelta) -> (&[u8], MTLSize) {
    let ImageData::Color(image) = &delta.image;
    let [width, height] = image.size;
    let size = MTLSize {
        width,
        height,
        depth: 1,
    };
    (bytemuck::cast_slice(image.pixels.as_slice()), size)
}

fn new_image(device: &Device, delta: &ImageDelta) -> Retained<ProtocolObject<dyn MTLTexture>> {
    let (bytes, size) = pixels(delta);
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            MTLPixelFormat::RGBA8Unorm,
            size.width.max(1),
            size.height.max(1),
            delta.options.mipmap_mode.is_some(),
        )
    };
    descriptor.setUsage(MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Shared);
    let image = device
        .newTextureWithDescriptor(&descriptor)
        .expect("a texture");
    if let Some(bytes) =
        NonNull::new(bytes.as_ptr().cast_mut().cast()).filter(|_| !bytes.is_empty())
    {
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size,
        };
        unsafe {
            image.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                region,
                0,
                bytes,
                size.width * BYTES_PER_PIXEL,
            );
        }
    }
    image
}

/// Copied by the GPU in frame order: the frame before may still be reading `image`.
fn copy_part(
    device: &Device,
    commands: &Commands,
    image: &ProtocolObject<dyn MTLTexture>,
    delta: &ImageDelta,
    [x, y]: [usize; 2],
) {
    let (bytes, size) = pixels(delta);
    let Some(start) = NonNull::new(bytes.as_ptr().cast_mut().cast()).filter(|_| !bytes.is_empty())
    else {
        return;
    };
    let staging = unsafe {
        device.newBufferWithBytes_length_options(
            start,
            bytes.len(),
            MTLResourceOptions::MTLResourceStorageModeShared,
        )
    }
    .expect("a staging buffer");
    let blit = commands.blitCommandEncoder().expect("a blit encoder");
    unsafe {
        blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
            &staging,
            0,
            size.width * BYTES_PER_PIXEL,
            bytes.len(),
            size,
            image,
            0,
            0,
            MTLOrigin { x, y, z: 0 },
        );
    }
    blit.endEncoding();
}
