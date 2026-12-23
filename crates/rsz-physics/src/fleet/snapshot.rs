// SPDX-License-Identifier: MPL-2.0
//! The state of all vehicles written down and put back.

use rsz_core::VehicleId;
use rsz_dynamics::bufferstop::Installation;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Fleet;
use crate::state::VehicleState;

/// The state of a whole fleet between two frames: for a saved game, a player who joins, a test. It holds no definitions: it
/// can be put back into a fleet of the same vehicles only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetSnapshot {
    /// The vehicles by their ids.
    pub vehicles: Vec<(VehicleId, VehicleState)>,
    /// The buffer stops.
    pub stops: Vec<Installation>,
}

/// Why a snapshot can't be put back.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum RestoreError {
    /// The snapshot is of other vehicles.
    #[error(
        "the snapshot has {found} vehicles and the first one which differs from the fleet of {expected} is at place {at}"
    )]
    OtherVehicles {
        /// How many the fleet has.
        expected: usize,
        /// How many the snapshot has.
        found: usize,
        /// Where they differ.
        at: usize,
    },
    /// The snapshot has another number of buffer stops.
    #[error("the snapshot has {found} buffer stops, the fleet {expected}")]
    OtherStops {
        /// How many the fleet has.
        expected: usize,
        /// How many the snapshot has.
        found: usize,
    },
}

impl Fleet {
    /// The state of every vehicle. To be taken between two frames.
    pub fn snapshot(&self) -> FleetSnapshot {
        FleetSnapshot {
            vehicles: self
                .vehicles()
                .map(|vehicle| (vehicle.id(), vehicle.state.clone()))
                .collect(),
            stops: self.stops.clone(),
        }
    }

    /// Puts the state of every vehicle back, exactly as it was. What came with [`Fleet::set_input`] isn't in it: that is given
    /// again before the next frame. With an error nothing is changed.
    pub fn restore(&mut self, snapshot: &FleetSnapshot) -> Result<(), RestoreError> {
        let expected = self.vehicles().count();
        let found = snapshot.vehicles.len();
        let differs = self
            .vehicles()
            .zip(&snapshot.vehicles)
            .position(|(vehicle, (id, _))| vehicle.id() != *id);
        if let Some(at) = differs.or((expected != found).then_some(expected.min(found))) {
            return Err(RestoreError::OtherVehicles { expected, found, at });
        }
        if snapshot.stops.len() != self.stops.len() {
            return Err(RestoreError::OtherStops {
                expected: self.stops.len(),
                found: snapshot.stops.len(),
            });
        }
        for (vehicle, (_, state)) in self.vehicles.iter_mut().flatten().zip(&snapshot.vehicles) {
            vehicle.state = state.clone();
            vehicle.prepared = false;
        }
        self.stops.clone_from(&snapshot.stops);
        self.groups = None;
        Ok(())
    }
}
