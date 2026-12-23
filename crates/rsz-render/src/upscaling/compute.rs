// SPDX-License-Identifier: MPL-2.0
//! Programs which work on whole pictures, with little to write for each: a list says what is bound, in the order of the numbers.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, SMOOTH};
use crate::pipelines::module;
use crate::shaders::Program;

/// What a program has at a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    /// The numbers of the frame.
    Uniform,
    /// A picture read texel by texel.
    Exact,
    /// A picture read between its texels.
    Smooth,
    /// A depth.
    Depth,
    /// Reads between the texels.
    Sampler,
    /// Numbers, to write or only to read.
    Numbers { writes: bool },
    /// A picture to write.
    Written(wgpu::TextureFormat),
}

impl Bound {
    fn kind(self) -> wgpu::BindingType {
        let picture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        match self {
            Self::Uniform => buffer(wgpu::BufferBindingType::Uniform),
            Self::Exact => picture(EXACT),
            Self::Smooth => picture(SMOOTH),
            Self::Depth => picture(wgpu::TextureSampleType::Depth),
            Self::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            Self::Numbers { writes } => buffer(wgpu::BufferBindingType::Storage { read_only: !writes }),
            Self::Written(format) => wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
        }
    }
}

/// A group of bindings for some stages, numbered from 0.
pub(crate) fn layout(
    gpu: &Gpu,
    label: &str,
    visibility: wgpu::ShaderStages,
    bound: &[Bound],
) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = (0..)
        .zip(bound)
        .map(|(binding, bound)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: bound.kind(),
            count: None,
        })
        .collect();
    gpu.device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &entries,
        })
}

/// What is bound, numbered from 0.
pub(crate) fn group(
    gpu: &Gpu,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource<'_>],
) -> wgpu::BindGroup {
    let entries: Vec<_> = (0..)
        .zip(resources)
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding,
            resource: resource.clone(),
        })
        .collect();
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}

/// A program which is run for squares of 8 x 8 texels.
#[derive(Debug)]
pub(crate) struct Squares {
    name: &'static str,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl Squares {
    /// `entry` is the function to run.
    pub fn new(gpu: &Gpu, program: &Program, entry: &str, bound: &[Bound]) -> Self {
        let layout = layout(gpu, program.name, wgpu::ShaderStages::COMPUTE, bound);
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(program.name),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(program.name),
                layout: Some(&pipeline_layout),
                module: &module(gpu, program),
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            });
        Self {
            name: program.name,
            layout,
            pipeline,
        }
    }

    /// Runs it over so many texels.
    pub fn run(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::ComputePass<'_>,
        (width, height): (u32, u32),
        resources: &[wgpu::BindingResource<'_>],
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group(gpu, self.name, &self.layout, resources), &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
}
