// SPDX-License-Identifier: MPL-2.0
//! What is worked out from the picture itself: the light corners keep out, the scene mirrored in its surfaces, the blur of movement,
//! what a lens does to colours, and which things are hidden behind others.
//!
//! The surfaces ask `shaders/picture/surface.wgsl` when [`Switches::OCCLUSION`](crate::effects::Switches) or `REFLECTIONS` is on;
//! the lists of what is drawn ask [`Occluders`].

mod lens;
mod occluders;
mod occlusion;
mod surfaces;

use glam::{DMat4, Vec3};

use crate::effects::{Effect, Look, Needs, Setup, Slots, Steps, Switches, Work};
use crate::gpu::Gpu;
use crate::layouts::{picture_entry, sampler_entry, uniform_entry};
use crate::lights::LampData;
use crate::pipelines::{module, whole};
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use crate::shadows::ShadowMap;

use lens::Lens;
use occlusion::Occlusion;
use surfaces::Surroundings;

pub(crate) use occluders::{OLDEST, Occluders};

/// How much is worked out from the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureSettings {
    /// Corners, creases and the ground under things get less of the light from all sides. Directions which are searched around each
    /// pixel for what keeps it out, up to 8; 0: off. With it, or with reflections, the depth of the scene is drawn before the scene.
    pub occlusion_directions: u32,
    /// Steps to each side in a direction, 1 to 16.
    pub occlusion_steps: u32,
    /// What is farther away than this keeps nothing out, metres.
    pub occlusion_radius: f32,
    /// 1: as much as was worked out, more: darker, 0: nothing.
    pub occlusion_strength: f32,
    /// The share of it which is seen in cabs and on simple interiors, where walls are near on all sides, 0 to 1.
    pub occlusion_inside: f32,
    /// Wet ground, water, paint and glass mirror the scene and not the sky alone. The most steps a ray takes through the
    /// picture, up to 256; 0: off.
    pub reflection_steps: u32,
    /// The longest way of a ray, metres.
    pub reflection_range: f32,
    /// Rougher surfaces mirror the sky alone, 0 to 1.
    pub reflection_roughness: f32,
    /// What moves is smeared: the time the shutter is open in a frame, seconds, up to 0.1; 0: off.
    pub motion_blur: f32,
    /// Samples along the longest smear, 2 to 64.
    pub motion_blur_samples: u32,
    /// Coloured fringes as a cheap lens makes them: how far the colours part in the corners, as a share of the way from the
    /// middle, up to 0.1; 0: off. Lenses are at 0.002 to 0.015.
    pub fringes: f32,
    /// The light which is taken for white.
    pub white: WhiteBalance,
    /// What stands still and hides other things keeps them from being drawn. It saves work in towns, cuttings and halls.
    pub hide_covered: bool,
}

/// The light which is taken for white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhiteBalance {
    /// The colour of its daylight in kelvins, 4000 to 25 000: 6500 changes nothing, more makes the picture warmer.
    pub temperature: f32,
    /// Off the daylight, -1 to 1: less is greener, more redder.
    pub tint: f32,
}

impl WhiteBalance {
    /// The picture is left as it is.
    pub const NEUTRAL: Self = Self {
        temperature: 6500.0,
        tint: 0.0,
    };
    /// A little warmer, as MaSzyna has it.
    pub const WARM: Self = Self {
        temperature: 7500.0,
        tint: 0.0,
    };
}

impl PictureSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let by_level = |values: [u32; 4]| values[quality as usize];
        Self {
            occlusion_directions: by_level([0, 0, 3, 4]),
            occlusion_steps: by_level([2, 3, 4, 6]),
            occlusion_radius: 1.5,
            occlusion_strength: 1.0,
            occlusion_inside: 0.5,
            reflection_steps: by_level([0, 0, 48, 160]),
            reflection_range: 1000.0,
            reflection_roughness: 0.6,
            motion_blur: 0.0,
            motion_blur_samples: by_level([8, 12, 24, 32]),
            fringes: 0.0,
            white: WhiteBalance::NEUTRAL,
            hide_covered: true,
        }
    }

    /// All of it off, whatever the level.
    pub fn nothing() -> Self {
        Self {
            occlusion_directions: 0,
            reflection_steps: 0,
            motion_blur: 0.0,
            fringes: 0.0,
            white: WhiteBalance::NEUTRAL,
            hide_covered: false,
            ..Self::of(Quality::default())
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        let number = |value: f32, otherwise: f32, least: f32, most: f32| {
            if value.is_finite() { value } else { otherwise }.clamp(least, most)
        };
        Self {
            occlusion_directions: self.occlusion_directions.min(8),
            occlusion_steps: self.occlusion_steps.clamp(1, 16),
            occlusion_radius: number(self.occlusion_radius, 1.5, 0.1, 10.0),
            occlusion_strength: number(self.occlusion_strength, 1.0, 0.0, 4.0),
            occlusion_inside: number(self.occlusion_inside, 0.5, 0.0, 1.0),
            reflection_steps: self.reflection_steps.min(256),
            reflection_range: number(self.reflection_range, 1000.0, 10.0, 2000.0),
            reflection_roughness: number(self.reflection_roughness, 0.6, 0.05, 1.0),
            motion_blur: number(self.motion_blur, 0.0, 0.0, 0.1),
            motion_blur_samples: self.motion_blur_samples.clamp(2, 64),
            fringes: number(self.fringes, 0.0, 0.0, 0.1),
            white: WhiteBalance {
                temperature: number(self.white.temperature, 6500.0, 4000.0, 25_000.0),
                tint: number(self.white.tint, 0.0, -1.0, 1.0),
            },
            hide_covered: self.hide_covered,
        }
    }

    fn occlusion(&self) -> bool {
        self.occlusion_directions > 0 && self.occlusion_strength > 0.0
    }

    fn reflections(&self) -> bool {
        self.reflection_steps > 0
    }

    fn lens(&self) -> bool {
        self.fringes > 0.0 || self.white != WhiteBalance::NEUTRAL
    }
}

impl Default for PictureSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct PictureInput<'a> {
    /// Vehicles which move, above all those which move with the camera: the picture which is mirrored is that of the last frame, and
    /// they were elsewhere then. Without it their reflections are a frame behind. The nearest eight count.
    pub carried: &'a [Carried],
}

/// A box around a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    /// The same number from frame to frame.
    pub id: u64,
    /// From the frame of the vehicle to the world.
    pub transform: DMat4,
    /// The middle of the box in the frame of the vehicle.
    pub centre: Vec3,
    /// From the middle to its sides, metres.
    pub half: Vec3,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Picture {
    settings: PictureSettings,
    /// The surfaces can take pictures from us.
    surfaces: bool,
    occluders: Occluders,
    occlusion: Option<Occlusion>,
    surroundings: Option<Surroundings>,
    lens: Lens,
}

impl Picture {
    /// What was found to hide other things.
    pub fn occluders(&self) -> &Occluders {
        &self.occluders
    }

    /// The rows of what takes the white balance of the picture back.
    pub fn colours_back(&self) -> [glam::Vec4; 3] {
        lens::colours_back(self.settings.white)
    }
}

impl Effect for Picture {
    fn name(&self) -> &'static str {
        "picture"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        let of = &settings.picture;
        // a card which can't give the surfaces our pictures need not make them
        let (occlusion, reflections) = (
            of.occlusion() && gpu.takes_effects(),
            of.reflections() && gpu.takes_effects(),
        );
        let mut switches = Switches::NONE;
        if occlusion {
            switches = switches | Switches::OCCLUSION;
        }
        if reflections {
            switches = switches | Switches::REFLECTIONS;
        }
        Needs {
            early_depth: occlusion || reflections,
            depth: occlusion || reflections,
            pyramid: reflections,
            copy: reflections && settings.sharp_copies,
            copy_levels: reflections,
            all_moves: of.motion_blur > 0.0,
            switches,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        self.settings = setup.settings.picture.clone();
        self.surfaces = setup.gpu.takes_effects();
        let (occlusion, reflections) = (self.settings.occlusion(), self.settings.reflections());
        if !(self.surfaces && occlusion) {
            self.occlusion = None;
        } else if self.occlusion.is_none() {
            self.occlusion = Some(Occlusion::new(setup.gpu));
        }
        if !(self.surfaces && (occlusion || reflections)) {
            self.surroundings = None;
        } else if self.surroundings.is_none() {
            self.surroundings = Some(Surroundings::new(setup.gpu));
        }
        self.occluders.set(setup.gpu, self.settings.hide_covered);
        self.lens.set(setup.gpu, &self.settings);
    }

    fn on(&self, _: &Look<'_>) -> bool {
        self.surroundings.is_some() || self.occluders.is_on() || self.lens.is_on()
    }

    /// No maps are asked for, but this is the last moment before the lists are made.
    fn views(&mut self, look: &Look<'_>, _: &[LampData], _: &mut Vec<ShadowMap>) {
        self.occluders.look(look);
    }

    fn again(&mut self, look: &Look<'_>, _: &[LampData]) {
        self.occluders.look(look);
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        if let Some(surroundings) = &mut self.surroundings {
            surroundings.prepare(work, &self.settings);
        }
    }

    fn before_opaque(&mut self, work: &mut Work<'_, '_>) {
        if let Some(occlusion) = &mut self.occlusion {
            occlusion.make(work, &self.settings);
        }
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(surroundings) = &self.surroundings {
            surroundings.bind(slots);
        }
        if let Some(occlusion) = &self.occlusion {
            occlusion.bind(slots);
        }
    }

    fn after_opaque(&mut self, work: &mut Work<'_, '_>) {
        if let Some(surroundings) = &mut self.surroundings
            && work.kept.is_of_this_frame()
        {
            surroundings.this_frame();
        }
    }

    fn before_upscaler(&mut self, work: &mut Work<'_, '_>, _: &mut Steps<'_>) {
        // the movement is there now
        self.occluders.measure(work);
    }

    fn after_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        self.lens.draw(work, picture, &self.settings);
    }
}

/// A program which fills a picture from others. Its uniform buffer has the binding 0, the pictures the ones they are given with.
#[derive(Debug)]
struct Filling {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    sampler: Option<(u32, wgpu::Sampler)>,
}

impl Filling {
    /// `sampler`: the binding of one.
    fn new(
        gpu: &Gpu,
        program: &Program,
        fragment: &str,
        pictures: &[(u32, wgpu::TextureSampleType)],
        sampler: Option<u32>,
        target: wgpu::TextureFormat,
    ) -> Self {
        let device = &gpu.device;
        let entries: Vec<_> = std::iter::once(uniform_entry(0, false, 0))
            .chain(
                pictures
                    .iter()
                    .map(|&(binding, kind)| picture_entry(binding, kind)),
            )
            .chain(sampler.map(|binding| sampler_entry(binding, wgpu::SamplerBindingType::Filtering)))
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(fragment),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(fragment),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = whole(
            device,
            &pipeline_layout,
            &module(gpu, program),
            ("vs_whole", fragment),
            &[Some(target.into())],
            &[],
            false,
        );
        Self {
            layout,
            pipeline,
            sampler: sampler.map(|binding| (binding, crate::upscale::smooth(device))),
        }
    }

    fn draw(
        &self,
        work: &mut Work<'_, '_>,
        numbers: &wgpu::Buffer,
        pictures: &[(u32, &wgpu::TextureView)],
        to: &wgpu::TextureView,
    ) {
        let entries: Vec<_> = std::iter::once(wgpu::BindGroupEntry {
            binding: 0,
            resource: numbers.as_entire_binding(),
        })
        .chain(pictures.iter().map(|&(binding, view)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        }))
        .chain(
            self.sampler
                .iter()
                .map(|(binding, sampler)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: wgpu::BindingResource::Sampler(sampler),
                }),
        )
        .collect();
        let group = work
            .scene
            .gpu()
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("picture"),
                layout: &self.layout,
                entries: &entries,
            });
        // all of it is drawn over: to clear it first would only take time
        crate::upscale::fill(work.encoder, &self.pipeline, &group, to, wgpu::LoadOp::Load);
    }
}

/// A buffer for the numbers of a program, written anew in each frame.
fn numbers<T: bytemuck::Pod>(gpu: &Gpu, label: &str) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size_of::<T>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[occlusion::PROGRAM, occluders::PROGRAM, lens::BLUR, lens::LENS];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_are_in_range_and_low_costs_next_to_nothing() {
        for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
            let settings = PictureSettings::of(quality);
            assert_eq!(settings.clone().checked(), settings);
            assert_eq!(
                (settings.motion_blur, settings.fringes),
                (0.0, 0.0),
                "they are a choice"
            );
        }
        let low = PictureSettings::of(Quality::Low);
        assert!(!low.occlusion() && !low.reflections() && !low.lens());
        let high = PictureSettings::of(Quality::High);
        assert!(high.occlusion() && high.reflections());
    }

    #[test]
    fn nonsense_is_brought_into_range() {
        let settings = PictureSettings {
            occlusion_directions: 1000,
            occlusion_steps: 0,
            occlusion_radius: f32::NAN,
            reflection_steps: u32::MAX,
            reflection_range: f32::INFINITY,
            motion_blur: -1.0,
            motion_blur_samples: 0,
            fringes: 9.0,
            white: WhiteBalance {
                temperature: 0.0,
                tint: f32::NAN,
            },
            ..PictureSettings::default()
        }
        .checked();
        assert_eq!((settings.occlusion_directions, settings.occlusion_steps), (8, 1));
        assert_eq!(
            (settings.occlusion_radius, settings.reflection_range),
            (1.5, 1000.0)
        );
        assert_eq!(
            (settings.reflection_steps, settings.motion_blur_samples),
            (256, 2)
        );
        assert_eq!((settings.motion_blur, settings.fringes), (0.0, 0.1));
        assert_eq!((settings.white.temperature, settings.white.tint), (4000.0, 0.0));
        assert_eq!(settings.clone().checked(), settings);
    }
}
