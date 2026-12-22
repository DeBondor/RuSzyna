// SPDX-License-Identifier: MPL-2.0
//! Boxes around things.

use rsz_core::glam::{Mat4, Vec3};

/// A box with its sides along the axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// The corner with the lowest coordinates.
    pub min: Vec3,
    /// The corner with the highest coordinates.
    pub max: Vec3,
}

impl Aabb {
    /// The smallest box around the points; `None` if there are none.
    pub fn around(points: impl IntoIterator<Item = Vec3>) -> Option<Self> {
        points.into_iter().fold(None, |bounds: Option<Self>, point| {
            Some(bounds.map_or(
                Self {
                    min: point,
                    max: point,
                },
                |bounds| Self {
                    min: bounds.min.min(point),
                    max: bounds.max.max(point),
                },
            ))
        })
    }

    /// The smallest box around both.
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// The middle.
    pub fn centre(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// The lengths of the sides.
    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// The eight corners.
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|corner| {
            let pick = |bit: usize, low: f32, high: f32| if corner >> bit & 1 == 0 { low } else { high };
            Vec3::new(
                pick(0, self.min.x, self.max.x),
                pick(1, self.min.y, self.max.y),
                pick(2, self.min.z, self.max.z),
            )
        })
    }

    /// The box around this one after a transform.
    pub fn transformed(&self, transform: &Mat4) -> Self {
        let corners = self.corners().map(|corner| transform.transform_point3(corner));
        corners.iter().fold(
            Self {
                min: corners[0],
                max: corners[0],
            },
            |bounds, &corner| {
                bounds.union(Self {
                    min: corner,
                    max: corner,
                })
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_turned_by_a_right_angle_is_a_box_still() {
        let bounds = Aabb::around([Vec3::new(1.0, 5.0, -1.0), Vec3::new(3.0, 2.0, 0.0)]).unwrap();
        assert_eq!(
            (bounds.min, bounds.max),
            (Vec3::new(1.0, 2.0, -1.0), Vec3::new(3.0, 5.0, 0.0))
        );
        assert_eq!(
            (bounds.centre(), bounds.size()),
            (Vec3::new(2.0, 3.5, -0.5), Vec3::new(2.0, 3.0, 1.0))
        );
        // z goes to x, x to -z
        let turned = bounds.transformed(&Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2));
        assert!((turned.min - Vec3::new(-1.0, 2.0, -3.0)).length() < 1e-6);
        assert!((turned.max - Vec3::new(0.0, 5.0, -1.0)).length() < 1e-6);
        assert_eq!(Aabb::around([]), None);
    }
}
