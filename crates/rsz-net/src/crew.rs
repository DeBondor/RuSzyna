// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): network/session.cpp (the multiplayer branch: crew_registry)
//! Who sits where. The host decides, a client has a copy.
//!
//! Everything about a train follows from the seats and from what is coupled together, so coupling and uncoupling need no
//! bookkeeping:
//! - the one who has sat in a train for the longest has it, and their machine simulates it;
//! - a train coupled on to by one with a player in it becomes this player's; with players in both, the older seat wins;
//! - of a train which comes apart each part goes to the one who sits in it, and a part without anybody to the host;
//! - the train of a player whose connection is lost is simulated by the host until they are back.

use crate::fleet::Fleet;
use rsz_core::{PlayerId, VehicleId};
use serde::{Deserialize, Serialize};

/// The host: decides about the world and simulates what nobody else does.
pub const HOST: PlayerId = PlayerId(0);

/// Where a player sits. Everybody has one seat at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub player: PlayerId,
    pub vehicle: VehicleId,
    /// Grows with every seat taken: the oldest one aboard has the train.
    pub stamp: u32,
    /// Others may sit down in the cab, if the train is this player's.
    pub open: bool,
    /// The connection of the player is lost, the seat is kept.
    pub absent: bool,
}

/// All the seats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crew {
    seats: Vec<Seat>,
    stamp: u32,
}

impl Crew {
    /// All the seats, in no order.
    pub fn seats(&self) -> &[Seat] {
        &self.seats
    }

    /// Takes over what the host has sent.
    pub fn adopt(&mut self, seats: Vec<Seat>) {
        self.seats = seats;
    }

    /// Where a player sits.
    pub fn seat_of(&self, player: PlayerId) -> Option<&Seat> {
        self.seats.iter().find(|seat| seat.player == player)
    }

    fn seat_mut(&mut self, player: PlayerId) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.player == player)
    }

    /// The seats in the train of a vehicle, the oldest first.
    pub fn aboard(&self, fleet: &Fleet, vehicle: VehicleId) -> Vec<Seat> {
        let mut seats: Vec<Seat> = self
            .seats
            .iter()
            .filter(|seat| fleet.are_together(seat.vehicle, vehicle))
            .copied()
            .collect();
        seats.sort_by_key(|seat| seat.stamp);
        seats
    }

    /// The seat of the one who has the train of a vehicle, also while their connection is lost.
    pub fn driver(&self, fleet: &Fleet, vehicle: VehicleId) -> Option<Seat> {
        self.seats
            .iter()
            .filter(|seat| fleet.are_together(seat.vehicle, vehicle))
            .min_by_key(|seat| seat.stamp)
            .copied()
    }

    /// The player whose machine simulates the train of a vehicle.
    pub fn simulator(&self, fleet: &Fleet, vehicle: VehicleId) -> PlayerId {
        self.driver(fleet, vehicle)
            .filter(|seat| !seat.absent)
            .map_or(HOST, |seat| seat.player)
    }

    /// Whether the player sits in the train of this vehicle.
    pub fn is_aboard(&self, fleet: &Fleet, player: PlayerId, vehicle: VehicleId) -> bool {
        self.seat_of(player)
            .is_some_and(|seat| fleet.are_together(seat.vehicle, vehicle))
    }

    /// Seats a player: the seat they had and the new one change at once. In another cab of the same train they keep what they
    /// have there.
    pub fn sit(&mut self, fleet: &Fleet, player: PlayerId, vehicle: VehicleId) {
        if self.is_aboard(fleet, player, vehicle) {
            if let Some(seat) = self.seat_mut(player) {
                seat.vehicle = vehicle;
                seat.absent = false;
            }
            return;
        }
        self.leave(player);
        self.stamp += 1;
        self.seats.push(Seat {
            player,
            vehicle,
            stamp: self.stamp,
            open: false,
            absent: false,
        });
    }

    /// Gets up. Gives the seat, if there was one.
    pub fn leave(&mut self, player: PlayerId) -> Option<Seat> {
        let place = self.seats.iter().position(|seat| seat.player == player)?;
        Some(self.seats.remove(place))
    }

    /// Lets others sit down in the cab, or not.
    pub fn set_open(&mut self, player: PlayerId, open: bool) {
        if let Some(seat) = self.seat_mut(player) {
            seat.open = open;
        }
    }

    /// The connection of the player is lost, or is there again.
    pub fn set_absent(&mut self, player: PlayerId, absent: bool) {
        if let Some(seat) = self.seat_mut(player) {
            seat.absent = absent;
        }
    }

    /// Gives the train of `from` to `to`, who sits down at `vehicle` in its cab. The one who had it stays in the cab beside
    /// them.
    pub fn hand_over(&mut self, from: PlayerId, to: PlayerId, vehicle: VehicleId) {
        let Some(old) = self.seat_of(from).copied() else {
            return;
        };
        self.leave(to);
        self.stamp += 1;
        let stamp = self.stamp;
        if let Some(seat) = self.seat_mut(from) {
            seat.stamp = stamp;
            seat.open = false;
        }
        self.seats.push(Seat {
            player: to,
            vehicle,
            absent: false,
            ..old
        });
    }

    /// Drops the seats in vehicles which aren't there any more, and gives them.
    pub fn drop_homeless(&mut self, fleet: &Fleet) -> Vec<Seat> {
        self.seats
            .extract_if(.., |seat| fleet.get(seat.vehicle).is_none())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::tests::{joined, vehicle};
    use crate::message::CouplingChange;
    use rsz_core::End;

    const ANNA: PlayerId = PlayerId(1);
    const JAN: PlayerId = PlayerId(2);

    fn fleet() -> Fleet {
        let mut fleet = Fleet::default();
        fleet.replace((1..=6).map(vehicle));
        fleet.couple(&joined(1, End::Rear, 2, End::Front));
        fleet.couple(&joined(4, End::Rear, 5, End::Front));
        fleet
    }

    #[test]
    fn a_train_follows_the_oldest_seat() {
        let mut fleet = fleet();
        let mut crew = Crew::default();
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), HOST);
        crew.sit(&fleet, ANNA, VehicleId(2));
        crew.sit(&fleet, JAN, VehicleId(4));
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), ANNA);
        // Jan couples on to a wagon nobody has, and then Anna to all of it
        fleet.couple(&joined(5, End::Rear, 6, End::Front));
        assert_eq!(crew.simulator(&fleet, VehicleId(6)), JAN);
        fleet.couple(&joined(2, End::Rear, 4, End::Front));
        assert_eq!(crew.simulator(&fleet, VehicleId(6)), ANNA);
        // it comes apart again
        fleet.couple(&CouplingChange::Parted {
            vehicle: VehicleId(5),
            end: End::Rear,
            broken: true,
        });
        fleet.couple(&CouplingChange::Parted {
            vehicle: VehicleId(4),
            end: End::Front,
            broken: true,
        });
        assert_eq!(crew.simulator(&fleet, VehicleId(6)), HOST);
        assert_eq!(crew.simulator(&fleet, VehicleId(5)), JAN);
        // from cab to cab nothing changes hands
        let stamp = crew.seat_of(ANNA).unwrap().stamp;
        crew.sit(&fleet, ANNA, VehicleId(1));
        assert_eq!(crew.seat_of(ANNA).unwrap().stamp, stamp);
        crew.sit(&fleet, ANNA, VehicleId(3));
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), HOST);
    }

    #[test]
    fn a_lost_player_keeps_the_seat_but_not_the_simulation() {
        let fleet = fleet();
        let mut crew = Crew::default();
        crew.sit(&fleet, ANNA, VehicleId(1));
        crew.sit(&fleet, JAN, VehicleId(2));
        crew.set_absent(ANNA, true);
        // not to Jan at once: the host holds the train
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), HOST);
        assert_eq!(crew.driver(&fleet, VehicleId(1)).unwrap().player, ANNA);
        crew.leave(ANNA);
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), JAN);
    }

    #[test]
    fn a_train_is_handed_over_in_one_step() {
        let mut fleet = fleet();
        let mut crew = Crew::default();
        crew.sit(&fleet, ANNA, VehicleId(1));
        crew.sit(&fleet, JAN, VehicleId(3));
        crew.hand_over(ANNA, JAN, VehicleId(2));
        assert_eq!(crew.simulator(&fleet, VehicleId(1)), JAN);
        assert_eq!(
            crew.aboard(&fleet, VehicleId(1))
                .iter()
                .map(|seat| seat.player)
                .collect::<Vec<_>>(),
            [JAN, ANNA]
        );
        assert_eq!(crew.simulator(&fleet, VehicleId(3)), HOST);
        fleet.remove(VehicleId(1));
        assert_eq!(crew.drop_homeless(&fleet).len(), 1);
        assert_eq!(crew.simulator(&fleet, VehicleId(2)), JAN);
    }
}
