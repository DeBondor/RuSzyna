// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the postprocessing of rendering/opengl46/opengl46renderer.cpp
//! From the light of the scene to the picture on the screen: many samples to one, the exposure, the glow, the tone mapping.

use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::pipelines::{ADDED, EXACT, SMOOTH, module, picture_entry, sampler_entry, uniform_entry, whole};
use crate::shaders;
use crate::targets::{COLOUR, Layers, MOTION, REACTIVE, TEXTURE, encodes, picture};
use crate::upscale::{Filter, fill};

/// Share of the blurred picture in the result.
pub(crate) const BLOOM_SHARE: f32 = 0.04;
/// The glow is made of so many smaller and smaller pictures, none smaller than this.
const BLOOM_LEVELS: usize = 6;
const BLOOM_SMALLEST: u32 = 8;

/// How the exposure is found.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExposureRules {
    pub elapsed: f32,
    /// In steps of twice the light.
    pub correction: f32,
    pub range: (f32, f32),
    /// Without getting used to it slowly.
    pub at_once: bool,
    /// It doesn't follow the picture but is this.
    pub fixed: Option<f32>,
}

#[derive(Debug)]
pub(crate) struct Post {
    resolve_layout: wgpu::BindGroupLayout,
    resolve: wgpu::RenderPipeline,
    pub filter: Filter,
    soften: wgpu::RenderPipeline,
    mip: wgpu::RenderPipeline,
    bloom_first: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    bloom: Vec<wgpu::TextureView>,
    bloom_size: (u32, u32),
    exposure_layout: wgpu::BindGroupLayout,
    count: wgpu::ComputePipeline,
    settle: wgpu::ComputePipeline,
    histogram: wgpu::Buffer,
    state: wgpu::Buffer,
    /// One texel: the exposure.
    pub exposure: wgpu::TextureView,
    tone_layout: wgpu::BindGroupLayout,
    tone_pipeline_layout: wgpu::PipelineLayout,
    tone_module: wgpu::ShaderModule,
    tones: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    black: wgpu::TextureView,
}

fn view(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

impl Post {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let pipeline_layout = |label, group: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(group)],
                immediate_size: 0,
            })
        };
        let many = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: true,
            },
            ..picture_entry(binding, sample_type)
        };
        let resolve_layout = layout(
            "resolve",
            &[
                many(0, EXACT),
                many(1, EXACT),
                many(2, EXACT),
                many(3, wgpu::TextureSampleType::Depth),
            ],
        );
        let resolve_module = module(device, "resolve", shaders::RESOLVE);
        let resolve = whole(
            device,
            &pipeline_layout("resolve", &resolve_layout),
            &resolve_module,
            ("vs_whole", "fs_resolve"),
            &[Some(COLOUR.into()), Some(MOTION.into()), Some(REACTIVE.into())],
            &[],
            true,
        );

        let compute = wgpu::ShaderStages::COMPUTE;
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let exposure_layout = layout(
            "exposure",
            &[
                wgpu::BindGroupLayoutEntry {
                    visibility: compute,
                    ..picture_entry(0, EXACT)
                },
                storage(1),
                storage(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: compute,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    visibility: compute,
                    ..uniform_entry(4, false)
                },
            ],
        );
        let exposure_module = module(device, "exposure", shaders::EXPOSURE);
        let exposure_pipeline_layout = pipeline_layout("exposure", &exposure_layout);
        let computing = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&exposure_pipeline_layout),
                module: &exposure_module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let exposure = device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("exposure"),
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                ..TEXTURE
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::bytes_of(&1.0_f32),
        );

        let tone_layout = layout(
            "tone",
            &[
                picture_entry(0, SMOOTH),
                sampler_entry(1, wgpu::SamplerBindingType::Filtering),
                picture_entry(2, SMOOTH),
                picture_entry(3, EXACT),
                uniform_entry(4, false),
            ],
        );
        let filter = Filter::new(gpu);
        let blurred = |fragment, target| filter.pipeline(gpu, fragment, target);
        Self {
            resolve_layout,
            resolve,
            soften: blurred("fs_soften", COLOUR.into()),
            mip: blurred("fs_copy", wgpu::TextureFormat::Rgba8UnormSrgb.into()),
            bloom_first: blurred("fs_bloom_first", COLOUR.into()),
            bloom_down: blurred("fs_bloom_down", COLOUR.into()),
            bloom_up: blurred("fs_bloom_up", ADDED),
            bloom: Vec::new(),
            bloom_size: (0, 0),
            exposure_layout,
            count: computing("count"),
            settle: computing("settle"),
            histogram: buffer("histogram", 1024),
            state: buffer("exposure", 16),
            exposure: exposure.create_view(&wgpu::TextureViewDescriptor::default()),
            tone_pipeline_layout: pipeline_layout("tone", &tone_layout),
            tone_layout,
            tone_module: module(device, "tone", shaders::TONE),
            tones: Vec::new(),
            black: picture(device, "black", (1, 1), COLOUR, 1),
            filter,
        }
    }

    /// Many samples to one.
    pub fn resolve(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, from: &Layers, to: &Layers) {
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resolve"),
            layout: &self.resolve_layout,
            entries: &[
                view(0, &from.colour),
                view(1, &from.motion),
                view(2, &from.reactive),
                view(3, &from.depth),
            ],
        });
        let target = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("resolve"),
            color_attachments: &[target(&to.colour), target(&to.motion), target(&to.reactive)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &to.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.resolve);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Makes the smaller levels of the map of the sky from its first one.
    pub fn soften(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, levels: &[wgpu::TextureView]) {
        self.chain(gpu, encoder, levels, &self.soften);
    }

    /// Makes the smaller levels of a canvas from its first one.
    pub fn mips(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, canvas: &wgpu::Texture) {
        let levels: Vec<_> = (0..canvas.mip_level_count())
            .map(|level| {
                canvas.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        self.chain(gpu, encoder, &levels, &self.mip);
    }

    fn chain(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        levels: &[wgpu::TextureView],
        pipeline: &wgpu::RenderPipeline,
    ) {
        for pair in levels.windows(2) {
            let group = self.filter.group(gpu, &pair[0]);
            fill(
                encoder,
                pipeline,
                &group,
                &pair[1],
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
        }
    }

    /// Finds the exposure for a picture of the given size.
    pub fn expose(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        size: (u32, u32),
        rules: ExposureRules,
    ) {
        let at_once = if rules.at_once { 1.0 } else { 0.0 };
        let numbers: [f32; 8] = [
            rules.elapsed,
            rules.correction,
            rules.range.0,
            rules.range.1,
            at_once,
            rules.fixed.unwrap_or(0.0),
            0.0,
            0.0,
        ];
        let uniform = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exposure"),
            contents: bytemuck::cast_slice(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exposure"),
            layout: &self.exposure_layout,
            entries: &[
                view(0, source),
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.histogram.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.state.as_entire_binding(),
                },
                view(3, &self.exposure),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_bind_group(0, &group, &[]);
        if rules.fixed.is_none() {
            pass.set_pipeline(&self.count);
            // every second pixel, 16 of them in a group
            pass.dispatch_workgroups(size.0.div_ceil(32), size.1.div_ceil(32), 1);
        }
        pass.set_pipeline(&self.settle);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Makes the glow of a picture.
    pub fn glow(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        if self.bloom_size != size || self.bloom.is_empty() {
            self.bloom_size = size;
            self.bloom.clear();
            let (mut width, mut height) = (size.0 / 2, size.1 / 2);
            while self.bloom.len() < BLOOM_LEVELS && width.min(height) >= BLOOM_SMALLEST {
                self.bloom
                    .push(picture(&gpu.device, "glow", (width, height), COLOUR, 1));
                (width, height) = (width / 2, height / 2);
            }
        }
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let mut from = source;
        for (index, level) in self.bloom.iter().enumerate() {
            let pipeline = if index == 0 {
                &self.bloom_first
            } else {
                &self.bloom_down
            };
            fill(encoder, pipeline, &self.filter.group(gpu, from), level, clear);
            from = level;
        }
        for pair in self.bloom.windows(2).rev() {
            fill(
                encoder,
                &self.bloom_up,
                &self.filter.group(gpu, &pair[1]),
                &pair[0],
                wgpu::LoadOp::Load,
            );
        }
    }

    /// The picture as it is shown.
    pub fn tone(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        target: (&wgpu::TextureView, wgpu::TextureFormat),
        bloom: bool,
        frame: u64,
    ) {
        let glow = self.bloom.first().filter(|_| bloom);
        let share = if glow.is_some() { BLOOM_SHARE } else { 0.0 };
        let look = [
            share,
            1.0 / self.bloom.len().max(1) as f32,
            (frame % 64) as f32,
            0.0,
        ];
        let uniform = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("look"),
            contents: bytemuck::cast_slice(&look),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tone"),
            layout: &self.tone_layout,
            entries: &[
                view(0, source),
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.filter.sampler),
                },
                view(2, glow.unwrap_or(&self.black)),
                view(3, &self.exposure),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let format = target.1;
        let place = self
            .tones
            .iter()
            .position(|(made, _)| *made == format)
            .unwrap_or_else(|| {
                let encode = if encodes(format) { 0.0 } else { 1.0 };
                let pipeline = whole(
                    &gpu.device,
                    &self.tone_pipeline_layout,
                    &self.tone_module,
                    ("vs_whole", "fs_tone"),
                    &[Some(format.into())],
                    &[("ENCODE", encode)],
                    false,
                );
                self.tones.push((format, pipeline));
                self.tones.len() - 1
            });
        fill(
            encoder,
            &self.tones[place].1,
            &group,
            target.0,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        );
    }
}
