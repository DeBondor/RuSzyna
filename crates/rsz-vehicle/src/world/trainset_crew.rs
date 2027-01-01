// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/trainsetcrew.h, simulation/simulationstateserializer.cpp (leading_vehicle, stand_down_others)
//! Which of the drivers of a trainset drives it.
//!
//! A trainset can have a driver in more than one of its vehicles, two locomotives coupled by control with a driver in each,
//! say. Until MaSzyna #1192 the timetable went to the last of them, who then drove from the locomotive behind: the commands of
//! a cab go only to the vehicles behind it, so the locomotive ahead never got the one closing its line breaker, and the train
//! stood for good.

use rsz_brakes::HandlePosition;
use rsz_core::VehicleId;
use rsz_physics::VehicleCommand;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;
use super::placing::LOCAL_NOTCHES;

/// Slower than this the trainset stands \[km/h\] (`EU07_AI_NOMOVEMENT`).
const STANDING: f32 = 0.05;

/// Whether the trainset goes with the vehicle listed last ahead. With a speed above 0 the first one goes ahead, in a trainset
/// placed as reversed the last one.
fn goes_backwards(velocity: f32, reversed: bool) -> bool {
    velocity.abs() > STANDING && (velocity > 0.0) == reversed
}

/// The number of the driver who drives the trainset, of all in the order of their vehicles in it, each told by whether his cab
/// looks towards the vehicle listed first: the one farthest ahead who looks the way the train goes, so that all of it is behind
/// the cab. A trainset standing goes the way its first vehicle is at. With nobody looking that way it is the one farthest
/// behind, who has all of the train on the other side. None without a driver.
fn leading(face_front: &[bool], velocity: f32, reversed: bool) -> Option<usize> {
    let backwards = goes_backwards(velocity, reversed);
    let looks_ahead = |faces_front: &bool| *faces_front != backwards;
    let last = face_front.len().checked_sub(1)?;
    let found = if backwards {
        face_front.iter().rposition(looks_ahead)
    } else {
        face_front.iter().position(looks_ahead)
    };
    Some(found.unwrap_or(if backwards { 0 } else { last }))
}

impl VehicleWorld {
    /// The vehicle whose driver drives the trainset of these vehicles, as the scenery lists them; none without a driver.
    pub(super) fn leading_vehicle(
        &self,
        vehicles: &[VehicleId],
        velocity: f32,
        reversed: bool,
    ) -> Option<VehicleId> {
        let crewed: Vec<(VehicleId, bool)> = vehicles
            .iter()
            .filter_map(|id| {
                let vehicle = self.vehicle(*id)?;
                vehicle.state.crew.as_ref().filter(|crew| crew.primary)?;
                // the cab in the frame of the vehicle, and the vehicle in that of the trainset
                let cab = self.fleet.vehicle(*id)?.state.cab.occupied;
                let faces_along = if vehicle.state.along { cab > 0 } else { cab < 0 };
                Some((*id, faces_along != reversed))
            })
            .collect();
        let face_front: Vec<bool> = crewed.iter().map(|(_, faces)| *faces).collect();
        leading(&face_front, velocity, reversed).map(|number| crewed[number].0)
    }

    /// Leaves the train to its driver: the others in it do nothing until they're given it, their brakes let off and cut out. The
    /// train of a standing one has no direction yet, and they would make it ready as well meanwhile.
    pub(super) fn stand_down_others(&mut self, vehicles: &[VehicleId], leading: VehicleId) {
        for id in vehicles {
            let drives = self
                .vehicle(*id)
                .and_then(|vehicle| vehicle.state.crew.as_ref())
                .filter(|crew| crew.primary)
                .cloned();
            let Some(mut crew) = drives.filter(|_| *id != leading) else {
                continue;
            };
            if !self.are_connected(leading, *id, Couplings::COUPLER) {
                // in another train, not coupled to the driver's
                continue;
            }
            crew.primary = false;
            self.set_crew(*id, Some(crew));
            self.order(*id, VehicleCommand::DecLocalBrakeLevel { speed: LOCAL_NOTCHES });
            let cut_off = self
                .fleet
                .vehicle(*id)
                .map(|body| body.state.air.brakes.handle.position(HandlePosition::CutOff));
            if let Some(position) = cut_off {
                self.order(*id, VehicleCommand::BrakeLevelSet { position });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::leading;

    const FRONT: bool = true;
    const REAR: bool = false;

    #[test]
    fn a_driver_alone_drives_wherever_he_looks() {
        for driver in [FRONT, REAR] {
            for velocity in [-30.0, 0.0, 0.1, 30.0] {
                for reversed in [false, true] {
                    assert_eq!(leading(&[driver], velocity, reversed), Some(0));
                }
            }
        }
        assert_eq!(leading(&[], 30.0, false), None);
    }

    #[test]
    fn a_standing_trainset_is_driven_by_the_driver_of_its_first_locomotive() {
        for drivers in [&[FRONT, REAR][..], &[FRONT, FRONT], &[FRONT, FRONT, REAR]] {
            assert_eq!(leading(drivers, 0.0, false), Some(0));
        }
        // the order of the vehicles tells it, whichever way the trainset was placed
        assert_eq!(leading(&[FRONT, REAR], 0.0, true), Some(0));
    }

    #[test]
    fn with_nobody_looking_ahead_the_driver_at_the_other_end_drives() {
        assert_eq!(leading(&[REAR, REAR], 0.0, false), Some(1));
        assert_eq!(leading(&[REAR, REAR], 30.0, false), Some(1));
        assert_eq!(leading(&[FRONT, FRONT], -30.0, false), Some(0));
    }

    #[test]
    fn a_trainset_under_way_is_driven_from_the_end_that_goes_ahead() {
        for (velocity, reversed, wanted) in [
            (30.0, false, 0),
            (-30.0, false, 1),
            // one placed as reversed goes with its last vehicle ahead at a speed above 0
            (30.0, true, 1),
            (-30.0, true, 0),
            // a train made ready to go has a speed of 0.1 km/h in the scenery
            (0.1, false, 0),
            (-0.1, false, 1),
        ] {
            assert_eq!(leading(&[FRONT, REAR], velocity, reversed), Some(wanted));
        }
    }
}
