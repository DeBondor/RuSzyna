// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the numbers of the fog and the weather of
// rendering/common/weatherstate.cpp
//! What all shaders of the scene get to know about a frame.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat3, Mat4, Vec3, Vec4};

use crate::camera::View;
use crate::frame::{Fog, Frame, Shelter, Weather};
use crate::shadows::ShadowMap;
use crate::sky::atmosphere::ClearSky;
use crate::sky::bodies::Bodies;
use crate::sky::light::SkyLight;

/// The same as `Frame` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct FrameData {
    pub clip: Mat4,
    pub steady_clip: Mat4,
    pub last_clip: Mat4,
    pub unclip: Mat4,
    pub view: Mat4,
    pub camera_move: Vec4,
    pub size: Vec4,
    pub time: Vec4,
    pub anchor: Vec4,
    pub key_direction: Vec4,
    pub key_colour: Vec4,
    pub ambient: [Vec4; 9],
    pub fog: Vec4,
    pub fog_more: Vec4,
    pub horizon: [Vec4; 16],
    pub sky_more: Vec4,
    pub night: Vec4,
    pub sun: Vec4,
    pub sun_disc: Vec4,
    pub moon: Vec4,
    pub moon_light: Vec4,
    pub discs: Vec4,
    pub clouds: Vec4,
    pub weather: Vec4,
    pub wind: Vec4,
    pub shade: Vec4,
    pub cascades: [Mat4; 4],
    pub cascade_far: Vec4,
    pub cascade_texel: Vec4,
    pub lamp_maps: [Mat4; 8],
    pub clusters: Vec4,
    pub flags: [u32; 4],
    pub misc: Vec4,
    pub equator: [Vec4; 3],
    pub shelters: [Mat4; 4],
    pub lens: Vec4,
    pub contact: [Vec4; 2],
    pub screen_white: [Vec4; 3],
}

pub(crate) const FLAG_REFLECTIONS: u32 = 1;
pub(crate) const FLAG_PARALLAX: u32 = 2;
pub(crate) const FLAG_CLOUDS: u32 = 4;
pub(crate) const FLAG_AUTO_EXPOSURE: u32 = 8;
pub(crate) const FLAG_SOFT_SHADOWS: u32 = 16;

/// The place of the camera is given within a box of this size which repeats, metres.
const ANCHOR: f64 = 1024.0;
/// The clouds repeat after this many metres: a whole number of times the size of both pictures they are made of.
const CLOUD_PERIOD: f64 = 207_000.0;
const HAZE_HEIGHT: f32 = 800.0;
/// The haze which is in the colours of the sky already.
const SKY_HAZE: f32 = 3.0 / 30_000.0;
/// Radius of the sun as it is seen, radians.
const SUN_RADIUS: f32 = 0.004_653;

/// From the world around the camera to a box, whose sides are at -1 and 1.
pub(crate) fn to_box(shelter: &Shelter, camera: DVec3) -> Mat4 {
    let half = shelter.half.max(Vec3::splat(0.01));
    let turn = Mat3::from_quat(shelter.rotation.normalize().as_quat()).transpose();
    let rows = |row: usize| turn.row(row) / half[row];
    let centre = (shelter.centre - camera).as_vec3();
    Mat4::from_cols_array_2d(&[0, 1, 2, 3].map(|row| {
        if row == 3 {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            rows(row).extend(-rows(row).dot(centre)).to_array()
        }
    }))
    .transpose()
}

impl FrameData {
    /// The view, now and in the last picture.
    pub fn look(&mut self, view: &View, last_clip: &Mat4, camera_move: Vec3, size: (u32, u32)) {
        self.clip = view.clip;
        self.steady_clip = view.steady_clip;
        self.last_clip = *last_clip;
        self.unclip = view.clip.inverse();
        self.view = view.view;
        self.camera_move = camera_move.extend(0.0);
        let (width, height) = (size.0 as f32, size.1 as f32);
        self.size = Vec4::new(width, height, 1.0 / width, 1.0 / height);
        let scale = view.projection.y_axis.y;
        self.lens = Vec4::new(scale, 2.0 / (scale * height), self.lens.z, view.curve);
    }

    /// The air, the clouds and what falls.
    pub fn weather(&mut self, frame: &Frame<'_>, camera: DVec3, cloud_drift: DVec3, reach: f32) {
        let anchor = DVec3::new(
            camera.x.rem_euclid(ANCHOR),
            camera.y.rem_euclid(ANCHOR),
            camera.z.rem_euclid(ANCHOR),
        );
        self.anchor = anchor
            .as_vec3()
            .extend(((camera.y - frame.fog.level) as f32).max(0.0));
        let Fog {
            visibility, ground, ..
        } = frame.fog;
        let sane = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        let haze = 3.0 / sane(visibility, 20_000.0).max(5.0);
        let (thick, rate, shift) = ground.map_or((0.0, 1.0, 0.0), |ground| {
            let thickness = sane(ground.thickness, 10.0).max(0.5);
            let extinction = (3.0 / sane(ground.visibility, 1000.0).max(2.0) - haze).max(0.0);
            (extinction, 1.0 / (0.25 * thickness), 0.75 * thickness)
        });
        self.fog = Vec4::new(haze, 1.0 / HAZE_HEIGHT, thick, rate);
        self.fog_more = Vec4::new(shift, (haze - SKY_HAZE).max(0.0), 0.6, 1.0);

        let Weather {
            rain,
            snow,
            wetness,
            snow_cover,
            wind,
            gusts: _,
            dry,
        } = frame.weather;
        let share = |value: f32| sane(value, 0.0).clamp(0.0, 1.0);
        self.weather = Vec4::new(share(rain), share(snow), share(wetness), share(snow_cover));
        let wind = if wind.is_finite() {
            wind.clamp_length_max(40.0)
        } else {
            glam::Vec2::ZERO
        };
        self.wind = Vec4::new(wind.x, wind.y, 0.0, reach);
        self.clouds.x = (camera.x + cloud_drift.x).rem_euclid(CLOUD_PERIOD) as f32;
        self.clouds.y = (camera.z + cloud_drift.z).rem_euclid(CLOUD_PERIOD) as f32;

        let mut count = 0;
        for shelter in dry
            .iter()
            .filter(|shelter| shelter.centre.is_finite() && shelter.rotation.is_finite())
        {
            let Some(place) = self.shelters.get_mut(count) else {
                break;
            };
            *place = to_box(shelter, camera);
            count += 1;
        }
        self.flags[2] = count as u32;
    }

    /// The light of the sky.
    pub fn sky(&mut self, light: &SkyLight, clear: &ClearSky, bodies: &Bodies, overcast: f32) {
        let up = |direction: Vec3| ((direction.y + 0.01) / 0.03).clamp(0.0, 1.0);
        self.key_direction = light.key_direction.extend(up(light.key_direction));
        self.key_colour = light.key_colour.extend(light.luminance);
        self.ambient = light.directional.map(|colour| colour.extend(0.0));
        self.ambient[0] = light.ambient.extend(0.0);
        self.horizon = light.horizon.map(|colour| colour.extend(0.0));
        let elevation = bodies.sun.elevation;
        let dusk = ((elevation + 12.0) / 9.0).clamp(0.0, 1.0);
        let stars = 1.0 - dusk * dusk * (3.0 - 2.0 * dusk);
        self.sky_more = Vec4::new(
            clear.asymmetry,
            bodies.moon.illumination,
            stars,
            light.sky_brightness,
        );
        self.night = light.night.extend(light.moonlit_sky);
        self.sun = bodies.sun.direction.extend(SUN_RADIUS);
        let covered = overcast.clamp(0.0, 1.0);
        self.sun_disc = light.sun_disc.extend(covered);
        self.moon = bodies.moon.direction.extend(bodies.moon.angular_radius);
        self.moon_light = crate::sky::discs::moon_light(bodies);
        self.discs = crate::sky::discs::shapes(bodies, SUN_RADIUS);
        self.clouds.z = light.sky_brightness * (1.0 - 0.4 * (overcast - 1.0).clamp(0.0, 1.0));
        self.equator = [
            bodies.equatorial.x_axis,
            bodies.equatorial.y_axis,
            bodies.equatorial.z_axis,
        ]
        .map(|axis| axis.extend(0.0));
    }

    /// The maps of the shadows: first those of the sun, then those of the lamps.
    pub fn shadows(&mut self, sun: &[ShadowMap], lamps: &[ShadowMap], size: u32) {
        for (index, map) in sun.iter().enumerate().take(4) {
            self.cascades[index] = map.lookup;
            self.cascade_far[index] = map.far * map.far;
            self.cascade_texel[index] = map.texel;
        }
        for (place, map) in self.lamp_maps.iter_mut().zip(lamps) {
            *place = map.lookup;
        }
        self.flags[1] = sun.len().min(4) as u32;
        self.flags[3] = self.flags[1];
        self.misc.y = size as f32;
        self.misc.z = 1.0 / size as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{GroundFog, Shelter};
    use glam::{DQuat, Vec4Swizzles};

    #[test]
    fn the_layout_is_that_of_the_shader() {
        let module = crate::shaders::parsed(&crate::shaders::SURFACE, true);
        let (_, frame) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("Frame"))
            .expect("the struct is there");
        let naga::TypeInner::Struct { members, span } = &frame.inner else {
            panic!("not a struct")
        };
        assert_eq!(*span as usize, size_of::<FrameData>());
        let offset = |name: &str| {
            members
                .iter()
                .find(|member| member.name.as_deref() == Some(name))
                .map(|member| member.offset as usize)
        };
        macro_rules! same {
            ($($name:ident)*) => {$(
                assert_eq!(offset(stringify!($name)), Some(std::mem::offset_of!(FrameData, $name)), stringify!($name));
            )*};
        }
        same!(clip steady_clip last_clip unclip view camera_move size time anchor key_direction key_colour ambient fog
            fog_more horizon sky_more night sun sun_disc moon clouds weather wind shade cascades cascade_far cascade_texel
            lamp_maps clusters flags misc equator shelters);
    }

    #[test]
    fn a_shelter_reaches_from_minus_one_to_one() {
        let camera = DVec3::new(50_000.0, 100.0, -20_000.0);
        let rotation = DQuat::from_rotation_y(0.5);
        let shelter = Shelter {
            centre: camera + DVec3::new(3.0, 1.0, -4.0),
            rotation,
            half: Vec3::new(1.5, 1.2, 8.0),
        };
        let dry = [shelter];
        let frame = Frame {
            weather: Weather {
                dry: &dry,
                ..Weather::default()
            },
            ..Frame::default()
        };
        let mut data = FrameData::zeroed();
        data.weather(&frame, camera, DVec3::ZERO, 20.0);
        let corner = shelter.centre + rotation * DVec3::new(1.5, -1.2, 8.0);
        let spot = data.shelters[0] * (corner - camera).as_vec3().extend(1.0);
        assert!((spot.xyz() - Vec3::new(1.0, -1.0, 1.0)).length() < 1e-4, "{spot}");
        assert_eq!(data.flags[2], 1);
    }

    #[test]
    fn nonsense_in_the_weather_does_no_harm() {
        let weather = Weather {
            rain: f32::NAN,
            wind: glam::Vec2::NAN,
            snow: 7.0,
            ..Weather::default()
        };
        let ground = Some(GroundFog {
            visibility: f32::NAN,
            thickness: 0.0,
        });
        let fog = Fog {
            visibility: 0.0,
            ground,
            level: 0.0,
        };
        let mut data = FrameData::zeroed();
        data.weather(
            &Frame {
                weather,
                fog,
                ..Frame::default()
            },
            DVec3::ZERO,
            DVec3::ZERO,
            20.0,
        );
        assert!(data.fog.is_finite() && data.fog_more.is_finite() && data.wind.is_finite());
        assert_eq!((data.weather.x, data.weather.y), (0.0, 1.0));
    }
}
