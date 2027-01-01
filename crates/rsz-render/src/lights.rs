// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/locallights.cpp, rendering/common/scenewalk.cpp,
// shaders/ogl46/light_cluster.comp
//! Many small lights: which of them are lit, and which of them light which part of the view.

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec2, Vec3};

use crate::camera::Camera;
use crate::frame::{Lamp, LampShape};
use crate::lamps::LampEffectInput;
use crate::mesh::ModelLamp;

/// Parts the view is cut into along the picture, up and away.
pub(crate) const CLUSTERS: [usize; 3] = [16, 9, 24];
/// Lamps of a cluster.
const MOST: usize = 64;
/// The first slice ends here, the last begins there, metres.
const NEAR: f32 = 1.5;
const FAR: f32 = 1200.0;
/// Light weaker than this isn't worth it.
const LEAST: f32 = 0.01;
/// How much stronger than the numbers in the models the light points shine on their surroundings.
const POINT_STRENGTH: f32 = 10.0;
const POINT_RANGE: f32 = 60.0;
/// In the place of the number of the map of a lamp in whose light nothing casts shadows. -1 is one without a map.
pub(crate) const UNSHADED: f32 = -2.0;

/// A lamp as the shader takes it, its place from the camera.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct LampData {
    pub place_range: [f32; 4],
    pub colour_radius: [f32; 4],
    pub direction_kind: [f32; 4],
    pub cone: [f32; 4],
}

/// A point of light seen by itself.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GlowData {
    pub place_size: [f32; 4],
    pub colour: [f32; 4],
}

impl GlowData {
    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
}

/// The lamps of a cab may be let into its walls so deep, metres.
const WALL: f32 = 0.3;

/// The light around when the lamps are looked at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Darkness {
    /// Brightness of the scene.
    pub luminance: f32,
    /// Cover of clouds; over 1 something falls.
    pub overcast: f32,
    /// How far one sees in the haze, metres.
    pub visibility: f32,
    /// The cab a light point belongs to, if it is one of the cab the player sits in.
    pub cab: Option<InCab>,
}

/// The cab the player sits in, as its light points need it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct InCab {
    /// The brightness of the scene which gets to the vehicle: next to nothing in a tunnel at noon.
    pub daylight: f32,
    /// Their light ends here, or it would go through the walls, metres.
    pub reach: f32,
    /// From the surroundings of the camera to the frame of the cab, and the box of its walls there.
    pub own: Mat4,
    pub low: Vec3,
    pub high: Vec3,
}

impl InCab {
    /// From what the application says of the cab.
    pub fn of(input: &LampEffectInput<'_>, camera: DVec3) -> Option<Self> {
        let daylight = input.daylight.filter(|light| light.is_finite())?;
        let cab = input.cab?;
        let own = (cab.transform.inverse() * DMat4::from_translation(camera)).as_mat4();
        own.is_finite().then(|| Self {
            daylight,
            reach: (cab.high - cab.low).length().max(2.5),
            own,
            low: cab.low,
            high: cab.high,
        })
    }

    /// Whether a place, from the camera, is in the cab or in its walls.
    pub fn holds(&self, place: Vec3) -> bool {
        let place = self.own.transform_point3(place);
        place.cmpge(self.low - WALL).all() && place.cmple(self.high + WALL).all()
    }

    /// How strongly the light points of the cab shine: they are lost in the daylight.
    fn strength(self) -> f32 {
        (1.25 - self.daylight).clamp(0.0, 1.0)
    }
}

/// The kind of a set of headlights, which holds the numbers of their picture: 4, and then bits. 3 say which of them are lit, 8 how far behind
/// them the picture is thrown from, in halves of a metre, and 6 how much higher, in tenths from -3.2 m. All of it is a whole number an `f32`
/// holds. The same as in light.wgsl.
fn headlights_kind(back: f32, up: f32, lit: [bool; 3]) -> f32 {
    let bits = (0..3).fold(0, |bits, lamp| bits | u32::from(lit[lamp]) << lamp);
    let back = (back * 2.0).round().clamp(0.0, 255.0) as u32;
    let up = (up * 10.0 + 32.0).round().clamp(0.0, 63.0) as u32;
    (4 + bits + (back << 3) + (up << 11)) as f32
}

impl LampData {
    pub fn place(&self) -> Vec3 {
        Vec3::from_slice(&self.place_range)
    }

    pub fn direction(&self) -> Vec3 {
        Vec3::from_slice(&self.direction_kind)
    }

    pub fn range(&self) -> f32 {
        self.place_range[3]
    }

    pub fn is_cone(&self) -> bool {
        self.direction_kind[3] > 0.5
    }

    pub fn has_beam(&self) -> bool {
        self.cone[3] > 0.0 && self.is_cone()
    }

    fn strength(&self) -> f32 {
        Vec3::from_slice(&self.colour_radius).max_element()
    }

    /// The lamp of the application. `None` for one with broken numbers or without light.
    pub fn of(lamp: &Lamp, camera: &Camera) -> Option<Self> {
        let place = (lamp.position - camera.position).as_vec3();
        let numbers = lamp.radius + lamp.range + lamp.beam;
        if !place.is_finite() || !lamp.colour.is_finite() || !numbers.is_finite() || lamp.range <= 0.0 {
            return None;
        }
        let (direction, kind, outer, inner) = match lamp.shape {
            LampShape::Point => (Vec3::NEG_Y, 0.0, -1.0, 1.0),
            LampShape::Cone {
                direction,
                inner,
                outer,
            } => {
                let outer = outer.cos().clamp(-1.0, 0.9999);
                (direction, 1.0, outer, inner.cos().clamp(outer + 1e-4, 1.0))
            }
            LampShape::Beam { direction, outer } => {
                let outer = outer.cos().clamp(-1.0, 0.9999);
                (direction, 2.0, outer, outer + (1.0 - outer) * 0.5)
            }
            LampShape::Headlights {
                direction,
                outer,
                back,
                up,
                lit,
            } => {
                let outer = outer.cos().clamp(-1.0, 0.9999);
                let kind = headlights_kind(back, up, lit);
                (direction, kind, outer, outer + (1.0 - outer) * 0.5)
            }
        };
        let direction = if kind > 0.0 {
            direction.try_normalize()?
        } else {
            direction
        };
        let data = Self {
            place_range: place.extend(lamp.range).to_array(),
            colour_radius: lamp
                .colour
                .max(Vec3::ZERO)
                .extend(lamp.radius.max(0.0))
                .to_array(),
            direction_kind: direction.extend(kind).to_array(),
            cone: [
                outer,
                inner,
                if lamp.shadows { -1.0 } else { UNSHADED },
                lamp.beam.clamp(0.0, 1.0),
            ],
        };
        (data.strength() > 0.0).then_some(data)
    }

    /// How much a lamp matters to the picture: the light it could send to the camera, more for what lights the most.
    pub fn weight(&self) -> f32 {
        let distance = (self.place().length() - self.range() * 0.5).max(1.0);
        self.strength() * self.range() / (distance * distance)
    }
}

/// The light a light point of a model casts and the glow it is seen with. `transform` is from its frame to the surroundings of the
/// camera, `emission` what the application says about it.
pub(crate) fn of_model(
    lamp: &ModelLamp,
    transform: &Mat4,
    distance_squared: f32,
    emission: Option<f32>,
    colour: Option<Vec3>,
    darkness: Darkness,
) -> (Option<LampData>, [Option<GlowData>; 3]) {
    let level = emission.unwrap_or(1.0).clamp(0.0, 1.0);
    let colour = colour.unwrap_or(lamp.colour).max(Vec3::ZERO);
    if level <= 0.0 || !transform.is_finite() {
        return (None, [None; 3]);
    }
    let light = &lamp.light;
    let place = transform.transform_point3(Vec3::ZERO);
    let axis = transform.transform_vector3(Vec3::NEG_Z).normalize_or(Vec3::NEG_Y);
    let point = light.cos_falloff <= -1.0;
    let linear = colour.powf(2.2);
    // those of a cab are on whenever they are seen, whatever their threshold says
    let lit = emission.is_some() || darkness.cab.is_some() || darkness.luminance < lamp.self_illumination;
    let share = darkness
        .cab
        .map_or_else(|| daylight(darkness.luminance), InCab::strength);

    let mut data = None;
    let strength = linear * (POINT_STRENGTH * light.power * level * share);
    if lit && strength.max_element() > LEAST {
        let outer = light.cos_falloff.clamp(-1.0, 0.999);
        let inner = light.cos_hotspot.max(outer + 0.05).clamp(outer + 0.001, 1.0);
        let farthest = darkness.cab.map_or(POINT_RANGE, |cab| cab.reach.min(POINT_RANGE));
        let range = (strength.max_element() / LEAST).sqrt().min(farthest);
        data = Some(LampData {
            place_range: place.extend(range).to_array(),
            // a negative radius is that of a light which gets weaker softly
            colour_radius: strength
                .extend(light.radius.max(0.0) * if light.soft_falloff { -1.0 } else { 1.0 })
                .to_array(),
            direction_kind: axis.extend(if point { 0.0 } else { 1.0 }).to_array(),
            cone: [
                outer,
                inner,
                if light.casts_shadows { -1.0 } else { UNSHADED },
                0.0,
            ],
        });
    }
    if light.unseen {
        return (data, [None; 3]);
    }

    // the point itself is seen by day too, from within its cone
    let away = place.length();
    let to_camera = -place / away.max(1e-3);
    let angle = if point {
        1.0
    } else {
        let cosine = axis.dot(to_camera);
        ((cosine - light.cos_falloff) / (light.cos_hotspot - light.cos_falloff).max(1e-3)).clamp(0.0, 1.0)
    };
    let near = distance_squared < lamp.nearest || distance_squared > lamp.farthest;
    if angle <= 0.0 || near {
        return (data, [None; 3]);
    }
    let farthest = lamp.farthest.max(1.0);
    let ratio = if farthest.is_finite() {
        ((farthest - distance_squared) / farthest).max(0.5)
    } else {
        1.0
    };
    let size = (5.0 * ratio * angle).max(3.0) * 2.0;
    let seen = place * (1.0 - light.radius.max(0.05) / away.max(1.0));
    let falling = (darkness.overcast * 0.75 - 0.5).clamp(0.0, 1.0);
    let dimmed = 1.0 - (1.0 - ratio) * 0.75 * falling;
    let core = GlowData {
        place_size: seen.extend(size * 0.5).to_array(),
        colour: (linear * (3.0 * angle * level * dimmed)).extend(0.55).to_array(),
    };
    // in rain and snow each point has a larger and weaker one around it, the larger the less one sees
    let halo = (darkness.overcast > 1.0).then(|| {
        let haze = 1.5 - 0.5 * (darkness.visibility / 2000.0).clamp(0.0, 1.0);
        GlowData {
            place_size: seen.extend(size * 0.5 * haze * darkness.overcast).to_array(),
            colour: (linear * (1.5 * angle * level * dimmed)).extend(0.55).to_array(),
        }
    });
    let glare = (0.6 - darkness.luminance)
        .max(darkness.overcast - 1.0)
        .clamp(0.0, 1.0)
        * angle
        * level;
    let glare = (glare > 0.0 && (lit || darkness.overcast > 1.0)).then(|| {
        // a halo of 1.2 m, at most a tenth of a picture of 1000 pixels
        let pixels = (1200.0 * 1.2 / away.max(1.0)).clamp(size, 100.0);
        GlowData {
            place_size: seen.extend(pixels).to_array(),
            colour: (linear * glare * 0.5).extend(0.02).to_array(),
        }
    });
    (data, [Some(core), glare, halo])
}

/// Lights of signals and lamps fade in while it gets dark.
fn daylight(luminance: f32) -> f32 {
    ((1.0 - luminance) / (1.0 - 0.325)).clamp(0.0, 1.0)
}

/// The lamps of a picture, cut to the most allowed: the ones with beams first, then the rest.
pub(crate) fn choose(lamps: &mut Vec<LampData>, most: usize) {
    if lamps.len() > most {
        lamps.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
        lamps.truncate(most);
    }
    lamps.sort_by_key(|lamp| !lamp.has_beam());
}

/// The lists of the lamps of each cluster.
#[derive(Debug, Default)]
pub(crate) struct Clusters {
    lists: Vec<Vec<u16>>,
    /// As the shader takes them.
    pub data: Vec<u32>,
}

/// The slice at a distance is `ln(distance) * scale + offset`.
pub(crate) fn slices() -> (f32, f32) {
    let scale = (CLUSTERS[2] as f32 - 1.0) / (FAR / NEAR).ln();
    (scale, 1.0 - NEAR.ln() * scale)
}

impl Clusters {
    /// Puts each lamp into the clusters its light reaches. `half` is half of the size of the view 1 m ahead, `straight` where in the clip
    /// space straight ahead is.
    pub fn fill(&mut self, lamps: &[LampData], view: &Mat4, half: [f32; 2], straight: Vec2) {
        let [columns, rows, depth] = CLUSTERS;
        self.lists.resize_with(columns * rows * depth, Vec::new);
        self.lists.iter_mut().for_each(Vec::clear);
        let (scale, offset) = slices();
        let slice_of = |distance: f32| {
            (distance.max(1e-3).ln() * scale + offset)
                .floor()
                .clamp(0.0, depth as f32 - 1.0)
        };
        let start_of = |slice: usize| {
            if slice == 0 {
                0.0
            } else {
                ((slice as f32 - offset) / scale).exp()
            }
        };
        for (number, lamp) in lamps.iter().enumerate().take(usize::from(u16::MAX)) {
            // a cone is held by a smaller ball than its range
            let (centre, radius) = ball(lamp);
            let centre = view.transform_point3(centre);
            let ahead = -centre.z;
            if ahead + radius <= 0.0 {
                continue;
            }
            let (first, last) = (
                slice_of(ahead - radius) as usize,
                slice_of(ahead + radius) as usize,
            );
            for slice in first..=last {
                let (from, to) = (
                    start_of(slice),
                    if slice + 1 == depth {
                        f32::INFINITY
                    } else {
                        start_of(slice + 1)
                    },
                );
                // the part of the ball in this slice is seen the widest at the slice's nearer end
                let nearest = from.max(ahead - radius).max(0.05);
                let farthest = to.min(ahead + radius);
                let off = if ahead < from {
                    from - ahead
                } else {
                    (ahead - to).max(0.0)
                };
                let wide = (radius * radius - off * off).max(0.0).sqrt();
                let tiles = |centre: f32, half: f32, straight: f32, count: usize| {
                    let (low, high) = (centre - wide, centre + wide);
                    let low = straight + low / (half * if low < 0.0 { nearest } else { farthest });
                    let high = straight + high / (half * if high > 0.0 { nearest } else { farthest });
                    let tile = |value: f32| ((value * 0.5 + 0.5) * count as f32).floor();
                    let (low, high) = (tile(low), tile(high));
                    if high < 0.0 || low >= count as f32 {
                        return 0..0;
                    }
                    (low.max(0.0) as usize)..(high.min(count as f32 - 1.0) as usize + 1)
                };
                // rows go from the top of the picture down
                let rows_hit = tiles(-centre.y, half[1], -straight.y, rows);
                for row in rows_hit {
                    for column in tiles(centre.x, half[0], straight.x, columns) {
                        let list = &mut self.lists[column + columns * (row + rows * slice)];
                        if list.len() < MOST {
                            list.push(number as u16);
                        }
                    }
                }
            }
        }
        self.data.clear();
        self.data.resize(self.lists.len(), 0);
        for index in 0..self.lists.len() {
            let start = self.data.len() as u32;
            self.data[index] = start << 8 | self.lists[index].len() as u32;
            self.data
                .extend(self.lists[index].iter().map(|&number| u32::from(number)));
        }
    }
}

/// A ball around what a lamp lights.
fn ball(lamp: &LampData) -> (Vec3, f32) {
    let (range, outer) = (lamp.range(), lamp.cone[0]);
    if !lamp.is_cone() || outer <= std::f32::consts::FRAC_1_SQRT_2 {
        return (lamp.place(), range);
    }
    let half = range / (2.0 * outer);
    (lamp.place() + lamp.direction() * half, half)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;
    use crate::lamps::CabSpace;

    fn lamp(position: DVec3, range: f32) -> LampData {
        LampData::of(
            &Lamp {
                position,
                range,
                ..Lamp::default()
            },
            &Camera::default(),
        )
        .expect("a sound lamp")
    }

    /// The same as `cluster_of` in light.wgsl.
    fn cluster(pixel: Vec2, distance: f32) -> usize {
        let (scale, offset) = slices();
        let slice = (distance.ln() * scale + offset).floor().clamp(0.0, 23.0) as usize;
        (pixel.x * 16.0) as usize + 16 * ((pixel.y * 9.0) as usize + 9 * slice)
    }

    #[test]
    fn every_place_in_reach_finds_its_lamp() {
        for shift in [Vec2::ZERO, Vec2::new(0.3, -0.2)] {
            every_place_finds_its_lamp(&Camera {
                shift,
                ..Camera::default()
            });
        }
    }

    fn every_place_finds_its_lamp(camera: &Camera) {
        let view = View::new(camera, 1.5, Vec2::ZERO);
        let half = [(camera.fov * 0.5).tan() * 1.5, (camera.fov * 0.5).tan()];
        let mut beam = Lamp::headlight(
            DVec3::new(-2.0, 1.0, -5.0),
            Vec3::new(0.1, 0.0, -1.0),
            Vec3::ONE,
            1.0,
        );
        beam.range = 100.0;
        let lamps = [
            lamp(DVec3::new(3.0, 1.0, -12.0), 6.0),
            lamp(DVec3::new(-40.0, 10.0, -200.0), 60.0),
            lamp(DVec3::new(0.0, 0.0, 2.0), 5.0),
            LampData::of(&beam, camera).expect("a sound lamp"),
        ];
        let mut clusters = Clusters::default();
        clusters.fill(&lamps, &view.view, half, view.ahead);
        let mut random = 1_u32;
        let mut next = || {
            random = random.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
            (random >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0
        };
        let mut checked = 0;
        for _ in 0..20_000 {
            for (number, lamp) in lamps.iter().enumerate() {
                let way = Vec3::new(next(), next(), next()) * lamp.range();
                let in_cone = way.normalize().dot(lamp.direction()) > lamp.cone[0];
                if way.length() > lamp.range() || (lamp.is_cone() && !in_cone) {
                    continue;
                }
                let place = lamp.place() + way;
                let clip = view.clip * place.extend(1.0);
                let (x, y, w) = (clip.x, clip.y, clip.w);
                if w < 0.1 || x.abs() >= w || y.abs() >= w {
                    continue;
                }
                checked += 1;
                let entry = clusters.data[cluster(Vec2::new(x / w * 0.5 + 0.5, 0.5 - y / w * 0.5), w)];
                let (start, count) = ((entry >> 8) as usize, (entry & 255) as usize);
                let list = &clusters.data[start..start + count];
                assert!(list.contains(&(number as u32)), "lamp {number} at {place}");
            }
        }
        assert!(checked > 5000, "{checked}");
        let listed = clusters.data.len() - CLUSTERS.iter().product::<usize>();
        assert!(listed < 2 * 3456, "they don't light everything: {listed}");
    }

    #[test]
    fn the_strongest_lamps_near_the_camera_stay() {
        let mut lamps: Vec<_> = (1..20)
            .map(|x| lamp(DVec3::new(0.0, 0.0, -100.0 * f64::from(x)), 10.0))
            .collect();
        lamps.reverse();
        choose(&mut lamps, 5);
        assert_eq!(lamps.len(), 5);
        assert!(lamps.iter().all(|lamp| lamp.place().length() < 501.0));
    }

    #[test]
    fn light_points_shine_in_the_dark_and_are_seen_from_ahead() {
        let model = ModelLamp {
            submodel: 0,
            light: rsz_model::Light::default(),
            colour: Vec3::X,
            self_illumination: 0.7,
            nearest: 0.0,
            farthest: 1e6,
        };
        let night = Darkness {
            luminance: 0.1,
            ..CLEAR
        };
        let noon = Darkness {
            luminance: 1.2,
            ..CLEAR
        };
        // it shines along its -z, towards the camera
        let towards = Mat4::from_translation(Vec3::new(0.0, 0.0, 50.0));
        let away = Mat4::from_translation(Vec3::new(0.0, 0.0, -50.0));
        let (light, [core, glare, halo]) = of_model(&model, &towards, 2500.0, None, None, night);
        assert!(light.is_some_and(|light| light.colour_radius[0] > 1.0 && light.colour_radius[1] == 0.0));
        assert!(core.is_some() && glare.is_some() && halo.is_none());
        let (light, glow) = of_model(&model, &away, 2500.0, None, None, night);
        assert!(light.is_some() && glow == [None; 3]);
        let (light, [core, glare, halo]) = of_model(&model, &towards, 2500.0, None, None, noon);
        assert!(light.is_none() && core.is_some() && glare.is_none() && halo.is_none());
        assert_eq!(
            of_model(&model, &towards, 2500.0, Some(0.0), None, night),
            (None, [None; 3])
        );
    }

    const CLEAR: Darkness = Darkness {
        luminance: 1.2,
        overcast: 0.0,
        visibility: 20_000.0,
        cab: None,
    };

    /// A light point of a model which goes on in the dark and is looked at from ahead.
    fn point(around: Darkness) -> (Option<LampData>, [Option<GlowData>; 3]) {
        let model = ModelLamp {
            submodel: 0,
            light: rsz_model::Light::default(),
            colour: Vec3::ONE,
            self_illumination: 0.3,
            nearest: 0.0,
            farthest: 1e6,
        };
        let towards = Mat4::from_translation(Vec3::new(0.0, 0.0, 50.0));
        of_model(&model, &towards, 2500.0, None, None, around)
    }

    #[test]
    fn the_lights_of_a_cab_shine_by_the_light_which_gets_into_it() {
        let cab = |daylight| Darkness {
            cab: InCab::of(
                &LampEffectInput {
                    cab: Some(CabSpace {
                        transform: DMat4::from_translation(DVec3::X * 100.0),
                        low: Vec3::ZERO,
                        high: Vec3::new(0.0, 0.0, 4.0),
                    }),
                    daylight: Some(daylight),
                    ..LampEffectInput::default()
                },
                DVec3::X * 90.0,
            ),
            ..CLEAR
        };
        // at noon in the open they are lost, in a tunnel at noon they aren't, and they don't reach beyond the cab
        assert!(point(cab(1.3)).0.is_none());
        let weak = point(cab(1.0)).0.expect("a little of it is left");
        let lit = point(cab(0.1)).0.expect("it is dark in the tunnel");
        assert!((lit.colour_radius[0] - 4.0 * weak.colour_radius[0]).abs() < 1e-3);
        assert_eq!(lit.range(), 4.0);
        assert!(point(CLEAR).0.is_none(), "those outside go by the day");
        let cab = cab(1.0).cab.expect("a cab");
        assert!(cab.holds(Vec3::new(10.1, 0.0, 2.0)) && !cab.holds(Vec3::new(11.0, 0.0, 2.0)));
    }

    #[test]
    fn rain_puts_a_larger_halo_around_the_lights() {
        let rain = |visibility| Darkness {
            overcast: 1.5,
            visibility,
            ..CLEAR
        };
        let (_, [core, glare, halo]) = point(rain(200.0));
        let (core, halo) = (core.expect("the point"), halo.expect("the halo"));
        let larger = halo.place_size[3] / core.place_size[3];
        assert!((larger - 1.5 * 1.45).abs() < 1e-3, "{larger}");
        assert!((halo.colour[0] * 2.0 - core.colour[0]).abs() < 1e-4);
        assert!(glare.is_some(), "by day too, when it rains");
        let clear = point(rain(5000.0)).1[2].expect("the halo");
        assert!((clear.place_size[3] / core.place_size[3] - 1.5).abs() < 1e-3);
    }

    #[test]
    fn the_numbers_of_headlights_fit_into_their_kind() {
        let kind = headlights_kind(85.3, -0.4, [true, false, true]);
        let packed = kind as u32 - 4;
        assert_eq!(packed & 7, 0b101);
        assert!(((packed >> 3 & 255) as f32 * 0.5 - 85.3).abs() < 0.26);
        assert!(((packed >> 11) as f32 * 0.1 - 3.2 + 0.4).abs() < 0.051);
        assert_eq!(
            headlights_kind(1e9, 1e9, [true; 3]) as u32 as f32,
            headlights_kind(1e9, 1e9, [true; 3])
        );
        assert!(
            headlights_kind(f32::NAN, 0.0, [false; 3]) > 1.5,
            "a beam all the same"
        );
    }

    #[test]
    fn broken_lamps_are_left_out() {
        let camera = Camera::default();
        for broken in [
            Lamp {
                position: DVec3::NAN,
                ..Lamp::default()
            },
            Lamp {
                range: 0.0,
                ..Lamp::default()
            },
            Lamp {
                colour: Vec3::ZERO,
                ..Lamp::default()
            },
            Lamp {
                shape: LampShape::Beam {
                    direction: Vec3::ZERO,
                    outer: 0.3,
                },
                ..Lamp::default()
            },
        ] {
            assert_eq!(LampData::of(&broken, &camera), None);
        }
    }
}
