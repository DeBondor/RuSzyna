// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (kinematicDriver), vehicle/dynamic/consist.cpp (RouteWish), world/TrkFoll.cpp (Move)
//! What the vehicles have to know of their drivers. The drivers themselves, persons and computers, are elsewhere and tell it
//! with [`super::VehicleWorld::set_crew`].

use rsz_core::TrackId;
use rsz_track::{Network, Over};
use serde::{Deserialize, Serialize};

/// The driver in a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Crew {
    /// A person, not the computer.
    pub person: bool,
    /// He leads the train; every train has one such driver at most.
    pub primary: bool,
    /// Which way he means to go: 1 to the front of this vehicle, -1 to its rear, 0 not yet decided.
    pub direction: i8,
    /// He drives a road vehicle by himself, which the light model of the physics may take over.
    pub on_road: bool,
    /// The ways over the crossings of roads he picked.
    pub ways: Vec<(TrackId, Over)>,
    /// What a computer driver wants on a plain run, or shunting. None while he couples, changes the direction, starts the
    /// engine and the like, and for a person: such a train always goes by its forces.
    pub plan: Option<Plan>,
}

impl Crew {
    /// The way he picked over a crossing.
    pub fn way_over(&self, crossing: TrackId) -> Option<Over> {
        self.ways
            .iter()
            .find(|(track, _)| *track == crossing)
            .map(|(_, over)| *over)
    }
}

/// The way a vehicle takes over a crossing (`RouteWish`): the one its driver picked. Into a bay for the buses a vehicle without a driver
/// of its own follows the one who leads it.
pub(super) fn wished(
    crew: Option<&Crew>,
    guide: Option<&Crew>,
    network: &Network,
    crossing: TrackId,
) -> Option<Over> {
    match crew {
        Some(crew) => crew.way_over(crossing),
        None => guide
            .filter(|_| network.track(crossing).is_some_and(|track| track.bus_fork))?
            .way_over(crossing),
    }
}

/// What a computer driver wants of his train, for one which goes without its forces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The speed he wants \[km/h\]; not above 0: to stand.
    pub velocity: f64,
    /// The acceleration he wants \[m/s2\].
    pub acceleration: f64,
    /// The speed he has to have at the place he looks out for \[km/h\].
    pub next_velocity: f64,
    /// How far that place is \[m\].
    pub next_distance: f64,
    /// The pressure in the most applied brake of the train, as he counts it \[bar\].
    pub brakes: f64,
}
