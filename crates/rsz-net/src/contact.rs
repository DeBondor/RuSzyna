// SPDX-License-Identifier: MPL-2.0
//! Trains of two machines which run into each other.
//!
//! Each machine sees the other train a moment late, so by themselves the two would come to two different collisions, or one of
//! them to none. This is how it goes instead:
//! 1. Whichever simulation notices the contact first carries out what it takes it for at once, so that its driver feels it, and
//!    tells the host ([`Contact`]).
//! 2. The host checks whether the two can have met like that. Its simulation says how hard it was (`HostEvent::Contact`,
//!    `HostSession::decide_contact()`); if it doesn't within a tenth of a second, the masses and the speeds decide.
//! 3. Everybody is told the same [`Verdict`]. An impulse pushes both ends apart, as much the one as the other, so whatever the masses
//!    are, no momentum is made or lost. The machine which had felt the hit already gets the difference (`Struck::left`).
//! 4. The other machine may notice the same contact by itself meanwhile: for a moment it counts as the same one.
//!
//! What follows on each side (crushed ends, a broken coupling, wheels off the rails) is up to the machine which has the train, as it
//! always is. Trains of two machines near each other are shown at the present and not in the past ([`crate::session::Replicas`]).

use crate::packet::{MAX_SPEED, MAX_TIME};
use crate::wire::{WireError, check};
use rsz_core::{End, VehicleId};
use serde::{Deserialize, Serialize};

/// The bounce of the hit where the simulation of the host doesn't say how hard it was: steel buffers give little back.
const BOUNCE: f64 = 0.2;
/// No train is lighter or heavier, kg.
const MASSES: std::ops::RangeInclusive<f64> = 100.0..=100_000_000.0;
/// The hardest hit there can be: two of the heaviest at the highest speeds, N s.
const MOST_IMPULSE: f64 = 1e11;

/// Two ends of vehicles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ends {
    pub vehicle: VehicleId,
    pub end: End,
    pub other: VehicleId,
    pub other_end: End,
}

impl Ends {
    /// The same told from the other vehicle.
    pub fn turned(self) -> Self {
        Self {
            vehicle: self.other,
            end: self.other_end,
            other: self.vehicle,
            other_end: self.end,
        }
    }

    /// Whether both are the same two ends, from whichever side.
    pub fn is_same(self, other: Self) -> bool {
        self == other || self.turned() == other
    }
}

/// A contact as the machine which has `ends.vehicle` has noticed it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// First the one of the own train.
    pub ends: Ends,
    /// The time of the world, s.
    pub time: f64,
    /// How fast they went towards each other, m/s.
    pub closing: f64,
    /// Of what takes part in the hit on each side, kg: the vehicle and as much of the train behind it as the simulation counts.
    pub mass: f64,
    pub other_mass: f64,
    /// What this machine has done to its own train already, pushing it away from its end, N s.
    pub felt: f64,
}

impl Contact {
    pub(crate) fn check(&self) -> Result<(), WireError> {
        check(self.ends.vehicle != self.ends.other, "vehicle")?;
        check((0.0..=MAX_TIME).contains(&self.time), "time")?;
        check((0.0..=2.0 * MAX_SPEED).contains(&self.closing), "speed")?;
        check(
            MASSES.contains(&self.mass) && MASSES.contains(&self.other_mass),
            "mass",
        )?;
        check((0.0..=MOST_IMPULSE).contains(&self.felt), "impulse")
    }

    /// The impulse by the masses and the speeds alone, N s.
    pub fn plain_impulse(&self) -> f64 {
        self.mass * self.other_mass / (self.mass + self.other_mass) * self.closing * (1.0 + BOUNCE)
    }
}

/// How it was, the same for everybody.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// One number for each contact.
    pub number: u32,
    pub ends: Ends,
    pub time: f64,
    pub closing: f64,
    /// Each of the two is pushed away from its end by it, N s. 0: there was no hit.
    pub impulse: f64,
}

impl Verdict {
    pub(crate) fn check(&self) -> Result<(), WireError> {
        check((0.0..=MAX_TIME).contains(&self.time), "time")?;
        check((0.0..=2.0 * MAX_SPEED).contains(&self.closing), "speed")?;
        check((0.0..=MOST_IMPULSE).contains(&self.impulse), "impulse")
    }

    pub(crate) fn sound_impulse(impulse: f64) -> f64 {
        if impulse.is_finite() {
            impulse.clamp(0.0, MOST_IMPULSE)
        } else {
            0.0
        }
    }
}

/// What a hit does to a train of this machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struck {
    pub vehicle: VehicleId,
    pub end: End,
    /// What is still to be done to it, pushing it away from this end, N s. Negative if it had felt too much already.
    pub left: f64,
}

/// The contacts of the last moments, as one machine knows them.
#[derive(Debug, Default)]
pub(crate) struct Contacts {
    recent: Vec<Recent>,
}

#[derive(Clone, Copy, Debug)]
struct Recent {
    ends: Ends,
    at: f64,
    /// The verdict, once it's there.
    settled: bool,
    felt: f64,
}

impl Contacts {
    /// Within this time the same two ends don't meet once more, s and the way there and back: what one sees of the other isn't of
    /// after the hit yet.
    const SAME: f64 = 0.5;
    const MOST: usize = 64;

    fn find(&mut self, ends: Ends, now: f64, round_trip: f64) -> Option<&mut Recent> {
        let long = Self::SAME + round_trip.clamp(0.0, 1.0);
        self.recent
            .retain(|one| now - one.at < if one.settled { long } else { 4.0 * long });
        self.recent.iter_mut().find(|one| one.ends.is_same(ends))
    }

    /// A contact of the own train. False if it's one which is known already.
    pub fn noticed(&mut self, contact: &Contact, now: f64, round_trip: f64) -> bool {
        if self.find(contact.ends, now, round_trip).is_some() || self.recent.len() >= Self::MOST {
            return false;
        }
        self.recent.push(Recent {
            ends: contact.ends,
            at: now,
            settled: false,
            felt: contact.felt,
        });
        true
    }

    /// The verdict is there. Gives what the own machine has done already.
    pub fn settle(&mut self, ends: Ends, now: f64, round_trip: f64) -> f64 {
        if let Some(known) = self.find(ends, now, round_trip) {
            known.settled = true;
            known.at = now;
            return std::mem::take(&mut known.felt);
        }
        if self.recent.len() < Self::MOST {
            self.recent.push(Recent {
                ends,
                at: now,
                settled: true,
                felt: 0.0,
            });
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(vehicle: u32, other: u32) -> Contact {
        Contact {
            ends: Ends {
                vehicle: VehicleId(vehicle),
                end: End::Front,
                other: VehicleId(other),
                other_end: End::Rear,
            },
            time: 5.0,
            closing: 4.0,
            mass: 80_000.0,
            other_mass: 20_000.0,
            felt: 1000.0,
        }
    }

    #[test]
    fn the_plain_hit_keeps_the_momentum_and_loses_energy() {
        let hit = contact(1, 2);
        let impulse = hit.plain_impulse();
        // the first one goes at 4 m/s, the other one stands
        let (first, second) = (4.0 - impulse / hit.mass, impulse / hit.other_mass);
        assert!((hit.mass * first + hit.other_mass * second - hit.mass * 4.0).abs() < 1e-6);
        assert!((second - first - BOUNCE * 4.0).abs() < 1e-9);
    }

    #[test]
    fn one_contact_counts_once() {
        let mut contacts = Contacts::default();
        assert!(contacts.noticed(&contact(1, 2), 0.0, 0.3));
        assert!(!contacts.noticed(&contact(1, 2), 0.1, 0.3));
        // told from the other side it's the same one
        let turned = contact(1, 2).ends.turned();
        assert_eq!(contacts.settle(turned, 0.3, 0.3), 1000.0);
        assert_eq!(contacts.settle(turned, 0.4, 0.3), 0.0);
        assert!(!contacts.noticed(&contact(1, 2), 1.0, 0.3));
        assert!(contacts.noticed(&contact(1, 2), 1.3, 0.3));
        // others at the same moment
        assert!(contacts.noticed(&contact(3, 4), 1.3, 0.3));
        for number in 0..1000 {
            contacts.noticed(&contact(number, number + 5000), 1.3, 0.3);
        }
        assert!(contacts.recent.len() <= Contacts::MOST);
    }

    #[test]
    fn numbers_no_hit_has_are_refused() {
        assert!(contact(1, 2).check().is_ok() && contact(2, 2).check().is_err());
        for bad in [f64::NAN, f64::INFINITY, -1.0] {
            let good = contact(1, 2);
            assert!(Contact { closing: bad, ..good }.check().is_err());
            assert!(Contact { mass: bad, ..good }.check().is_err());
            assert!(Contact { felt: bad, ..good }.check().is_err());
            assert!(Contact { time: bad, ..good }.check().is_err());
        }
        assert_eq!(Verdict::sound_impulse(f64::NAN), 0.0);
    }
}
