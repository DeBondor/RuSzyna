// SPDX-License-Identifier: MPL-2.0
//! What a driver has to know beside the picture: the numbers, the next thing to do, and what their own desk shows.

use rsz_cab::guide::{Act, Advice};
use rsz_core::VehicleId;
use rsz_input::DeskTime;
use rsz_sim::Simulation;

use crate::world::looks::in_both;
use crate::world::running::facts::steps::mark_on;
use crate::world::scene::{AdviceScene, CabScene, DrivingScene};

/// A limit farther ahead than this isn't told yet, metres.
const AHEAD: f64 = 3000.0;

/// The advice of the assistant in both languages, for who drives a vehicle.
pub fn advice(simulation: &Simulation, vehicle: VehicleId, advice: Advice) -> AdviceScene {
    let step = advice.step;
    AdviceScene {
        name: in_both(|language| step.text(language).name.to_owned()),
        why: in_both(|language| step.text(language).description.to_owned()),
        command: match advice.act {
            Act::Wait => None,
            Act::Press(command) => Some((command, false)),
            Act::Hold(command) => Some((command, true)),
        },
        obstacles: advice
            .obstacles
            .iter()
            .map(|obstacle| in_both(|language| obstacle.text(language).name.to_owned()))
            .collect(),
        mark: advice
            .control
            .and_then(|control| mark_on(simulation, vehicle, control)),
    }
}

/// The panel of who drives a vehicle.
pub fn driving(
    simulation: &Simulation,
    vehicle: VehicleId,
    advice: Option<AdviceScene>,
) -> Option<DrivingScene> {
    let fleet = simulation.vehicles().fleet();
    let state = &fleet.vehicle(vehicle)?.state;
    let cab = &simulation.desks().get(vehicle)?.cab;
    let aid = cab.driving_aid(fleet)?;
    let speeds = simulation.driver(vehicle).map(|driver| &driver.speeds);
    let limit = speeds.map(|speeds| speeds.desired).filter(|limit| *limit >= 0.0);
    let next = speeds
        .filter(|speeds| speeds.next >= 0.0 && limit.is_none_or(|limit| speeds.next < limit))
        .map(|speeds| (speeds.next, speeds.distance))
        .filter(|(_, distance)| (0.0..AHEAD).contains(distance));
    Some(DrivingScene {
        speed: state.body.velocity.abs() * 3.6,
        limit,
        next,
        pressures: [
            state.air.brake_pipe.pressure,
            state.air.brakes.cylinder_pressure,
            state.air.supply.main_reservoir_pressure,
        ],
        throttle: aid.throttle,
        brake: aid.brake,
        independent_brake: aid.independent_brake,
        direction: state.controllers.direction,
        advice,
    })
}

/// Where the levers are and what the lamps show, for the devices of the player.
pub fn cab(simulation: &Simulation, vehicle: VehicleId) -> Option<CabScene> {
    let fleet = simulation.vehicles().fleet();
    let cab = &simulation.desks().get(vehicle)?.cab;
    let clock = simulation.sky().world().clock();
    let (date, seconds) = (clock.date(), clock.seconds());
    let whole = seconds as u32;
    let time = DeskTime {
        year: u16::try_from(date.year).unwrap_or_default(),
        month: date.month.into(),
        day: date.day.into(),
        hour: (whole / 3600) as u16,
        minute: (whole / 60 % 60) as u16,
        second: (whole % 60) as u16,
        millisecond: (seconds.fract() * 1000.0) as u16,
    };
    Some(CabScene {
        controls: cab.input_state(fleet),
        desk: Some(cab.desk_state(fleet, time, false)),
        motion: None,
    })
}
