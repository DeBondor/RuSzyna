// SPDX-License-Identifier: MPL-2.0
//! Grass pushed aside and pressed down: by the air a passing train drags along, by wheels and by feet. The original had none of it.
//!
//! A map of the ground around the camera keeps the lean and the pressing in cells of a quarter of a metre. It goes with the camera in
//! whole cells, so the grass gets up again where it was pressed.

use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DVec2, DVec3, Vec2, Vec3, Vec4};

use crate::effects::Work;
use crate::gpu::Gpu;
use crate::layouts::EXACT;
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::TEXTURE;

pub(super) const PRESS: Program = Program::new("press", Base::None, &[wgsl!("nature/press")]);

/// Something which goes through the grass or past it, as a box: a person, a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pusher {
    /// The middle of the box in the world.
    pub centre: DVec3,
    /// How it is turned; `z` is its length.
    pub rotation: DQuat,
    /// Half of its sides, metres.
    pub half: Vec3,
    /// Metres per second in the world.
    pub velocity: Vec3,
    /// How strongly it presses down what is under it: 1 for feet and wheels in the grass, 0 for a train, which stands on its rails and only
    /// drags the air along.
    pub weight: f32,
}

/// Cells along a side of the map.
const CELLS: u32 = 256;
/// Metres of a cell.
const CELL: f64 = 0.25;
/// The most pushers at a time: the nearest.
const MOST: usize = 64;
/// Those farther from the camera than the map reaches do nothing, with the air around them.
const REACH: f64 = CELLS as f64 * CELL * 0.5 + 16.0;
/// Seconds in which a lean falls to a third, and what is pressed down.
const LEAN: f32 = 0.7;
const PRESSED: f32 = 25.0;
/// What is pressed down gets up in steps of so many seconds. In a picture of a fast game it gets up by less than a number of the map can tell:
/// as the card rounds, it would be up several times too soon or lie there for ever.
const UP: f32 = 0.1;
/// Seconds after the last pusher the map is forgotten.
const AWAKE: f32 = 120.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct PusherData {
    middle: Vec4,
    ahead: Vec4,
    moves: Vec4,
}

/// `Pressing` in shaders/nature/press.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Numbers {
    map: Vec4,
    left: Vec4,
    pushers: [PusherData; MOST],
}

/// The map.
#[derive(Debug)]
pub(super) struct Press {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    numbers: wgpu::Buffer,
    maps: [wgpu::TextureView; 2],
    /// Which of the two was made last.
    now: usize,
    /// The cell of the world in the corner of each of the two; `None`: there is nothing in it.
    corners: [Option<[i64; 2]>; 2],
    /// Seconds it is still remembered.
    awake: f32,
    /// Seconds since the grass got up by a step.
    waited: f32,
}

/// The pushers as the shader takes them, the nearest first; places are from the corner of the map.
fn gather(pushers: &[Pusher], camera: DVec3, corner: [i64; 2]) -> Vec<PusherData> {
    let is_near = |pusher: &&Pusher| {
        let away = (pusher.centre - camera).abs();
        let long = f64::from(pusher.half.length());
        pusher.centre.is_finite()
            && pusher.rotation.is_finite()
            && pusher.velocity.is_finite()
            && pusher.half.is_finite()
            && away.x.max(away.z) - long < REACH
    };
    let mut near: Vec<&Pusher> = pushers.iter().filter(is_near).collect();
    near.sort_by(|a, b| {
        let away = |pusher: &Pusher| pusher.centre.distance_squared(camera);
        away(a).total_cmp(&away(b))
    });
    let corner = DVec2::new(corner[0] as f64, corner[1] as f64) * CELL;
    near.truncate(MOST);
    near.into_iter()
        .map(|pusher| {
            let half = pusher.half.abs();
            let ahead = pusher.rotation * DVec3::Z;
            let ahead = Vec2::new(ahead.x as f32, ahead.z as f32).normalize_or(Vec2::Y);
            let flat = Vec2::new(pusher.velocity.x, pusher.velocity.z);
            let speed = flat.length();
            // 100 km/h lays the grass at the track half over; nobody on foot moves the air
            let air = (speed * speed / 1200.0).min(1.3) * (half.x.min(1.5) / 1.5);
            let place = DVec2::new(pusher.centre.x, pusher.centre.z) - corner;
            let bottom = pusher.centre.y as f32 - half.y;
            let direction = if speed > 0.05 { flat / speed } else { Vec2::ZERO };
            PusherData {
                middle: Vec4::new(place.x as f32, place.y as f32, bottom, half.z),
                ahead: Vec4::new(ahead.x, ahead.y, half.x, air),
                moves: Vec4::new(direction.x, direction.y, share(pusher.weight), 0.0),
            }
        })
        .collect()
}

fn share(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The cell in the corner of the map for a camera.
fn corner_of(camera: DVec3) -> [i64; 2] {
    let half = i64::from(CELLS / 2);
    [camera.x, camera.z].map(|along| (along / CELL).floor() as i64 - half)
}

impl Press {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let visibility = wgpu::ShaderStages::COMPUTE;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("press"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    visibility,
                    ..crate::layouts::uniform_entry(0, false, size_of::<Numbers>())
                },
                wgpu::BindGroupLayoutEntry {
                    visibility,
                    ..crate::layouts::picture_entry(1, EXACT)
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let of_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("press"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("press"),
            layout: Some(&of_layout),
            module: &module(gpu, &PRESS),
            entry_point: Some("press"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let map = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("pressed grass"),
                    size: wgpu::Extent3d {
                        width: CELLS,
                        height: CELLS,
                        depth_or_array_layers: 1,
                    },
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
                    ..TEXTURE
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        Self {
            layout,
            pipeline,
            numbers: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("press"),
                size: size_of::<Numbers>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            maps: [map(), map()],
            now: 0,
            corners: [None; 2],
            awake: 0.0,
            waited: 0.0,
        }
    }

    /// Whether anything is in the map or will be.
    pub fn is_awake(&self) -> bool {
        self.awake > 0.0
    }

    /// Goes on by a step.
    pub fn step(&mut self, work: &mut Work<'_, '_>, pushers: &[Pusher]) {
        let look = work.scene.look;
        let (gpu, camera) = (look.gpu, look.camera.position);
        let corner = corner_of(camera);
        let found = gather(pushers, camera, corner);
        self.awake = if found.is_empty() {
            self.awake - look.elapsed
        } else {
            AWAKE
        };
        if !self.is_awake() {
            self.corners = [None; 2];
            return;
        }
        if look.world_cut {
            self.corners = [None; 2];
        }
        let last = self.corners[self.now];
        let went = last.map(|last| [corner[0] - last[0], corner[1] - last[1]]);
        // a leap leaves nothing of the old map in the new one
        let went = went.filter(|went| went.iter().all(|cells| cells.abs() < i64::from(CELLS)));
        let [x, z] = went.unwrap_or([0; 2]).map(|cells| cells as f32);
        self.waited += look.elapsed;
        let up = if self.waited < UP {
            0.0
        } else {
            std::mem::take(&mut self.waited)
        };
        let mut numbers = Numbers {
            map: Vec4::new(CELL as f32, x, z, if went.is_some() { 1.0 } else { 0.0 }),
            left: Vec4::new(
                (-look.elapsed / LEAN).exp(),
                (-up / PRESSED).exp(),
                look.frame.time.rem_euclid(600.0) as f32,
                found.len() as f32,
            ),
            pushers: [PusherData::default(); MOST],
        };
        for (place, pusher) in numbers.pushers.iter_mut().zip(found) {
            *place = pusher;
        }
        gpu.queue
            .write_buffer(&self.numbers, 0, bytemuck::bytes_of(&numbers));
        let next = 1 - self.now;
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("press"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.numbers.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.maps[self.now]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.maps[next]),
                },
            ],
        });
        let mut pass = work.encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("press"),
            ..wgpu::ComputePassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(CELLS.div_ceil(8), CELLS.div_ceil(8), 1);
        self.now = next;
        self.corners[next] = Some(corner);
        if went.is_none() {
            self.corners[1 - next] = None;
        }
    }

    /// The map of now and that of the last frame.
    pub fn maps(&self) -> [&wgpu::TextureView; 2] {
        [&self.maps[self.now], &self.maps[1 - self.now]]
    }

    /// Where both lie around a camera: the corner along x and z, 1 over the side, 1 when there is something in it.
    pub fn places(&self, camera: DVec3) -> [Vec4; 2] {
        [self.now, 1 - self.now].map(|index| match self.corners[index] {
            Some([x, z]) => Vec4::new(
                (x as f64 * CELL - camera.x) as f32,
                (z as f64 * CELL - camera.z) as f32,
                1.0 / (f64::from(CELLS) * CELL) as f32,
                1.0,
            ),
            None => Vec4::ZERO,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn train(x: f64, speed: f32) -> Pusher {
        Pusher {
            centre: DVec3::new(x, 2.5, 0.0),
            rotation: DQuat::IDENTITY,
            half: Vec3::new(1.5, 2.0, 10.0),
            velocity: Vec3::Z * speed,
            weight: 0.0,
        }
    }

    #[test]
    fn a_fast_train_drags_more_air_along() {
        let camera = DVec3::new(100_000.3, 2.0, -5.0);
        let corner = corner_of(camera);
        let near = |speed| gather(&[train(100_003.0, speed)], camera, corner)[0];
        let (slow, fast) = (near(5.0), near(40.0));
        assert!(slow.ahead.w < 0.05 && fast.ahead.w > 1.0);
        assert!(
            (fast.middle.x - 34.75).abs() < 0.3 && (fast.middle.y - 37.0).abs() < 0.3,
            "{}",
            fast.middle
        );
        assert_eq!((fast.middle.z, fast.middle.w), (0.5, 10.0));
        assert_eq!(fast.moves, Vec4::new(0.0, 1.0, 0.0, 0.0));
    }

    #[test]
    fn the_nearest_are_taken_and_nonsense_is_not() {
        let mut many: Vec<Pusher> = (0..100).rev().map(|x| train(f64::from(x) * 0.3, 1.0)).collect();
        many.push(train(900.0, 1.0));
        many.push(train(f64::NAN, 1.0));
        let found = gather(&many, DVec3::ZERO, corner_of(DVec3::ZERO));
        assert_eq!(found.len(), MOST);
        assert!((found[0].middle.x - 32.0).abs() < 1e-3);
        assert!(gather(&[train(900.0, 1.0)], DVec3::ZERO, [0; 2]).is_empty());
    }

    #[test]
    fn the_map_goes_with_the_camera_in_whole_cells() {
        assert_eq!(corner_of(DVec3::new(0.1, 0.0, -0.1)), [-128, -129]);
        assert_eq!(
            corner_of(DVec3::new(0.24, 0.0, 0.0)),
            corner_of(DVec3::new(0.01, 0.0, 0.2))
        );
    }

    #[test]
    fn the_numbers_are_those_of_the_shader() {
        assert_eq!(
            super::super::tests::struct_size(&PRESS, "Pressing"),
            size_of::<Numbers>()
        );
    }
}
