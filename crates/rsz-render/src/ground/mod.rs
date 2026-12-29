// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground and on things: snow with the marks of wheels and feet, puddles, ice, and the water of lakes and rivers.
//!
//! There is a plain cover by the weather alone, and plain water (`shaders/ground/plain.wgsl`, `water.wgsl`). For more the surfaces ask
//! `surface.wgsl` and `lake.wgsl` there once [`Switches`] `GROUND` or `LAKE` is on. The folder's README tells how it works.

mod map;
mod marks;
mod sheet;
#[cfg(test)]
mod tests;

use bytemuck::Zeroable;
use glam::{DVec3, Vec2, Vec4};

use crate::effects::slots::{Slot, Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Scene, Setup, Slots, Switches, Work};
use crate::frame::Weather;
use crate::gpu::Gpu;
use crate::lights::LampData;
use crate::pipelines::Calm;
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use crate::shadows::ShadowMap;

use map::GroundMap;
use marks::Marks;
pub use marks::{Mark, MarkKind};
use sheet::Sheet;

/// What lies on the ground and on things.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundSettings {
    /// Snow, puddles and ice go by a map of the ground around the camera: none under roofs, by the shape of the ground, with marks.
    /// Without it they are the same everywhere.
    pub cover: bool,
    /// Texels along the map, 128 to 1024.
    pub map_size: u32,
    /// Metres of a texel, 0.25 to 2.
    pub map_texel: f32,
    /// Deep snow has a surface of its own, which buries sleepers and grass.
    pub drifts: bool,
    /// Texels along the picture of the marks around the camera, 256 to 4096. 0: there are no marks.
    pub marks_size: u32,
    /// Metres of a texel of it, 0.01 to 0.2.
    pub marks_texel: f32,
    /// Marks remembered, the last ones.
    pub marks_kept: usize,
    /// Steps of the search for the bottom of a mark, 0 to 32. 0: marks are flat, with light and shade.
    pub marks_relief: u32,
    /// The crystals of dry snow glint.
    pub glints: bool,
    /// Drops of rain draw rings in puddles.
    pub rings: bool,
    /// Lakes and rivers have a depth, waves and foam at the bank.
    pub lakes: bool,
    /// Their bottom is seen bent by the waves and in the colour of the water.
    pub lake_bend: bool,
}

impl GroundSettings {
    /// Nothing but the plain cover and the plain water.
    pub fn nothing() -> Self {
        Self::of(Quality::Low)
    }

    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let high = Self {
            cover: true,
            map_size: 640,
            map_texel: 0.5,
            drifts: true,
            marks_size: 2048,
            marks_texel: 0.03,
            marks_kept: 32_768,
            marks_relief: 10,
            glints: true,
            rings: true,
            lakes: true,
            lake_bend: true,
        };
        match quality {
            Quality::Low => Self {
                cover: false,
                map_size: 256,
                map_texel: 1.0,
                drifts: false,
                marks_size: 0,
                marks_kept: 0,
                marks_relief: 0,
                glints: false,
                rings: false,
                lakes: false,
                lake_bend: false,
                ..high
            },
            Quality::Medium => Self {
                map_size: 256,
                map_texel: 1.0,
                marks_size: 1024,
                marks_texel: 0.05,
                marks_kept: 16_384,
                marks_relief: 0,
                glints: false,
                lake_bend: false,
                ..high
            },
            Quality::High => high,
            Quality::Ultra => Self {
                map_size: 1024,
                marks_size: 4096,
                marks_texel: 0.02,
                marks_kept: 65_536,
                marks_relief: 20,
                ..high
            },
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(mut self) -> Self {
        let otherwise = Self::default();
        let finite = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        // the kernels work on squares of 8 texels, the blocks of the surface on 64
        self.map_size = self.map_size.clamp(128, 1024).next_multiple_of(64);
        self.map_texel = finite(self.map_texel, otherwise.map_texel).clamp(0.25, 2.0);
        if self.marks_size > 0 {
            self.marks_size = self.marks_size.clamp(256, 4096);
        }
        self.marks_texel = finite(self.marks_texel, otherwise.marks_texel).clamp(0.01, 0.2);
        self.marks_kept = self.marks_kept.min(1 << 18);
        self.marks_relief = self.marks_relief.min(32);
        self
    }
}

impl Default for GroundSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// The snow lying, as the simulation has it: the fields of `rsz_weather::SnowCover`. Winds are along `x` and `z` of the world, towards
/// where they blow, metres a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snow {
    /// Over open level ground, metres.
    pub depth: f32,
    /// Share of it which is loose, 0 to 1: new dry snow 1, old, wet or crusted 0.
    pub fresh: f32,
    /// 0 powder, 1 slush.
    pub wetness: f32,
    /// How far the wind has worked it into drifts, 0 to 1.
    pub drift: f32,
    /// The wind which made them.
    pub drift_wind: Vec2,
    /// How much of it the wind carries along the ground now, 0 to 1.
    pub blowing: f32,
    /// How much is stuck to walls and poles turned to the wind, 0 to 1.
    pub plaster: f32,
    /// The wind which stuck it there.
    pub plaster_wind: Vec2,
    /// Snow brought onto a cleared place since the start, metres. It never falls: marks fill by what it grows.
    pub brought: f64,
}

impl Default for Snow {
    fn default() -> Self {
        Self {
            depth: 0.0,
            fresh: 1.0,
            wetness: 0.0,
            drift: 0.0,
            drift_wind: Vec2::new(0.0, 6.0),
            blowing: 0.0,
            plaster: 0.0,
            plaster_wind: Vec2::new(0.0, 6.0),
            brought: 0.0,
        }
    }
}

impl Snow {
    /// By the share of the ground which is covered, for who knows nothing else.
    fn of_cover(cover: f32) -> Self {
        Self {
            depth: 0.12 * cover.powf(1.5),
            fresh: 0.7,
            ..Self::default()
        }
    }

    fn checked(self) -> Self {
        let share = |value: f32| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let wind = |wind: Vec2| {
            if wind.is_finite() {
                wind.clamp_length_max(60.0)
            } else {
                Vec2::ZERO
            }
        };
        Self {
            depth: if self.depth.is_finite() {
                self.depth.clamp(0.0, 5.0)
            } else {
                0.0
            },
            fresh: share(self.fresh),
            wetness: share(self.wetness),
            drift: share(self.drift),
            drift_wind: wind(self.drift_wind),
            blowing: share(self.blowing),
            plaster: share(self.plaster),
            plaster_wind: wind(self.plaster_wind),
            brought: if self.brought.is_finite() {
                self.brought.max(0.0)
            } else {
                0.0
            },
        }
    }
}

/// Water and ice on surfaces in the open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceWater {
    /// The film on them, 0 to 1: the water of `rsz_dynamics::weather::Railhead`. As it gets less, high spots dry first and hollows
    /// last.
    pub film: f32,
    /// How full the hollows of level ground are, 0 to 1. Puddles stay for hours after a rain which the film leaves in half of one.
    /// `None`: as much as the film.
    pub standing: Option<f32>,
    /// Glaze and frost, 0 to 1. Puddles are frozen from about a half on.
    pub ice: f32,
}

/// Lakes and rivers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lakes {
    /// How far they are frozen, 0 to 1: the banks first.
    pub ice: f32,
    /// Height of the waves; 1 is that of the material. `None`: by the wind of the weather.
    pub waves: Option<f32>,
}

impl Default for Lakes {
    fn default() -> Self {
        Self {
            ice: 0.0,
            waves: None,
        }
    }
}

/// A straight piece of a track or a road, which trains and ploughs keep clear of snow and where water runs off or stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// One end of its middle line, in the world: at the height of the heads of the rails, or of the road.
    pub from: DVec3,
    /// The other end.
    pub to: DVec3,
    /// Half of the width which is kept level, metres: 1.3 for a track of 1435 mm.
    pub half_width: f32,
    /// Whether rails lie on it.
    pub kind: WayKind,
    /// Snow which came onto the track since the last train cleared it, metres. Over 0.17 the rails are buried. `None`: it is
    /// clear.
    pub snow: Option<f32>,
}

/// Kinds of [`Way`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WayKind {
    /// A track. The snow lies up to 3 cm under the heads of the rails, which are clean, and water seeps into the ballast.
    Rails,
    /// A road: 3 cm of packed snow stay on it, and puddles stand on it more easily than on soil.
    Road,
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroundInput<'a> {
    /// The snow lying. `None`: by [`Weather::snow_cover`], and with the plain cover if there is no [`GroundInput::water`] either.
    pub snow: Option<Snow>,
    /// The water on surfaces. `None`: by [`Weather::wetness`], in the same way.
    pub water: Option<SurfaceWater>,
    /// Lakes and rivers.
    pub lakes: Lakes,
    /// Tracks and roads near the camera, at least 300 m around. They are looked at only when the map is made anew.
    pub ways: &'a [Way],
    /// Another number whenever `ways`, the snow on them, or the [`Scenery`](crate::Scenery) has changed. Without it the change is seen
    /// some seconds later.
    pub version: u64,
    /// Another number when only [`Way::snow`] changed, or the ways were cut into other pieces: then the scenery needn't be looked at anew.
    pub way_snow_version: u64,
    /// New marks in the snow since the last frame.
    pub marks: &'a [Mark],
}

/// `GroundData` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct GroundData {
    origin: Vec4,
    map: Vec4,
    snow: Vec4,
    drift: Vec4,
    wind: Vec4,
    plaster: Vec4,
    water: Vec4,
    marks: Vec4,
    marks_more: Vec4,
    lakes: Vec4,
    flags: [u32; 4],
}

const COVER: u32 = 1;
const LAKES: u32 = 2;
const GLINTS: u32 = 4;

/// The snow and the water of a frame, if the application says anything about them.
fn cover_of(input: &GroundInput<'_>, weather: &Weather<'_>) -> Option<(Snow, SurfaceWater)> {
    if input.snow.is_none() && input.water.is_none() {
        return None;
    }
    let share = |value: f32| {
        if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let snow = input
        .snow
        .unwrap_or_else(|| Snow::of_cover(share(weather.snow_cover)))
        .checked();
    let water = input.water.unwrap_or(SurfaceWater {
        film: weather.wetness,
        ..SurfaceWater::default()
    });
    let film = share(water.film);
    let water = SurfaceWater {
        film,
        standing: Some(water.standing.map_or(film, share)),
        ice: share(water.ice),
    };
    Some((snow, water))
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Ground {
    settings: Option<GroundSettings>,
    buffer: Option<wgpu::Buffer>,
    map: GroundMap,
    marks: Marks,
    sheet: Sheet,
}

impl Ground {
    /// What there is nothing of on the surfaces in a frame. `bare`: `ground_cover` and `plain_cover` of the shaders do nothing. `mild`: they do
    /// nothing with snow and ice.
    pub fn calm(&self, look: &Look<'_>) -> Calm {
        let (input, weather) = (&look.frame.ground, &look.frame.weather);
        let covers = self.settings.as_ref().is_some_and(|settings| settings.cover);
        match cover_of(input, weather).filter(|_| covers) {
            Some((snow, water)) => {
                let wet = water.film.max(water.standing.unwrap_or(0.0)).max(water.ice);
                let snowless = snow.depth <= 0.0005 && snow.plaster <= 0.01;
                let bare = snowless && wet <= 0.005;
                Calm {
                    bare,
                    mild: bare || snowless && water.ice <= 0.0,
                    ..Calm::default()
                }
            }
            // the plain cover is another program; of a number which is none the shaders get 0
            None => Calm {
                bare: !(weather.wetness > 0.01 || weather.snow_cover > 0.01),
                mild: true,
                ..Calm::default()
            },
        }
    }

    fn numbers(&self, look: &Look<'_>, settings: &GroundSettings) -> GroundData {
        let (frame, input) = (look.frame, &look.frame.ground);
        let mut data = GroundData::zeroed();
        let camera = look.camera.position;
        let wind = if frame.weather.wind.is_finite() {
            frame.weather.wind.clamp_length_max(40.0)
        } else {
            Vec2::ZERO
        };
        [data.origin, data.map] = map::numbers(self.map.cells().map(|(_, place)| place), camera, settings);
        if let Some((snow, water)) = cover_of(input, &frame.weather).filter(|_| settings.cover) {
            data.flags[0] |= COVER;
            let turned = |wind: Vec2| wind.normalize_or(Vec2::Y);
            data.snow = Vec4::new(snow.depth, snow.fresh, snow.wetness, 0.0);
            data.drift = turned(snow.drift_wind).extend(snow.drift).extend(0.0);
            data.wind = Vec4::new(wind.x, wind.y, snow.blowing, snow.plaster);
            data.plaster = turned(snow.plaster_wind).extend(0.0).extend(0.0);
            let rain = if settings.rings { frame.weather.rain } else { 0.0 };
            let rain = if rain.is_finite() {
                rain.clamp(0.0, 1.0)
            } else {
                0.0
            };
            data.water = Vec4::new(water.film, water.standing.unwrap_or(0.0), water.ice, rain);
            data.marks = self.marks.numbers(camera);
            data.marks_more = Vec4::new(settings.marks_texel, settings.marks_relief as f32, 0.0, 0.0);
            if settings.glints {
                data.flags[0] |= GLINTS;
            }
        }
        if settings.lakes {
            data.flags[0] |= LAKES;
            let ice = if input.lakes.ice.is_finite() {
                input.lakes.ice.clamp(0.0, 1.0)
            } else {
                0.0
            };
            // the waves of the materials are those of a light breeze
            let speed = wind.length();
            let waves = input.lakes.waves.unwrap_or((0.45 + speed * 0.11).min(2.0));
            let waves = if waves.is_finite() {
                waves.clamp(0.0, 4.0)
            } else {
                1.0
            };
            let foam = (0.25 + 0.07 * speed).min(1.0) * waves.min(1.0);
            data.lakes = Vec4::new(ice, waves, foam, if settings.lake_bend { 1.0 } else { 0.0 });
        }
        data
    }
}

impl Effect for Ground {
    fn name(&self) -> &'static str {
        "ground"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        let own = &settings.ground;
        if !gpu.takes_effects() {
            return Needs::default();
        }
        let mut switches = Switches::NONE;
        if own.cover {
            switches = switches | Switches::GROUND;
        }
        if own.lakes {
            switches = switches | Switches::LAKE;
        }
        Needs {
            depth: own.lakes,
            copy_for_water: own.lakes && own.lake_bend,
            switches,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let settings = &setup.settings.ground;
        self.map.set(setup, settings);
        self.marks.set(setup, settings);
        self.sheet.set(setup, settings);
        if !(settings.cover || settings.lakes) || !setup.gpu.takes_effects() {
            (self.settings, self.buffer) = (None, None);
            return;
        }
        self.settings = Some(settings.clone());
        if self.buffer.is_none() {
            self.buffer = Some(uniform_buffer::<GroundData>(setup.gpu, "ground"));
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        let covers = || cover_of(&look.frame.ground, &look.frame.weather).is_some();
        self.settings
            .as_ref()
            .is_some_and(|settings| settings.lakes || (settings.cover && covers()))
    }

    fn views(&mut self, look: &Look<'_>, _: &[LampData], views: &mut Vec<ShadowMap>) {
        if cover_of(&look.frame.ground, &look.frame.weather).is_some() {
            self.map.views(look, &look.frame.ground, views);
        } else {
            self.map.rest();
        }
    }

    fn again(&mut self, _: &Look<'_>, _: &[LampData]) {
        self.map.again();
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let Some(settings) = self.settings.clone() else {
            return;
        };
        let look = work.scene.look;
        let input = &look.frame.ground;
        self.sheet.rest();
        match cover_of(input, &look.frame.weather).filter(|_| settings.cover) {
            Some((snow, _)) => {
                let timers = work.timers;
                let mark = timers.start(work.encoder, "ground: map");
                self.map.work(work, &snow, input);
                timers.stop(work.encoder, mark);
                let mark = timers.start(work.encoder, "ground: marks");
                self.marks.work(work, &snow, input.marks);
                timers.stop(work.encoder, mark);
                if snow.depth > 0.02 {
                    self.sheet.prepare(look, self.map.cells(), &settings);
                }
            }
            None => self.marks.clear(),
        }
        if let Some(buffer) = &self.buffer {
            let data = self.numbers(look, &settings);
            look.gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&data));
        }
    }

    fn depth(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        sheet::draw(&self.sheet, scene, pass, true);
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(buffer) = &self.buffer {
            slots.uniform(Uniform::Ground, buffer);
        }
        if let Some((cells, _)) = self.map.cells() {
            slots.picture(Slot::GroundCells, cells);
        }
        if let Some(marks) = self.marks.picture() {
            slots.picture(Slot::GroundMaps, marks);
        }
    }

    fn opaque(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        sheet::draw(&self.sheet, scene, pass, false);
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[map::ABOVE, map::WAYS, map::DRIFTS, marks::MARKS, sheet::SHEET];
