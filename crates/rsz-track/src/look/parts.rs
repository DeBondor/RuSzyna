// SPDX-License-Identifier: MPL-2.0
//! The things put on and under the rails in many places, made in code: sleepers, timbers, plates, clips, chairs, fishplates.

use rsz_core::glam::{Vec2, Vec3, vec2, vec3};

use super::joints::PlateRoom;
use super::shape::RailShape;
use super::{Level, Mesh, RailMeasures, SleeperKind, Surface};
use crate::mesh::Vertex;
use crate::rail_joints::HALF_PLATE;

/// A thing drawn in many places. Its frame has `y` up; what `x` and `z` are is said at each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    /// A sleeper 1 m long along `x`, to be stretched to its length, its top at 0.
    Sleeper(SleeperKind),
    /// The same for a timber of a switch, with the same section all along.
    Bearer(SleeperKind),
    /// A plate 1 m wide along `x` and 1 m high, to be stretched. 17 cm along the rail.
    Plate,
    /// The same for the slide plate of a blade, greased.
    Slide,
    /// The clip of a rail on concrete: `x` away from the edge of its foot, which is at 0.
    ElasticClip,
    /// That of a rail on timber: a ribbed plate with a bolt.
    BoltedClip,
    /// The brace behind the stock rail of a blade.
    Brace,
    /// The chair of a check rail, whose middle is at 0.
    CheckChair,
    /// The fishplates of a joint: `x` out from the gauge face, `z` along the rail, the top of the rail at 0. For 60E1.
    Fishplates,
}

impl Shape {
    /// All of them.
    pub const ALL: [Self; 11] = [
        Self::Sleeper(SleeperKind::Timber),
        Self::Sleeper(SleeperKind::Concrete),
        Self::Bearer(SleeperKind::Timber),
        Self::Bearer(SleeperKind::Concrete),
        Self::Plate,
        Self::Slide,
        Self::ElasticClip,
        Self::BoltedClip,
        Self::Brace,
        Self::CheckChair,
        Self::Fishplates,
    ];

    /// What it is made of.
    pub fn surface(self) -> Surface {
        match self {
            Self::Sleeper(SleeperKind::Timber) | Self::Bearer(SleeperKind::Timber) => Surface::Timber,
            Self::Sleeper(SleeperKind::Concrete) | Self::Bearer(SleeperKind::Concrete) => Surface::Concrete,
            _ => Surface::Steel,
        }
    }

    /// Its triangles.
    pub fn mesh(self, level: Level) -> Mesh {
        let near = level == Level::Near;
        let mut mesh = Mesh::default();
        match self {
            Self::Sleeper(SleeperKind::Timber) | Self::Bearer(SleeperKind::Timber) => {
                let section = if near {
                    vec![[0.13, -0.15], [0.13, -0.014], [0.116, 0.0]]
                } else {
                    vec![[0.13, -0.10], [0.13, 0.0]]
                };
                mesh.beam(&section, &[(-0.5, 0.0, 1.0), (0.5, 0.0, 1.0)], near);
            }
            Self::Sleeper(SleeperKind::Concrete) => {
                let section: &[[f32; 2]] = if near {
                    &[[0.15, -0.20], [0.11, -0.015], [0.095, 0.0]]
                } else {
                    &[[0.135, -0.12], [0.10, 0.0]]
                };
                // the middle is lower and narrower than the seats of the rails, and the ends slope down
                let along: &[(f32, f32, f32)] = if near {
                    &[
                        (-0.5, -0.035, 0.95),
                        (-0.42, 0.0, 1.0),
                        (-0.18, 0.0, 1.0),
                        (-0.08, -0.03, 0.84),
                        (0.08, -0.03, 0.84),
                        (0.18, 0.0, 1.0),
                        (0.42, 0.0, 1.0),
                        (0.5, -0.035, 0.95),
                    ]
                } else {
                    &[(-0.5, -0.02, 1.0), (0.0, -0.005, 0.95), (0.5, -0.02, 1.0)]
                };
                mesh.beam(section, along, near);
            }
            Self::Bearer(SleeperKind::Concrete) => {
                let section: &[[f32; 2]] = if near {
                    &[[0.15, -0.20], [0.13, -0.012], [0.118, 0.0]]
                } else {
                    &[[0.14, -0.12], [0.125, 0.0]]
                };
                mesh.beam(section, &[(-0.5, 0.0, 1.0), (0.5, 0.0, 1.0)], near);
            }
            Self::Plate => mesh.block(vec3(-0.5, 0.0, -0.085), vec3(0.5, 1.0, 0.085), 0.35),
            Self::Slide => mesh.block(vec3(-0.5, 0.0, -0.07), vec3(0.5, 1.0, 0.07), 0.8),
            Self::ElasticClip => {
                // a shoulder cast into the concrete and a rod bent over the foot
                mesh.block(vec3(0.028, 0.0, -0.03), vec3(0.055, 0.038, 0.03), 0.3);
                let rod = [
                    vec3(0.05, 0.034, -0.04),
                    vec3(-0.012, 0.022, -0.052),
                    vec3(-0.02, 0.021, -0.02),
                    vec3(0.052, 0.046, 0.0),
                    vec3(-0.02, 0.021, 0.02),
                    vec3(-0.012, 0.022, 0.052),
                    vec3(0.05, 0.034, 0.04),
                ];
                mesh.rod(&rod, 0.0075, if near { 4 } else { 3 }, 0.55);
            }
            Self::BoltedClip => {
                mesh.block(vec3(0.004, 0.0, -0.055), vec3(0.018, 0.034, 0.055), 0.3);
                mesh.block(vec3(-0.02, 0.026, -0.035), vec3(0.05, 0.04, 0.035), 0.35);
                mesh.bolt(vec3(0.028, 0.04, 0.0), Vec3::Y, 0.016, 0.016, 0.4);
                mesh.bolt(vec3(0.028, 0.056, 0.0), Vec3::Y, 0.009, 0.016, 0.45);
                mesh.bolt(vec3(0.068, 0.0, 0.05), Vec3::Y, 0.017, 0.014, 0.3);
            }
            Self::Brace => {
                mesh.wedge(
                    [
                        vec3(0.0, 0.022, 0.012),
                        vec3(-0.045, 0.1, 0.012),
                        vec3(0.085, 0.0, 0.012),
                    ],
                    0.35,
                );
                mesh.block(vec3(0.02, 0.0, -0.05), vec3(0.085, 0.02, 0.05), 0.3);
                mesh.bolt(vec3(0.06, 0.02, 0.032), Vec3::Y, 0.015, 0.014, 0.4);
                mesh.bolt(vec3(0.06, 0.02, -0.032), Vec3::Y, 0.015, 0.014, 0.4);
            }
            Self::CheckChair => {
                mesh.wedge(
                    [
                        vec3(0.018, 0.0, 0.02),
                        vec3(0.018, 0.12, 0.02),
                        vec3(0.09, 0.0, 0.02),
                    ],
                    0.35,
                );
                mesh.block(vec3(-0.03, 0.0, -0.05), vec3(0.09, 0.012, 0.05), 0.3);
                mesh.bolt(vec3(0.03, 0.07, 0.0), Vec3::X, 0.013, 0.03, 0.4);
            }
            Self::Fishplates => {
                let shape = RailShape::new(&RailMeasures::E60);
                for room in shape.plates().into_iter().flatten() {
                    mesh.fishplate(&room);
                }
            }
        }
        mesh
    }
}

/// Room for one more face of flat light.
impl Mesh {
    /// Adds a face, its corners against the clock.
    pub(super) fn face(&mut self, corners: &[Vec3], uv: impl Fn(Vec3) -> Vec2) {
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or(Vec3::Y);
        let base = self.vertices.len() as u32;
        self.vertices.extend(corners.iter().map(|corner| Vertex {
            position: *corner,
            normal,
            uv: uv(*corner),
        }));
        for i in 2..corners.len() as u32 {
            self.push_sound([base, base + i - 1, base + i]);
        }
    }

    /// A block without its underside. `shade`: how bright the steel is.
    pub(super) fn block(&mut self, low: Vec3, high: Vec3, shade: f32) {
        let c = |x: u8, y: u8, z: u8| {
            vec3(
                if x == 0 { low.x } else { high.x },
                if y == 0 { low.y } else { high.y },
                if z == 0 { low.z } else { high.z },
            )
        };
        let steel = |at: Vec3| vec2(shade, (at.x + at.y + at.z) * 2.0);
        self.face(&[c(0, 1, 0), c(0, 1, 1), c(1, 1, 1), c(1, 1, 0)], steel);
        self.face(&[c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)], steel);
        self.face(&[c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)], steel);
        self.face(&[c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)], steel);
        self.face(&[c(0, 0, 0), c(0, 1, 0), c(1, 1, 0), c(1, 0, 0)], steel);
    }

    /// A fishplate with its bolts, as the original makes it where it has no model of one: from the web under the head, down the outer face
    /// with its waist for the bolts, to the web over the foot.
    fn fishplate(&mut self, room: &PlateRoom) {
        let steel = |shade: f32| move |at: Vec3| vec2(shade, (at.x + at.y + at.z) * 2.0);
        let (top, foot) = (room.top.as_vec2(), room.foot.as_vec2());
        let (side, face, depth) = (room.side as f32, room.face as f32, room.depth as f32);
        let (half, height, waist) = (HALF_PLATE as f32, top.y - foot.y, 0.5 * depth);
        let outline = [
            vec2(0.0, top.x),
            vec2(depth, top.y),
            vec2(depth, top.y - 0.22 * height),
            vec2(waist, top.y - 0.30 * height),
            vec2(waist, foot.y + 0.30 * height),
            vec2(depth, foot.y + 0.22 * height),
            vec2(depth, foot.y),
            vec2(0.0, foot.x),
        ];
        let point = |index: usize, along: f32| vec3(face + side * outline[index].x, outline[index].y, along);
        // against the clock as seen from outside on either side of the web
        let mut add = |mut corners: [Vec3; 4], outward: Vec3| {
            if (corners[1] - corners[0])
                .cross(corners[2] - corners[0])
                .dot(outward)
                < 0.0
            {
                corners.reverse();
            }
            self.face(&corners, steel(0.3));
        };
        for i in 0..outline.len() - 1 {
            let way = outline[i + 1] - outline[i];
            let corners = [
                point(i, -half),
                point(i + 1, -half),
                point(i + 1, half),
                point(i, half),
            ];
            add(corners, vec3(-side * way.y, way.x, 0.0));
        }
        for end in [-half, half] {
            for corners in [[0, 1, 2, 3], [0, 3, 4, 7], [7, 4, 5, 6]] {
                add(corners.map(|index| point(index, end)), Vec3::Z * end);
            }
        }
        // the nuts outside, the heads inside
        let bolt = if side > 0.0 { 0.022 } else { 0.016 };
        for along in [-0.2885, -0.1059, 0.1059, 0.2885] {
            let from = vec3(face + side * waist, 0.5 * (top.y + foot.y), along);
            self.bolt(from, Vec3::X * side, 0.021, bolt, 0.4);
        }
    }

    /// A triangle in the plane of `x` and `y`, as thick along `z` as twice what its corners say.
    fn wedge(&mut self, corners: [Vec3; 3], shade: f32) {
        let steel = |at: Vec3| vec2(shade, (at.x + at.y + at.z) * 2.0);
        let [a, b, c] = corners;
        let ordered = if (b - a).cross(c - a).z >= 0.0 {
            [a, b, c]
        } else {
            [a, c, b]
        };
        let back = ordered.map(|corner| vec3(corner.x, corner.y, -corner.z));
        self.face(&ordered, steel);
        self.face(&[back[0], back[2], back[1]], steel);
        for i in 0..3 {
            let j = (i + 1) % 3;
            self.face(&[ordered[i], back[i], back[j], ordered[j]], steel);
        }
    }

    /// The hexagonal head of a bolt or a nut.
    fn bolt(&mut self, from: Vec3, way: Vec3, radius: f32, height: f32, shade: f32) {
        let side = way.any_orthonormal_vector();
        let other = way.cross(side);
        let corner = |i: usize, up: f32| {
            let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
            from + (side * cos + other * sin) * radius + way * up
        };
        let steel = |at: Vec3| vec2(shade, (at.x + at.y + at.z) * 2.0);
        let top: Vec<Vec3> = (0..6).map(|i| corner(i, height)).collect();
        self.face(&top, steel);
        for i in 0..6 {
            self.face(
                &[
                    corner(i, 0.0),
                    corner(i + 1, 0.0),
                    corner(i + 1, height),
                    corner(i, height),
                ],
                steel,
            );
        }
    }

    /// A round bar along points.
    pub(super) fn rod(&mut self, points: &[Vec3], radius: f32, sides: u32, shade: f32) {
        let base = self.vertices.len() as u32;
        for (i, point) in points.iter().enumerate() {
            let way =
                (points[(i + 1).min(points.len() - 1)] - points[i.saturating_sub(1)]).normalize_or(Vec3::X);
            let side = way.cross(Vec3::Y).normalize_or(Vec3::X);
            let up = side.cross(way);
            for j in 0..sides {
                let (sin, cos) = (j as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
                let normal = side * cos + up * sin;
                self.vertices.push(Vertex {
                    position: *point + normal * radius,
                    normal,
                    uv: vec2(shade, i as f32 * 0.1),
                });
            }
        }
        for i in 1..points.len() as u32 {
            for j in 0..sides {
                let [a, b] = [j, (j + 1) % sides].map(|j| base + (i - 1) * sides + j);
                self.push_sound([a, a + sides, b, b, a + sides, b + sides]);
            }
        }
    }

    /// A beam 1 m long along `x` by half of its section (`z` and `y`, from the bottom up) and by what is added to its height and how wide
    /// it is along it. `u` goes along the beam and `v` round it.
    fn beam(&mut self, half: &[[f32; 2]], along: &[(f32, f32, f32)], ends: bool) {
        let mut outline: Vec<Vec2> = half.iter().map(|p| vec2(p[0], p[1])).collect();
        outline.extend(half.iter().rev().map(|p| vec2(-p[0], p[1])));
        // looking along -x, `z` is to the left and the outline goes against the clock: from +z over the top to -z
        let mut round = vec![0.0_f32];
        for pair in outline.windows(2) {
            round.push(round[round.len() - 1] + pair[0].distance(pair[1]));
        }
        let bottom = outline[0].y;
        let place = |(x, up, wide): (f32, f32, f32), p: Vec2| {
            // the foot of the section stays level
            let share = (p.y - bottom) / -bottom;
            vec3(x, p.y + up * share, p.x * wide)
        };
        for (i, pair) in outline.windows(2).enumerate() {
            for span in along.windows(2) {
                let corners = [
                    place(span[0], pair[0]),
                    place(span[1], pair[0]),
                    place(span[1], pair[1]),
                    place(span[0], pair[1]),
                ];
                let base = self.vertices.len() as u32;
                let normal = (corners[1] - corners[0])
                    .cross(corners[2] - corners[0])
                    .normalize_or(Vec3::Y);
                for (corner, k) in corners.into_iter().zip([i, i, i + 1, i + 1]) {
                    self.vertices.push(Vertex {
                        position: corner,
                        normal,
                        uv: vec2(corner.x + 0.5, round[k]),
                    });
                }
                self.push_sound([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        if let (true, Some(first), Some(last)) = (ends || along.len() < 9, along.first(), along.last()) {
            let end = |at: (f32, f32, f32)| outline.iter().map(|p| place(at, *p)).collect::<Vec<Vec3>>();
            let (near, mut far) = (end(*first), end(*last));
            far.reverse();
            self.face(&far, |at| vec2(at.z, at.y));
            self.face(&near, |at| vec2(at.z, at.y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_faces_outwards() {
        for shape in Shape::ALL {
            for level in Level::ALL {
                let mesh = shape.mesh(level);
                assert!(
                    !mesh.indices.is_empty() && mesh.indices.len() < 3 * 900,
                    "{shape:?} {}",
                    mesh.indices.len()
                );
                for triangle in mesh.indices.as_chunks::<3>().0 {
                    let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize]);
                    let face = (b.position - a.position)
                        .cross(c.position - a.position)
                        .normalize_or_zero();
                    let light = a.normal + b.normal + c.normal;
                    assert!(face.dot(light) > 0.0, "{shape:?} {face} {light}");
                }
            }
        }
        // the top of a sleeper is where the rails lie on it, and it goes down from there
        for kind in [SleeperKind::Timber, SleeperKind::Concrete] {
            let mesh = Shape::Sleeper(kind).mesh(Level::Near);
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize]);
                let middle = (a.position + b.position + c.position) / 3.0 - vec3(0.0, -0.1, 0.0);
                assert!(a.normal.dot(middle) > 0.0, "{kind:?} {a:?}");
            }
            let high = mesh
                .vertices
                .iter()
                .map(|v| v.position.y)
                .fold(f32::MIN, f32::max);
            let top = (mesh.vertices.iter())
                .filter(|v| v.position.y > -0.001)
                .any(|v| v.normal.y > 0.99);
            assert!(high.abs() < 1e-6 && top);
        }
    }
}
