// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/meshlevels.h, rendering/meshlevels.cpp, model/Model3d.cpp
//! Simplified levels of detail for meshes of `.e3d` and `.t3d` models, built on load with `meshopt-pure`.

use rsz_core::glam::Mat4;

use crate::geometry::Vertex;
use crate::model::{Kind, Model};

/// Allowed geometric error for each simplified level, in metres: about one pixel of a 1080-line view at 7, 26, 100 and 420 m
/// (`rendering/meshlevels.cpp:25`).
pub const LEVEL_ERRORS: [f32; 4] = [0.005, 0.02, 0.08, 0.32];

/// Upper limit of the pixel-error setting `gfx.models.simplify` (`utilities/Globals.cpp:2792`).
pub const MAX_PIXEL_ERROR: f32 = 16.0;

/// Meshes with fewer indices (64 triangles) are left alone: their draw call costs more than their triangles
/// (`rendering/meshlevels.cpp:27`).
const SMALLEST_INDEX_COUNT: usize = 3 * 64;

/// A level is kept only when it keeps at most this share of the triangles of the one before (`rendering/meshlevels.cpp:29`).
const WORTHWHILE: f32 = 0.75;

/// How many metres a turn of the normal by its whole length counts as (`rendering/meshlevels.cpp:31`).
const NORMAL_WEIGHT: f32 = 0.02;

/// A simplified mesh: how far it may lie from the full one (metres), and its own compacted vertices and indices.
#[derive(Clone, Debug, PartialEq)]
pub struct SimplifiedMesh {
    /// Upper bound of the distance from the full mesh, metres.
    pub error: f32,
    /// Vertices used by [`Self::indices`], in order of first use.
    pub vertices: Vec<Vertex>,
    /// Triangle indices into [`Self::vertices`], ordered for the GPU vertex cache.
    pub indices: Vec<u32>,
}

/// Puts triangles in the order the vertex cache of the GPU takes best; vertices stay where they are
/// (`rendering/meshlevels.cpp:72`).
pub fn order_triangles(indices: &mut [u32], vertex_count: usize) {
    if !indices.len().is_multiple_of(3) || indices.iter().any(|&index| index as usize >= vertex_count) {
        return;
    }
    let _ = meshoptimizer::optimize_vertex_cache_in_place(indices, indices.len(), vertex_count);
}

/// Generates up to four simplified levels of an indexed triangle list, each coarser than the one before.
/// `scale` is how many metres a unit of the mesh is. Returns empty for a mesh too small to gain from levels,
/// with invalid indices, non-positive scale, or any non-finite vertex attribute (`rendering/meshlevels.cpp:78`).
pub fn make_mesh_levels(vertices: &[Vertex], indices: &[u32], scale: f32) -> Vec<SimplifiedMesh> {
    let mut levels = Vec::new();
    if indices.len() < SMALLEST_INDEX_COUNT
        || !indices.len().is_multiple_of(3)
        || !scale.is_finite()
        || scale <= 0.0
        || indices.iter().any(|&index| index as usize >= vertices.len())
        || !vertices.iter().all(is_usable)
    {
        return levels;
    }

    let stride = size_of::<Vertex>();
    // `Vertex` is `#[repr(C)]` with `position: Vec3`, `normal: Vec3`, `uv: Vec2`, `tangent: Vec4`,
    // so `normal` (3 floats) and `uv` (2 floats) lie contiguously starting at float offset 3.
    const { assert!(size_of::<Vertex>() == 12 * size_of::<f32>()) };
    const { assert!(std::mem::offset_of!(Vertex, position) == 0) };
    const { assert!(std::mem::offset_of!(Vertex, normal) == 3 * size_of::<f32>()) };
    const { assert!(std::mem::offset_of!(Vertex, uv) == 6 * size_of::<f32>()) };

    let floats: &[f32] = bytemuck::cast_slice(vertices);
    let extent = match meshoptimizer::simplify_scale(floats, vertices.len(), stride) {
        Ok(extent) if extent > 0.0 => extent,
        _ => return levels,
    };

    let normal = NORMAL_WEIGHT / (scale * extent);
    let texture = texture_scale(vertices, indices) / extent;
    let weights = [normal, normal, normal, texture, texture];
    let attributes = &floats[3..];
    let options = meshoptimizer::SIMPLIFY_ERROR_ABSOLUTE | meshoptimizer::SIMPLIFY_PRUNE;

    let mut current = indices.to_vec();
    let mut error = 0.0_f32;
    for target in LEVEL_ERRORS {
        // each level is made of the one before, so the errors add up
        let left = target / scale - error;
        if left <= 0.0 {
            continue;
        }
        let mut simplified = vec![0_u32; current.len()];
        let mut made = 0.0_f32;
        let Ok(count) = meshoptimizer::simplify_with_attributes(
            &mut simplified,
            &current,
            current.len(),
            floats,
            vertices.len(),
            stride,
            attributes,
            stride,
            &weights,
            weights.len(),
            None,
            0,
            left,
            options,
            Some(&mut made),
        ) else {
            continue;
        };
        simplified.truncate(count);
        if (simplified.len() as f32) > WORTHWHILE * (current.len() as f32) {
            continue;
        }
        // Nothing left of a mesh smaller than the error: the level before is its last.
        if simplified.is_empty() {
            return levels;
        }
        error += made;
        current.clone_from(&simplified);
        order_triangles(&mut simplified, vertices.len());
        let Some(level) = compacted(vertices, &simplified, error * scale) else {
            return levels;
        };
        levels.push(level);
        if current.len() < SMALLEST_INDEX_COUNT {
            break;
        }
    }
    levels
}

/// The number of the coarsest level whose error is at most `allowed`, of levels with these errors from the finest. `None`: the full mesh
/// (`rendering/meshlevels.cpp:119`).
pub fn coarsest_within(errors: impl Iterator<Item = f32>, allowed: f32) -> Option<usize> {
    errors
        .take_while(|&error| error <= allowed)
        .count()
        .checked_sub(1)
}

/// How far (in metres of the model) a level may lie from the full mesh for a model whose centre is `distance` metres away:
/// `angle` metres for each metre to its near end. `scale` is how much larger than the model it is drawn.
/// Negative when the camera is inside the bounding sphere (`rendering/meshlevels.cpp:129`).
pub fn allowed_error(distance: f32, bounding_radius: f32, scale: f32, angle: f32) -> f32 {
    (distance - bounding_radius * scale) * angle / scale
}

impl Model {
    /// Whether any mesh has simplified levels.
    pub fn is_simplified(&self) -> bool {
        self.iter()
            .any(|(_, submodel)| submodel.geometry().is_some_and(|mesh| !mesh.levels().is_empty()))
    }

    /// Builds simplified levels for every eligible mesh submodel of the model.
    /// Skips non-mesh submodels and meshes carrying `user_data` (such as vertex-animated meshes and generated trees),
    /// matching `TSubModel::make_levels` (`model/Model3d.cpp:1427-1443`).
    /// When `order_base` is true (binary `.e3d`), also orders the base mesh triangles for the vertex cache
    /// (`model/Model3d.cpp:2849-2852`).
    pub fn simplify_meshes(&mut self, order_base: bool) {
        let mut scales = Vec::with_capacity(self.submodels.len());
        for submodel in &self.submodels {
            let parent_scale = submodel.parent.map_or(1.0, |parent| scales[parent.index()]);
            let own = if submodel.transform == Mat4::IDENTITY {
                1.0
            } else {
                axis_scale(&submodel.transform)
            };
            scales.push(parent_scale * own);
        }
        for (submodel, scale) in self.submodels.iter_mut().zip(scales) {
            let Kind::Mesh(geometry) = &mut submodel.kind else {
                continue;
            };
            if order_base {
                order_triangles(&mut geometry.indices, geometry.vertices.len());
            }
            if !geometry.user_data.is_empty() {
                continue;
            }
            geometry.levels = make_mesh_levels(&geometry.vertices, &geometry.indices, scale);
        }
    }
}

fn axis_scale(transform: &Mat4) -> f32 {
    transform
        .x_axis
        .truncate()
        .length()
        .max(transform.y_axis.truncate().length())
        .max(transform.z_axis.truncate().length())
}

fn is_usable(vertex: &Vertex) -> bool {
    vertex.position.is_finite()
        && vertex.normal.is_finite()
        && vertex.uv.is_finite()
        && vertex.tangent.is_finite()
}

/// How many units of the mesh the texture runs over in one unit of its coordinates (`rendering/meshlevels.cpp:43`).
fn texture_scale(vertices: &[Vertex], indices: &[u32]) -> f32 {
    let mut surface = 0.0_f64;
    let mut texture = 0.0_f64;
    for triangle in indices.as_chunks::<3>().0 {
        let a = &vertices[triangle[0] as usize];
        let b = &vertices[triangle[1] as usize];
        let c = &vertices[triangle[2] as usize];
        let area = (b.position - a.position).cross(c.position - a.position).length();
        surface += f64::from(area);
        let u = b.uv - a.uv;
        let v = c.uv - a.uv;
        texture += f64::from((u.x * v.y - u.y * v.x).abs());
    }
    if texture > 0.0 {
        (surface / texture).sqrt() as f32
    } else {
        0.0
    }
}

/// Keeps only the vertices referenced by `indices`, reordered by first use (`rendering/meshlevels.cpp:59`).
fn compacted(vertices: &[Vertex], indices: &[u32], error: f32) -> Option<SimplifiedMesh> {
    let mut remap = vec![0_u32; vertices.len()];
    let used = meshoptimizer::optimize_vertex_fetch_remap(&mut remap, indices, indices.len(), vertices.len())
        .ok()?;
    let mut remapped_indices = vec![0_u32; indices.len()];
    meshoptimizer::remap_index_buffer(&mut remapped_indices, Some(indices), indices.len(), &remap).ok()?;
    let mut used_vertices = vec![Vertex::default(); used];
    for (vertex, &mapped) in vertices.iter().zip(&remap) {
        if mapped != !0_u32 {
            used_vertices[mapped as usize] = *vertex;
        }
    }
    Some(SimplifiedMesh {
        error,
        vertices: used_vertices,
        indices: remapped_indices,
    })
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::{Vec2, Vec3, Vec4};
    use rsz_text::{Diagnostics, MemoryFiles};

    use super::*;
    use crate::e3d::{self, Precision};
    use crate::geometry::Geometry;
    use crate::load::LoadOptions;
    use crate::model::Submodel;

    /// A grid of `size x size` squares of a metre, bent up into a wave of the given height (`tests/unit/test_meshlevels.cpp:21`).
    fn grid(size: usize, height: f32) -> (Vec<Vertex>, Vec<u32>) {
        let mut vertices = Vec::with_capacity((size + 1) * (size + 1));
        for row in 0..=size {
            for column in 0..=size {
                let x = column as f32;
                let z = row as f32;
                vertices.push(Vertex {
                    position: Vec3::new(x, height * x.sin(), z),
                    normal: Vec3::new(-height * x.cos(), 1.0, 0.0).normalize(),
                    uv: Vec2::new(x * 0.1, z * 0.1),
                    tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
                });
            }
        }
        let at = |row: usize, column: usize| (row * (size + 1) + column) as u32;
        let mut indices = Vec::with_capacity(size * size * 6);
        for row in 0..size {
            for column in 0..size {
                indices.extend([
                    at(row, column),
                    at(row + 1, column),
                    at(row, column + 1),
                    at(row, column + 1),
                    at(row + 1, column),
                    at(row + 1, column + 1),
                ]);
            }
        }
        (vertices, indices)
    }

    /// Distance from `point` to the triangle `(a, b, c)`.
    fn point_to_triangle_distance(point: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f32 {
        let ab = b - a;
        let ac = c - a;
        let ap = point - a;
        let d1 = ab.dot(ap);
        let d2 = ac.dot(ap);
        if d1 <= 0.0 && d2 <= 0.0 {
            return point.distance(a);
        }
        let bp = point - b;
        let d3 = ab.dot(bp);
        let d4 = ac.dot(bp);
        if d3 >= 0.0 && d4 <= d3 {
            return point.distance(b);
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            return point.distance(a + ab * v);
        }
        let cp = point - c;
        let d5 = ab.dot(cp);
        let d6 = ac.dot(cp);
        if d6 >= 0.0 && d5 <= d6 {
            return point.distance(c);
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let w = d2 / (d2 - d6);
            return point.distance(a + ac * w);
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            return point.distance(b + (c - b) * w);
        }
        let denom = 1.0 / (va + vb + vc);
        let v = vb * denom;
        let w = vc * denom;
        point.distance(a + ab * v + ac * w)
    }

    fn is_whole(level: &SimplifiedMesh) -> bool {
        level.indices.len().is_multiple_of(3)
            && !level.indices.is_empty()
            && level
                .indices
                .iter()
                .all(|&index| (index as usize) < level.vertices.len())
    }

    #[test]
    fn flat_mesh_keeps_its_outline_and_loses_its_inside() {
        let (vertices, indices) = grid(20, 0.0);
        let levels = make_mesh_levels(&vertices, &indices, 1.0);
        assert!(!levels.is_empty());
        let finest = &levels[0];
        assert!(is_whole(finest));
        assert!(finest.indices.len() * 10 < indices.len());
        assert!(finest.error <= 0.005);
        for corner in [Vec3::new(0.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 20.0)] {
            assert!(
                finest
                    .vertices
                    .iter()
                    .any(|vertex| vertex.position.distance(corner) < 1e-4)
            );
        }
    }

    #[test]
    fn each_level_is_coarser_than_the_one_before_within_largest_error() {
        let (vertices, indices) = grid(40, 0.1);
        let levels = make_mesh_levels(&vertices, &indices, 1.0);
        assert!(!levels.is_empty());
        let mut count = indices.len();
        let mut error = 0.0_f32;
        for level in &levels {
            assert!(is_whole(level));
            assert!(level.indices.len() < count);
            assert!(level.error >= error);
            assert!(level.error <= 0.321);
            count = level.indices.len();
            error = level.error;
        }
    }

    /// How far the farthest corner of the first mesh is from the surface of the second.
    fn farthest(from: (&[Vertex], &[u32]), to: (&[Vertex], &[u32])) -> f32 {
        let triangles: Vec<[Vec3; 3]> =
            to.1.as_chunks::<3>()
                .0
                .iter()
                .map(|three| three.map(|index| to.0[index as usize].position))
                .collect();
        let distance = |index: &u32| {
            let corner = from.0[*index as usize].position;
            let distances = triangles
                .iter()
                .map(|&[a, b, c]| point_to_triangle_distance(corner, a, b, c));
            distances.fold(f32::INFINITY, f32::min)
        };
        from.1.iter().map(distance).fold(0.0, f32::max)
    }

    #[test]
    fn levels_lie_as_near_the_full_mesh_as_they_say() {
        // the same mesh in metres, in millimetres, and in units of five metres
        for units in [1.0, 1000.0, 0.2] {
            let (mut vertices, indices) = grid(24, 0.3);
            vertices.iter_mut().for_each(|vertex| vertex.position *= units);
            let levels = make_mesh_levels(&vertices, &indices, 1.0 / units);
            assert!(levels.len() >= 2, "{}", levels.len());
            let mut targets = LEVEL_ERRORS.iter();
            for level in &levels {
                let target = *targets
                    .find(|&&target| level.error <= target * 1.001)
                    .expect("within the largest");
                let (full, own) = (
                    (&vertices[..], &indices[..]),
                    (&level.vertices[..], &level.indices[..]),
                );
                let away = farthest(full, own).max(farthest(own, full)) / units;
                assert!(
                    away <= target,
                    "{away} m from the full mesh, {} m told, {target} m allowed",
                    level.error
                );
            }
        }
    }

    #[test]
    fn errors_are_in_metres_whatever_the_units_of_the_mesh() {
        let (mut vertices, indices) = grid(40, 0.1);
        let metres = make_mesh_levels(&vertices, &indices, 1.0);
        for vertex in &mut vertices {
            vertex.position *= 1000.0;
        }
        let millimetres = make_mesh_levels(&vertices, &indices, 0.001);
        assert_eq!(metres.len(), millimetres.len());
        for (a, b) in metres.iter().zip(&millimetres) {
            // C++ `doctest::Approx(a).epsilon(0.05)` uses `0.05 * (1.0 + max(|a|, |b|))`;
            // also check relative closeness so a missing scale factor always fails.
            let doctest_tol = 0.05 * (1.0 + a.error.abs().max(b.error.abs()));
            let rel_tol = a.error.abs() * 0.15 + 1e-4;
            assert!(
                (b.error - a.error).abs() <= doctest_tol.min(rel_tol),
                "metres={} millimetres={}",
                a.error,
                b.error
            );
        }
    }

    #[test]
    fn none_for_a_small_or_broken_mesh() {
        let (tiny_v, tiny_i) = grid(3, 0.0);
        assert!(make_mesh_levels(&tiny_v, &tiny_i, 1.0).is_empty());

        let (mut broken_v, mut broken_i) = grid(20, 0.0);
        assert!(make_mesh_levels(&broken_v, &broken_i, 0.0).is_empty());
        assert!(make_mesh_levels(&broken_v, &broken_i, f32::NAN).is_empty());

        broken_v[7].position.x = f32::NAN;
        assert!(make_mesh_levels(&broken_v, &broken_i, 1.0).is_empty());

        let (broken_v, mut broken_i_2) = grid(20, 0.0);
        *broken_i_2.last_mut().unwrap() = broken_v.len() as u32;
        assert!(make_mesh_levels(&broken_v, &broken_i_2, 1.0).is_empty());
        broken_i.pop();
        assert!(make_mesh_levels(&broken_v, &broken_i, 1.0).is_empty());
    }

    #[test]
    fn triangles_are_the_same_in_their_new_order() {
        let (vertices, indices) = grid(10, 0.1);
        let canonical = |indices: &[u32]| {
            let mut triangles: Vec<[u32; 3]> = indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&tri| {
                    let min_pos = tri
                        .iter()
                        .enumerate()
                        .min_by_key(|&(_, &v)| v)
                        .map_or(0, |(pos, _)| pos);
                    let mut rot = tri;
                    rot.rotate_left(min_pos);
                    rot
                })
                .collect();
            triangles.sort_unstable();
            triangles
        };
        let mut ordered = indices.clone();
        order_triangles(&mut ordered, vertices.len());
        assert_eq!(canonical(&ordered), canonical(&indices));
    }

    #[test]
    fn coarsest_level_within_allowed_error_is_drawn() {
        let within = |allowed| coarsest_within([0.01, 0.05].into_iter(), allowed);
        assert_eq!(within(0.0), None);
        assert_eq!(within(0.02), Some(0));
        assert_eq!(within(1.0), Some(1));
        assert_eq!(coarsest_within(std::iter::empty(), 1.0), None);
    }

    #[test]
    fn scaled_model_allows_smaller_error_from_near_end() {
        // 100 m away, 10 m radius, 0.001 m per metre
        assert!((allowed_error(100.0, 10.0, 1.0, 0.001) - 0.09).abs() < 1e-6);
        // three times as large: near end 70 m away, model error seen 3x as large
        assert!((allowed_error(100.0, 10.0, 3.0, 0.001) - 0.07 / 3.0).abs() < 1e-6);
        // camera within the scaled model: full mesh is drawn
        let allowed = allowed_error(20.0, 10.0, 3.0, 0.001);
        assert_eq!(coarsest_within(std::iter::once(0.0), allowed), None);
    }

    #[test]
    fn load_option_off_keeps_exact_same_model_and_on_skips_user_data() {
        let (vertices, indices) = grid(20, 0.1);
        let plain = Geometry::new(vertices.clone(), Some(indices.clone())).unwrap();
        let with_user = Geometry::new(vertices, Some(indices))
            .unwrap()
            .with_user_data(vec![Vec4::ONE; 21 * 21])
            .unwrap();

        let mut plain_model = Model::default();
        plain_model.add(None, Submodel::new("plain", Kind::Mesh(plain)));
        let plain_bytes = e3d::write(&plain_model, Precision::Full).unwrap();

        let mut vat_model = Model::default();
        vat_model.add(None, Submodel::new("vat", Kind::Mesh(with_user)));
        let vat_bytes = e3d::write(&vat_model, Precision::Full).unwrap();

        let mut files = MemoryFiles::default();
        files.insert("models/plain.e3d", &plain_bytes);
        files.insert("models/vat.e3d", &vat_bytes);

        let off = Model::load(
            &files,
            "models/plain",
            &LoadOptions::scenery(),
            &Diagnostics::default(),
        )
        .unwrap();
        assert_eq!(off, plain_model);
        assert!(
            off.iter()
                .all(|(_, s)| s.geometry().is_none_or(|g| g.levels().is_empty()))
        );

        let on_opts = LoadOptions {
            simplify: true,
            ..LoadOptions::scenery()
        };
        let on = Model::load(&files, "models/plain", &on_opts, &Diagnostics::default()).unwrap();
        let plain_id = on.find("plain").unwrap();
        assert!(!on[plain_id].geometry().unwrap().levels().is_empty());

        let vat_on = Model::load(&files, "models/vat", &on_opts, &Diagnostics::default()).unwrap();
        let vat_id = vat_on.find("vat").unwrap();
        assert!(
            vat_on[vat_id].geometry().unwrap().levels().is_empty(),
            "meshes with user_data are left alone"
        );
    }

    #[test]
    fn a_mesh_is_measured_as_its_parents_scale_it() {
        let (mut vertices, indices) = grid(24, 0.3);
        let levels = make_mesh_levels(&vertices, &indices, 1.0);
        vertices.iter_mut().for_each(|vertex| vertex.position *= 10.0);
        let mut model = Model::default();
        let mut half = Submodel::new("half", Kind::Group);
        half.transform = Mat4::from_scale(Vec3::splat(0.5));
        let half = model.add(None, half);
        let mut fifth = Submodel::new(
            "fifth",
            Kind::Mesh(Geometry::new(vertices, Some(indices)).unwrap()),
        );
        fifth.transform = Mat4::from_scale(Vec3::new(0.1, 0.2, 0.1));
        let fifth = model.add(Some(half), fifth);
        model.simplify_meshes(false);
        let scaled = model[fifth].geometry().unwrap().levels();
        assert_eq!(scaled.len(), levels.len());
        for (scaled, level) in scaled.iter().zip(&levels) {
            assert!((scaled.error - level.error).abs() < 0.15 * level.error + 1e-4);
        }
    }

    #[test]
    fn triangles_of_a_binary_model_alone_are_put_in_order() {
        let (vertices, indices) = grid(20, 0.1);
        let mut model = Model::default();
        let mesh = Geometry::new(vertices, Some(indices.clone())).unwrap();
        let mesh = model.add(None, Submodel::new("mesh", Kind::Mesh(mesh)));
        let mut text = model.clone();
        text.simplify_meshes(false);
        assert_eq!(text[mesh].geometry().unwrap().indices(), indices);
        model.simplify_meshes(true);
        assert_ne!(model[mesh].geometry().unwrap().indices(), indices);
    }

    proptest::proptest! {
        #[test]
        fn garbage_makes_no_panic(
            numbers in proptest::collection::vec(proptest::num::f32::ANY, 12 * 40),
            indices in proptest::collection::vec(0_u32..40, 3 * 64..3 * 90),
            plain in proptest::bool::ANY,
        ) {
            let usable = |number: f32| if plain { number.sin().max(-2.0) } else { number };
            let numbers: Vec<f32> = numbers.into_iter().map(usable).collect();
            let indices = &indices[..indices.len() / 3 * 3];
            for level in make_mesh_levels(bytemuck::cast_slice(&numbers), indices, 1.0) {
                proptest::prop_assert!(is_whole(&level) && level.error <= 0.321);
            }
        }
    }
}
