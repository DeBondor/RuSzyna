// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/couplers.cpp (couple, uncouple, Dettach, attach_coupler_adapter, remove_coupler_adapter)
//! Work at the ends of the vehicles, on foot or from the cab: coupling, uncoupling, the adapter for a coupler of another kind.

use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::VehicleCommand;
use rsz_physics::couplers::coupling::{Joining, Parting, compatible_coupling, parting};
use rsz_physics::couplers::kind;
use rsz_physics::couplers::state::Adapter;
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::VehicleWorld;
use super::trains::coupled;

/// How near a vehicle has to be to take an adapter from it \[m\].
const ADAPTER_REACH: f32 = 25.0;
/// The room needed to put an adapter on \[m\].
const ADAPTER_ROOM: f64 = 0.5;
/// The adapter of a vehicle whose files give none: its length and its height over the rails \[m\], and its model.
const COMMON_ADAPTER: (f32, f32, &str) = (0.085, 0.95, "tabor/polsprzeg");
/// What is joined, one after another, each time the key is pressed.
const IN_ORDER: [Couplings; 6] = [
    Couplings::COUPLER,
    Couplings::BRAKE_HOSE,
    Couplings::MAIN_HOSE,
    Couplings::CONTROL,
    Couplings::GANGWAY,
    Couplings::HEATING,
];

/// Work at an end of a vehicle, as it goes through the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsedAdapter {
    /// Put on.
    Attach,
    /// Taken off, and uncoupled before that if need be.
    Remove,
}

/// Why nothing came of the work at a coupler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum CouplingError {
    /// There is no such vehicle.
    #[error("there is no such vehicle")]
    NoVehicle,
    /// Nobody is at that end.
    #[error("there is no vehicle at that end")]
    NobodyThere,
    /// Everything the two have in common is joined already, or they are too far apart for it, or their couplers don't fit.
    #[error("nothing more can be joined")]
    NothingToJoin,
    /// The coupler is stretched: the buffers have to be pressed together first.
    #[error("the coupler is stretched")]
    Stretched,
    /// The two are parts of one unit.
    #[error("the vehicles are of one unit")]
    Permanent,
    /// The coupler is an automatic one, or has an adapter on it.
    #[error("the coupler needs no adapter")]
    NoAdapterNeeded,
    /// There is too little room to put it on.
    #[error("there is no room for the adapter")]
    NoRoom,
    /// There is none on it.
    #[error("there is no adapter on the coupler")]
    NoAdapter,
}

impl VehicleWorld {
    /// Joins an end with the vehicle standing there by the next of the couplings both have: the coupler first, then the hoses, the
    /// control cable, the gangway, the heating (`couple`). Returns what was joined.
    pub fn couple(&mut self, id: VehicleId, end: End) -> Result<Couplings, CouplingError> {
        let body = self.fleet.vehicle(id).ok_or(CouplingError::NoVehicle)?;
        let neighbour = body.state.neighbours[end].ok_or(CouplingError::NobodyThere)?;
        let other = self
            .fleet
            .vehicle(neighbour.vehicle)
            .ok_or(CouplingError::NobodyThere)?;
        let (own, theirs) = (
            &body.definition().fiz.couplers[end],
            &other.definition().fiz.couplers[neighbour.end],
        );
        let allowed = Couplings(own.allowed.0 & theirs.allowed.0);
        let same_control = own.control_type == theirs.control_type;
        let now = body.state.couplers[end].couplings;
        let control = compatible_coupling(
            self.fleet.settings(),
            (body.definition(), end),
            (other.definition(), neighbour.end),
            now.with(Couplings::CONTROL),
        );
        for coupling in IN_ORDER {
            let first = coupling == Couplings::COUPLER;
            if !allowed.has(coupling) || (if first { now.0 != 0 } else { now.has(coupling) }) {
                continue;
            }
            if coupling == Couplings::CONTROL && !(same_control && control.has(Couplings::CONTROL)) {
                continue;
            }
            let joining = Joining {
                end,
                other: neighbour.vehicle,
                other_end: neighbour.end,
                couplings: now.with(coupling),
                enforce: false,
                audible: true,
            };
            if self.fleet.join(id, &joining) {
                self.report.trains_changed = true;
                return Ok(coupling);
            }
        }
        Err(CouplingError::NothingToJoin)
    }

    /// Parts an end from the vehicle there, all that joins the two at once (`uncouple`). Nobody drives either part till its driver
    /// looks it over anew.
    pub fn uncouple(&mut self, id: VehicleId, end: End) -> Result<(), CouplingError> {
        let state = self
            .fleet
            .with_turn(id, |turn| {
                (parting(turn, end), turn.state().couplers[end].couplings)
            })
            .ok_or(CouplingError::NoVehicle)?;
        match state {
            (Parting::Apart, _) => Err(CouplingError::NobodyThere),
            (_, couplings) if couplings.has(Couplings::PERMANENT) => Err(CouplingError::Permanent),
            (Parting::Stretched, _) => Err(CouplingError::Stretched),
            (Parting::Possible, _) => {
                self.detach(id, end);
                Ok(())
            }
        }
    }

    /// Parts an end by force of an order: what can't be parted, as the coupler of a stretched train, stays (`Dettach`).
    pub fn detach(&mut self, id: VehicleId, end: End) {
        for other in coupled(&self.fleet, id) {
            if let Some(vehicle) = self.vehicle_mut(other) {
                vehicle.state.owner = None;
            }
        }
        self.order(id, VehicleCommand::Dettach { end });
        self.report.trains_changed = true;
    }

    /// Puts an adapter on a screw coupler, so that it fits an automatic one. It comes from the vehicle standing there. `enforce`
    /// does it however little room there is.
    pub fn attach_adapter(&mut self, id: VehicleId, end: End, enforce: bool) -> Result<(), CouplingError> {
        let body = self.fleet.vehicle(id).ok_or(CouplingError::NoVehicle)?;
        if kind(body.definition(), &body.state.couplers[end], end) == CouplerType::Automatic {
            return Err(CouplingError::NoAdapterNeeded);
        }
        let neighbour = body.state.neighbours[end]
            .filter(|neighbour| neighbour.distance <= ADAPTER_REACH)
            .ok_or(CouplingError::NobodyThere)?;
        let other = self
            .vehicle(neighbour.vehicle)
            .ok_or(CouplingError::NobodyThere)?;
        let (length, height, model) = match &other.stock.mmd.models.coupler_adapter {
            Some(own) if !own.model.is_empty() => (own.length, own.height, own.model.clone()),
            _ => (COMMON_ADAPTER.0, COMMON_ADAPTER.1, COMMON_ADAPTER.2.to_owned()),
        };
        // this keeps it off a coupled end too
        if !enforce && f64::from(neighbour.distance) - f64::from(length) < ADAPTER_ROOM {
            return Err(CouplingError::NoRoom);
        }
        let adapter = Adapter {
            kind: CouplerType::Automatic,
            length: f64::from(length),
            height: f64::from(height),
        };
        self.order(
            id,
            VehicleCommand::SetAdapter {
                end,
                adapter: Some(adapter),
            },
        );
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.adapter_models[end] = Some(model);
        }
        Ok(())
    }

    /// Takes the adapter off a coupler, uncoupled first.
    pub fn remove_adapter(&mut self, id: VehicleId, end: End) -> Result<(), CouplingError> {
        let body = self.fleet.vehicle(id).ok_or(CouplingError::NoVehicle)?;
        let coupler = &body.state.couplers[end];
        if coupler.adapter.is_none() {
            return Err(CouplingError::NoAdapter);
        }
        if coupler.coupled.is_some() {
            self.uncouple(id, end)?;
        }
        self.order(id, VehicleCommand::SetAdapter { end, adapter: None });
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.adapter_models[end] = None;
        }
        Ok(())
    }

    /// Either of the two, for a command of a player who walks.
    pub fn use_adapter(&mut self, id: VehicleId, end: End, work: UsedAdapter) -> Result<(), CouplingError> {
        match work {
            UsedAdapter::Attach => self.attach_adapter(id, end, false),
            UsedAdapter::Remove => self.remove_adapter(id, end),
        }
    }
}
