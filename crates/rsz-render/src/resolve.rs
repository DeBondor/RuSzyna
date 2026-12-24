// SPDX-License-Identifier: MPL-2.0
//! From several samples a pixel to one, for all pictures of the scene.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, picture_entry};
use crate::pipelines::{Surfaces, module, whole};
use crate::shaders;
use crate::targets::{ALBEDO, COLOUR, Layers, MOTION, NORMAL, REACTIVE, colour_attachment, depth_attachment};

#[derive(Debug)]
pub(crate) struct Resolve {
    /// The colour, the movement, the reactive mask and the depth.
    plain: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    /// The same with the normals, and with the albedo if it is drawn.
    surfaces: Option<(wgpu::BindGroupLayout, wgpu::RenderPipeline)>,
    depth: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    colour: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
}

impl Resolve {
    pub fn new(gpu: &Gpu, surfaces: Surfaces) -> Self {
        let device = &gpu.device;
        let many = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: true,
            },
            ..picture_entry(binding, sample_type)
        };
        let deep = wgpu::TextureSampleType::Depth;
        let module = module(gpu, &shaders::RESOLVE);
        let make = |entries: &[_], fragment, targets: &[Option<wgpu::ColorTargetState>], deep| {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("resolve"),
                entries,
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("resolve"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let entries = ("vs_whole", fragment);
            let pipeline = whole(device, &pipeline_layout, &module, entries, targets, &[], deep);
            (layout, pipeline)
        };
        let entries = [
            many(0, EXACT),
            many(1, EXACT),
            many(2, EXACT),
            many(3, deep),
            many(4, EXACT),
            many(5, EXACT),
        ];
        let targets = [COLOUR, MOTION, REACTIVE, NORMAL, ALBEDO].map(|format| Some(format.into()));
        Self {
            plain: make(&entries[..4], "fs_resolve", &targets[..3], true),
            colour: make(&entries[..1], "fs_resolve_colour", &targets[..1], false),
            surfaces: match surfaces {
                Surfaces::None => None,
                Surfaces::Normals => Some(make(&entries[..5], "fs_resolve_normals", &targets[..4], true)),
                Surfaces::All => Some(make(&entries, "fs_resolve_surface", &targets, true)),
            },
            depth: make(&[many(6, deep)], "fs_resolve_depth", &[], true),
        }
    }

    /// All pictures. `surfaces`: the normals and the albedo with them, if they are drawn.
    pub fn all(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &Layers,
        to: &Layers,
        surfaces: bool,
    ) {
        let mut views = vec![&from.colour, &from.motion, &from.reactive, &from.depth];
        let mut targets = vec![
            colour_attachment(&to.colour),
            colour_attachment(&to.motion),
            colour_attachment(&to.reactive),
        ];
        let mut with = &self.plain;
        if let Some(also) = self.surfaces.as_ref().filter(|_| surfaces) {
            with = also;
            views.extend(from.normal.iter().chain(&from.albedo));
            targets.extend(to.normal.iter().chain(&to.albedo).map(colour_attachment));
        }
        draw(gpu, encoder, with, &views, 0, &targets, Some(&to.depth));
    }

    /// The colour alone.
    pub fn colour(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
    ) {
        draw(
            gpu,
            encoder,
            &self.colour,
            &[from],
            0,
            &[colour_attachment(to)],
            None,
        );
    }

    /// The depth alone.
    pub fn depth(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
    ) {
        draw(gpu, encoder, &self.depth, &[from], 6, &[], Some(to));
    }
}

fn draw(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    (layout, pipeline): &(wgpu::BindGroupLayout, wgpu::RenderPipeline),
    views: &[&wgpu::TextureView],
    first: u32,
    targets: &[Option<wgpu::RenderPassColorAttachment<'_>>],
    depth: Option<&wgpu::TextureView>,
) {
    let entries: Vec<_> = views
        .iter()
        .zip(first..)
        .map(|(view, binding)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        })
        .collect();
    let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("resolve"),
        layout,
        entries: &entries,
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("resolve"),
        color_attachments: targets,
        depth_stencil_attachment: depth.map(|depth| depth_attachment(depth, 0.0)),
        ..wgpu::RenderPassDescriptor::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}
