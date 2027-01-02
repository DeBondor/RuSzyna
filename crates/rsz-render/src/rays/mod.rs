// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14raytracing.cpp,
// shaders/vk14/rt_reflections.glsl, and how rendering/common/scenewalk.cpp gathers things for reflections
//! Reflections followed by rays: shiny trains, water, wet ground and glass show what is behind the camera, beside the picture or hidden in it.
//!
//! What the picture itself can give comes from there ([`picture`](crate::picture)), for that is as sharp and as well lit as the picture.
//! Only where it has nothing a ray goes through the things around the camera (`shaders/rays/surface.wgsl`), and where that meets nothing
//! the map of the sky is left. The parts:
//!
//! - [`support`]: whether the card can do it. Without [`GpuOptions::rays`](crate::GpuOptions::rays) the device knows nothing of rays, and no
//!   program has a word of them.
//! - [`reach`]: which things are near enough, and at which level of detail.
//! - [`structures`]: for each part of a model a structure of its triangles, made when it is first met and kept.
//! - [`textures`]: the list out of which a ray takes the texture of what it meets.
//! - [`world`]: all of it put together in each frame, with the things where they are now.

mod reach;
mod structures;
pub(crate) mod support;
#[cfg(test)]
mod tests;
mod textures;
mod world;

pub(crate) use reach::{Mirrored, Reach};
pub use support::RaySupport;
pub(crate) use world::Base;

use crate::effects::{Effect, Look, Needs, Setup, Switches, Work};
use crate::gpu::Gpu;
use crate::settings::Settings;
use crate::shaders::{Base as On, Program, wgsl};

/// The programs of this effect; that of the surfaces has `rays/surface.wgsl` in it.
pub(crate) const PROGRAMS: &[Program] = &[CORNERS];
/// What is known of the triangles.
const CORNERS: Program = Program::new("corners for rays", On::None, &[wgsl!("rays/corners")]);

/// How reflections are followed by rays.
#[derive(Clone, Debug, PartialEq)]
pub struct RaySettings {
    /// They are. It takes a device made with [`GpuOptions::rays`](crate::GpuOptions::rays), and a card which can ([`Gpu::rays`]); without
    /// them nothing happens. No level of quality has it on.
    pub on: bool,
    /// Things this near to the camera along each axis are mirrored, and no ray goes farther, metres, 10 to 5000.
    pub range: f32,
    /// What is mirrored: 0 the scenery which stands still, 1 also its things which move, 2 also vehicles.
    pub fidelity: u32,
    /// Farther than this nothing of the scenery is mirrored, metres.
    pub scenery_range: f32,
    /// Farther than this no vehicle is, metres.
    pub vehicle_range: f32,
}

impl RaySettings {
    /// No rays.
    pub fn nothing() -> Self {
        Self {
            on: false,
            range: 500.0,
            fidelity: 2,
            scenery_range: 750.0,
            vehicle_range: 250.0,
        }
    }

    /// With each number in the range the effect takes.
    pub(crate) fn checked(self) -> Self {
        let number = |value: f32, otherwise: f32, least: f32, most: f32| {
            if value.is_finite() { value } else { otherwise }.clamp(least, most)
        };
        Self {
            on: self.on,
            range: number(self.range, 500.0, 10.0, 5000.0),
            fidelity: self.fidelity.min(2),
            scenery_range: number(self.scenery_range, 750.0, 0.0, 10_000.0),
            vehicle_range: number(self.vehicle_range, 250.0, 0.0, 10_000.0),
        }
    }
}

impl Default for RaySettings {
    fn default() -> Self {
        Self::nothing()
    }
}

/// Numbers of things ([`Instance::id`](crate::frame::Instance::id)) from the first up to the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    /// The first one.
    pub first: u64,
    /// The last one, which is among them.
    pub last: u64,
}

impl Ids {
    fn hold(self, id: u64) -> bool {
        (self.first..=self.last).contains(&id)
    }
}

/// What the rays have to know of the things in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct RayInput {
    /// Those which are vehicles: they have a distance of their own.
    pub vehicles: Option<Ids>,
    /// Those which are not mirrored: the vehicle the camera sits in, whose inside would stand in the way of each ray.
    pub left_out: Option<Ids>,
}

/// The effect.
#[derive(Debug, Default)]
pub(crate) struct Rays {
    world: Option<Box<world::World>>,
}

impl Rays {
    /// Which things are wanted for this picture: `None` for all pictures of a frame but the first, as in the original, and when rays are off.
    pub fn reach(&self, look: &Look<'_>) -> Option<Reach> {
        self.on(look)
            .then(|| Reach::new(&look.settings.rays, look.frame.rays))
    }

    /// What the programs of the scene read, once the structures of this frame are there.
    pub fn group(&self, look: &Look<'_>) -> Option<&wgpu::BindGroup> {
        self.world.as_ref().filter(|_| self.on(look))?.group()
    }

    /// Bytes the structures take on the card.
    pub fn bytes(&self) -> u64 {
        self.world.as_ref().map_or(0, |world| world.bytes())
    }
}

/// Whether there is anything to do.
fn wanted(gpu: &Gpu, settings: &Settings) -> bool {
    settings.rays.on && gpu.rays().is_there() && gpu.takes_effects()
}

impl Effect for Rays {
    fn name(&self) -> &'static str {
        "ray tracing"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        Needs {
            switches: if wanted(gpu, settings) {
                Switches::RAYS
            } else {
                Switches::NONE
            },
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        if !wanted(setup.gpu, setup.settings) {
            self.world = None;
        } else if self.world.is_none()
            && let Some(base) = &setup.layouts.rays
        {
            self.world = Some(Box::new(world::World::new(setup.gpu, base)));
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        self.world.is_some() && look.first
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        if let Some(world) = &mut self.world {
            world.build(work);
        }
    }
}
