use std::ptr::NonNull;

use egui::epaint::{Primitive, Vertex};
use egui::{ClippedPrimitive, Rect, TexturesDelta};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLDevice, MTLIndexType, MTLLibrary, MTLLoadAction, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLResourceOptions, MTLScissorRect, MTLStoreAction, MTLTexture,
};

use crate::textures::Textures;
use crate::PainterError;

const SHADERS: &str = include_str!("egui.metal");
pub(crate) const TARGET_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
const MIN_BUFFER_BYTES: usize = 64 * 1024;

type Device = ProtocolObject<dyn MTLDevice>;
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// The vertices and indices of one frame, reused once the GPU is done with it.
#[derive(Default)]
pub struct FrameBuffers {
    vertices: Option<Buffer>,
    indices: Option<Buffer>,
}

/// Where and how a frame is drawn.
pub struct Target<'a> {
    pub texture: &'a ProtocolObject<dyn MTLTexture>,
    pub pixels_per_point: f32,
    pub clear_color: [f32; 4],
}

/// Turns egui's meshes and textures into Metal commands, for any target texture.
pub struct Renderer {
    device: Retained<Device>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    textures: Textures,
}

impl Renderer {
    pub fn new(device: Retained<Device>) -> Result<Self, PainterError> {
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| PainterError("no command queue".to_owned()))?;
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADERS), None)
            .map_err(|err| PainterError(err.localizedDescription().to_string()))?;
        let function = |name| {
            library
                .newFunctionWithName(&NSString::from_str(name))
                .ok_or_else(|| PainterError(format!("no shader {name}")))
        };
        let descriptor = MTLRenderPipelineDescriptor::new();
        descriptor.setVertexFunction(Some(&*function("egui_vertex")?));
        descriptor.setFragmentFunction(Some(&*function("egui_fragment")?));
        let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
        color.setPixelFormat(TARGET_FORMAT);
        color.setBlendingEnabled(true);
        // egui's colors carry a premultiplied alpha.
        color.setSourceRGBBlendFactor(MTLBlendFactor::One);
        color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        color.setSourceAlphaBlendFactor(MTLBlendFactor::OneMinusDestinationAlpha);
        color.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
        let pipeline = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|err| PainterError(err.localizedDescription().to_string()))?;
        Ok(Self {
            device,
            queue,
            pipeline,
            textures: Textures::default(),
        })
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    /// Takes in texture changes without drawing: an unpainted frame's must not be lost.
    pub fn update_textures(&mut self, delta: &TexturesDelta) {
        if !delta.set.is_empty() {
            let commands = self.queue.commandBuffer().expect("a command buffer");
            self.textures.update(&self.device, &commands, delta);
            commands.commit();
        }
        self.textures.free(delta);
    }

    /// The commands that draw `primitives` to `target`, left for the caller to commit.
    pub fn draw(
        &mut self,
        target: &Target<'_>,
        buffers: &mut FrameBuffers,
        primitives: &[ClippedPrimitive],
        delta: &TexturesDelta,
    ) -> Retained<ProtocolObject<dyn MTLCommandBuffer>> {
        let commands = self.queue.commandBuffer().expect("a command buffer");
        self.textures.update(&self.device, &commands, delta);
        buffers.fill(&self.device, primitives);

        let pass = unsafe { MTLRenderPassDescriptor::new() };
        let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(target.texture));
        color.setLoadAction(MTLLoadAction::Clear);
        color.setStoreAction(MTLStoreAction::Store);
        let [red, green, blue, alpha] = target.clear_color.map(f64::from);
        color.setClearColor(MTLClearColor {
            red,
            green,
            blue,
            alpha,
        });
        let encoder = commands
            .renderCommandEncoderWithDescriptor(&pass)
            .expect("a render encoder");
        self.encode(&encoder, target, buffers, primitives);
        encoder.endEncoding();
        self.textures.free(delta);
        commands
    }

    fn encode(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        target: &Target<'_>,
        buffers: &FrameBuffers,
        primitives: &[ClippedPrimitive],
    ) {
        let (Some(vertices), Some(indices)) = (&buffers.vertices, &buffers.indices) else {
            return;
        };
        let size = [target.texture.width(), target.texture.height()];
        let points = size.map(|side| side as f32 / target.pixels_per_point);
        encoder.setRenderPipelineState(&self.pipeline);
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(vertices), 0, 0);
            encoder.setVertexBytes_length_atIndex(
                NonNull::from(&points).cast(),
                size_of_val(&points),
                1,
            );
        }
        let (mut first_vertex, mut first_index) = (0, 0);
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Primitive::Mesh(mesh) = primitive else {
                log::warn!("paint callbacks are not supported");
                continue;
            };
            let scissor = scissor(*clip_rect, target.pixels_per_point, size);
            if let (Some(scissor), Some(texture), false) = (
                scissor,
                self.textures.get(mesh.texture_id),
                mesh.indices.is_empty(),
            ) {
                encoder.setScissorRect(scissor);
                unsafe {
                    encoder.setFragmentTexture_atIndex(Some(&texture.image), 0);
                    encoder.setFragmentSamplerState_atIndex(Some(&texture.sampler), 0);
                    encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                        MTLPrimitiveType::Triangle,
                        mesh.indices.len(),
                        MTLIndexType::UInt32,
                        indices,
                        first_index * size_of::<u32>(),
                        1,
                        first_vertex as isize,
                        0,
                    );
                }
            }
            first_vertex += mesh.vertices.len();
            first_index += mesh.indices.len();
        }
    }
}

impl FrameBuffers {
    fn fill(&mut self, device: &Device, primitives: &[ClippedPrimitive]) {
        let meshes = || {
            primitives
                .iter()
                .filter_map(|clipped| match &clipped.primitive {
                    Primitive::Mesh(mesh) => Some(mesh),
                    Primitive::Callback(_) => None,
                })
        };
        let vertices =
            meshes().map(|mesh| mesh.vertices.len()).sum::<usize>() * size_of::<Vertex>();
        let indices = meshes().map(|mesh| mesh.indices.len()).sum::<usize>() * size_of::<u32>();
        write(
            device,
            &mut self.vertices,
            vertices,
            meshes().map(|mesh| bytemuck::cast_slice(&mesh.vertices)),
        );
        write(
            device,
            &mut self.indices,
            indices,
            meshes().map(|mesh| bytemuck::cast_slice(&mesh.indices)),
        );
    }
}

/// Writes `parts` one after the other in `buffer`, replaced when too small for `bytes` or
/// far too big.
fn write<'a>(
    device: &Device,
    buffer: &mut Option<Buffer>,
    bytes: usize,
    parts: impl Iterator<Item = &'a [u8]>,
) {
    // Half as much again, so a frame a little bigger than the last fits.
    let wanted = (bytes + bytes / 2).max(MIN_BUFFER_BYTES);
    let fits = |held: &Buffer| (bytes..=wanted * 4).contains(&held.length());
    if !buffer.as_ref().is_some_and(fits) {
        *buffer = None;
        *buffer = device.newBufferWithLength_options(
            wanted,
            MTLResourceOptions::MTLResourceStorageModeShared
                | MTLResourceOptions::MTLResourceCPUCacheModeWriteCombined,
        );
    }
    let Some(buffer) = buffer else { return };
    let mut end = buffer.contents().cast::<u8>().as_ptr();
    for part in parts {
        unsafe {
            std::ptr::copy_nonoverlapping(part.as_ptr(), end, part.len());
            end = end.add(part.len());
        }
    }
}

/// `clip` in whole pixels of a `width × height` target, `None` when nothing is left of it.
fn scissor(
    clip: Rect,
    pixels_per_point: f32,
    [width, height]: [usize; 2],
) -> Option<MTLScissorRect> {
    let pixel = |points: f32, side: usize| {
        ((points * pixels_per_point).round().max(0.0) as usize).min(side)
    };
    let (left, top) = (pixel(clip.min.x, width), pixel(clip.min.y, height));
    let (right, bottom) = (pixel(clip.max.x, width), pixel(clip.max.y, height));
    (right > left && bottom > top).then(|| MTLScissorRect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Color32, Mesh, Rect};
    use objc2_metal::{
        MTLCreateSystemDefaultDevice, MTLOrigin, MTLRegion, MTLSize, MTLStorageMode,
        MTLTextureDescriptor, MTLTextureUsage,
    };

    const SIDE: usize = 4;

    /// The BGRA pixels of a `SIDE`-wide square `mesh` is drawn to, over black.
    fn drawn(renderer: &mut Renderer, mesh: Mesh, delta: &TexturesDelta) -> [[u8; 4]; SIDE * SIDE] {
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                TARGET_FORMAT,
                SIDE,
                SIDE,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        descriptor.setStorageMode(MTLStorageMode::Shared);
        let texture = renderer
            .device()
            .newTextureWithDescriptor(&descriptor)
            .unwrap();
        let target = Target {
            texture: &texture,
            pixels_per_point: 1.0,
            clear_color: [0.0, 0.0, 0.0, 1.0],
        };
        let primitives = [ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive: Primitive::Mesh(mesh),
        }];
        let commands = renderer.draw(&target, &mut FrameBuffers::default(), &primitives, delta);
        commands.commit();
        unsafe { commands.waitUntilCompleted() };
        let mut pixels = [[0; 4]; SIDE * SIDE];
        let whole = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width: SIDE,
                height: SIDE,
                depth: 1,
            },
        };
        unsafe {
            texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::from(&mut pixels).cast(),
                SIDE * 4,
                whole,
                0,
            );
        }
        pixels
    }

    #[test]
    fn a_mesh_lands_the_right_way_up_in_its_own_color() {
        let device = unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) };
        // A virtual machine without a GPU has nothing to draw with.
        let Some(device) = device else { return };
        let mut renderer = Renderer::new(device).unwrap();
        let white = egui::ColorImage::filled([1, 1], Color32::WHITE);
        let delta = TexturesDelta {
            set: vec![(
                egui::TextureId::default(),
                egui::epaint::ImageDelta::full(white, egui::TextureOptions::NEAREST),
            )],
            free: Vec::new(),
        };
        let mut mesh = Mesh::default();
        let top_right = Rect::from_min_max(pos2(2.0, 0.0), pos2(4.0, 1.0));
        mesh.add_colored_rect(top_right, Color32::from_rgb(250, 120, 30));

        let pixels = drawn(&mut renderer, mesh, &delta);

        for (index, [blue, green, red, _]) in pixels.into_iter().enumerate() {
            let expected = if index == 2 || index == 3 {
                [250, 120, 30]
            } else {
                [0; 3]
            };
            let off_by = [red, green, blue]
                .iter()
                .zip(expected)
                .map(|(drawn, wanted): (&u8, u8)| drawn.abs_diff(wanted))
                .max();
            assert!(off_by <= Some(1), "pixel {index}: {:?}", [red, green, blue]);
        }
    }

    #[test]
    fn a_clip_rect_past_the_target_is_cut_to_it() {
        let clip = Rect::from_min_max(pos2(-10.0, 5.0), pos2(1_000.0, 20.4));
        let cut = scissor(clip, 2.0, [100, 100]).unwrap();
        assert_eq!((cut.x, cut.y, cut.width, cut.height), (0, 10, 100, 31));
    }

    #[test]
    fn a_clip_rect_outside_the_target_draws_nothing() {
        let clip = Rect::from_min_max(pos2(60.0, 0.0), pos2(80.0, 10.0));
        assert!(scissor(clip, 2.0, [100, 100]).is_none());
    }
}
