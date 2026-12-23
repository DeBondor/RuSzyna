// SPDX-License-Identifier: MPL-2.0
//! The last step of every upscaler: its history, sharpened or as it is, becomes the picture.

use wgpu::BindingResource as R;
use wgpu::util::DeviceExt;

use super::compute::{Bound, group, layout};
use crate::gpu::Gpu;
use crate::pipelines::{module, whole};
use crate::shaders::{Base, Program, wgsl};
use crate::targets::COLOUR;
use crate::upscale::{Filter, fill};

pub(super) const SHARPEN: Program = Program::new("sharpen", Base::None, &[wgsl!("upscaling/sharpen")]);

/// The program which sharpens and how strongly.
#[derive(Debug)]
struct Sharpen {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    strength: wgpu::Buffer,
}

/// Copies or sharpens.
#[derive(Debug)]
pub(crate) struct Finish {
    copy: Filter,
    sharpen: Option<Sharpen>,
    sharpness: f32,
}

impl Finish {
    /// `sharpness`: 0 is none, 1 the most.
    pub fn new(gpu: &Gpu, sharpness: f32) -> Self {
        let mut made = Self {
            copy: Filter::new(gpu),
            sharpen: None,
            sharpness: 0.0,
        };
        made.set(gpu, sharpness);
        made
    }

    /// Another sharpness from the next frame on.
    pub fn set(&mut self, gpu: &Gpu, sharpness: f32) {
        if sharpness == self.sharpness {
            return;
        }
        self.sharpness = sharpness;
        self.sharpen = (sharpness > 0.0).then(|| Sharpen::new(gpu, sharpness));
    }

    /// Makes the picture out of the history.
    pub fn draw(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        exposure: &wgpu::TextureView,
        output: &wgpu::TextureView,
    ) {
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        match &self.sharpen {
            Some(sharpen) => {
                let bound = [
                    R::TextureView(source),
                    R::TextureView(exposure),
                    sharpen.strength.as_entire_binding(),
                ];
                let group = group(gpu, "sharpen", &sharpen.layout, &bound);
                fill(encoder, &sharpen.pipeline, &group, output, black);
            }
            None => {
                let group = self.copy.group(gpu, source);
                fill(encoder, &self.copy.copy, &group, output, black);
            }
        }
    }
}

impl Sharpen {
    fn new(gpu: &Gpu, sharpness: f32) -> Self {
        let bound = [Bound::Exact, Bound::Exact, Bound::Uniform];
        let layout = layout(gpu, "sharpen", wgpu::ShaderStages::FRAGMENT, &bound);
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sharpen"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = whole(
            &gpu.device,
            &pipeline_layout,
            &module(gpu, &SHARPEN),
            ("vs_whole", "fs_sharpen"),
            &[Some(COLOUR.into())],
            &[],
            false,
        );
        // the original counts in halvings of the strongest, two of them for a sharpness of nothing
        let strength = [(2.0 * sharpness - 2.0).exp2(), 0.0, 0.0, 0.0];
        Self {
            layout,
            pipeline,
            strength: gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("sharpen"),
                contents: bytemuck::cast_slice(&strength),
                usage: wgpu::BufferUsages::UNIFORM,
            }),
        }
    }
}
