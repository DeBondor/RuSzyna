// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/temporalaa.h, rendering/common/temporalaa.cpp
//! From the size the scene is drawn at to the size it is shown at. FSR, DLSS and MetalFX, in
//! [`upscaling`](crate::upscaling), are further kinds of [`Upscaler`].

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2};
use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::layouts::{EXACT, SMOOTH, picture_entry, sampler_entry, uniform_entry};
use crate::pipelines::{module, whole};
use crate::shaders;
use crate::targets::{COLOUR, picture};
use crate::upscaling::finish::Finish;

/// What an upscaler gets. All pictures but the exposure are of the size the scene was drawn at.
#[derive(Clone, Copy, Debug)]
pub struct UpscaleInputs<'a> {
    /// Linear light, before the exposure.
    pub colour: &'a wgpu::TextureView,
    /// Reversed: 1 at the near plane, 0 at infinity.
    pub depth: &'a wgpu::TextureView,
    /// From where a point is to where it was in the last frame, in shares of the picture, `y` down, without the jitter.
    pub motion: &'a wgpu::TextureView,
    /// How little the motion says about a pixel, 0 to 1.
    pub reactive: &'a wgpu::TextureView,
    /// One texel: what the colour of the last frame was multiplied by before the tone mapping.
    pub exposure: &'a wgpu::TextureView,
    /// Normal and roughness, albedo: only when [`Settings::surface_targets`](crate::Settings::surface_targets) asks for them.
    pub surfaces: Option<(&'a wgpu::TextureView, &'a wgpu::TextureView)>,
    /// The picture before the transparent things were drawn, if an effect keeps it.
    pub opaque: Option<&'a wgpu::TextureView>,
    /// The size the scene was drawn at.
    pub drawn: (u32, u32),
    /// The size to make.
    pub shown: (u32, u32),
    /// How far the picture was moved for this frame, in pixels of the drawn size, `y` down.
    pub jitter: Vec2,
    /// From the clip space of this frame to that of the last one, for what stands still in the world, both without the jitter.
    pub back: Mat4,
    /// Distance of the near plane; the far one is at infinity.
    pub near: f32,
    /// Angle of view from the bottom to the top, radians.
    pub fov: f32,
    /// Seconds since the last frame.
    pub elapsed: f32,
    /// This frame has nothing to do with the last one.
    pub reset: bool,
}

/// Makes the picture of the size of the output.
pub trait Upscaler: std::fmt::Debug + Send {
    /// How many different offsets the frames are moved by before they come again; 0: the frames are not moved.
    fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32;

    /// Whether it does anything when both sizes are the same.
    fn always(&self) -> bool;

    /// The scale nearest to `scale` it can work with: sides of the scene against those of the output.
    fn fitting(&self, scale: f32) -> f32 {
        scale
    }

    /// Another sharpness from the next frame on, 0 to 1, if it has any.
    fn set_sharpness(&mut self, _gpu: &Gpu, _sharpness: f32) {}

    /// Work which can't go into the list of commands of the frame but needs one of its own. It is done after all which was recorded so far, and
    /// before [`Upscaler::upscale`], which is asked for right after this. Most have none.
    fn apart(&mut self, _gpu: &Gpu, _inputs: &UpscaleInputs<'_>) -> Option<wgpu::CommandEncoder> {
        None
    }

    /// Records the work. `output` is a picture of the size [`UpscaleInputs::shown`] in the format of the colour.
    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    );
}

/// Draws over a whole picture.
pub(crate) fn fill(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) {
    fill_timed(encoder, pipeline, group, target, load, None);
}

/// The same in a pass which reads the clock of the card.
pub(crate) fn fill_timed(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    clock: Option<wgpu::RenderPassTimestampWrites<'_>>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("fill"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        timestamp_writes: clock,
        ..wgpu::RenderPassDescriptor::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

/// Stretches the picture, nothing more.
#[derive(Debug)]
pub struct PlainScale {
    filter: Filter,
}

/// Copies and blurs of one picture into another.
#[derive(Debug)]
pub(crate) struct Filter {
    pub layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
    pub module: wgpu::ShaderModule,
    pub pipeline_layout: wgpu::PipelineLayout,
    pub copy: wgpu::RenderPipeline,
}

impl Filter {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("filter"),
            entries: &[
                picture_entry(0, SMOOTH),
                sampler_entry(1, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("filter"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = module(gpu, &shaders::FILTER);
        let copy = whole(
            device,
            &pipeline_layout,
            &module,
            ("vs_whole", "fs_copy"),
            &[Some(COLOUR.into())],
            &[],
            false,
        );
        Self {
            layout,
            sampler: smooth(device),
            module,
            pipeline_layout,
            copy,
        }
    }

    pub fn pipeline(
        &self,
        gpu: &Gpu,
        fragment: &str,
        target: wgpu::ColorTargetState,
    ) -> wgpu::RenderPipeline {
        whole(
            &gpu.device,
            &self.pipeline_layout,
            &self.module,
            ("vs_whole", fragment),
            &[Some(target)],
            &[],
            false,
        )
    }

    pub fn group(&self, gpu: &Gpu, source: &wgpu::TextureView) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("filter"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

pub(crate) fn smooth(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("smooth"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..wgpu::SamplerDescriptor::default()
    })
}

impl PlainScale {
    /// It keeps no history.
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            filter: Filter::new(gpu),
        }
    }
}

impl Upscaler for PlainScale {
    fn jitter_length(&self, _: (u32, u32), _: (u32, u32)) -> u32 {
        0
    }

    fn always(&self) -> bool {
        false
    }

    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    ) {
        let group = self.filter.group(gpu, inputs.colour);
        fill(
            encoder,
            &self.filter.copy,
            &group,
            output,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        );
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct WayBack {
    back: Mat4,
    sizes: [f32; 4],
    more: [f32; 4],
}

/// Blends the last frames into each frame: no stairs on edges, whole wires, and a scene drawn smaller looks larger than it is.
#[derive(Debug)]
pub struct TemporalAa {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    finish: Finish,
    sampler: wgpu::Sampler,
    history: Option<[wgpu::TextureView; 2]>,
    size: (u32, u32),
    /// Which of the two holds the last frame, once there is one.
    last: Option<usize>,
}

impl TemporalAa {
    /// With an empty history.
    pub fn new(gpu: &Gpu) -> Self {
        Self::sharpened(gpu, 0.0)
    }

    /// The same with a sharpness from 0 to 1.
    pub fn sharpened(gpu: &Gpu, sharpness: f32) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("temporal"),
            entries: &[
                picture_entry(0, EXACT),
                picture_entry(1, EXACT),
                picture_entry(2, EXACT),
                picture_entry(3, wgpu::TextureSampleType::Depth),
                picture_entry(4, SMOOTH),
                sampler_entry(5, wgpu::SamplerBindingType::Filtering),
                uniform_entry(6, false, 0),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("temporal"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = module(gpu, &shaders::TEMPORAL);
        let names = ("vs_whole", "fs_temporal");
        let pipeline = whole(
            device,
            &pipeline_layout,
            &module,
            names,
            &[Some(COLOUR.into())],
            &[],
            false,
        );
        Self {
            layout,
            pipeline,
            finish: Finish::new(gpu, sharpness),
            sampler: smooth(device),
            history: None,
            size: (0, 0),
            last: None,
        }
    }
}

impl Upscaler for TemporalAa {
    fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32 {
        // each pixel of the output is to be hit about eight times
        let ratio = shown.0 as f32 / drawn.0.max(1) as f32;
        ((8.0 * ratio * ratio).ceil() as u32).clamp(8, 64)
    }

    fn always(&self) -> bool {
        true
    }

    fn set_sharpness(&mut self, gpu: &Gpu, sharpness: f32) {
        self.finish.set(gpu, sharpness);
    }

    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    ) {
        let device = &gpu.device;
        if self.size != inputs.shown || self.history.is_none() {
            self.size = inputs.shown;
            self.last = None;
            self.history = Some([0, 1].map(|_| picture(device, "history", inputs.shown, COLOUR, 1)));
        }
        let Some(history) = &self.history else { return };
        if inputs.reset {
            self.last = None;
        }
        let from = self.last.unwrap_or(0);
        let to = 1 - from;
        let sizes = [inputs.drawn.0, inputs.drawn.1, inputs.shown.0, inputs.shown.1].map(|side| side as f32);
        let known = if self.last.is_some() { 1.0 } else { 0.0 };
        let way = WayBack {
            back: inputs.back,
            sizes,
            more: [inputs.jitter.x, inputs.jitter.y, known, inputs.near],
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("temporal"),
            contents: bytemuck::bytes_of(&way),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("temporal"),
            layout: &self.layout,
            entries: &[
                view(0, inputs.colour),
                view(1, inputs.motion),
                view(2, inputs.reactive),
                view(3, inputs.depth),
                view(4, &history[from]),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        fill(
            encoder,
            &self.pipeline,
            &group,
            &history[to],
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        );
        self.finish
            .draw(gpu, encoder, &history[to], inputs.exposure, output);
        self.last = Some(to);
    }
}
