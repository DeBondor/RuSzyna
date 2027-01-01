// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackBlend.cpp, world/TrackBlendWeigh.cpp,
// shaders/vk14/trackblend.glsl
//! The rails or the ballast of a track passing into those of the tracks joined at its ends.
//!
//! The original kept in each corner how far it is into the track from each end. That goes evenly along a straight line, so it is
//! worked out from the place of a pixel here, and the corners need nothing.

use bytemuck::{Pod, Zeroable};
use glam::{DMat3, DVec3, Vec3, Vec4};

use super::shelf::{Kind, Sheet, Shelf};
use crate::gpu::Gpu;
use crate::ids::MaterialId;
use crate::material::{Features, MaterialDesc, Role};

/// An end of a track at which its texture passes into that of the neighbour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassingEnd {
    /// The end, in the world.
    pub point: DVec3,
    /// From the end into the track; of any length.
    pub inward: DVec3,
    /// Metres it takes.
    pub length: f64,
    /// The neighbour passes into this track too, so that they meet halfway. Otherwise this one goes all the way into it.
    pub mutual: bool,
    /// The material of the neighbour.
    pub neighbour: MaterialId,
}

/// A track, or the mesh of a stretch of it, which passes into its neighbours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackPassing {
    /// The number of its material, see [`MaterialDesc::passing`]: less than [`MOST_PASSINGS`].
    pub number: u16,
    /// Its ends; a switch has three.
    pub ends: [Option<PassingEnd>; 3],
}

/// Numbers there are for materials which pass into others.
pub const MOST_PASSINGS: u16 = 4096;
/// Tracks which are drawn passing at a time: the nearest.
const NEAREST: usize = 64;

impl MaterialDesc {
    /// The same material on a track whose [`TrackPassing`] has the number. Each such track needs a material of its own.
    #[must_use]
    pub fn passing(mut self, number: u16) -> Self {
        if number < MOST_PASSINGS {
            self.features = self.features | Features::PASSES;
            self.effects = Vec3::new(f32::from(number), 0.0, 0.0);
        }
        self
    }
}

impl TrackPassing {
    /// From the values `rsz-track` gives for the corners of a mesh of ballast (`Ballast::passing`): how far each corner is into the track from
    /// each end, in lengths of the passing, -100 less that where the neighbour doesn't pass back, and 10 000 where nothing passes. `corners` are the places
    /// in the world with their values, `neighbours` the materials at the ends. `None`: nothing passes.
    pub fn of_values(
        number: u16,
        corners: impl Iterator<Item = (DVec3, [f32; 3])> + Clone,
        neighbours: [Option<MaterialId>; 3],
    ) -> Option<Self> {
        let count = corners.clone().count() as f64;
        let mean = corners.clone().map(|(place, _)| place).sum::<DVec3>() / count.max(1.0);
        // the plane the values lie on: they were made by one, so this finds it again
        let mut spread = DMat3::ZERO;
        for (place, _) in corners.clone() {
            let way = place - mean;
            spread += DMat3::from_cols(way * way.x, way * way.y, way * way.z);
        }
        let size = spread.x_axis.x + spread.y_axis.y + spread.z_axis.z;
        // the corners may lie on a level, or on a line: ways out of it do nothing then
        spread += DMat3::from_diagonal(DVec3::splat(size * 1e-9 + 1e-12));
        let back = spread.inverse();
        let ends = [0, 1, 2].map(|end| {
            let neighbour = neighbours[end]?;
            let values = corners
                .clone()
                .map(|(place, values)| (place, f64::from(values[end])));
            let first = values.clone().next()?.1;
            if first > 9_000.0 || !first.is_finite() {
                return None;
            }
            let mutual = first > -50.0;
            let into = |value: f64| if mutual { value } else { -100.0 - value };
            let middle = values.clone().map(|(_, value)| into(value)).sum::<f64>() / count;
            let slope: DVec3 = values
                .map(|(place, value)| (place - mean) * (into(value) - middle))
                .sum();
            let way = back * slope;
            let steep = way.length();
            if !steep.is_finite() || steep < 1e-6 {
                return None;
            }
            let inward = way / steep;
            Some(PassingEnd {
                point: mean - inward * (middle / steep),
                inward,
                length: 1.0 / steep,
                mutual,
                neighbour,
            })
        });
        ends.iter().any(Option::is_some).then_some(Self { number, ends })
    }

    fn is_sound(&self) -> bool {
        self.number < MOST_PASSINGS
            && self.ends.iter().flatten().all(|end| {
                end.point.is_finite()
                    && end.inward.is_finite()
                    && end.inward.length_squared() > 1e-12
                    && end.length > 1e-3
            })
    }

    fn distance(&self, camera: DVec3) -> f64 {
        let ends = self.ends.iter().flatten();
        ends.map(|end| end.point.distance(camera))
            .fold(f64::INFINITY, f64::min)
    }

    /// The materials of the neighbours, with how far they are from the camera.
    pub(super) fn materials(&self, camera: DVec3) -> impl Iterator<Item = (MaterialId, f32)> + '_ {
        let ends = self.ends.iter().flatten();
        ends.map(move |end| (end.neighbour, end.point.distance(camera) as f32))
    }
}

/// `TrackEnd` in shaders/nature/surface.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct EndData {
    into: Vec4,
    neighbour: Vec4,
}

/// What the shader gets of the tracks.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct TrackData {
    places: [[u32; 4]; 256],
    passings: [[EndData; 3]; NEAREST],
}

/// A colour, and normals with the roughness and the occlusion, for each neighbour, in one array: there is one place for all of it.
const SHEETS: &[Kind] = &[Kind {
    format: wgpu::TextureFormat::Rgba8Unorm,
    smaller: 1,
    sheets: &[
        Sheet {
            role: Role::Diffuse,
            otherwise: [0.4, 0.4, 0.4, 1.0],
            root: true,
            surface: false,
        },
        Sheet {
            role: Role::Normal,
            otherwise: [0.5, 0.5, 1.0, 1.0],
            root: false,
            surface: true,
        },
    ],
}];

/// The most materials tracks pass into.
const MATERIALS: usize = 24;

pub(super) fn shelf(gpu: &Gpu, side: u32) -> Shelf {
    Shelf::new(gpu, SHEETS, side, MATERIALS)
}

/// What the shader has to know of a neighbour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Neighbour {
    /// The first layer of its pictures.
    pub layer: usize,
    /// It is described by roughness, metal and occlusion: what its roughness is multiplied by.
    pub roughness: Option<f32>,
}

/// The nearest tracks. `of` tells of a material.
pub(super) fn numbers(
    passings: &[TrackPassing],
    camera: DVec3,
    mut of: impl FnMut(MaterialId) -> Neighbour,
) -> TrackData {
    let mut data: TrackData = Zeroable::zeroed();
    let mut near: Vec<(f64, &TrackPassing)> = passings
        .iter()
        .filter(|passing| passing.is_sound())
        .map(|passing| (passing.distance(camera), passing))
        .filter(|(distance, _)| distance.is_finite())
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(NEAREST);
    for (index, (_, passing)) in near.into_iter().enumerate() {
        let number = usize::from(passing.number);
        let word = &mut data.places[number >> 4][(number >> 2) & 3];
        let shift = (number & 3) * 8;
        *word = *word & !(255 << shift) | (index as u32 + 1) << shift;
        data.passings[index] = passing.ends.map(|end| match end {
            Some(end) => {
                let way = end.inward.normalize() / end.length;
                let neighbour = of(end.neighbour);
                EndData {
                    into: way.as_vec3().extend((camera - end.point).dot(way) as f32),
                    neighbour: Vec4::new(
                        neighbour.layer as f32,
                        if end.mutual { 0.0 } else { 1.0 },
                        f32::from(u8::from(neighbour.roughness.is_some())),
                        neighbour.roughness.unwrap_or(1.0),
                    ),
                }
            }
            None => EndData {
                into: Vec4::ZERO,
                neighbour: Vec4::NEG_ONE,
            },
        });
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(x: f64) -> PassingEnd {
        PassingEnd {
            point: DVec3::new(x, 0.0, 100.0),
            inward: DVec3::new(0.0, 0.0, 2.0),
            length: 5.0,
            mutual: true,
            neighbour: MaterialId(7),
        }
    }

    #[test]
    fn the_nearest_tracks_get_a_place() {
        let passings: Vec<TrackPassing> = (0..100_u16)
            .map(|number| TrackPassing {
                number: 4095 - number,
                ends: [Some(end(f64::from(number) * 10.0)), None, None],
            })
            .collect();
        let camera = DVec3::new(-1.0, 2.0, 103.0);
        let data = numbers(&passings, camera, |material| Neighbour {
            layer: material.index(),
            roughness: Some(0.5),
        });
        let place = |number: usize| (data.places[number >> 4][(number >> 2) & 3] >> ((number & 3) * 8)) & 255;
        assert_eq!(
            (
                place(4095),
                place(4094),
                place(4095 - 63),
                place(4095 - 64),
                place(0)
            ),
            (1, 2, 64, 0, 0)
        );
        // 3 m into a passing of 5 m at the camera, and nothing at the other ends
        let [first, second, _] = data.passings[0];
        assert!((first.into.w - 0.6).abs() < 1e-6 && (first.into.z - 0.2).abs() < 1e-6);
        assert_eq!(
            (first.neighbour, second.neighbour.x),
            (Vec4::new(7.0, 0.0, 1.0, 0.5), -1.0)
        );
    }

    #[test]
    fn nonsense_is_left_out() {
        let mut broken = end(0.0);
        broken.inward = DVec3::ZERO;
        let of = |number, end| TrackPassing {
            number,
            ends: [Some(end), None, None],
        };
        let all = [
            of(1, broken),
            of(5000, end(0.0)),
            of(
                2,
                PassingEnd {
                    length: f64::NAN,
                    ..end(0.0)
                },
            ),
            TrackPassing {
                number: 3,
                ends: [None; 3],
            },
        ];
        let data = numbers(&all, DVec3::ZERO, |_| Neighbour {
            layer: 0,
            roughness: None,
        });
        assert!(data.places.iter().flatten().all(|word| *word == 0));
        assert_eq!(MaterialDesc::default().passing(4096), MaterialDesc::default());
    }

    #[test]
    fn the_line_of_an_end_is_found_from_its_corners() {
        // ballast 4 m wide along a slanted way, with the values world/TrackBlendWeigh.cpp gives
        let point = DVec3::new(50_010.0, 3.0, -20_000.0);
        let inward = DVec3::new(0.6, 0.0, 0.8);
        let across = DVec3::new(0.8, 0.0, -0.6);
        let corners: Vec<(DVec3, [f32; 3])> = (0..10)
            .flat_map(|step| {
                [-2.0, -1.5, 1.5, 2.0].map(|side: f64| {
                    let place = point + inward * f64::from(step) * 3.0 + across * side
                        - DVec3::Y * (side.abs() - 1.5) * 0.4;
                    let into = (place - point).dot(inward) as f32;
                    (place, [into / 6.0, -100.0 - into / 4.0, 10_000.0])
                })
            })
            .collect();
        let neighbours = [Some(MaterialId(1)), Some(MaterialId(2)), Some(MaterialId(3))];
        let found =
            TrackPassing::of_values(9, corners.iter().copied(), neighbours).expect("it passes at two ends");
        let [Some(first), Some(second), None] = found.ends else {
            panic!("{found:?}")
        };
        assert!(
            (first.length - 6.0).abs() < 1e-3 && (second.length - 4.0).abs() < 1e-3,
            "{found:?}"
        );
        assert!(first.mutual && !second.mutual);
        for (place, values) in &corners {
            let into = (*place - first.point).dot(first.inward) / first.length;
            assert!((into - f64::from(values[0])).abs() < 1e-3, "{into} {values:?}");
        }
        let none = TrackPassing::of_values(9, corners.iter().copied(), [None; 3]);
        assert_eq!(none, None);
        assert_eq!(TrackPassing::of_values(9, std::iter::empty(), neighbours), None);
    }
}
