// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14weather.cpp,
// rendering/common/weatherstate.cpp
//! The fog in depth: a grid of cells in front of the camera, thin slices near it and thick ones far away.

use glam::{DVec3, Mat4, UVec4, Vec3, Vec4};

use crate::effects::Setup;
use crate::gpu::Gpu;
use crate::lights::LampData;
use crate::targets::{COLOUR, TEXTURE};
use crate::uniforms::FrameData;

use super::data::{AirData, Task};
use super::kernels::{Doing, INJECT, INTEGRATE, Tasked, Use, light};
use super::snow_map::SnowMap;
use super::{Dark, SkyVolumeSettings};

/// The first slice begins here, metres.
const NEAR: f32 = 0.5;
/// Added to a depth before its logarithm: `AIR_BIAS` in clouds.wgsl.
const BIAS: f32 = 10.0;
/// Size of the patches of the fog on the ground.
const PATCH: f64 = 300.0;
/// The patches drift with this share of the wind of the clouds.
const PATCH_DRIFT: f64 = 0.3;

#[derive(Debug)]
pub(super) struct Fog {
    cells: [u32; 3],
    distance: f32,
    inject: Tasked,
    integrate: Tasked,
    /// The cells of this frame and of the last one.
    made: [wgpu::TextureView; 2],
    current: usize,
    /// The last frame can be blended in.
    history: bool,
    /// What the scene reads.
    pub whole: wgpu::TextureView,
    /// In the place of the pictures of the dark places where there are none.
    open: wgpu::TextureView,
}

/// Two layers of a texel each.
fn no_layers(gpu: &Gpu) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        depth_or_array_layers: 2,
        ..wgpu::Extent3d::default()
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("no dark places"),
        size,
        format: COLOUR,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        ..TEXTURE
    });
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..wgpu::TextureViewDescriptor::default()
    })
}

/// The number of an index in the sequence of Halton.
fn halton(mut index: u32, base: u32) -> f32 {
    let (mut fraction, mut value) = (1.0, 0.0);
    while index > 0 {
        fraction /= base as f32;
        value += fraction * (index % base) as f32;
        index /= base;
    }
    value
}

/// Marks the lamps whose light isn't seen in the air: those which shine in one of the boxes the rain does not get into, for the air in a cab
/// is clear, and the headlights when the player wants no beams.
pub(super) fn indoors(data: &FrameData, lamps: &[LampData], beams: bool) -> [UVec4; 32] {
    let boxes = &data.shelters[..(data.flags[2] as usize).min(data.shelters.len())];
    let mut bits = [UVec4::ZERO; 32];
    if boxes.is_empty() && beams {
        return bits;
    }
    for (index, lamp) in lamps.iter().enumerate().take(32 * 128) {
        let place = lamp.place();
        let inside = |to_box: &Mat4| to_box.transform_point3(place).abs().max_element() < 1.0;
        if !beams && lamp.has_beam() || boxes.iter().any(inside) {
            bits[index / 128][index / 32 % 4] |= 1 << (index % 32);
        }
    }
    bits
}

/// What a frame gives to the fog.
pub(super) struct Now<'n> {
    pub task: Task,
    pub data: &'n FrameData,
    pub lamps: &'n [LampData],
    /// The beams of headlights are seen.
    pub beams: bool,
    pub number: u64,
    /// The last frame can't be blended in.
    pub cut: bool,
    pub pyramid: Option<&'n wgpu::TextureView>,
    /// The map of the shade of the clouds.
    pub shade: Option<&'n wgpu::TextureView>,
    /// The pictures of the dark places with their numbers.
    pub dark: Option<&'n Dark>,
    /// The snow trains threw up, with the box which is clear of it.
    pub snow: Option<(&'n SnowMap, Option<Mat4>)>,
    /// Where the camera is.
    pub camera: DVec3,
    /// Width of the picture the scene is drawn into.
    pub width: u32,
}

impl Fog {
    pub fn new(setup: &Setup<'_>) -> Self {
        let (gpu, layouts) = (setup.gpu, setup.layouts);
        let settings = &setup.settings.sky_volume;
        let cells = settings.fog_cells;
        let own = [
            Use::Flat,
            Use::Solid,
            Use::WriteSolid(COLOUR),
            Use::Layers,
            Use::Flat,
        ];
        Self {
            cells,
            distance: settings.fog_distance,
            inject: Tasked::new(gpu, layouts, &INJECT, "inject", &own),
            integrate: Tasked::new(gpu, layouts, &INTEGRATE, "integrate", &own[1..3]),
            made: Self::pictures(gpu, cells),
            current: 0,
            history: false,
            whole: Self::whole(gpu, cells),
            open: no_layers(gpu),
        }
    }

    fn pictures(gpu: &Gpu, cells: [u32; 3]) -> [wgpu::TextureView; 2] {
        ["cells of the fog", "last cells of the fog"].map(|label| light(gpu, label, cells, true))
    }

    /// One slice more: all of the fog without the clouds in it.
    fn whole(gpu: &Gpu, [x, y, z]: [u32; 3]) -> wgpu::TextureView {
        light(gpu, "fog in depth", [x, y, z + 1], true)
    }

    /// Other settings.
    pub fn set(&mut self, gpu: &Gpu, settings: &SkyVolumeSettings) {
        if self.cells != settings.fog_cells {
            self.cells = settings.fog_cells;
            self.made = Self::pictures(gpu, self.cells);
            self.whole = Self::whole(gpu, self.cells);
            self.history = false;
        }
        if self.distance != settings.fog_distance {
            self.distance = settings.fog_distance;
            self.history = false;
        }
    }

    /// Writes how the volume is laid out.
    pub fn describe(
        &self,
        air: &mut AirData,
        settings: &SkyVolumeSettings,
        camera: DVec3,
        carried: glam::DVec2,
        patchiness: f32,
    ) {
        let slices = self.cells[2] as f32;
        let scale = slices / ((self.distance + BIAS) / (NEAR + BIAS)).ln();
        air.fog = Vec4::new(1.0, NEAR, scale, slices);
        air.fog_more = Vec4::new(
            self.distance,
            patchiness,
            (1.0 / PATCH) as f32,
            settings.fog_lamps,
        );
        air.wind.w = f32::from(u8::from(settings.fog_smooth));
        let place = camera - DVec3::new(carried.x, 0.0, carried.y) * PATCH_DRIFT;
        let within = DVec3::new(
            place.x.rem_euclid(PATCH),
            place.y.rem_euclid(PATCH),
            place.z.rem_euclid(PATCH),
        );
        air.fog_place = within.as_vec3().extend(f32::from(u8::from(settings.fog_shadows)));
    }

    /// Nothing is worked out in this frame, and what is there will be old in the next.
    pub fn rest(&mut self) {
        self.history = false;
    }

    /// Fills the volume.
    pub fn work(&mut self, to: &mut Doing<'_, '_>, now: &Now<'_>, share: f32) {
        let [x, y, z] = self.cells;
        let blended = self.history && !now.cut;
        let mut task = now.task;
        task.size = UVec4::new(x, y, z, 0);
        let sample = (now.number % 64) as u32 + 1;
        task.share = if blended {
            Vec3::new(halton(sample, 3), halton(sample, 5), halton(sample, 2)).extend(share)
        } else {
            Vec4::ONE
        };
        task.dark = now.dark.map_or([Vec4::ZERO; 2], |dark| dark.numbers);
        if let Some((map, clear)) = now.snow {
            [task.snow_place, task.snow_more] = map.numbers(now.camera);
            task.snow_more.z = f32::from(u8::from(clear.is_some()));
            task.snow_clear = clear.unwrap_or_default();
        }
        task.indoors = indoors(now.data, now.lamps, now.beams);
        // the squares of the pyramid reach as far as the cells a pixel takes its fog from
        let reach = 3.5 * now.width as f32 / x as f32;
        let level = (reach.max(2.0).log2().ceil() as u32).saturating_sub(1);
        task.part.w = now.pyramid.map_or(0, |pyramid| {
            level.min(pyramid.texture().mip_level_count() - 1) + 1
        });
        let next = 1 - self.current;
        let shade = now.shade.unwrap_or(&to.noise.cover);
        self.inject.run(
            to,
            &task,
            now.pyramid,
            &[
                shade,
                &self.made[self.current],
                &self.made[next],
                now.dark.map_or(&self.open, |dark| &dark.maps),
                // never read without the numbers
                now.snow.map_or(&to.noise.cover, |(map, _)| &map.view),
            ],
            [x.div_ceil(4), y.div_ceil(4), z.div_ceil(4)],
        );
        self.integrate.run(
            to,
            &task,
            None,
            &[&self.made[next], &self.whole],
            [x.div_ceil(8), y.div_ceil(8), 1],
        );
        self.current = next;
        self.history = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::frame::{Frame, Lamp, LampShape, Shelter, Weather};
    use bytemuck::Zeroable;
    use glam::{DQuat, DVec3};

    #[test]
    fn the_sequence_fills_the_cell_evenly() {
        for base in [2, 3, 5] {
            let numbers: Vec<f32> = (1..=64).map(|index| halton(index, base)).collect();
            let mean = numbers.iter().sum::<f32>() / 64.0;
            assert!((mean - 0.5).abs() < 0.03, "{mean}");
            assert!(numbers.iter().all(|number| (0.0..1.0).contains(number)));
        }
    }

    #[test]
    fn lamps_in_a_cab_are_marked() {
        let camera = Camera::default();
        let lamp = |x: f64| {
            let lamp = Lamp {
                position: DVec3::new(x, 0.0, 0.0),
                ..Lamp::default()
            };
            LampData::of(&lamp, &camera).expect("a sound lamp")
        };
        let lamps: Vec<LampData> = (0..140).map(|index| lamp(f64::from(index))).collect();
        let dry = [Shelter {
            centre: DVec3::new(130.0, 0.0, 0.0),
            rotation: DQuat::IDENTITY,
            half: Vec3::splat(1.5),
        }];
        let mut data = FrameData::zeroed();
        assert_eq!(indoors(&data, &lamps, true), [UVec4::ZERO; 32]);
        let frame = Frame {
            weather: Weather {
                dry: &dry,
                ..Weather::default()
            },
            ..Frame::default()
        };
        data.weather(&frame, camera.position, DVec3::ZERO, 10.0);
        let marked = indoors(&data, &lamps, true);
        let is = |index: usize| marked[index / 128][index / 32 % 4] >> (index % 32) & 1 == 1;
        let found: Vec<usize> = (0..140).filter(|&index| is(index)).collect();
        assert_eq!(found, [129, 130, 131]);
    }

    #[test]
    fn headlights_are_marked_without_beams() {
        let lamp = |beam: f32| {
            let lamp = Lamp {
                shape: LampShape::Cone {
                    direction: Vec3::Z,
                    inner: 0.1,
                    outer: 0.2,
                },
                beam,
                ..Lamp::default()
            };
            LampData::of(&lamp, &Camera::default()).expect("a sound lamp")
        };
        let lamps = [lamp(1.0), lamp(0.0)];
        let data = FrameData::zeroed();
        assert_eq!(indoors(&data, &lamps, true)[0].x, 0);
        assert_eq!(indoors(&data, &lamps, false)[0].x, 1);
    }
}
