// SPDX-License-Identifier: MPL-2.0
//! Pictures without a window: a texture to draw into and its texels back in memory.

use crate::gpu::Gpu;
use crate::renderer::Target;
use crate::targets::TEXTURE;

/// Why a picture could not be read back.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// The card has stopped.
    #[error("the graphics card doesn't answer: {0}")]
    Device(#[from] wgpu::PollError),
    /// The memory could not be read.
    #[error("the picture can't be read back")]
    Mapping,
}

/// A texture in the place of a window.
#[derive(Debug)]
pub struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Offscreen {
    /// A picture of the given size.
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Self {
        let most = gpu.device.limits().max_texture_dimension_2d;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width: width.clamp(1, most),
                height: height.clamp(1, most),
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            ..TEXTURE
        });
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            texture,
        }
    }

    /// To draw into.
    pub fn target(&self) -> Target<'_> {
        Target {
            view: &self.view,
            format: self.texture.format(),
            size: (self.texture.width(), self.texture.height()),
        }
    }

    /// Its texels: sRGB with opacity, the top row first. Waits for the card.
    pub fn read(&self, gpu: &Gpu) -> Result<rsz_texture::Image, CaptureError> {
        let rgba = read_texture(gpu, &self.texture, 4)?;
        Ok(rsz_texture::Image {
            width: self.texture.width(),
            height: self.texture.height(),
            rgba,
        })
    }
}

/// The bytes of the first level of a texture made with `COPY_SRC`, without gaps between the rows. `texel` is the size of a texel in
/// bytes.
pub fn read_texture(gpu: &Gpu, texture: &wgpu::Texture, texel: u32) -> Result<Vec<u8>, CaptureError> {
    let (width, height) = (texture.width(), texture.height());
    let row = width * texel;
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        // nobody listens any more: nothing to do
        let _ = sender.send(result);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
    if !matches!(receiver.recv(), Ok(Ok(()))) {
        return Err(CaptureError::Mapping);
    }
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|_| CaptureError::Mapping)?;
    let mut bytes = Vec::with_capacity(row as usize * height as usize);
    for line in mapped.chunks(padded as usize) {
        bytes.extend_from_slice(line.get(..row as usize).unwrap_or(line));
    }
    Ok(bytes)
}
