// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp (watch_fork_entries, split_at, fork_past), vehicle/dynamic/roadcontacts.cpp (updateRoadContacts)
//! What the original writes into its log of vehicles at switches and crossings, as facts. Nothing else follows from them.

use rsz_core::{End, TrackId, VehicleId, math};
use serde::{Deserialize, Serialize};

/// Something an author of a scenery or a player looking for the cause of an accident wants to know of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tiding {
    /// Its bogies took two ways of a switch.
    BogiesForked {
        /// The switch.
        switch: TrackId,
        /// It was run through before, else it was thrown under the vehicle.
        run_through: bool,
        /// The bogie which comes last.
        trailing: End,
        /// The way it took.
        way: u8,
        /// The way the other one took.
        ahead: u8,
    },
    /// It took another way of a switch than the vehicle coupled ahead of it.
    CoupledForked {
        /// The switch.
        switch: TrackId,
        /// It was run through before, else it was thrown under the train.
        run_through: bool,
        /// The end the other one is coupled to.
        end: End,
        /// The other one.
        other: VehicleId,
        /// The way this one took.
        way: u8,
        /// The way the other one took.
        ahead: u8,
    },
    /// It came from the points onto a switch which was run through before, whose blades are loose.
    LooseBlades {
        /// The switch.
        switch: TrackId,
        /// The way the wheels push them over to.
        over: u8,
        /// They did. Else only the monitor tells what the physical model would do.
        gave_way: bool,
    },
    /// Running forked it would leave the rails here by the physical model; only the monitor tells it.
    PastFork {
        /// The switch.
        switch: TrackId,
        /// By how much.
        fork: PastFork,
        /// How fast \[km/h\].
        speed: f64,
    },
    /// It and another vehicle on a road don't touch any longer.
    Parted {
        /// The other one.
        other: VehicleId,
        /// The most they were in each other \[m\].
        depth: f64,
    },
}

/// How far the two ways of a switch are apart for what runs on both.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PastFork {
    /// The bogies of the vehicle.
    Bogies {
        /// The one turned farther.
        farther: End,
        /// By so much \[rad\].
        turned: f64,
        /// The most it can turn \[rad\].
        limit: f64,
        /// Between the bogies \[m\].
        pivots: f64,
        /// The tightest curve the vehicle is built for \[m\].
        tightest: f64,
    },
    /// The ends of it and of the vehicle coupled to it.
    Ends {
        /// Its end.
        end: End,
        /// The other vehicle.
        other: VehicleId,
        /// So far apart sideways \[m\].
        apart: f64,
        /// The width of the buffer heads \[m\].
        limit: f64,
    },
}

impl PastFork {
    /// In the words of the original.
    pub fn describe(&self, switch: &str, other: &str, speed: f64) -> String {
        match *self {
            Self::Bogies {
                farther,
                turned,
                limit,
                pivots,
                tightest,
            } => format!(
                "its bogies on the two ways of switch \"{switch}\": the {} one turned {:.1} deg under the body, more than the {:.1} deg \
                 of bogies {pivots:.1} m apart in a {tightest:.0} m curve (the other bogie {:.2} m off the line of its track), at \
                 {speed:.0} km/h",
                end_name(farther),
                turned.to_degrees(),
                limit.to_degrees(),
                pivots * math::sin(turned)
            ),
            Self::Ends {
                end, apart, limit, ..
            } => format!(
                "it and {other} coupled at its {} end on the two ways of switch \"{switch}\": the ends {apart:.2} m apart sideways, more \
                 than the {limit:.2} m of the buffer heads, at {speed:.0} km/h",
                end_name(end)
            ),
        }
    }

    /// The vehicle coupled to it, if it is about one.
    pub fn other(&self) -> Option<VehicleId> {
        match self {
            Self::Bogies { .. } => None,
            Self::Ends { other, .. } => Some(*other),
        }
    }
}

/// An end as the log of the original has it.
pub fn end_name(end: End) -> &'static str {
    match end {
        End::Front => "front",
        End::Rear => "rear",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fork_reads_as_in_the_original() {
        let bogies = PastFork::Bogies {
            farther: End::Rear,
            turned: 0.1,
            limit: 0.05,
            pivots: 10.0,
            tightest: 150.0,
        };
        assert_eq!(
            bogies.describe("zwr01", "", 12.4),
            "its bogies on the two ways of switch \"zwr01\": the rear one turned 5.7 deg under the body, more than the 2.9 deg of bogies \
             10.0 m apart in a 150 m curve (the other bogie 1.00 m off the line of its track), at 12 km/h"
        );
        let ends = PastFork::Ends {
            end: End::Front,
            other: VehicleId(2),
            apart: 0.5,
            limit: 0.45,
        };
        assert_eq!(
            ends.describe("zwr01", "wagon", 30.0),
            "it and wagon coupled at its front end on the two ways of switch \"zwr01\": the ends 0.50 m apart sideways, more than the \
             0.45 m of the buffer heads, at 30 km/h"
        );
        assert_eq!((ends.other(), bogies.other()), (Some(VehicleId(2)), None));
    }
}
