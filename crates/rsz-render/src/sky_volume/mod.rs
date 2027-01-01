// SPDX-License-Identifier: MPL-2.0
//! Clouds, fog and shafts of light in depth.
//!
//! Clouds are layers with a height, a depth and a cover, out of noises made in code: the view marches through them, they shade the
//! land, and the map of the sky for reflections has them too. The air in front of the camera is a grid of cells which know how dense it
//! is and how much light of the sky, the sun and the lamps it sends to the camera; everything seen through it asks for the way to
//! itself. Both blend the last frames in. What is not switched on, or not there for a card with few textures, is as in the
//! plain sky: flat clouds, a formula for the fog, and beams drawn over the picture.

mod beams;
mod clouds;
mod data;
mod fog;
mod kernels;
mod layers;
mod made;
mod noise;
mod snow_haze;
mod snow_map;

use glam::{DVec2, Vec2, Vec3, Vec4};

use crate::effects::slots::{Slot, Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Setup, Slots, Steps, Switches, Work};
use crate::frame::Shelter;
use crate::gpu::Gpu;
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use crate::uniforms::to_box;

pub(crate) use beams::beams;
pub use layers::{CloudLayer, CloudShape, MOST_LAYERS, layers_of};
pub use snow_haze::{SnowHaze, Stir};

use beams::Beams;
use clouds::Clouds;
use data::{AirData, Task};
use fog::Fog;
use kernels::Doing;
use layers::{Sky, number};
use made::Made;
use noise::Noise;
use snow_map::SnowMap;

/// The clouds, the fog and the shafts of light in depth.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyVolumeSettings {
    /// The layers of [`SkyVolumeInput::clouds`] are drawn in depth. [`Settings::clouds`] has to be on as well.
    pub clouds: bool,
    /// The clouds are drawn at 1 / this of the size of the picture, 1 to 8.
    pub cloud_divisor: u32,
    /// Samples along a ray through a layer at most, 8 to 256.
    pub cloud_steps: u32,
    /// Samples from each of them towards the sun, 1 to 16.
    pub cloud_light_steps: u32,
    /// Small billows and torn edges.
    pub cloud_detail: bool,
    /// One pixel in four is worked out in a frame, each in its turn.
    pub cloud_interleave: bool,
    /// Clouds farther away are not drawn, metres.
    pub cloud_distance: f32,
    /// Side of the map of the shade of the clouds, texels. 0: they cast none.
    pub cloud_shade: u32,
    /// The part of the land the map holds, metres. Farther away the shade is that of an average sky.
    pub cloud_shade_range: f32,
    /// The fog is worked out in depth, with shafts of light and the light of lamps in it.
    pub fog: bool,
    /// Its cells across the picture, up, and away from the camera.
    pub fog_cells: [u32; 3],
    /// Distance the last cells end at, metres. Farther away there is a formula.
    pub fog_distance: f32,
    /// How brightly lamps shine in the fog; 0: not at all.
    pub fog_lamps: f32,
    /// Things cast shadows of the sun into the fog.
    pub fog_shadows: bool,
    /// Tunnels, bridges and halls keep the light of the sky and of the sun from the fog in them, as far as
    /// [`DarkPlaces`](crate::lamps::DarkPlaces) are worked out.
    pub fog_dark: bool,
    /// Share of a new frame in the fog, 0.02 to 1: the less, the smoother and the slower.
    pub fog_share: f32,
    /// The fog of a pixel is smoothed over the cells around, against steps in shafts of light.
    pub fog_smooth: bool,
    /// Side of the map of the snow trains leave in the air, which the fog has in it, texels; 0: none. It is 768 m wide.
    pub snow_haze: u32,
}

impl SkyVolumeSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let high = Self {
            clouds: true,
            cloud_divisor: 2,
            cloud_steps: 64,
            cloud_light_steps: 4,
            cloud_detail: true,
            cloud_interleave: true,
            cloud_distance: 40_000.0,
            cloud_shade: 512,
            cloud_shade_range: 16_000.0,
            fog: true,
            fog_cells: [160, 90, 64],
            fog_distance: 1500.0,
            fog_lamps: 1.0,
            fog_shadows: true,
            fog_dark: true,
            fog_share: 0.1,
            fog_smooth: true,
            snow_haze: 256,
        };
        match quality {
            Quality::Low => Self {
                clouds: false,
                fog: false,
                cloud_divisor: 4,
                cloud_steps: 32,
                cloud_light_steps: 3,
                cloud_detail: false,
                cloud_shade: 256,
                fog_cells: [80, 45, 48],
                fog_smooth: false,
                ..high
            },
            Quality::Medium => Self {
                cloud_divisor: 4,
                cloud_steps: 32,
                cloud_light_steps: 3,
                cloud_shade: 256,
                fog_cells: [112, 63, 48],
                ..high
            },
            Quality::High => high,
            Quality::Ultra => Self {
                cloud_steps: 96,
                cloud_light_steps: 6,
                cloud_shade: 1024,
                fog_cells: [240, 135, 128],
                ..high
            },
        }
    }

    /// None of it: flat clouds and the formula for the fog.
    pub fn nothing() -> Self {
        Self {
            clouds: false,
            fog: false,
            ..Self::of(Quality::Low)
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        let [x, y, z] = self.fog_cells;
        Self {
            cloud_divisor: self.cloud_divisor.clamp(1, 8),
            cloud_steps: self.cloud_steps.clamp(8, 256),
            cloud_light_steps: self.cloud_light_steps.clamp(1, 16),
            cloud_distance: number(self.cloud_distance, 40_000.0, 1000.0, 200_000.0),
            cloud_shade: self.cloud_shade.min(2048),
            cloud_shade_range: number(self.cloud_shade_range, 16_000.0, 1000.0, 100_000.0),
            fog_cells: [x.clamp(8, 480), y.clamp(8, 270), z.clamp(8, 255)],
            fog_distance: number(self.fog_distance, 1500.0, 50.0, 10_000.0),
            fog_lamps: number(self.fog_lamps, 1.0, 0.0, 100.0),
            fog_share: number(self.fog_share, 0.1, 0.02, 1.0),
            snow_haze: if self.snow_haze == 0 {
                0
            } else {
                self.snow_haze.clamp(64, 1024)
            },
            ..self
        }
    }
}

impl Default for SkyVolumeSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about them in a frame. The fog itself is in [`Frame::fog`](crate::Frame::fog).
#[derive(Clone, Copy, Debug, Default)]
pub struct SkyVolumeInput<'a> {
    /// The layers of clouds, at most [`MOST_LAYERS`]. Without any the sky has the flat clouds of
    /// [`Sky::overcast`](crate::Sky::overcast), which should fit the layers in any case: the light of the scene goes by it.
    pub clouds: &'a [CloudLayer],
    /// The wind at the clouds, metres per second, along `x` and `z` of the world.
    pub wind: Vec2,
    /// How far it has carried them, metres. A layer with its base at `b` goes `1 + b / 8000` times as far.
    pub carried: DVec2,
    /// Gives the clouds other shapes.
    pub seed: u32,
    /// How patchy the fog on the ground is, 0 to 1.
    pub patchiness: f32,
    /// Dust in the boxes of [`Weather::dry`](crate::frame::Weather::dry), which shows the sun coming in through windows: the share of
    /// the light it sends aside in a metre, 0 to 1. A cab has 0.005, an old hall 0.03.
    pub dust: f32,
    /// The snow trains threw up.
    pub snow: Option<&'a SnowHaze>,
    /// The air in this box is clear of it: the vehicle the camera is in.
    pub snow_clear: Option<Shelter>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct SkyVolume {
    beams: Option<Beams>,
    noise: Option<Noise>,
    clouds: Option<Clouds>,
    fog: Option<Fog>,
    /// Made when the first snow flies.
    snow: Option<SnowMap>,
    buffer: Option<wgpu::Buffer>,
    /// Of this frame.
    air: AirData,
    /// Which pictures the scene gets now: those for the map of the sky, or those of the view.
    bound: Bound,
    /// There is something in the air which is worth its depth.
    thick: bool,
    /// The dark places around the camera, of this frame.
    pub dark: Option<Dark>,
    /// The views the clouds and the fog were made for last.
    clouds_made: Option<Made>,
    fog_made: Option<Made>,
}

/// What the lamps know of the places the light of the sky does not reach, for the air in them.
#[derive(Clone, Debug)]
pub(crate) struct Dark {
    pub maps: wgpu::TextureView,
    /// `dark_origin` and `dark_height` of the shaders.
    pub numbers: [Vec4; 2],
}

/// The numbers for [`Look::spares`] of the clouds, of the fog, and of the maps around the camera.
const TURNS: [u64; 3] = [2, 4, 5];

/// How far one sees in air which is not worth its depth: its haze is even, and the formula gives the same light. Between the two it stays as
/// it was, metres.
const CLEAR: [f32; 2] = [9_500.0, 11_500.0];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Bound {
    #[default]
    Around,
    View,
}

/// Which of them are switched on.
fn wanted(gpu: &Gpu, settings: &Settings) -> (bool, bool) {
    let volume = &settings.sky_volume;
    let takes = gpu.takes_effects();
    (takes && settings.clouds && volume.clouds, takes && volume.fog)
}

impl SkyVolume {
    /// Decides whether the clouds and the fog of the view are those of an earlier frame, and tells the shaders where to look for them then.
    fn keep_made(&mut self, look: &Look<'_>) {
        let wind = look.frame.sky_volume.wind;
        let wind = if wind.is_finite() { wind } else { Vec2::ZERO };
        if let Some(made) = &mut self.clouds_made {
            made.blown += Vec3::new(wind.x, 0.0, wind.y) * look.went;
        }
        let there = self.clouds.as_ref().is_some_and(|clouds| clouds.view().is_some());
        let holds = |made: &Made, turn| !broken(look) && made.holds(look, turn);
        let clouds = self.clouds_made.filter(|made| there && holds(made, TURNS[0]));
        if let Some(made) = clouds.filter(|_| self.air.camera.z > 0.0) {
            (self.air.clouds_view, self.air.clouds_since) = made.since(look);
        }
        let fog = self.fog_made.filter(|made| holds(made, TURNS[1]));
        if let Some(made) = fog.filter(|_| self.air.fog.x > 0.5) {
            (self.air.fog_view, self.air.fog_since) = made.since(look);
        }
    }

    /// Whether the air is thick enough to be worked out cell by cell: haze, fog, rain, beams of headlights, or dust in a hall.
    fn is_thick(&self, look: &Look<'_>, data: &crate::uniforms::FrameData) -> bool {
        let (frame, input) = (look.frame, &look.frame.sky_volume);
        let least = CLEAR[usize::from(self.thick)];
        let sees = if frame.fog.visibility.is_finite() {
            frame.fog.visibility
        } else {
            20_000.0
        };
        // beams fill `clouds.w`
        sees < least
            || self.snow_there().is_some()
            || frame.fog.ground.is_some()
            || frame.weather.rain.max(frame.weather.snow) > 0.0
            || (input.dust > 0.0 && !frame.weather.dry.is_empty())
            || (data.clouds.w > 0.0 && data.key_colour.w < 0.5)
    }

    /// The map of the snow in the air, if there is any on it.
    fn snow_there(&self) -> Option<&SnowMap> {
        self.snow.as_ref().filter(|map| map.is_there())
    }

    /// Goes on to the snow in the air of a frame.
    fn follow_snow(&mut self, look: &Look<'_>) {
        let side = look.settings.sky_volume.snow_haze;
        let haze = look
            .frame
            .sky_volume
            .snow
            .filter(|_| side > 0 && self.fog.is_some());
        let Some(haze) = haze else {
            self.snow = None;
            return;
        };
        if haze.is_empty() && self.snow_there().is_none() {
            return;
        }
        if self.snow.as_ref().is_some_and(|map| map.side() != side) {
            self.snow = None;
        }
        // where the fog leaves 2 % of the light nothing is seen
        let fog = look.frame.fog.visibility;
        let sight = f64::from(look.settings.sky_volume.fog_distance.min(if fog > 0.0 {
            2.0 * fog
        } else {
            f32::MAX
        }));
        let map = self.snow.get_or_insert_with(|| SnowMap::new(look.gpu, side));
        map.update(look.gpu, haze, look.camera.position, sight);
    }

    /// What the shaders get to know in this frame, but for the place of the map of the shade.
    fn describe(&self, look: &Look<'_>, covered: f32) -> AirData {
        let mut air = AirData::default();
        let input = &look.frame.sky_volume;
        let settings = &look.settings.sky_volume;
        let camera = look.camera.position;
        let height = (camera.y - look.frame.fog.level) as f32;
        let carried = finite(input.carried);
        air.camera.x = height;
        if self.clouds.is_some() {
            let sky = Sky {
                camera,
                wind: if input.wind.is_finite() {
                    input.wind.try_normalize().unwrap_or(Vec2::X)
                } else {
                    Vec2::X
                },
                carried,
                seed: input.seed,
                time: if look.frame.time.is_finite() {
                    look.frame.time
                } else {
                    0.0
                },
            };
            let (layers, average) = layers::fill(input.clouds, &sky);
            if !layers.is_empty() {
                air.camera.y = layers.len() as f32;
                air.camera.z = 1.0;
                let reach = settings.fog_distance;
                let near = |layer: &data::LayerData| {
                    let (base, top) = (
                        layer.heights.x - layer.heights.z,
                        layer.heights.y + layer.heights.w,
                    );
                    layer.more.x < 0.5 && base < height + reach && top > height - reach
                };
                air.camera.w = f32::from(u8::from(layers.iter().any(near)));
                air.wind = Vec4::new(sky.wind.x, sky.wind.y, 1.0, 0.0);
                // the sun of the frame is dimmed by the cover: `sun_share` in sky/light.rs
                air.shade = Vec4::new(average, 1.0 / (1.0 - 0.95 * covered.clamp(0.0, 1.0)), 0.0, 0.0);
                for (to, layer) in air.layers.iter_mut().zip(layers) {
                    *to = layer;
                }
            }
        }
        if let Some(fog) = self.fog.as_ref().filter(|_| self.thick || air.camera.w > 0.0) {
            air.shade.z = number(input.dust, 0.0, 0.0, 1.0);
            let patchiness = number(input.patchiness, 0.0, 0.0, 1.0);
            fog.describe(&mut air, settings, camera, carried, patchiness);
        }
        air
    }

    /// What all tasks of a frame have in common.
    fn task(&self, look: &Look<'_>) -> Task {
        let settings = &look.settings.sky_volume;
        Task {
            air: self.air,
            rays: look.view.steady_clip.inverse(),
            quality: Vec4::new(
                settings.cloud_steps as f32,
                settings.cloud_light_steps as f32,
                settings.cloud_distance,
                f32::from(u8::from(settings.cloud_detail)),
            ),
            // the pyramid of this frame, or of the last one
            hidden: if look.shape.early_depth {
                look.view.clip
            } else {
                look.last_clip
            },
            ..Task::default()
        }
    }
}

fn finite(value: DVec2) -> DVec2 {
    if value.is_finite() { value } else { DVec2::ZERO }
}

/// The frame can't be blended with the last one.
fn broken(look: &Look<'_>) -> bool {
    look.cut || look.moved.length() > 50.0
}

/// The middle of the view was in the outer half of the last one, or not in it.
fn turned(look: &Look<'_>) -> bool {
    let ahead = (look.camera.rotation * glam::DVec3::NEG_Z).as_vec3();
    let clip = look.last_clip * ahead.extend(0.0);
    clip.w <= 0.0 || clip.x.abs().max(clip.y.abs()) > 0.5 * clip.w
}

impl Effect for SkyVolume {
    fn name(&self) -> &'static str {
        "sky volume"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        let (clouds, fog) = wanted(gpu, settings);
        let mut switches = Switches::NONE;
        if clouds {
            switches = switches | Switches::CLOUDS | Switches::CLOUD_SHADE;
        }
        if fog {
            switches = switches | Switches::AIR;
        }
        Needs {
            // the beams of the lamps end at what stands in them, wires too
            all_moves: settings.beams && !fog,
            switches,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let gpu = setup.gpu;
        (self.clouds_made, self.fog_made) = (None, None);
        let settings = &setup.settings.sky_volume;
        let (clouds, fog) = wanted(gpu, setup.settings);
        // the fog in depth has the beams in it
        if !setup.settings.beams || fog {
            self.beams = None;
        } else if self.beams.is_none() {
            self.beams = Some(Beams::new(gpu, setup.layouts));
        }
        if !clouds && !fog {
            self.noise = None;
            self.buffer = None;
        } else if self.noise.is_none() {
            self.noise = Some(Noise::new(gpu));
            self.buffer = Some(uniform_buffer::<AirData>(gpu, "clouds and fog"));
        }
        if !clouds {
            self.clouds = None;
        } else {
            let clouds = self.clouds.get_or_insert_with(|| Clouds::new(setup));
            clouds.shade.set(gpu, settings.cloud_shade);
        }
        if !fog {
            self.fog = None;
        } else {
            self.fog.get_or_insert_with(|| Fog::new(setup)).set(gpu, settings);
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        let clouds = self.clouds.is_some() && !look.frame.sky_volume.clouds.is_empty();
        self.beams.is_some() || self.fog.is_some() || clouds
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        self.bound = Bound::Around;
        self.follow_snow(look);
        self.thick = self.is_thick(look, work.scene.data);
        self.air = self.describe(look, work.scene.data.sun_disc.w);
        self.keep_made(look);
        let task = self.task(look);
        let settings = &look.settings.sky_volume;
        let (Some(noise), Some(buffer)) = (&self.noise, &self.buffer) else {
            return;
        };
        if let Some(clouds) = &mut self.clouds {
            if self.air.camera.z > 0.0 {
                let data = work.scene.data;
                let sun = data.key_direction.truncate();
                let lit = data.key_direction.w > 0.0 && data.key_colour.truncate().max_element() > 0.0;
                let above = clouds::Above {
                    sun,
                    camera: look.camera.position,
                    carried: finite(look.frame.sky_volume.carried),
                    range: settings.cloud_shade_range,
                    cut: broken(look),
                };
                let shades = settings.cloud_shade > 0 && lit && sun.y > 0.02;
                // a frame goes on with a part of both maps, but no more often than sixty times a second
                let there = clouds.shade.there(&above).filter(|_| shades);
                let waits = look.spares(TURNS[2])
                    && there.is_some() == shades
                    && (clouds.has_map() || !look.settings.reflections);
                if waits {
                    self.air.shade_place = there.unwrap_or(Vec4::ZERO);
                } else {
                    let mark = work.timers.start(work.encoder, "clouds: shade and map");
                    let mut pass = compute(work.encoder, "shade of the clouds");
                    let mut to = Doing {
                        gpu: look.gpu,
                        noise,
                        frame: &work.scene.group,
                        pass: &mut pass,
                    };
                    if shades {
                        self.air.shade_place = clouds.shade.work(&mut to, &task, &above);
                    }
                    if look.settings.reflections {
                        clouds.look_around(&mut to, task, look.cut);
                    }
                    drop(pass);
                    work.timers.stop(work.encoder, mark);
                }
            } else {
                clouds.forget();
                self.clouds_made = None;
            }
        }
        look.gpu
            .queue
            .write_buffer(buffer, 0, bytemuck::bytes_of(&self.air));
    }

    fn before_opaque(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let task = self.task(look);
        let settings = &look.settings.sky_volume;
        self.bound = Bound::View;
        let Some(noise) = &self.noise else { return };
        let pyramid = work.kept.pyramids()[0].map(|pyramid| &pyramid.whole);
        let cut = broken(look);
        let is_new = |since: Vec4| since.w < 0.5;
        let draws_clouds = self.air.camera.z > 0.0 && is_new(self.air.clouds_since);
        if let Some(clouds) = self.clouds.as_mut().filter(|_| draws_clouds) {
            let made = Made::after(self.clouds_made.as_ref(), look);
            let scale = look.settings.render_scale;
            let part = |side: u32| ((side as f32 * scale).round() as u32).max(1);
            let now = clouds::Now {
                task: Task {
                    last: self.clouds_made.map_or(made.back(look), |last| last.back(look)),
                    ..task
                },
                number: made.round,
                cut,
                turned: turned(look),
                pyramid,
                // not the size the scene is drawn at, which may change in every frame
                shown: (part(look.shown.0), part(look.shown.1)),
            };
            let mark = work.timers.start(work.encoder, "clouds: view");
            let mut pass = compute(work.encoder, "clouds");
            let mut to = Doing {
                gpu: look.gpu,
                noise,
                frame: &work.scene.group,
                pass: &mut pass,
            };
            clouds.look(&mut to, &now, settings);
            drop(pass);
            self.clouds_made = Some(made);
            work.timers.stop(work.encoder, mark);
        }
        if self.air.fog.x < 0.5
            && let Some(fog) = &mut self.fog
        {
            fog.rest();
            self.fog_made = None;
        } else if let Some(fog) = self.fog.as_mut().filter(|_| is_new(self.air.fog_since)) {
            let made = Made::after(self.fog_made.as_ref(), look);
            let shaded = self.air.shade_place.w > 0.0;
            let now = fog::Now {
                task: Task {
                    last: self.fog_made.map_or(made.back(look), |last| last.back(look)),
                    ..task
                },
                data: work.scene.data,
                lamps: work.scene.lamps(),
                beams: look.settings.beams,
                number: made.round,
                cut,
                pyramid,
                shade: self
                    .clouds
                    .as_ref()
                    .filter(|_| shaded)
                    .map(|clouds| clouds.shade.map()),
                dark: self.dark.as_ref().filter(|_| settings.fog_dark),
                snow: self.snow.as_ref().filter(|map| map.is_there()).map(|map| {
                    let clear = look.frame.sky_volume.snow_clear;
                    (map, clear.map(|clear| to_box(&clear, look.camera.position)))
                }),
                camera: look.camera.position,
                width: look.drawn.0,
            };
            let mark = work.timers.start(work.encoder, "fog in depth");
            let mut pass = compute(work.encoder, "fog in depth");
            let mut to = Doing {
                gpu: look.gpu,
                noise,
                frame: &work.scene.group,
                pass: &mut pass,
            };
            fog.work(&mut to, &now, settings.fog_share);
            drop(pass);
            self.fog_made = Some(made);
            work.timers.stop(work.encoder, mark);
        }
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(buffer) = &self.buffer {
            slots.uniform(Uniform::SkyVolume, buffer);
        }
        if let Some(clouds) = self.clouds.as_ref().filter(|_| self.air.camera.z > 0.0) {
            slots.picture(Slot::CloudShade, clouds.shade.map());
            match self.bound {
                Bound::Around => slots.picture(Slot::Clouds, &clouds.map),
                Bound::View => {
                    if let Some(view) = clouds.view() {
                        slots.picture(Slot::Clouds, view);
                    }
                }
            }
        }
        // while the map of the sky is drawn the volume is that of the last frame
        let there = self.bound == Bound::View && self.air.fog.x > 0.5;
        if let Some(fog) = self.fog.as_ref().filter(|_| there) {
            slots.picture(Slot::Air, &fog.whole);
        }
    }

    fn before_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        if let Some(beams) = self.beams.as_ref().filter(|_| work.scene.data.clouds.w > 0.0) {
            beams.draw(work, picture.now());
        }
    }
}

fn compute<'e>(encoder: &'e mut wgpu::CommandEncoder, label: &str) -> wgpu::ComputePass<'e> {
    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some(label),
        ..wgpu::ComputePassDescriptor::default()
    })
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[
    beams::BEAM,
    noise::NOISE,
    kernels::MARCH,
    kernels::BLEND,
    kernels::SHADE,
    kernels::INJECT,
    kernels::INTEGRATE,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_levels_do_not_do_less() {
        let levels =
            [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra].map(SkyVolumeSettings::of);
        assert!(!levels[0].clouds && !levels[0].fog);
        for pair in levels.windows(2) {
            assert!(pair[0].cloud_divisor >= pair[1].cloud_divisor);
            assert!(pair[0].cloud_steps <= pair[1].cloud_steps);
            assert!(pair[0].cloud_shade <= pair[1].cloud_shade);
            let cells = |level: &SkyVolumeSettings| level.fog_cells.iter().product::<u32>();
            assert!(cells(&pair[0]) <= cells(&pair[1]));
        }
        for level in levels {
            assert_eq!(level.clone().checked(), level, "the levels are in range");
        }
    }

    #[test]
    fn nonsense_is_brought_into_range() {
        let checked = SkyVolumeSettings {
            cloud_divisor: 0,
            cloud_steps: 1 << 30,
            fog_cells: [0, 1 << 30, 5000],
            fog_distance: f32::NAN,
            fog_share: -1.0,
            ..SkyVolumeSettings::default()
        }
        .checked();
        assert_eq!((checked.cloud_divisor, checked.cloud_steps), (1, 256));
        assert_eq!(checked.fog_cells, [8, 270, 255]);
        assert_eq!((checked.fog_distance, checked.fog_share), (1500.0, 0.02));
    }
}
