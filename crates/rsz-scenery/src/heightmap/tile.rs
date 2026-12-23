// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp
//! A square of the ground.

use rsz_core::glam::{DVec2, DVec3};

use super::{TILE, TileKey, valid_spacing};

/// A square of the ground, 250 m wide. Its rows go along x from the corner with the lowest coordinates, one after another along z.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    /// Which one it is.
    pub key: TileKey,
    /// How many cells it has along a side. The points are one more.
    pub cells: usize,
    /// The heights at its points, metres, those of its edges included, which its neighbours have too.
    pub heights: Vec<f32>,
    /// The heights before the corridors of tracks and roads were cut in. Empty where none reaches it, or they weren't asked for.
    pub base: Vec<f32>,
    /// What was changed by hand on top of the corridors, to be added. Empty without a `base`.
    pub adjust: Vec<f32>,
    /// The materials of the palette on it, the numbers of [`Manifest::layers`](super::Manifest::layers), one at least.
    pub layers: Vec<u16>,
    /// How the materials are mixed. `None`: the first covers all of it.
    pub paint: Option<TilePaint>,
    /// Where it is cut out.
    pub holes: Option<TileHoles>,
    /// What grows on it.
    pub grass: Option<TileGrass>,
}

/// How much there is of each material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TilePaint {
    /// Samples along a side.
    pub side: usize,
    /// All samples of the first material, then those of the second and so on. The weights at a place add up to 255.
    pub weights: Vec<u8>,
}

/// Where the ground is cut out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileHoles {
    /// Samples along a side.
    pub side: usize,
    /// 255 where it is cut and 0 where it stays. The edge is where the value between the samples is a half.
    pub mask: Vec<u8>,
}

/// What grows on the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileGrass {
    /// Samples along a side.
    pub side: usize,
    /// The kinds, the numbers of [`Manifest::grass`](super::Manifest::grass).
    pub kinds: Vec<u16>,
    /// All samples of the first kind, then those of the second and so on: 255 for as dense as the kind grows.
    pub density: Vec<u8>,
}

/// Where a point is among samples: the one before it along both sides, and how far on to the next, 0 to 1.
fn between(point: DVec2, last: usize) -> (usize, usize, DVec2) {
    let at = (point / TILE * last as f64).clamp(DVec2::ZERO, DVec2::splat(last as f64));
    let before = |along: f64| (along as usize).min(last.saturating_sub(1));
    let (x, z) = (before(at.x), before(at.y));
    (x, z, at - DVec2::new(x as f64, z as f64))
}

/// The value at a point, led between the four samples around it.
fn led(samples: &[u8], side: usize, point: DVec2) -> f64 {
    let (x, z, t) = between(point, side.saturating_sub(1));
    let at = |x: usize, z: usize| f64::from(samples.get(z * side + x).copied().unwrap_or(0));
    let row = |z: usize| at(x, z) * (1.0 - t.x) + at(x + 1, z) * t.x;
    row(z) * (1.0 - t.y) + row(z + 1) * t.y
}

impl TileHoles {
    /// Whether the ground is cut out all over the cells from `from` up to `to`, of `cells` along the side of the square.
    fn cut(&self, from: (usize, usize), to: (usize, usize), cells: usize) -> bool {
        let last = self.side.saturating_sub(1);
        let ratio = last as f64 / cells.max(1) as f64;
        // every sample the ground of the cells is led from has to be cut
        let range = |from: usize, to: usize| {
            let first = (from as f64 * ratio + 1e-9).floor() as usize;
            first.min(last)..=((to as f64 * ratio - 1e-9).ceil() as usize).min(last)
        };
        range(from.1, to.1).all(|z| {
            range(from.0, to.0).all(|x| {
                self.mask
                    .get(z * self.side + x)
                    .is_some_and(|sample| *sample >= 128)
            })
        })
    }
}

impl Tile {
    /// An even square of the first material.
    pub fn flat(key: TileKey, spacing: f32, height: f32) -> Self {
        let cells = (TILE / f64::from(valid_spacing(spacing))).round() as usize;
        Self {
            key,
            cells,
            heights: vec![height; (cells + 1) * (cells + 1)],
            layers: vec![0],
            ..Self::default()
        }
    }

    /// Points along a side.
    pub fn side(&self) -> usize {
        self.cells + 1
    }

    /// Metres from a point to the next.
    pub fn spacing(&self) -> f64 {
        TILE / self.cells.max(1) as f64
    }

    /// The height of a point of the grid. 0 where there is none.
    pub(super) fn at(&self, x: usize, z: usize) -> f32 {
        self.heights.get(z * self.side() + x).copied().unwrap_or(0.0)
    }

    /// Whether the point (x, z) is on it, its edges included.
    pub fn contains(&self, point: DVec2) -> bool {
        let local = point - self.key.corner();
        local.cmpge(DVec2::ZERO).all() && local.cmple(DVec2::splat(TILE)).all()
    }

    /// The height of the ground at the point (x, z), as the mesh at the finest level has it. `None` outside of the square and in
    /// a hole.
    pub fn height(&self, point: DVec2) -> Option<f64> {
        (self.contains(point) && !self.is_hole(point)).then(|| self.height_of_grid(point))
    }

    /// The same as if there were no holes. A point outside gets the height of the nearest one on the square.
    pub fn height_of_grid(&self, point: DVec2) -> f64 {
        let (x, z, t) = between(point - self.key.corner(), self.cells);
        let at = |x: usize, z: usize| f64::from(self.at(x, z));
        let (far_x, far_z) = (at(x + 1, z), at(x, z + 1));
        // a cell is two triangles, on both sides of the line from its corner (x, z + 1) to (x + 1, z)
        if t.x + t.y <= 1.0 {
            let near = at(x, z);
            near + t.x * (far_x - near) + t.y * (far_z - near)
        } else {
            let far = at(x + 1, z + 1);
            far + (1.0 - t.x) * (far_z - far) + (1.0 - t.y) * (far_x - far)
        }
    }

    /// Whether the ground is cut out at the point.
    pub fn is_hole(&self, point: DVec2) -> bool {
        self.holes
            .as_ref()
            .is_some_and(|holes| led(&holes.mask, holes.side, point - self.key.corner()) / 255.0 > 0.5)
    }

    /// Whether the cells from one up to another (not itself) are cut out as a whole.
    pub(super) fn is_cut(&self, from: (usize, usize), to: (usize, usize)) -> bool {
        self.holes
            .as_ref()
            .is_some_and(|holes| holes.cut(from, to, self.cells))
    }

    /// The material there is most of at the point, as a number of the palette: what a step sounds like there.
    pub fn layer_at(&self, point: DVec2) -> u16 {
        let first = self.layers.first().copied().unwrap_or(0);
        let Some(paint) = &self.paint else {
            return first;
        };
        let plane = paint.side * paint.side;
        let local = point - self.key.corner();
        let mut most = (0.0, first);
        for (layer, weights) in self.layers.iter().zip(paint.weights.chunks_exact(plane.max(1))) {
            let weight = led(weights, paint.side, local);
            if weight > most.0 {
                most = (weight, *layer);
            }
        }
        most.1
    }

    /// The lowest and the highest height.
    pub fn range(&self) -> (f32, f32) {
        let bounds = (f32::INFINITY, f32::NEG_INFINITY);
        self.heights.iter().fold(bounds, |(low, high), height| {
            (low.min(*height), high.max(*height))
        })
    }

    /// The triangles of the ground in the box (x, z), at the finest level, facing up. The cells which are cut out as a whole
    /// aren't there.
    pub fn triangles(&self, low: DVec2, high: DVec2) -> Vec<[DVec3; 3]> {
        let (corner, step) = (self.key.corner(), self.spacing());
        let range = |low: f64, high: f64| {
            let first = ((low / step).floor()).clamp(0.0, self.cells as f64) as usize;
            first..((high / step).ceil()).clamp(0.0, self.cells as f64) as usize
        };
        let (low, high) = (low - corner, high - corner);
        let point = |x: usize, z: usize| {
            DVec3::new(
                corner.x + x as f64 * step,
                f64::from(self.at(x, z)),
                corner.y + z as f64 * step,
            )
        };
        let mut triangles = Vec::new();
        for z in range(low.y, high.y) {
            for x in range(low.x, high.x) {
                if self.is_cut((x, z), (x + 1, z + 1)) {
                    continue;
                }
                let [a, b, c, d] = [point(x, z), point(x + 1, z), point(x, z + 1), point(x + 1, z + 1)];
                triangles.extend([[a, c, b], [d, b, c]]);
            }
        }
        triangles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope() -> Tile {
        let mut tile = Tile::flat(TileKey { x: 1, z: -1 }, 5.0, 0.0);
        let side = tile.side();
        for (index, height) in tile.heights.iter_mut().enumerate() {
            let (x, z) = (index % side, index / side);
            // a valley in the middle of the first cell
            *height = if (x, z) == (0, 0) { 10.0 } else { x as f32 };
        }
        tile
    }

    #[test]
    fn heights_lie_on_the_triangles() {
        let tile = slope();
        let height = |x, z| tile.height(DVec2::new(x, z));
        assert_eq!(height(250.0, -250.0), Some(10.0));
        assert_eq!(height(500.0, 0.0), Some(50.0));
        assert_eq!(height(252.5, -247.5), Some(0.5));
        // on the other side of the line the first corner doesn't matter
        assert_eq!(height(254.0, -246.0), Some(0.8));
        assert_eq!(height(251.0, -250.0), Some(8.2));
        assert_eq!((height(249.9, -10.0), height(260.0, 0.1)), (None, None));
        assert_eq!(tile.height_of_grid(DVec2::new(900.0, 900.0)), 50.0);
        assert_eq!(tile.range(), (0.0, 50.0));
        for [a, b, c] in tile.triangles(DVec2::new(250.0, -250.0), DVec2::new(261.0, -240.0)) {
            assert!((b - a).cross(c - a).y > 0.0);
            let middle = (a + b + c) / 3.0;
            assert!((height(middle.x, middle.z).unwrap() - middle.y).abs() < 1e-9);
        }
        assert_eq!(tile.triangles(DVec2::splat(-1e9), DVec2::splat(1e9)).len(), 5000);
        assert_eq!(
            tile.triangles(DVec2::new(251.0, -249.0), DVec2::new(252.0, -248.0))
                .len(),
            2
        );
        assert_eq!(tile.triangles(DVec2::splat(600.0), DVec2::splat(700.0)).len(), 0);
    }

    #[test]
    fn holes_are_not_ground() {
        let mut tile = Tile::flat(TileKey::default(), 5.0, 1.0);
        let side = 251;
        let cut = |x: usize, z: usize| (100..=120).contains(&x) && (100..=112).contains(&z);
        tile.holes = Some(TileHoles {
            side,
            mask: (0..side * side)
                .map(|index| if cut(index % side, index / side) { 255 } else { 0 })
                .collect(),
        });
        assert_eq!(tile.height(DVec2::new(110.0, 105.0)), None);
        assert_eq!(tile.height(DVec2::new(120.4, 105.0)), None);
        assert_eq!(tile.height(DVec2::new(120.6, 105.0)), Some(1.0));
        assert!(tile.is_cut((20, 20), (24, 22)) && !tile.is_cut((20, 20), (24, 23)));
        assert_eq!(
            tile.triangles(DVec2::ZERO, DVec2::splat(TILE)).len(),
            5000 - 2 * 4 * 2
        );
    }

    #[test]
    fn the_material_there_is_most_of() {
        let mut tile = Tile::flat(TileKey::default(), 5.0, 1.0);
        assert_eq!(tile.layer_at(DVec2::ZERO), 0);
        tile.layers = vec![4, 9];
        tile.paint = Some(TilePaint {
            side: 2,
            weights: vec![255, 0, 255, 0, 0, 255, 0, 255],
        });
        assert_eq!(tile.layer_at(DVec2::new(100.0, 30.0)), 4);
        assert_eq!(tile.layer_at(DVec2::new(140.0, 30.0)), 9);
    }
}
