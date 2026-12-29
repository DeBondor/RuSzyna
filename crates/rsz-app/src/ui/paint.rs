// SPDX-License-Identifier: MPL-2.0
//! Draws a [`Canvas`] over a picture.

use rsz_core::glam::Vec2;
use rsz_render::{Gpu, Target};
use wgpu::util::DeviceExt;

use crate::ui::canvas::{Canvas, Quad, Slot};
use crate::ui::font::ATLAS;

const SHADER: &str = include_str!("paint.wgsl");

/// The pipelines and pictures of the interface.
pub struct Painter {
    layout: wgpu::BindGroupLayout,
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    letters: wgpu::Texture,
    version: u64,
    /// By [`Slot`], with the width by the height of each which is there.
    pictures: [(wgpu::Texture, Option<f32>); 2],
}

/// Whether a format turns linear light into sRGB by itself.
pub fn is_srgb(format: wgpu::TextureFormat) -> bool {
    use wgpu::TextureFormat as F;
    matches!(format, F::Bgra8UnormSrgb | F::Rgba8UnormSrgb)
}

fn texture(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat, label: &str) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn fill(gpu: &Gpu, texture: &wgpu::Texture, bytes: &[u8], texel: u32) {
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(texture.width() * texel),
            rows_per_image: None,
        },
        texture.size(),
    );
}

/// Some rows of the picture of the letters.
fn fill_rows(gpu: &Gpu, letters: &wgpu::Texture, pixels: &[u8], (from, to): (u32, u32)) {
    let to = to.min(ATLAS);
    let bytes = pixels.get((from * ATLAS) as usize..(to * ATLAS) as usize);
    let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty()) else {
        return;
    };
    let mut place = letters.as_image_copy();
    place.origin.y = from;
    gpu.queue.write_texture(
        place,
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(ATLAS),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: ATLAS,
            height: to - from,
            depth_or_array_layers: 1,
        },
    );
}

impl Painter {
    /// Makes what every picture needs.
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let sampled = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        Self {
            layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("interface"),
                entries: &[
                    entry(0, uniform),
                    entry(1, sampled),
                    entry(2, sampled),
                    entry(3, sampler),
                    entry(4, sampled),
                ],
            }),
            pipelines: Vec::new(),
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("interface"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("interface"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            }),
            letters: texture(gpu, (ATLAS, ATLAS), wgpu::TextureFormat::R8Unorm, "letters"),
            version: 0,
            pictures: ["no photo", "no train"].map(|label| {
                let none = texture(gpu, (1, 1), wgpu::TextureFormat::Rgba8UnormSrgb, label);
                (none, None)
            }),
        }
    }

    /// A picture [`Canvas::photo`] or [`Canvas::train`] draws: sRGB with opacity, the top row first.
    pub fn set_picture(&mut self, gpu: &Gpu, slot: Slot, image: Option<&rsz_texture::Image>) {
        let most = gpu.device.limits().max_texture_dimension_2d;
        let sound = image.filter(|image| {
            let texels = image.width as usize * image.height as usize;
            texels > 0 && image.width <= most && image.height <= most && image.rgba.len() == texels * 4
        });
        let own = &mut self.pictures[slot as usize];
        own.1 = sound.map(|image| image.width as f32 / image.height as f32);
        if let Some(image) = sound {
            let size = (image.width, image.height);
            own.0 = texture(gpu, size, wgpu::TextureFormat::Rgba8UnormSrgb, "picture");
            fill(gpu, &own.0, &image.rgba, 4);
        }
    }

    /// The width of a picture by its height, if there is one.
    pub fn aspect(&self, slot: Slot) -> Option<f32> {
        self.pictures[slot as usize].1
    }

    fn pipeline(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> usize {
        if let Some(place) = self.pipelines.iter().position(|(known, _)| *known == format) {
            return place;
        }
        let device = &gpu.device;
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("interface"),
            bind_group_layouts: &[Some(&self.layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("interface"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.push((format, pipeline));
        self.pipelines.len() - 1
    }

    /// Draws the canvas over what is in the target, or over `background` (linear) in place of it. The commands are still to be given to the
    /// card, if there are any.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        canvas: &mut Canvas,
        target: &Target<'_>,
        background: Option<wgpu::Color>,
    ) -> Option<wgpu::CommandEncoder> {
        if canvas.quads.is_empty() && background.is_none() {
            return None;
        }
        if self.version != canvas.fonts.version {
            // only the rows with new letters, but all of them for a card which has none yet
            let changed = canvas.fonts.take_changed();
            let rows = if self.version == 0 {
                Some((0, ATLAS))
            } else {
                changed
            };
            self.version = canvas.fonts.version;
            if let Some(rows) = rows {
                fill_rows(gpu, &self.letters, &canvas.fonts.pixels, rows);
            }
        }
        let place = self.pipeline(gpu, target.format);
        let size = Vec2::new(target.size.0 as f32, target.size.1 as f32);
        let encode = f32::from(u8::from(!is_srgb(target.format)));
        let globals = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("interface"),
            contents: bytemuck::cast_slice(&[size.x, size.y, encode, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let quads = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("interface"),
            contents: if canvas.quads.is_empty() {
                &[0; size_of::<Quad>()]
            } else {
                bytemuck::cast_slice(&canvas.quads)
            },
            usage: wgpu::BufferUsages::VERTEX,
        });
        let view = |texture: &wgpu::Texture| texture.create_view(&wgpu::TextureViewDescriptor::default());
        let letters = view(&self.letters);
        let [photo, train] = [Slot::Photo, Slot::Train].map(|slot| view(&self.pictures[slot as usize].0));
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("interface"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&letters),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&photo),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&train),
                },
            ],
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("interface"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: background.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            if !canvas.quads.is_empty() {
                pass.set_pipeline(&self.pipelines[place].1);
                pass.set_bind_group(0, &group, &[]);
                pass.set_vertex_buffer(0, quads.slice(..));
                pass.draw(0..4, 0..canvas.quads.len() as u32);
            }
        }
        Some(encoder)
    }
}
