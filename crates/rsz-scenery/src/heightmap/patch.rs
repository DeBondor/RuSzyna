// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp, editor/editorTerrainStreamer.cpp
//! Pieces of the ground with a surface of their own: a yard, a platform of beaten earth, a field. And the surface of waters.

use rsz_core::glam::{DVec2, DVec3};
use rsz_text::{leading_f64, leading_i64};

use super::corridor::turned;
use super::manifest::{Manifest, WaterBody, outline, size};
use super::natural_noise;
use super::outline::{bounds, contains, triangulate};
use super::yaml::{Node, Teller};
use crate::Vertex;

/// The most cells the grid of a patch may have: 4 km to both sides in cells of a metre.
const MOST_CELLS: f64 = 16_000_000.0;

/// What a patch lies on.
#[derive(Clone, Debug, PartialEq)]
pub enum PatchGround {
    /// Heights of its own, those the ground had when it was cut out. The ground has a hole there.
    Own {
        /// The first point of its grid (x, z).
        origin: DVec2,
        /// Metres from a point to the next.
        spacing: f64,
        /// Points along x.
        columns: usize,
        /// Points along z.
        rows: usize,
        /// The heights, rows along z.
        heights: Vec<f32>,
    },
    /// The ground, whose heights it follows.
    Follows {
        /// The cells of its mesh, metres.
        spacing: f64,
    },
    /// It is painted onto the ground, and the paint of the squares has it already: there is no mesh of it.
    Painted {
        /// Metres it blends into the ground over, across its outline.
        feather: f32,
        /// Metres its edge is shifted by.
        noise: f32,
        /// The length of the waves of the edge.
        noise_scale: f32,
    },
}

/// What becomes of the grass on a painted patch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatchGrass {
    /// It stays as it grows.
    #[default]
    Stays,
    /// There is none.
    Taken,
    /// This kind of the palette grows there.
    Kind(u16),
}

/// A piece of the ground with a surface of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Its name.
    pub name: String,
    /// Its material. `None`: the first of the ground.
    pub material: Option<String>,
    /// The size the texture repeats at, metres. `None`: the one the material has, or 8 m.
    pub size: Option<f32>,
    /// How far the texture is turned, degrees, counterclockwise as seen from above.
    pub rotation: f32,
    /// Metres it lies above its ground.
    pub lift: f32,
    /// Its edge (x, z), three points at least.
    pub outline: Vec<DVec2>,
    /// What it lies on.
    pub ground: PatchGround,
    /// The grass on a painted one.
    pub grass: PatchGrass,
    /// How a field is tilled, in the words of the editor of the original.
    pub field: Option<String>,
}

fn grass(number: f64) -> PatchGrass {
    match number as i64 {
        -1 => PatchGrass::Taken,
        kind @ 0.. => u16::try_from(kind).map_or(PatchGrass::Stays, PatchGrass::Kind),
        _ => PatchGrass::Stays,
    }
}

/// Reads a patch of the description. Nothing without an outline, or with too few heights.
pub(super) fn read_patch(entry: &Node, teller: &Teller<'_>) -> Option<Patch> {
    let number = |key, usual| entry.number_of(key, teller).unwrap_or(usual);
    let flag = |key| entry.flag_of(key, teller).unwrap_or(false);
    let grid = entry.get("grid").and_then(|grid| grid.numbers::<5>(teller));
    let ground = if flag("paint") {
        PatchGround::Painted {
            feather: number("feather", 1.0).max(0.0) as f32,
            noise: number("noise", 0.0).max(0.0) as f32,
            noise_scale: number("noise_scale", 4.0).max(0.5) as f32,
        }
    } else if flag("follow") {
        let usual = grid.map_or(2.0, |[_, _, spacing, ..]| spacing);
        PatchGround::Follows {
            spacing: number("spacing", usual).max(0.1),
        }
    } else {
        let [x, z, spacing, columns, rows] = grid?;
        let heights = entry.list_of("heights").iter();
        let ground = PatchGround::Own {
            origin: DVec2::new(x, z),
            spacing: number("spacing", spacing).max(0.1),
            columns: columns.max(0.0) as usize,
            rows: rows.max(0.0) as usize,
            heights: heights
                .map(|height| height.number(teller).unwrap_or(0.0) as f32)
                .collect(),
        };
        if !ground.is_whole() {
            let message = "the piece of the ground has not as many heights as its grid, it is left out";
            // the original leaves it out in silence
            teller.info(entry.line, message);
            return None;
        }
        ground
    };
    let patch = Patch {
        name: entry.text_of("name").unwrap_or_default(),
        material: entry.text_of("material"),
        size: size(entry, teller),
        rotation: number("rotation", 0.0) as f32,
        lift: number("lift", 0.0) as f32,
        outline: outline(entry, teller),
        ground,
        grass: grass(number("grass", -2.0)),
        field: entry.text_of("field"),
    };
    (patch.outline.len() >= 3).then_some(patch)
}

/// Reads the file with many patches: one in a line, its fields between tabs. They all follow the ground, or are painted on it.
pub(super) fn read_patches_file(text: &str, patches: &mut Vec<Patch>) {
    for line in text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 {
            continue;
        }
        let number = |index: usize| {
            let field = fields.get(index).copied().unwrap_or_default();
            leading_f64(field).map_or(0.0, |(number, _)| number)
        };
        let text = |index: usize| fields.get(index).copied().unwrap_or_default().to_owned();
        // the first of these files had the outline right after the spacing
        let has_kind = fields.len() >= 11 && matches!(fields[6], "paint" | "surface");
        let outline = fields
            .get(if has_kind { 10 } else { 6 })
            .copied()
            .unwrap_or_default();
        let numbers: Vec<f64> = outline
            .split_ascii_whitespace()
            .map_while(|word| word.parse().ok().filter(|number: &f64| number.is_finite()))
            .collect();
        let points = numbers.as_chunks::<2>().0.iter();
        let kind = fields.get(12).filter(|_| has_kind);
        let kind = kind.and_then(|kind| leading_i64(kind));
        let patch = Patch {
            name: text(0),
            material: Some(text(1)).filter(|material| !material.is_empty()),
            size: Some(number(2) as f32).filter(|size| *size > 0.0),
            rotation: number(3) as f32,
            lift: number(4) as f32,
            outline: points.map(|point| DVec2::from_array(*point)).collect(),
            ground: if has_kind && fields[6] == "paint" {
                PatchGround::Painted {
                    feather: number(7).max(0.0) as f32,
                    noise: number(8).max(0.0) as f32,
                    noise_scale: number(9).max(0.5) as f32,
                }
            } else {
                PatchGround::Follows {
                    spacing: number(5).max(0.1),
                }
            },
            grass: kind.map_or(PatchGrass::Stays, |(kind, _)| grass(kind as f64)),
            field: Some(text(13)).filter(|field| has_kind && !field.is_empty()),
        };
        if patch.outline.len() >= 3 {
            patches.push(patch);
        }
    }
}

/// The grid a mesh is laid on.
struct Grid {
    origin: DVec2,
    step: f64,
    /// Cells along x and z.
    cells: (usize, usize),
}

impl PatchGround {
    fn is_whole(&self) -> bool {
        match self {
            Self::Own {
                columns,
                rows,
                heights,
                ..
            } => *columns >= 2 && *rows >= 2 && columns.checked_mul(*rows) == Some(heights.len()),
            _ => true,
        }
    }

    /// The height kept at the point; past the grid that of its edge.
    fn own_height(&self, point: DVec2) -> Option<f64> {
        let Self::Own {
            origin,
            spacing,
            columns,
            rows,
            heights,
        } = self
        else {
            return None;
        };
        if !self.is_whole() {
            return None;
        }
        let last = DVec2::new((columns - 1) as f64, (rows - 1) as f64);
        let at = ((point - *origin) / *spacing).clamp(DVec2::ZERO, last);
        let cell = at.floor().min(last - DVec2::ONE);
        let t = at - cell;
        let (x, z) = (cell.x as usize, cell.y as usize);
        let height = |x: usize, z: usize| heights.get(z * columns + x).copied().map(f64::from);
        let row = |z| Some(height(x, z)? * (1.0 - t.x) + height(x + 1, z)? * t.x);
        Some(row(z)? * (1.0 - t.y) + row(z + 1)? * t.y)
    }
}

impl Patch {
    /// The box around it (x, z).
    pub fn bounds(&self) -> (DVec2, DVec2) {
        bounds(&self.outline)
    }

    /// The material it is drawn with.
    pub fn material_of<'p>(&'p self, manifest: &'p Manifest) -> &'p str {
        let first = manifest.layers.first().map(|layer| layer.material.as_str());
        self.material.as_deref().or(first).unwrap_or("grass")
    }

    /// The height of its surface at the point; `ground` tells that of the terrain.
    fn height(&self, point: DVec2, ground: &dyn Fn(DVec2) -> Option<f64>) -> Option<f64> {
        let height = match &self.ground {
            PatchGround::Own { .. } => self.ground.own_height(point),
            _ => ground(point),
        };
        height.map(|height| height + f64::from(self.lift))
    }

    /// How strongly a painted patch covers the point, 0 to 1.
    pub fn strength(&self, point: DVec2) -> f64 {
        let PatchGround::Painted {
            feather,
            noise,
            noise_scale,
        } = self.ground
        else {
            return f64::from(u8::from(contains(&self.outline, point)));
        };
        let [feather, noise] = [feather, noise].map(f64::from);
        let inside = contains(&self.outline, point);
        if feather <= 0.0 && noise <= 0.0 {
            return f64::from(u8::from(inside));
        }
        let mut nearest = f64::MAX;
        let mut before = self.outline.last().copied().unwrap_or_default();
        for &corner in &self.outline {
            let run = before - corner;
            let length = run.dot(run);
            let t = if length > 1e-12 {
                ((point - corner).dot(run) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            nearest = nearest.min((point - (corner + run * t)).length());
            before = corner;
        }
        let mut distance = if inside { nearest } else { -nearest };
        if noise > 0.0 {
            distance += noise * natural_noise(point.x, point.y, f64::from(noise_scale), 0);
        }
        if feather <= 0.0 {
            return f64::from(u8::from(distance > 0.0));
        }
        // the blend goes across the outline, half of it inside
        let t = ((distance + feather * 0.5) / feather).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn grid(&self) -> Option<Grid> {
        match &self.ground {
            PatchGround::Painted { .. } => None,
            PatchGround::Own {
                origin,
                spacing,
                columns,
                rows,
                ..
            } => self.ground.is_whole().then(|| Grid {
                origin: *origin,
                step: *spacing,
                cells: (columns - 1, rows - 1),
            }),
            PatchGround::Follows { spacing } => {
                let (low, high) = self.bounds();
                let step = spacing.max(0.25);
                // laid from 0, as the grids of the squares are
                let origin = (low / step).floor() * step;
                let cells = ((high - origin) / step).ceil();
                (cells.x * cells.y <= MOST_CELLS && cells.min_element() >= 1.0).then_some(Grid {
                    origin,
                    step,
                    cells: (cells.x as usize, cells.y as usize),
                })
            }
        }
    }
}

/// The triangles of a patch, facing up, in the world. The cells of its grid inside of the outline are two triangles each, cut as those
/// of the squares are, and those the outline runs through are clipped to it. `ground` tells the height of the terrain; a triangle over
/// no ground is left out. None for a painted patch.
pub fn patch_triangles(patch: &Patch, ground: &dyn Fn(DVec2) -> Option<f64>) -> Vec<[DVec3; 3]> {
    let mut triangles = Vec::new();
    let Some(grid) = patch.grid() else {
        return triangles;
    };
    let (outline, step, (across, along)) = (&patch.outline, grid.step, grid.cells);
    if (across * along) as f64 > MOST_CELLS || outline.len() < 3 {
        return triangles;
    }
    let mut at_edge = vec![false; across * along];
    let mut before = outline.last().copied().unwrap_or_default();
    for &corner in outline {
        let samples = ((corner - before).length() / (step * 0.25))
            .ceil()
            .clamp(1.0, 1e7) as usize;
        for index in 0..=samples {
            let point = before.lerp(corner, index as f64 / samples as f64);
            let cell = ((point - grid.origin) / step).floor();
            for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
                let (x, z) = (cell.x as i64 + dx, cell.y as i64 + dz);
                if (0..across as i64).contains(&x) && (0..along as i64).contains(&z) {
                    at_edge[z as usize * across + x as usize] = true;
                }
            }
        }
        before = corner;
    }
    let mut emit = |polygon: &[DVec2]| {
        // counterclockwise on paper is facing down
        for triangle in triangulate(polygon).as_chunks::<3>().0 {
            let corners = [triangle[2], triangle[1], triangle[0]].map(|index| {
                let point = polygon[index as usize];
                Some(DVec3::new(point.x, patch.height(point, ground)?, point.y))
            });
            if let [Some(a), Some(b), Some(c)] = corners {
                triangles.push([a, b, c]);
            }
        }
    };
    for z in 0..along {
        for x in 0..across {
            let a = grid.origin + DVec2::new(x as f64, z as f64) * step;
            let (b, c, d) = (
                a + DVec2::new(step, 0.0),
                a + DVec2::splat(step),
                a + DVec2::new(0.0, step),
            );
            if at_edge[z * across + x] {
                emit(&clip(outline, [a, b, d]));
                emit(&clip(outline, [b, c, d]));
            } else if contains(outline, a + DVec2::splat(0.5 * step)) {
                emit(&[a, b, d]);
                emit(&[b, c, d]);
            }
        }
    }
    triangles
}

/// The part of the outline inside of a triangle, whose corners are counterclockwise.
fn clip(outline: &[DVec2], triangle: [DVec2; 3]) -> Vec<DVec2> {
    let mut polygon = outline.to_vec();
    for side in 0..3 {
        let (p, q) = (triangle[side], triangle[(side + 1) % 3]);
        let left = |point: DVec2| (q.x - p.x) * (point.y - p.y) - (q.y - p.y) * (point.x - p.x);
        let mut inside = Vec::with_capacity(polygon.len() + 1);
        for (index, &a) in polygon.iter().enumerate() {
            let b = polygon[(index + 1) % polygon.len()];
            let (at_a, at_b) = (left(a), left(b));
            if at_a >= 0.0 {
                inside.push(a);
            }
            if (at_a >= 0.0) != (at_b >= 0.0) {
                inside.push(a + (b - a) * (at_a / (at_a - at_b)));
            }
        }
        polygon = inside;
        if polygon.len() < 3 {
            break;
        }
    }
    // the clipping leaves points right beside each other
    const TOGETHER: f64 = 1e-3;
    polygon.dedup_by(|b, a| (*a - *b).length() <= TOGETHER);
    while polygon.len() > 1 && (polygon[0] - polygon[polygon.len() - 1]).length() <= TOGETHER {
        polygon.pop();
    }
    polygon
}

/// Triangles in the world as vertices relative to `origin`. `repeat` is the size of the texture in metres, for a patch or a water
/// which has none of its own that of the material, or 8 m.
pub fn flat_triangles(
    triangles: &[[DVec3; 3]],
    origin: DVec3,
    patch: &Patch,
    repeat: f64,
    ground: &dyn Fn(DVec2) -> Option<f64>,
) -> Vec<Vertex> {
    let (start, spacing) = match &patch.ground {
        PatchGround::Own { origin, spacing, .. } => (*origin, *spacing),
        PatchGround::Follows { spacing } => (DVec2::ZERO, *spacing),
        PatchGround::Painted { .. } => (DVec2::ZERO, 1.0),
    };
    let along = turned(patch.rotation);
    let away = (spacing * 0.5).max(0.25);
    let normal = |point: DVec2| {
        let height = |x: f64, z: f64| patch.height(point + DVec2::new(x, z), ground);
        let slopes = || {
            Some((
                height(away, 0.0)? - height(-away, 0.0)?,
                height(0.0, away)? - height(0.0, -away)?,
            ))
        };
        let (x, z) = slopes().unwrap_or((0.0, 0.0));
        DVec3::new(-x / (2.0 * away), 1.0, -z / (2.0 * away)).normalize()
    };
    let repeat = repeat.max(1e-3);
    let points = triangles.iter().flatten();
    points
        .map(|point| {
            let place = DVec2::new(point.x, point.z);
            let local = place - start;
            Vertex {
                position: (*point - origin).as_vec3().to_array(),
                normal: normal(place).as_vec3().to_array(),
                uv: [
                    (local.dot(along) / repeat) as f32,
                    (-local.dot(along.perp()) / repeat) as f32,
                ],
            }
        })
        .collect()
}

/// The triangles of a water as numbers of the points of its outline, counterclockwise as seen on paper.
fn water_indices(water: &WaterBody) -> Vec<u32> {
    let outline = &water.outline;
    let fits = 2 * water.levels.len() == outline.len();
    let Some(last) = (outline.len() as u32).checked_sub(1).filter(|_| fits) else {
        return triangulate(outline);
    };
    let turned_right = |[a, b, c]: [u32; 3]| {
        let [from, one, other] = [a, b, c].map(|index| outline[index as usize]);
        let is_counterclockwise = (one - from).perp_dot(other - from) >= 0.0;
        if is_counterclockwise { [a, b, c] } else { [a, c, b] }
    };
    // from pair to pair of the banks
    (1..water.levels.len() as u32)
        .flat_map(|i| [[i - 1, i, last - i], [i - 1, last - i, last - i + 1]])
        .flat_map(turned_right)
        .collect()
}

/// The surface of a water, facing up: what its vertices are relative to, and three of them for each triangle. `repeat` is the size of
/// its texture in metres.
pub fn water_triangles(water: &WaterBody, repeat: f64) -> (DVec3, Vec<Vertex>) {
    let count = water.outline.len().max(1) as f64;
    let middle = water.outline.iter().sum::<DVec2>() / count;
    let repeat = repeat.max(1e-3);
    let indices = water_indices(water);
    let vertices = indices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|triangle| [triangle[2], triangle[1], triangle[0]])
        .map(|index| {
            let local = water.outline[index as usize] - middle;
            Vertex {
                position: [
                    local.x as f32,
                    (water.level_at(index as usize) - water.level) as f32,
                    local.y as f32,
                ],
                normal: [0.0, 1.0, 0.0],
                uv: [(local.x / repeat) as f32, (-local.y / repeat) as f32],
            }
        });
    (DVec3::new(middle.x, water.level, middle.y), vertices.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(ground: PatchGround, outline: &[(f64, f64)]) -> Patch {
        Patch {
            name: "p".into(),
            material: None,
            size: None,
            rotation: 0.0,
            lift: 0.5,
            outline: outline.iter().map(|(x, z)| DVec2::new(*x, *z)).collect(),
            ground,
            grass: PatchGrass::Stays,
            field: None,
        }
    }

    fn area(triangles: &[[DVec3; 3]]) -> f64 {
        triangles
            .iter()
            .map(|[a, b, c]| {
                let across = (*b - *a).cross(*c - *a);
                assert!(across.y >= 0.0, "it faces down");
                across.y / 2.0
            })
            .sum()
    }

    #[test]
    fn a_piece_which_follows_the_ground_fills_its_outline() {
        let ground = |point: DVec2| Some(point.x * 0.1);
        // an L of 40 x 40 without a corner of 25 x 25, turned out of the grid a bit
        let outline = [
            (0.3, 0.2),
            (40.3, 0.2),
            (40.3, 15.2),
            (15.3, 15.2),
            (15.3, 40.2),
            (0.3, 40.2),
        ];
        let patch = patch(PatchGround::Follows { spacing: 2.0 }, &outline);
        let triangles = patch_triangles(&patch, &ground);
        assert!((area(&triangles) - 975.0).abs() < 0.5, "{}", area(&triangles));
        assert!(
            triangles
                .iter()
                .flatten()
                .all(|point| (point.y - point.x * 0.1 - 0.5).abs() < 1e-9)
        );
        let origin = DVec3::new(0.0, 1.0, 0.0);
        let vertices = flat_triangles(&triangles, origin, &patch, 4.0, &ground);
        assert_eq!(vertices.len(), triangles.len() * 3);
        let vertex = vertices[0];
        assert!((vertex.uv[0] - vertex.position[0] / 4.0).abs() < 1e-6);
        assert!((vertex.uv[1] + vertex.position[2] / 4.0).abs() < 1e-6);
        assert!(vertex.normal[0] < -0.09 && vertex.normal[2].abs() < 1e-6);
        // nothing where there is no ground
        assert!(patch_triangles(&patch, &|_| None).is_empty());
    }

    #[test]
    fn a_piece_with_heights_of_its_own_keeps_them() {
        let ground = PatchGround::Own {
            origin: DVec2::ZERO,
            spacing: 10.0,
            columns: 2,
            rows: 2,
            heights: vec![0.0, 10.0, 0.0, 10.0],
        };
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let patch = patch(ground, &square);
        let triangles = patch_triangles(&patch, &|_| None);
        assert!((area(&triangles) - 100.0).abs() < 1e-6);
        assert!(
            triangles
                .iter()
                .flatten()
                .all(|point| (point.y - point.x - 0.5).abs() < 1e-9)
        );
        assert_eq!(patch.strength(DVec2::new(5.0, 5.0)), 1.0);
    }

    #[test]
    fn paint_blends_across_its_outline() {
        let ground = PatchGround::Painted {
            feather: 2.0,
            noise: 0.0,
            noise_scale: 4.0,
        };
        let patch = patch(ground, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        let at = |x| patch.strength(DVec2::new(x, 5.0));
        assert_eq!([at(-1.0), at(0.0), at(1.0), at(5.0)], [0.0, 0.5, 1.0, 1.0]);
        assert!(patch_triangles(&patch, &|_| Some(0.0)).is_empty());
    }

    #[test]
    fn a_huge_piece_takes_no_memory() {
        let patch = patch(
            PatchGround::Follows { spacing: 0.1 },
            &[(0.0, 0.0), (1e9, 0.0), (1e9, 1e9)],
        );
        assert!(patch_triangles(&patch, &|_| Some(0.0)).is_empty());
    }

    #[test]
    fn water_lies_level() {
        let water = WaterBody {
            level: 7.0,
            outline: [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]
                .map(|(x, z)| DVec2::new(x, z))
                .to_vec(),
            ..WaterBody::default()
        };
        let (origin, vertices) = water_triangles(&water, 8.0);
        assert_eq!((origin, vertices.len()), (DVec3::new(4.0, 7.0, 4.0), 6));
        for vertex in &vertices {
            assert_eq!((vertex.position[1], vertex.normal), (0.0, [0.0, 1.0, 0.0]));
            assert_eq!(vertex.uv, [vertex.position[0] / 8.0, -vertex.position[2] / 8.0]);
        }
        let triangles: Vec<_> = vertices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| {
                triangle.map(|vertex| origin + rsz_core::glam::Vec3::from(vertex.position).as_dvec3())
            })
            .collect();
        assert!((area(&triangles) - 64.0).abs() < 1e-6);
    }

    /// The stream of `tests/unit/test_geo_layers.cpp`.
    #[test]
    fn the_water_of_a_stream_goes_down() {
        let (near, far) = (4.5, -4.5);
        let water = WaterBody {
            level: 8.0,
            levels: vec![10.0, 9.0, 8.0],
            outline: [
                (0.0, near),
                (50.0, near),
                (100.0, near),
                (100.0, far),
                (50.0, far),
                (0.0, far),
            ]
            .map(|(x, z)| DVec2::new(x, z))
            .to_vec(),
            ..WaterBody::default()
        };
        let (origin, vertices) = water_triangles(&water, 8.0);
        assert_eq!((origin, vertices.len()), (DVec3::new(50.0, 8.0, 0.0), 12));
        let mut area = 0.0;
        for triangle in vertices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|vertex| rsz_core::glam::Vec3::from(vertex.position).as_dvec3());
            // all face up
            let up = (b - a).cross(c - a).y;
            assert!(up > 0.0);
            area += 0.5 * up;
            for corner in [a, b, c] {
                assert_eq!(corner.y, 2.0 - (corner.x + 50.0) / 50.0);
            }
        }
        assert!((area - 100.0 * 2.0 * (3.0 + 1.5)).abs() < 1e-6);
        // the banks the other way round face up as well
        let turned = WaterBody {
            outline: water
                .outline
                .iter()
                .map(|point| DVec2::new(point.x, -point.y))
                .collect(),
            ..water
        };
        for triangle in water_triangles(&turned, 8.0).1.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|vertex| rsz_core::glam::Vec3::from(vertex.position));
            assert!((b - a).cross(c - a).y > 0.0);
        }
    }
}
