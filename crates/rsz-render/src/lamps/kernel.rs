// SPDX-License-Identifier: MPL-2.0
//! Programs which draw nothing but work numbers out, with what is bound for them in one line each.

use crate::gpu::Gpu;
use crate::pipelines::module;
use crate::shaders::Program;

/// The files of a program with one more at their end. `N` is one more than there are.
pub(crate) const fn with_file<const N: usize>(
    files: &[&'static str],
    last: &'static str,
) -> [&'static str; N] {
    let mut all = [last; N];
    let mut index = 0;
    while index < files.len() {
        all[index] = files[index];
        index += 1;
    }
    all
}

/// What a kernel gets at a binding.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Bind {
    /// A uniform buffer.
    Uniform,
    /// A buffer it only reads.
    Read,
    /// A buffer it changes.
    Change,
    /// Pictures of the given shape, read texel by texel.
    Picture(wgpu::TextureViewDimension),
    /// Pictures of whole numbers.
    Numbers(wgpu::TextureViewDimension),
    /// A depth, or several of them.
    Depth(wgpu::TextureViewDimension),
    /// Pictures it writes.
    Write(wgpu::TextureFormat, wgpu::TextureViewDimension),
}

impl Bind {
    fn entry(self, binding: u32) -> wgpu::BindGroupLayoutEntry {
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let storage = |read_only| buffer(wgpu::BufferBindingType::Storage { read_only });
        let texture = |sample_type, view_dimension| wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: match self {
                Bind::Uniform => buffer(wgpu::BufferBindingType::Uniform),
                Bind::Read => storage(true),
                Bind::Change => storage(false),
                Bind::Picture(shape) => texture(wgpu::TextureSampleType::Float { filterable: true }, shape),
                Bind::Numbers(shape) => texture(wgpu::TextureSampleType::Uint, shape),
                Bind::Depth(shape) => texture(wgpu::TextureSampleType::Depth, shape),
                Bind::Write(format, view_dimension) => wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format,
                    view_dimension,
                },
            },
            count: None,
        }
    }
}

/// Kernels of one program which share what is bound: group 0, from binding 0 on.
#[derive(Debug)]
pub(crate) struct Kernels<const N: usize> {
    label: &'static str,
    layout: wgpu::BindGroupLayout,
    pipelines: [wgpu::ComputePipeline; N],
}

impl<const N: usize> Kernels<N> {
    /// Those of the given entry points.
    pub fn new(gpu: &Gpu, program: &Program, binds: &[Bind], entries: [&str; N]) -> Self {
        let device = &gpu.device;
        let entries_of: Vec<_> = binds
            .iter()
            .zip(0..)
            .map(|(bind, binding)| bind.entry(binding))
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(program.name),
            entries: &entries_of,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(program.name),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = module(gpu, program);
        Self {
            label: program.name,
            pipelines: entries.map(|entry| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    cache: None,
                })
            }),
            layout,
        }
    }

    /// What is bound, in the order of the bindings.
    pub fn group(&self, gpu: &Gpu, resources: &[wgpu::BindingResource<'_>]) -> wgpu::BindGroup {
        let entries: Vec<_> = resources
            .iter()
            .zip(0..)
            .map(|(resource, binding)| wgpu::BindGroupEntry {
                binding,
                resource: resource.clone(),
            })
            .collect();
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.label),
            layout: &self.layout,
            entries: &entries,
        })
    }

    /// Runs one of them.
    pub fn run(
        &self,
        pass: &mut wgpu::ComputePass<'_>,
        which: usize,
        group: &wgpu::BindGroup,
        groups: [u32; 3],
    ) {
        if groups.contains(&0) {
            return;
        }
        pass.set_pipeline(&self.pipelines[which]);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
    }
}

/// Begins a pass of kernels.
pub(crate) fn computing<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &'static str,
) -> wgpu::ComputePass<'e> {
    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some(label),
        timestamp_writes: None,
    })
}

/// A buffer of so many bytes for kernels. It is full of zeros.
pub(crate) fn storage(gpu: &Gpu, label: &str, bytes: u64) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(16),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// A uniform buffer for kernels which holds a `T`.
pub(crate) fn uniform<T: bytemuck::Pod>(gpu: &Gpu, label: &str) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size_of::<T>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A picture for a kernel.
pub(crate) fn view(view: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(view)
}
