// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/cabprobe.cpp, rendering/vulkan14/vulkan14cabprobe.cpp
//! The light which goes from wall to wall in the cab, and the cab mirrored in its own windows at night.
//!
//! Every few frames the cab is drawn from its middle into the six sides of a cube, lit by its lamps and by the sun where that comes in.
//! The light it gives back lights it once more, and what is smooth in the cab mirrors it.

use glam::{DVec3, Vec3};

use crate::batches::Way;
use crate::effects::slots::{Binder, Slot, Slots, Uniform};
use crate::effects::{Look, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{EFFECTS, FRAME};
use crate::mesh::GpuVertex;
use crate::pipelines::{module, per_vertex};
use crate::shaders::{Base, Program, SURFACE, wgsl};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{COLOUR, DEPTH, TEXTURE, colour_attachment, depth_attachment};

use super::kernel::{Bind, Kernels, computing, storage, view, with_file};
use super::placed::{Cab, look_from};

/// The program of the models with an entry of our own, which needs the buffer of the lamps: it is only there where the effects are.
pub(super) const PROBE: Program = Program {
    name: "cab probe",
    effects: &PROBE_FILES,
    ..SURFACE
};
const PROBE_FILES: [&str; SURFACE.effects.len() + 1] = with_file(SURFACE.effects, wgsl!("lamps/probe"));
pub(super) const PROBE_LIGHT: Program = Program::new("cab light", Base::None, &[wgsl!("lamps/probe_light")]);
pub(super) const SMALLER: Program = Program::new("smaller", Base::None, &[wgsl!("lamps/smaller")]);

const SIDES: usize = 6;
/// Nothing closer to the middle of the cab than this is in the picture, metres.
const NEAR: f32 = 0.05;
/// Squares of texels the light is gathered in.
const BLOCKS: u64 = 6 * 16 * 16;
/// Bytes of the nine harmonics.
pub(super) const HARMONICS: u64 = 9 * 16;

/// The axes of the sides of a cube as a sampler takes them: to the right, up, ahead.
fn axes(side: usize) -> [Vec3; 3] {
    match side {
        0 => [Vec3::NEG_Z, Vec3::Y, Vec3::X],
        1 => [Vec3::Z, Vec3::Y, Vec3::NEG_X],
        2 => [Vec3::X, Vec3::NEG_Z, Vec3::Y],
        3 => [Vec3::X, Vec3::Z, Vec3::NEG_Y],
        4 => [Vec3::X, Vec3::Y, Vec3::Z],
        _ => [Vec3::NEG_X, Vec3::Y, Vec3::NEG_Z],
    }
}

#[derive(Debug)]
struct Made {
    size: u32,
    lit: Vec<wgpu::TextureView>,
    dim: Vec<wgpu::TextureView>,
    depth: wgpu::TextureView,
    cube: wgpu::TextureView,
    levels: u32,
    pipeline: wgpu::RenderPipeline,
    binder: Binder,
    light: Kernels<3>,
    light_group: wgpu::BindGroup,
    smaller: Kernels<1>,
    smaller_groups: Vec<wgpu::BindGroup>,
    harmonics: wgpu::Buffer,
}

/// The picture of the cab from its middle.
#[derive(Debug, Default)]
pub(super) struct CabLight {
    made: Option<Made>,
    /// Number of the first of six views, in a frame it is drawn in.
    first: Option<usize>,
    /// It holds the cab there is.
    ready: bool,
    drawn: u64,
    half: Vec3,
}

impl CabLight {
    pub fn set(&mut self, setup: &Setup<'_>) {
        let size = setup.settings.lamp_effects.cab_light;
        if size == 0 || !setup.gpu.takes_effects() {
            *self = Self::default();
            return;
        }
        if setup.anew || self.made.as_ref().is_none_or(|made| made.size != size) {
            *self = Self {
                made: Some(Made::new(setup, size)),
                ..Self::default()
            };
        }
    }

    /// The picture, for what is smooth.
    pub fn picture(&self) -> Option<&wgpu::TextureView> {
        self.made.as_ref().filter(|_| self.ready).map(|made| &made.cube)
    }

    /// Levels of the picture; nothing while there is none.
    pub fn levels(&self) -> Option<u32> {
        self.made.as_ref().filter(|_| self.ready).map(|made| made.levels)
    }

    /// It is not drawn in the pictures after the first of a frame.
    pub fn rest(&mut self) {
        self.first = None;
    }

    /// Asks for the lists of the cab, if it is drawn in this frame.
    pub fn views(&mut self, look: &Look<'_>, cab: Option<&Cab>, most: usize, views: &mut Vec<ShadowMap>) {
        self.first = None;
        let Some(made) = &self.made else { return };
        let Some(cab) = cab else {
            self.ready = false;
            return;
        };
        if look.cut || (cab.half() - self.half).abs().max_element() > 0.01 {
            // another cab
            self.half = cab.half();
            self.ready = false;
        }
        let interval = look.frames_between(look.settings.lamp_effects.cab_light_interval);
        if most < SIDES || (self.ready && look.number < self.drawn + interval) {
            return;
        }
        self.first = Some(views.len());
        self.drawn = look.number;
        self.ready = true;
        let middle = cab.middle(look.camera.position);
        let far = cab.half().length() * 2.0 + 1.0;
        for side in 0..SIDES {
            let axes = axes(side).map(|axis| cab.rotation * axis);
            views.push(look_from(
                middle,
                axes,
                1.0,
                (NEAR, far),
                made.size,
                Casts::Inside,
            ));
        }
    }

    /// Draws the cab and works its light out, which goes to `target` at `offset`. `own`: the buffer of the lamps, their maps and those of the dark
    /// places.
    pub fn draw(
        &self,
        work: &mut Work<'_, '_>,
        own: (
            &wgpu::Buffer,
            Option<&wgpu::TextureView>,
            Option<&wgpu::TextureView>,
        ),
        offset: u64,
    ) {
        let (Some(made), Some(first)) = (&self.made, self.first) else {
            return;
        };
        let gpu = work.scene.gpu();
        let mut slots = Slots::default();
        slots.uniform(Uniform::Lamps, own.0);
        if let Some(maps) = own.1 {
            slots.picture(Slot::LampShadows, maps);
        }
        if let Some(maps) = own.2 {
            slots.picture(Slot::DarkMaps, maps);
        }
        let group = made.binder.group(gpu, &slots);
        for side in 0..SIDES {
            let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cab light"),
                color_attachments: &[
                    colour_attachment(&made.lit[side]),
                    colour_attachment(&made.dim[side]),
                ],
                depth_stencil_attachment: Some(depth_attachment(&made.depth, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_bind_group(FRAME, &work.scene.group, &[]);
            pass.set_bind_group(EFFECTS, &group, &[]);
            let painter = &work.scene.painter;
            painter.view(&mut pass, (first + side) as u32);
            if let Some(list) = painter.lists.casters.get(first + side) {
                // people have corners of another kind; the driver is not missed
                painter.batches(&mut pass, list, |batch| {
                    (batch.way != Way::Person).then_some((&made.pipeline).into())
                });
            }
        }
        {
            let mut pass = computing(work.encoder, "cab light");
            made.light.run(
                &mut pass,
                0,
                &made.light_group,
                [(BLOCKS as u32).div_ceil(64), 1, 1],
            );
            made.light.run(&mut pass, 1, &made.light_group, [1, 1, 1]);
            let across = made.size.div_ceil(8);
            made.light
                .run(&mut pass, 2, &made.light_group, [across, across, SIDES as u32]);
            for (level, group) in made.smaller_groups.iter().enumerate() {
                let across = (made.size >> (level + 1)).max(1).div_ceil(8);
                made.smaller
                    .run(&mut pass, 0, group, [across, across, SIDES as u32]);
            }
        }
        work.encoder
            .copy_buffer_to_buffer(&made.harmonics, 0, own.0, offset, HARMONICS);
    }

    /// The rows from the surroundings of the camera to the frame of the cab, whose origin is its middle.
    pub fn rows(cab: &Cab, camera: DVec3) -> [[f32; 4]; 3] {
        let middle = cab.middle(camera);
        [0, 1, 2].map(|axis| {
            let axis = cab.rotation.col(axis);
            axis.extend(-axis.dot(middle)).to_array()
        })
    }
}

impl Made {
    fn new(setup: &Setup<'_>, size: u32) -> Self {
        use wgpu::TextureViewDimension::{Cube, D2, D2Array};
        let gpu: &Gpu = setup.gpu;
        let device = &gpu.device;
        let levels = (size.ilog2() + 1).min(7);
        let make = |label, format, layers, mips, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: mips,
                format,
                usage,
                ..TEXTURE
            })
        };
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let read = wgpu::TextureUsages::TEXTURE_BINDING;
        let [lit, dim] =
            ["cab in the light", "cab in the shade"].map(|label| make(label, COLOUR, 6, 1, drawn | read));
        let sides = |texture: &wgpu::Texture| {
            (0..SIDES as u32)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect::<Vec<_>>()
        };
        let whole = |texture: &wgpu::Texture, dimension| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                ..wgpu::TextureViewDescriptor::default()
            })
        };
        let cube = make(
            "cab",
            COLOUR,
            6,
            levels,
            wgpu::TextureUsages::STORAGE_BINDING | read,
        );
        let level = |level| {
            cube.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(D2Array),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        };
        let each: Vec<_> = (0..levels).map(level).collect();
        let light = Kernels::new(
            gpu,
            &PROBE_LIGHT,
            &[
                Bind::Picture(D2Array),
                Bind::Picture(D2Array),
                Bind::Change,
                Bind::Change,
                Bind::Write(COLOUR, D2Array),
            ],
            ["gather", "turn", "join"],
        );
        let harmonics = storage(gpu, "light of the cab", HARMONICS);
        let blocks = storage(gpu, "light of the cab in squares", BLOCKS * 16);
        let light_group = light.group(
            gpu,
            &[
                view(&whole(&lit, D2Array)),
                view(&whole(&dim, D2Array)),
                blocks.as_entire_binding(),
                harmonics.as_entire_binding(),
                view(&each[0]),
            ],
        );
        let smaller = Kernels::new(
            gpu,
            &SMALLER,
            &[Bind::Picture(D2Array), Bind::Write(COLOUR, D2Array)],
            ["smaller"],
        );
        let smaller_groups = each
            .windows(2)
            .map(|pair| smaller.group(gpu, &[view(&pair[0]), view(&pair[1])]))
            .collect();

        let program = module(gpu, &PROBE);
        let layout = setup
            .layouts
            .scene(gpu, "cab probe", Some(&setup.layouts.material), true);
        let constants = setup.shape.switches.constants();
        let compilation_options = wgpu::PipelineCompilationOptions {
            constants: &constants,
            ..wgpu::PipelineCompilationOptions::default()
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cab"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &program,
                entry_point: Some("vs_probe"),
                compilation_options: compilation_options.clone(),
                buffers: &[per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &program,
                entry_point: Some("fs_probe"),
                compilation_options,
                targets: &[Some(COLOUR.into()), Some(COLOUR.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            size,
            lit: sides(&lit),
            dim: sides(&dim),
            depth: crate::targets::picture(device, "depth of the cab", (size, size), DEPTH, 1),
            cube: whole(&cube, Cube),
            levels,
            pipeline,
            binder: Binder::new(gpu, &setup.layouts.effects),
            light,
            light_group,
            smaller,
            smaller_groups,
            harmonics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_are_those_of_a_cube_as_samplers_take_them() {
        // the way through a place of a side, as in the shader
        let way = |side: usize, s: f32, t: f32| match side {
            0 => Vec3::new(1.0, -t, -s),
            1 => Vec3::new(-1.0, -t, s),
            2 => Vec3::new(s, 1.0, t),
            3 => Vec3::new(s, -1.0, -t),
            4 => Vec3::new(s, -t, 1.0),
            _ => Vec3::new(-s, -t, -1.0),
        };
        for side in 0..SIDES {
            let map = look_from(Vec3::ZERO, axes(side), 1.0, (0.1, 10.0), 64, Casts::All);
            let (s, t) = (0.3, -0.6);
            let clip = map.clip * (way(side, s, t) * 2.0).extend(1.0);
            assert!((clip.x / clip.w - s).abs() < 1e-5, "{side}");
            assert!((clip.y / clip.w + t).abs() < 1e-5, "{side}: rows go down");
        }
    }
}
