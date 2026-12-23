// SPDX-License-Identifier: MPL-2.0
//! Clouds, fog and shafts of light in depth.
//!
//! There are the beams of headlights in fog and rain, added to the picture before the upscaler. Clouds and fog in depth are not
//! there yet: the scene asks `shaders/sky_volume/volume.wgsl` for them once [`Switches`](crate::effects::Switches) `AIR`, `CLOUDS` or
//! `CLOUD_SHADE` is on.

use std::marker::PhantomData;

use crate::effects::{Effect, Look, Setup, Steps, Work};
use crate::gpu::Gpu;
use crate::layouts::{Layouts, picture_entry};
use crate::lights::LampData;
use crate::pipelines::{ADDED, module, whole};
use crate::settings::{Quality, Settings};
use crate::shaders::{Base, Program, wgsl};
use crate::targets::kept_attachment;
use crate::uniforms::FrameData;

/// The clouds, the fog and the shafts of light in depth.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyVolumeSettings {}

impl SkyVolumeSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for SkyVolumeSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about them in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkyVolumeInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

const BEAM: Program = Program::new("beam", Base::Lit, &[wgsl!("sky_volume/beam")]);

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct SkyVolume {
    beams: Option<Beams>,
}

/// How many beams are seen: those of the first lamps of the list. The shaders read the number in `frame.clouds.w`.
pub(crate) fn beams(settings: &Settings, data: &FrameData, lamps: &[LampData]) -> usize {
    let hazy = data.fog.x + data.fog.z > 0.0008 || data.weather.x + data.weather.y > 0.05;
    if !settings.beams || !hazy {
        return 0;
    }
    lamps.iter().take_while(|lamp| lamp.has_beam()).count().min(8)
}

impl Effect for SkyVolume {
    fn name(&self) -> &'static str {
        "sky volume"
    }

    fn set(&mut self, setup: &Setup<'_>) {
        if !setup.settings.beams {
            self.beams = None;
        } else if self.beams.is_none() {
            self.beams = Some(Beams::new(setup.gpu, setup.layouts));
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        look.settings.beams
    }

    fn before_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        if let Some(beams) = self.beams.as_ref().filter(|_| work.scene.data.clouds.w > 0.0) {
            beams.draw(work, picture.now());
        }
    }
}

/// Draws the beams of headlights.
#[derive(Debug)]
struct Beams {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl Beams {
    fn new(gpu: &Gpu, layouts: &Layouts) -> Self {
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

    fn draw(&self, work: &mut Work<'_, '_>, picture: &wgpu::TextureView) {
        let scene = work.scene;
        let depth = scene
            .gpu()
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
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
        pass.set_bind_group(1, &depth, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[BEAM];
