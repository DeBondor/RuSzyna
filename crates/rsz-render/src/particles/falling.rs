// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/gpuparticles.cpp (render_precipitation)
//! Rain and snow: drops and flakes in three boxes around the camera, and where they land.
//!
//! The boxes repeat along the axes of the world, so a drop needs no memory: its place follows from its number, how far the wind took them
//! all and how far they fell. What is over it is told by a picture of the scene taken from where the drops come from, so nothing falls
//! through roofs, bridges and tunnels, slanted rain comes in under the edge of a roof, and the drops splash where they land.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};

use super::ParticleSettings;
use crate::camera::Frustum;
use crate::effects::{Look, Setup, Work};
use crate::frame::Weather;
use crate::gpu::Gpu;
use crate::layouts::{OWN, uniform_entry};
use crate::pipelines::{Kind, Mix, make, module};
use crate::settings::Settings;
use crate::shaders::{Base, Program, wgsl};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{DEPTH, depth_attachment, picture};

pub(super) const RAIN: Program = Program {
    effects: &[wgsl!("particles/behind")],
    without: &[wgsl!("particles/nothing_behind")],
    ..Program::new(
        "rain",
        Base::Lit,
        &[wgsl!("particles/air"), wgsl!("particles/rain")],
    )
};

/// Sizes of the boxes, metres, and the shares of the drops in each.
const BOXES: [f64; 3] = [10.0, 24.0, 60.0];
const SHARES: [f32; 3] = [0.2, 0.35, 0.45];
/// How fast they fall, metres per second: rain, snow.
const FALL: [f64; 2] = [7.0, 1.1];
/// The share of the wind they drift with.
const WIND_SHARE: f64 = 0.5;
/// A camera faster than this from a frame to the next, metres per second, was moved, not driven.
const JUMP: f64 = 120.0;
/// The picture from above reaches so far to all sides of the camera, and so far up and down, metres.
const COVER: f32 = 36.0;
const COVER_UP: f32 = 150.0;
const COVER_DOWN: f32 = 60.0;
/// Frames after which it is taken again, for trains go by.
const COVER_AGE: u64 = 6;
/// The square of the splashes around the camera, metres.
const SPLASHES: f64 = 32.0;

/// `Fall` of `rain.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct FallData {
    /// Of rain, then of snow, for each box: how far the wind took them less where the camera is, within the box; how far they fell.
    offsets: [Vec4; 6],
    sizes: Vec4,
    /// First drops of the second and the third box, drops, splashes.
    counts: [u32; 4],
    /// Of the wind less that of the camera, metres per second; seconds.
    velocity: Vec4,
    /// From a place around the camera to the picture from above.
    cover: Mat4,
    /// The way of the drops, a metre of it, in the axes of the world, and how deep a metre of it goes in the picture; 0: there is none.
    way: Vec4,
    /// Place of the camera within the square of the splashes; its side.
    square: Vec4,
}

/// The picture of the scene from above.
#[derive(Debug)]
struct Cover {
    side: u32,
    view: wgpu::TextureView,
    /// How it was taken, and when.
    taken: Option<Taken>,
    /// It is being taken in this frame, in the list of this number.
    now: Option<(Taken, usize)>,
}

#[derive(Clone, Copy, Debug)]
struct Taken {
    camera: DVec3,
    /// Along `x` and `z` for each metre down.
    slant: Vec2,
    lookup: Mat4,
    number: u64,
}

/// Rain and snow.
#[derive(Debug)]
pub(super) struct Falling {
    drop: Option<wgpu::RenderPipeline>,
    splash: Option<wgpu::RenderPipeline>,
    layout: wgpu::BindGroupLayout,
    data: wgpu::Buffer,
    group: wgpu::BindGroup,
    no_cover: wgpu::TextureView,
    cover: Option<Cover>,
    /// How far the wind took the drops of each box, rain and snow alike, and how far each kind fell.
    drift: [DVec3; 3],
    fall: [[f64; 3]; 2],
    velocity: DVec3,
    camera: Option<DVec3>,
}

/// Drops and flakes in the air: none in dry weather, a few in a drizzle.
pub(super) fn drops(settings: &Settings, falling: f32) -> u32 {
    if falling > 0.0 {
        (settings.precipitation as f32 * settings.particles.drops * (0.15 + 0.85 * falling.min(1.0))) as u32
    } else {
        0
    }
}

/// How hard something falls, 0 to 1.
pub(super) fn strength(look: &Look<'_>) -> f32 {
    let weather = &look.frame.weather;
    weather.rain.max(weather.snow).clamp(0.0, 1.0)
}

/// The picture of what is over and around the camera, taken along the way of the drops: they stay at a point of it as they fall.
fn from_above(slant: Vec2, side: u32) -> ShadowMap {
    let depth = COVER_UP + COVER_DOWN;
    let clip = Mat4::from_cols(
        Vec4::new(1.0 / COVER, 0.0, 0.0, 0.0),
        Vec4::new(slant.x / COVER, slant.y / COVER, -1.0 / depth, 0.0),
        Vec4::new(0.0, 1.0 / COVER, 0.0, 0.0),
        Vec4::new(0.0, 0.0, COVER_UP / depth, 1.0),
    );
    let to_texture = Mat4::from_cols(
        Vec4::new(0.5, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -0.5, 0.0, 0.0),
        Vec4::Z,
        Vec4::new(0.5, 0.5, 0.0, 1.0),
    );
    ShadowMap {
        clip,
        lookup: to_texture * clip,
        volume: Frustum::of(&clip),
        texel: 2.0 * COVER / side as f32,
        least: 2.0 * COVER / side as f32 * crate::shadows::LEAST,
        far: COVER,
        casts: Casts::All,
    }
}

impl Falling {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rain"),
            entries: &[
                uniform_entry(0, false, size_of::<FallData>()),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let data = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rain"),
            size: size_of::<FallData>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let no_cover = picture(device, "no cover", (1, 1), DEPTH, 1);
        Self {
            drop: None,
            splash: None,
            group: group(gpu, &layout, &data, &no_cover),
            layout,
            data,
            no_cover,
            cover: None,
            drift: [DVec3::ZERO; 3],
            fall: [[0.0; 3]; 2],
            velocity: DVec3::ZERO,
            camera: None,
        }
    }

    pub fn shape(&mut self, setup: &Setup<'_>) {
        if !setup.anew && self.drop.is_some() {
            return;
        }
        let layout = setup.layouts.scene(setup.gpu, "rain", Some(&self.layout), false);
        let module = module(setup.gpu, &RAIN);
        let kind = Kind {
            vertex: "vs_drop",
            fragment: "fs_drop",
            ..Kind::sprite("drop", &layout, &module, Mix::Over)
        };
        self.drop = Some(make(&setup.gpu.device, setup.shape, &kind));
        let kind = Kind {
            label: "splash",
            vertex: "vs_splash",
            fragment: "fs_splash",
            ..kind
        };
        self.splash = Some(make(&setup.gpu.device, setup.shape, &kind));
    }

    /// Asks for the list of what is seen from above, if the picture is too old.
    pub fn view(&mut self, look: &Look<'_>, views: &mut Vec<ShadowMap>) {
        let side = look.settings.particles.cover;
        if side == 0 {
            if self.cover.take().is_some() {
                self.group = group(look.gpu, &self.layout, &self.data, &self.no_cover);
            }
            return;
        }
        if strength(look) <= 0.0 {
            // what is there is of no use when it rains again
            if let Some(cover) = &mut self.cover {
                (cover.taken, cover.now) = (None, None);
            }
            return;
        }
        if self.cover.as_ref().is_none_or(|cover| cover.side != side) {
            let view = picture(&look.gpu.device, "from above", (side, side), DEPTH, 1);
            self.group = group(look.gpu, &self.layout, &self.data, &view);
            self.cover = Some(Cover {
                side,
                view,
                taken: None,
                now: None,
            });
        }
        let Some(cover) = &mut self.cover else { return };
        cover.now = None;
        let weather = &look.frame.weather;
        let fall = if weather.rain >= weather.snow {
            FALL[0]
        } else {
            FALL[1]
        };
        let wind = sound(here(weather)) * WIND_SHARE as f32;
        // flakes in a storm fly nearly level: the picture leans by 45 degrees at most
        let slant = (wind / fall as f32).clamp_length_max(1.0);
        let camera = look.camera.position;
        let fresh = cover.taken.is_some_and(|taken| {
            !look.world_cut
                && look.number < taken.number + COVER_AGE
                && (camera - taken.camera).length() < f64::from(COVER) * 0.12
                && (slant - taken.slant).length() < 0.08
        });
        if !fresh {
            // the leaning would be steps when it follows every breath of the wind
            let slant = (slant * 16.0).round() / 16.0;
            let map = from_above(slant, side);
            let taken = Taken {
                camera,
                slant,
                lookup: map.lookup,
                number: look.number,
            };
            cover.now = Some((taken, views.len()));
            views.push(map);
        }
    }

    /// Moves all by the time of the frame, and takes the picture from above.
    pub fn prepare(&mut self, work: &mut Work<'_, '_>, settings: &ParticleSettings) {
        let look = work.scene.look;
        let weather = &look.frame.weather;
        let seconds = f64::from(look.elapsed);
        let camera = look.camera.position;
        let wind = sound(here(weather)).as_dvec2() * WIND_SHARE;
        let wind = DVec3::new(wind.x, 0.0, wind.y);
        if seconds > 0.0 {
            for (index, size) in BOXES.into_iter().enumerate() {
                self.drift[index] = (self.drift[index] + wind * seconds).rem_euclid(DVec3::splat(size));
                for (fall, speed) in self.fall.iter_mut().zip(FALL) {
                    // sixteen boxes: the paces of the drops are sixteenths of the common one
                    fall[index] = (fall[index] + speed * seconds).rem_euclid(16.0 * size);
                }
            }
            if let Some(last) = self.camera.filter(|_| !look.world_cut) {
                let velocity = (camera - last) / seconds;
                if velocity.length() < JUMP {
                    self.velocity = self.velocity.lerp(velocity, 1.0 - (-10.0 * seconds).exp());
                }
            } else {
                self.velocity = DVec3::ZERO;
            }
        }
        // of the other pictures of a frame each is seen from elsewhere, and no time goes by for them
        if seconds > 0.0 || self.camera.is_none() {
            self.camera = Some(camera);
        }

        if let Some(cover) = &mut self.cover
            && let Some((taken, list)) = cover.now.take()
            && list < work.scene.painter.lists.casters.len()
        {
            let mark = work.timers.start(work.encoder, "rain from above");
            {
                let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rain from above"),
                    depth_stencil_attachment: Some(depth_attachment(&cover.view, 1.0)),
                    ..wgpu::RenderPassDescriptor::default()
                });
                work.scene.bind(&mut pass);
                work.scene.painter.casters(&mut pass, list);
            }
            work.timers.stop(work.encoder, mark);
            cover.taken = Some(taken);
        }

        let count = drops(look.settings, strength(look));
        let taken = self.cover.as_ref().and_then(|cover| cover.taken);
        let splashes = if taken.is_some() && weather.rain > 0.0 {
            (settings.splashes as f32 * weather.rain.min(1.0)) as u32
        } else {
            0
        };
        let mut data = FallData {
            offsets: [Vec4::ZERO; 6],
            sizes: Vec3::from(BOXES.map(|size| size as f32)).extend(0.0),
            counts: [
                (count as f32 * SHARES[0]) as u32,
                (count as f32 * (SHARES[0] + SHARES[1])) as u32,
                count,
                splashes,
            ],
            velocity: (wind - self.velocity)
                .as_vec3()
                .extend(look.frame.time.rem_euclid(3600.0) as f32),
            cover: Mat4::IDENTITY,
            way: Vec4::ZERO,
            square: camera
                .rem_euclid(DVec3::splat(SPLASHES))
                .as_vec3()
                .extend(SPLASHES as f32),
        };
        for (index, size) in BOXES.into_iter().enumerate() {
            let size_of_box = DVec3::splat(size);
            let offset = (self.drift[index] - camera.rem_euclid(size_of_box)).rem_euclid(size_of_box);
            for (kind, fall) in self.fall.iter().enumerate() {
                data.offsets[kind * 3 + index] = offset.as_vec3().extend(fall[index] as f32);
            }
        }
        if let Some(taken) = taken {
            let way = Vec3::new(taken.slant.x, -1.0, taken.slant.y);
            data.cover = taken.lookup * Mat4::from_translation((camera - taken.camera).as_vec3());
            data.way = way.extend(1.0 / (COVER_UP + COVER_DOWN));
        }
        look.gpu
            .queue
            .write_buffer(&self.data, 0, bytemuck::bytes_of(&data));
    }

    pub fn draw(&self, look: &Look<'_>, pass: &mut wgpu::RenderPass<'_>) {
        let strength = strength(look);
        if strength <= 0.0 {
            return;
        }
        pass.set_bind_group(OWN, &self.group, &[]);
        let covered = self.cover.as_ref().is_some_and(|cover| cover.taken.is_some());
        let splashes = look.settings.particles.splashes as f32 * look.frame.weather.rain.clamp(0.0, 1.0);
        if let Some(pipeline) = self.splash.as_ref().filter(|_| covered && splashes >= 1.0) {
            pass.set_pipeline(pipeline);
            pass.draw(0..4, 0..splashes as u32);
        }
        if let Some(pipeline) = &self.drop {
            pass.set_pipeline(pipeline);
            pass.draw(0..4, 0..drops(look.settings, strength));
        }
    }
}

/// The wind at the camera: what falls there goes faster in the gust which bends the grass around.
fn here(weather: &Weather<'_>) -> Vec2 {
    weather.gusts.map_or(weather.wind, |gusts| gusts.here)
}

/// A wind one can reckon with.
pub(super) fn sound(wind: Vec2) -> Vec2 {
    if wind.is_finite() {
        wind.clamp_length_max(40.0)
    } else {
        Vec2::ZERO
    }
}

fn group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    data: &wgpu::Buffer,
    cover: &wgpu::TextureView,
) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rain"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: data.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(cover),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_stays_at_its_point_of_the_picture_from_above() {
        let slant = Vec2::new(0.4, -0.2);
        let map = from_above(slant, 512);
        let start = Vec3::new(5.0, 20.0, -7.0);
        let spot = |fallen: f32| {
            map.lookup
                .transform_point3(start + Vec3::new(slant.x, -1.0, slant.y) * fallen)
        };
        let (above, below) = (spot(0.0), spot(25.0));
        assert!(
            (above.truncate() - below.truncate()).length() < 1e-5,
            "{above} {below}"
        );
        assert!((below.z - above.z - 25.0 / (COVER_UP + COVER_DOWN)).abs() < 1e-5);
        assert!(above.cmpgt(Vec3::ZERO).all() && below.cmplt(Vec3::ONE).all());
        assert!(map.volume.sees(start, 0.1) && !map.volume.sees(Vec3::X * 60.0, 1.0));
    }

    #[test]
    fn it_rains_as_the_weather_says() {
        let settings = Settings {
            precipitation: 500,
            particles: ParticleSettings {
                drops: 2.0,
                ..ParticleSettings::default()
            },
            ..Settings::default()
        };
        let falling = |strength| drops(&settings, strength);
        assert_eq!((falling(0.0), falling(f32::NAN)), (0, 0));
        assert_eq!((falling(0.4), falling(7.0)), (490, 1000));
        assert_eq!(sound(Vec2::new(f32::NAN, 1.0)), Vec2::ZERO);
        assert!((SHARES.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }
}
