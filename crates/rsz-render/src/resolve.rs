// SPDX-License-Identifier: MPL-2.0
//! From several samples a pixel to one, for all pictures of the scene.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, picture_entry};
use crate::pipelines::{Surfaces, module, whole};
use crate::shaders;
use crate::targets::{
    ALBEDO, COLOUR, Layers, MOTION, NORMAL, REACTIVE, colour_attachment, kept_attachment, kept_depth,
};

#[derive(Debug)]
pub(crate) struct Resolve {
    /// The colour, the movement and the depth.
    plain: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    /// The same with the reactive mask, the normals, and the albedo if it is drawn.
    surfaces: Option<(wgpu::BindGroupLayout, wgpu::RenderPipeline)>,
    depth: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    /// The colour alone.
    colour: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    /// The mean of the colour, for a part of the picture.
    mean: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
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
        let build = |entries: &[_], fragment, targets: &[Option<wgpu::ColorTargetState>], deep: bool| {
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
        let make = |entries: &[_], fragment, targets: &[_]| build(entries, fragment, targets, true);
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
            plain: make(
                &[many(0, EXACT), many(1, EXACT), many(3, deep)],
                "fs_resolve",
                &targets[..2],
            ),
            colour: build(&entries[..1], "fs_resolve_colour", &targets[..1], false),
            mean: build(&entries[..1], "fs_resolve_mean", &targets[..1], false),
            surfaces: match surfaces {
                Surfaces::None => None,
                Surfaces::Normals => Some(make(&entries[..5], "fs_resolve_normals", &targets[..4])),
                Surfaces::All => Some(make(&entries, "fs_resolve_surface", &targets)),
            },
            depth: make(&[many(6, deep)], "fs_resolve_depth", &[]),
        }
    }

    /// All pictures. `surfaces`: the reactive mask, the normals and the albedo with them, if they are drawn.
    pub fn all(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &Layers,
        to: &Layers,
        surfaces: bool,
    ) {
        let mut views = vec![(0, &from.colour), (1, &from.motion), (3, &from.depth)];
        let mut targets = vec![colour_attachment(&to.colour), colour_attachment(&to.motion)];
        let mut with = &self.plain;
        if let Some(also) = self.surfaces.as_ref().filter(|_| surfaces) {
            with = also;
            views.extend((2..).zip(&from.reactive));
            views.extend((4..).zip(from.normal.iter().chain(&from.albedo)));
            let more = to.reactive.iter().chain(&to.normal).chain(&to.albedo);
            targets.extend(more.map(colour_attachment));
        }
        draw(gpu, encoder, with, &views, &targets, Some(&to.depth), None);
    }

    /// The colour alone.
    pub fn colour(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, from: &Layers, to: &Layers) {
        let targets = [kept_attachment(&to.colour)];
        draw(
            gpu,
            encoder,
            &self.colour,
            &[(0, &from.colour)],
            &targets,
            None,
            None,
        );
    }

    /// The colour of a part of the picture: its left upper corner and its size. The mean is the one the card makes itself for what is seen
    /// in drops and reflections, and the rest of `to` stays.
    pub fn part(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        part: [u32; 4],
    ) {
        let targets = [kept_attachment(to)];
        draw(gpu, encoder, &self.mean, &[(0, from)], &targets, None, Some(part));
    }

    /// The depth alone.
    pub fn depth(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
    ) {
        draw(gpu, encoder, &self.depth, &[(6, from)], &[], Some(to), None);
    }
}

fn draw(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    (layout, pipeline): &(wgpu::BindGroupLayout, wgpu::RenderPipeline),
    views: &[(u32, &wgpu::TextureView)],
    targets: &[Option<wgpu::RenderPassColorAttachment<'_>>],
    depth: Option<&wgpu::TextureView>,
    part: Option<[u32; 4]>,
) {
    let entries: Vec<_> = views
        .iter()
        .map(|&(binding, view)| wgpu::BindGroupEntry {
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
        // the programs write every pixel of it, whatever was there
        depth_stencil_attachment: depth.map(kept_depth),
        ..wgpu::RenderPassDescriptor::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    if let Some([x, y, width, height]) = part {
        pass.set_scissor_rect(x, y, width, height);
    }
    pass.draw(0..3, 0..1);
}
