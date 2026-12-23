// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h
//! The whole state of a vehicle: everything that changes after it was put down.
//!
//! `physics::Vehicle` has all of it in one class of 2400 lines, beside its definition. Here every subsystem has its own
//! struct in its own module, and the definition is [`crate::VehicleDefinition`]. The state can be cloned, compared and
//! written down: a saved game, a snapshot for the network and a test all take this one struct.

use rsz_core::{ByEnd, Rng};
use serde::{Deserialize, Serialize};

use crate::air::state::AirState;
use crate::body::state::BodyState;
use crate::cab::state::CabState;
use crate::collisions::state::{DerailmentState, TrackEndState};
use crate::commands::PendingCommand;
use crate::controllers::state::ControllerState;
use crate::couplers::state::CouplerState;
use crate::diesel::state::DieselState;
use crate::doors::state::DoorState;
use crate::electrics::state::ElectricState;
use crate::event::Outbox;
use crate::input::Neighbour;
use crate::load::state::LoadState;
use crate::offtrack::state::OffTrackState;
use crate::road::state::RoadState;
use crate::security::state::SecurityState;
use crate::traction::state::TractionState;
use crate::vehicle::Individual;

/// In how many steps a vehicle goes through a frame (`Coarse` of `vehicle_table::update()`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Detail {
    /// All of them.
    #[default]
    Full,
    /// One step as long as all of them: a road vehicle far from everybody.
    Coarse,
    /// None: its train is moved by [`crate::Fleet::move_kinematically`].
    Kinematic,
}

/// Who drives a vehicle (`Mechanik`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Driver {
    /// A person, not the program.
    pub person: bool,
    /// The one who drives the train, not somebody sleeping in another of its cabs (`primary()`).
    pub primary: bool,
}

/// The state of a vehicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleState {
    /// The dice of this vehicle. Each has its own, so that the order the trains are stepped in never matters.
    pub rng: Rng,
    /// What differs between two vehicles of one kind.
    pub individual: Individual,
    /// In how many steps it goes through a frame.
    pub detail: Detail,
    /// Somebody is in it: it takes the full step of the frame even asleep (`MechInside`).
    pub attended: bool,
    /// Who drives it, if anybody does. The one who drives the train has the integrated controller, the speed control and the
    /// blending of the brakes of the whole train worked out once a frame.
    pub driver: Option<Driver>,
    /// Speed, forces, masses, wheels and sand.
    pub body: BodyState,
    /// The couplers.
    pub couplers: ByEnd<CouplerState>,
    /// The nearest vehicle at each end (`Neighbours`).
    pub neighbours: ByEnd<Option<Neighbour>>,
    /// The buffer stops ahead of the ends (`TrackEnds`).
    pub track_ends: ByEnd<TrackEndState>,
    /// How it left the rails, and how near to that it is.
    pub derailment: DerailmentState,
    /// The controllers, the reverser, the speed control.
    pub controllers: ControllerState,
    /// The main circuit, the motors, the electrodynamic brake as far as the motors go.
    pub traction: TractionState,
    /// The battery, the converter, the pantographs, the heating, the lights.
    pub electrics: ElectricState,
    /// The diesel engine and what belongs to it.
    pub diesel: DieselState,
    /// The compressor, the pipes, the brakes.
    pub air: AirState,
    /// The doors.
    pub doors: DoorState,
    /// The cabs, the horns, the radio, the wipers, the odometer.
    pub cab: CabState,
    /// The vigilance device and the train protection.
    pub security: SecurityState,
    /// What it carries.
    pub load: LoadState,
    /// The light model of a road vehicle.
    pub road: RoadState,
    /// Its motion on the ground, off the track.
    pub off_track: OffTrackState,
    /// The command it was given and hasn't done yet.
    pub pending_command: PendingCommand,
    /// What happened to it, until somebody takes it. No part of the state proper.
    #[serde(skip)]
    pub outbox: Outbox,
}
