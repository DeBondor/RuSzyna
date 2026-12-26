// SPDX-License-Identifier: MPL-2.0
//! What somebody can reach from where they are. All of it in the frame of the vehicle where there is one, so that speed changes nothing.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, TrackId, VehicleId, WalkerId};
use rsz_track::Network;
use rsz_vehicle::world::VehicleWorld;

use super::Folk;
use crate::action::Refusal;

/// How far one reaches for a door \[m\].
const DOOR: f64 = 1.9;
/// How near one has to be to the coupler between two vehicles \[m\].
const COUPLER: f64 = 2.6;
/// How far from the side of a vehicle one can work what hangs on it \[m\].
const SIDE: f64 = 1.6;
/// How far from the seat of the driver the desk is within reach \[m\].
const DESK: f64 = 2.2;
/// How far from the seat of the driver one still stands in the cab, by the floor \[m\]: the switches behind the desk, and no farther than the
/// door.
const CAB: f64 = 3.2;
/// How far the lever of a switch is from its points at most \[m\].
const LEVER: f64 = 6.0;
/// How far one reaches for a thing of the scenery \[m\].
const THING: f64 = 6.0;

/// Somebody who reaches for something.
pub(crate) struct Reach<'a> {
    pub folk: &'a Folk,
    pub vehicles: &'a VehicleWorld,
    pub who: WalkerId,
}

impl Reach<'_> {
    /// The feet in the frame of a vehicle.
    fn beside(&self, vehicle: VehicleId) -> Result<DVec3, Refusal> {
        let walker = self.folk.walker(self.who).ok_or(Refusal::NoPlayer)?;
        if walker.frame == Frame::Vehicle(vehicle) {
            return Ok(walker.position);
        }
        let motion = self.vehicles.motion(vehicle).ok_or(Refusal::NoSuchThing)?;
        let feet = self.folk.feet(self.who).ok_or(Refusal::NoPlayer)?;
        Ok(motion.pose.to_local(feet))
    }

    fn half(&self, vehicle: VehicleId) -> Result<DVec3, Refusal> {
        let vehicle = self.vehicles.vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        let body = &vehicle.stock.definition.fiz.body;
        Ok(DVec3::new(0.5 * body.width, body.height, 0.5 * body.length))
    }

    /// Whether they are in a vehicle, or on it.
    pub fn is_aboard(&self, vehicle: VehicleId) -> bool {
        let walker = self.folk.walker(self.who);
        walker.is_some_and(|walker| walker.frame == Frame::Vehicle(vehicle))
    }

    /// A door by its place among the openings.
    pub fn door(&self, vehicle: VehicleId, opening: u16) -> Result<(), Refusal> {
        let known = self.folk.world().vehicle(vehicle).ok_or(Refusal::TooFar)?;
        let door = known
            .walk()
            .openings
            .get(usize::from(opening))
            .ok_or(Refusal::NoSuchThing)?;
        let feet = self.beside(vehicle)?;
        // from the platform as well as from the lowest step
        let level = feet.y - door.center.y;
        if door.distance(feet) <= DOOR && (-1.9..=0.9).contains(&level) {
            Ok(())
        } else {
            Err(Refusal::TooFar)
        }
    }

    /// The coupler of an end, from the ground beside it or between the vehicles.
    pub fn coupler(&self, vehicle: VehicleId, end: End) -> Result<(), Refusal> {
        let feet = self.beside(vehicle)?;
        let half = self.half(vehicle)?;
        let place = DVec2::new(0.0, end.sign() * half.z);
        let flat = DVec2::new(feet.x, feet.z);
        // from beside the train too: one leans in from the side of the buffers
        let away = DVec2::new((flat.x - place.x).abs().max(half.x) - half.x, flat.y - place.y);
        if !self.is_aboard(vehicle) && away.length() <= COUPLER && feet.y < 1.8 {
            Ok(())
        } else {
            Err(Refusal::TooFar)
        }
    }

    /// The brakes and the levers at the side of a vehicle, or its hand brake from within.
    pub fn side(&self, vehicle: VehicleId) -> Result<(), Refusal> {
        if self.is_aboard(vehicle) {
            return Ok(());
        }
        let feet = self.beside(vehicle)?;
        let half = self.half(vehicle)?;
        let away = DVec2::new((feet.x.abs() - half.x).max(0.0), (feet.z.abs() - half.z).max(0.0));
        if away.length() <= SIDE && feet.y < 2.5 {
            Ok(())
        } else {
            Err(Refusal::TooFar)
        }
    }

    /// The desk of a cab: at the seat of the driver, or in the vehicle at all where nobody knows where that is.
    pub fn desk(&self, vehicle: VehicleId, cab: u8) -> Result<(), Refusal> {
        if !self.is_aboard(vehicle) {
            return Err(Refusal::TooFar);
        }
        let known = self.folk.world().vehicle(vehicle).ok_or(Refusal::TooFar)?;
        let Some((_, seat)) = known.walk().driver_seat(cab) else {
            return Ok(());
        };
        if self.beside(vehicle)?.distance(seat.position) <= DESK {
            Ok(())
        } else {
            Err(Refusal::TooFar)
        }
    }

    /// Whether they are still in a cab they worked in, sitting or standing.
    pub fn is_in_cab(&self, vehicle: VehicleId, cab: u8) -> bool {
        let known = self.folk.world().vehicle(vehicle);
        let Some(known) = known.filter(|_| self.is_aboard(vehicle)) else {
            return false;
        };
        let seat = known.walk().driver_seat(cab).map(|(_, seat)| seat.position);
        seat.is_none_or(|seat| {
            let away = self.beside(vehicle).map(|feet| feet - seat);
            away.is_ok_and(|away| DVec2::new(away.x, away.z).length() <= CAB && away.y.abs() < 2.0)
        })
    }

    /// The lever of a switch, beside its points.
    pub fn switch(&self, network: &Network, track: TrackId) -> Result<(), Refusal> {
        let track = network.track(track).ok_or(Refusal::NoSuchThing)?;
        self.place(track.path(0).point_at(0.0), LEVER)
    }

    /// A thing of the scenery.
    pub fn thing(&self, position: DVec3) -> Result<(), Refusal> {
        self.place(position, THING)
    }

    fn place(&self, position: DVec3, reach: f64) -> Result<(), Refusal> {
        let feet = self.folk.feet(self.who).ok_or(Refusal::NoPlayer)?;
        if feet.distance(position) <= reach {
            Ok(())
        } else {
            Err(Refusal::TooFar)
        }
    }
}
