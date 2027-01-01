// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the postprocessing of rendering/opengl46/opengl46renderer.cpp
//! From the light of the scene to the picture on the screen: the exposure, the glow, the tone mapping.

use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::layouts::{EXACT, SMOOTH, picture_entry, sampler_entry, uniform_entry};
use crate::pipelines::{ADDED, module, whole};
use crate::shaders;
use crate::targets::{COLOUR, TEXTURE, encodes, picture};
use crate::upscale::{Filter, fill, fill_timed};

/// Share of the blurred picture in the result.
pub(crate) const BLOOM_SHARE: f32 = 0.04;
/// The glow is made of so many smaller and smaller pictures, none smaller than this.
const BLOOM_LEVELS: usize = 6;
const BLOOM_SMALLEST: u32 = 8;

/// The pictures of the glow of a size.
#[derive(Debug)]
struct Bloom {
    size: (u32, u32),
    /// [`Post::of_view`]
    view: Option<u64>,
    levels: Vec<wgpu::TextureView>,
}

/// The most sizes the pictures of the glow are kept for.
const BLOOMS: usize = 4;

/// What an eye is used to: the exposure, which goes on from frame to frame.
#[derive(Debug)]
pub(crate) struct Sight {
    state: wgpu::Buffer,
    texture: wgpu::TextureView,
}

impl Sight {
    pub fn new(gpu: &Gpu) -> Self {
        let texture = gpu.device.create_texture_with_data(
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
        Self {
            state: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("exposure"),
                size: 16,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            texture: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }
}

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
    pub filter: Filter,
    soften: wgpu::RenderPipeline,
    mip: wgpu::RenderPipeline,
    bloom_first: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    /// The smaller pictures of the glow, for each size of a picture there was lately: the views of a frame take turns.
    blooms: Vec<Bloom>,
    /// The number of the picture which is drawn, if it has the size of the first one of the frame and is not that: then it has a glow of its
    /// own, as the second eye of a headset.
    pub of_view: Option<u64>,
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
                    ..uniform_entry(4, false, 0)
                },
            ],
        );
        let exposure_module = module(gpu, &shaders::EXPOSURE);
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
        let sight = Sight::new(gpu);

        let tone_layout = layout(
            "tone",
            &[
                picture_entry(0, SMOOTH),
                sampler_entry(1, wgpu::SamplerBindingType::Filtering),
                picture_entry(2, SMOOTH),
                picture_entry(3, EXACT),
                uniform_entry(4, false, 0),
            ],
        );
        let filter = Filter::new(gpu);
        let blurred = |fragment, target| filter.pipeline(gpu, fragment, target);
        Self {
            soften: blurred("fs_soften", COLOUR.into()),
            mip: blurred("fs_copy", wgpu::TextureFormat::Rgba8UnormSrgb.into()),
            bloom_first: blurred("fs_bloom_first", COLOUR.into()),
            bloom_down: blurred("fs_bloom_down", COLOUR.into()),
            bloom_up: blurred("fs_bloom_up", ADDED),
            blooms: Vec::new(),
            of_view: None,
            exposure_layout,
            count: computing("count"),
            settle: computing("settle"),
            histogram: buffer("histogram", 1024),
            state: sight.state,
            exposure: sight.texture,
            tone_pipeline_layout: pipeline_layout("tone", &tone_layout),
            tone_layout,
            tone_module: module(gpu, &shaders::TONE),
            tones: Vec::new(),
            black: picture(device, "black", (1, 1), COLOUR, 1),
            filter,
        }
    }

    /// Changes the eye for another one.
    pub fn swap(&mut self, sight: &mut Sight) {
        std::mem::swap(&mut self.state, &mut sight.state);
        std::mem::swap(&mut self.exposure, &mut sight.texture);
    }

    /// Makes the smaller levels of the map of the sky from its first one.
    pub fn soften(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, levels: &[wgpu::TextureView]) {
        self.chain(gpu, encoder, levels, &self.soften);
    }

    /// Makes the smaller levels of a picture of the scene from its first one, each softer than the one before.
    pub fn smaller(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, levels: &[wgpu::TextureView]) {
        self.chain(gpu, encoder, levels, &self.bloom_down);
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
            // all of it is drawn over: to clear it first would only take time
            fill(encoder, pipeline, &group, &pair[1], wgpu::LoadOp::Load);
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
            // every fourth pixel, 16 of them in a group
            pass.dispatch_workgroups(size.0.div_ceil(64), size.1.div_ceil(64), 1);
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
        let view = self.of_view;
        let own = |bloom: &Bloom| bloom.size == size && bloom.view == view;
        let known = self.blooms.iter().position(own);
        let bloom = known.map(|index| self.blooms.remove(index)).unwrap_or_else(|| {
            let mut levels = Vec::new();
            let (mut width, mut height) = (size.0 / 2, size.1 / 2);
            while levels.len() < BLOOM_LEVELS && width.min(height) >= BLOOM_SMALLEST {
                levels.push(picture(&gpu.device, "glow", (width, height), COLOUR, 1));
                (width, height) = (width / 2, height / 2);
            }
            Bloom { size, view, levels }
        });
        // the one in use is the first
        self.blooms.insert(0, bloom);
        self.blooms.truncate(BLOOMS);
        let bloom = &self.blooms[0].levels;
        let mut from = source;
        for (index, level) in bloom.iter().enumerate() {
            let pipeline = if index == 0 {
                &self.bloom_first
            } else {
                &self.bloom_down
            };
            fill(
                encoder,
                pipeline,
                &self.filter.group(gpu, from),
                level,
                wgpu::LoadOp::Load,
            );
            from = level;
        }
        for pair in bloom.windows(2).rev() {
            fill(
                encoder,
                &self.bloom_up,
                &self.filter.group(gpu, &pair[1]),
                &pair[0],
                wgpu::LoadOp::Load,
            );
        }
    }

    /// Whether the glow of a picture of that size is still there.
    pub fn has_glow(&self, size: (u32, u32)) -> bool {
        self.blooms
            .first()
            .is_some_and(|bloom| bloom.size == size && bloom.view == self.of_view)
    }

    /// The picture as it is shown. Its last pass can read the clock of the card.
    pub fn tone(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        target: (
            &wgpu::TextureView,
            wgpu::TextureFormat,
            Option<wgpu::RenderPassTimestampWrites<'_>>,
        ),
        bloom: bool,
        frame: u64,
    ) {
        // made just before
        let levels = self.blooms.first().map_or(&[][..], |bloom| &bloom.levels);
        let glow = levels.first().filter(|_| bloom);
        let share = if glow.is_some() { BLOOM_SHARE } else { 0.0 };
        let look = [share, 1.0 / levels.len().max(1) as f32, (frame % 64) as f32, 0.0];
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
        fill_timed(
            encoder,
            &self.tones[place].1,
            &group,
            target.0,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            target.2,
        );
    }
}
