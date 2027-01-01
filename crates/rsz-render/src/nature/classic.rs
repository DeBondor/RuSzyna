// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/grassground.cpp, scene/grassgroundscene.cpp, scene/grassclumps.cpp
//! Grass on sceneries of plain triangles, which know nothing of it: on the ground whose texture is grass by its name, and in place of the
//! old crossed pictures of grass.
//!
//! The application gathers the triangles and the tracks around a square and calls [`ClassicSquare::ground`], best on another
//! thread. The grass stands on the topmost grassy triangle, never under a road, a yard or a platform lying on it, and keeps away
//! from tracks and roads.

use std::collections::{BTreeMap, HashMap};

use glam::{DVec2, DVec3, Vec3};

use super::kinds::GrassKind;
use super::tiles::{Ground, MOST_KINDS, Strip};
use crate::material::{Features, MaterialDesc};

/// The side of the squares old ground is cut into for its grass, metres.
pub const CLASSIC_SIDE: f64 = 64.0;
/// Cells of the heights along a side of such a square.
const CELLS: usize = 64;
/// Samples of the density along a side, less one.
const SAMPLES: usize = 128;

/// What grows on the ground of an old scenery, by the name of its texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClassicGrass {
    /// Green grass.
    Green,
    /// Dry grass.
    Dry,
    /// Young cereal. In autumn the texture of this field is ploughed, and nothing grows on it.
    Field,
}

impl ClassicGrass {
    /// By the name of a texture or a material, in any case. `None`: it is no grass, or a kind of ground no blades stand on, like snow,
    /// platforms, paving with grass in its joints, and fields ploughed or with crops in rows.
    pub fn of_material(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
        if has(&["farm05"]) {
            return Some(Self::Field);
        }
        const NONE: [&str; 11] = [
            "snow", "snieg", "zima", "winter", "plate", "platform", "peron", "kostka", "field", "plowed",
            "orane",
        ];
        // a word of the name, between what isn't a letter
        let is_grass = |word: &str| {
            ["gras", "traw", "laka"].iter().any(|stem| word.starts_with(stem)) || word.contains("meadow")
        };
        if has(&NONE) || !name.split(|c: char| !c.is_alphabetic()).any(is_grass) {
            return None;
        }
        if has(&["dead", "brown", "dry", "such", "zolt", "yellow"]) {
            Some(Self::Dry)
        } else {
            Some(Self::Green)
        }
    }

    /// A kind of grass to begin with, in the colours the textures of old ground have as a rule. With
    /// [`GrassKind::ground`] set it takes those of the texture it stands on, which is better.
    pub fn kind(self) -> GrassKind {
        let meadow = GrassKind::default();
        match self {
            Self::Green => GrassKind {
                base: Vec3::new(0.10, 0.16, 0.05),
                tip: Vec3::new(0.26, 0.36, 0.12),
                ..meadow
            },
            Self::Dry => GrassKind {
                base: Vec3::new(0.26, 0.24, 0.12),
                tip: Vec3::new(0.55, 0.50, 0.30),
                dry: Vec3::new(0.82, 0.74, 0.50),
                height: 0.30,
                width: 0.016,
                density: 70.0,
                bend: 0.40,
                seasonal: 0.5,
                ..meadow
            },
            // short and dense as a lawn
            Self::Field => GrassKind {
                base: Vec3::new(0.36, 0.40, 0.26),
                tip: Vec3::new(0.58, 0.62, 0.44),
                dry: Vec3::new(0.62, 0.60, 0.36),
                height: 0.12,
                variation: 0.30,
                width: 0.012,
                density: 200.0,
                bend: 0.15,
                seasonal: 0.6,
                ..meadow
            },
        }
    }
}

/// A triangle of the scenery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicTriangle {
    /// Its corners in the world.
    pub points: [DVec3; 3],
    /// The number of the kind which grows on it in [`NatureInput::kinds`](super::NatureInput::kinds). `None`: another surface, a road, a yard, the top of a platform, which
    /// keeps the grass under it away.
    pub grass: Option<u16>,
}

/// A triangle is level up to this: the height of its normal against its length, about 50 degrees.
const LEVEL: f64 = 0.65;
/// Another surface so many metres over the grass at most keeps it away: a road or a yard laid on the ground, but not a roof nor a
/// bridge.
const COVER_ABOVE: f64 = 1.5;
/// And so many metres under it.
const COVER_BELOW: f64 = 0.05;
/// How far outside of a triangle a point still belongs to it, as a share of the triangle.
const INSIDE: f64 = 1e-6;

impl ClassicTriangle {
    fn is_level(&self) -> bool {
        let [a, b, c] = self.points;
        let normal = (b - a).cross(c - a);
        let length = normal.length();
        length.is_finite() && length > 1e-9 && normal.y.abs() >= LEVEL * length
    }

    /// Calls `visit` with each point of a grid which lies in it as seen from above, and its height there.
    fn points_in(&self, corner: DVec2, step: f64, side: usize, mut visit: impl FnMut(usize, f64)) {
        let [a, b, c] = self.points;
        let doubled = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
        if !doubled.is_finite() || doubled.abs() < 1e-9 {
            return;
        }
        let low = a.min(b).min(c);
        let high = a.max(b).max(c);
        let range = |low: f64, high: f64, from: f64| {
            let first = ((low - from) / step - INSIDE).ceil().max(0.0);
            let last = ((high - from) / step + INSIDE).floor();
            // a number too large becomes the largest
            (first as usize)..if last < 0.0 {
                0
            } else {
                (last as usize).saturating_add(1).min(side)
            }
        };
        for z in range(low.z, high.z, corner.y) {
            for x in range(low.x, high.x, corner.x) {
                let p = corner + DVec2::new(x as f64, z as f64) * step;
                let wa = ((b.x - p.x) * (c.z - p.y) - (c.x - p.x) * (b.z - p.y)) / doubled;
                let wb = ((c.x - p.x) * (a.z - p.y) - (a.x - p.x) * (c.z - p.y)) / doubled;
                let wc = 1.0 - wa - wb;
                if wa >= -INSIDE && wb >= -INSIDE && wc >= -INSIDE {
                    visit(z * side + x, wa * a.y + wb * b.y + wc * c.y);
                }
            }
        }
    }
}

/// A square of an old scenery, [`CLASSIC_SIDE`] metres wide, counted from the origin of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClassicSquare {
    /// Along `x`.
    pub x: i32,
    /// Along `z`.
    pub z: i32,
}

/// No height is known.
const UNKNOWN: f64 = f64::NEG_INFINITY;

impl ClassicSquare {
    /// The one a place (`x`, `z`) is in.
    pub fn at(place: DVec2) -> Self {
        let square = (place / CLASSIC_SIDE).floor();
        Self {
            x: square.x as i32,
            z: square.y as i32,
        }
    }

    /// Those nearer to a place than the distance, which is 1 km at most, the nearest first.
    pub fn near(place: DVec2, distance: f64) -> Vec<Self> {
        let reach = if distance.is_finite() {
            distance.clamp(0.0, 1000.0)
        } else {
            0.0
        };
        let (low, high) = (Self::at(place - reach), Self::at(place + reach));
        let mut found: Vec<(f64, Self)> = (low.z..=high.z)
            .flat_map(|z| (low.x..=high.x).map(move |x| Self { x, z }))
            .map(|square| {
                let corner = square.corner();
                (place.clamp(corner, corner + CLASSIC_SIDE).distance(place), square)
            })
            .filter(|(away, _)| *away <= reach)
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, square)| square).collect()
    }

    /// Its corner with the lowest coordinates (`x`, `z`).
    pub fn corner(self) -> DVec2 {
        DVec2::new(f64::from(self.x), f64::from(self.z)) * CLASSIC_SIDE
    }

    /// A number for [`GroundTile::id`](super::GroundTile::id), apart from small ones.
    pub fn id(self) -> u64 {
        1 << 63 | u64::from(self.x as u32 & 0x3fff_ffff) << 32 | u64::from(self.z as u32)
    }

    /// Its grass, from the triangles and the strips around it; those which don't reach it do no harm. The four kinds there is
    /// most of are taken. `None`: nothing grows there.
    pub fn ground(self, triangles: &[ClassicTriangle], strips: &[Strip]) -> Option<Ground> {
        let corner = self.corner();
        let height_step = CLASSIC_SIDE / CELLS as f64;
        let step = CLASSIC_SIDE / SAMPLES as f64;
        let (points, side) = (CELLS + 1, SAMPLES + 1);
        // one more point on each side, for the light at the edges
        let wide = points + 2;
        let mut heights = vec![UNKNOWN; wide * wide];
        let mut tops: Vec<(f64, Option<u16>)> = vec![(UNKNOWN, None); side * side];
        for triangle in triangles.iter().filter(|triangle| triangle.is_level()) {
            if triangle.grass.is_some() {
                triangle.points_in(corner - height_step, height_step, wide, |index, y| {
                    heights[index] = heights[index].max(y);
                });
                triangle.points_in(corner, step, side, |index, y| {
                    if y > tops[index].0 {
                        tops[index] = (y, triangle.grass);
                    }
                });
            }
        }
        for triangle in triangles.iter().filter(|triangle| triangle.is_level()) {
            if triangle.grass.is_none() {
                triangle.points_in(corner, step, side, |index, y| {
                    let (top, kind) = &mut tops[index];
                    if y > *top - COVER_BELOW && y < *top + COVER_ABOVE {
                        *kind = None;
                    }
                });
            }
        }

        let mut counts: HashMap<u16, usize> = HashMap::new();
        for kind in tops.iter().filter_map(|(_, kind)| *kind) {
            *counts.entry(kind).or_default() += 1;
        }
        let mut kinds: Vec<(u16, usize)> = counts.into_iter().collect();
        kinds.sort_by_key(|&(kind, count)| (std::cmp::Reverse(count), kind));
        kinds.truncate(MOST_KINDS);
        let kinds: Vec<u16> = kinds.into_iter().map(|(kind, _)| kind).collect();
        if kinds.is_empty() {
            return None;
        }
        let mut density = vec![0_u8; kinds.len() * side * side];
        for (index, &(_, kind)) in tops.iter().enumerate() {
            if let Some(plane) = kinds.iter().position(|other| Some(*other) == kind) {
                density[plane * side * side + index] = 255;
            }
        }
        fill(&mut heights, wide);
        let inner: Vec<f32> = (0..points * points)
            .map(|index| heights[(index / points + 1) * wide + index % points + 1] as f32)
            .collect();
        let beyond = |x: i64, z: i64| {
            let at = |along: i64| usize::try_from(along + 1).ok().filter(|along| *along < wide);
            heights.get(at(z)? * wide + at(x)?).copied()
        };
        let mut ground = Ground::new(CLASSIC_SIDE, CELLS, &inner, &beyond)
            .and_then(|ground| ground.grown(kinds, side, &density))
            .ok()?;
        ground.keep_away(corner, CLASSIC_SIDE, strips);
        ground.density.is_some().then_some(ground)
    }
}

/// Gives the points of a grid nobody knows the height of the mean of their neighbours, ring after ring, so that the blades at the edge of the
/// grass stand on the ground and not on a slope down to nothing.
fn fill(heights: &mut [f64], side: usize) {
    let mut open: Vec<usize> = (0..heights.len())
        .filter(|&index| heights[index] == UNKNOWN)
        .collect();
    while !open.is_empty() {
        let mut found = Vec::new();
        open.retain(|&index| {
            let (x, z) = (index % side, index / side);
            let around = [
                (x > 0).then(|| index - 1),
                (x + 1 < side).then_some(index + 1),
                (z > 0).then(|| index - side),
                (z + 1 < side).then_some(index + side),
            ];
            let known = around.into_iter().flatten().map(|other| heights[other]);
            let (sum, count) = known
                .filter(|height| *height != UNKNOWN)
                .fold((0.0, 0), |(sum, count), height| (sum + height, count + 1));
            if count > 0 {
                found.push((index, sum / f64::from(count)));
            }
            count == 0
        });
        if found.is_empty() {
            // nothing is known anywhere
            heights.fill(0.0);
            return;
        }
        for (index, height) in found {
            heights[index] = height;
        }
    }
}

/// Metres the grass of a clump spreads to.
const CLUMP_RADIUS: f64 = 1.5;
/// Two clumps nearer than this are the same one.
const SAME: f64 = 0.25;

/// Where a clump of grass stands, if a triangle is of one: a picture standing upright, 0.3 to 3 m high and 4 m wide at most. All planes of a clump
/// go through its middle, so each triangle gives the same place.
pub fn clump_of(points: [DVec3; 3]) -> Option<DVec3> {
    let [a, b, c] = points;
    let normal = (b - a).cross(c - a);
    let length = normal.length();
    if !length.is_finite() || length < 1e-6 || normal.y.abs() > 0.2 * length {
        return None;
    }
    let (low, high) = (a.min(b).min(c), a.max(b).max(c));
    let (height, across) = (
        high.y - low.y,
        DVec2::new(high.x - low.x, high.z - low.z).length(),
    );
    // a little over 3 m: high above the zero the corners are rounded
    ((0.3..=3.05).contains(&height) && across <= 4.05)
        .then(|| DVec3::new((low.x + high.x) * 0.5, low.y, (low.z + high.z) * 0.5))
}

impl MaterialDesc {
    /// On the crossed planes of a clump of grass where blades grow in their place: they come in between the distance the blades begin to
    /// thin out at and the one they end at, metres.
    #[must_use]
    pub fn beyond_blades(mut self, from: f32, to: f32) -> Self {
        self.features = self.features | Features::BEYOND_BLADES;
        self.effects = Vec3::new(from, to.max(from + 0.1), 0.0);
        self
    }
}

/// The clumps of grass of an old scenery, crossed pictures, to be drawn as blades near the camera and as they are beyond.
#[derive(Clone, Debug, Default)]
pub struct Clumps {
    squares: BTreeMap<ClassicSquare, Vec<(DVec3, u16)>>,
    /// By the square metre, to find one there already.
    places: HashMap<(i64, i64), Vec<DVec3>>,
    count: usize,
}

impl Clumps {
    /// Kinds for the clumps: grass taller and thicker than that of a meadow, and the reeds at the water.
    pub fn kinds() -> [GrassKind; 2] {
        let meadow = GrassKind::default();
        [
            GrassKind {
                base: Vec3::new(0.13, 0.20, 0.05),
                tip: Vec3::new(0.40, 0.50, 0.18),
                dry: Vec3::new(0.70, 0.60, 0.36),
                height: 1.0,
                variation: 0.35,
                width: 0.025,
                density: 150.0,
                bend: 0.35,
                ..meadow.clone()
            },
            GrassKind {
                base: Vec3::new(0.15, 0.22, 0.07),
                tip: Vec3::new(0.42, 0.50, 0.24),
                dry: Vec3::new(0.66, 0.56, 0.34),
                height: 1.4,
                variation: 0.25,
                width: 0.016,
                density: 120.0,
                bend: 0.2,
                seasonal: 0.8,
                ..meadow
            },
        ]
    }

    /// Adds one of a kind. False: there is one already, as every triangle of a clump gives it anew.
    pub fn add(&mut self, foot: DVec3, kind: u16) -> bool {
        if !foot.is_finite() || foot.abs().max_element() > 1e7 {
            return false;
        }
        let place = DVec2::new(foot.x, foot.z);
        let metre = (foot.x.floor() as i64, foot.z.floor() as i64);
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (metre.0 + x, metre.1 + z)));
        let is_there = |near: (i64, i64)| {
            let others = self.places.get(&near).into_iter().flatten();
            others
                .into_iter()
                .any(|other| DVec2::new(other.x, other.z).distance(place) < SAME)
        };
        if around.into_iter().any(is_there) {
            return false;
        }
        self.places.entry(metre).or_default().push(foot);
        self.count += 1;
        let (low, high) = (
            ClassicSquare::at(place - CLUMP_RADIUS),
            ClassicSquare::at(place + CLUMP_RADIUS),
        );
        for z in low.z..=high.z {
            for x in low.x..=high.x {
                self.squares
                    .entry(ClassicSquare { x, z })
                    .or_default()
                    .push((foot, kind));
            }
        }
        true
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The squares there are any in.
    pub fn squares(&self) -> impl Iterator<Item = ClassicSquare> + '_ {
        self.squares.keys().copied()
    }

    /// The grass of the clumps in a square, thinning out towards the edge of each.
    pub fn ground(&self, square: ClassicSquare) -> Option<Ground> {
        const CELLS: usize = 32;
        let clumps = self.squares.get(&square)?;
        let corner = square.corner();
        let mut kinds: Vec<u16> = clumps.iter().map(|(_, kind)| *kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds.truncate(MOST_KINDS);
        // the ground is that of the nearest clump: blades stand only about them
        let points = CELLS + 1;
        let heights: Vec<f32> = (0..points * points)
            .map(|index| {
                let place = DVec2::new((index % points) as f64, (index / points) as f64);
                let place = corner + place * (CLASSIC_SIDE / CELLS as f64);
                let away = |foot: &DVec3| DVec2::new(foot.x, foot.z).distance_squared(place);
                let nearest = clumps.iter().min_by(|a, b| away(&a.0).total_cmp(&away(&b.0)));
                nearest.map_or(0.0, |(foot, _)| foot.y as f32)
            })
            .collect();
        let (side, step) = (SAMPLES + 1, CLASSIC_SIDE / SAMPLES as f64);
        let mut density = vec![0_u8; kinds.len() * side * side];
        for (foot, kind) in clumps {
            let Some(plane) = kinds.iter().position(|other| other == kind) else {
                continue;
            };
            let middle = DVec2::new(foot.x, foot.z);
            let spot = Strip {
                from: *foot,
                to: *foot,
                half_width: CLUMP_RADIUS,
            };
            for (x, z) in spot.cells(corner, step, side) {
                let place = corner + DVec2::new(x as f64, z as f64) * step;
                let share = place.distance(middle) / CLUMP_RADIUS;
                let value = (255.0 * (1.0 - share * share).max(0.0)).round() as u8;
                let sample = &mut density[plane * side * side + z * side + x];
                *sample = (*sample).max(value);
            }
        }
        // the kinds of a place add up to all of it at most
        let plane = side * side;
        for index in 0..plane {
            let sum: u32 = (0..kinds.len())
                .map(|kind| u32::from(density[kind * plane + index]))
                .sum();
            if sum > 255 {
                for kind in 0..kinds.len() {
                    let sample = &mut density[kind * plane + index];
                    *sample = (u32::from(*sample) * 255 / sum) as u8;
                }
            }
        }
        Ground::new(CLASSIC_SIDE, CELLS, &heights, &|_, _| None)
            .and_then(|ground| ground.grown(kinds, side, &density))
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: ClassicSquare = ClassicSquare { x: 16, z: -8 };

    /// Two triangles over the square from `x0` to `x1` metres off its corner, and a metre beyond along `z`.
    fn rectangle(grass: Option<u16>, height: f64, x0: f64, x1: f64) -> [ClassicTriangle; 2] {
        let corner = SQUARE.corner();
        let at = |x: f64, z: f64| DVec3::new(corner.x + x, height, corner.y + z);
        let (a, b, c, d) = (at(x0, -1.0), at(x1, -1.0), at(x1, 65.0), at(x0, 65.0));
        [[a, b, c], [a, c, d]].map(|points| ClassicTriangle { points, grass })
    }

    fn whole(grass: Option<u16>, height: f64) -> [ClassicTriangle; 2] {
        rectangle(grass, height, -1.0, 65.0)
    }

    fn density(ground: &Option<Ground>, kind: u16, x: f64, z: f64) -> u8 {
        let Some(ground) = ground else { return 0 };
        let samples = ground.density.as_ref().expect("something grows");
        let Some(channel) = ground.kinds.iter().position(|other| *other == kind) else {
            return 0;
        };
        samples.texels[(z * 2.0) as usize * samples.side + (x * 2.0) as usize][channel]
    }

    fn height(ground: &Option<Ground>, x: f64, z: f64) -> f32 {
        ground
            .as_ref()
            .expect("something grows")
            .height(DVec2::new(x, z), CLASSIC_SIDE)
    }

    // the cases of tests/unit/test_grass_ground.cpp
    #[test]
    fn grass_is_told_by_its_name() {
        use ClassicGrass::{Dry, Field, Green};
        for (name, kind) in [
            ("grass_new", Some(Green)),
            ("grassdarkgreen4", Some(Green)),
            ("grassdarkgreen4_stonesfinedarkgray1_tp", Some(Green)),
            ("textures\\grass2", Some(Green)),
            ("Trawa_4", Some(Green)),
            ("grassdead3", Some(Dry)),
            ("grasbrown2", Some(Dry)),
            ("farm05", Some(Field)),
            ("textures/farm05", Some(Field)),
            ("farm00", None),
            ("farm02", None),
            ("plateplatform_grass", None),
            ("peronowe\\trainz_kostkagrass1", None),
            ("field", None),
            ("zima/pole", None),
            ("zima/grass_new", None),
            ("asphalt1", None),
            ("graphite", None),
        ] {
            assert_eq!(ClassicGrass::of_material(name), kind, "{name}");
        }
    }

    #[test]
    fn level_grass_grows_blades_at_its_height() {
        let ground = SQUARE.ground(&whole(Some(1), 7.5), &[]);
        assert_eq!(
            (density(&ground, 1, 10.0, 10.0), density(&ground, 0, 10.0, 10.0)),
            (255, 0)
        );
        assert_eq!(height(&ground, 32.0, 32.0), 7.5);
    }

    #[test]
    fn steep_slopes_and_other_ground_grow_nothing() {
        let corner = SQUARE.corner();
        let slope = [(0.0, 0.0, 0.0), (64.0, 0.0, 0.0), (64.0, 100.0, 64.0)]
            .map(|(x, y, z)| DVec3::new(corner.x + x, y, corner.y + z));
        let mut triangles = whole(None, 0.0).to_vec();
        triangles.push(ClassicTriangle {
            points: slope,
            grass: Some(0),
        });
        assert_eq!(SQUARE.ground(&triangles, &[]), None);
        assert_eq!(SQUARE.ground(&[], &[]), None);
        let broken = ClassicTriangle {
            points: [DVec3::NAN, DVec3::INFINITY, DVec3::ZERO],
            grass: Some(0),
        };
        assert_eq!(SQUARE.ground(&[broken], &[]), None);
    }

    #[test]
    fn blades_stand_on_the_topmost_grass_but_not_under_a_road() {
        let terrace = [whole(Some(0), 0.0), rectangle(Some(0), 2.0, -1.0, 20.0)].concat();
        let ground = SQUARE.ground(&terrace, &[]);
        assert_eq!(
            (height(&ground, 10.0, 32.0), height(&ground, 40.0, 32.0)),
            (2.0, 0.0)
        );
        let covered = [
            whole(Some(0), 0.0),
            rectangle(None, 0.1, -1.0, 20.0),
            // a roof
            rectangle(None, 5.0, 30.0, 65.0),
        ]
        .concat();
        let ground = SQUARE.ground(&covered, &[]);
        assert_eq!(
            (density(&ground, 0, 10.0, 32.0), density(&ground, 0, 50.0, 32.0)),
            (0, 255)
        );
    }

    #[test]
    fn ground_beyond_the_grass_is_as_high_as_at_its_edge() {
        let ground = SQUARE.ground(&rectangle(Some(0), 3.0, -1.0, 20.0), &[]);
        assert_eq!(
            (height(&ground, 30.0, 32.0), height(&ground, 64.0, 64.0)),
            (3.0, 3.0)
        );
        assert_eq!(density(&ground, 0, 30.0, 32.0), 0);
    }

    #[test]
    fn the_kinds_there_is_most_of_are_taken() {
        let stripes: Vec<ClassicTriangle> = (0..6_u16)
            .flat_map(|kind| {
                let from = f64::from(kind) * 8.0;
                rectangle(
                    Some(10 + kind),
                    0.0,
                    from,
                    if kind == 5 { 65.0 } else { from + 8.0 },
                )
            })
            .collect();
        let ground = SQUARE.ground(&stripes, &[]).expect("something grows");
        assert_eq!((ground.kinds.len(), ground.kinds[0]), (4, 15));
    }

    #[test]
    fn squares_near_a_place() {
        let square = ClassicSquare::at(DVec2::new(-0.5, 70.0));
        assert_eq!(square, ClassicSquare { x: -1, z: 1 });
        assert_ne!(square.id(), ClassicSquare { x: 0, z: 1 }.id());
        let near = ClassicSquare::near(DVec2::new(32.0, 32.0), 40.0);
        assert_eq!((near[0], near.len()), (ClassicSquare { x: 0, z: 0 }, 5));
        assert_eq!(ClassicSquare::near(DVec2::ZERO, f64::NAN).len(), 1);
    }

    /// Four planes 3 m wide and 1.5 m high through the middle, 45 degrees apart.
    fn clump(foot: DVec3) -> Vec<[DVec3; 3]> {
        (0..4)
            .flat_map(|turn| {
                let angle = f64::from(turn) * std::f64::consts::FRAC_PI_4;
                let side = DVec3::new(1.5 * angle.cos(), 0.0, 1.5 * angle.sin());
                let up = DVec3::Y * 1.5;
                let (a, b) = (foot - side, foot + side);
                [[a + up, a, b + up], [b, b + up, a]]
            })
            .collect()
    }

    // the cases of tests/unit/test_grass_clumps.cpp
    #[test]
    fn a_crossed_picture_is_a_clump_and_a_wall_is_not() {
        let foot = DVec3::new(100.0, 7.0, 200.0);
        for triangle in clump(foot) {
            let found = clump_of(triangle).expect("a plane of a clump");
            assert!((found - foot).length() < 1e-9, "{found}");
        }
        let at = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        assert_eq!(
            clump_of([at(0.0, 0.0, 0.0), at(10.0, 0.0, 0.0), at(0.0, 0.0, 10.0)]),
            None
        );
        assert!(clump_of([at(1.5, 123.45, 0.0), at(1.5, 126.45, 0.0), at(-1.5, 126.45, 0.0)]).is_some());
        assert_eq!(
            clump_of([at(0.0, 0.0, 0.0), at(0.0, 10.0, 0.0), at(3.0, 0.0, 0.0)]),
            None
        );
        assert_eq!(clump_of([DVec3::NAN; 3]), None);
    }

    #[test]
    fn clumps_make_grass_about_them() {
        let mut clumps = Clumps::default();
        for triangle in clump(DVec3::new(100.0, 7.0, 100.0)) {
            clumps.add(clump_of(triangle).expect("a plane of a clump"), 3);
        }
        assert_eq!(clumps.len(), 1);
        assert!(!clumps.add(DVec3::new(100.1, 7.0, 100.0), 3), "the same one");
        assert!(clumps.add(DVec3::new(1000.0, 3.0, 1000.0), 3));
        assert!(!clumps.add(DVec3::NAN, 0));
        let square = ClassicSquare::at(DVec2::splat(100.0));
        assert!(clumps.squares().any(|other| other == square));
        let ground = clumps.ground(square);
        assert_eq!(height(&ground, 0.0, 0.0), 7.0);
        let at = |x: f64, z: f64| density(&ground, 3, x - 64.0, z - 64.0);
        assert_eq!((at(100.0, 100.0), at(100.0, 102.0)), (255, 0));
        assert!((1..255).contains(&at(100.0, 101.0)));
        assert_eq!(clumps.ground(ClassicSquare { x: 7, z: 7 }), None);
        // one at the edge reaches into the next square
        clumps.add(DVec3::new(64.5, 0.0, 20.0), 3);
        assert!(clumps.ground(ClassicSquare { x: 0, z: 0 }).is_some());
    }
}
