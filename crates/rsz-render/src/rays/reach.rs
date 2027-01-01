// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/scenewalk.cpp (rendermode::reflections)
//! Which things are mirrored. They are gathered in the same walk as what is seen and what casts shadows, but all around the camera, and as if
//! they were farther than they are: a reflection needs fewer triangles.

use glam::Vec3;

use super::{RayInput, RaySettings};
use crate::frame::Instance;
use crate::ids::MaterialId;

/// The bit of the mirrored things among those of the maps of the shadows.
pub(crate) const BIT: u64 = 1 << 63;
/// The squares of the distances to all things are larger by this (`EU07_REFLECTIONFIDELITYOFFSET`).
const COARSER: f32 = 250.0 * 250.0;
/// No vehicle has more detail than one so far away.
const NEAREST: f32 = 100.0 * 100.0;

/// Up to where things are mirrored.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reach {
    range: f32,
    fidelity: u32,
    /// Squares of distances.
    scenery: f32,
    vehicles: f32,
    input: RayInput,
}

impl Reach {
    /// The bit of the mirrored things among those of the maps of the shadows.
    pub const BIT: u64 = BIT;

    pub fn new(settings: &RaySettings, input: RayInput) -> Self {
        Self {
            range: settings.range,
            fidelity: settings.fidelity,
            scenery: settings.scenery_range * settings.scenery_range,
            vehicles: settings.vehicle_range * settings.vehicle_range,
            input,
        }
    }

    /// Whether something in a ball is near enough.
    pub fn holds(&self, centre: Vec3, radius: f32) -> bool {
        (centre.abs() - radius).max_element() < self.range
    }

    /// The square of the distance a thing's level of detail goes by; `None`: it isn't mirrored at all. `still`: it is of the scenery.
    pub fn level(&self, instance: &Instance, still: bool, distance_squared: f32) -> Option<f32> {
        let is_of = |ids: Option<super::Ids>| ids.is_some_and(|ids| ids.hold(instance.id));
        let (distance, most) = if still {
            (distance_squared, self.scenery)
        } else if is_of(self.input.left_out) {
            return None;
        } else if is_of(self.input.vehicles) {
            if self.fidelity < 2 {
                return None;
            }
            (distance_squared.max(NEAREST), self.vehicles)
        } else if self.fidelity == 0 {
            return None;
        } else {
            (distance_squared, self.scenery)
        };
        (distance <= most).then_some(distance + COARSER)
    }
}

/// A part of a thing rays may meet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mirrored {
    /// That of the instance.
    pub id: u64,
    pub model: u32,
    pub part: u32,
    pub material: MaterialId,
    /// From its model, or from the thing itself when it follows bones, to the surroundings of the camera.
    pub now: [[f32; 4]; 3],
    pub colour: [f32; 3],
    /// Its own light.
    pub glow: f32,
    /// Where its bones are in the list of the frame; 0: it has none.
    pub bones: u32,
    /// There are holes in it.
    pub holes: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rays::Ids;

    #[test]
    fn each_kind_of_thing_has_a_distance_of_its_own() {
        let thing = |id| Instance::new(id, crate::ids::ModelId(0), glam::DMat4::IDENTITY);
        let input = RayInput {
            vehicles: Some(Ids {
                first: 100,
                last: 199,
            }),
            left_out: Some(Ids {
                first: 110,
                last: 119,
            }),
        };
        let reach = |fidelity| {
            Reach::new(
                &RaySettings {
                    fidelity,
                    ..RaySettings::nothing()
                },
                input,
            )
        };
        let all = reach(2);
        assert_eq!(all.level(&thing(1), true, 100.0), Some(100.0 + COARSER));
        assert_eq!(
            all.level(&thing(1), false, 749.0 * 749.0),
            Some(749.0 * 749.0 + COARSER)
        );
        assert_eq!(all.level(&thing(1), false, 751.0 * 751.0), None);
        // a vehicle at the camera has no more detail than one a hundred metres away
        assert_eq!(all.level(&thing(150), false, 4.0), Some(NEAREST + COARSER));
        assert_eq!(all.level(&thing(150), false, 251.0 * 251.0), None);
        assert_eq!(all.level(&thing(115), false, 4.0), None);
        assert_eq!(reach(1).level(&thing(150), false, 4.0), None);
        assert!(reach(1).level(&thing(1), false, 4.0).is_some());
        assert_eq!(reach(0).level(&thing(1), false, 4.0), None);
        assert!(reach(0).level(&thing(1), true, 4.0).is_some());
        assert!(all.holds(Vec3::new(0.0, 0.0, 510.0), 11.0) && !all.holds(Vec3::new(0.0, 0.0, 510.0), 9.0));
    }
}
