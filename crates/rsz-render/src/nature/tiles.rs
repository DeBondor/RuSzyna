// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp, rendering/common/fargrass.cpp,
// rendering/common/terrainmaterials.cpp in what is kept of a chunk
//! Squares of the ground as the application gives them: heights, what is painted over them, holes, and what grows there.
//!
//! All of it is plain data which can be made on any thread. The numbers are checked here, so that nothing in the drawing has to.

use std::sync::Arc;

use glam::{DVec2, DVec3, Vec2};

use crate::ids::MaterialId;

/// The most cells or samples along a side of a square.
pub const MOST_CELLS: usize = 1024;
/// The most materials painted over a square.
pub const MOST_LAYERS: usize = 8;
/// The most kinds of grass on a square.
pub const MOST_KINDS: usize = 4;

/// A square of the ground.
#[derive(Clone, Debug)]
pub struct GroundTile {
    /// The same in all frames, and no other's.
    pub id: u64,
    /// Another number whenever `ground` is another one: only then is it sent to the card again.
    pub version: u32,
    /// Its corner with the lowest `x` and `z`, in the world.
    pub corner: DVec2,
    /// Its side, metres.
    pub size: f64,
    /// What it is like.
    pub ground: Arc<Ground>,
}

/// A material painted over a square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundLayer {
    /// The material: its colour, its normals and its gloss are taken.
    pub material: MaterialId,
    /// The size its textures repeat at, metres.
    pub size: f32,
    /// How far they are turned, degrees, counterclockwise as seen from above.
    pub rotation: f32,
}

/// The data of a square can't be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a square of the ground is wrong: {0}")]
pub struct BadGround(&'static str);

/// Bytes at the points of a grid, up to four channels each.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Samples {
    /// Points along a side.
    pub side: usize,
    pub texels: Vec<[u8; 4]>,
}

impl Samples {
    /// From planes: all points of the first channel, then those of the second and so on.
    fn of_planes(side: usize, planes: &[&[u8]]) -> Self {
        let mut texels = vec![[0; 4]; side * side];
        for (channel, plane) in planes.iter().enumerate().take(4) {
            for (texel, value) in texels.iter_mut().zip(*plane) {
                texel[channel] = *value;
            }
        }
        Self { side, texels }
    }
}

/// What a square of the ground is like.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// Cells along a side.
    pub(crate) cells: usize,
    /// The heights of the points, and of those one step outside of the square: `cells + 3` along a side.
    pub(crate) heights: Vec<f32>,
    pub(crate) low: f32,
    pub(crate) high: f32,
    /// The normals at the points along x and z.
    pub(crate) normals: Vec<Vec2>,
    /// How deep the skirts hang which hide the gaps to the neighbours, by the level of detail.
    pub(crate) skirts: Vec<f32>,
    pub(crate) layers: Vec<GroundLayer>,
    /// The weights of the first four layers and of the others.
    pub(crate) paint: Vec<Samples>,
    /// 255 where the ground is cut out.
    pub(crate) holes: Option<Samples>,
    /// The numbers of the kinds.
    pub(crate) kinds: Vec<u16>,
    pub(crate) density: Option<Samples>,
}

fn is_side(side: usize) -> Result<(), BadGround> {
    if (2..=MOST_CELLS + 1).contains(&side) {
        Ok(())
    } else {
        Err(BadGround("the number of samples along a side"))
    }
}

/// The largest stride a grid of so many cells is drawn with: two cells along a side are left at least.
pub(crate) fn largest_stride(cells: usize) -> usize {
    let mut stride = 1;
    while stride * 4 <= cells {
        stride *= 2;
    }
    stride
}

impl Ground {
    /// Bare ground of `cells` by `cells` cells on a square of `size` metres. `heights` are those of the points in the world, the ones on the
    /// edges included, rows along `x` one after another along `z`. `beyond` tells the height of a point one step outside of the
    /// square, `x` and `z` from -1 to `cells + 1`, so that the light doesn't break at the edge; where it knows none the ground goes on level.
    ///
    /// Nothing is drawn of it until something is painted on it or grows there.
    pub fn new(
        size: f64,
        cells: usize,
        heights: &[f32],
        beyond: &dyn Fn(i64, i64) -> Option<f64>,
    ) -> Result<Self, BadGround> {
        if !(1..=MOST_CELLS).contains(&cells) {
            return Err(BadGround("the number of cells"));
        }
        if !(size.is_finite() && (0.01..=100_000.0).contains(&size)) {
            return Err(BadGround("its size"));
        }
        let side = cells + 1;
        if heights.len() != side * side {
            return Err(BadGround("the number of heights"));
        }
        if !heights.iter().all(|height| height.abs() < 100_000.0) {
            return Err(BadGround("a height"));
        }
        let wide = cells + 3;
        let mut all = Vec::with_capacity(wide * wide);
        let last = cells as i64;
        for z in -1..=last + 1 {
            for x in -1..=last + 1 {
                let near = heights[z.clamp(0, last) as usize * side + x.clamp(0, last) as usize];
                let inside = (0..=last).contains(&x) && (0..=last).contains(&z);
                let height = if inside { None } else { beyond(x, z) };
                let height = height.filter(|height| height.abs() < 100_000.0);
                all.push(height.map_or(near, |height| height as f32));
            }
        }
        let spacing = (size / cells as f64) as f32;
        let at = |x: usize, z: usize| all[z * wide + x];
        let mut normals = Vec::with_capacity(side * side);
        for z in 1..=side {
            for x in 1..=side {
                let slope =
                    Vec2::new(at(x + 1, z) - at(x - 1, z), at(x, z + 1) - at(x, z - 1)) / (2.0 * spacing);
                normals.push(-slope / (1.0 + slope.length_squared()).sqrt());
            }
        }
        let bounds = (f32::INFINITY, f32::NEG_INFINITY);
        let (low, high) = heights
            .iter()
            .fold(bounds, |(low, high), &height| (low.min(height), high.max(height)));
        let levels = largest_stride(cells).ilog2();
        let skirts = (0..=levels)
            .map(|level| skirt(heights, cells, 1 << level, spacing))
            .collect();
        Ok(Self {
            cells,
            heights: all,
            low,
            high,
            normals,
            skirts,
            layers: Vec::new(),
            paint: Vec::new(),
            holes: None,
            kinds: Vec::new(),
            density: None,
        })
    }

    /// Covers all of it with one material.
    pub fn covered(mut self, layer: GroundLayer) -> Self {
        self.layers = vec![layer];
        self.paint = Vec::new();
        self
    }

    /// Paints up to eight materials over it. `weights` are `side * side` samples of the first one, then those of the second and so on;
    /// those of a place add up to 255. A place without any shows the first material.
    pub fn painted(
        mut self,
        layers: Vec<GroundLayer>,
        side: usize,
        weights: &[u8],
    ) -> Result<Self, BadGround> {
        is_side(side)?;
        if !(1..=MOST_LAYERS).contains(&layers.len()) {
            return Err(BadGround("the number of materials"));
        }
        if weights.len() != layers.len() * side * side {
            return Err(BadGround("the number of weights"));
        }
        let planes: Vec<&[u8]> = weights.chunks_exact(side * side).collect();
        self.paint = if layers.len() == 1 {
            Vec::new()
        } else {
            planes
                .chunks(4)
                .map(|four| Samples::of_planes(side, four))
                .collect()
        };
        self.layers = layers;
        Ok(self)
    }

    /// Cuts holes, for the mouths of tunnels: 255 where the ground is cut and 0 where it stays, `side * side` samples. The edge is where
    /// the value between the samples is a half.
    pub fn cut(mut self, side: usize, mask: &[u8]) -> Result<Self, BadGround> {
        is_side(side)?;
        if mask.len() != side * side {
            return Err(BadGround("the number of samples of the holes"));
        }
        self.holes = mask
            .iter()
            .any(|sample| *sample > 0)
            .then(|| Samples::of_planes(side, &[mask]));
        Ok(self)
    }

    /// Lets up to four kinds of grass grow on it, by their numbers in [`NatureInput::kinds`](super::NatureInput::kinds). `density` are `side * side` samples of
    /// the first one, then those of the second and so on: 255 for as dense as the kind grows. Those of a place add up to 255 at most.
    pub fn grown(mut self, kinds: Vec<u16>, side: usize, density: &[u8]) -> Result<Self, BadGround> {
        is_side(side)?;
        if !(1..=MOST_KINDS).contains(&kinds.len()) {
            return Err(BadGround("the number of kinds of grass"));
        }
        if density.len() != kinds.len() * side * side {
            return Err(BadGround("the number of samples of the grass"));
        }
        let planes: Vec<&[u8]> = density.chunks_exact(side * side).collect();
        self.density = density
            .iter()
            .any(|sample| *sample > 0)
            .then(|| Samples::of_planes(side, &planes));
        self.kinds = kinds;
        Ok(self)
    }

    /// Takes the grass away from tracks and roads, thinning out towards them. `corner` and `size` are those of the square. A
    /// strip far above or below the ground, a bridge or a tunnel, leaves it as it is.
    pub fn keep_away(&mut self, corner: DVec2, size: f64, strips: &[Strip]) {
        let Some(mut density) = self.density.take() else {
            return;
        };
        let step = size / (density.side - 1) as f64;
        for strip in strips.iter().filter(|strip| strip.is_sound()) {
            for (x, z) in strip.cells(corner, step, density.side) {
                let place = DVec2::new(x as f64, z as f64) * step;
                let ground = f64::from(self.height(place, size));
                let left = strip.leaves(corner + place, ground);
                if left < 1.0 {
                    let texel = &mut density.texels[z * density.side + x];
                    *texel = texel.map(|value| (f64::from(value) * left).round() as u8);
                }
            }
        }
        let any = density.texels.iter().any(|texel| *texel != [0; 4]);
        self.density = any.then_some(density);
    }

    /// The height at a place, metres from the corner.
    pub(crate) fn height(&self, place: DVec2, size: f64) -> f32 {
        let last = self.cells as f64;
        let at = (place / size * last).clamp(DVec2::ZERO, DVec2::splat(last));
        let cell = |along: f64| (along as usize).min(self.cells - 1);
        let (x, z) = (cell(at.x), cell(at.y));
        let (tx, tz) = ((at.x - x as f64) as f32, (at.y - z as f64) as f32);
        let point = |x: usize, z: usize| self.heights[(z + 1) * (self.cells + 3) + x + 1];
        let (h10, h01) = (point(x + 1, z), point(x, z + 1));
        // a cell is two triangles, on both sides of the line from its corner (x, z + 1) to (x + 1, z)
        if tx + tz <= 1.0 {
            let h00 = point(x, z);
            h00 + tx * (h10 - h00) + tz * (h01 - h00)
        } else {
            let h11 = point(x + 1, z + 1);
            h11 + (1.0 - tx) * (h01 - h11) + (1.0 - tz) * (h10 - h11)
        }
    }

    /// Bytes it takes on the card, about.
    pub(crate) fn bytes(&self) -> u64 {
        let of = |samples: &Samples| samples.texels.len() * 4;
        let paint: usize = self.paint.iter().map(of).sum();
        let rest: usize = [&self.holes, &self.density].into_iter().flatten().map(of).sum();
        ((self.heights.len() + self.normals.len()) * 4 + (paint + rest) * 4 / 3) as u64
    }
}

/// How deep the skirts hang: below the edge of a neighbour with a coarser grid.
fn skirt(heights: &[f32], cells: usize, stride: usize, spacing: f32) -> f32 {
    let side = cells + 1;
    let coarse = (stride * 4).min(cells).max(1);
    let mut apart = 0.0_f32;
    let mut edge = |height: &dyn Fn(usize) -> f32| {
        for start in (0..cells).step_by(coarse) {
            let end = (start + coarse).min(cells);
            let (a, b) = (height(start), height(end));
            for index in start + 1..end {
                let straight = a + (b - a) * (index - start) as f32 / (end - start) as f32;
                apart = apart.max((height(index) - straight).abs());
            }
        }
    };
    edge(&|index| heights[index]);
    edge(&|index| heights[cells * side + index]);
    edge(&|index| heights[index * side]);
    edge(&|index| heights[index * side + cells]);
    0.5 + 2.0 * apart + 0.05 * stride as f32 * spacing
}

/// Metres a strip is off the ground at most where it keeps the grass away.
const STRIP_REACH: f64 = 3.0;
/// Metres the grass thins out over at the edge of a strip.
const STRIP_FADE: f64 = 0.75;

/// A stretch of a track or a road the grass keeps away from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    /// One end, in the world, at the height of the rails or of the road.
    pub from: DVec3,
    /// The other end.
    pub to: DVec3,
    /// Half of its width with all that belongs to it, the ballast and its slope or the verge, metres.
    pub half_width: f64,
}

impl Strip {
    pub(crate) fn is_sound(&self) -> bool {
        self.from.is_finite() && self.to.is_finite() && (0.0..1000.0).contains(&self.half_width)
    }

    /// The points of a grid which may be near it.
    pub(crate) fn cells(
        &self,
        corner: DVec2,
        step: f64,
        side: usize,
    ) -> impl Iterator<Item = (usize, usize)> + use<> {
        let reach = self.half_width + STRIP_FADE;
        let (from, to) = (flat(self.from), flat(self.to));
        let low = ((from.min(to) - reach - corner) / step).ceil().max(DVec2::ZERO);
        let high = ((from.max(to) + reach - corner) / step).floor();
        let range = |low: f64, high: f64| {
            let end = if high < 0.0 {
                0
            } else {
                (high as usize).saturating_add(1).min(side)
            };
            (low as usize).min(end)..end
        };
        let along = range(low.x, high.x);
        range(low.y, high.y).flat_map(move |z| along.clone().map(move |x| (x, z)))
    }

    /// The share of the grass it leaves at a place whose ground has the given height.
    pub(crate) fn leaves(&self, place: DVec2, ground: f64) -> f64 {
        let (from, along) = (flat(self.from), flat(self.to) - flat(self.from));
        let length = along.length_squared();
        let t = if length > 1e-9 {
            ((place - from).dot(along) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let height = self.from.y + (self.to.y - self.from.y) * t;
        if (height - ground).abs() > STRIP_REACH {
            return 1.0;
        }
        let distance = place.distance(from + along * t);
        ((distance - self.half_width) / STRIP_FADE).clamp(0.0, 1.0)
    }
}

fn flat(place: DVec3) -> DVec2 {
    DVec2::new(place.x, place.z)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn hills(cells: usize) -> Ground {
        let side = cells + 1;
        let height = |x: i64, z: i64| x as f64 * 0.5 + (z as f64 * 0.7).sin();
        let heights: Vec<f32> = (0..side * side)
            .map(|index| height((index % side) as i64, (index / side) as i64) as f32)
            .collect();
        Ground::new(cells as f64 * 2.0, cells, &heights, &|x, z| Some(height(x, z))).expect("sound ground")
    }

    fn layer(number: u32) -> GroundLayer {
        GroundLayer {
            material: MaterialId(number),
            size: 8.0,
            rotation: 0.0,
        }
    }

    #[test]
    fn the_light_goes_on_over_the_edge() {
        let ground = hills(8);
        assert_eq!((ground.heights.len(), ground.normals.len()), (11 * 11, 81));
        // a slope of 0.5 m to a cell of 2 m, on the edge as inside of it
        for x in [0, 4, 8] {
            let normal = ground.normals[x];
            let up = (1.0 - normal.length_squared()).sqrt();
            assert!((normal.x / up + 0.25).abs() < 1e-5, "{normal}");
        }
        assert_eq!(ground.height(DVec2::new(3.0, 0.0), 16.0), 0.75);
        // level where nobody knows better
        let alone = Ground::new(16.0, 8, &[3.0; 81], &|_, _| None).expect("sound ground");
        assert!(alone.normals.iter().all(|normal| *normal == Vec2::ZERO));
        assert_eq!((alone.low, alone.high, alone.skirts.len()), (3.0, 3.0, 3));
    }

    #[test]
    fn wrong_numbers_are_refused() {
        let nowhere = |_, _| None;
        assert!(Ground::new(10.0, 0, &[0.0], &nowhere).is_err());
        assert!(Ground::new(10.0, 2000, &[0.0], &nowhere).is_err());
        assert!(Ground::new(10.0, 2, &[0.0; 8], &nowhere).is_err());
        assert!(Ground::new(f64::NAN, 1, &[0.0; 4], &nowhere).is_err());
        assert!(Ground::new(10.0, 1, &[0.0, 0.0, f32::NAN, 0.0], &nowhere).is_err());
        let sound = || Ground::new(10.0, 1, &[0.0; 4], &|_, _| Some(f64::NAN)).expect("sound ground");
        assert!(sound().heights.iter().all(|height| *height == 0.0));
        assert!(sound().painted(vec![], 2, &[]).is_err());
        assert!(sound().painted(vec![layer(1); 9], 2, &[0; 36]).is_err());
        assert!(sound().painted(vec![layer(1); 2], 2, &[0; 7]).is_err());
        assert!(sound().painted(vec![layer(1); 2], 1, &[0; 2]).is_err());
        assert!(sound().cut(3, &[0; 4]).is_err());
        assert!(sound().grown(vec![0; 5], 2, &[0; 20]).is_err());
        assert!(sound().grown(vec![0], 2, &[0; 3]).is_err());
    }

    #[test]
    fn planes_become_texels() {
        let weights: Vec<u8> = (0..5 * 4).collect();
        let ground = hills(4)
            .painted((0..5).map(layer).collect(), 2, &weights)
            .expect("sound paint");
        assert_eq!(ground.paint.len(), 2);
        assert_eq!(ground.paint[0].texels[1], [1, 5, 9, 13]);
        assert_eq!(ground.paint[1].texels[3], [19, 0, 0, 0]);
        // one material needs no weights, and nothing cut no holes
        let plain = hills(4)
            .painted(vec![layer(3)], 2, &[255; 4])
            .expect("sound paint");
        assert!(plain.paint.is_empty());
        assert!(plain.cut(2, &[0; 4]).expect("sound holes").holes.is_none());
    }

    #[test]
    fn grass_keeps_away_from_a_track() {
        let grown = || {
            Ground::new(64.0, 4, &[0.0; 25], &|_, _| None)
                .and_then(|ground| ground.grown(vec![0], 129, &[255; 129 * 129]))
                .expect("sound grass")
        };
        let corner = DVec2::new(1024.0, -512.0);
        let strip = |height: f64| Strip {
            from: DVec3::new(corner.x + 32.0, height, corner.y - 10.0),
            to: DVec3::new(corner.x + 32.0, height, corner.y + 74.0),
            half_width: 2.5,
        };
        let mut ground = grown();
        ground.keep_away(corner, 64.0, &[strip(0.5)]);
        let at = |ground: &Ground, x: f64, z: f64| {
            let density = ground.density.as_ref().expect("grass is left");
            density.texels[(z * 2.0) as usize * 129 + (x * 2.0) as usize][0]
        };
        assert_eq!(
            (
                at(&ground, 32.0, 32.0),
                at(&ground, 34.0, 32.0),
                at(&ground, 40.0, 32.0)
            ),
            (0, 0, 255)
        );
        assert!((1..255).contains(&at(&ground, 35.0, 32.0)));
        let mut under = grown();
        under.keep_away(corner, 64.0, &[strip(8.0)]);
        assert_eq!(at(&under, 32.0, 32.0), 255, "a bridge leaves it");
        let mut nonsense = grown();
        nonsense.keep_away(
            corner,
            64.0,
            &[Strip {
                half_width: f64::NAN,
                ..strip(0.0)
            }],
        );
        assert_eq!(nonsense, grown());
    }
}
