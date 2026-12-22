// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TSubModel::Load)
//! The triangles of a text model.

use std::collections::HashMap;

use rsz_core::glam::{Vec2, Vec3, Vec4};
use rsz_text::Severity;

use super::{Broken, Words};
use crate::geometry::{Geometry, Vertex};

/// A triangle with a side longer than this is taken for a fault, squared, m^2.
const LONGEST_SIDE_SQUARED: f32 = 1000.0 * 1000.0;

/// The mask which says that the normals of a triangle are given.
const NORMALS_GIVEN: i32 = -1;

/// Reads the triangles, whose number comes first. `None` if there are none, which makes the submodel a group.
pub(super) fn read(words: &mut Words<'_>, name: &str, scale: f32) -> Result<Option<Geometry>, Broken> {
    let mut key = words.word("\"numverts:\"")?;
    let mut has_user_data = false;
    if key == "userdata:" {
        has_user_data = words
            .value("whether there is data for the shader")?
            .unwrap_or(false);
        key = words.word("\"numverts:\"")?;
    }
    let mut indices = Vec::new();
    if key == "numindices:" {
        for _ in 0..words
            .value::<i32>("the number of indices")?
            .unwrap_or_default()
            .max(0)
        {
            indices.push(words.value::<u32>("an index")?.unwrap_or_default());
        }
        key = words.word("\"numverts:\"")?;
    }
    if key != "numverts:" && key != "numverts" {
        words.report(
            Severity::Error,
            format!("expected \"numverts:\", found \"{key}\""),
        );
        words.skip_submodel();
        return Ok(None);
    }
    let count = words
        .value::<i32>("the number of vertices")?
        .unwrap_or_default()
        .max(0);
    if count == 0 {
        return Ok(None);
    }
    let geometry = if indices.is_empty() {
        if count % 3 != 0 {
            let message =
                format!("submodel \"{name}\" has {count} vertices, which don't make whole triangles");
            words.report(Severity::Error, message);
            words.skip_submodel();
            return Ok(None);
        }
        let (mut vertices, masks) = read_triangles(words, name, count / 3)?;
        smooth(&mut vertices, &masks);
        let mut geometry = Geometry::weld(vertices, 1e-5 * scale);
        geometry.calculate_tangents();
        Some(geometry)
    } else {
        let mut vertices = Vec::new();
        for _ in 0..count {
            vertices.push(Vertex {
                position: words.vec3("a coordinate")?,
                normal: words.vec3("a part of a normal")?,
                uv: read_uv(words)?,
                tangent: words.vec4("a part of a tangent")?,
            });
        }
        indices.truncate(indices.len() / 3 * 3);
        let geometry = Geometry::new(vertices, Some(indices));
        if geometry.is_none() {
            let message = format!("submodel \"{name}\" has an index past its {count} vertices");
            words.report(Severity::Error, message);
        }
        geometry
    };
    if !has_user_data {
        return Ok(geometry.filter(|geometry| !geometry.vertices.is_empty()));
    }
    // of a mesh without indices there is one for each vertex left after the same ones were put together, as in the original
    let count = geometry
        .as_ref()
        .map_or(count as usize, |geometry| geometry.vertices.len());
    let mut user_data: Vec<Vec4> = Vec::new();
    for _ in 0..count {
        user_data.push(words.vec4("data for the shader")?);
    }
    let geometry = geometry.filter(|geometry| !geometry.vertices.is_empty());
    Ok(geometry.and_then(|geometry| geometry.with_user_data(user_data)))
}

fn read_uv(words: &mut Words<'_>) -> Result<Vec2, Broken> {
    Ok(Vec2::new(
        words.number("a texture coordinate")?,
        words.number("a texture coordinate")?,
    ))
}

/// Reads triangles without indices, and the mask of each. The normals which aren't given stay 0.
fn read_triangles(words: &mut Words<'_>, name: &str, count: i32) -> Result<(Vec<Vertex>, Vec<i32>), Broken> {
    let (mut vertices, mut masks) = (Vec::new(), Vec::new());
    let (mut flat, mut large) = (0, 0);
    for _ in 0..count {
        let mask = words
            .value("the smoothing group of a triangle, or -1 before given normals")?
            .unwrap_or(0);
        let mut corners = [Vertex::default(); 3];
        for corner in &mut corners {
            corner.position = words.vec3("a coordinate")?;
            if mask == NORMALS_GIVEN {
                corner.normal = words.vec3("a part of a normal")?.normalize_or_zero();
            }
            corner.uv = read_uv(words)?;
        }
        let [a, b, c] = corners.map(|corner| corner.position);
        if (b - a).cross(c - a).length_squared() == 0.0 {
            flat += 1;
        } else if [b - a, c - b, a - c]
            .iter()
            .any(|side| side.length_squared() > LONGEST_SIDE_SQUARED)
        {
            large += 1;
        } else {
            vertices.extend(corners);
            masks.push(mask);
        }
    }
    if flat > 0 {
        let message =
            format!("submodel \"{name}\": {flat} of {count} triangles have no area and are left out");
        words.report(Severity::Info, message);
    }
    if large > 0 {
        let message = format!(
            "submodel \"{name}\": {large} of {count} triangles have a side above 1 km and are left out"
        );
        words.report(Severity::Warning, message);
    }
    Ok((vertices, masks))
}

/// Works out the normals which aren't given. A corner gets the sum of the normals of its triangle and of those after it which have
/// a corner at the same place and a smoothing group in common; these corners get the same normal.
fn smooth(vertices: &mut [Vertex], masks: &[i32]) {
    // equal places have equal bits, but for the zeros
    let key = |position: Vec3| (position + Vec3::ZERO).to_array().map(f32::to_bits);
    let mut corners_at: HashMap<[u32; 3], Vec<usize>> = HashMap::new();
    let group = |corner: usize| match masks[corner / 3] {
        NORMALS_GIVEN => 0,
        mask => mask,
    };
    for (corner, vertex) in vertices.iter().enumerate() {
        if group(corner) != 0 {
            corners_at.entry(key(vertex.position)).or_default().push(corner);
        }
    }
    let faces: Vec<Vec3> = vertices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|face| {
            let [a, b, c] = face.map(|corner| corner.position);
            (a - b).cross(a - c).normalize_or_zero()
        })
        .collect();
    let mut done: Vec<bool> = (0..vertices.len())
        .map(|corner| masks[corner / 3] == NORMALS_GIVEN)
        .collect();
    for corner in 0..vertices.len() {
        if done[corner] {
            continue;
        }
        let mut sum = faces[corner / 3];
        let mut alike = Vec::new();
        let near = corners_at.get(&key(vertices[corner].position));
        let after = near
            .into_iter()
            .flatten()
            .copied()
            .filter(|&other| other / 3 > corner / 3);
        for other in after {
            let face = faces[other / 3];
            // two sides of a sheet don't smooth each other
            if group(other) & group(corner) != 0 && sum.dot(face) > -0.99 {
                sum += face;
                alike.push(other);
            }
        }
        let normal = sum.try_normalize().unwrap_or(faces[corner / 3]);
        vertices[corner].normal = normal;
        for other in alike {
            // of several which say what the normal is, the last holds
            vertices[other].normal = normal;
            done[other] = true;
        }
    }
}
