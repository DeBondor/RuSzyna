// SPDX-License-Identifier: MPL-2.0
//! The beams of headlights drawn over the picture, for when there is no fog in depth, which has them in it.

use crate::effects::Work;
use crate::gpu::Gpu;
use crate::layouts::{Layouts, OWN, picture_entry};
use crate::lights::LampData;
use crate::pipelines::{ADDED, module, whole};
use crate::settings::Settings;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::kept_attachment;
use crate::uniforms::FrameData;

pub(super) const BEAM: Program = Program::new("beam", Base::Lit, &[wgsl!("sky_volume/beam")]);

/// How many beams are seen: those of the first lamps of the list. The shaders read the number in `frame.clouds.w`.
pub(crate) fn beams(settings: &Settings, data: &FrameData, lamps: &[LampData]) -> usize {
    let hazy = data.fog.x + data.fog.z > 0.0008 || data.weather.x + data.weather.y > 0.05;
    if !settings.beams || !hazy {
        return 0;
    }
    lamps.iter().take_while(|lamp| lamp.has_beam()).count().min(8)
}

/// Draws the beams of headlights.
#[derive(Debug)]
pub(super) struct Beams {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl Beams {
    pub fn new(gpu: &Gpu, layouts: &Layouts) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("depth"),
                entries: &[picture_entry(0, wgpu::TextureSampleType::Depth)],
            });
        let pipeline = whole(
            &gpu.device,
            &layouts.scene(gpu, "beam", Some(&layout), false),
            &module(gpu, &BEAM),
            ("vs_beam", "fs_beam"),
            &[Some(ADDED)],
            &[],
            false,
        );
        Self { layout, pipeline }
    }

    pub fn draw(&self, work: &mut Work<'_, '_>, picture: &wgpu::TextureView) {
        let scene = work.scene;
        let depth = scene.gpu().device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("depth"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&work.layers.depth),
            }],
        });
        let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("beams"),
            color_attachments: &[kept_attachment(picture)],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        scene.bind(&mut pass);
        pass.set_bind_group(OWN, &depth, &[]);
        pass.draw(0..3, 0..1);
    }
}
