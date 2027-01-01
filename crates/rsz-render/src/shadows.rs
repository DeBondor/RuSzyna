// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/shadowcascades.cpp in what it does, written anew
//! The maps of the shadows: where each looks and what may cast a shadow into it.

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};

use crate::camera::{Camera, Frustum};
use crate::effects::Look;
use crate::lights::LampData;
use crate::settings::Settings;

/// Things so far before a map towards the sun still cast shadows into it, metres.
const BEFORE: f32 = 600.0;

/// Which things a map takes, where one is kept from frame to frame and only a part of it is drawn anew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Casts {
    /// Everything.
    #[default]
    All,
    /// The [`Scenery`](crate::Scenery) alone, which never moves.
    Still,
    /// The same seen from above, to find what keeps the snow and the rain off: generated trees are there with a level of their own, whatever
    /// the distance.
    Above,
    /// The same without generated trees, to find what keeps the light of the sky off. Light comes through a crown; taken for a roof with walls,
    /// as the original does, it makes the trunk and the leaves about it black by day.
    Roofs,
    /// Everything else: the things of the frame and the people.
    Moving,
    /// What is inside of a vehicle or a house ([`Surrounding::Inside`](crate::frame::Surrounding::Inside)).
    Inside,
    /// Nothing: it is still there from the frame before.
    Nothing,
}

impl Casts {
    /// Whether the map is of the shadows of a light, and not of what is over or around a place.
    pub fn is_of_light(self) -> bool {
        matches!(self, Casts::All | Casts::Still | Casts::Moving)
    }

    /// Whether a thing goes into the map.
    pub fn take(self, still: bool, inside: bool) -> bool {
        match self {
            Casts::All => true,
            Casts::Still | Casts::Above | Casts::Roofs => still,
            Casts::Moving => !still,
            Casts::Inside => inside,
            Casts::Nothing => false,
        }
    }
}

/// The maps of the sun from this one on are drawn in every second frame, and of fast frames in fewer still, for most of what they show is far
/// away.
pub(crate) const FAR_MAPS: usize = 2;
/// But only while the frames follow each other as fast as that, seconds: else the shadow of a fast train would tremble.
const FAST: f32 = 1.0 / 50.0;
/// How much the way to the sun and the way the camera looks may change until a map comes again.
const TURNED: [f32; 2] = [1e-3, 0.03];

/// What a frame drew the maps of the sun for.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drawn {
    /// Number of the frame.
    pub number: u64,
    pub sun: Vec3,
    /// The way the camera looks.
    pub ahead: Vec3,
}

/// Leaves the far maps of the sun as they were in the last frame, but for the one whose turn it is. `last` are its maps as they
/// are read from the place of the camera now.
pub(crate) fn keep_far(
    maps: &mut [ShadowMap],
    last: &[ShadowMap],
    (now, then): (Drawn, Drawn),
    look: &Look<'_>,
) {
    let turns = look.frames_between(1).max(2);
    if look.pace < FAST {
        keep_some(maps, last, (now, then), turns);
    }
}

/// `turns`: frames until a map comes again.
fn keep_some(maps: &mut [ShadowMap], last: &[ShadowMap], (now, then): (Drawn, Drawn), turns: u64) {
    let near = |a: Vec3, b: Vec3, most: f32| a.distance(b) <= most / turns as f32;
    let follows = now.number == then.number + 1
        && maps.len() == last.len()
        && near(now.sun, then.sun, TURNED[0])
        && near(now.ahead, then.ahead, TURNED[1]);
    if !follows {
        return;
    }
    for (index, (map, last)) in maps.iter_mut().zip(last).enumerate().skip(FAR_MAPS) {
        let comes = (now.number + index as u64).is_multiple_of(turns);
        if !comes && map.far == last.far && map.texel == last.texel {
            *map = ShadowMap {
                casts: Casts::Nothing,
                ..*last
            };
        }
    }
}

/// A map of shadows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowMap {
    /// From a place around the camera to the map as it is drawn.
    pub clip: Mat4,
    /// The same to where it is read: `x` and `y` from 0 to 1.
    pub lookup: Mat4,
    /// What may cast shadows into it.
    pub volume: Frustum,
    /// Metres of a texel, at the end of the reach of a lamp.
    pub texel: f32,
    /// What has a smaller radius than this casts no shadow into it, metres.
    pub least: f32,
    /// The map is used up to this distance from the camera.
    pub far: f32,
    /// Which things are drawn into it.
    pub casts: Casts,
}

/// The radius, in texels of a map, a thing needs for its shadow to be seen in it.
pub(crate) const LEAST: f32 = 0.7;

/// From the clip space to a texture.
fn to_texture() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(0.5, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -0.5, 0.0, 0.0),
        Vec4::Z,
        Vec4::new(0.5, 0.5, 0.0, 1.0),
    )
}

/// Distances the maps of the sun end at: half way between even steps and steps of an even ratio.
pub(crate) fn distances(count: u32, near: f32, far: f32) -> Vec<f32> {
    (1..=count)
        .map(|index| {
            let share = index as f32 / count as f32;
            let ratio = near * (far / near).powf(share);
            let even = near + (far - near) * share;
            ratio + (even - ratio) * 0.15
        })
        .collect()
}

/// The maps of the sun. `around`: for all directions and not for what the camera sees alone, which makes them coarser.
pub(crate) fn cascades(
    camera: &Camera,
    aspect: f32,
    sun: Vec3,
    settings: &Settings,
    around: bool,
) -> Vec<ShadowMap> {
    let Some(sun) = sun.try_normalize() else {
        return Vec::new();
    };
    if sun.y <= 0.0 {
        return Vec::new();
    }
    let height = (camera.fov * 0.5).tan();
    // the corner farthest from the way the camera looks
    let corner = (Vec2::new(height * aspect, height) + camera.shift.abs())
        .length()
        .atan();
    let ahead = (camera.rotation * DVec3::NEG_Z).as_vec3();
    // the axes of the map don't depend on the camera, or the shadows would crawl when it turns
    let side = if sun.y > 0.999 { Vec3::X } else { Vec3::Y };
    let right = side.cross(sun).normalize();
    let up = sun.cross(right);
    let count = settings.shadow_cascades;
    distances(count, 6.0, settings.shadow_distance.max(7.0))
        .into_iter()
        .map(|far| {
            // the smallest ball around everything seen up to that distance
            let (along, radius) = if around {
                (0.0, far)
            } else if corner < std::f32::consts::FRAC_PI_4 {
                let half = far / (2.0 * corner.cos());
                (half, half)
            } else {
                (far * corner.cos(), far * corner.sin())
            };
            // steps, so that the size doesn't change with a tiny change of the angle of view
            let radius = (radius * 16.0).ceil() / 16.0;
            let texel = 2.0 * radius / settings.shadow_size as f32;
            let centre = snapped(camera.position, ahead * along, [right, up], texel);
            let depth = BEFORE + 2.0 * radius;
            let rows = [
                (right / radius).extend(-right.dot(centre) / radius),
                (up / radius).extend(-up.dot(centre) / radius),
                // 0 towards the sun, 1 at the far side
                (-sun / depth).extend((sun.dot(centre) + BEFORE + radius) / depth),
                Vec4::W,
            ];
            let clip = Mat4::from_cols_array_2d(&rows.map(|row| row.to_array())).transpose();
            ShadowMap {
                clip,
                lookup: to_texture() * clip,
                volume: Frustum::of(&clip),
                texel,
                least: texel * settings.look.small_casters.max(LEAST),
                far,
                casts: Casts::All,
            }
        })
        .collect()
}

/// The middle of a map moved to the grid of its texels, which lies still in the world.
fn snapped(camera: DVec3, offset: Vec3, axes: [Vec3; 2], texel: f32) -> Vec3 {
    let place = camera + offset.as_dvec3();
    let texel = f64::from(texel);
    let mut centre = offset;
    for axis in axes {
        let along = place.dot(axis.as_dvec3());
        let step = (along / texel).round() * texel - along;
        centre += axis * step as f32;
    }
    centre
}

/// Things in the light of a lamp farther away than this throw no shadows one sees, metres: in the dark, and by day.
const LAMP_SHADOWS: [f32; 2] = [250.0, 60.0];
/// It is day above this brightness ([`SkyLight::luminance`](crate::sky::light::SkyLight::luminance)).
const DAY: f32 = 0.5;

/// Whether one can see shadows in the light of a lamp which shines in a cone. Each map takes the card as long as one of the sun, and the
/// headlights of a train far away would have two of them, at noon too.
pub(crate) fn of_lamp_show(lamp: &LampData, view: &Frustum, luminance: f32) -> bool {
    let range = lamp.range().min(300.0);
    // a ball around the cone; around a wide one it is that of the whole lamp
    let half = range * 0.5;
    let cos = lamp.cone[0];
    let (ahead, radius) = if cos * cos > 0.5 {
        (half, half / (cos * cos))
    } else {
        (0.0, range)
    };
    let centre = lamp.place() + lamp.direction() * ahead;
    let farthest = LAMP_SHADOWS[usize::from(luminance > DAY)];
    centre.length() - radius < farthest && view.sees(centre, radius)
}

/// The map of a lamp at `place` which shines in a cone.
pub(crate) fn of_lamp(
    place: Vec3,
    direction: Vec3,
    cos_outer: f32,
    range: f32,
    size: u32,
) -> Option<ShadowMap> {
    let direction = direction.try_normalize()?;
    let outer = cos_outer.clamp(-1.0, 1.0).acos().min(80_f32.to_radians());
    let height = outer.tan().max(0.01) * 1.02;
    let (near, far) = (0.25_f32.min(range * 0.1), range.max(1.0));
    let side = if direction.y.abs() > 0.99 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let right = direction.cross(side).normalize();
    let up = right.cross(direction);
    let row = |axis: Vec3| axis.extend(-axis.dot(place)).to_array();
    let view =
        Mat4::from_cols_array_2d(&[row(right), row(up), row(-direction), [0.0, 0.0, 0.0, 1.0]]).transpose();
    let projection = Mat4::from_cols(
        Vec4::new(1.0 / height, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / height, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    );
    let clip = projection * view;
    let texel = 2.0 * height * far / size as f32;
    Some(ShadowMap {
        clip,
        lookup: to_texture() * clip,
        volume: Frustum::of(&clip),
        texel,
        least: texel * LEAST,
        far,
        casts: Casts::All,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DQuat, Vec3Swizzles, Vec4Swizzles};

    fn settings() -> Settings {
        Settings {
            shadow_size: 1024,
            shadow_cascades: 3,
            shadow_distance: 300.0,
            ..Settings::default()
        }
    }

    #[test]
    fn each_map_holds_all_that_is_seen_up_to_its_end() {
        let sun = Vec3::new(0.4, 0.6, -0.3);
        for (fov, aspect) in [(0.8, 1.78), (1.5, 2.4), (0.2, 1.0)] {
            let camera = Camera {
                fov,
                rotation: DQuat::from_rotation_y(0.7),
                ..Camera::default()
            };
            let maps = cascades(&camera, aspect, sun, &settings(), false);
            assert_eq!(maps.len(), 3);
            let view = crate::camera::View::new(&camera, aspect, glam::Vec2::ZERO);
            for map in &maps {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 0.0)] {
                    let ray = view.clip.inverse() * Vec4::new(x, y, 1.0, 1.0);
                    let place = (ray.xyz() / ray.w).normalize() * map.far * 0.98;
                    let spot = map.lookup.transform_point3(place);
                    assert!(
                        spot.cmpge(Vec3::ZERO).all() && spot.cmple(Vec3::ONE).all(),
                        "{fov} {place}: {spot}"
                    );
                    assert!(map.volume.sees(place, 0.1));
                    assert!(
                        map.volume.sees(place + sun.normalize() * 200.0, 0.1),
                        "towards the sun things cast shadows"
                    );
                    assert!(
                        !map.volume.sees(place - sun.normalize() * 5000.0, 0.1),
                        "behind it they do not"
                    );
                }
            }
        }
    }

    #[test]
    fn the_grid_of_the_texels_stands_still_when_the_camera_moves() {
        let sun = Vec3::new(0.4, 0.6, -0.3);
        let settings = settings();
        let thing = DVec3::new(50_012.3, 1.0, -30_005.7);
        let texel_of = |camera: DVec3| {
            let camera = Camera {
                position: camera,
                ..Camera::default()
            };
            let map = cascades(&camera, 1.5, sun, &settings, false)[0];
            let spot = map.lookup.transform_point3((thing - camera.position).as_vec3());
            spot.xy() * settings.shadow_size as f32
        };
        let first = texel_of(DVec3::new(50_000.0, 2.0, -30_000.0));
        for step in 1..20 {
            let moved = texel_of(DVec3::new(50_000.0 + f64::from(step) * 0.0137, 2.0, -30_000.0));
            let shift = moved - first;
            assert!((shift - shift.round()).abs().max_element() < 0.01, "{shift}");
        }
    }

    #[test]
    fn small_things_cast_no_shadow_when_the_player_wants_so() {
        let of = |small_casters| {
            let mut settings = settings();
            settings.look.small_casters = small_casters;
            cascades(&Camera::default(), 1.5, Vec3::Y, &settings, false)
        };
        for (usual, wished) in of(0.0).iter().zip(of(4.0)) {
            assert!((usual.least - usual.texel * 0.7).abs() < 1e-6);
            assert!((wished.least - wished.texel * 4.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_lamp_sees_along_its_way() {
        let map = of_lamp(Vec3::ZERO, Vec3::Z, 0.9, 100.0, 1024).expect("a direction");
        let spot = map.lookup * Vec4::new(0.0, 0.0, 50.0, 1.0);
        let place = spot.xyz() / spot.w;
        assert!(
            (place.x - 0.5).abs() < 1e-5 && (0.9..1.0).contains(&place.z),
            "{place}"
        );
        assert!(map.volume.sees(Vec3::Z * 50.0, 0.1) && !map.volume.sees(Vec3::Z * -5.0, 0.1));
        assert!(of_lamp(Vec3::ZERO, Vec3::ZERO, 0.9, 100.0, 1024).is_none());
        assert!(cascades(&Camera::default(), 1.0, Vec3::NEG_Y, &settings(), false).is_empty());
    }

    #[test]
    fn the_maps_get_larger_with_the_distance() {
        let distances = distances(4, 6.0, 600.0);
        assert!(
            distances.windows(2).all(|pair| pair[1] > 1.5 * pair[0]),
            "{distances:?}"
        );
        assert!((distances[3] - 600.0).abs() < 0.01);
    }

    #[test]
    fn the_far_maps_take_turns_while_the_frames_are_fast() {
        let camera = Camera::default();
        let settings = Settings::of(crate::Quality::High);
        let sun = Vec3::new(0.3, 0.8, 0.2).normalize();
        let last = cascades(&camera, 1.6, sun, &settings, false);
        assert_eq!(last.len(), 4);
        let drawn = |number, ahead| Drawn { number, sun, ahead };
        let kept = |now: Drawn, then: Drawn, turns| {
            let mut maps = last.clone();
            keep_some(&mut maps, &last, (now, then), turns);
            maps.iter()
                .map(|map| map.casts == Casts::Nothing)
                .collect::<Vec<_>>()
        };
        let ahead = Vec3::NEG_Z;
        assert_eq!(
            kept(drawn(8, ahead), drawn(7, ahead), 2),
            [false, false, false, true]
        );
        assert_eq!(
            kept(drawn(9, ahead), drawn(8, ahead), 2),
            [false, false, true, false]
        );
        // of very fast frames most have none of them
        let of_five = |index: usize| {
            (10..15)
                .filter(|&n| !kept(drawn(n, ahead), drawn(n - 1, ahead), 5)[index])
                .count()
        };
        assert_eq!([0, 1, 2, 3].map(of_five), [5, 5, 1, 1]);
        // one after a gap, and one after a turn of five degrees are drawn whole
        let whole = [false; 4];
        assert_eq!(kept(drawn(8, ahead), drawn(5, ahead), 2), whole);
        let turned = glam::Quat::from_rotation_y(5_f32.to_radians()) * ahead;
        assert_eq!(kept(drawn(8, turned), drawn(7, ahead), 2), whole);
    }

    #[test]
    fn only_lamps_whose_shadows_are_seen_get_a_map() {
        let camera = Camera::default();
        let view = crate::camera::View::new(&camera, 1.6, Vec2::ZERO).frustum();
        let shows = |place: DVec3, direction: Vec3, luminance| {
            let lamp = crate::frame::Lamp::headlight(camera.position + place, direction, Vec3::ONE, 1.0);
            let lamp = LampData::of(&lamp, &camera).expect("it shines");
            of_lamp_show(&lamp, &view, luminance)
        };
        let (night, noon) = (0.1, 1.2);
        let ahead = Vec3::NEG_Z;
        // that of one's own train, by day too, for there are tunnels
        assert!(shows(DVec3::new(0.0, 0.0, -3.0), ahead, noon));
        assert!(shows(DVec3::new(0.0, 0.0, -300.0), -ahead, night));
        assert!(!shows(DVec3::new(0.0, 0.0, -500.0), ahead, noon));
        // far away, and one behind the camera which shines the other way
        assert!(!shows(DVec3::new(0.0, 0.0, -900.0), ahead, night));
        assert!(!shows(DVec3::new(0.0, 0.0, 60.0), -ahead, night));
    }
}
