// SPDX-License-Identifier: MPL-2.0
//! Buffer stops at the ends of tracks whose scenery asks for them, by their kind.

use rsz_core::glam::{DMat4, DVec3, Vec3, vec2, vec3};
use rsz_dynamics::bufferstop::{Definition, StopKind};

use super::shape::{Fineness, Point};
use super::world::World;
use super::{Level, Mesh, Surface};
use crate::mesh::Vertex;

/// A buffer stop: `x` to the left of who comes to it, `y` up from the top of the rails, `z` on towards the end, its face at 0.
#[derive(Debug)]
pub(super) struct Stop {
    pub at: DMat4,
    pub origin: DVec3,
    pub stop: Definition,
    pub track: usize,
}

impl World {
    /// Where the stop at an end of a track stands. None at a joined end.
    pub fn stop(&self, track: usize, end: usize, stop: &Definition) -> Option<Stop> {
        let rail = &self.rails[track];
        if rail.switch || rail.links[0][end].is_some() || stop.kind == StopKind::None {
            return None;
        }
        let segment = &rail.paths[0];
        let length = segment.length();
        let back = (0.5 * length).min(1.0);
        let point = segment.end(end);
        let inner = segment.point_at(if end == 0 { back } else { length - back });
        let mut away = point - inner;
        away.y = 0.0;
        let away = away.try_normalize()?;
        let origin = point - away * stop.setback;
        Some(Stop {
            at: DMat4::from_cols(
                DVec3::Y.cross(away).extend(0.0),
                DVec3::Y.extend(0.0),
                away.extend(0.0),
                origin.extend(1.0),
            ),
            origin,
            stop: *stop,
            track,
        })
    }

    /// The triangles of a stop against an origin.
    pub(super) fn stop_meshes(&self, stop: &Stop, level: Level, origin: DVec3) -> [(Surface, Mesh); 2] {
        let mut steel = Mesh::default();
        let mut paint = Mesh::default();
        let shape = self.shape(stop.track);
        let web = 0.5 * self.rails[stop.track].gauge + shape.size.web;
        let height = stop.stop.height.clamp(0.5, 1.4) as f32;
        let fineness = if level == Level::Near {
            Fineness::Medium
        } else {
            Fineness::Coarse
        };
        let profile = shape.outline(fineness, false);
        let middle = shape.size.web;
        for side in [-1.0, 1.0] {
            let foot = vec3((side * web) as f32, 0.0, 0.0);
            // the post is a rail bent up, and one leans against it from behind
            let post = [foot + vec3(0.0, -0.1, 0.12), foot + vec3(0.0, height + 0.2, 0.12)];
            let brace = [foot + vec3(0.0, -0.06, 1.9), foot + vec3(0.0, height + 0.05, 0.2)];
            bar(&mut steel, profile, middle, post);
            bar(&mut steel, profile, middle, brace);
        }
        let wide = web as f32 + 0.45;
        match stop.stop.kind {
            StopKind::Hydraulic | StopKind::Buffered => {
                for side in [-1.0_f32, 1.0] {
                    let at = vec3(side * 0.875, height, 0.0);
                    steel.rod(&[at + Vec3::Z * 0.1, at + Vec3::Z * 0.9], 0.085, 10, 0.35);
                    steel.rod(&[at, at + Vec3::Z * 0.1], 0.05, 10, 0.95);
                    disc(&mut steel, at, 0.2);
                }
            }
            StopKind::Friction => {
                // the jaws which brake it on the rails
                let count = stop.stop.elements.clamp(1, 12);
                for i in 0..count {
                    let z = 0.1 + 0.4 * i as f32;
                    for side in [-1.0_f32, 1.0] {
                        let x = side * web as f32;
                        steel.block(vec3(x - 0.09, -0.05, z), vec3(x + 0.09, 0.05, z + 0.2), 0.3);
                    }
                }
            }
            _ => {}
        }
        // the beam, painted, with its face towards the train
        let mut beam = Mesh::default();
        beam.block(
            vec3(-wide, height - 0.16, 0.02),
            vec3(wide, height + 0.16, 0.12),
            0.0,
        );
        for vertex in &mut beam.vertices {
            vertex.uv = vec2(
                vertex.position.x * 0.8,
                1.0 - (vertex.position.y - height + 0.16) / 0.32,
            );
        }
        paint.append(&beam);
        [(Surface::Steel, steel), (Surface::Paint, paint)].map(|(surface, mut mesh)| {
            let matrix = stop.at;
            for vertex in &mut mesh.vertices {
                let place = matrix.transform_point3(vertex.position.as_dvec3());
                vertex.position = (place - origin).as_vec3();
                vertex.normal = matrix.transform_vector3(vertex.normal.as_dvec3()).as_vec3();
            }
            (surface, mesh)
        })
    }
}

/// A piece of a rail between two places, its foot towards +z.
fn bar(mesh: &mut Mesh, profile: &[Point], middle: f64, [from, to]: [Vec3; 2]) {
    let along = (to - from).normalize_or(Vec3::Y);
    // out of the profile: across the head and up from the foot
    let up = (Vec3::NEG_Z - along * along.dot(Vec3::NEG_Z)).normalize_or(Vec3::NEG_Z);
    let out = along.cross(up);
    let base = mesh.vertices.len() as u32;
    for end in [from, to] {
        mesh.vertices.extend(profile.iter().map(|point| Vertex {
            position: end + out * (point.x - middle) as f32 + up * point.y as f32,
            normal: (out * point.nx as f32 + up * point.ny as f32).normalize_or(up),
            uv: vec2(0.2, end.y),
        }));
    }
    let count = profile.len() as u32;
    for j in 0..count - 1 {
        let [a, b, c, d] = [base + j, base + j + 1, base + count + j, base + count + j + 1];
        mesh.push_sound([a, c, b, b, c, d]);
    }
    let top: Vec<Vec3> = (0..count)
        .map(|j| mesh.vertices[(base + count + j) as usize].position)
        .collect();
    let outline: Vec<_> = profile.iter().map(|p| rsz_core::glam::dvec2(p.x, p.y)).collect();
    for [a, b, c] in super::cap::triangles(&outline) {
        mesh.face(&[a, c, b].map(|i| top[i]), |_| vec2(0.3, 0.0));
    }
}

/// The head of a buffer, facing the train.
fn disc(mesh: &mut Mesh, at: Vec3, radius: f32) {
    let ring: Vec<Vec3> = (0..16)
        .map(|i| {
            let (sin, cos) = (-i as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
            at + vec3(cos * radius, sin * radius, 0.0)
        })
        .collect();
    mesh.face(&ring, |_| vec2(0.75, 0.0));
}
