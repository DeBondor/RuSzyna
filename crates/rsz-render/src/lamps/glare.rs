// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/glarefade.h, the glare of light points of
// rendering/vulkan14/vulkan14scene.cpp in what it does
//! Points of light and their glare.
//!
//! Without the fading a point is cut pixel by pixel by what stands before it. With it the card counts how much of the lens is seen,
//! and the whole glare gets weaker by that, quickly up and slowly down: a mast passing by does not make a signal blink. For the last a
//! lamp has to be found again in the next frame. Nothing names the points, so they are followed by their places.

use std::collections::HashMap;

use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};

use crate::buffers::Growing;
use crate::effects::{Look, Scene, Setup, Work};
use crate::globe::on_globe;
use crate::gpu::Gpu;
use crate::layouts::OWN;
use crate::lights::GlowData;
use crate::pipelines::{Kind, Mix, make, module, per_instance};
use crate::shaders::{Base, Program, wgsl};

use super::kernel::{Bind, Kernels, computing, storage, uniform, view};

pub(super) const GLOW: Program = Program::new("glow", Base::Air, &[wgsl!("lamps/glow")]);
pub(super) const GLARE: Program = Program::new("glare", Base::None, &[wgsl!("lamps/glare")]);

/// The most points which fade. More are not seen at a time; they are drawn as if nothing hid them in part.
const MOST: usize = 4096;
/// Side of the cells the points of the last frame are looked for in, metres. No lamp goes farther in a frame than one of them.
const CELL: f64 = 2.0;
/// Radius of the lens of a lamp, metres.
const LENS: f32 = 0.1;

/// A point of light as it was in the last frame.
#[derive(Clone, Copy, Debug)]
struct Known {
    place: DVec3,
    /// How far it went in the last frame.
    step: DVec3,
    /// Its colour and the kind of the point: the lamps at a place differ in them.
    look: Vec4,
    slot: u32,
}

/// Which place in the list of shares each point has.
#[derive(Debug, Default)]
struct Tracker {
    known: Vec<Known>,
    cells: HashMap<IVec3, Vec<u32>>,
    taken: Vec<bool>,
}

fn cell_of(place: DVec3) -> IVec3 {
    (place / CELL).floor().as_ivec3()
}

fn alike(a: Vec4, b: Vec4) -> bool {
    // the brightness of a lamp changes with the angle, its colour does not
    let hue = |look: Vec4| look.truncate() / look.truncate().max_element().max(1e-6);
    (hue(a) - hue(b)).abs().max_element() < 0.05 && (a.w - b.w).abs() < 1e-4
}

impl Tracker {
    /// Gives each point its number, and whether it was not there before.
    fn follow(&mut self, camera: DVec3, points: &[GlowData], cut: bool) -> Vec<(u32, bool)> {
        if cut {
            self.known.clear();
            self.cells.clear();
        }
        let mut used = vec![false; self.known.len()];
        let mut result = Vec::with_capacity(points.len());
        let mut now = Vec::with_capacity(points.len());
        self.taken.clear();
        self.taken.resize(MOST, false);
        for point in points.iter().take(MOST) {
            let place = camera + Vec3::from_slice(&point.place_size).as_dvec3();
            let look = Vec4::from_array(point.colour);
            let cell = cell_of(place);
            let mut best: Option<(f64, u32)> = None;
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        for &index in self
                            .cells
                            .get(&(cell + IVec3::new(x, y, z)))
                            .into_iter()
                            .flatten()
                        {
                            let known = &self.known[index as usize];
                            if used[index as usize] || !alike(known.look, look) {
                                continue;
                            }
                            let distance = (known.place + known.step).distance(place);
                            if distance < CELL * 0.5 && best.is_none_or(|(least, _)| distance < least) {
                                best = Some((distance, index));
                            }
                        }
                    }
                }
            }
            let found = best.map(|(_, index)| {
                used[index as usize] = true;
                self.known[index as usize]
            });
            if let Some(known) = found {
                self.taken[known.slot as usize] = true;
            }
            now.push((place, look, found));
        }
        let mut free = (0..MOST as u32).filter(|&slot| !self.taken[slot as usize]);
        self.known.clear();
        self.cells.clear();
        for (place, look, found) in now {
            let (slot, new, step) = match found {
                Some(known) => (known.slot, false, place - known.place),
                None => (free.next().unwrap_or(0), true, DVec3::ZERO),
            };
            result.push((slot, new));
            // where it will be looked for
            self.cells
                .entry(cell_of(place + step))
                .or_default()
                .push(self.known.len() as u32);
            self.known.push(Known {
                place,
                step,
                look,
                slot,
            });
        }
        result
    }
}

/// `GlareRules` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Rules {
    clip: Mat4,
    size: [f32; 4],
    count: [u32; 4],
    lens: [f32; 4],
}

/// `Point` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Point {
    place: [f32; 4],
    slot: [u32; 4],
}

#[derive(Debug)]
struct Fading {
    kernels: Kernels<1>,
    rules: wgpu::Buffer,
    points: Growing,
    shares: wgpu::Buffer,
    group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    slots: Growing,
    tracker: Tracker,
}

/// The points of light.
#[derive(Debug, Default)]
pub(crate) struct Glare {
    plain: Option<wgpu::RenderPipeline>,
    glows: Option<Growing>,
    fading: Option<Fading>,
}

impl Glare {
    pub fn set(&mut self, setup: &Setup<'_>) {
        let gpu = setup.gpu;
        self.glows
            .get_or_insert_with(|| Growing::new(gpu, "glows", wgpu::BufferUsages::VERTEX));
        let fades = setup.settings.lamp_effects.glare_fade;
        if fades {
            if setup.anew || self.fading.is_none() {
                self.fading = Some(Fading::new(setup));
            }
            self.plain = None;
        } else {
            self.fading = None;
            if setup.anew || self.plain.is_none() {
                let layout = setup.layouts.scene(gpu, "glow", None, false);
                let module = module(gpu, &GLOW);
                let kind = Kind {
                    vertex: "vs_glow",
                    fragment: "fs_glow",
                    buffers: &[per_instance(size_of::<GlowData>(), &GlowData::ATTRIBUTES)],
                    reacts: false,
                    ..Kind::sprite("glow", &layout, &module, Mix::Add)
                };
                self.plain = Some(make(&gpu.device, setup.shape, &kind));
            }
        }
    }

    pub fn prepare(&mut self, scene: &Scene<'_>) {
        if let Some(glows) = &mut self.glows {
            glows.write(scene.gpu(), scene.glows());
        }
        if let Some(fading) = &mut self.fading {
            fading.prepare(scene.look, scene.glows());
        }
    }

    /// Counts how much of each lamp is seen, once the depth of the opaque things is there.
    pub fn count(&mut self, work: &mut Work<'_, '_>) {
        let count = work.scene.glows().len().min(MOST) as u32;
        if let Some(fading) = self.fading.as_ref().filter(|_| count > 0) {
            let gpu = work.scene.gpu();
            let group = fading.kernels.group(
                gpu,
                &[
                    fading.rules.as_entire_binding(),
                    fading.points.buffer.as_entire_binding(),
                    fading.shares.as_entire_binding(),
                    view(&work.layers.depth),
                ],
            );
            let mut pass = computing(work.encoder, "glare");
            fading
                .kernels
                .run(&mut pass, 0, &group, [count.div_ceil(64), 1, 1]);
        }
    }

    pub fn draw(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        let count = scene.glows().len();
        let Some(glows) = self.glows.as_ref().filter(|_| count > 0) else {
            return;
        };
        if let Some(fading) = &self.fading {
            pass.set_pipeline(&fading.pipeline);
            pass.set_bind_group(OWN, &fading.group, &[]);
            pass.set_vertex_buffer(0, glows.buffer.slice(..));
            pass.set_vertex_buffer(1, fading.slots.buffer.slice(..));
            pass.draw(0..4, 0..count.min(MOST) as u32);
        } else if let Some(plain) = &self.plain {
            pass.set_pipeline(plain);
            pass.set_vertex_buffer(0, glows.buffer.slice(..));
            pass.draw(0..4, 0..count as u32);
        }
    }
}

impl Fading {
    fn new(setup: &Setup<'_>) -> Self {
        let gpu = setup.gpu;
        let shares = storage(gpu, "shares of the lamps", (MOST * 4) as u64);
        let own = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("glare"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                }],
            });
        let layout = setup.layouts.scene(gpu, "glare", Some(&own), false);
        let module = module(gpu, &GLOW);
        let slots = wgpu::vertex_attr_array![2 => Uint32];
        let kind = Kind {
            vertex: "vs_glow_seen",
            fragment: "fs_glow",
            buffers: &[
                per_instance(size_of::<GlowData>(), &GlowData::ATTRIBUTES),
                per_instance(size_of::<u32>(), &slots),
            ],
            reacts: false,
            ..Kind::sprite("glare", &layout, &module, Mix::Add)
        };
        Self {
            kernels: Kernels::new(
                gpu,
                &GLARE,
                &[
                    Bind::Uniform,
                    Bind::Read,
                    Bind::Change,
                    Bind::Depth(wgpu::TextureViewDimension::D2),
                ],
                ["see"],
            ),
            rules: uniform::<Rules>(gpu, "glare"),
            points: Growing::new(gpu, "points of light", wgpu::BufferUsages::STORAGE),
            group: gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glare"),
                layout: &own,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: shares.as_entire_binding(),
                }],
            }),
            shares,
            pipeline: make(&gpu.device, setup.shape, &kind),
            slots: Growing::new(gpu, "slots of the lamps", wgpu::BufferUsages::VERTEX),
            tracker: Tracker::default(),
        }
    }

    fn prepare(&mut self, look: &Look<'_>, glows: &[GlowData]) {
        let gpu: &Gpu = look.gpu;
        let slots = self.tracker.follow(look.camera.position, glows, look.cut);
        let (width, height) = (look.drawn.0 as f32, look.drawn.1 as f32);
        let rules = Rules {
            clip: look.view.clip,
            size: [width, height, look.camera.near, look.pace],
            count: [slots.len() as u32, 0, 0, 0],
            lens: [0.5 * height / (look.camera.fov * 0.5).tan(), 0.0, 0.0, 0.0],
        };
        gpu.queue.write_buffer(&self.rules, 0, bytemuck::bytes_of(&rules));
        let points: Vec<Point> = glows
            .iter()
            .zip(&slots)
            .map(|(glow, &(slot, new))| Point {
                place: on_globe(Vec3::from_slice(&glow.place_size), look.view.curve)
                    .extend(LENS)
                    .to_array(),
                slot: [slot, u32::from(new), 0, 0],
            })
            .collect();
        self.points.write(gpu, &points);
        let numbers: Vec<u32> = slots.iter().map(|&(slot, _)| slot).collect();
        self.slots.write(gpu, &numbers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(place: DVec3, camera: DVec3, colour: Vec3) -> GlowData {
        GlowData {
            place_size: (place - camera).as_vec3().extend(5.0).to_array(),
            colour: colour.extend(0.55).to_array(),
        }
    }

    #[test]
    fn lamps_keep_their_places_while_they_and_the_camera_move() {
        let mut tracker = Tracker::default();
        let green = Vec3::new(0.0, 1.0, 0.2);
        let (red, white) = (Vec3::X, Vec3::ONE);
        // a signal with a red and a green lamp over each other, and the two headlights of a train at 160 km/h
        let shoot = |tracker: &mut Tracker, frame: u32| {
            let camera = DVec3::new(80_000.0 + 0.5 * f64::from(frame), 2.0, 0.0);
            let train = 81_000.0 - 0.74 * f64::from(frame);
            let mut points = vec![
                point(DVec3::new(80_100.0, 5.0, 3.0), camera, red),
                point(DVec3::new(80_100.0, 5.3, 3.0), camera, green),
                point(DVec3::new(train, 1.5, 9.0), camera, white),
                point(DVec3::new(train, 1.5, 7.2), camera, white * 0.7),
            ];
            // they come in any order
            if frame % 2 == 1 {
                points.reverse();
            }
            let mut slots = tracker.follow(camera, &points, false);
            if frame % 2 == 1 {
                slots.reverse();
            }
            slots
        };
        let first = shoot(&mut tracker, 0);
        assert!(first.iter().all(|&(_, new)| new));
        for frame in 1..50 {
            let slots = shoot(&mut tracker, frame);
            for (a, b) in first.iter().zip(&slots) {
                assert_eq!((a.0, false), *b, "frame {frame}");
            }
        }
    }

    #[test]
    fn new_lamps_get_places_nobody_has() {
        let mut tracker = Tracker::default();
        let camera = DVec3::ZERO;
        let a = point(DVec3::new(0.0, 0.0, 10.0), camera, Vec3::X);
        let b = point(DVec3::new(9.0, 0.0, 10.0), camera, Vec3::X);
        let first = tracker.follow(camera, &[a], false);
        let both = tracker.follow(camera, &[b, a], false);
        assert_eq!(both[1], (first[0].0, false));
        assert!(both[0].1 && both[0].0 != first[0].0);
        let again = tracker.follow(camera, &[a, b], true);
        assert!(again.iter().all(|&(_, new)| new), "after a cut all are new");
        let crowd = vec![a; MOST + 10];
        assert_eq!(tracker.follow(camera, &crowd, false).len(), MOST);
    }
}
