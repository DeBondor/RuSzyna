// SPDX-License-Identifier: MPL-2.0
//! A node of triangles which is read once and put in many places.

use std::sync::{Arc, OnceLock};

use rsz_core::glam::DVec3;
use rsz_text::Location;

use super::{
    Chunks, Collector, Corner, FARTHEST, Primitive, Surface, Vertex, fill_normals, is_switch_trackbed,
    read_corners, read_surface,
};
use crate::Node;
use crate::divide::OVERHANG;
use crate::input::Input;
use crate::place::Place;

/// The triangles of a node of a template, which is used in many places: as its text has them, not placed yet. See
/// [`Visitor::placed`](crate::Visitor::placed).
#[derive(Debug)]
pub struct TemplateShape {
    surface: Surface,
    corners: Vec<[Corner; 3]>,
    /// The line of its file it begins in.
    line: u32,
    /// How far its farthest corner is from its origin, and whether no triangle of it is ever cut along the squares.
    reach: f64,
    is_small: bool,
    vertices: OnceLock<Vec<Vertex>>,
}

impl TemplateShape {
    /// How it is seen.
    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// Its triangles in its own frame, three vertices for each, as [`Triangles::vertices`](crate::Triangles::vertices) has them. They are
    /// made when they are asked for the first time.
    pub fn vertices(&self) -> &[Vertex] {
        self.vertices.get_or_init(|| {
            let triangles = self.corners.iter().flat_map(|triangle| {
                let mut triangle = *triangle;
                fill_normals(&mut triangle);
                triangle
            });
            let vertices = triangles.map(|corner| Vertex {
                position: corner.position.as_vec3().to_array(),
                normal: corner.normal.to_array(),
                uv: corner.uv,
            });
            vertices.collect()
        })
    }

    /// How far its farthest corner is from its origin, metres.
    pub fn reach(&self) -> f64 {
        self.reach
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        self.corners.len()
    }
}

/// Reads what follows the head of a node of triangles. The text begins so many lines after the start of its file. None for one of no
/// triangles.
pub(crate) fn read_template_shape(
    node: &Node,
    primitive: Primitive,
    input: &mut Input<'_>,
    lines_before: u32,
) -> Option<TemplateShape> {
    let start = input.location();
    let surface = read_surface(node, input);
    let mut corners = Vec::new();
    read_corners(primitive, &start, input, &mut corners);
    corners.shrink_to_fit();
    let lengths = corners.iter().flatten().map(|corner| corner.position.length());
    let reach = lengths.fold(0.0, f64::max);
    let is_small = corners.iter().all(|corners| {
        let sides = [0, 1, 2].map(|corner| {
            corners[corner]
                .position
                .distance(corners[(corner + 1) % 3].position)
        });
        sides.iter().all(|side| *side < OVERHANG)
    });
    (!corners.is_empty()).then_some(TemplateShape {
        surface,
        corners,
        line: start.line + lines_before,
        reach,
        is_small,
        vertices: OnceLock::new(),
    })
}

impl Collector {
    /// Puts a shape in a place, as if its text were read there. `take` may have it as it is instead.
    pub fn add_template_shape(
        &mut self,
        shape: &Arc<TemplateShape>,
        place: &Place,
        trackbeds: bool,
        input: &Input<'_>,
        chunks: &mut dyn Chunks,
    ) {
        let at = Location {
            line: shape.line,
            ..input.location()
        };
        let material = shape.surface.material.as_deref().unwrap_or_default();
        if trackbeds || !is_switch_trackbed(&at.file, material) {
            // what would be cut, or is farther than anything can be, goes the usual way
            let farthest = place.vertex(DVec3::ZERO).abs().max_element() + shape.reach;
            if shape.is_small && farthest <= FARTHEST && chunks.placed(shape, place, &at) {
                self.counts.0 += shape.corners.len() as u64;
                return;
            }
            self.add_triangles(&shape.surface, &shape.corners, place, &at, input, chunks);
        }
    }
}
