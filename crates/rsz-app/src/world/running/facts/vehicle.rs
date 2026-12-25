// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/vehicleparams.cpp (render_contents) in what the panel is given
//! The panel of a vehicle: how it is, and what the player may do to it.

use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_sim::{Action, Inspection, Simulation, Tending};

/// Whose panel is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelOf {
    /// The vehicle the player drives, rides in or stands beside, or else the first train of the list.
    Nearest,
    /// This one.
    Vehicle(VehicleId),
}

/// The log of the physics of the vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LogFact {
    /// None is written.
    #[default]
    Off,
    /// It goes to this file.
    On(String),
    /// Only the machine which moves the vehicle knows its forces.
    Elsewhere,
}

/// What the panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleFacts {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Its name.
    pub name: String,
    /// The vehicles of its train from the front, itself among them.
    pub train: Vec<(VehicleId, String)>,
    /// How it is. None: another machine moves it, and hasn't answered yet.
    pub seen: Option<Box<Inspection>>,
    /// Where it is.
    pub position: DVec3,
    /// What the train has drawn from the line and given back \[kWh\]. None for one which has done neither.
    pub energy: Option<[f64; 2]>,
    /// The player may mend it, move it and break it.
    pub may_tend: bool,
    /// The player may give the radio-stop from here.
    pub may_stop: bool,
    /// The scenery put it somewhere it can go back to.
    pub has_start: bool,
    /// The log of its physics.
    pub log: LogFact,
}

/// The vehicle whose panel is meant.
pub fn meant(simulation: &Simulation, of: PanelOf, me: PlayerId) -> Option<VehicleId> {
    match of {
        PanelOf::Vehicle(vehicle) => Some(vehicle),
        PanelOf::Nearest => simulation
            .desks()
            .of_player(me)
            .or_else(|| super::beside(simulation, me))
            .or_else(|| Some(super::trains::trains(simulation, me).trains.first()?.vehicle)),
    }
}

/// The panel as it is now. None: the vehicle isn't there any more.
pub fn vehicle(simulation: &mut Simulation, vehicle: VehicleId, me: PlayerId) -> Option<VehicleFacts> {
    let seen = simulation.inspect(vehicle).map(Box::new);
    let world = simulation.vehicles();
    let known = world.vehicle(vehicle)?;
    let name_of = |id: VehicleId| Some((id, world.vehicle(id)?.name().to_uppercase()));
    let train: Vec<(VehicleId, String)> = super::train_of(simulation, vehicle)
        .into_iter()
        .filter_map(name_of)
        .collect();
    let mut energy = [0.0; 2];
    for body in train.iter().filter_map(|(id, _)| world.fleet().vehicle(*id)) {
        energy[0] += body.state.electrics.energy.drawn;
        energy[1] += body.state.electrics.energy.returned;
    }
    let may = |action: Action| simulation.may(me, &action).is_ok();
    let position = known.state.frame.position;
    let what = Tending::ToStart;
    Some(VehicleFacts {
        vehicle,
        name: known.name().to_uppercase(),
        seen,
        position,
        energy: (energy != [0.0; 2]).then_some(energy),
        may_tend: may(Action::Tend { vehicle, what }),
        may_stop: may(Action::RadioStop(position)),
        has_start: simulation.first_track(vehicle).is_some(),
        log: match simulation.vehicle_log(vehicle) {
            Some(path) => LogFact::On(path.display().to_string()),
            None if known.is_replica() => LogFact::Elsewhere,
            None => LogFact::Off,
        },
        train,
    })
}
