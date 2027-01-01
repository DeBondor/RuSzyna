// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/fireworks.h (ShellKind, Shell), rendering/opengl46/opengl46fireworks.cpp
//! Fireworks. A shell is only its place, its seed and its age; `shaders/fireworks.wgsl` works the sparks out of them, so there are neither
//! buffers of sparks nor textures.
//!
//! Without a shell in the frame nothing is made and nothing is visited: the program is compiled when the first one is let off.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};

use crate::buffers::Growing;
use crate::effects::{Effect, Look, Scene, Setup, Work};
use crate::layouts::Layouts;
use crate::pipelines::{Kind, Mix, Shape, make, module, per_instance};
use crate::shaders::{Base, Program, wgsl};

/// Trails of the sparks and the rising shell are of so many pieces, and a burst is of so many sparks (`PIECES`, `SPARKS` of the shader).
const PIECES: u32 = 4;
const SPARKS: u32 = 140;
/// More than this are not drawn. The show of the original has 128 in the air at most.
const MOST: usize = 256;

/// How a shell bursts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ShellKind {
    /// A ball of sparks.
    #[default]
    Peony = 0,
    /// A ball of sparks with long trails.
    Chrysanthemum = 1,
    /// Golden trails which hang down for long.
    Willow = 2,
    /// Sparks on a circle.
    Ring = 3,
    /// Sparks which break up into flashes.
    Crackle = 4,
    /// A few thick branches.
    Palm = 5,
}

/// A shell in the air.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shell {
    /// Where it was let off, in the world.
    pub origin: DVec3,
    /// What its colours and the ways of its sparks are made of.
    pub seed: u32,
    /// How it bursts.
    pub kind: ShellKind,
    /// Seconds up to the burst.
    pub rise: f32,
    /// Height of the burst over the place, metres.
    pub height: f32,
    /// Radius of the burst, metres.
    pub radius: f32,
    /// Seconds since it was let off.
    pub age: f32,
}

impl Shell {
    /// What is drawn of it: a flash and the trail of the rising shell, and after the burst the trails of the sparks.
    fn corners(&self) -> u32 {
        let sparks = if self.age < self.rise { 0 } else { SPARKS * PIECES };
        6 * (1 + PIECES + sparks)
    }

    fn is_sound(&self) -> bool {
        let numbers = [self.rise, self.height, self.radius, self.age];
        self.origin.is_finite() && numbers.iter().all(|number| number.is_finite()) && self.rise > 0.0
    }
}

/// `Shell` of the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ShellData {
    place: [f32; 4],
    shape: [f32; 4],
    look: [u32; 2],
}

impl ShellData {
    const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32x2];

    fn of(shell: &Shell, camera: DVec3, pixel: f32) -> Self {
        let place: Vec3 = (shell.origin - camera).as_vec3();
        Self {
            place: place.extend(pixel).to_array(),
            shape: [shell.age, shell.rise, shell.height, shell.radius],
            look: [shell.seed, shell.kind as u32],
        }
    }
}

/// The program of this effect.
pub(crate) const PROGRAMS: &[Program] = &[FIREWORKS];
const FIREWORKS: Program = Program::new("fireworks", Base::Air, &[wgsl!("fireworks")]);

#[derive(Debug)]
struct Made {
    pipeline: wgpu::RenderPipeline,
    shape: Shape,
    shells: Growing,
}

/// The effect.
#[derive(Debug, Default)]
pub(crate) struct Fireworks {
    layout: Option<wgpu::PipelineLayout>,
    made: Option<Made>,
    /// What is drawn of each shell of the frame.
    corners: Vec<u32>,
}

impl Fireworks {
    fn layout(&mut self, gpu: &crate::Gpu, layouts: &Layouts) {
        self.layout
            .get_or_insert_with(|| layouts.scene(gpu, "fireworks", None, false));
    }
}

impl Effect for Fireworks {
    fn name(&self) -> &'static str {
        "fireworks"
    }

    fn set(&mut self, setup: &Setup<'_>) {
        self.layout(setup.gpu, setup.layouts);
    }

    fn on(&self, look: &Look<'_>) -> bool {
        !look.frame.fireworks.is_empty()
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let Some(layout) = &self.layout else { return };
        let gpu = look.gpu;
        if self.made.as_ref().is_none_or(|made| made.shape != look.shape) {
            let module = module(gpu, &FIREWORKS);
            let kind = Kind {
                vertex: "vs_firework",
                fragment: "fs_firework",
                buffers: &[per_instance(size_of::<ShellData>(), &ShellData::ATTRIBUTES)],
                strip: false,
                reacts: false,
                ..Kind::sprite("fireworks", layout, &module, Mix::Add)
            };
            self.made = Some(Made {
                pipeline: make(&gpu.device, look.shape, &kind),
                shape: look.shape,
                shells: Growing::new(gpu, "fireworks", wgpu::BufferUsages::VERTEX),
            });
        }
        let Some(made) = &mut self.made else { return };
        let pixel = work.scene.data.lens.y;
        let shells = look
            .frame
            .fireworks
            .iter()
            .filter(|shell| shell.is_sound())
            .take(MOST);
        let data: Vec<ShellData> = shells
            .clone()
            .map(|shell| ShellData::of(shell, look.camera.position, pixel))
            .collect();
        self.corners.clear();
        self.corners.extend(shells.map(Shell::corners));
        made.shells.write(gpu, &data);
    }

    fn transparent(&self, _: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        let Some(made) = self.made.as_ref().filter(|_| !self.corners.is_empty()) else {
            return;
        };
        pass.set_pipeline(&made.pipeline);
        pass.set_vertex_buffer(0, made.shells.buffer.slice(..));
        for (number, corners) in (0..).zip(&self.corners) {
            pass.draw(0..*corners, number..number + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_has_sparks_only_once_it_burst() {
        let shell = |age| Shell {
            rise: 2.0,
            age,
            ..Shell::default()
        };
        // those of `Shell::Vertices` of the original
        assert_eq!(shell(1.9).corners(), 6 * (1 + 4));
        assert_eq!(shell(2.0).corners(), 6 * (1 + 4 + 140 * 4));
        assert!(shell(1.0).is_sound());
        assert!(!Shell::default().is_sound() && !shell(f32::NAN).is_sound());
        let text = PROGRAMS[0].text(true);
        for line in ["const PIECES = 4u;", "const SPARKS = 140u;"] {
            assert!(text.contains(line), "{line}");
        }
    }
}
