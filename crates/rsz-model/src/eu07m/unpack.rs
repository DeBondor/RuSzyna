// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_build.cpp
//! Numbers packed into few bits, and transforms.

use rsz_core::glam::{Mat4, Quat, Vec3, Vec4};

use super::format::{AttributeRecord, JointRecord, NodeRecord, RotationRecord};
use crate::rig::Trs;

const SCALE: f32 = 32767.0;

impl AttributeRecord {
    /// The normal, and the tangent with the sign of the direction across both in `w`.
    ///
    /// The four numbers are a quaternion: it turns `x` to the tangent and `z` to the normal, and its `w` has the sign.
    pub fn unpack(&self) -> (Vec3, Vec4) {
        let [x, y, z, w] = self.frame.map(|part| f32::from(part) / SCALE);
        let sign = if w < 0.0 { -1.0 } else { 1.0 };
        let norm = x * x + y * y + z * z + w * w;
        if norm < 1e-12 {
            return (Vec3::Z, Vec4::new(1.0, 0.0, 0.0, sign));
        }
        // so the two columns of the matrix are of unit length without a square root
        let s = 2.0 / norm;
        let tangent = [
            1.0 - s * (y * y + z * z),
            s * (x * y + w * z),
            s * (x * z - w * y),
        ];
        let normal = [
            s * (x * z + w * y),
            s * (y * z - w * x),
            1.0 - s * (x * x + y * y),
        ];
        (normal.into(), Vec3::from(tangent).extend(sign))
    }
}

impl RotationRecord {
    /// The turn. The three smaller parts of the quaternion are in the record; the largest one is what they leave of its length.
    pub fn unpack(&self) -> Quat {
        let largest = usize::from(self.largest).min(3);
        let mut parts = [0.0; 4];
        let smaller = (0..4).filter(|part| *part != largest);
        for (part, packed) in smaller.zip(self.components) {
            parts[part] = f32::from(packed) / SCALE / std::f32::consts::SQRT_2;
        }
        let sum: f32 = parts.iter().map(|part| part * part).sum();
        parts[largest] = (1.0 - sum).max(0.0).sqrt();
        Quat::from_array(parts).normalize()
    }
}

impl NodeRecord {
    /// The transform against the parent, unless the node has a matrix.
    pub fn parts(&self) -> Trs {
        let rotation = Quat::from_array(self.rotation).normalize();
        Trs {
            translation: self.translation.into(),
            rotation: if rotation.is_finite() {
                rotation
            } else {
                Quat::IDENTITY
            },
            scale: self.scale.into(),
        }
    }
}

impl JointRecord {
    /// The inverse of the transform the bone had as the mesh was made.
    pub fn inverse_bind(&self) -> Mat4 {
        let column = |at: usize| Vec3::from_slice(&self.inverse_bind[at * 3..]);
        Mat4::from_cols(
            column(0).extend(0.0),
            column(1).extend(0.0),
            column(2).extend(0.0),
            column(3).extend(1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_of_a_vertex_is_turned_by_a_quaternion() {
        let frame = |frame| AttributeRecord { frame, uv: [0.0; 2] }.unpack();
        assert_eq!(
            frame([0, 0, 0, i16::MAX]),
            (Vec3::Z, Vec4::new(1.0, 0.0, 0.0, 1.0))
        );
        assert_eq!(frame([0; 4]), (Vec3::Z, Vec4::new(1.0, 0.0, 0.0, 1.0)));
        // a quarter of a turn about x takes z to -y, and a negative w mirrors
        let (normal, tangent) = frame([-23170, 0, 0, -23170]);
        assert!(normal.abs_diff_eq(Vec3::NEG_Y, 1e-4), "{normal}");
        assert!(
            tangent.abs_diff_eq(Vec4::new(1.0, 0.0, 0.0, -1.0), 1e-4),
            "{tangent}"
        );
    }

    #[test]
    fn turn_is_made_whole_from_its_three_smaller_parts() {
        let half = (0.5 * std::f32::consts::SQRT_2 * SCALE).round() as i16;
        for largest in 0..4 {
            let turn = RotationRecord {
                components: [half, -half, half],
                largest,
            };
            let turn = turn.unpack();
            assert!(
                (turn.to_array()[usize::from(largest)] - 0.5).abs() < 1e-4,
                "{turn}"
            );
            assert!((turn.length() - 1.0).abs() < 1e-6);
        }
        assert_eq!(RotationRecord::default().unpack(), Quat::IDENTITY);
    }
}
