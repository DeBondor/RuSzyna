// SPDX-License-Identifier: MPL-2.0
//! A tree as a flat picture on two crossed quads, for beyond its last level of detail.
//!
//! The original has no such level: its farthest is a mesh of some hundred triangles, drawn up to 3 km. This one is of RuSzyna, and
//! nothing uses it by itself.

use rsz_core::glam::{Vec2, Vec3};

use crate::export::{Season, darker_shade, look_of, mix_colour, shade_of, twig_colour};
use crate::mesh::{MeshPart, PartKind, TreeMesh, Vertex};
use crate::species::Species;

/// An RGBA flat picture (billboard impostor) stored top-down, 4 bytes per texel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImpostorImage {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// RGBA8 bytes, row-major from top to bottom (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// A flat-picture impostor ready for distant forest drawing: crossed-quad geometry plus its RGBA picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Impostor {
    /// Crossed-quad mesh (4 triangles, 8 vertices) matching the tree's bounding width and height.
    pub mesh: TreeMesh,
    /// Orthographically projected side-view RGBA picture.
    pub image: ImpostorImage,
    /// Horizontal half-width of the projected quad, metres.
    pub half_width: f32,
    /// Total height of the projected quad, metres.
    pub height: f32,
}

/// Renders an orthographic side-view flat picture and crossed-quad billboard mesh from a generated [`TreeMesh`].
#[must_use]
pub fn build_impostor(
    source: &TreeMesh,
    species: &Species,
    season: Season,
    detailed: bool,
    size: u32,
) -> Impostor {
    let side = size.clamp(16, 256);
    let mut min_x = 0.0_f32;
    let mut max_x = 0.0_f32;
    let mut max_y = 0.0_f32;
    for part in &source.parts {
        for v in &part.vertices {
            min_x = min_x.min(v.position.x).min(v.position.z);
            max_x = max_x.max(v.position.x).max(v.position.z);
            max_y = max_y.max(v.position.y);
        }
    }
    let half_width = min_x.abs().max(max_x.abs()).max(0.5);
    let height = max_y.max(0.5);

    let look = look_of(species, season, detailed);
    let twig = twig_colour(species);
    let leaf_mid = mix_colour(look.first, look.last, 0.5);

    let count = (side as usize) * (side as usize);
    let mut rgba = vec![0_u8; count * 4];
    let mut zbuf = vec![f32::NEG_INFINITY; count];

    let to_px = |x: f32, y: f32| -> Vec2 {
        let u = (x / (2.0 * half_width) + 0.5).clamp(0.0, 1.0);
        let v = (1.0 - y / height).clamp(0.0, 1.0);
        Vec2::new(u * (side - 1) as f32, v * (side - 1) as f32)
    };

    for part in &source.parts {
        let base_colour = match part.kind {
            PartKind::Bark => species.bark,
            PartKind::Twigs => twig,
            PartKind::Leaves | PartKind::ShapedLeaves => {
                if look.leaves <= 0.0 {
                    continue;
                }
                leaf_mid
            }
            PartKind::Flowers => {
                if !look.flowers {
                    continue;
                }
                species.flower
            }
            PartKind::Fruits => {
                if !look.fruits {
                    continue;
                }
                species.fruit
            }
        };
        for tri in part.indices.as_chunks::<3>().0 {
            let v0 = part.vertices[tri[0] as usize];
            let v1 = part.vertices[tri[1] as usize];
            let v2 = part.vertices[tri[2] as usize];
            if matches!(part.kind, PartKind::Leaves | PartKind::ShapedLeaves) && v0.rank >= look.leaves {
                continue;
            }
            // coloured as the submodels of the levels are: the leaves by their depth in the crown, the wood by what it is
            let base_colour = match part.kind {
                PartKind::Leaves | PartKind::ShapedLeaves => darker_shade(base_colour, shade_of(v0.shade)),
                PartKind::Bark if v0.flex > 0.0 => twig,
                _ => base_colour,
            };
            let col = [base_colour.x as u8, base_colour.y as u8, base_colour.z as u8];
            let p0 = to_px(v0.position.x, v0.position.y);
            let p1 = to_px(v1.position.x, v1.position.y);
            let p2 = to_px(v2.position.x, v2.position.y);
            let z = (v0.position.z + v1.position.z + v2.position.z) / 3.0;
            raster_triangle(side, p0, p1, p2, z, col, &mut zbuf, &mut rgba);
        }
    }

    let mesh = crossed_quad_mesh(half_width, height);
    Impostor {
        mesh,
        image: ImpostorImage {
            width: side,
            height: side,
            rgba,
        },
        half_width,
        height,
    }
}

#[allow(clippy::too_many_arguments)]
fn raster_triangle(
    side: u32,
    p0: Vec2,
    p1: Vec2,
    p2: Vec2,
    z: f32,
    col: [u8; 3],
    zbuf: &mut [f32],
    rgba: &mut [u8],
) {
    let min_x = p0.x.min(p1.x).min(p2.x).floor().max(0.0) as u32;
    let max_x = p0.x.max(p1.x).max(p2.x).ceil().min((side - 1) as f32) as u32;
    let min_y = p0.y.min(p1.y).min(p2.y).floor().max(0.0) as u32;
    let max_y = p0.y.max(p1.y).max(p2.y).ceil().min((side - 1) as f32) as u32;
    let edge = |a: Vec2, b: Vec2, c: Vec2| (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x);
    let area = edge(p0, p1, p2);
    if area.abs() < 1e-4 {
        // Ensure thin twigs still paint at least their midpoint pixel.
        let cx = ((p0.x + p1.x + p2.x) / 3.0).round().clamp(0.0, (side - 1) as f32) as usize;
        let cy = ((p0.y + p1.y + p2.y) / 3.0).round().clamp(0.0, (side - 1) as f32) as usize;
        let idx = cy * side as usize + cx;
        if z >= zbuf[idx] {
            zbuf[idx] = z;
            let px = idx * 4;
            rgba[px] = col[0];
            rgba[px + 1] = col[1];
            rgba[px + 2] = col[2];
            rgba[px + 3] = 255;
        }
        return;
    }
    let sign = area.signum();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let w0 = edge(p1, p2, p) * sign;
            let w1 = edge(p2, p0, p) * sign;
            let w2 = edge(p0, p1, p) * sign;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let idx = (y as usize) * (side as usize) + (x as usize);
                if z >= zbuf[idx] {
                    zbuf[idx] = z;
                    let px = idx * 4;
                    rgba[px] = col[0];
                    rgba[px + 1] = col[1];
                    rgba[px + 2] = col[2];
                    rgba[px + 3] = 255;
                }
            }
        }
    }
}

fn crossed_quad_mesh(half_width: f32, height: f32) -> TreeMesh {
    let mut vertices = Vec::with_capacity(8);
    let mut indices = Vec::with_capacity(12);
    let quads = [(Vec3::X, Vec3::Z), (Vec3::Z, Vec3::NEG_X)];
    for (axis, normal) in quads {
        let base = vertices.len() as u32;
        let left = -axis * half_width;
        let right = axis * half_width;
        let top = Vec3::Y * height;
        let make = |pos: Vec3, uv: Vec2, flex: f32| Vertex {
            position: pos,
            normal,
            uv,
            tangent: axis.extend(1.0),
            bone: 0,
            phase: 0.0,
            flex,
            rank: 0.0,
            shade: 1.0,
            swing: 0.0,
        };
        vertices.push(make(left, Vec2::new(0.0, 0.0), 0.0));
        vertices.push(make(right, Vec2::new(1.0, 0.0), 0.0));
        vertices.push(make(right + top, Vec2::new(1.0, 1.0), 0.5));
        vertices.push(make(left + top, Vec2::new(0.0, 1.0), 0.5));
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    TreeMesh {
        parts: vec![MeshPart {
            kind: PartKind::Leaves,
            two_sided: true,
            lit_as_crown: true,
            vertices,
            indices,
        }],
        level: crate::mesh::LEVELS as i32,
    }
}
