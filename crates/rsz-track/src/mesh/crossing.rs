// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp
//! A crossing of roads: the shoulders along its edges, and the surface as a fan between them.

use rsz_core::glam::{DVec3, Vec2, Vec3};
use rsz_core::math;

use super::profile::{self, Shoulders};
use super::{Mesher, Part, Piece, Span, Vertex};

impl Mesher<'_> {
    pub(super) fn crossing(&self, index: usize, origin: DVec3) -> Vec<Piece> {
        let track = &self.network.tracks[index];
        let Some(look) = &track.look else {
            return Vec::new();
        };
        let surface = self.tiles(track, look.texture.as_ref());
        let side = self.tiles(track, look.side_texture.as_ref());
        let road = profile::road(track, None, surface.ratio * surface.length, true);
        let sides = Shoulders::new(track, None, &road, side.ratio * side.length);
        let span = Span::new(true, side.length);
        // the edges go round the crossing
        let around: &[usize] = if track.roads() == 4 {
            &[2, 3, 4, 5]
        } else {
            &[2, 1, 0]
        };
        let mut edge = Vec::new();
        let mut pieces = Vec::new();
        for path in around {
            let vertices = self
                .loft(index, *path, 0.0, origin)
                .run(&sides.both[1], &span, Some(&mut edge));
            if let Some(texture) = &look.side_texture
                && (track.bed_height() >= 0.0 || look.width != 0.0)
            {
                pieces.push(Piece {
                    part: Part::Side,
                    texture: Some(texture.clone()),
                    vertices,
                    strip: sides.both[1].len(),
                });
            }
        }
        let (Some(texture), Some(first)) = (&look.texture, edge.first()) else {
            return pieces;
        };
        // the texture lies along the first road, with its middle in the middle of the crossing
        let path = track.path(0);
        let middle = path.point(0.5);
        let ahead = path.end_direction(0);
        let angle = math::atan2(-ahead.x, ahead.z);
        let (sin, cos) = (math::sin(angle), math::cos(angle));
        let vertex = |point: &Vec3| {
            let u = (f64::from(point.x) - middle.x + origin.x) / f64::from(surface.length);
            let v = (f64::from(point.z) - middle.z + origin.z) / f64::from(surface.ratio * surface.length);
            Vertex {
                position: *point,
                normal: Vec3::Y,
                uv: Vec2::new(
                    (cos * u + sin * v + 0.5) as f32,
                    (-sin * u + cos * v + 0.5) as f32,
                ),
            }
        };
        let mut vertices = vec![Vertex {
            position: (middle - origin).as_vec3(),
            normal: Vec3::Y,
            uv: Vec2::splat(0.5),
        }];
        vertices.push(vertex(first));
        vertices.extend(edge.iter().rev().map(vertex));
        pieces.push(Piece {
            part: Part::Surface,
            texture: Some(texture.clone()),
            vertices,
            strip: 0,
        });
        pieces
    }
}
