// SPDX-License-Identifier: MPL-2.0
//! The programs which work the clouds and the fog out, and what they are bound to.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, FRAME, Layouts, OWN, SMOOTH, uniform_entry};
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::COLOUR;

use super::data::Task;
use super::noise::Noise;

/// The files of a program: the common ones of the scene, those which stand in for the effects, for a picture which is just being
/// made can't be read, and its own.
macro_rules! program {
    ($name:literal, $($file:literal),*) => {
        Program::new(
            $name,
            Base::None,
            &[
                wgsl!("switches"),
                wgsl!("common"),
                wgsl!("agx"),
                wgsl!("sky_volume/clouds"),
                wgsl!("nothing/air"),
                wgsl!("light"),
                wgsl!("drawn"),
                wgsl!("ground/plain"),
                wgsl!("nothing/lit"),
                wgsl!("sky_volume/medium"),
                $(wgsl!($file)),*
            ],
        )
    };
}

pub(super) const MARCH: Program = program!("clouds", "sky_volume/march");
pub(super) const BLEND: Program = program!("clouds over the frames", "sky_volume/blend");
pub(super) const SHADE: Program = program!("shade of the clouds", "sky_volume/shade");
pub(super) const INJECT: Program = program!("fog", "sky_volume/patches", "sky_volume/inject");
pub(super) const INTEGRATE: Program = program!("fog summed up", "sky_volume/patches", "sky_volume/integrate");

/// What is bound to a program.
#[derive(Clone, Copy, Debug)]
pub(super) enum Use {
    Flat,
    /// Of a format which can't be filtered, or which is not.
    Exact,
    Solid,
    WriteFlat(wgpu::TextureFormat),
    WriteSolid(wgpu::TextureFormat),
}

impl Use {
    pub fn entry(self, binding: u32) -> wgpu::BindGroupLayoutEntry {
        use wgpu::TextureViewDimension as D;
        let read = |sample_type, view_dimension| wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        let write = |format, view_dimension| wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension,
        };
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: match self {
                Use::Flat => read(SMOOTH, D::D2),
                Use::Exact => read(EXACT, D::D2),
                Use::Solid => read(SMOOTH, D::D3),
                Use::WriteFlat(format) => write(format, D::D2),
                Use::WriteSolid(format) => write(format, D::D3),
            },
            count: None,
        }
    }
}

/// A program with the layout of its group.
#[derive(Debug)]
pub(super) struct Kernel {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl Kernel {
    /// `frame`: the layout of the group [`FRAME`], if the program reads it.
    pub fn new(
        gpu: &Gpu,
        frame: Option<&wgpu::BindGroupLayout>,
        module: &wgpu::ShaderModule,
        entry: &str,
        entries: &[wgpu::BindGroupLayoutEntry],
    ) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(entry),
            entries,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[frame, None, None, Some(&layout)],
                immediate_size: 0,
            })),
            module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        Self { layout, pipeline }
    }

    /// Works in so many groups on `entries`.
    pub fn run(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::ComputePass<'_>,
        frame: Option<&wgpu::BindGroup>,
        entries: &[wgpu::BindGroupEntry<'_>],
        [x, y, z]: [u32; 3],
    ) {
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries,
        });
        pass.set_pipeline(&self.pipeline);
        if let Some(frame) = frame {
            pass.set_bind_group(FRAME, frame, &[]);
        }
        pass.set_bind_group(OWN, &group, &[]);
        pass.dispatch_workgroups(x, y, z);
    }
}

pub(super) fn texture(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// A buffer for a task.
pub(super) fn task_buffer(gpu: &Gpu) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("task of the sky volume"),
        size: size_of::<Task>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A program which works on a [`Task`] with the noises.
#[derive(Debug)]
pub(super) struct Tasked {
    kernel: Kernel,
    task: wgpu::Buffer,
}

impl Tasked {
    /// `own`: what is bound from binding 8 on.
    pub fn new(gpu: &Gpu, layouts: &Layouts, program: &Program, entry: &str, own: &[Use]) -> Self {
        let sampler = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let mut entries = vec![
            wgpu::BindGroupLayoutEntry {
                visibility: wgpu::ShaderStages::COMPUTE,
                ..uniform_entry(0, false, size_of::<Task>())
            },
            Use::Solid.entry(1),
            Use::Solid.entry(2),
            Use::Flat.entry(3),
            sampler(4),
            sampler(5),
            Use::Exact.entry(6),
        ];
        entries.extend(own.iter().zip(8..).map(|(it, binding)| it.entry(binding)));
        Self {
            kernel: Kernel::new(
                gpu,
                Some(&layouts.frame),
                &module(gpu, program),
                entry,
                &entries,
            ),
            task: task_buffer(gpu),
        }
    }

    /// Does `task`, once in a frame. `pyramid`: of the depth, if the task looks at it.
    pub fn run(
        &self,
        to: &mut Doing<'_, '_>,
        task: &Task,
        pyramid: Option<&wgpu::TextureView>,
        own: &[&wgpu::TextureView],
        groups: [u32; 3],
    ) {
        let (gpu, noise) = (to.gpu, to.noise);
        gpu.queue.write_buffer(&self.task, 0, bytemuck::bytes_of(task));
        let sampler = |binding, sampler| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Sampler(sampler),
        };
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self.task.as_entire_binding(),
            },
            texture(1, &noise.shape),
            texture(2, &noise.detail),
            texture(3, &noise.cover),
            sampler(4, &noise.tiled),
            sampler(5, &noise.clamped),
            texture(6, pyramid.unwrap_or(&noise.cover)),
        ];
        entries.extend(own.iter().zip(8..).map(|(view, binding)| texture(binding, view)));
        self.kernel.run(gpu, to.pass, Some(to.frame), &entries, groups);
    }
}

/// What a task is done with.
pub(super) struct Doing<'d, 'p> {
    pub gpu: &'d Gpu,
    pub noise: &'d Noise,
    pub frame: &'d wgpu::BindGroup,
    pub pass: &'d mut wgpu::ComputePass<'p>,
}

/// A texture which is written by one program and read by another.
pub(super) fn written(
    gpu: &Gpu,
    label: &str,
    [width, height, depth]: [u32; 3],
    dimension: wgpu::TextureDimension,
    format: wgpu::TextureFormat,
    levels: u32,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
        mip_level_count: levels,
        dimension,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        ..crate::targets::TEXTURE
    })
}

/// The same with one level, for light.
pub(super) fn light(gpu: &Gpu, label: &str, size: [u32; 3], solid: bool) -> wgpu::TextureView {
    let dimension = if solid {
        wgpu::TextureDimension::D3
    } else {
        wgpu::TextureDimension::D2
    };
    written(gpu, label, size, dimension, COLOUR, 1).create_view(&wgpu::TextureViewDescriptor::default())
}
