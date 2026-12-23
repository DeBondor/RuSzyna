// SPDX-License-Identifier: MPL-2.0
//! A simple person of few triangles, made of rings around the bones. Original work, like nobody in particular.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use super::skeleton::Bone;

/// What of a person has a colour of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Region {
    /// The hands.
    Skin,
    /// The head and the neck.
    Head,
    /// The hair.
    Hair,
    /// A shirt or a jacket.
    Top,
    /// Trousers.
    Trousers,
    /// Shoes.
    Shoes,
    /// A vest.
    Vest,
    /// A cap.
    Cap,
    /// The eyes.
    Eyes,
}

/// How many regions there are.
pub const REGIONS: usize = 9;

/// A corner of the skin.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SkinVertex {
    /// At rest, in the frame of the person, metres.
    pub position: [f32; 3],
    /// At rest.
    pub normal: [f32; 3],
    /// Two bones, how much of the second one (of 255), and the region.
    pub bones: [u8; 4],
}

impl SkinVertex {
    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint8x4];
}

/// A person at rest.
#[derive(Clone, Debug, Default)]
pub struct Body {
    /// Corners.
    pub vertices: Vec<SkinVertex>,
    /// Every three make a triangle.
    pub indices: Vec<u32>,
}

/// An ellipse across a limb.
#[derive(Clone, Copy)]
struct Ring {
    centre: Vec3,
    /// Half of the width to the sides and to the front.
    size: (f32, f32),
    /// The bone it moves with, and the other one with its share.
    bone: Bone,
    other: (Bone, f32),
}

fn ring(centre: [f32; 3], size: (f32, f32), bone: Bone) -> Ring {
    Ring {
        centre: Vec3::from_array(centre),
        size,
        bone,
        other: (bone, 0.0),
    }
}

impl Ring {
    /// Half way between two bones: a joint which bends softly.
    fn with(self, other: Bone, share: f32) -> Self {
        Self {
            other: (other, share),
            ..self
        }
    }
}

impl Body {
    /// Joins rings from the top to the bottom (`y` falls) and closes both ends. `square` above 0 makes the ellipses boxier.
    fn tube(&mut self, rings: &[Ring], sides: u32, region: Region, square: f32) {
        let first = self.vertices.len() as u32;
        for (index, ring) in rings.iter().enumerate() {
            // the slope of the side, for the normals
            let above = &rings[index.saturating_sub(1)];
            let below = &rings[(index + 1).min(rings.len() - 1)];
            let height = (above.centre.y - below.centre.y).abs().max(1e-3);
            let widening = (below.size.0 + below.size.1 - above.size.0 - above.size.1) * 0.5;
            for side in 0..sides {
                let angle = side as f32 / sides as f32 * std::f32::consts::TAU;
                let (sine, cosine) = angle.sin_cos();
                let boxy = 1.0 + square * (2.0 * angle).sin().powi(2);
                let offset = Vec3::new(cosine * ring.size.0, 0.0, sine * ring.size.1) * boxy;
                let outward =
                    Vec3::new(cosine / ring.size.0.max(1e-3), 0.0, sine / ring.size.1.max(1e-3)).normalize();
                let normal = (outward + Vec3::Y * (widening / height).clamp(-2.0, 2.0)).normalize();
                self.vertices.push(SkinVertex {
                    position: (ring.centre + offset).to_array(),
                    normal: normal.to_array(),
                    bones: bones(ring, region),
                });
            }
        }
        let count = rings.len() as u32;
        for row in 0..count - 1 {
            for side in 0..sides {
                let next = (side + 1) % sides;
                let (a, b) = (first + row * sides + side, first + row * sides + next);
                let (c, d) = (a + sides, b + sides);
                self.indices.extend([a, b, c, b, d, c]);
            }
        }
        for (row, up) in [(0, true), (count - 1, false)] {
            let ring = &rings[row as usize];
            let middle = self.vertices.len() as u32;
            let normal = if up { Vec3::Y } else { Vec3::NEG_Y };
            self.vertices.push(SkinVertex {
                position: ring.centre.to_array(),
                normal: normal.to_array(),
                bones: bones(ring, region),
            });
            for side in 0..sides {
                let (a, b) = (
                    first + row * sides + side,
                    first + row * sides + (side + 1) % sides,
                );
                self.indices
                    .extend(if up { [middle, b, a] } else { [middle, a, b] });
            }
        }
    }

    /// The person.
    pub fn person() -> Self {
        let mut body = Self::default();
        body.trunk();
        body.head();
        for left in [true, false] {
            body.arm(left);
            body.leg(left);
        }
        body
    }

    fn trunk(&mut self) {
        let rings = |wider: f32, bottom: f32| {
            let size = |x: f32, z: f32| (x + wider, z + wider);
            vec![
                ring([0.0, 1.485, -0.01], size(0.055, 0.055), Bone::Chest).with(Bone::Neck, 0.3),
                ring([0.0, 1.455, -0.012], size(0.115, 0.075), Bone::Chest),
                ring([0.0, 1.415, -0.012], size(0.172, 0.098), Bone::Chest),
                ring([0.0, 1.32, -0.006], size(0.182, 0.118), Bone::Chest),
                ring([0.0, 1.20, 0.0], size(0.168, 0.112), Bone::Chest).with(Bone::Spine, 0.5),
                ring([0.0, 1.08, 0.0], size(0.152, 0.104), Bone::Spine).with(Bone::Hips, 0.3),
                ring([0.0, bottom, 0.0], size(0.160, 0.112), Bone::Hips),
            ]
        };
        self.tube(&rings(0.0, 0.975), 10, Region::Top, 0.05);
        self.tube(&rings(0.014, 0.99)[1..], 10, Region::Vest, 0.05);
        self.tube(
            &[
                ring([0.0, 1.00, 0.0], (0.150, 0.104), Bone::Hips),
                ring([0.0, 0.94, -0.004], (0.166, 0.116), Bone::Hips),
                ring([0.0, 0.87, -0.004], (0.158, 0.112), Bone::Hips),
                ring([0.0, 0.835, -0.002], (0.09, 0.08), Bone::Hips),
            ],
            10,
            Region::Trousers,
            0.05,
        );
    }

    fn head(&mut self) {
        let neck = Bone::Neck;
        let head = Bone::Head;
        self.tube(
            &[
                ring([0.0, 1.60, 0.0], (0.050, 0.055), head),
                ring([0.0, 1.53, -0.005], (0.050, 0.054), neck),
                ring([0.0, 1.47, -0.01], (0.056, 0.060), neck).with(Bone::Chest, 0.5),
            ],
            8,
            Region::Head,
            0.0,
        );
        self.tube(
            &[
                ring([0.0, 1.775, 0.0], (0.030, 0.036), head),
                ring([0.0, 1.762, 0.002], (0.058, 0.070), head),
                ring([0.0, 1.725, 0.005], (0.074, 0.090), head),
                ring([0.0, 1.675, 0.010], (0.077, 0.095), head),
                ring([0.0, 1.625, 0.016], (0.068, 0.087), head),
                ring([0.0, 1.585, 0.026], (0.050, 0.066), head),
                ring([0.0, 1.565, 0.034], (0.026, 0.036), head),
            ],
            10,
            Region::Head,
            0.03,
        );
        // the nose shows where somebody looks
        self.tube(
            &[
                ring([0.0, 1.690, 0.100], (0.006, 0.006), head),
                ring([0.0, 1.652, 0.112], (0.013, 0.014), head),
                ring([0.0, 1.645, 0.104], (0.011, 0.008), head),
            ],
            5,
            Region::Head,
            0.0,
        );
        for side in [-1.0, 1.0] {
            self.tube(
                &[
                    ring([0.031 * side, 1.698, 0.0955], (0.010, 0.006), head),
                    ring([0.031 * side, 1.682, 0.0965], (0.010, 0.006), head),
                ],
                5,
                Region::Eyes,
                0.0,
            );
            self.tube(
                &[
                    ring([0.080 * side, 1.695, 0.0], (0.008, 0.016), head),
                    ring([0.080 * side, 1.650, 0.004], (0.007, 0.012), head),
                ],
                5,
                Region::Head,
                0.0,
            );
        }
        self.tube(
            &[
                ring([0.0, 1.792, -0.006], (0.032, 0.038), head),
                ring([0.0, 1.776, -0.008], (0.066, 0.080), head),
                ring([0.0, 1.738, -0.012], (0.084, 0.098), head),
                ring([0.0, 1.708, -0.024], (0.084, 0.088), head),
                ring([0.0, 1.650, -0.040], (0.072, 0.066), head),
                ring([0.0, 1.610, -0.044], (0.056, 0.044), head),
            ],
            10,
            Region::Hair,
            0.03,
        );
        self.tube(
            &[
                ring([0.0, 1.812, 0.0], (0.060, 0.070), head),
                ring([0.0, 1.800, 0.0], (0.092, 0.106), head),
                ring([0.0, 1.770, 0.0], (0.094, 0.108), head),
                ring([0.0, 1.735, -0.002], (0.085, 0.100), head),
                ring([0.0, 1.712, -0.004], (0.084, 0.099), head),
            ],
            12,
            Region::Cap,
            0.0,
        );
        // the peak of the cap
        self.tube(
            &[
                ring([0.0, 1.727, 0.112], (0.066, 0.046), head),
                ring([0.0, 1.719, 0.116], (0.068, 0.048), head),
            ],
            10,
            Region::Cap,
            0.0,
        );
    }

    fn arm(&mut self, left: bool) {
        let (s, upper, lower, hand) = if left {
            (1.0, Bone::ArmLeft, Bone::ForearmLeft, Bone::HandLeft)
        } else {
            (-1.0, Bone::ArmRight, Bone::ForearmRight, Bone::HandRight)
        };
        self.tube(
            &[
                ring([0.165 * s, 1.462, -0.01], (0.030, 0.034), upper).with(Bone::Chest, 0.5),
                ring([0.186 * s, 1.435, -0.01], (0.054, 0.058), upper).with(Bone::Chest, 0.3),
                ring([0.198 * s, 1.36, -0.01], (0.052, 0.056), upper),
                ring([0.210 * s, 1.20, -0.01], (0.043, 0.047), upper),
                ring([0.215 * s, 1.14, -0.01], (0.041, 0.045), upper).with(lower, 0.5),
                ring([0.218 * s, 1.07, -0.006], (0.040, 0.044), lower),
                ring([0.224 * s, 0.905, 0.006], (0.031, 0.035), lower),
            ],
            8,
            Region::Top,
            0.0,
        );
        self.tube(
            &[
                ring([0.224 * s, 0.925, 0.006], (0.020, 0.026), lower),
                ring([0.225 * s, 0.885, 0.010], (0.018, 0.033), hand),
                ring([0.224 * s, 0.835, 0.014], (0.017, 0.041), hand),
                ring([0.222 * s, 0.775, 0.014], (0.014, 0.034), hand),
                ring([0.219 * s, 0.735, 0.012], (0.009, 0.022), hand),
            ],
            6,
            Region::Skin,
            0.1,
        );
        self.tube(
            &[
                ring([0.220 * s, 0.862, 0.044], (0.011, 0.012), hand),
                ring([0.214 * s, 0.802, 0.066], (0.008, 0.010), hand),
            ],
            5,
            Region::Skin,
            0.0,
        );
    }

    fn leg(&mut self, left: bool) {
        let (s, thigh, shin, foot) = if left {
            (1.0, Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft)
        } else {
            (-1.0, Bone::ThighRight, Bone::ShinRight, Bone::FootRight)
        };
        self.tube(
            &[
                ring([0.080 * s, 0.945, -0.004], (0.078, 0.100), Bone::Hips).with(thigh, 0.25),
                ring([0.092 * s, 0.86, -0.002], (0.082, 0.096), thigh).with(Bone::Hips, 0.35),
                ring([0.097 * s, 0.76, 0.0], (0.076, 0.086), thigh),
                ring([0.100 * s, 0.58, 0.006], (0.060, 0.066), thigh),
                ring([0.100 * s, 0.50, 0.010], (0.055, 0.061), thigh).with(shin, 0.5),
                ring([0.101 * s, 0.42, 0.002], (0.053, 0.060), shin),
                ring([0.103 * s, 0.25, -0.006], (0.050, 0.056), shin),
                ring([0.105 * s, 0.085, -0.004], (0.050, 0.060), shin),
            ],
            8,
            Region::Trousers,
            0.0,
        );
        self.tube(
            &[
                ring([0.105 * s, 0.105, -0.010], (0.036, 0.048), foot).with(shin, 0.4),
                ring([0.106 * s, 0.075, 0.022], (0.043, 0.092), foot),
                ring([0.107 * s, 0.045, 0.050], (0.048, 0.128), foot),
                ring([0.107 * s, 0.018, 0.056], (0.050, 0.137), foot),
                ring([0.107 * s, 0.0, 0.056], (0.049, 0.135), foot),
            ],
            10,
            Region::Shoes,
            0.06,
        );
    }
}

fn bones(ring: &Ring, region: Region) -> [u8; 4] {
    [
        ring.bone as u8,
        ring.other.0 as u8,
        (ring.other.1 * 255.0).round() as u8,
        region as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::super::skeleton::BONES;
    use super::*;

    #[test]
    fn a_person_is_whole_and_small() {
        let body = Body::person();
        assert!(
            body.indices.len() / 3 < 1800,
            "{} triangles",
            body.indices.len() / 3
        );
        assert!(body.indices.len().is_multiple_of(3));
        assert!(
            body.indices
                .iter()
                .all(|&index| (index as usize) < body.vertices.len())
        );
        assert!(body.vertices.iter().all(|vertex| {
            usize::from(vertex.bones[0]) < BONES
                && usize::from(vertex.bones[1]) < BONES
                && usize::from(vertex.bones[3]) < REGIONS
        }));
        let heights = body.vertices.iter().map(|vertex| vertex.position[1]);
        let (low, high) = heights.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)));
        assert!(low.abs() < 1e-6 && (1.75..1.85).contains(&high), "{low} {high}");
    }

    #[test]
    fn triangles_face_the_way_of_their_normals() {
        let body = Body::person();
        let mut wrong = 0;
        for triangle in body.indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|corner| body.vertices[triangle[corner] as usize]);
            let place = |vertex: SkinVertex| Vec3::from_array(vertex.position);
            let face = (place(b) - place(a)).cross(place(c) - place(a));
            let normal: Vec3 = [a, b, c]
                .iter()
                .map(|vertex| Vec3::from_array(vertex.normal))
                .sum();
            wrong += usize::from(face.dot(normal) < -1e-9);
        }
        assert_eq!(wrong, 0);
    }
}
