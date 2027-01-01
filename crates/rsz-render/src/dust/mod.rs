// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_dust.h, world/catenary_dust.cpp (fill of gl::scene_ubs)
//! Dust on the poles and the fittings of the overhead lines, and snow on them in winter.
//!
//! Both are worked out for each pixel of a material with [`Features::LINE_PART`](crate::material::Features::LINE_PART)
//! (`shaders/dust/amount.wgsl`). Such a material has no texture: in the place of `u` is the height of the corner over the rails, metres.
//! The models of parts have theirs, so there the record of the thing has the rails ([`Instance::rail`](crate::Instance::rail)), and
//! `param_dust` of the `.mat` tells how much lies on them. Any other model has dust when its `.mat` has a `param_dust` over 0.
//! A part which takes none has [`NO_RAILS`] there. Off by default; then the function is not in the programs of the card, and no buffer is made.

use glam::{DVec3, Vec4};

use crate::effects::slots::{Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Setup, Slots, Switches, Work};
use crate::gpu::Gpu;
use crate::settings::Settings;

/// In the place of the height over the rails: no pole is near, and nothing lies on the part.
pub const NO_RAILS: f32 = -1e6;
/// Steps of the height of the rails in the record of a thing, metres, and the number for rails as high as the camera.
const RAIL_STEP: f64 = 0.01;
const RAIL_LEVEL: f64 = 32768.0;
/// The noise of the dust repeats after so many metres in every direction.
const PERIOD: f64 = 4096.0;

/// The rails of a part of a line in the upper half of the flags of its record. What neither bends nor sways nor is moved by textures has
/// nothing there.
pub(crate) fn rail_bits(rail: f64, camera: f64) -> u32 {
    let steps = ((rail - camera) / RAIL_STEP + RAIL_LEVEL)
        .round()
        .clamp(1.0, 65535.0);
    (steps as u32) << 16
}

/// Whether dust and snow lie on the lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineDustSettings {
    /// The dust is drawn, as far as there is any.
    pub on: bool,
    /// The snow of the winter too. Only with the dust.
    pub snow: bool,
}

/// How much dust and snow there is, as `rsz_track::catenary::dust::DustFrame` has it. The colours are linear.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineDust {
    /// The colour of the dust, and its strength; 0: none.
    pub colour: Vec4,
    /// How much lies on walls and underneath, how patchy it is, and a height over the rails for what doesn't know its own.
    pub params: Vec4,
    /// What it takes of the gloss, of the metal and of what is mirrored.
    pub params2: Vec4,
    /// Heights over the rails and how much there is, two in each, rising.
    pub profile: [Vec4; 4],
    /// The colour of the snow, and its strength; 0: none.
    pub snow_colour: Vec4,
    /// How much lies on tops, on walls the wind blew at and on those behind, and how patchy it is.
    pub snow_params: Vec4,
    /// What it takes of the gloss, of the metal and of what is mirrored, and the size of a region with one wind, metres.
    pub snow_params2: Vec4,
}

/// The block of the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Block {
    origin: Vec4,
    dust: LineDust,
}

fn block(camera: DVec3, dust: &LineDust, snow: bool) -> Block {
    let wrap = |value: f64| value.rem_euclid(PERIOD) as f32;
    let mut dust = *dust;
    if !snow {
        dust.snow_colour.w = 0.0;
    }
    Block {
        origin: Vec4::new(wrap(camera.x), wrap(camera.y), wrap(camera.z), 1.0),
        dust,
    }
}

/// The effect.
#[derive(Debug, Default)]
pub(crate) struct Dust {
    numbers: Option<wgpu::Buffer>,
}

impl Effect for Dust {
    fn name(&self) -> &'static str {
        "line dust"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        if !settings.line_dust.on || !gpu.takes_effects() {
            return Needs::default();
        }
        Needs {
            switches: Switches::LINE_DUST,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        if !setup.settings.line_dust.on || !setup.gpu.takes_effects() {
            self.numbers = None;
        } else if self.numbers.is_none() {
            self.numbers = Some(uniform_buffer::<Block>(setup.gpu, "line dust"));
        }
    }

    fn on(&self, _look: &Look<'_>) -> bool {
        self.numbers.is_some()
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        if let Some(numbers) = &self.numbers {
            let dust = work.scene.look.frame.line_dust.copied().unwrap_or_default();
            let look = work.scene.look;
            let block = block(look.camera.position, &dust, look.settings.line_dust.snow);
            look.gpu
                .queue
                .write_buffer(numbers, 0, bytemuck::bytes_of(&block));
        }
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(numbers) = &self.numbers {
            slots.uniform(Uniform::LineDust, numbers);
        }
    }
}

#[cfg(test)]
mod tests;
